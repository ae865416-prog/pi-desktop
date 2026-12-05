//! pi 的 RPC 模式橋接：用子進程跑 `pi --mode rpc`，走 JSONL 收發。
//!
//! - stdin：我們寫命令（每筆一行 JSON + `\n`）
//! - stdout：pi 吐 `response` / session 事件 / `extension_ui_request`（只切 LF，見 docs/rpc.md）
//! - stderr：診斷訊息，另外轉出去讓前端能顯示
//!
//! 事件名：`rpc://record`（協定記錄）、`rpc://stderr`（診斷）、`rpc://exit`（進程結束）。

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

pub const EVENT_RECORD: &str = "rpc://record";
pub const EVENT_STDERR: &str = "rpc://stderr";
pub const EVENT_EXIT: &str = "rpc://exit";

/// 一條活著的 pi 子進程。`child` 留著是為了能 kill／try_wait。
pub struct RpcSession {
    child: Child,
    stdin: ChildStdin,
    pid: u32,
}

/// Tauri managed state。`Arc` 是為了讓讀取執行緒也能看進程狀態。
#[derive(Default)]
pub struct RpcState(pub Arc<Mutex<Option<RpcSession>>>);

#[derive(Serialize, Clone)]
pub struct RpcStartInfo {
    pub pid: u32,
    pub bin: String,
    pub cwd: String,
}

#[derive(Serialize, Clone)]
#[serde(untagged)]
enum RecordPayload {
    /// 正常協定記錄
    Json(serde_json::Value),
    /// 不是合法 JSON 的行（理論上不該出現，看到就是 pi 版本變了）
    Raw(String),
}

#[derive(Serialize, Clone)]
struct ExitPayload {
    code: Option<i32>,
}

/// 找 pi 執行檔：環境變數 > Windows 的 `%USERPROFILE%\.bun\bin\pi.exe` > PATH 上的 `pi`。
fn resolve_pi_bin() -> String {
    if let Ok(p) = std::env::var("PI_DESKTOP_PI_BIN") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    if cfg!(windows) {
        if let Ok(home) = std::env::var("USERPROFILE") {
            let candidate = PathBuf::from(home).join(".bun").join("bin").join("pi.exe");
            if candidate.is_file() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    "pi".to_string()
}

/// 組出啟動命令（測試會直接呼叫這個）。
pub(crate) fn build_pi_command(
    bin: &str,
    cwd: &Path,
    session: Option<&str>,
    extra_args: &[String],
) -> Command {
    let mut cmd = Command::new(bin);
    cmd.arg("--mode").arg("rpc");
    if let Some(session) = session {
        if !session.trim().is_empty() {
            cmd.arg("--session").arg(session);
        }
    }
    for arg in extra_args {
        cmd.arg(arg);
    }
    cmd.current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // GUI 程式不要彈出黑色主控台視窗
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// 啟動 pi 的 RPC 子進程。`session` 給空就是開一個新會話（pi 預設會寫入 sessions 目錄）。
#[tauri::command]
pub fn rpc_start(
    app: AppHandle,
    state: State<'_, RpcState>,
    cwd: String,
    session: Option<String>,
    extra_args: Option<Vec<String>>,
) -> Result<RpcStartInfo, String> {
    let cwd_path = PathBuf::from(&cwd);
    if !cwd_path.is_dir() {
        return Err(format!("工作區不是資料夾：{cwd}"));
    }

    // 先把舊的收掉（同一個視窗只跑一個 pi）
    {
        let mut guard = state.0.lock().map_err(|_| "RPC 狀態鎖壞了".to_string())?;
        if let Some(mut old) = guard.take() {
            let _ = old.child.kill();
            let _ = old.child.wait();
        }
    }

    let bin = resolve_pi_bin();
    let extra = extra_args.unwrap_or_default();
    let mut child = {
        let mut cmd = build_pi_command(&bin, &cwd_path, session.as_deref(), &extra);
        cmd.spawn()
            .map_err(|e| format!("啟動 pi 失敗（{bin}）：{e}"))?
    };

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "拿不到 pi 的 stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "拿不到 pi 的 stdout".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "拿不到 pi 的 stderr".to_string())?;
    let pid = child.id();

    spawn_stdout_reader(app.clone(), stdout, state.0.clone());
    spawn_stderr_reader(app, stderr);

    {
        let mut guard = state.0.lock().map_err(|_| "RPC 狀態鎖壞了".to_string())?;
        *guard = Some(RpcSession { child, stdin, pid });
    }

    Ok(RpcStartInfo { pid, bin, cwd })
}

/// 寫一行命令進 pi 的 stdin（會自動補 `\n`）。
#[tauri::command]
pub fn rpc_send(state: State<'_, RpcState>, line: String) -> Result<(), String> {
    let trimmed = line.trim_end_matches(['\n', '\r']).to_string();
    if trimmed.is_empty() {
        return Err("命令是空的".to_string());
    }
    let mut guard = state.0.lock().map_err(|_| "RPC 狀態鎖壞了".to_string())?;
    let session = guard
        .as_mut()
        .ok_or_else(|| "pi 還沒有在跑，先綁定工作區".to_string())?;
    session
        .stdin
        .write_all(trimmed.as_bytes())
        .and_then(|_| session.stdin.write_all(b"\n"))
        .and_then(|_| session.stdin.flush())
        .map_err(|e| format!("寫入 pi 失敗：{e}"))
}

/// 收掉 pi 子進程。
#[tauri::command]
pub fn rpc_stop(state: State<'_, RpcState>) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|_| "RPC 狀態鎖壞了".to_string())?;
    if let Some(mut session) = guard.take() {
        let _ = session.child.kill();
        let _ = session.child.wait();
    }
    Ok(())
}

/// 目前 pi 的 pid（沒在跑就是 null）。
#[tauri::command]
pub fn rpc_pid(state: State<'_, RpcState>) -> Result<Option<u32>, String> {
    let mut guard = state.0.lock().map_err(|_| "RPC 狀態鎖壞了".to_string())?;
    if let Some(session) = guard.as_mut() {
        // 進程自己死掉的話回 null
        if let Ok(Some(_)) = session.child.try_wait() {
            return Ok(None);
        }
        return Ok(Some(session.pid));
    }
    Ok(None)
}

fn spawn_stdout_reader(
    app: AppHandle,
    stream: impl Read + Send + 'static,
    shared: Arc<Mutex<Option<RpcSession>>>,
) {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf: Vec<u8> = Vec::with_capacity(4096);
        loop {
            buf.clear();
            // 只切 LF：U+2028 / U+2029 在 JSON 字串裡是合法字元，不能當邊界
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    while matches!(buf.last(), Some(b'\n') | Some(b'\r')) {
                        buf.pop();
                    }
                    if buf.is_empty() {
                        continue;
                    }
                    let line = String::from_utf8_lossy(&buf).into_owned();
                    #[cfg(debug_assertions)]
                    eprintln!("[rpc] {}", truncate_for_log(&line));
                    let payload = match serde_json::from_str::<serde_json::Value>(&line) {
                        Ok(value) => RecordPayload::Json(value),
                        Err(_) => RecordPayload::Raw(line),
                    };
                    let _ = app.emit(EVENT_RECORD, payload);
                }
                Err(_) => break,
            }
        }

        let mut code: Option<i32> = None;
        if let Ok(mut guard) = shared.lock() {
            if let Some(session) = guard.as_mut() {
                if let Ok(Some(status)) = session.child.try_wait() {
                    code = status.code();
                }
            }
        }
        let _ = app.emit(EVENT_EXIT, ExitPayload { code });
    });
}

