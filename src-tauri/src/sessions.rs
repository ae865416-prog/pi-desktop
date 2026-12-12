//! pi 的會話清單：直接讀 `~/.pi/agent/sessions/--<工作區路徑>--/*.jsonl`。
//!
//! pi 的存放規則（docs/session-format.md）：`~/.pi/agent/sessions/--<path>--/<timestamp>_<id>.jsonl`，
//! 其中 `<path>` 是工作區絕對路徑去掉開頭的斜線後，把 `/`、`\`、`:` 換成 `-`。
//! 例如 `D:\Deepseek Projects\pi desktop` → `--D--Deepseek Projects-pi desktop--`。
//!
//! 每一列的格式是 JSONL，第一列一定是 `{"type":"session","id":...,"timestamp":...,"cwd":...}`。
//! 這裡只讀前面幾十列就夠（標題取第一則使用者訊息），不會把整份幾 MB 的會話吃進來。

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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
        .map(|home| {
            PathBuf::from(home)
                .join(".pi")
                .join("agent")
                .join("sessions")
        })
}

/// 工作區路徑 → 會話資料夾名稱（`--D--Deepseek Projects-pi desktop--`）
pub fn workspace_key(workspace: &str) -> String {
    // 連續分隔符要先收斂：Windows 吃 `D:\\a\\b`，但 pi 建 session 資料夾時用的是行程 cwd 的
    // `D:\a\b`。不收斂就會算出一個永遠不存在的資料夾 —— 症狀是明明有會話，畫面卻一直
    // 顯示「這個路徑還沒有 pi 會話」，按重新整理也一樣（它不是在讀取失敗，是根本看錯目錄）。
    let mut cleaned = String::with_capacity(workspace.len());
    let mut previous_was_sep = false;
    for ch in workspace.trim().chars() {
        let separator = ch == '\\' || ch == '/';
        if separator {
            if previous_was_sep {
                continue;
            }
            cleaned.push('\\');
        } else {
            cleaned.push(ch);
        }
        previous_was_sep = separator;
    }
    let trimmed = cleaned.trim_end_matches(['\\', '/']);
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

/// 會話名稱都在檔尾：`/name`、改名、`--name` 都是往後接一筆 `session_info`。
///
/// 只讀最後 32 KB（絕對夠裝這類短 entry），不然每次列清單都要把幾 MB 的會話整檔吞一遍。
fn read_tail_name(path: &Path) -> Option<String> {
    const TAIL_BYTES: u64 = 32 * 1024;

    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL_BYTES);
    if start > 0 {
        file.seek(SeekFrom::Start(start)).ok()?;
    }
    let mut tail = String::new();
    file.read_to_string(&mut tail).ok()?;
    // 從中間切進去的話第一行是半行的，解析失敗自然會被跳過
    let mut name: Option<String> = None;
    for line in tail.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
        if kind != "session_info" && kind != "session_name" && value.get("name").is_none() {
            continue;
        }
        let candidate = value
            .get("name")
            .or_else(|| value.get("sessionName"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !candidate.trim().is_empty() {
            // 後蓋前：最後一筆才是現在的名字
            name = Some(one_line(candidate, 80));
        }
    }
    name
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
        // 會話名稱（`session_info` entry，由 `set_session_name`／`/name`／`--name` 寫入）優先當標題
        if kind == "session_info" || kind == "session_name" || value.get("name").is_some() {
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

/// 會話檔尾端最後一個 entry 的 id（`session_info` 要接在它後面才不會斷樹）
fn last_entry_id(path: &Path) -> Option<String> {
    const TAIL: u64 = 256 * 1024;
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer).ok()?;
    let text = String::from_utf8_lossy(&buffer);
    for line in text.lines().rev() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if let Some(id) = value.get("id").and_then(Value::as_str) {
            return Some(id.to_string());
        }
    }
    None
}

/// 8 碼的 entry id（pi 自己用短 id，這裡只要不撞就好）
fn short_id() -> String {
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|delta| delta.subsec_nanos())
        .unwrap_or(0);
    let mut seed = std::process::id() as u64 * 1_000_003 + nanos as u64 + 0x9e37_79b9;
    (0..8)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ALPHABET[(seed % ALPHABET.len() as u64) as usize] as char
        })
        .collect()
}

