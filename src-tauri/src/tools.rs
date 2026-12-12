//! Agent 工具開關：直接寫 pi `settings.json` 的 `defaultTools`，不在 GUI 另存一份。
//!
//! 開關語意照 `pi/docs/cli.md:132`：
//! - 空陣列／沒有這個鍵 → pi 內建預設（`read`／`bash`／`edit`／`write` 四支）
//! - 全是純名字 → 白名單，**整個替換**掉預設選集
//! - 全是 `+name`／`-name` → 在預設選集上增減，後面的覆蓋前面的
//!
//! 我們寫入時一律採用增量形式，而且把「預設開卻被關掉」的工具也寫成 `-name`，
//! 這樣從白名單模式切過來語意也不變（白名單外的工具在增量形式裡必須明寫 `-`）。
//!
//! 工具清單有兩個來源：pi 的內建工具（寫死在 `BUILTIN_TOOLS`，出處是 cli.md 的表）
//! 與擴展自己 `registerTool({ name: … })` 註冊的（掃擴展檔的原始碼，npm 套件的
//! 那批走 `packages` 條目），以及**執行期快照**（gate extension 在 `session_start` 用
//! `pi.getAllTools()` 寫的 `runtime-tools.json`）。
//!
//! 前兩個看不出「這支擴展被 `settings.packages` 關掉了」，也抓不到執行期才註冊／
//! Proxy 包出來的工具（`ctx_*`、`web_search`）—— 那只有 pi 自己知道。所以快照在的話
//! 就用它覆蓋：標「執行期有沒有這支」，快照裡多出來的就獨立補一條。
//! 掃不到的工具不會出現在清單裡，但也不會被動到。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::capabilities::{agent_dir, package_root, read_json, settings_path, write_json};

/// 內建工具：`(名字, 說明, 預設是否啟用)`。
/// 前三支之後的四支（grep／find／ls／powershell）與兩支 builtin extension 預設關閉。
const BUILTIN_TOOLS: &[(&str, &str, bool)] = &[
    ("read", "讀文字檔與支援的圖片", true),
    ("bash", "跑 shell 指令", true),
    ("edit", "對現有檔案做精確字串替換", true),
    ("write", "建立或覆寫檔案", true),
    ("grep", "搜尋檔案內容", false),
    ("find", "用 glob 找路徑", false),
    ("ls", "列目錄內容", false),
    ("powershell", "跑 PowerShell 指令（Windows）", false),
    (
        "codemode",
        "用 JavaScript 呼叫其他工具（builtin extension）",
        false,
    ),
    (
        "tool_search",
        "搜尋還沒宣告給模型的工具（builtin extension）",
        false,
    ),
];

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub name: String,
    pub label: String,
    pub description: String,
    /// `builtin`（pi 內建）／`extension`（擴展註冊的）／`runtime`（只出現在執行期快照）
    pub kind: String,
    pub enabled: bool,
    /// pi 沒被 `defaultTools` 改過時的狀態：UI 拿它標「預設」
    pub default_enabled: bool,
    /// 擴展工具來自哪個檔案／套件
    pub source: Option<String>,
    /// 執行期快照裡有這支嗎（`None` ＝ 根本沒有快照，UI 不顯示這個標記）
    pub runtime_loaded: Option<bool>,
    /// 快照的 `active` 裡有它嗎（＝模型這次真的看得到）
    pub runtime_active: Option<bool>,
}

