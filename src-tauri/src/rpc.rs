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

use crate::trust;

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
    pub tier: String,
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
    /// 死掉的是哪一顆：重新啟動時舊世代也會收到 exit，前端靠這個分辨殘響
    pid: u32,
}

/// 權限四段（ADR-0003）：readonly／confirm／full／unrestricted。
///
/// `full` 是「不彈窗但仍然不准跑出工作區」；`unrestricted` 才是 pi 自己的預設
/// （不掛任何限制，連路徑都不管）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    ReadOnly,
    Confirm,
    Full,
    Unrestricted,
}

impl Tier {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw
            .unwrap_or("confirm")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "readonly" | "read-only" | "read_only" => Tier::ReadOnly,
            // 舊的「全開」就是現在的「僅工作區」，`all` 留在這裡不要婁：舊 gate.json
            // 若寫過 `all`，升成 unrestricted 等於默默放寬到可跑出工作區。
            "full" | "workspace" | "all" => Tier::Full,
            "unrestricted" | "unlimited" | "open" | "none" => Tier::Unrestricted,
            _ => Tier::Confirm,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Tier::ReadOnly => "readonly",
            Tier::Confirm => "confirm",
            Tier::Full => "full",
            Tier::Unrestricted => "unrestricted",
        }
    }
}

/// 這次要掛上的 gate extension 設定。
#[derive(Clone, Debug)]
pub struct GateSetup {
    /// `extensions/pi-desktop-gate.ts` 的實際路徑
    pub extension: PathBuf,
    /// 給 extension 讀的 `gate.json`（GUI 每次改權限就重寫）
    pub gate_file: PathBuf,
    pub tier: Tier,
}

/// 找 gate extension：環境變數 > dev 的 repo 路徑 > 執行檔旁邊（打包後）。
fn resolve_gate_extension(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("PI_DESKTOP_GATE_PATH") {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Some(path);
        }
    }
    let dev = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("extensions")
        .join("pi-desktop-gate.ts");
    if dev.is_file() {
        return Some(dev);
    }
    use tauri::Manager;
    if let Ok(dir) = app.path().resource_dir() {
        for rel in ["extensions/pi-desktop-gate.ts", "pi-desktop-gate.ts"] {
            let candidate = dir.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn gate_file_path(app: &AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("gate.json"))
        .map_err(|e| format!("拿不到設定目錄：{e}"))
}

fn write_gate_tier(path: &Path, tier: Tier) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("建立設定目錄失敗：{e}"))?;
    }
    let body = format!("{{\n  \"tier\": \"{}\"\n}}\n", tier.as_str());
    std::fs::write(path, body).map_err(|e| format!("寫入 gate.json 失敗：{e}"))
}

/// 只改權限檔，不動已經在跑的 pi（下一個 tool call 就生效）。
#[tauri::command]
pub fn rpc_set_tier(app: AppHandle, tier: String) -> Result<String, String> {
    let tier = Tier::parse(Some(&tier));
    let path = gate_file_path(&app)?;
    write_gate_tier(&path, tier)?;
    Ok(tier.as_str().to_string())
}