/// unix ms → `2024-12-03T14:35:00.000Z`（pi 的 timestamp 格式，不想為此拉 chrono）
fn iso8601(ms: u64) -> String {
    let total_seconds = ms / 1000;
    let millis = ms % 1000;
    let days = (total_seconds / 86_400) as i64;
    let seconds_of_day = total_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Howard Hinnant 的 days→(y, m, d)，處理 1970 起算的日數
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|delta| delta.as_millis() as u64)
        .unwrap_or(0)
}

/// 只認「這個工作區會話資料夾」裡的 `.jsonl`：前端傳來的路徑一律先過這關
fn scoped_session_file(dir: &Path, path: &str) -> Result<PathBuf, String> {
    let file = PathBuf::from(path);
    if file.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
        return Err(format!("只接受 .jsonl 會話檔：{path}"));
    }
    let parent = file
        .parent()
        .ok_or_else(|| format!("路徑沒有上層資料夾：{path}"))?;
    let real_parent = fs::canonicalize(parent).map_err(|e| format!("找不到 {path}：{e}"))?;
    let real_dir = fs::canonicalize(dir).map_err(|e| format!("找不到 {}：{e}", dir.display()))?;
    if real_parent != real_dir {
        return Err("這個檔案不在目前工作區的會話資料夾裡".to_string());
    }
    if !file.is_file() {
        return Err(format!("會話檔不存在：{path}"));
    }
    Ok(file)
}

/// 工作區在 sessions 根目錄下真正的資料夾。
///
/// 先用算出來的 key 直接拼；**不存在**就退一步做大小寫不敏感比對
/// —— Windows 路徑本身不分大小寫，但資料夾名分。設定檔裡如果存成小寫磁碟機代號
/// （`d:\\…`），key 就變成 `--d--…`，對不上 pi 建的 `--D--…`，
/// 症狀就是「明明有會話，清單卻說是空的」——按重新整理也一直是空的。
fn workspace_dir(root: &Path, workspace: &str) -> PathBuf {
    let exact = root.join(workspace_key(workspace));
    if exact.is_dir() {
        return exact;
    }
    let wanted = workspace_key(workspace).to_lowercase();
    let Ok(entries) = fs::read_dir(root) else {
        return exact;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().to_lowercase() == wanted {
            return entry.path();
        }
    }
    exact
}

/// 把路徑換成 scoped 檢查過的檔案（`list_sessions` 掃出來的才走得進來）
fn session_file_for(workspace: &str, path: &str) -> Result<PathBuf, String> {
    let root = sessions_root().ok_or_else(|| "找不到使用者家目錄，無法讀取 pi 會話".to_string())?;
    let dir = workspace_dir(&root, workspace);
    scoped_session_file(&dir, path)
}

/// 會話檔對應的側車（`SessionEntry` 之外 pi 自己寫的 ACP 狀態）
fn sidecar_of(file: &Path) -> PathBuf {
    PathBuf::from(format!("{}.acp.json", file.display()))
}

/// 一個會話拖油瓶到底有幾個：
///
/// 1. `<會話>.jsonl.acp.json` 側車（壓縮／上下文中繼資料）
/// 2. `<會話>/` 子代理紀錄目錄（`<runId>/run-0/session.jsonl`）
/// 3. `<會話>.jsonl` 本體
///
/// 順序跟 pi 的 `session-picker.ts` 刪除指令一致，本體擺最後——前面的沒刪掉時
/// 會話還會留在清單上，使用者可以再點一次重試。
fn attachments_of(file: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let sidecar = sidecar_of(file);
    if sidecar.is_file() {
        out.push(sidecar);
    }
    if let (Some(stem), Some(parent)) = (file.file_stem(), file.parent()) {
        let artifacts = parent.join(stem);
        // 只認「就是這個會話」的那個資料夾
        if artifacts.is_dir() {
            out.push(artifacts);
        }
    }
    out.push(file.to_path_buf());
    out
}

