//! 「規則」面板的後端：讀寫 `agentrule` 擴展的狀態檔，順便掃全域 agent 目錄直下的 `.md`。
//!
//! 這個檔案**不是**擴展的擁有者：真相在 `~/.pi/agent/agentrule-state.json`
//! （擴展自己也在讀寫它），GUI 只是換一個好按的介面。所以：
//!
//! - 只認 agent 目錄**直下**的 `.md`（擴展的候選池就是這樣，見 `docs/agentrule.md`）。
//! - 寫回時保留不認識的欄位，只動 `enabled` 與 `candidates`。
//! - 桌面版開新會話時把選定檔名放進 `PI_DESKTOP_AGENTRULE_PICK` 環境變數，
//!   由擴展在 `session_start` 讀走 —— RPC 模式不彈 TUI 選單，也不會有兩邊搶檔的問題。

use serde::Serialize;
use serde_json::{Map, Value};
use std::fs;
use std::path::PathBuf;

use crate::capabilities::{agent_dir, read_json, write_json};

/// 擴展的狀態檔（跟 `src-tauri` 無關的那份，路徑固定）
const STATE_FILE: &str = "agentrule-state.json";
/// 桌面版把「這次新會話要用哪份規則」交給擴展的通道
pub(crate) const PICK_ENV: &str = "PI_DESKTOP_AGENTRULE_PICK";
/// 擴展檔案（面板要誠實告訴使用者「沒裝這個，選了也不會注入」）
const EXTENSION_FILE: &str = "extensions/agentrule.ts";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RuleFile {
    pub name: String,
    pub size: u64,
    /// 在 `candidates` 裡嗎
    pub listed: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AgentRuleInfo {
    pub enabled: bool,
    pub candidates: Vec<String>,
    /// agent 目錄直下的 `.md`（已排序：候選清單順序優先，其餘字母序）
    pub files: Vec<RuleFile>,
    pub dir: String,
    /// `extensions/agentrule.ts` 在不在
    pub extension: bool,
}

fn state_path() -> PathBuf {
    agent_dir().join(STATE_FILE)
}

/// 只認純檔名（沒有路徑分隔）＋ `.md` 結尾：不讓前端／使用者把路徑塞進候選清單。
pub(crate) fn is_rule_name(raw: &str) -> bool {
    let name = raw.trim();
    if name.is_empty() || name.contains(['/', '\\']) || name.contains(':') {
        return false;
    }
    if name.starts_with('.') {
        return false;
    }
    name.to_ascii_lowercase().ends_with(".md")
}

/// 狀態檔最小結構：其他欄位（擴展未來加的）原封不動。
#[derive(Default)]
struct RuleState {
    enabled: bool,
    candidates: Vec<String>,
}

fn read_state() -> RuleState {
    let Ok(value) = read_json(&state_path()) else {
        return RuleState::default();
    };
    let enabled = value
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let candidates = value
        .get("candidates")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(|name| name.trim())
                .filter(|name| is_rule_name(name))
                .map(|name| name.to_string())
                .collect()
        })
        .unwrap_or_default();
    RuleState {
        enabled,
        candidates,
    }
}

fn write_state(state: &RuleState) -> Result<(), String> {
    let path = state_path();
    // 保留檔裡原本的其他欄位（擴展之後如果加東西，不要被 GUI 洗掉）
    let mut root = read_json(&path).unwrap_or_else(|_| Value::Object(Map::new()));
    if !root.is_object() {
        root = Value::Object(Map::new());
    }
    if let Value::Object(map) = &mut root {
        map.insert("enabled".into(), Value::Bool(state.enabled));
        map.insert(
            "candidates".into(),
            Value::Array(
                state
                    .candidates
                    .iter()
                    .map(|name| Value::String(name.clone()))
                    .collect(),
            ),
        );
    }
    write_json(&path, &root)
}

/// 掃 agent 目錄直下的 `.md`（資料夾、隱藏檔、非 `.md` 都不列）。
fn scan_files(candidates: &[String]) -> Vec<RuleFile> {
    let dir = agent_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<RuleFile> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().map(|kind| kind.is_file()).unwrap_or(false))
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_rule_name(&name) {
                return None;
            }
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            Some(RuleFile {
                listed: candidates
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(&name)),
                name,
                size,
            })
        })
        .collect();
    // 候選的先排（照 candidates 順序），其餘字母序 —— 面板看起來才不會跳來跳去
    files.sort_by(|a, b| {
        let rank = |file: &RuleFile| {
            candidates
                .iter()
                .position(|candidate| candidate.eq_ignore_ascii_case(&file.name))
                .map(|index| (0usize, index, String::new()))
                .unwrap_or((1, 0, file.name.to_lowercase()))
        };
        rank(a).cmp(&rank(b))
    });
    files
}