fn spawn_stderr_reader(app: AppHandle, stream: impl Read + Send + 'static) {
    thread::spawn(move || {
        let reader = BufReader::new(stream);
        let mut buf: Vec<u8> = Vec::with_capacity(2048);
        let mut handle = reader;
        loop {
            buf.clear();
            match handle.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    while matches!(buf.last(), Some(b'\n') | Some(b'\r')) {
                        buf.pop();
                    }
                    if buf.is_empty() {
                        continue;
                    }
                    let line = String::from_utf8_lossy(&buf).into_owned();
                    #[cfg(debug_assertions)]
                    eprintln!("[rpc:stderr] {}", truncate_for_log(&line));
                    let _ = app.emit(EVENT_STDERR, line);
                }
                Err(_) => break,
            }
        }
    });
}

#[cfg(debug_assertions)]
fn truncate_for_log(line: &str) -> String {
    const MAX: usize = 240;
    if line.chars().count() <= MAX {
        line.to_string()
    } else {
        let head: String = line.chars().take(MAX).collect();
        format!("{head}… ({} 字元)", line.chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// 真的把 pi 開起來、送 get_state、讀回 response。
    /// 需要機器上有 pi（PATH 或 %USERPROFILE%\.bun\bin\pi.exe），不需要網路或 API key。
    #[test]
    fn spawn_pi_and_get_state() {
        let bin = resolve_pi_bin();
        let cwd = std::env::temp_dir();
        let mut child = build_pi_command(&bin, &cwd, None, &[])
            .spawn()
            .expect("spawn pi");
        let mut stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let mut reader = BufReader::new(stdout);

        stdin
            .write_all(b"{\"id\":\"t1\",\"type\":\"get_state\"}\n")
            .expect("write get_state");
        stdin.flush().expect("flush");

        let mut line = String::new();
        let mut found = None;
        for _ in 0..200 {
            line.clear();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            let value: serde_json::Value = match serde_json::from_str(line.trim()) {
                Ok(value) => value,
                Err(_) => continue,
            };
            if value.get("command").and_then(|c| c.as_str()) == Some("get_state") {
                found = Some(value);
                break;
            }
        }

        let _ = child.kill();
        let _ = child.wait();

        let value = found.expect("等不到 get_state 的 response");
        assert_eq!(value["success"], serde_json::Value::Bool(true));
        assert!(value["data"]["sessionId"].is_string(), "sessionId 應該存在");
    }
}
