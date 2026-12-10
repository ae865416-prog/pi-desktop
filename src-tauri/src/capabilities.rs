//! 能力中心：模型供應商、技能、MCP、擴展的讀寫。
//!
//! **一律直接改 pi 自己的設定檔**（`~/.pi/agent/models.json`、`settings.json`、`mcp.json`），
//! 不在 GUI 這邊另存一份 —— 不然 TUI 跟桌面版會各看到一套「真相」，改哪邊都不對。
//!
//! 套用時機（查證結果，見 docs/plan-capability-center.md）：`models.json` 改完只要讓
//! 前端重跑 `probe_models` 就會出現新模型；`skills`／`extensions`／`mcp.json` 沒有 RPC 熱重載
//! （`/reload` 是 TUI 內建指令，`get_commands` 不會列它、走 `prompt` 也不會執行），
//! 所以改完只能重啟 pi 子進程 —— UI 要誠實標「需重啟套用」。
//!
//! 開關語意（`docs/settings.md` 的 Resources 段）：resource 陣列支援 `!pattern` glob 排除、
//! `+path` 精確包含、`-path` 精確排除。**移除條目不等於關掉**（自動發現的還會被載回來），
//! 要真的關就是寫一條 `-path`。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// pi 內建擴展（`docs/settings.md`）：預設載入，`-builtin:<name>` 關掉。
const BUILTIN_EXTENSIONS: [&str; 4] = ["mcp", "llama.cpp", "codemode", "tool-search"];

fn home_dir() -> PathBuf {
    if let Ok(home) = std::env::var("USERPROFILE") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    PathBuf::from(".")
}

/// pi 的 agent 目錄：`PI_CODING_AGENT_DIR` 優先（跟 pi 自己同一條規則）
pub(crate) fn agent_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("PI_CODING_AGENT_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    home_dir().join(".pi").join("agent")
}

fn models_path() -> PathBuf {
    agent_dir().join("models.json")
}

pub(crate) fn settings_path() -> PathBuf {
    agent_dir().join("settings.json")
}

fn mcp_path() -> PathBuf {
    agent_dir().join("mcp.json")
}