fn info_from(state: &RuleState) -> AgentRuleInfo {
    AgentRuleInfo {
        enabled: state.enabled,
        candidates: state.candidates.clone(),
        files: scan_files(&state.candidates),
        dir: agent_dir().display().to_string(),
        extension: agent_dir().join(EXTENSION_FILE).is_file(),
    }
}

#[tauri::command]
pub fn read_agent_rule() -> AgentRuleInfo {
    info_from(&read_state())
}

#[tauri::command]
pub fn set_agent_rule_enabled(enabled: bool) -> Result<AgentRuleInfo, String> {
    let mut state = read_state();
    state.enabled = enabled;
    write_state(&state)?;
    Ok(info_from(&state))
}

/// 把一份 `.md` 加進候選清單。
///
/// 檔案必須在 agent 目錄**直下**（擴展只認那裡），路徑或檔名都可以傳；
/// 已經在清單裡就只是回目前狀態（重覆按不會長出兩筆）。
#[tauri::command]
pub fn add_agent_rule(path: String) -> Result<AgentRuleInfo, String> {
    let dir = agent_dir();
    let raw = PathBuf::from(path.trim());
    let name = raw
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .ok_or_else(|| "這個路徑沒有檔名".to_string())?;
    if !is_rule_name(&name) {
        return Err("只收 .md 檔".to_string());
    }
    let full = dir.join(&name);
    if !full.is_file() {
        return Err(format!("找不到檔案：{}", full.display()));
    }
    // 有給資料夾就要求它就是 agent 目錄（避免前端傳了別處同名檔，結果加的是這裡那份）
    if let Some(parent) = raw.parent() {
        if !parent.as_os_str().is_empty() {
            let parent = parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf());
            let wanted = dir.canonicalize().unwrap_or_else(|_| dir.clone());
            if parent != wanted {
                return Err(format!(
                    "規則檔只能放在 {}（目前是 {}）",
                    wanted.display(),
                    parent.display()
                ));
            }
        }
    }
    let mut state = read_state();
    if !state
        .candidates
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(&name))
    {
        state.candidates.push(name);
        write_state(&state)?;
    }
    Ok(info_from(&state))
}

#[tauri::command]
pub fn remove_agent_rule(name: String) -> Result<AgentRuleInfo, String> {
    let mut state = read_state();
    state
        .candidates
        .retain(|candidate| !candidate.eq_ignore_ascii_case(name.trim()));
    write_state(&state)?;
    Ok(info_from(&state))
}

/// 桌面版開新會話前把使用者選的檔名交給擴展（只回傳合法的純檔名）。
///
/// 不合法／不存在一律回 `None`：寧可退回預設 `AGENTS.md`，也不要讓壞字串進到 env。
pub(crate) fn sanitize_pick(raw: Option<&str>) -> Option<String> {
    let name = raw?.trim();
    if !is_rule_name(name) {
        return None;
    }
    let full = agent_dir().join(name);
    if !full.is_file() {
        return None;
    }
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn only_plain_md_names_are_rules() {
        for good in ["AGENTS.md", "sasa.md", "my.rule.MD"] {
            assert!(is_rule_name(good), "{good} 應該合法");
        }
        for bad in ["", "  ", ".hidden.md", "rules/sasa.md", "C:\\x\\a.md", "notes.txt"] {
            assert!(!is_rule_name(bad), "{bad} 應該被擋");
        }
    }

    #[test]
    fn state_roundtrip_keeps_unknown_fields() {
        let dir = std::env::temp_dir().join(format!(
            "pi-agentrule-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join(STATE_FILE);
        write_json(
            &path,
            &serde_json::json!({ "enabled": true, "candidates": ["AGENTS.md", "nope.txt"], "keep": 7 }),
        )
        .expect("寫檔");

        // 用同一套解析（read_json）驗證「候選只留合法名」與「其他欄位還在」
        let value = read_json(&path).expect("讀檔");
        let candidates: Vec<String> = value["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .filter(|name| is_rule_name(name))
            .map(str::to_string)
            .collect();
        assert_eq!(candidates, vec!["AGENTS.md"]);
        assert_eq!(value["keep"], serde_json::json!(7));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pick_rejects_paths_and_missing_files() {
        assert_eq!(super::sanitize_pick(Some("../a.md")), None);
        assert_eq!(super::sanitize_pick(Some("")), None);
        assert_eq!(super::sanitize_pick(None), None);
        // 真實檔名（AGENTS.md 一定存在）才算合法
        let has_agents = Path::new(&agent_dir()).join("AGENTS.md").is_file();
        assert_eq!(
            super::sanitize_pick(Some("AGENTS.md")).is_some(),
            has_agents,
            "存在才回傳，不存在就退回預設"
        );
    }
}
