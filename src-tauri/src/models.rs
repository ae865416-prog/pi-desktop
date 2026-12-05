//! 啟動前的「模型清單探測」：還沒綁工作區、pi 還沒跑起來時，也要能先挑模型。
//!
//! 做法：短命命一個 `pi --mode rpc --no-session -ne`，照序問：
//! `get_state` + `get_available_models` →（有指定模型就）`set_model` → `get_available_thinking_levels`，
//! 收齊就收掉子進程。`--no-session` 不落地會話檔，`-ne` 不載入 extension（快又不會噴 UI 事件）。
//!
//! **順序不能全部一起送**：實測 `set_model` 的回應會比 `get_state` 晚到，一次全灌進去會拿到
//! 「切換前」的模型與思考等級。所以先等 `set_model` 回來，才問思考等級。
//!
//! 為什麼不用 `pi --list-models`：那是固定寬度的表格（也沒有 json 模式），欄位一多就難解析；
//! RPC 回的是完整 JSON（`reasoning`／`contextWindow`），實測 0.5～0.6 秒比表格版還快。

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

/// 探測結果：直接沿用 pi 的 model 物件，前端只挑要用的欄位。
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModelProbe {
    pub models: Vec<Value>,
    pub thinking_levels: Vec<String>,
    pub current: Option<Value>,
    pub thinking_level: Option<String>,
}

/// 等多久還沒收齊就放棄（pi 正常 1 秒內就回完）
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// 問一次模型清單。`want` 是使用者上次存的 `(provider, id)`，用來順便問該模型的思考等級。
#[tauri::command]
pub fn probe_models(
    want_provider: Option<String>,
    want_model: Option<String>,
) -> Result<ModelProbe, String> {
    let bin = super::rpc::resolve_pi_bin();
    let cwd = std::env::temp_dir();
    let mut child = spawn(&bin, &cwd)?;

    let wanted = match (want_provider.as_deref(), want_model.as_deref()) {
        (Some(provider), Some(id)) if !provider.trim().is_empty() && !id.trim().is_empty() => {
            Some((provider.to_string(), id.to_string()))
        }
        _ => None,
    };

    let result = query(&mut child, wanted.as_ref());
    // 不管成敗都收掉子進程，絕不留孤兒
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn spawn(bin: &str, cwd: &Path) -> Result<Child, String> {
    let mut cmd = Command::new(bin);
    cmd.arg("--mode")
        .arg("rpc")
        .arg("--no-session")
        .arg("-ne")
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
        .map_err(|e| format!("找不到 pi 執行檔（{bin}）：{e}"))
}

fn send(stdin: &mut ChildStdin, body: Value) -> Result<(), String> {
    writeln!(stdin, "{body}").map_err(|e| format!("寫不進 pi 的 stdin：{e}"))
}

/// 讀下一筆 `response`（其他記錄例如 `extension_ui_request` 一律跳過）。
fn next_response(rx: &mpsc::Receiver<String>, deadline: Instant) -> Option<Value> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let line = match rx.recv_timeout(left) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => return None,
        };
        let Ok(record) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if record.get("type").and_then(Value::as_str) == Some("response") {
            return Some(record);
        }
    }
}

fn command_of(record: &Value) -> &str {
    record
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn query(child: &mut Child, wanted: Option<&(String, String)>) -> Result<ModelProbe, String> {
    let mut stdin = child.stdin.take().ok_or("pi 的 stdin 拿不到")?;
    let stdout = child.stdout.take().ok_or("pi 的 stdout 拿不到")?;
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(text) => {
                    if tx.send(text).is_err() {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    });

    let deadline = Instant::now() + PROBE_TIMEOUT;
    let mut probe = ModelProbe::default();

    // 第一批：現況 + 清單（+ 順便送出 set_model）
    send(
        &mut stdin,
        json!({"id": "probe-state", "type": "get_state"}),
    )?;
    send(
        &mut stdin,
        json!({"id": "probe-models", "type": "get_available_models"}),
    )?;
    if let Some((provider, id)) = wanted {
        send(
            &mut stdin,
            json!({"id": "probe-set", "type": "set_model", "provider": provider, "modelId": id}),
        )?;
    }

    let mut got_state = false;
    let mut got_models = false;
    let mut got_set = wanted.is_none();
    while !(got_state && got_models && got_set) {
        let Some(record) = next_response(&rx, deadline) else {
            break;
        };
        match command_of(&record) {
            "get_state" => {
                got_state = true;
                let data = record.get("data");
                probe.current = data.and_then(|d| d.get("model")).cloned();
                probe.thinking_level = data
                    .and_then(|d| d.get("thinkingLevel"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            "get_available_models" => {
                got_models = true;
                probe.models = record
                    .get("data")
                    .and_then(|d| d.get("models"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
            }
            "set_model" => {
                got_set = true;
                // set_model 的回應本體就是「切換後」的模型物件（docs/rpc-commands.md）
                if record
                    .get("success")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    if let Some(model) = record.get("data").filter(|d| !d.is_null()) {
                        probe.current = Some(model.clone());
                    }
                }
            }
            _ => {}
        }
    }

    if !got_models {
        return Err("pi 沒回模型清單（檢查 pi 是否安裝、provider 憑證是否還在）".to_string());
    }

    // 第二批：思考等級一定要等 set_model 套用後才問，否則拿到的是舊模型的級距
    send(
        &mut stdin,
        json!({"id": "probe-levels", "type": "get_available_thinking_levels"}),
    )?;
    drop(stdin);

    while probe.thinking_levels.is_empty() {
        let Some(record) = next_response(&rx, deadline) else {
            break;
        };
        if command_of(&record) != "get_available_thinking_levels" {
            continue;
        }
        probe.thinking_levels = record
            .get("data")
            .and_then(|d| d.get("levels"))
            .and_then(Value::as_array)
            .map(|levels| {
                levels
                    .iter()
                    .filter_map(|level| level.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(level) = record
            .get("data")
            .and_then(|d| d.get("thinkingLevel"))
            .and_then(Value::as_str)
        {
            probe.thinking_level = Some(level.to_string());
        }
    }

    Ok(probe)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真的跑一次 pi 拿清單（需本機裝了 pi，所以 `#[ignore]`）：
    /// `cargo test --lib -- --ignored probe`
    #[test]
    #[ignore]
    fn probe_returns_models_and_levels() {
        let probe = probe_models(None, None).expect("probe_models 應該要回清單");
        assert!(probe.models.iter().any(|m| m.get("provider").is_some()));
        assert!(!probe.thinking_levels.is_empty(), "思考等級不應該空");
        assert!(probe.current.is_some(), "get_state 要帶回目前模型");
    }

    /// 指定模型時，`current` 要是那顆（`set_model` 回應優先於 `get_state`）
    #[test]
    #[ignore]
    fn probe_honours_requested_model() {
        let pick = probe_models(None, None)
            .expect("先拿清單")
            .models
            .iter()
            .find_map(|m| {
                let provider = m.get("provider")?.as_str()?.to_string();
                let id = m.get("id")?.as_str()?.to_string();
                Some((provider, id))
            })
            .expect("至少一顆模型");
        let probe =
            probe_models(Some(pick.0.clone()), Some(pick.1.clone())).expect("probe 指定模型");
        let current_id = probe
            .current
            .as_ref()
            .and_then(|m| m.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(current_id, pick.1, "set_model 沒生效，current 是別顆");
        assert!(
            !probe.thinking_levels.is_empty(),
            "指定的模型也要有思考等級"
        );
    }
}