/// gate extension 在 `session_start` 寫下的執行期快照（`runtime-tools.json`）
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSnapshot {
    pub written_at: Option<String>,
    pub workspace: Option<String>,
    /// 真的載入的工具（含 `exposure` 與來源套件）
    pub tools: Vec<RuntimeTool>,
    /// 這次實際宣告給模型的工具名
    pub active: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeTool {
    pub name: String,
    pub exposure: Option<String>,
    pub source: Option<String>,
    /// pi 自己寫的說明（舊版 extension 沒這欄，缺了就顯示空字串）
    pub description: Option<String>,
}

/// 快照目錄：**每顆會話一份**，由 `rpc_open_session` 用 `PI_DESKTOP_RUNTIME_FILE`
/// 告訴 extension 寫到哪裡（不然多工作區並行時最後寫的人會蓋掉別人的）。
///
/// 啟動時由 `lib.rs` 注入（那裡才有 `AppHandle`），所以這裡不需要參數；
/// 測試沒注入就用相容路徑（`~/.pi/agent/runtime-tools.json`）。
static RUNTIME_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn set_runtime_tools_dir(dir: PathBuf) {
    let _ = RUNTIME_DIR.set(dir);
}

fn legacy_runtime_tools_path() -> PathBuf {
    agent_dir().join("runtime-tools.json")
}

/// 讀最新的那份快照（多顆 pi 各寫各的，取最後寫入的那份）。
pub(crate) fn read_runtime_snapshot() -> Option<RuntimeSnapshot> {
    read_snapshot_from(RUNTIME_DIR.get().map(PathBuf::as_path), &legacy_runtime_tools_path())
}

/// 真正選檔的邏輯（抽出來才好測：不碰全域 `OnceLock`）。
fn read_snapshot_from(dir: Option<&Path>, legacy: &Path) -> Option<RuntimeSnapshot> {
    // 1) 新位置：每顆會話一份，取「最後寫入」的那份（那才是現在這一刻的真相）；
    //    這組沒東西才往下退，不要跟舊位置的檔案混在一起比時間 —— 舊檔放很久了，
    //    一混進來就可能拿一份早就過期的快照蓋掉新的。
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = dir {
        if let Ok(entries) = fs::read_dir(dir) {
            candidates.extend(
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|ext| ext == "json")),
            );
        }
    }
    candidates.sort_by_key(|path| std::cmp::Reverse(modified_ms(path)));

    // 2) 舊位置（升上來之前的世代）：只在找不到任何新快照時才看
    let mut legacy_candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = dir {
        if let Some(old) = dir.parent().map(|parent| parent.join("runtime-tools.json")) {
            legacy_candidates.push(old);
        }
    }
    legacy_candidates.push(legacy.to_path_buf());
    legacy_candidates.sort_by_key(|path| std::cmp::Reverse(modified_ms(path)));
    candidates.append(&mut legacy_candidates);

    for path in candidates {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(snapshot) = serde_json::from_str::<RuntimeSnapshot>(&text) else {
            continue;
        };
        // 空快照（一支工具都沒有）就當作沒有：那種情況退回靜態清單比較有意義
        if snapshot.tools.is_empty() {
            continue;
        }
        return Some(snapshot);
    }
    None
}

fn modified_ms(path: &Path) -> u128 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|dur| dur.as_millis())
        .unwrap_or(0)
}

/// 讀執行期快照（GUI 工具頁用它標「已載入／未載入」與快照時間）
#[tauri::command]
pub fn read_runtime_tools() -> Option<RuntimeSnapshot> {
    read_runtime_snapshot()
}

/// 這個工具名在 `defaultTools` 之後到底開不開。
fn compute_enabled(defaults: &[String], name: &str, default_on: bool) -> bool {
    if defaults.is_empty() {
        return default_on;
    }
    let delta = defaults
        .iter()
        .any(|entry| entry.starts_with('+') || entry.starts_with('-'));
    if !delta {
        // 白名單：沒列到的就是關
        return defaults.iter().any(|entry| entry == name);
    }
    // 增量：從預設值開始，後面的條目覆蓋前面的
    let mut state = default_on;
    for entry in defaults {
        if let Some(rest) = entry.strip_prefix('+') {
            if rest == name {
                state = true;
            }
        } else if let Some(rest) = entry.strip_prefix('-') {
            if rest == name {
                state = false;
            }
        }
    }
    state
}

