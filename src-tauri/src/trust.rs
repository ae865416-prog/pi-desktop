//! 專案信任（ADR-0009 決策三）：每個資料夾問一次，答案存 GUI 自己的 `state.json`。
//!
//! 為什麼要問：RPC／JSON／print 模式沒有內建 trust 提示（`docs/security.md:72-78`），
//! `defaultProjectTrust: "ask"` 在這些模式下會**靜默跳過**專案資源（專案 `.pi/settings.json`、
//! 專案 extensions、專案 skills），使用者看不到原因。所以 GUI 自己問一次，再把答案翻成
//! `-a`／`-na` 傳給 pi（`docs/cli.md:304`：命令列覆寫優先於一切）。
//!
//! 紅線：**絕不寫 `~/.pi/agent/trust.json`**（那是 TUI 也在用的全域狀態）。
//! 答案只落在 `<app_config_dir>/state.json`，跟 ADR-0004 講的 GUI 自己的狀態檔是同一個。

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use tauri::{AppHandle, Manager};

/// 信任決策：`None` = 還沒問過（pi 會走 defaultProjectTrust，也就是靜默跳過專案資源）
pub type Decision = Option<bool>;

/// `%APPDATA%\pi-desktop\state.json`（GUI 自己的狀態，不是 pi 的）
pub fn state_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("state.json"))
        .map_err(|e| format!("拿不到設定目錄：{e}"))
}

/// 工作區 → 比較用的鍵：canonicalize 後去掉 Windows 的 `\\?\` 前綴並轉小寫。
///
/// 資料夾不存在時 canonicalize 會失敗，那就退回原字串（清掉尾端分隔符），
/// 免得使用者手打一個還沒建的路徑就直接報錯。
pub fn trust_key(workspace: &str) -> String {
    let raw = Path::new(workspace);
    let resolved = std::fs::canonicalize(raw).unwrap_or_else(|_| raw.to_path_buf());
    let text = resolved.to_string_lossy().to_string();
    let trimmed = text
        .strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or(text);
    let trimmed = trimmed.trim_end_matches(['\\', '/']);
    trimmed.to_lowercase()
}

fn read_state(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| Value::Object(Map::new()))
}

/// 答案寫回 `state.json` 的 `trust` 物件（其他欄位原樣保留：這個檔案不只我們在寫）
pub fn write_decision(path: &Path, workspace: &str, decision: Decision) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("建立設定目錄失敗：{e}"))?;
    }
    let mut state = read_state(path);
    let key = trust_key(workspace);
    let Some(root) = state.as_object_mut() else {
        return Err("state.json 不是物件，不敢覆寫".to_string());
    };
    let trust = root
        .entry("trust")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(trust) = trust.as_object_mut() else {
        return Err("state.json 的 trust 欄位不是物件，不敢覆寫".to_string());
    };
    match decision {
        Some(trusted) => {
            trust.insert(key, Value::Bool(trusted));
        }
        None => {
            trust.remove(&key);
        }
    }
    let body = serde_json::to_string_pretty(&state).map_err(|e| format!("組 JSON 失敗：{e}"))?;
    std::fs::write(path, format!("{body}\n")).map_err(|e| format!("寫入 state.json 失敗：{e}"))
}

/// 讀某個工作區的答案（沒問過就是 `None`）
pub fn read_decision(path: &Path, workspace: &str) -> Decision {
    read_state(path)
        .get("trust")
        .and_then(|trust| trust.get(trust_key(workspace)))
        .and_then(Value::as_bool)
}

/// 答案 → pi 的命令列覆寫（ADR-0009：`-a`／`-na` 優先於一切）
pub fn trust_args(decision: Decision) -> &'static [&'static str] {
    match decision {
        Some(true) => &["-a"],
        Some(false) => &["-na"],
        None => &[],
    }
}

fn decision_text(decision: Decision) -> Option<String> {
    decision.map(|trusted| {
        if trusted {
            "trusted".to_string()
        } else {
            "untrusted".to_string()
        }
    })
}

/// 前端問「這個資料夾問過了嗎」
#[tauri::command]
pub fn workspace_trust(app: AppHandle, workspace: String) -> Result<Option<String>, String> {
    let path = state_file(&app)?;
    Ok(decision_text(read_decision(&path, &workspace)))
}

/// 前端寫答案：`trust` 給 `null` 就是忘記（下次開會再問一次）
#[tauri::command]
pub fn set_workspace_trust(
    app: AppHandle,
    workspace: String,
    trust: Option<bool>,
) -> Result<Option<String>, String> {
    let path = state_file(&app)?;
    write_decision(&path, &workspace, trust)?;
    Ok(decision_text(trust))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pi-desktop-trust-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn decision_round_trips() {
        let dir = scratch("roundtrip");
        let file = dir.join("state.json");
        assert_eq!(read_decision(&file, "D:\\demo"), None);
        write_decision(&file, "D:\\demo", Some(true)).unwrap();
        assert_eq!(read_decision(&file, "D:\\demo"), Some(true));
        write_decision(&file, "D:\\demo", Some(false)).unwrap();
        assert_eq!(read_decision(&file, "D:\\demo"), Some(false));
        write_decision(&file, "D:\\demo", None).unwrap();
        assert_eq!(read_decision(&file, "D:\\demo"), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn writing_keeps_other_keys() {
        let dir = scratch("merge");
        let file = dir.join("state.json");
        std::fs::write(&file, r#"{"workspaces":["D:\\demo"],"gate":"full"}"#).unwrap();
        write_decision(&file, "D:\\demo", Some(true)).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("workspaces"), "{text}");
        assert!(text.contains("gate"), "{text}");
        assert_eq!(read_decision(&file, "D:\\demo"), Some(true));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn key_is_case_and_separator_insensitive() {
        let dir = scratch("key");
        let base = dir.to_string_lossy().to_string();
        assert_eq!(trust_key(&base), trust_key(&base.to_uppercase()));
        assert_eq!(trust_key(&base), trust_key(&format!("{base}\\")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn args_match_the_decision() {
        assert_eq!(trust_args(Some(true)), ["-a"]);
        assert_eq!(trust_args(Some(false)), ["-na"]);
        assert!(trust_args(None).is_empty());
    }
}
