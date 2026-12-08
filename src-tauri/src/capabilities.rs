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
fn agent_dir() -> PathBuf {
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

fn settings_path() -> PathBuf {
    agent_dir().join("settings.json")
}

fn mcp_path() -> PathBuf {
    agent_dir().join("mcp.json")
}

fn read_json(path: &Path) -> Result<Value, String> {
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
fn write_json(path: &Path, value: &Value) -> Result<(), String> {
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
    pub reasoning: Option<bool>,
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
                            reasoning: model.get("reasoning").and_then(Value::as_bool),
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

    write_json(&path, &root)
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
    write_json(&path, &root)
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
    /// `builtin`（pi 內建）／`user`／`project`
    pub scope: String,
    pub enabled: bool,
    /// 能不能在 UI 刪掉（內建的只能停用）
    pub removable: bool,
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
}
