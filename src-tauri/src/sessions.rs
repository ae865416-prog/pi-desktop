//! pi 的會話清單：直接讀 `~/.pi/agent/sessions/--<工作區路徑>--/*.jsonl`。
//!
//! pi 的存放規則（docs/session-format.md）：`~/.pi/agent/sessions/--<path>--/<timestamp>_<id>.jsonl`，
//! 其中 `<path>` 是工作區絕對路徑去掉開頭的斜線後，把 `/`、`\`、`:` 換成 `-`。
//! 例如 `D:\Deepseek Projects\pi desktop` → `--D--Deepseek Projects-pi desktop--`。
//!
//! 每一列的格式是 JSONL，第一列一定是 `{"type":"session","id":...,"timestamp":...,"cwd":...}`。
//! 這裡只讀前面幾十列就夠（標題取第一則使用者訊息），不會把整份幾 MB 的會話吃進來。

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use serde_json::Value;

/// 左欄會話清單的一筆
#[derive(Serialize, Clone)]
pub struct SessionEntry {
    /// `.jsonl` 完整路徑（`--session <path>` 可以直接吃）
    pub path: String,
    /// 會話 id（檔名尾巴那段 UUID）
    pub id: String,
    /// 清單上顯示的標題：第一則使用者訊息的前 80 字
    pub title: String,
    /// 最後修改時間（ms，用來排序）
    pub updated_ms: u64,
    /// 檔案大小（bytes）
    pub size: u64,
    /// 會話開頭記錄的工作區（理論上等於查詢路徑）
    pub cwd: String,
}

/// 會話根目錄：環境變數 > `~/.pi/agent/sessions`
fn sessions_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PI_CODING_AGENT_SESSION_DIR") {
        let path = PathBuf::from(dir);
        if !path.as_os_str().is_empty() {
            return Some(path);
        }
    }
    if let Some(dir) = std::env::var_os("PI_CODING_AGENT_DIR") {
        let path = PathBuf::from(dir);
        if !path.as_os_str().is_empty() {
            return Some(path.join("sessions"));
        }
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join(".pi").join("agent").join("sessions"))
}

/// 工作區路徑 → 會話資料夾名稱（`--D--Deepseek Projects-pi desktop--`）
pub fn workspace_key(workspace: &str) -> String {
    let trimmed = workspace.trim().trim_end_matches(['\\', '/']);
    let stripped = trimmed.trim_start_matches(['\\', '/']);
    let slug: String = stripped
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' => '-',
            other => other,
        })
        .collect();
    format!("--{slug}--")
}

/// 從一列 JSON 取出訊息本體（`{"type":"message","message":{...}}` 或直接 `{...}`）
fn message_body(value: &Value) -> Option<&Value> {
    let body = value.get("message").unwrap_or(value);
    body.get("role")?;
    Some(body)
}

/// content 可能是字串，也可能是 `[{type:"text",text:"..."}]`
fn text_of(body: &Value) -> String {
    match body.get("content") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|block| {
                let kind = block.get("type")?.as_str()?;
                if kind != "text" {
                    return None;
                }
                block.get("text")?.as_str().map(str::to_string)
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn one_line(text: &str, limit: usize) -> String {
    let squeezed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if squeezed.chars().count() > limit {
        let head: String = squeezed.chars().take(limit).collect();
        format!("{head}…")
    } else {
        squeezed
    }
}

/// 掃一個會話檔：拿 session id／cwd／第一則使用者訊息
fn read_head(path: &Path) -> (String, String, String) {
    let mut id = String::new();
    let mut cwd = String::new();
    let mut title = String::new();
    let Ok(file) = File::open(path) else {
        return (id, cwd, title);
    };
    for line in BufReader::new(file).lines().take(400).flatten() {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "session" {
            id = value
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            cwd = value
                .get("cwd")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            continue;
        }
        if !title.is_empty() {
            continue;
        }
        // 會話名稱（`set_session_name`／`--name`）優先當標題
        if kind == "session_name" || value.get("name").is_some() {
            let name = value
                .get("name")
                .or_else(|| value.get("sessionName"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !name.trim().is_empty() {
                title = one_line(name, 80);
                continue;
            }
        }
        let Some(body) = message_body(&value) else {
            continue;
        };
        if body.get("role").and_then(Value::as_str) != Some("user") {
            continue;
        }
        let text = text_of(body);
        if !text.trim().is_empty() {
            title = one_line(&text, 80);
        }
    }
    (id, cwd, title)
}

fn updated_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|delta| delta.as_millis() as u64)
        .unwrap_or(0)
}

/// 列出某個工作區的 pi 會話（新到舊，最多 50 筆）
#[tauri::command]
pub fn list_sessions(workspace: String) -> Result<Vec<SessionEntry>, String> {
    let Some(root) = sessions_root() else {
        return Err("找不到使用者家目錄，無法讀取 pi 會話".to_string());
    };
    let dir = root.join(workspace_key(&workspace));
    if !dir.is_dir() {
        // 這個工作區還沒跑過 pi：不是錯誤
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(&dir).map_err(|e| format!("讀取 {} 失敗：{e}", dir.display()))?;
    let mut sessions: Vec<SessionEntry> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
            continue;
        }
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        let (id, cwd, title) = read_head(&path);
        let fallback_id = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.rsplit('_').next())
            .unwrap_or_default()
            .to_string();
        sessions.push(SessionEntry {
            path: path.to_string_lossy().to_string(),
            id: if id.is_empty() { fallback_id } else { id },
            title: if title.is_empty() {
                "（沒有訊息）".to_string()
            } else {
                title
            },
            updated_ms: updated_ms(&path),
            size,
            cwd,
        });
    }
    sessions.sort_by_key(|s| std::cmp::Reverse(s.updated_ms));
    sessions.truncate(50);
    Ok(sessions)
}

#[cfg(test)]
mod tests {
    use super::workspace_key;

    #[test]
    fn key_matches_pi_layout() {
        assert_eq!(
            workspace_key("D:\\Deepseek Projects\\pi desktop"),
            "--D--Deepseek Projects-pi desktop--"
        );
        assert_eq!(
            workspace_key("D:\\Deepseek Projects\\pi desktop\\"),
            "--D--Deepseek Projects-pi desktop--"
        );
    }
}