/// 刪一個會話：`.jsonl`、ACP 側車、子代理紀錄全部丟資源回收桶（ADR-0004：不用 remove）。
///
/// 最後一段是「工作區資料夾」：`sessions/` 底下每個工作區一個資料夾，刪掉最後一顆
/// 會話之後它就變空殼。留著沒意義（清單也查不到東西），所以**真的空了**才一起丟。
///
/// 回傳實際丟進回收桶的項目數；任何一項失敗都回錯誤（其餘的還是照丟，不中斷）。
#[tauri::command]
pub fn delete_session(workspace: String, path: String) -> Result<u32, String> {
    let file = session_file_for(&workspace, &path)?;
    let mut trashed = 0u32;
    let mut failed: Vec<String> = Vec::new();
    for target in attachments_of(&file) {
        if !target.exists() {
            continue;
        }
        match trash::delete(&target) {
            Ok(()) => trashed += 1,
            Err(e) => failed.push(format!("{}（{e}）", target.display())),
        }
    }
    // 會話本體走了之後才輪到外層資料夾：這裡一定重讀一次目錄，
    // 同一工作區還有別的會話就不會空，自然不會被動到。
    if let Some(root) = sessions_root() {
        if let Some(dir) = emptied_workspace_dir(&file, &root) {
            match trash::delete(&dir) {
                Ok(()) => trashed += 1,
                Err(e) => failed.push(format!("{}（{e}）", dir.display())),
            }
        }
    }
    if failed.is_empty() {
        Ok(trashed)
    } else {
        Err(format!("這些沒能丟進資源回收桶：{}", failed.join("、")))
    }
}

/// 兩個路徑是不是同一個資料夾（Windows 不分大小寫、也吃 `/` 與 `\` 兩種寫法）。
fn same_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(left), Ok(right)) => left == right,
        _ => a == b,
    }
}

/// 會話刪完之後，外層「工作區資料夾」是不是空了、可以一起丟回收桶。
///
/// 條件故意寫死：必須是 `sessions/` 的**直接子目錄**（根目錄本身永不動），
/// 而且目錄裡真的一個項目都不剩（連隱藏檔也算數）。任何一項不符就回 `None`。
fn emptied_workspace_dir(file: &Path, root: &Path) -> Option<PathBuf> {
    let dir = file.parent()?;
    let parent = dir.parent()?;
    if !same_dir(parent, root) {
        return None;
    }
    let mut entries = fs::read_dir(dir).ok()?;
    if entries.next().is_some() {
        return None;
    }
    Some(dir.to_path_buf())
}

/// 改會話名稱：往會話檔尾接一筆 `session_info`（pi 的 `/name` 就是這樣寫的）
#[tauri::command]
pub fn rename_session(workspace: String, path: String, name: String) -> Result<(), String> {
    let file = session_file_for(&workspace, &path)?;
    let name = name.trim();
    if name.is_empty() {
        return Err("名稱不能空白".to_string());
    }
    if name.chars().count() > 80 {
        return Err("名稱最多 80 字".to_string());
    }
    let parent = last_entry_id(&file).ok_or_else(|| "會話檔是空的，接不了名稱".to_string())?;
    let entry = serde_json::json!({
        "type": "session_info",
        "id": short_id(),
        "parentId": parent,
        "timestamp": iso8601(now_ms()),
        "name": name,
    });
    let mut line = serde_json::to_string(&entry).map_err(|e| format!("組 JSON 失敗：{e}"))?;
    line.push('\n');
    let mut handle = OpenOptions::new()
        .append(true)
        .open(&file)
        .map_err(|e| format!("寫入 {} 失敗：{e}", file.display()))?;
    handle
        .write_all(line.as_bytes())
        .map_err(|e| format!("寫入 {} 失敗：{e}", file.display()))?;
    Ok(())
}

fn updated_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|delta| delta.as_millis() as u64)
        .unwrap_or(0)
}