fn default_tools(settings: &Value) -> Vec<String> {
    settings
        .get("defaultTools")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// 從擴展原始碼抓工具定義：`{ name: "…", label: "…", parameters: … }`。
///
/// 不能只找 `registerTool(`：pi-subagents 這種是先把工具寫成物件再傳進去
/// （`const tool = { name: "subagent", label, parameters, execute }` → `defineTool(tool)`），
/// registerTool 的括號裡只有變數名，掃不到。所以改成認「有 name + label + parameters
/// 三欄的物件」—— 這三欄凑在一起基本就是 pi 工具。
///
/// MCP SDK 的 `server.registerTool(name, { description, inputSchema }, cb)` 沒有
/// `label` 也沒有 `parameters`，天然被排除。
fn scan_registered_tools(source: &str) -> Vec<(String, String)> {
    if !source.contains("label:") || !source.contains("parameters") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (offset, _) in source.match_indices("name:") {
        // 從 `name:` 往後看 1500 字（label 常被長 description 推後面）；
        // 不往前看 —— 前一個工具的 label／parameters 會讓檢查誤通過
        let end = clamp_boundary(source, (offset + 1500).min(source.len()));
        let chunk = &source[offset..end];
        if !chunk.contains("label:") || !chunk.contains("parameters") {
            continue;
        }
        let Some(name) = string_field(chunk, "name") else {
            continue;
        };
        if name.is_empty()
            || name.len() > 64
            || !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        {
            continue;
        }
        let Some(label) = string_field(chunk, "label") else {
            continue;
        };
        if out.iter().any(|(existing, _)| existing == &name) {
            continue;
        }
        out.push((name, label));
    }
    out
}

/// 把索引推到字元邊界，避免中文檔名／註解把切片弄成非 UTF-8 邊界而 panic
fn clamp_boundary(text: &str, index: usize) -> usize {
    let mut at = index.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// 在片段裡找 `key: "值"`（也吃 `key : "值"` 與單引號）
fn string_field(chunk: &str, key: &str) -> Option<String> {
    let mut from = 0;
    while let Some(index) = chunk[from..].find(key) {
        let at = from + index;
        from = at + key.len();
        // 前後要是識別字邊界，別把 `toolName:` 當成 `name:`
        let before = chunk[..at].chars().next_back();
        if let Some(c) = before {
            if c.is_ascii_alphanumeric() || c == '_' {
                continue;
            }
        }
        let rest = chunk[from..].trim_start();
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let rest = rest.trim_start();
        let quote = rest.chars().next()?;
        if quote != '"' && quote != '\'' && quote != '`' {
            continue;
        }
        let body = &rest[quote.len_utf8()..];
        if let Some(end) = body.find(quote) {
            return Some(body[..end].to_string());
        }
    }
    None
}

/// 要掃的擴展檔：使用者 extensions／工作區 extensions／npm 套件宣告的那批
fn extension_files(workspace: Option<&Path>) -> Vec<(PathBuf, String)> {
    let mut out: Vec<(PathBuf, String)> = Vec::new();
    let agent = agent_dir();
    let settings_dir = settings_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let settings = read_json(&settings_path()).unwrap_or_else(|_| Value::Object(Map::new()));

    let mut dirs: Vec<(PathBuf, String)> = vec![
        (agent.join("extensions"), "extensions".to_string()),
        (agent.join("npm").join("node_modules"), String::new()),
    ];
    if let Some(workspace) = workspace {
        dirs.push((workspace.join("extensions"), "工作區".to_string()));
    }
    for (dir, label) in dirs {
        if label.is_empty() {
            continue; // node_modules 這層不直接掃，走下面的 packages
        }
        collect_files(&dir, 0, &label, &mut out);
    }

    if let Some(packages) = settings.get("packages").and_then(Value::as_array) {
        for pkg in packages {
            let source = match pkg {
                Value::String(source) => source.clone(),
                Value::Object(obj) => match obj.get("source").and_then(Value::as_str) {
                    Some(source) => source.to_string(),
                    None => continue,
                },
                _ => continue,
            };
            let Some(root) = package_root(&source, &settings_dir) else {
                continue;
            };
            let package_name = strip_package_version(&source);
            // 整套件掃（不是只掃 `pi.extensions` 宣告的那支入口）：pi-subagents 這種
            // bundle 把工具拆到 `bundle/chunk-*.js`，只掃入口檔永遠看不到。
            collect_files(&root, 0, &package_name, &mut out);
        }
    }
    out
}

/// 掃檔上限：npm 套件整個 `dist/` 也能很大，碰到壞套件不要讓面板卡死。
const MAX_TOOL_FILES: usize = 1200;

fn collect_files(dir: &Path, depth: usize, label: &str, out: &mut Vec<(PathBuf, String)>) {
    if depth > 6 || out.len() >= MAX_TOOL_FILES {
        return;
    }
    let Ok(listing) = fs::read_dir(dir) else {
        return;
    };
    for entry in listing.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if matches!(
                name.as_str(),
                "node_modules" | ".git" | "tests" | "test" | "__tests__"
            ) {
                continue;
            }
            collect_files(&path, depth + 1, label, out);
            continue;
        }
        let ok = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("ts") | Some("js") | Some("mjs")
        );
        if !ok {
            continue;
        }
        // 巨型 bundle 直接跳過（裡面的工具掃不完也沒意義）
        let small = fs::metadata(&path)
            .map(|meta| meta.len() <= 8 * 1024 * 1024)
            .unwrap_or(false);
        if small {
            out.push((path, label.to_string()));
        }
    }
}