pub(crate) fn read_json(path: &Path) -> Result<Value, String> {
    match fs::read_to_string(path) {
        Ok(text) => {
            if text.trim().is_empty() {
                return Ok(Value::Object(Map::new()));
            }
            serde_json::from_str(&text)
                .map_err(|e| format!("{} 不是合法 JSON：{e}", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Object(Map::new())),
        Err(e) => Err(format!("讀不到 {}：{e}", path.display())),
    }
}

/// 先寫暫存檔再改名：寫到一半當掉也不會留下半截 JSON（pi 下一次啟動就會壞掉）
pub(crate) fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("建不了 {}：{e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| format!("組不出 JSON：{e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, format!("{text}\n")).map_err(|e| format!("寫不進 {}：{e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("換不過去 {}：{e}", path.display()))
}

/// 比對用的正規化：一律 `/`、一律小寫（Windows 路徑大小寫不敏感）
fn normalize(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

/// 把 resource 條目解析成絕對路徑。規則跟 pi 一致：
/// 使用者級相對路徑從 agent 目錄算、`~` 開頭算家目錄、其餘原樣。
fn resolve_entry(entry: &str) -> Option<PathBuf> {
    let body = entry.trim_start_matches(['+', '-', '!']);
    if body.is_empty() || body.starts_with("builtin:") {
        return None;
    }
    let raw = if let Some(rest) = body.strip_prefix("~/").or_else(|| body.strip_prefix("~\\")) {
        home_dir().join(rest)
    } else if Path::new(body).is_absolute() {
        PathBuf::from(body)
    } else {
        agent_dir().join(body)
    };
    Some(raw)
}

/// 一條 resource 條目的語意：`Some(true)` 明確包含、`Some(false)` 明確排除、`None` 不算開關
fn entry_state(entry: &str) -> Option<bool> {
    if entry.starts_with('-') {
        Some(false)
    } else if entry.starts_with('+') {
        Some(true)
    } else {
        None
    }
}

/// 這個絕對路徑在陣列裡是開還是關（後面的條目蓋前面的，跟 pi 的載入順序一致）
fn toggle_state(entries: &[String], abs: &Path) -> Option<bool> {
    let want = normalize(abs);
    let mut state = None;
    for entry in entries {
        let Some(sign) = entry_state(entry) else {
            continue;
        };
        let Some(resolved) = resolve_entry(entry) else {
            continue;
        };
        if normalize(&resolved) == want {
            state = Some(sign);
        }
    }
    state
}

/// 寫一條開關進陣列：先把指向同一個檔案的舊條目全部拿掉（避免 `+a`/`-a` 疊在一起），
/// 再依原本的寫法（相對 or 絕對）補一條新的。原本沒有的話，能用相對就用相對。
fn set_toggle(entries: &mut Vec<String>, abs: &Path, enabled: bool) {
    let want = normalize(abs);
    let mut body: Option<String> = None;
    entries.retain(|entry| {
        let Some(resolved) = resolve_entry(entry) else {
            return true;
        };
        if normalize(&resolved) == want {
            // 記下原本的寫法（去掉前綴），保持設定檔的可讀性
            body = Some(entry.trim_start_matches(['+', '-', '!']).to_string());
            false
        } else {
            true
        }
    });

    let body = body.unwrap_or_else(|| {
        let agent = agent_dir();
        match abs.strip_prefix(&agent) {
            Ok(rest) => rest.to_string_lossy().replace('\\', "/"),
            Err(_) => abs.to_string_lossy().to_string(),
        }
    });
    entries.push(format!("{}{body}", if enabled { '+' } else { '-' }));
}

// ─────────────────────────── 模型供應商 ───────────────────────────

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub name: String,
    pub base_url: String,
    pub api: String,
    /// 有沒有設金鑰（**不把金鑰本體回傳給前端**，webview 不該存得住憑証）
    pub has_key: bool,
    /// 只給末四碼提示（`…a1b2`），讓人分得出是哪一把
    pub key_hint: String,
    pub models: Vec<ProviderModel>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModel {
    pub id: String,
    pub name: String,
    pub context_window: Option<u64>,
    pub max_tokens: Option<u64>,
    pub reasoning: Option<bool>,
    /// `input` 裡有 `image` ＝可以丢圖（視覺模型）
    pub vision: bool,
    /// 已開放的思考等級（`off`／`minimal`／`low`／`medium`／`high`／`xhigh`／`max`）
    pub thinking_levels: Vec<String>,
    /// `samplingParams` 裡我們管的那幾顆（temperature、top_p、top_k…）
    pub sampling: BTreeMap<String, f64>,
}

/// pi 的思考等級（`docs/models.md`：thinkingLevelMap 的鍵）
const THINKING_LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
/// 這些等級預設就有（省略＝用 provider 預設值），`xhigh`／`max` 要明確給字串才會出現
const THINKING_LEVELS_DEFAULT: [&str; 5] = ["off", "minimal", "low", "medium", "high"];
/// UI 可以調的 sampling 參數（`samplingParams` 是 free-form，只列常見這幾顆）
const SAMPLING_KEYS: [&str; 6] = [
    "temperature",
    "top_p",
    "top_k",
    "min_p",
    "presence_penalty",
    "repetition_penalty",
];

fn read_thinking_levels(model: &Value) -> Vec<String> {
    let map = model.get("thinkingLevelMap").and_then(Value::as_object);
    THINKING_LEVELS
        .iter()
        .filter(|level| {
            let entry = map.and_then(|map| map.get(**level));
            if THINKING_LEVELS_DEFAULT.contains(level) {
                // 預設等級：明確寫 null 才是關掉
                !matches!(entry, Some(Value::Null))
            } else {
                // xhigh／max：要看到字串才算開放
                matches!(entry, Some(Value::String(_)))
            }
        })
        .map(|level| level.to_string())
        .collect()
}

fn read_sampling(model: &Value) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    let Some(params) = model.get("samplingParams").and_then(Value::as_object) else {
        return out;
    };
    for key in SAMPLING_KEYS {
        if let Some(value) = params.get(key).and_then(Value::as_f64) {
            out.insert(key.to_string(), value);
        }
    }
    out
}

/// 整數就存整數：`top_k: 40.0` 有些推理伺服器會踢
fn num_value(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    pub name: String,
    pub base_url: String,
    pub api: String,
    /// 新的金鑰；None／空白＝不動（保留原本那把）。
    pub api_key: Option<String>,
    /// 明確要把金鑰清掉（前端用專屬按鈕，不靠「留空」們測）
    pub clear_key: Option<bool>,
    /// 要保留／新增的模型 id（順序照前端給的）
    pub model_ids: Vec<String>,
    /// 改名時的原鍵（改名＝刪舊加新）
    pub original_name: Option<String>,
}

/// 金鑰只吐末四碼（`…a1b2`）。空字串就回空 —— 前端靠這行分得出「有沒設」而不拿到真鍵。
fn mask_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let tail: String = trimmed
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<char>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail}")
}

fn read_providers(value: &Value) -> Vec<ProviderInfo> {
    let mut out = Vec::new();
    let Some(map) = value.get("providers").and_then(Value::as_object) else {
        return out;
    };
    for (name, provider) in map {
        let models = provider
            .get("models")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|model| {
                        let id = match model {
                            Value::String(id) => id.clone(),
                            Value::Object(obj) => {
                                obj.get("id").and_then(Value::as_str)?.to_string()
                            }
                            _ => return None,
                        };
                        let name = model
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(&id)
                            .to_string();
                        Some(ProviderModel {
                            id,
                            name,
                            context_window: model.get("contextWindow").and_then(Value::as_u64),
                            max_tokens: model.get("maxTokens").and_then(Value::as_u64),
                            reasoning: model.get("reasoning").and_then(Value::as_bool),
                            vision: model
                                .get("input")
                                .and_then(Value::as_array)
                                .map(|list| list.iter().any(|v| v.as_str() == Some("image")))
                                .unwrap_or(false),
                            thinking_levels: read_thinking_levels(model),
                            sampling: read_sampling(model),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let raw_key = provider
            .get("apiKey")
            .and_then(Value::as_str)
            .unwrap_or_default();
        out.push(ProviderInfo {
            name: name.clone(),
            base_url: provider
                .get("baseUrl")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            api: provider
                .get("api")
                .and_then(Value::as_str)
                .unwrap_or("openai-completions")
                .to_string(),
            has_key: !raw_key.is_empty(),
            key_hint: mask_key(raw_key),
            models,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[tauri::command]
pub fn save_provider(input: ProviderInput) -> Result<(), String> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err("供應商名稱不能空白".into());
    }
    // 這次存檔「應該還活著」的模型 id（給 scoped models 收拾殘留用）
    let kept: Vec<String> = input
        .model_ids
        .iter()
        .map(|id| id.trim())
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    let path = models_path();
    let mut root = read_json(&path)?;
    let providers = root
        .get_mut("providers")
        .and_then(Value::as_object_mut)
        .ok_or("models.json 裡沒有 providers 物件")?;

    // 改名：先把舊鍵的模型定義搬過來（保留 reasoning／contextWindow 那些手寫欄位）
    let previous_name = input.original_name.as_deref().unwrap_or(name);
    let mut previous_models: Vec<Value> = Vec::new();
    if previous_name != name {
        if let Some(old) = providers.remove(previous_name) {
            previous_models = old
                .get("models")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
        }
    }
    let existing = providers
        .get(name)
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    if previous_models.is_empty() {
        previous_models = existing
            .get("models")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
    }

    // 模型清單：舊的定義留著（別把 contextWindow／compat 洗掉），新的補一條最小定義
    let mut models: Vec<Value> = Vec::new();
    for id in &input.model_ids {
        let id = id.trim();
        if id.is_empty() {
            continue;
        }
        let found = previous_models.iter().find(|model| match model {
            Value::String(existing_id) => existing_id == id,
            Value::Object(obj) => obj.get("id").and_then(Value::as_str) == Some(id),
            _ => false,
        });
        match found {
            Some(model) => models.push(model.clone()),
            None => models.push(json!({ "id": id, "name": id })),
        }
    }
    if models.is_empty() {
        return Err("至少要留一個模型".into());
    }
    let mut entry = existing;
    let obj = entry
        .as_object_mut()
        .ok_or("models.json 的 provider 不是物件")?;
    obj.insert("baseUrl".into(), json!(input.base_url.trim()));
    obj.insert("api".into(), json!(input.api.trim()));
    // 金鑰三種情形：明確清掉、給新的、什麼都不動（留空＝不改，這是安全預設）
    if input.clear_key.unwrap_or(false) {
        obj.remove("apiKey");
    } else if let Some(key) = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        obj.insert("apiKey".into(), json!(key));
    }
    obj.insert("models".into(), Value::Array(models));
    providers.insert(name.to_string(), entry);

    // 這次被砍掉的模型（改名時 previous_models 是舊鍵那份，一樣算）
    let gone: Vec<String> = previous_models
        .iter()
        .filter_map(model_id)
        .filter(|id| !kept.iter().any(|keep| keep.eq_ignore_ascii_case(id)))
        .collect();

    write_json(&path, &root)?;

    // models.json 寫成功才動 settings.json（反過來會清掉 scoped 清單卻留著 provider）
    if previous_name != name {
        sync_model_scope(ScopeEdit::RenameProvider {
            from: previous_name,
            to: name,
        })?;
    }
    if !gone.is_empty() {
        sync_model_scope(ScopeEdit::DropModels {
            provider: name,
            gone: &gone,
        })?;
    }
    Ok(())
}

#[tauri::command]
pub fn delete_provider(name: String) -> Result<(), String> {
    let path = models_path();
    let mut root = read_json(&path)?;
    let Some(providers) = root.get_mut("providers").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    if providers.remove(&name).is_none() {
        return Err(format!("models.json 裡沒有「{name}」這個供應商"));
    }
    write_json(&path, &root)?;
    // 供應商都刪了，settings.json 裡 `name/...` 的 scoped models 再留也只是每次開場噴 warning
    sync_model_scope(ScopeEdit::DropProvider(&name))
}

/// models.json 裡一條模型定義的 id（字串形式與物件形式都吃）
fn model_id(value: &Value) -> Option<String> {
    match value {
        Value::String(id) => Some(id.clone()),
        Value::Object(obj) => obj.get("id").and_then(Value::as_str).map(str::to_string),
        _ => None,
    }
}

/// `settings.json → enabledModels`（pi 稱 scoped models）要跟著模型清單一起收。
///
/// 為什麼要收：pi 啟動時把每一條 pattern 拿去對「目前可用模型」，對不到就印
/// `No models match pattern "..."`（`resolveModelScopeFromModels`，code `no-match`）。
/// 這份清單只有 pi 自己會寫（切模型時自動補一條），GUI 刪供應商／砍模型卻不回收，
/// 刪掉的模型就永遠掛在清單尾巴。
///
/// 刻意只處理「這次動作已知死掉」的條目，不做全量對帳：`openai`、`opencode-go`
/// 這種內建 provider 只存在 `auth.json`，拿 models.json 全量比對會把正常條目一起砍掉。
#[derive(Debug, Clone, Copy)]
enum ScopeEdit<'a> {
    /// 整個供應商被刪：`name/...` 全收（連 glob 一起，provider 本人都不在了）
    DropProvider(&'a str),
    /// 改名：`from/x` → `to/x`
    RenameProvider { from: &'a str, to: &'a str },
    /// 供應商還在，只是模型清單少了幾顆：只收「明確指名」的 `name/<死掉的 id>`
    DropModels { provider: &'a str, gone: &'a [String] },
}

/// pattern 可能帶思考檔位（`provider/id:high`）或 glob，這裡先剝掉思考檔位
fn strip_thinking_suffix(pattern: &str) -> &str {
    const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
    match pattern.rsplit_once(':') {
        Some((base, level)) if LEVELS.iter().any(|known| known.eq_ignore_ascii_case(level)) => base,
        _ => pattern,
    }
}

/// 純函式：套一次清理，回傳新的 pattern 清單（給單元測呼叫，不碰檔案）
fn apply_scope_edit(patterns: &[String], edit: ScopeEdit<'_>) -> Vec<String> {
    let mut next = Vec::with_capacity(patterns.len());
    for pattern in patterns {
        let base = strip_thinking_suffix(pattern);
        match edit {
            ScopeEdit::RenameProvider { from, to } => {
                // 從原字串切，思考檔位（`:high`）與 id 原樣帶著走
                let provider_len = base.split_once('/').map(|(provider, _)| provider.len());
                match provider_len {
                    Some(len) if pattern[..len].eq_ignore_ascii_case(from) => {
                        next.push(format!("{to}/{}", &pattern[len + 1..]))
                    }
                    _ => next.push(pattern.clone()),
                }
            }
            ScopeEdit::DropProvider(name) => {
                let dies = base
                    .split_once('/')
                    .is_some_and(|(provider, _)| provider.eq_ignore_ascii_case(name));
                if !dies {
                    next.push(pattern.clone());
                }
            }
            ScopeEdit::DropModels { provider, gone } => {
                // 沒有 `/` 的裸 id 不碰：它可能根本是另一家 provider 的模型
                let dies = match base.split_once('/') {
                    Some((owner, id)) => {
                        owner.eq_ignore_ascii_case(provider)
                            && gone.iter().any(|dead| dead.eq_ignore_ascii_case(id))
                    }
                    None => false,
                };
                if !dies {
                    next.push(pattern.clone());
                }
            }
        }
    }
    next
}

/// 把清理結果寫回 `settings.json`（沒變就不寫，不去吵 pi 的檔案 mtime）
fn sync_model_scope(edit: ScopeEdit<'_>) -> Result<(), String> {
    sync_model_scope_at(&settings_path(), edit)
}

/// `sync_model_scope` 的本體：路徑可以指定，單元測試才不用去踩真的 `settings.json`
fn sync_model_scope_at(path: &Path, edit: ScopeEdit<'_>) -> Result<(), String> {
    let mut root = read_json(path)?;
    let Some(obj) = root.as_object_mut() else {
        return Ok(());
    };
    let mut dirty = false;

    if let Some(list) = obj.get("enabledModels").and_then(Value::as_array) {
        let patterns: Vec<String> = list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let next = apply_scope_edit(&patterns, edit);
        if next != patterns {
            obj.insert(
                "enabledModels".into(),
                Value::Array(next.into_iter().map(Value::String).collect()),
            );
            dirty = true;
        }
    }

    // 預設模型指向被刪掉／改名的 provider 時也要一起改，不然 pi 開場就找不到預設模型
    let default_provider = obj
        .get("defaultProvider")
        .and_then(Value::as_str)
        .map(str::to_string);
    match (edit, default_provider) {
        (ScopeEdit::DropProvider(name), Some(current)) if current.eq_ignore_ascii_case(name) => {
            obj.remove("defaultProvider");
            obj.remove("defaultModel");
            dirty = true;
        }
        (ScopeEdit::RenameProvider { from, to }, Some(current))
            if current.eq_ignore_ascii_case(from) =>
        {
            obj.insert("defaultProvider".into(), json!(to));
            dirty = true;
        }
        _ => {}
    }

    if dirty {
        write_json(path, &root)?;
    }
    Ok(())
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModelConfigInput {    pub provider: String,
    pub id: String,
    pub context_window: Option<u64>,
    pub max_tokens: Option<u64>,
    pub reasoning: bool,
    pub vision: bool,
    /// 要開放的思考等級（預設五級一律可關，`xhigh`／`max` 要明確開）
    pub thinking_levels: Vec<String>,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub top_k: Option<f64>,
    pub min_p: Option<f64>,
    pub presence_penalty: Option<f64>,
    pub repetition_penalty: Option<f64>,
}

/// 模型進階設定：只動 `models.json` 裡那一個模型的欄位，其餘（cost／compat／headers…）原檬不動。
///
/// 寫入位置全是 pi 官方欄位：`contextWindow`、`maxTokens`、`reasoning`、`input`、
/// `thinkingLevelMap`、`samplingParams`（見 `docs/models.md`）。
#[tauri::command]
pub fn save_model_config(input: ModelConfigInput) -> Result<(), String> {
    let provider = input.provider.trim().to_string();
    let id = input.id.trim().to_string();
    if provider.is_empty() || id.is_empty() {
        return Err("供應商與模型 id 都不能空白".into());
    }
    let path = models_path();
    let mut root = read_json(&path)?;
    let providers = root
        .get_mut("providers")
        .and_then(Value::as_object_mut)
        .ok_or("models.json 裡沒有 providers 物件")?;
    let entry = providers
        .get_mut(&provider)
        .ok_or_else(|| format!("models.json 裡沒有「{provider}」這個供應商"))?;
    let obj = entry.as_object_mut().ok_or("provider 不是物件")?;
    let list = obj
        .entry("models")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or("provider 的 models 不是陣列")?;

    let index = list
        .iter()
        .position(|model| match model {
            Value::String(existing) => existing == &id,
            Value::Object(map) => map.get("id").and_then(Value::as_str) == Some(id.as_str()),
            _ => false,
        })
        .ok_or_else(|| format!("「{provider}」沒有模型「{id}」"))?;
    // 字串形式（`"id"`）先升成物件，不然沒地方放欄位
    if list[index].is_string() {
        list[index] = json!({ "id": id.clone(), "name": id.clone() });
    }
    let model = list[index].as_object_mut().ok_or("模型定義不是物件")?;

    apply_model_config(model, &input);
    write_json(&path, &root)
}

/// 把進階設定套到單一模型物件上（`save_model_config` 與測試共用）。
///
/// 只碰 `contextWindow`／`maxTokens`／`reasoning`／`input`／`thinkingLevelMap`／
/// `samplingParams` 這幾個鍵，其餘原樣保留。
fn apply_model_config(model: &mut Map<String, Value>, input: &ModelConfigInput) {
    match input.context_window {
        Some(tokens) if tokens > 0 => {
            model.insert("contextWindow".into(), json!(tokens));
        }
        _ => {
            model.remove("contextWindow");
        }
    }
    match input.max_tokens {
        Some(tokens) if tokens > 0 => {
            model.insert("maxTokens".into(), json!(tokens));
        }
        _ => {
            model.remove("maxTokens");
        }
    }
    if input.reasoning {
        model.insert("reasoning".into(), Value::Bool(true));
    } else {
        // 預設就是 false，不寫反而乾淨（也讓 pi 用 provider 預設值）
        model.remove("reasoning");
    }
    if input.vision {
        model.insert("input".into(), json!(["text", "image"]));
    } else {
        model.remove("input");
    }

    // thinkingLevelMap：預設五級「不寫＝開放」，關掉就是 null；xhigh／max 要字串才會出現
    let wanted: Vec<&str> = input.thinking_levels.iter().map(String::as_str).collect();
    let mut map = Map::new();
    for level in THINKING_LEVELS_DEFAULT {
        // `off` 是最低檔，關不掉（關了等於沒有不思考這一檔）
        if level != "off" && !wanted.contains(&level) {
            map.insert(level.to_string(), Value::Null);
        }
    }
    for level in ["xhigh", "max"] {
        map.insert(
            level.to_string(),
            if wanted.contains(&level) {
                Value::String(level.to_string())
            } else {
                Value::Null
            },
        );
    }
    if map.values().all(Value::is_null) {
        model.remove("thinkingLevelMap");
    } else {
        model.insert("thinkingLevelMap".into(), Value::Object(map));
    }

    // samplingParams：free-form，只覆寫我們管的這六顆，其他（如 seed）留著
    let mut params = model
        .get("samplingParams")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, value) in [
        ("temperature", input.temperature),
        ("top_p", input.top_p),
        ("top_k", input.top_k),
        ("min_p", input.min_p),
        ("presence_penalty", input.presence_penalty),
        ("repetition_penalty", input.repetition_penalty),
    ] {
        match value {
            Some(value) => {
                params.insert(key.to_string(), num_value(value));
            }
            None => {
                params.remove(key);
            }
        }
    }
    if params.is_empty() {
        model.remove("samplingParams");
    } else {
        model.insert("samplingParams".into(), Value::Object(params));
    }
}

/// 測連線：打 `<baseUrl>/models`，回模型 id 清單。金鑰用呼叫端給的（還沒存的也能先試）；
/// 沒給金鑰但有 `provider` 名時，撈 models.json 已存好的那一把 —— 免得為了測連線要把金鑰再手打一次。
#[tauri::command]
pub async fn test_provider(
    base_url: String,
    api_key: Option<String>,
    api: Option<String>,
    provider: Option<String>,
) -> Result<Vec<String>, String> {
    let base = base_url.trim().trim_end_matches('/').to_string();
    if base.is_empty() {
        return Err("Base URL 不能空白".into());
    }
    let url = if base.ends_with("/models") {
        base.clone()
    } else {
        format!("{base}/models")
    };
    let anthropic = api.as_deref() == Some("anthropic-messages");
    let mut key = api_key.unwrap_or_default().trim().to_string();
    if key.is_empty() {
        if let Some(provider) = provider.as_deref() {
            if let Ok(root) = read_json(&models_path()) {
                key = root
                    .get("providers")
                    .and_then(|map| map.get(provider))
                    .and_then(|entry| entry.get("apiKey"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
            }
        }
    }

    tauri::async_runtime::spawn_blocking(move || {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| format!("建不出 HTTP client：{e}"))?;
        let mut request = client.get(&url);
        // Anthropic 相容端點吃 x-api-key，OpenAI 相容吃 Bearer；兩個都帶最省事
        if !key.is_empty() {
            request = if anthropic {
                request
                    .header("x-api-key", &key)
                    .header("anthropic-version", "2023-06-01")
            } else {
                request.bearer_auth(&key)
            };
        }
        let response = request.send().map_err(|e| format!("連不上 {url}：{e}"))?;
        let status = response.status();
        let body = response.text().unwrap_or_default();
        if !status.is_success() {
            let snippet: String = body.chars().take(300).collect();
            return Err(format!("{url} 回 {status}：{snippet}"));
        }
        let parsed: Value = serde_json::from_str(&body).map_err(|e| {
            format!(
                "{url} 回的不是 JSON（{e}）：{}",
                body.chars().take(200).collect::<String>()
            )
        })?;
        // OpenAI 相容：`{data:[{id}]}`；少數端點直接給陣列或 `{models:[{name}]}`
        let list = parsed
            .get("data")
            .or_else(|| parsed.get("models"))
            .and_then(Value::as_array)
            .cloned()
            .or_else(|| parsed.as_array().cloned())
            .ok_or("回應裡找不到模型清單（沒有 data／models 陣列）")?;
        let mut ids: Vec<String> = list
            .iter()
            .filter_map(|item| {
                item.get("id")
                    .or_else(|| item.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return Err("端點回了一個空的模型清單".into());
        }
        Ok(ids)
    })
    .await
    .map_err(|e| format!("測試連線的工作炸了：{e}"))?
}

// ─────────────────────────── 技能 ───────────────────────────

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub path: String,
    pub name: String,
    pub description: String,
    /// `user`（使用者級）／`project`（工作區）
    pub scope: String,
    pub exposed: bool,
    /// frontmatter 的 `disable-model-invocation`：只能手動 `/skill:name`
    pub manual_only: bool,
}

/// 讀 `SKILL.md` 的 frontmatter（只認 name／description／disable-model-invocation）
fn parse_skill(path: &Path) -> Option<(String, String, bool)> {
    let text = fs::read_to_string(path).ok()?;
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut name = String::new();
    let mut description = String::new();
    let mut manual_only = false;
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim_matches('\'');
        match key.trim() {
            "name" => name = value.to_string(),
            "description" => description = value.to_string(),
            "disable-model-invocation" => manual_only = value == "true",
            _ => {}
        }
    }
    if name.is_empty() {
        // 沒有 name 的 SKILL.md pi 不會載入，這裡也別列出來騙人
        return None;
    }
    Some((name, description, manual_only))
}

/// 找 root 底下的技能：`<root>/*/SKILL.md`（標準形式）與 `<root>/*.md`（獨立形式）
fn collect_skills(
    root: &Path,
    scope: &str,
    out: &mut Vec<(PathBuf, String, String, bool, String)>,
) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            let skill = path.join("SKILL.md");
            if skill.is_file() {
                if let Some((name, description, manual_only)) = parse_skill(&skill) {
                    out.push((skill, name, description, manual_only, scope.to_string()));
                }
            }
            continue;
        }
        // 獨立 Markdown 形式（`<root>/*.md`，`SKILL.md` 本身不算）
        if path.extension().and_then(|e| e.to_str()) == Some("md") {
            let is_skill_md = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case("SKILL.md"))
                .unwrap_or(false);
            if !is_skill_md {
                if let Some((name, description, manual_only)) = parse_skill(&path) {
                    out.push((path, name, description, manual_only, scope.to_string()));
                }
            }
        }
    }
}

fn read_skills(settings: &Value, workspace: Option<&Path>) -> Vec<SkillInfo> {
    let entries: Vec<String> = settings
        .get("skills")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut found: Vec<(PathBuf, String, String, bool, String)> = Vec::new();
    collect_skills(&agent_dir().join("skills"), "user", &mut found);
    // `~/.agents/skills`（Agent Skills 標準位置）
    collect_skills(
        &home_dir().join(".agents").join("skills"),
        "user",
        &mut found,
    );
    if let Some(workspace) = workspace {
        collect_skills(&workspace.join(".pi").join("skills"), "project", &mut found);
        collect_skills(
            &workspace.join(".agents").join("skills"),
            "project",
            &mut found,
        );
    }
    // settings 有列、但不在上面幾個自動發現位置的（例如 pi 套件帶的）也補進來
    for entry in &entries {
        let Some(path) = resolve_entry(entry) else {
            continue;
        };
        if !path.is_file() || !path.to_string_lossy().ends_with("SKILL.md") {
            continue;
        }
        if let Some((name, description, manual_only)) = parse_skill(&path) {
            found.push((path, name, description, manual_only, "user".to_string()));
        }
    }

    let mut out: Vec<SkillInfo> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (path, name, description, manual_only, scope) in found {
        let key = normalize(&path);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        // 明確 `-` 過的 → 關；寫了 `+` 或沒寫 → 開（設定檔的 `-` 才是真的關，光刪條目會被自動發現載回來）
        let exposed = toggle_state(&entries, &path) != Some(false);
        out.push(SkillInfo {
            path: path.to_string_lossy().to_string(),
            name,
            description,
            scope,
            exposed,
            manual_only,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[tauri::command]
pub fn set_skill_exposed(path: String, exposed: bool) -> Result<(), String> {
    let target = PathBuf::from(&path);
    let file = settings_path();
    let mut root = read_json(&file)?;
    let obj = root.as_object_mut().ok_or("settings.json 不是物件")?;
    let mut entries: Vec<String> = obj
        .get("skills")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    set_toggle(&mut entries, &target, exposed);
    obj.insert(
        "skills".into(),
        Value::Array(entries.into_iter().map(Value::String).collect()),
    );
    write_json(&file, &root)
}

// ─────────────────────────── 擴展 ───────────────────────────

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionInfo {
    pub id: String,
    pub label: String,
    /// `builtin`（pi 內建）／`user`／`project`／`package`（npm 套件提供的）
    pub scope: String,
    pub enabled: bool,
    /// 能不能在 UI 刪掉（內建的只能停用）
    pub removable: bool,
    /// 套件擴展才有：來源（`npm:context-mode`），UI 拿來分組
    pub package_source: Option<String>,
    /// 粗分類：`builtin`／`extension`（hook、工具、context 一起）／`tui`（只影響 TUI 畫面的）／`package`
    pub kind: String,
}

/// 粗分「這個擴展在 GUI 裡有没有作用」：只 import TUI 的東西一律是 TUI 專用。
/// hook、context 注入、工具註冊都是 agent 側，GUI 一樣跑得到。
fn extension_kind(path: &Path) -> &'static str {
    if !path.is_file() {
        return "extension";
    }
    match fs::read_to_string(path) {
        Ok(text) if text.contains("pi-tui") => "tui",
        _ => "extension",
    }
}

/// 簡單的 glob 匹配（pi 資源過濾只用到 `*` 與 `**`，不值得為它拉一顆 crate）
///
/// `*` 不跨 `/`，`**` 跨；大小寫照典型 glob 慣例（Windows 上 pi 本身也是照字面比）
fn glob_match(pattern: &str, name: &str) -> bool {
    fn walk(p: &[u8], n: &[u8]) -> bool {
        if p.is_empty() {
            return n.is_empty();
        }
        if p.len() >= 2 && p[0] == b'*' && p[1] == b'*' {
            // `**` 吞掉任意（含 `/`），後面可接 `/`
            let rest = if p.len() > 2 && p[2] == b'/' {
                &p[3..]
            } else {
                &p[2..]
            };
            if walk(rest, n) {
                return true;
            }
            return (0..n.len()).any(|i| walk(rest, &n[i + 1..]));
        }
        if p[0] == b'*' {
            let rest = &p[1..];
            if walk(rest, n) {
                return true;
            }
            // `*` 不跨 `/`
            for i in 0..n.len() {
                if n[i] == b'/' {
                    break;
                }
                if walk(rest, &n[i + 1..]) {
                    return true;
                }
            }
            return false;
        }
        if n.is_empty() || p[0] != n[0] {
            return false;
        }
        walk(&p[1..], &n[1..])
    }
    walk(pattern.as_bytes(), name.as_bytes())
}

/// `npm:@scope/pkg@1.2.3` → `@scope/pkg`（版本不影響安裝路徑）
fn npm_name(source: &str) -> Option<&str> {
    let name = source.strip_prefix("npm:")?;
    match name.rfind('@') {
        Some(at) if at > 0 => Some(&name[..at]),
        _ => Some(name),
    }
}

/// 把 `packages` 的來源解析成實際目錄（只支援 npm 與相對路徑；git／URL 太難定位，放棄）
pub(crate) fn package_root(source: &str, settings_dir: &Path) -> Option<PathBuf> {
    let source = source.trim_start_matches(['+', '-']);
    if let Some(name) = npm_name(source) {
        let path = agent_dir().join("npm/node_modules").join(name);
        return path.is_dir().then_some(path);
    }
    if source.contains("://") || source.starts_with("git:") {
        return None;
    }
    let path = if Path::new(source).is_absolute() {
        PathBuf::from(source)
    } else {
        settings_dir.join(source)
    };
    path.is_dir().then_some(path)
}

/// 套件提供的 extension 相對路徑（`pi.extensions` 沒寫就掃 `extensions/` 目錄）
/// `npm:pi-subagents@0.90.0` → `pi-subagents`（版本不是名字，排在擴展清單裡沒人看得出來）。
/// scoped 套件開頭那個 `@` 不能切；尾巴不像版本（含 `/` 或不是數字起頭）就不動。
fn strip_npm_version(spec: &str) -> String {
    if let Some(index) = spec.rfind('@') {
        if index > 0 {
            let tail = &spec[index + 1..];
            let looks_version = !tail.is_empty()
                && !tail.contains('/')
                && tail
                    .starts_with(|c: char| c.is_ascii_digit() || c == 'v' || c == '^' || c == '~');
            if looks_version {
                return spec[..index].to_string();
            }
        }
    }
    spec.to_string()
}

pub(crate) fn package_extensions(root: &Path) -> Vec<String> {
    let manifest = read_json(&root.join("package.json")).ok();
    let declared: Vec<String> = manifest
        .as_ref()
        .and_then(|value| value.get("pi"))
        .and_then(|pi| pi.get("extensions"))
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(|entry| entry.trim_start_matches("./").to_string())
                .filter(|entry| !entry.contains('*'))
                .collect()
        })
        .unwrap_or_default();
    if !declared.is_empty() {
        return declared;
    }
    // 沒 manifest：雨套掃 `extensions/*.ts|js`（pi 的套件發現規則）
    let mut out = Vec::new();
    if let Ok(listing) = fs::read_dir(root.join("extensions")) {
        for entry in listing.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ok = matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("ts") | Some("js") | Some("mjs")
            );
            if ok {
                out.push(format!(
                    "extensions/{}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        }
    }
    out.sort();
    out
}

/// 套件條目的 `extensions` 過濾清單決定這個檔載不載入
fn package_entry_enabled(filters: Option<&Vec<String>>, rel: &str) -> bool {
    let Some(filters) = filters else {
        return true; // 省略＝manifest 全載入
    };
    if filters.is_empty() {
        return false; // `[]` ＝一個都不載
    }
    // 只有排除條目（`-`／`!`）＝其餘照 manifest 全載入；有 include 才變成白名單
    let has_include = filters
        .iter()
        .any(|entry| !entry.starts_with('-') && !entry.starts_with('!'));
    let mut enabled = has_include;
    for entry in filters {
        if let Some(pattern) = entry.strip_prefix('!') {
            if glob_match(pattern, rel) {
                enabled = false;
            }
        } else if let Some(pattern) = entry.strip_prefix('+') {
            if pattern == rel {
                enabled = true;
            }
        } else if let Some(pattern) = entry.strip_prefix('-') {
            if pattern == rel {
                enabled = false;
            }
        } else if glob_match(entry, rel) {
            enabled = true;
        }
    }
    enabled
}

/// 開關套件提供的擴展：寫回該 package 條目的 `extensions` 過濾清單
///
/// pi 的語意（`docs/packages.md`）：省略＝全載入、`[]`＝不載、`-path` 精確排除、
/// `+path` 精確加入、`!pattern` glob 排除。所以「關掉一顆」＝加一條 `-rel`，
/// 「開回來」＝拿掉那條；清單空了就把鍵刪掉（回到全載入）。
fn set_package_extension(
    root: &mut Value,
    source: &str,
    rel: &str,
    enabled: bool,
) -> Result<(), String> {
    let obj = root.as_object_mut().ok_or("settings.json 不是物件")?;
    let packages = obj
        .entry("packages")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or("settings.json 的 packages 不是陣列")?;
    let index = packages
        .iter()
        .position(|pkg| match pkg {
            Value::String(entry) => entry.trim_start_matches(['+', '-']) == source,
            Value::Object(map) => map.get("source").and_then(Value::as_str) == Some(source),
            _ => false,
        })
        .ok_or_else(|| format!("settings.json 的 packages 裡找不到「{source}」"))?;
    // 字串形式（`"npm:xxx"`）先升成物件，不然沒地方放過濾清單
    if packages[index].is_string() {
        let original = packages[index].as_str().unwrap_or_default().to_string();
        packages[index] = json!({ "source": original });
    }
    let entry = packages[index]
        .as_object_mut()
        .ok_or("package 條目不是物件")?;
    let mut filters: Vec<String> = entry
        .get("extensions")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let exclude = format!("-{rel}");
    let include = format!("+{rel}");
    if enabled {
        filters.retain(|entry| entry != &exclude);
    } else if !filters.iter().any(|entry| entry == &exclude) {
        filters.retain(|entry| entry != &include);
        filters.push(exclude);
    }
    if filters.is_empty() {
        entry.remove("extensions");
    } else {
        entry.insert(
            "extensions".into(),
            Value::Array(filters.into_iter().map(Value::String).collect()),
        );
    }
    Ok(())
}

fn read_extensions(settings: &Value, workspace: Option<&Path>) -> Vec<ExtensionInfo> {
    let entries: Vec<String> = settings
        .get("extensions")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut out: Vec<ExtensionInfo> = Vec::new();
    for name in BUILTIN_EXTENSIONS {
        let id = format!("builtin:{name}");
        // 後面的條目蓋前面的：預設開，`-builtin:x` 關
        let mut enabled = true;
        for entry in &entries {
            if let Some(rest) = entry
                .trim_start_matches(['+', '-'])
                .strip_prefix("builtin:")
            {
                if rest == name {
                    enabled = !entry.starts_with('-');
                }
            }
        }
        out.push(ExtensionInfo {
            id,
            label: format!("內建 {name}"),
            scope: "builtin".into(),
            enabled,
            removable: false,
            package_source: None,
            kind: "builtin".into(),
        });
    }

    for entry in &entries {
        if entry.contains("builtin:") {
            continue;
        }
        let Some(path) = resolve_entry(entry) else {
            continue;
        };
        if !path.exists() {
            continue;
        }
        let enabled = entry_state(entry).unwrap_or(true);
        out.push(ExtensionInfo {
            id: path.to_string_lossy().to_string(),
            label: path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string()),
            scope: "user".into(),
            enabled,
            removable: true,
            package_source: None,
            kind: extension_kind(&path).into(),
        });
    }

    // 工作區的 `extensions/`：信任後 pi 會自己掃，列出來給人看／關掉
    if let Some(workspace) = workspace {
        let dir = workspace.join("extensions");
        if let Ok(listing) = fs::read_dir(&dir) {
            let mut files: Vec<PathBuf> = listing
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .filter(|path| {
                    matches!(
                        path.extension().and_then(|e| e.to_str()),
                        Some("ts") | Some("js") | Some("mjs")
                    )
                })
                .collect();
            files.sort();
            for path in files {
                if out
                    .iter()
                    .any(|item| normalize(Path::new(&item.id)) == normalize(&path))
                {
                    continue;
                }
                let enabled = toggle_state(&entries, &path) != Some(false);
                out.push(ExtensionInfo {
                    label: path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.to_string_lossy().to_string()),
                    id: path.to_string_lossy().to_string(),
                    scope: "project".into(),
                    enabled,
                    removable: true,
                    package_source: None,
                    kind: extension_kind(&path).into(),
                });
            }
        }
    }

    // npm 套件提供的擴展（`packages` 條目）。hook 類、context-mode 這種都掛在這裡，
    // 不在 `settings.extensions` 陣列裡 —— 不列出來的話 UI 根本看不到、也無從開關。
    let settings_dir = settings_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    if let Some(packages) = settings.get("packages").and_then(Value::as_array) {
        for pkg in packages {
            let (source, filters) = match pkg {
                Value::String(source) => (source.clone(), None),
                Value::Object(obj) => {
                    let Some(source) = obj.get("source").and_then(Value::as_str) else {
                        continue;
                    };
                    let filters = obj.get("extensions").and_then(Value::as_array).map(|list| {
                        list.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect::<Vec<_>>()
                    });
                    (source.to_string(), filters)
                }
                _ => continue,
            };
            let Some(root) = package_root(&source, &settings_dir) else {
                continue;
            };
            // 名稱用套件名（`npm:@upstash/context7-pi` → `@upstash/context7-pi`），
            // 不然整排都是 `index.ts`／`index.js`，看不出是哪一家的；一個套件有
            // 多支擴展才附檔名區分。
            let package_name = strip_npm_version(source.strip_prefix("npm:").unwrap_or(&source));
            let rels = package_extensions(&root);
            let multi = rels.len() > 1;
            for rel in rels {
                let file = Path::new(&rel)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| rel.clone());
                let label = if multi {
                    format!("{package_name} · {file}")
                } else {
                    package_name.clone()
                };
                out.push(ExtensionInfo {
                    id: format!("package:{source}::{rel}"),
                    label,
                    scope: "package".into(),
                    enabled: package_entry_enabled(filters.as_ref(), &rel),
                    removable: false,
                    package_source: Some(source.clone()),
                    kind: "package".into(),
                });
            }
        }
    }

    out
}

#[tauri::command]
pub fn set_extension_enabled(id: String, enabled: bool) -> Result<(), String> {
    let file = settings_path();
    let mut root = read_json(&file)?;
    // 套件擴展走 packages 的過濾清單，跟 `extensions` 陣列不同一條路
    if let Some(rest) = id.strip_prefix("package:") {
        let (source, rel) = rest
            .split_once("::")
            .ok_or("套件擴展的 id 格式不對（應該是 package:<source>::<路徑>）")?;
        set_package_extension(&mut root, source, rel, enabled)?;
        return write_json(&file, &root);
    }
    let obj = root.as_object_mut().ok_or("settings.json 不是物件")?;
    let mut entries: Vec<String> = obj
        .get("extensions")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    if let Some(name) = id.strip_prefix("builtin:") {
        // 內建的用 `builtin:<name>`；先把同名的舊條目清掉再視情況寫 `-`
        entries.retain(|entry| {
            entry
                .trim_start_matches(['+', '-'])
                .strip_prefix("builtin:")
                .map(|rest| rest != name)
                .unwrap_or(true)
        });
        if !enabled {
            entries.push(format!("-builtin:{name}"));
        }
    } else {
        set_toggle(&mut entries, Path::new(&id), enabled);
    }

    obj.insert(
        "extensions".into(),
        Value::Array(entries.into_iter().map(Value::String).collect()),
    );
    write_json(&file, &root)
}

// ─────────────────────────── MCP ───────────────────────────

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInfo {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub url: String,
    pub env: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub description: String,
    pub enabled: bool,
    /// `exposure` 或整台 `toolExposure` 設成 hidden：連上了但不給 Agent 看工具
    pub hidden: bool,
}

fn read_mcp_servers() -> Vec<McpServerInfo> {
    let Ok(root) = read_json(&mcp_path()) else {
        return Vec::new();
    };
    let Some(map) = root.get("mcpServers").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out: Vec<McpServerInfo> = map
        .iter()
        .map(|(name, server)| McpServerInfo {
            name: name.clone(),
            command: server
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            args: server
                .get("args")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            url: server
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            env: string_map(server.get("env")),
            headers: string_map(server.get("headers")),
            description: server
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            enabled: server
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            hidden: server.get("exposure").and_then(Value::as_str) == Some("hidden"),
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    value
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|text| (key.clone(), text.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInput {
    pub name: String,
    /// `stdio` 或 `http`
    pub transport: String,
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    pub url: Option<String>,
    pub env: Option<BTreeMap<String, String>>,
    pub headers: Option<BTreeMap<String, String>>,
    pub description: Option<String>,
    pub enabled: Option<bool>,
    pub hidden: Option<bool>,
    pub original_name: Option<String>,
}

#[tauri::command]
pub fn save_mcp_server(input: McpServerInput) -> Result<(), String> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err("伺服器名稱不能空白".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("伺服器名稱只能用英文字母、數字、`_`、`-`（pi 的規定）".into());
    }
    let path = mcp_path();
    let mut root = read_json(&path)?;
    let obj = root.as_object_mut().ok_or("mcp.json 不是物件")?;
    if !obj.contains_key("mcpServers") {
        obj.insert("mcpServers".into(), Value::Object(Map::new()));
    }
    let servers = obj
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
        .ok_or("mcpServers 不是物件")?;

    // 改名：舊鍵先搬過來（保留 oauth／timeout 那些不認得的欄位）
    let previous_name = input.original_name.as_deref().unwrap_or(name);
    let mut entry = if previous_name != name {
        servers.remove(previous_name)
    } else {
        servers.get(name).cloned()
    }
    .unwrap_or_else(|| Value::Object(Map::new()));
    let entry_obj = entry.as_object_mut().ok_or("這個伺服器的設定不是物件")?;

    // 傳輸方式換了就把另一邊的鍵清掉，不然 stdio／http 兩套欄位混在一起
    if input.transport == "http" {
        entry_obj.remove("command");
        entry_obj.remove("args");
        entry_obj.remove("cwd");
        let url = input.url.unwrap_or_default();
        let url = url.trim().to_string();
        if url.is_empty() {
            return Err("HTTP 模式要填 URL".into());
        }
        entry_obj.insert("url".into(), json!(url));
    } else {
        entry_obj.remove("url");
        let command = input.command.unwrap_or_default();
        let command = command.trim().to_string();
        if command.is_empty() {
            return Err("stdio 模式要填啟動指令".into());
        }
        if command.contains(' ') {
            return Err("`command` 只放執行檔，參數請放 args".into());
        }
        entry_obj.insert("command".into(), json!(command));
        let args = input.args.unwrap_or_default();
        let args: Vec<Value> = args
            .into_iter()
            .filter(|arg| !arg.trim().is_empty())
            .map(|arg| json!(arg))
            .collect();
        if args.is_empty() {
            entry_obj.remove("args");
        } else {
            entry_obj.insert("args".into(), Value::Array(args));
        }
    }

    for (key, map) in [("env", input.env), ("headers", input.headers)] {
        match map {
            Some(map) if !map.is_empty() => {
                entry_obj.insert(
                    key.into(),
                    Value::Object(map.into_iter().map(|(k, v)| (k, json!(v))).collect()),
                );
            }
            _ => {
                entry_obj.remove(key);
            }
        }
    }

    match input.description.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => {
            entry_obj.insert("description".into(), json!(text));
        }
        _ => {
            entry_obj.remove("description");
        }
    }

    entry_obj.insert("enabled".into(), json!(input.enabled.unwrap_or(true)));
    if input.hidden.unwrap_or(false) {
        entry_obj.insert("exposure".into(), json!("hidden"));
    } else {
        entry_obj.remove("exposure");
    }

    servers.insert(name.to_string(), entry);
    write_json(&path, &root)
}

#[tauri::command]
pub fn delete_mcp_server(name: String) -> Result<(), String> {
    let path = mcp_path();
    let mut root = read_json(&path)?;
    let Some(servers) = root.get_mut("mcpServers").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    if servers.remove(&name).is_none() {
        return Err(format!("mcp.json 裡沒有「{name}」"));
    }
    write_json(&path, &root)
}

/// 只切換開關（不重寫整筆設定）
#[tauri::command]
pub fn set_mcp_enabled(name: String, enabled: bool) -> Result<(), String> {
    let path = mcp_path();
    let mut root = read_json(&path)?;
    let server = root
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
        .and_then(|servers| servers.get_mut(&name))
        .ok_or_else(|| format!("mcp.json 裡沒有「{name}」"))?;
    let obj = server.as_object_mut().ok_or("這個伺服器的設定不是物件")?;
    obj.insert("enabled".into(), json!(enabled));
    write_json(&path, &root)
}

// ─────────────────────────── 一次讀全部 ───────────────────────────

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct CapPaths {
    pub models: String,
    pub settings: String,
    pub mcp: String,
    pub agent_dir: String,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub providers: Vec<ProviderInfo>,
    pub skills: Vec<SkillInfo>,
    pub extensions: Vec<ExtensionInfo>,
    pub mcp_servers: Vec<McpServerInfo>,
    /// Agent 工具開關（settings.json 的 `defaultTools`）
    pub tools: Vec<crate::tools::ToolInfo>,
    pub paths: CapPaths,
}

#[tauri::command]
pub fn read_capabilities(workspace: Option<String>) -> Result<Capabilities, String> {
    let settings = read_json(&settings_path()).unwrap_or_else(|_| Value::Object(Map::new()));
    let models = read_json(&models_path()).unwrap_or_else(|_| Value::Object(Map::new()));
    let workspace_path = workspace
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(PathBuf::from);

    Ok(Capabilities {
        providers: read_providers(&models),
        skills: read_skills(&settings, workspace_path.as_deref()),
        extensions: read_extensions(&settings, workspace_path.as_deref()),
        mcp_servers: read_mcp_servers(),
        tools: crate::tools::read_for_capabilities(workspace_path.as_deref()),
        paths: CapPaths {
            models: models_path().to_string_lossy().to_string(),
            settings: settings_path().to_string_lossy().to_string(),
            mcp: mcp_path().to_string_lossy().to_string(),
            agent_dir: agent_dir().to_string_lossy().to_string(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 金鑰永遠不該整把吐出去（前端是 webview，不是保險箱）
    #[test]
    fn mask_key_only_leaks_four() {
        assert_eq!(mask_key(""), "");
        assert_eq!(mask_key("   "), "");
        assert_eq!(mask_key("sk-1234567890abcd"), "…abcd");
        assert_eq!(mask_key("abc"), "…abc");
    }

    /// 解析真實的 models.json：每個 provider 都要有 baseUrl/api，模型至少一個
    #[test]
    fn parses_real_models_json() {
        let Ok(root) = read_json(&models_path()) else {
            return; // 這台機器沒有 models.json 就沒得驗
        };
        let providers = read_providers(&root);
        for provider in &providers {
            assert!(!provider.name.is_empty());
            assert!(
                !provider.base_url.is_empty(),
                "{} 沒 baseUrl",
                provider.name
            );
            assert!(!provider.api.is_empty(), "{} 沒 api", provider.name);
            // 有金鑰的話只能看到遮罩
            assert!(provider.key_hint.is_empty() || provider.key_hint.starts_with('…'));
            assert!(provider.key_hint.chars().count() <= 5);
        }
    }

    /// `+`／`-` 的語意：最後一條贏
    #[test]
    fn toggle_state_last_wins() {
        let path = agent_dir().join("skills").join("demo").join("SKILL.md");
        let abs = normalize(&path);
        let minus = format!("-{abs}");
        let plus = format!("+{abs}");
        assert_eq!(toggle_state(&[], &path), None);
        assert_eq!(toggle_state(&[minus.clone()], &path), Some(false));
        assert_eq!(toggle_state(&[minus.clone(), plus], &path), Some(true));
        // `!` 只是「本回合先關」，不是永久設定，這裡不當成 false
        let bang = format!("!{abs}");
        assert_eq!(toggle_state(&[bang], &path), None);
    }

    /// 掃真實的技能目錄：不能 panic，抓到的每一筆都要有名字
    #[test]
    fn collects_real_skills() {
        let mut found: Vec<(PathBuf, String, String, bool, String)> = Vec::new();
        collect_skills(&agent_dir().join("skills"), "user", &mut found);
        collect_skills(
            &home_dir().join(".agents").join("skills"),
            "user",
            &mut found,
        );
        for (path, name, _, _, scope) in &found {
            assert!(path.is_file(), "{} 不是檔案", path.display());
            assert!(!name.is_empty(), "{} 沒解析到 name", path.display());
            assert_eq!(scope, "user");
        }
    }

    /// MCP 名稱的合法性檢查跟 pi 一致（存檔會被擋）
    #[test]
    fn rejects_bad_mcp_names() {
        let ok = "context7";
        let bad = "有中文";
        assert!(ok
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
        assert!(!bad
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    }

    /// 讀真實的 mcp.json：每台都要有名稱，且 stdio 有 command 或 http 有 url
    #[test]
    fn parses_real_mcp_json() {
        for server in read_mcp_servers() {
            assert!(!server.name.is_empty());
            assert!(
                !server.command.is_empty() || !server.url.is_empty(),
                "{} 既沒 command 也沒 url",
                server.name
            );
        }
    }

    /// 進階設定：有值就寫、留空就刪；`thinkingLevelMap` 只有 xhigh／max 才寫字串
    #[test]
    fn apply_model_config_writes_and_clears() {
        let mut model = Map::new();
        model.insert("id".into(), json!("local-7b"));
        model.insert("seed_note".into(), json!("keep me"));

        let input = ModelConfigInput {
            provider: "local".into(),
            id: "local-7b".into(),
            context_window: Some(131072),
            max_tokens: Some(8192),
            reasoning: true,
            vision: true,
            thinking_levels: vec!["off".into(), "low".into(), "medium".into(), "xhigh".into()],
            temperature: Some(0.6),
            top_p: Some(0.95),
            top_k: Some(40.0),
            min_p: Some(0.05),
            presence_penalty: Some(0.1),
            repetition_penalty: Some(1.05),
        };
        apply_model_config(&mut model, &input);

        assert_eq!(model.get("contextWindow"), Some(&json!(131072)));
        assert_eq!(model.get("maxTokens"), Some(&json!(8192)));
        assert_eq!(model.get("reasoning"), Some(&json!(true)));
        assert_eq!(model.get("input"), Some(&json!(["text", "image"])));
        // 不相干的鍵不能被吃掉
        assert_eq!(model.get("seed_note"), Some(&json!("keep me")));
        assert_eq!(model.get("id"), Some(&json!("local-7b")));

        let map = model
            .get("thinkingLevelMap")
            .and_then(Value::as_object)
            .unwrap();
        assert_eq!(map.get("xhigh"), Some(&json!("xhigh")));
        assert_eq!(map.get("max"), Some(&Value::Null));
        assert!(map.get("off").is_none(), "off 一律開放，不該寫 null");
        assert_eq!(map.get("high"), Some(&Value::Null));

        let params = model
            .get("samplingParams")
            .and_then(Value::as_object)
            .unwrap();
        assert_eq!(params.get("temperature"), Some(&json!(0.6)));
        assert_eq!(params.get("top_k"), Some(&json!(40)));
        assert_eq!(params.get("repetition_penalty"), Some(&json!(1.05)));

        // 全部留空＝把那幾個鍵拿掉（回落 pi 預設）
        let empty = ModelConfigInput {
            provider: "local".into(),
            id: "local-7b".into(),
            ..Default::default()
        };
        apply_model_config(&mut model, &empty);
        for key in [
            "contextWindow",
            "maxTokens",
            "reasoning",
            "input",
            "thinkingLevelMap",
            "samplingParams",
        ] {
            assert!(model.get(key).is_none(), "{key} 應該被移除");
        }
        assert_eq!(model.get("seed_note"), Some(&json!("keep me")));
    }

    /// 只改一顆 sampling 參數時，其他手動加的（例如 seed）要留著
    #[test]
    fn apply_model_config_keeps_foreign_sampling() {
        let mut model = Map::new();
        model.insert(
            "samplingParams".into(),
            json!({ "seed": 42, "temperature": 1.0 }),
        );
        let input = ModelConfigInput {
            provider: "local".into(),
            id: "local-7b".into(),
            temperature: Some(0.2),
            ..Default::default()
        };
        apply_model_config(&mut model, &input);
        let params = model
            .get("samplingParams")
            .and_then(Value::as_object)
            .unwrap();
        assert_eq!(params.get("seed"), Some(&json!(42)));
        assert_eq!(params.get("temperature"), Some(&json!(0.2)));
    }

    /// 套件擴展的名稱要用套件名（`@upstash/context7-pi`），不能整排都是 `index.ts`
    #[test]
    fn package_extensions_use_package_names() {
        let Ok(caps) = read_capabilities(None) else {
            return; // 讀不到設定檔就沒得驗
        };
        let packages: Vec<_> = caps
            .extensions
            .iter()
            .filter(|ext| ext.scope == "package")
            .collect();
        if packages.is_empty() {
            return; // 這台機器沒裝 npm 套件擴展
        }
        for ext in &packages {
            eprintln!("LABEL[{}] = {}", ext.scope, ext.label);
        }
        for ext in packages {
            assert!(
                !ext.label.ends_with(".ts") && !ext.label.ends_with(".js"),
                "{} 的名稱還是檔名：{}",
                ext.id,
                ext.label
            );
        }
    }

    fn scope(patterns: &[&str]) -> Vec<String> {
        patterns.iter().map(|p| p.to_string()).collect()
    }

    /// 刪供應商：只收 `name/...`，其他家一字不動
    #[test]
    fn drop_provider_prunes_only_that_provider() {
        let patterns = scope(&[
            "local-47831/Qwen4-35B-A3B-UD-Q4_K_XL",
            "opencode-go/deepseek-v4.1-flash",
            "opencode-go/*",
            "gpt-6-luna",
            "openai/gpt-6-luna:high",
        ]);
        let next = apply_scope_edit(&patterns, ScopeEdit::DropProvider("local-47831"));
        assert_eq!(
            next,
            scope(&[
                "opencode-go/deepseek-v4.1-flash",
                "opencode-go/*",
                "gpt-6-luna",
                "openai/gpt-6-luna:high"
            ])
        );
    }

    /// 名字大小寫不同也算同一家（pi 的 minimatch 不分大小寫）
    #[test]
    fn drop_provider_ignores_case() {
        let patterns = scope(&["Local-47831/Qwen4-35B-A3B-UD-Q4_K_XL"]);
        assert!(apply_scope_edit(&patterns, ScopeEdit::DropProvider("local-47831")).is_empty());
    }

    /// 砍模型：只收「明確指名」那幾顆，glob 與裸 id 不碰
    #[test]
    fn drop_models_keeps_globs_and_bare_ids() {
        let patterns = scope(&[
            "ninfer-89/a",
            "ninfer-89/b:high",
            "ninfer-89/*",
            "b",
            "other/b",
        ]);
        let gone = scope(&["b"]);
        let next = apply_scope_edit(
            &patterns,
            ScopeEdit::DropModels {
                provider: "ninfer-89",
                gone: &gone,
            },
        );
        assert_eq!(
            next,
            scope(&["ninfer-89/a", "ninfer-89/*", "b", "other/b"])
        );
    }

    /// 改名：`from/...` 換成 `to/...`，思考檔位與 id 原樣保留
    #[test]
    fn rename_provider_rewrites_prefix() {
        let patterns = scope(&["old/x", "old/y:high", "another/x"]);
        let next = apply_scope_edit(
            &patterns,
            ScopeEdit::RenameProvider {
                from: "old",
                to: "new",
            },
        );
        assert_eq!(next, scope(&["new/x", "new/y:high", "another/x"]));
    }

    /// 真的動檔案：刪供應商要同時收起 scoped models 殘留，並清掉指向它的預設模型
    #[test]
    fn sync_model_scope_rewrites_real_settings_file() {
        let dir = std::env::temp_dir().join(format!("pi-desktop-scope-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("建立測試資料夾");
        let path = dir.join("settings.json");
        let before = json!({
            "enabledModels": [
                "local-47831/Qwen4-35B-A3B-UD-Q4_K_XL",
                "opencode-go/deepseek-v4.1-flash"
            ],
            "defaultProvider": "local-47831",
            "defaultModel": "Qwen4-35B-A3B-UD-Q4_K_XL",
            "theme": "pi-dark"
        });
        fs::write(&path, serde_json::to_string_pretty(&before).unwrap()).expect("寫測試設定");

        sync_model_scope_at(&path, ScopeEdit::DropProvider("local-47831")).expect("應該清得掉");

        let after = read_json(&path).expect("讀回設定");
        assert_eq!(
            after.get("enabledModels"),
            Some(&json!(["opencode-go/deepseek-v4.1-flash"]))
        );
        // 預設模型指向被刪的 provider：兩個鍵都要收掉，pi 才會回落自己的預設
        assert!(after.get("defaultProvider").is_none());
        assert!(after.get("defaultModel").is_none());
        // 其他設定一個都不能少
        assert_eq!(after.get("theme"), Some(&json!("pi-dark")));

        // 再跑一次不可以又改一遍（沒變就不寫）
        let stamp = fs::metadata(&path).and_then(|meta| meta.modified()).expect("mtime");
        sync_model_scope_at(&path, ScopeEdit::DropProvider("local-47831")).expect("應該沒事");
        let again = fs::metadata(&path).and_then(|meta| meta.modified()).expect("mtime");
        assert_eq!(stamp, again, "沒有變更就不該重寫 settings.json");

        let _ = fs::remove_dir_all(&dir);
    }
}