/// 列出某個工作區的 pi 會話（新到舊；`limit` 不給就是 200 筆，上限 500）
///
/// 以前寫死 50 筆，會話一多就「明明有卻看不到」。現在前端把上限拉高，
/// 真正要看全部的人是靠搜尋篩選，不是靠一頁一頁捲。
#[tauri::command]
pub fn list_sessions(workspace: String, limit: Option<usize>) -> Result<Vec<SessionEntry>, String> {
    let Some(root) = sessions_root() else {
        return Err("找不到使用者家目錄，無法讀取 pi 會話".to_string());
    };
    let dir = workspace_dir(&root, &workspace);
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
        let (id, cwd, head_title) = read_head(&path);
        // 改過名的會話：檔尾那筆 `session_info` 才是現在的名字（不看的話改了也白改）
        let title = read_tail_name(&path).unwrap_or(head_title);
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
    sessions.truncate(limit.unwrap_or(200).clamp(1, 500));
    Ok(sessions)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // 連續分隔符（agent 拼出來、或舊設定檔留下的）也要對上同一個資料夾
        assert_eq!(
            workspace_key("D:\\\\Deepseek Projects\\\\pi desktop"),
            "--D--Deepseek Projects-pi desktop--"
        );
        assert_eq!(
            workspace_key("D:\\Deepseek Projects//pi desktop"),
            "--D--Deepseek Projects-pi desktop--"
        );
    }

    #[test]
    fn iso8601_matches_pi_timestamps() {
        // 2024-12-03T14:35:00.000Z = 1_733_236_500s
        assert_eq!(iso8601(1_733_236_500_000), "2024-12-03T14:35:00.000Z");
        assert_eq!(iso8601(0), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn short_ids_are_eight_chars() {
        let id = short_id();
        assert_eq!(id.len(), 8);
        assert!(id.chars().all(|ch| ch.is_ascii_alphanumeric()));
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pi-desktop-test-{name}-{}", short_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn workspace_dir_finds_the_folder_whatever_the_case() {
        let root = scratch("case-root");
        let created = root.join(workspace_key("D:\\Deepseek Projects\\pi desktop"));
        fs::create_dir_all(&created).unwrap();
        fs::write(created.join("2026-01-01T00-00-00Z_abc.jsonl"), "{}\n").unwrap();

        // 設定檔存小寫磁碟機代號也要找得到（Windows 不分大小寫；fallback 是給大小寫敏感檔案系統用的）
        let found = workspace_dir(&root, "d:\\deepseek projects\\pi desktop");
        assert!(
            found.is_dir(),
            "應該找得到實際的會話資料夾：{}",
            found.display()
        );
        assert!(found.join("2026-01-01T00-00-00Z_abc.jsonl").is_file());

        // 沒跑過 pi 的工作區：回原來的拼法（呼叫端會看到 is_dir() = false）
        let missing = workspace_dir(&root, "Z:\\nothing\\here");
        assert!(!missing.is_dir());
    }

    #[test]
    fn scoped_file_only_accepts_its_own_folder() {
        let dir = scratch("session-dir");
        let inside = dir.join("2026-01-01T00-00-00Z_abc.jsonl");
        fs::write(&inside, "{\"type\":\"session\"}\n").unwrap();
        let ok = scoped_session_file(&dir, inside.to_str().unwrap()).unwrap();
        assert_eq!(ok, inside);

        let other = scratch("elsewhere");
        let outside = other.join("2026-01-01T00-00-00Z_abc.jsonl");
        fs::write(&outside, "{}\n").unwrap();
        let err = scoped_session_file(&dir, outside.to_str().unwrap()).unwrap_err();
        assert!(err.contains("不在目前工作區"), "{err}");

        let not_jsonl = dir.join("notes.txt");
        fs::write(&not_jsonl, "hi").unwrap();
        let err = scoped_session_file(&dir, not_jsonl.to_str().unwrap()).unwrap_err();
        assert!(err.contains("只接受 .jsonl"), "{err}");

        fs::remove_dir_all(&dir).ok();
        fs::remove_dir_all(&other).ok();
    }

    #[test]
    fn session_info_lands_on_the_tail_of_the_tree() {
        let dir = scratch("rename");
        let file = dir.join("2026-01-01T00-00-00Z_abc.jsonl");
        fs::write(
            &file,
            concat!(
                "{\"type\":\"session\",\"id\":\"sess1234\"}\n",
                "{\"type\":\"message\",\"id\":\"msg00001\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}\n"
            ),
        )
        .unwrap();
        assert_eq!(last_entry_id(&file).as_deref(), Some("msg00001"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn attachments_cover_sidecar_and_subagent_dir() {
        let dir = scratch("attachments");
        let file = dir.join("2026-01-01T00-00-00Z_abc.jsonl");
        fs::write(&file, "{\"type\":\"session\"}\n").unwrap();
        // 只有本體的時候就只該丟本體
        assert_eq!(attachments_of(&file), vec![file.clone()]);

        let sidecar = sidecar_of(&file);
        fs::write(&sidecar, "{}").unwrap();
        let artifacts = dir.join("2026-01-01T00-00-00Z_abc");
        fs::create_dir_all(artifacts.join("run-1").join("run-0")).unwrap();
        fs::write(
            artifacts.join("run-1").join("run-0").join("session.jsonl"),
            "{}",
        )
        .unwrap();

        let all = attachments_of(&file);
        assert_eq!(all.len(), 3);
        assert!(all.contains(&sidecar));
        assert!(all.contains(&artifacts));
        // 本體排最後：前面的失敗了還能重試
        assert_eq!(all.last(), Some(&file));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn emptied_workspace_dir_only_when_really_empty() {
        let root = scratch("empty-root");
        let dir = root.join(workspace_key("D:\\x"));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("2026-01-01T00-00-00Z_abc.jsonl");
        fs::write(&file, "{}\n").unwrap();

        // 同一工作區還有別的會話 → 不丟（不能把別人的家帶走）
        assert!(emptied_workspace_dir(&file, &root).is_none());

        fs::remove_file(&file).unwrap();
        // 真的空了 → 回那個資料夾，呼叫端才拿去 trash::delete
        assert_eq!(emptied_workspace_dir(&file, &root), Some(dir.clone()));

        // sessions/ 根目錄本身的檔（不是工作區夾裡的）永不丟
        let at_root = root.join("2026-01-01T00-00-00Z_root.jsonl");
        fs::write(&at_root, "{}\n").unwrap();
        assert!(emptied_workspace_dir(&at_root, &root).is_none());

        // 殘留任何東西（連空子資料夾都算）就不丟
        fs::create_dir_all(dir.join("leftover")).unwrap();
        assert!(emptied_workspace_dir(&file, &root).is_none());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    #[ignore = "會真的丟到資源回收桶，要驗收時自己跑 --ignored"]
    fn delete_session_trashes_the_whole_package() {
        let root = scratch("trash-root");
        let workspace = root.join("ws");
        let ws = workspace.to_string_lossy().to_string();
        // 讓 sessions_root() 指到這塊 temp：這支 test 要單獨跑（--test-threads=1）
        std::env::set_var("PI_CODING_AGENT_SESSION_DIR", &root);
        let dir = root.join(workspace_key(&ws));
        fs::create_dir_all(&dir).unwrap();

        let file = dir.join("2026-01-01T00-00-00Z_abc.jsonl");
        fs::write(&file, "{\"type\":\"session\"}\n").unwrap();
        let sidecar = sidecar_of(&file);
        fs::write(&sidecar, "{}").unwrap();
        let artifacts = dir.join("2026-01-01T00-00-00Z_abc");
        fs::create_dir_all(artifacts.join("run-1").join("run-0")).unwrap();
        fs::write(
            artifacts.join("run-1").join("run-0").join("session.jsonl"),
            "{}",
        )
        .unwrap();

        let trashed = delete_session(ws.clone(), file.to_string_lossy().to_string()).unwrap();
        assert_eq!(trashed, 4, "側車 + 子代理紀錄 + 本體 + 空掉的工作區資料夾");
        assert!(!file.exists());
        assert!(!sidecar.exists());
        assert!(!artifacts.exists());

        // 清場（檔案已不在，只剩目錄殼）
        fs::remove_dir_all(&dir).ok();
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn renamed_title_comes_from_the_tail() {
        let dir = scratch("tail-name");
        let file = dir.join("2026-01-01T00-00-00Z_abc.jsonl");
        let mut body = String::from(concat!(
            "{\"type\":\"session\",\"id\":\"sess1234\"}\n",
            "{\"type\":\"message\",\"id\":\"m1\",\"message\":{\"role\":\"user\",\"content\":\"hello world\"}}\n"
        ));
        fs::write(&file, &body).unwrap();
        // 還沒改名：檔尾沒有 session_info
        assert_eq!(read_tail_name(&file), None);
        assert_eq!(read_head(&file).2, "hello world");

        body.push_str(
            "{\"type\":\"session_info\",\"id\":\"e1\",\"parentId\":\"m1\",\"name\":\"改過的名字\"}\n",
        );
        fs::write(&file, &body).unwrap();
        assert_eq!(read_tail_name(&file).as_deref(), Some("改過的名字"));

        // 再改一次：最後一筆才是現在的名字
        body.push_str(
            "{\"type\":\"session_info\",\"id\":\"e2\",\"parentId\":\"e1\",\"name\":\"第二次\"}\n",
        );
        fs::write(&file, &body).unwrap();
        assert_eq!(read_tail_name(&file).as_deref(), Some("第二次"));
        fs::remove_dir_all(&dir).ok();
    }
}