/// `npm:pi-subagents@0.90.0` → `pi-subagents`（scoped 的開頭 `@` 不動）
fn strip_package_version(source: &str) -> String {
    let spec = source.strip_prefix("npm:").unwrap_or(source);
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

/// 目前所有工具（內建＋擴展），`enabled` 已經照 `defaultTools` 算好
fn collect(workspace: Option<&Path>) -> Vec<ToolInfo> {
    let settings = read_json(&settings_path()).unwrap_or_else(|_| Value::Object(Map::new()));
    let defaults = default_tools(&settings);
    let snapshot = read_runtime_snapshot();
    let mut out: Vec<ToolInfo> = BUILTIN_TOOLS
        .iter()
        .map(|(name, description, default_on)| ToolInfo {
            name: (*name).to_string(),
            label: (*name).to_string(),
            description: (*description).to_string(),
            kind: "builtin".into(),
            enabled: compute_enabled(&defaults, name, *default_on),
            default_enabled: *default_on,
            source: None,
            runtime_loaded: None,
            runtime_active: None,
        })
        .collect();

    for (path, source_label) in extension_files(workspace) {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for (name, label) in scan_registered_tools(&text) {
            if out.iter().any(|tool| tool.name == name) {
                continue;
            }
            out.push(ToolInfo {
                // 擴展工具預設是啟用的（pi 的 `defaultActive` 預設就是真）
                enabled: compute_enabled(&defaults, &name, true),
                default_enabled: true,
                name,
                label,
                description: String::new(),
                kind: "extension".into(),
                source: Some(source_label.clone()),
                runtime_loaded: None,
                runtime_active: None,
            });
        }
    }

    // 有執行期快照就用它對帳：靜態掃到但 runtime 沒載入的（被關掉的擴展）標成未載入，
    // 快照裡多出來的就補一條（`ctx_*`、Proxy 包的工具、內建 extension 動態註冊的）
    if let Some(snapshot) = snapshot {
        apply_snapshot(&mut out, &defaults, &snapshot);
    }

    out
}

/// 把快照合進工具清單（純函式，測試不碰真檔案）
fn apply_snapshot(out: &mut Vec<ToolInfo>, defaults: &[String], snapshot: &RuntimeSnapshot) {
    let active: Vec<String> = snapshot.active.iter().map(|n| n.to_lowercase()).collect();
    for tool in out.iter_mut() {
        let loaded = snapshot
            .tools
            .iter()
            .find(|item| item.name.eq_ignore_ascii_case(&tool.name));
        tool.runtime_loaded = Some(loaded.is_some());
        tool.runtime_active = loaded.map(|_| active.contains(&tool.name.to_lowercase()));
    }
    for item in &snapshot.tools {
        if out
            .iter()
            .any(|tool| tool.name.eq_ignore_ascii_case(&item.name))
        {
            continue;
        }
        let is_active = active.contains(&item.name.to_lowercase());
        out.push(ToolInfo {
            name: item.name.clone(),
            label: item.name.clone(),
            // 快照有 description 就用它（`ctx_*` 這類靜態掃不到的才有說明可看）
            description: item.description.clone().unwrap_or_default(),
            kind: "runtime".into(),
            // 快照裡有它，代表 pi 真的註冊了；開不開看 active
            enabled: compute_enabled(defaults, &item.name, is_active),
            default_enabled: is_active,
            source: item.source.clone(),
            runtime_loaded: Some(true),
            runtime_active: Some(is_active),
        });
    }
}

/// 給 `read_capabilities` 內嵌用：面板一開就有工具清單，不必再多跑一支命令
pub(crate) fn read_for_capabilities(workspace: Option<&Path>) -> Vec<ToolInfo> {
    let mut tools = collect(workspace);
    tools.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    tools
}

/// 切換一支工具：重算整份 `defaultTools`（增量形式），空清單就把鍵拿掉回到 pi 預設
#[tauri::command]
pub fn set_tool_enabled(name: String, enabled: bool) -> Result<Vec<ToolInfo>, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("工具名稱是空的".into());
    }
    let file = settings_path();
    let mut root = read_json(&file)?;
    if !root.is_object() {
        root = Value::Object(Map::new());
    }
    let current = collect(None);
    if !current.iter().any(|tool| tool.name == name) {
        return Err(format!("不認得的工具：{name}"));
    }
    let defaults_now = default_tools(&root);

    let mut entries: Vec<String> = Vec::new();
    for tool in &current {
        let want = if tool.name == name {
            enabled
        } else {
            compute_enabled(&defaults_now, &tool.name, tool.default_enabled)
        };
        if want == tool.default_enabled {
            continue;
        }
        entries.push(if want {
            format!("+{}", tool.name)
        } else {
            format!("-{}", tool.name)
        });
    }

    let obj = root.as_object_mut().ok_or("settings.json 不是物件")?;
    if entries.is_empty() {
        obj.remove("defaultTools");
    } else {
        obj.insert(
            "defaultTools".into(),
            Value::Array(entries.into_iter().map(Value::String).collect()),
        );
    }
    write_json(&file, &root)?;
    let mut tools = collect(None);
    tools.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(tools)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist_mode_replaces_defaults() {
        let defaults = vec!["read".to_string(), "grep".to_string()];
        assert!(compute_enabled(&defaults, "read", true));
        assert!(compute_enabled(&defaults, "grep", false));
        // 白名單沒列到的預設工具也是關
        assert!(!compute_enabled(&defaults, "bash", true));
    }

    #[test]
    fn delta_mode_keeps_defaults() {
        let defaults = vec!["+codemode".to_string(), "-write".to_string()];
        assert!(compute_enabled(&defaults, "read", true));
        assert!(!compute_enabled(&defaults, "write", true));
        assert!(compute_enabled(&defaults, "codemode", false));
        assert!(!compute_enabled(&defaults, "grep", false));
    }

    #[test]
    fn later_entries_win() {
        let defaults = vec!["-read".to_string(), "+read".to_string()];
        assert!(compute_enabled(&defaults, "read", true));
        let defaults = vec!["+read".to_string(), "-read".to_string()];
        assert!(!compute_enabled(&defaults, "read", true));
    }

    #[test]
    fn empty_defaults_use_builtin_defaults() {
        assert!(compute_enabled(&[], "read", true));
        assert!(!compute_enabled(&[], "grep", false));
    }

    #[test]
    fn scans_registered_tools() {
        let source = r#"
            pi.registerTool({
                name: "subagent",
                label: "Subagent",
                description: "…",
                parameters: Type.Object({}),
            });
            const tool = { name: "ctx_execute", label: "ctx_execute", parameters: {} };
        "#;
        let tools = scan_registered_tools(source);
        assert_eq!(
            tools,
            vec![
                ("subagent".to_string(), "Subagent".to_string()),
                ("ctx_execute".to_string(), "ctx_execute".to_string()),
            ]
        );
    }

    /// MCP SDK 的 registerTool 不能被當成 pi 工具
    #[test]
    fn skips_mcp_sdk_registration() {
        let source = r#"
            server.registerTool(tool.name, {
                name: "ctx_execute",
                description: tool.description,
                inputSchema: schema,
            }, cb);
        "#;
        assert!(scan_registered_tools(source).is_empty());
    }

    #[test]
    fn scanner_reads_real_settings() {
        // 真實環境：一定要有 read；擴展工具本來就可能抓不到（沒裝就沒有）
        let tools = collect(None);
        assert!(tools.iter().any(|tool| tool.name == "read"));
        for tool in &tools {
            assert!(!tool.name.is_empty(), "抓到空名字：{:?}", tool.source);
            assert!(!tool.label.is_empty(), "{} 沒 label", tool.name);
        }
        // `runtime` 只在有執行期快照（gate extension 寫的）時才會出現，三種都合法
        assert!(tools
            .iter()
            .all(|tool| matches!(tool.kind.as_str(), "builtin" | "extension" | "runtime")));
        let ext = tools.iter().filter(|tool| tool.kind == "extension").count();
        let runtime = tools.iter().filter(|tool| tool.kind == "runtime").count();
        eprintln!(
            "TOOLS total={} extension={} runtime={runtime}",
            tools.len(),
            ext
        );
        for tool in tools.iter().filter(|tool| tool.kind == "extension") {
            eprintln!("  EXT {} <- {:?}", tool.name, tool.source);
        }
    }

    #[test]
    fn ignores_near_miss_keys() {
        // `toolName:` 不該被當成 `name:`，而且缺 label／parameters 的物件不收
        let source =
            r#"pi.registerTool({ toolName: "nope", name: "real", label: "x", parameters: {} })"#;
        let names: Vec<String> = scan_registered_tools(source)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, vec!["real".to_string()]);
    }

    /// 執行期快照要能把「靜態掃到、但 runtime 沒載入」的標成未載入，
    /// 並補上只在 runtime 出現的工具（`ctx_*`、Proxy 包的）
    #[test]
    fn snapshot_marks_loaded_and_fills_runtime_only_tools() {
        let mut tools = vec![
            ToolInfo {
                name: "read".into(),
                label: "read".into(),
                description: String::new(),
                kind: "builtin".into(),
                enabled: true,
                default_enabled: true,
                source: None,
                runtime_loaded: None,
                runtime_active: None,
            },
            // 靜態掃得到（擴展原始碼還在），但這個 runtime 根本沒載入它
            ToolInfo {
                name: "Agent".into(),
                label: "Agent".into(),
                description: String::new(),
                kind: "extension".into(),
                enabled: true,
                default_enabled: true,
                source: Some("pi-subagents-lite".into()),
                runtime_loaded: None,
                runtime_active: None,
            },
        ];
        let snapshot = RuntimeSnapshot {
            written_at: Some("2026-12-10T13:46:00.000Z".into()),
            workspace: None,
            tools: vec![
                RuntimeTool {
                    name: "read".into(),
                    exposure: Some("direct".into()),
                    source: None,
                    description: None,
                },
                RuntimeTool {
                    name: "ctx_execute".into(),
                    exposure: Some("direct".into()),
                    source: Some("context-mode".into()),
                    description: Some("跑一段程式，只把答案印回來".into()),
                },
            ],
            active: vec!["read".into(), "ctx_execute".into()],
        };

        apply_snapshot(&mut tools, &[], &snapshot);

        let read = tools.iter().find(|tool| tool.name == "read").expect("read");
        assert_eq!(read.runtime_loaded, Some(true));
        assert_eq!(read.runtime_active, Some(true));

        let agent = tools.iter().find(|tool| tool.name == "Agent").expect("Agent");
        assert_eq!(agent.runtime_loaded, Some(false), "被關掉的擴展要標未載入");

        let ctx = tools
            .iter()
            .find(|tool| tool.name == "ctx_execute")
            .expect("runtime-only 工具要補進來");
        assert_eq!(ctx.kind, "runtime");
        assert!(ctx.enabled);
        assert_eq!(ctx.source.as_deref(), Some("context-mode"));
        // 快照裡的 description 要帶到 UI，不然「執行期」那區全是沒說明的名字
        assert_eq!(ctx.description, "跑一段程式，只把答案印回來");
    }

    /// 多顆 pi 各寫各的快照：要讀「最後寫入」的那份，不是目錄裡第一個
    #[test]
    fn newest_runtime_snapshot_wins() {
        let dir = std::env::temp_dir().join(format!(
            "pi-desktop-runtime-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
        ));
        let snaps = dir.join("runtime-tools");
        std::fs::create_dir_all(&snaps).expect("mkdir");

        let write = |name: &str, active: &[&str]| {
            let body = serde_json::json!({
                "writtenAt": "2026-01-01T00:00:00Z",
                "workspace": "C:/x",
                "tools": [{ "name": "read", "exposure": "direct", "source": null }],
                "active": active,
            });
            std::fs::write(snaps.join(name), body.to_string()).expect("write");
        };

        write("old.json", &["read", "bash"]);
        // 檔案系統 mtime 解析度有限（Windows 也才 100ns，但寫入順序太快可能同時戳），
        // 隔一下再寫第二份，才能確定「選最新」是真的按時間而不是靠目錄順序。
        std::thread::sleep(std::time::Duration::from_millis(30));
        write("new.json", &["read"]);

        let picked = read_snapshot_from(Some(&snaps), &dir.join("legacy.json")).expect("snapshot");
        assert_eq!(picked.active, vec!["read".to_string()], "應該選到最新寫入的那份");

        // 舊位置那份就算時間比較新也不能壓過新位置（不然升上來之後會一直被舊快照卡住）
        let legacy = dir.join("legacy.json");
        std::fs::write(
            &legacy,
            serde_json::json!({
                "writtenAt": "2099-01-01T00:00:00Z",
                "tools": [{ "name": "read", "exposure": "direct", "source": null }],
                "active": ["read", "bash", "edit"],
            })
            .to_string(),
        )
        .expect("write legacy");
        std::thread::sleep(std::time::Duration::from_millis(30));
        let picked = read_snapshot_from(Some(&snaps), &legacy).expect("snapshot");
        assert_eq!(picked.active, vec!["read".to_string()], "新位置優先於舊位置");

        // 目錄不存在就要安靜退回 legacy（而不是 panic）
        let picked = read_snapshot_from(Some(&dir.join("nope")), &legacy).expect("legacy fallback");
        assert_eq!(picked.active.len(), 3, "新位置沒東西時才讀舊位置");

        // 空快照不該被當成「有快照」
        std::fs::write(
            snaps.join("empty.json"),
            serde_json::json!({ "tools": [], "active": [] }).to_string(),
        )
        .expect("write empty");
        std::fs::remove_file(snaps.join("old.json")).ok();
        std::fs::remove_file(snaps.join("new.json")).ok();
        std::fs::remove_file(&legacy).ok();
        assert!(read_snapshot_from(Some(&snaps), &legacy).is_none());

        std::fs::remove_dir_all(&dir).ok();
    }
}
