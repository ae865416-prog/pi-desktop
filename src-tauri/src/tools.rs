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
//! 那批走 `packages` 條目）。掃不到的工具不會出現在清單裡，但也不會被動到。

use serde::Serialize;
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
    /// `builtin`（pi 內建）或 `extension`（擴展註冊的）
    pub kind: String,
    pub enabled: bool,
    /// pi 沒被 `defaultTools` 改過時的狀態：UI 拿它標「預設」
    pub default_enabled: bool,
    /// 擴展工具來自哪個檔案／套件
    pub source: Option<String>,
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
            });
        }
    }
    out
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
        // 真实環境：一定要有 read；擴展工具本來就可能抓不到（沒裝就沒有）
        let tools = collect(None);
        assert!(tools.iter().any(|tool| tool.name == "read"));
        for tool in &tools {
            assert!(!tool.name.is_empty(), "抓到空名字：{:?}", tool.source);
            assert!(!tool.label.is_empty(), "{} 沒 label", tool.name);
        }
        assert!(tools
            .iter()
            .all(|tool| tool.kind == "builtin" || tool.kind == "extension"));
        let ext = tools.iter().filter(|tool| tool.kind == "extension").count();
        eprintln!("TOOLS total={} extension={}", tools.len(), ext);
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
}