/// 找 pi 執行檔：環境變數 > Windows 的 `%USERPROFILE%\.bun\bin\pi.exe` > PATH 上的 `pi`。
/// `models::probe_models` 也用這支，所以是 pub(crate)。
pub(crate) fn resolve_pi_bin() -> String {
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
    gate: Option<&GateSetup>,
    trust: crate::trust::Decision,
) -> Command {
    let mut cmd = Command::new(bin);
    cmd.arg("--mode").arg("rpc");
    // 專案信任：問過就帶 `-a`／`-na`（ADR-0009；優先於 defaultProjectTrust）
    for arg in crate::trust::trust_args(trust) {
        cmd.arg(arg);
    }
    if let Some(session) = session {
        if !session.trim().is_empty() {
            cmd.arg("--session").arg(session);
        }
    }
    if let Some(gate) = gate {
        cmd.arg("-e").arg(&gate.extension);
        // 唯讀模式連工具宣告都收斂到 read（gate 再擋一層，ADR-0009）
        if gate.tier == Tier::ReadOnly {
            cmd.arg("--tools").arg("read");
        }
        cmd.env("PI_DESKTOP_WORKSPACE", cwd);
        cmd.env("PI_DESKTOP_GATE_FILE", &gate.gate_file);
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
    tier: Option<String>,
) -> Result<RpcStartInfo, String> {
    let cwd_path = PathBuf::from(&cwd);
    if !cwd_path.is_dir() {
        return Err(format!("工作區不是資料夾：{cwd}"));
    }

    // 權限檔先寫好，extension 啟動後第一次 tool_call 就會讀到
    let wanted_tier = Tier::parse(tier.as_deref());
    let extension = resolve_gate_extension(&app)
        .ok_or_else(|| "找不到 extensions/pi-desktop-gate.ts，無法套用權限限制".to_string())?;
    let gate_file = gate_file_path(&app)?;
    write_gate_tier(&gate_file, wanted_tier)?;
    let gate = GateSetup {
        extension,
        gate_file,
        tier: wanted_tier,
    };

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
    let trust = trust::read_decision(&trust::state_file(&app)?, &cwd);
    let mut child = {
        let mut cmd = build_pi_command(
            &bin,
            &cwd_path,
            session.as_deref(),
            &extra,
            Some(&gate),
            trust,
        );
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

    spawn_stdout_reader(app.clone(), stdout, state.0.clone(), pid);
    spawn_stderr_reader(app, stderr);

    {
        let mut guard = state.0.lock().map_err(|_| "RPC 狀態鎖壞了".to_string())?;
        *guard = Some(RpcSession { child, stdin, pid });
    }

    Ok(RpcStartInfo {
        pid,
        bin,
        cwd,
        tier: wanted_tier.as_str().to_string(),
    })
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

/// 收掉目前的 pi 子進程（不經過前端，AppHandle 版本；關窗時用）。
/// Windows 上 pi.exe 是 bun 的啟動殼，殼死了 node 小孩還在，所以連小孩一起砍。
pub fn kill_child(app: &AppHandle) {
    use tauri::Manager as _;
    let Some(state) = app.try_state::<RpcState>() else {
        return;
    };
    let Ok(mut guard) = state.0.lock() else {
        return;
    };
    if let Some(mut session) = guard.take() {
        kill_tree(session.pid);
        let _ = session.child.kill();
        let _ = session.child.wait();
    }
}

#[cfg(windows)]
fn kill_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(not(windows))]
fn kill_tree(_pid: u32) {}

/// 收掉 pi 子進程。
#[tauri::command]
pub fn rpc_stop(state: State<'_, RpcState>) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|_| "RPC 狀態鎖壞了".to_string())?;
    if let Some(mut session) = guard.take() {
        // 先連小孩一起砍（bun 啟動殼 → node），再收殼本身
        kill_tree(session.pid);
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
    pid: u32,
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
                    crate::logln!("[rpc] {}", truncate_for_log(&line));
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
        let _ = app.emit(EVENT_EXIT, ExitPayload { code, pid });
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
                    crate::logln!("[rpc:stderr] {}", truncate_for_log(&line));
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
        let mut child = build_pi_command(&bin, &cwd, None, &[], None, None)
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

    /// 專案信任的答案要變成 `-a`／`-na`（ADR-0009 決策三）
    #[test]
    fn trust_flag_follows_the_decision() {
        let cwd = std::env::temp_dir();
        let args_for = |trust: trust::Decision| -> Vec<String> {
            build_pi_command("pi", &cwd, None, &[], None, trust)
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(args_for(Some(true)), vec!["--mode", "rpc", "-a"]);
        assert_eq!(args_for(Some(false)), vec!["--mode", "rpc", "-na"]);
        assert_eq!(args_for(None), vec!["--mode", "rpc"]);
    }

    /// gate 參數要真的進到命令列與環境變數（ADR-0009 的掛載方式）。
    #[test]
    fn gate_args_are_wired() {
        let cwd = std::env::temp_dir();
        let gate = GateSetup {
            extension: PathBuf::from("C:/x/extensions/pi-desktop-gate.ts"),
            gate_file: PathBuf::from("C:/x/gate.json"),
            tier: Tier::ReadOnly,
        };
        let cmd = build_pi_command("pi", &cwd, None, &[], Some(&gate), None);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec![
                "--mode",
                "rpc",
                "-e",
                "C:/x/extensions/pi-desktop-gate.ts",
                "--tools",
                "read"
            ]
        );
        let envs: Vec<(String, String)> = cmd
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.unwrap_or_default().to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert!(envs.iter().any(|(k, _)| k == "PI_DESKTOP_WORKSPACE"));
        assert!(envs.iter().any(|(k, _)| k == "PI_DESKTOP_GATE_FILE"));

        // confirm／full／unrestricted 不加 --tools
        for tier in [Tier::Confirm, Tier::Full, Tier::Unrestricted] {
            let cmd = build_pi_command(
                "pi",
                &cwd,
                None,
                &[],
                Some(&GateSetup {
                    tier,
                    ..gate.clone()
                }),
                None,
            );
            let args: Vec<String> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            assert!(
                !args.iter().any(|a| a == "--tools"),
                "{tier:?} 不該有 --tools"
            );
        }
    }

    #[test]
    fn tier_parse_falls_back_to_confirm() {
        assert_eq!(Tier::parse(None), Tier::Confirm);
        assert_eq!(Tier::parse(Some("bogus")), Tier::Confirm);
        assert_eq!(Tier::parse(Some("readonly")), Tier::ReadOnly);
        assert_eq!(Tier::parse(Some("FULL")), Tier::Full);
    }

    /// 四段權限的字串對照：`all` 是舊的「全開」＝full，不能偷偷變成 unrestricted
    #[test]
    fn tier_parse_four_tiers() {
        assert_eq!(Tier::parse(None), Tier::Confirm);
        assert_eq!(Tier::parse(Some("readonly")), Tier::ReadOnly);
        assert_eq!(Tier::parse(Some("confirm")), Tier::Confirm);
        assert_eq!(Tier::parse(Some("full")), Tier::Full);
        assert_eq!(Tier::parse(Some("all")), Tier::Full);
        assert_eq!(Tier::parse(Some("unrestricted")), Tier::Unrestricted);
        assert_eq!(Tier::parse(Some("open")), Tier::Unrestricted);
        // 亂填一律退回最保守的 confirm，不能變成放行
        assert_eq!(Tier::parse(Some("whatever")), Tier::Confirm);
        assert_eq!(Tier::Unrestricted.as_str(), "unrestricted");
    }
}
