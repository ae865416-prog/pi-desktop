//! pi 的 RPC 模式橋接：用子進程跑 `pi --mode rpc`，走 JSONL 收發。
//!
//! - stdin：我們寫命令（每筆一行 JSON + `\n`）
//! - stdout：pi 吐 `response` / session 事件 / `extension_ui_request`（只切 LF，見 docs/rpc.md）
//! - stderr：診斷訊息，另外轉出去讓前端能顯示
//!
//! 事件名：
//! - 舊（裸 payload，只有 legacy 會話會發，第 2 期前端改完就拔掉）：
//!   `rpc://record`、`rpc://stderr`、`rpc://exit`
//! - 新（帶 sessionId，多工作區並行用）：
//!   `rpc://session-record`、`rpc://session-stderr`、`rpc://session-exit`

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::trust;

/// 同時最多幾顆 pi（多工作區並行，見 docs/plan-multi-workspace.md）
pub const MAX_SESSIONS: usize = 6;
/// 舊介面（`rpc_start`／`rpc_stop`）用的固定 session key
pub const LEGACY_SESSION_ID: &str = "legacy";

pub const EVENT_RECORD: &str = "rpc://record";
pub const EVENT_STDERR: &str = "rpc://stderr";
pub const EVENT_EXIT: &str = "rpc://exit";

pub const EVENT_SESSION_RECORD: &str = "rpc://session-record";
pub const EVENT_SESSION_STDERR: &str = "rpc://session-stderr";
pub const EVENT_SESSION_EXIT: &str = "rpc://session-exit";

/// 一條活著的 pi 子進程。`child` 留著是為了能 kill／try_wait。
pub struct SessionRuntime {
    pub session_id: String,
    pub workspace: String,
    pub child: Child,
    pub stdin: ChildStdin,
    pub pid: u32,
    /// 這顆進程專屬的 gate 檔：切 A 的權限不會蓋到 B
    pub gate_file: PathBuf,
    pub tier: Tier,
    pub started_at: Instant,
}

/// Tauri managed state：sessionId → 進程。`Arc` 是為了讓讀取執行緒也能動這張 map。
#[derive(Default)]
pub struct RpcPool(pub Arc<Mutex<HashMap<String, SessionRuntime>>>);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RpcStartInfo {
    pub session_id: String,
    pub pid: u32,
    pub bin: String,
    pub cwd: String,
    pub tier: String,
}

/// `rpc_pool_status` 的一列：前端拿它對帳（誰還活著、跑多久）。
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PoolEntry {
    pub session_id: String,
    pub pid: u32,
    pub workspace: String,
    pub tier: String,
    pub alive: bool,
    pub running_ms: u64,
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

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SessionRecordPayload {
    session_id: String,
    record: RecordPayload,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SessionStderrPayload {
    session_id: String,
    line: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SessionExitPayload {
    session_id: String,
    pid: u32,
    code: Option<i32>,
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
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("gate.json"))
        .map_err(|e| format!("拿不到設定目錄：{e}"))
}

/// 每個 session 一份 gate 檔的位置：`<app config>/gates/<id>.json`。
fn gate_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("gates"))
        .map_err(|e| format!("拿不到設定目錄：{e}"))
}

/// session id → 安全檔名。
///
/// 只留 [A-Za-z0-9_-]，其餘換成 `_`；純換字會讓 `a/b` 跟 `a_b` 變成同一個檔
/// （兩顆進程共用 gate 檔＝切權限時互相蓋），所以尾巴再接原字串的雜湊。
fn sanitize_session_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = if cleaned.is_empty() {
        "session".to_string()
    } else {
        cleaned
    };
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{cleaned}-{:08x}", hash as u32)
}

fn session_gate_file(app: &AppHandle, session_id: &str) -> Result<PathBuf, String> {
    Ok(gate_dir(app)?.join(format!("{}.json", sanitize_session_id(session_id))))
}

/// 新開一顆之前檢查名額。`replacing` ＝同一個 session id 重開（先砍舊的不算新增）。
fn ensure_capacity(active: usize, replacing: bool) -> Result<(), String> {
    if !replacing && active >= MAX_SESSIONS {
        return Err(format!("最多同時 {MAX_SESSIONS} 個會話，先關一個再開"));
    }
    Ok(())
}

/// 沒指名 sessionId 的時候該送給哪一顆。
fn pick_session_id(available: &[String], wanted: Option<&str>) -> Result<String, String> {
    if let Some(id) = wanted {
        return available
            .iter()
            .find(|key| key.as_str() == id)
            .cloned()
            .ok_or_else(|| format!("找不到會話 {id}（可能已經結束）"));
    }
    match available.len() {
        0 => Err("pi 還沒有在跑，先綁定工作區".to_string()),
        1 => Ok(available[0].clone()),
        _ => Err("同時有多個會話在跑，要指名 sessionId".to_string()),
    }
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
pub fn rpc_set_tier(
    app: AppHandle,
    pool: State<'_, RpcPool>,
    session_id: Option<String>,
    tier: String,
) -> Result<String, String> {
    let tier = Tier::parse(Some(&tier));
    // 舊介面（不指名會話）：全部一起改，行為跟以前一樣
    if session_id.is_none() {
        write_gate_tier(&gate_file_path(&app)?, tier)?;
    }
    let mut guard = pool.0.lock().map_err(|_| "RPC 池的鎖壞了".to_string())?;
    for runtime in guard.values_mut() {
        if let Some(id) = session_id.as_deref() {
            if runtime.session_id != id {
                continue;
            }
        }
        let path = runtime.gate_file.clone();
        write_gate_tier(&path, tier)?;
        runtime.tier = tier;
    }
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

/// 舊介面：啟動唯一一顆 pi（第 2 期前端改用 `rpc_open_session`）。
#[tauri::command]
pub fn rpc_start(
    app: AppHandle,
    pool: State<'_, RpcPool>,
    cwd: String,
    session: Option<String>,
    extra_args: Option<Vec<String>>,
    tier: Option<String>,
) -> Result<RpcStartInfo, String> {
    open_session_inner(
        &app,
        &pool.0,
        LEGACY_SESSION_ID,
        &cwd,
        session.as_deref(),
        &extra_args.unwrap_or_default(),
        tier.as_deref(),
        true,
    )
}

/// 新介面：開一顆會話（同一個 sessionId 重開就先砍舊的再開）。
#[tauri::command]
pub fn rpc_open_session(
    app: AppHandle,
    pool: State<'_, RpcPool>,
    session_id: String,
    cwd: String,
    session: Option<String>,
    extra_args: Option<Vec<String>>,
    tier: Option<String>,
) -> Result<RpcStartInfo, String> {
    if session_id.trim().is_empty() {
        return Err("sessionId 不能是空的".to_string());
    }
    open_session_inner(
        &app,
        &pool.0,
        session_id.trim(),
        &cwd,
        session.as_deref(),
        &extra_args.unwrap_or_default(),
        tier.as_deref(),
        false,
    )
}

/// `legacy` ＝走舊的單一 gate 檔與舊事件名（相容用）。
#[allow(clippy::too_many_arguments)]
fn open_session_inner(
    app: &AppHandle,
    shared: &Arc<Mutex<HashMap<String, SessionRuntime>>>,
    session_id: &str,
    cwd: &str,
    session: Option<&str>,
    extra: &[String],
    tier: Option<&str>,
    legacy: bool,
) -> Result<RpcStartInfo, String> {
    let cwd_path = PathBuf::from(cwd);
    if !cwd_path.is_dir() {
        return Err(format!("工作區不是資料夾：{cwd}"));
    }

    // 權限檔先寫好，extension 啟動後第一次 tool_call 就會讀到
    let wanted_tier = Tier::parse(tier);
    let extension = resolve_gate_extension(app)
        .ok_or_else(|| "找不到 extensions/pi-desktop-gate.ts，無法套用權限限制".to_string())?;
    let gate_file = if legacy {
        gate_file_path(app)?
    } else {
        session_gate_file(app, session_id)?
    };
    write_gate_tier(&gate_file, wanted_tier)?;
    let gate = GateSetup {
        extension,
        gate_file: gate_file.clone(),
        tier: wanted_tier,
    };

    // 名額檢查 + 同一個 id 重開（先收舊的，不然兩顆搶同一顆會話檔）
    {
        let mut guard = shared.lock().map_err(|_| "RPC 池的鎖壞了".to_string())?;
        ensure_capacity(guard.len(), guard.contains_key(session_id))?;
        if let Some(mut old) = guard.remove(session_id) {
            kill_tree(old.pid);
            let _ = old.child.kill();
            let _ = old.child.wait();
        }
    }

    let bin = resolve_pi_bin();
    let trust = trust::read_decision(&trust::state_file(app)?, cwd);
    let mut child = build_pi_command(&bin, &cwd_path, session, extra, Some(&gate), trust)
        .spawn()
        .map_err(|e| format!("啟動 pi 失敗（{bin}）：{e}"))?;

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

    let key = session_id.to_string();
    spawn_stdout_reader(
        app.clone(),
        stdout,
        shared.clone(),
        key.clone(),
        pid,
        legacy,
    );
    spawn_stderr_reader(app.clone(), stderr, shared.clone(), key.clone(), legacy);

    {
        let mut guard = shared.lock().map_err(|_| "RPC 池的鎖壞了".to_string())?;
        guard.insert(
            key.clone(),
            SessionRuntime {
                session_id: key.clone(),
                workspace: cwd.to_string(),
                child,
                stdin,
                pid,
                gate_file,
                tier: wanted_tier,
                started_at: Instant::now(),
            },
        );
    }

    Ok(RpcStartInfo {
        session_id: key,
        pid,
        bin,
        cwd: cwd.to_string(),
        tier: wanted_tier.as_str().to_string(),
    })
}

/// 寫一行命令進 pi 的 stdin（會自動補 `\n`）。
///
/// `session_id` 省略時：池裡只有一顆就送給它，多顆就報錯（避免送錯人）。
#[tauri::command]
pub fn rpc_send(
    pool: State<'_, RpcPool>,
    session_id: Option<String>,
    line: String,
) -> Result<(), String> {
    let trimmed = line.trim_end_matches(['\n', '\r']).to_string();
    if trimmed.is_empty() {
        return Err("命令是空的".to_string());
    }
    let mut guard = pool.0.lock().map_err(|_| "RPC 池的鎖壞了".to_string())?;
    let keys: Vec<String> = guard.keys().cloned().collect();
    let key = pick_session_id(&keys, session_id.as_deref())?;
    let session = guard
        .get_mut(&key)
        .ok_or_else(|| format!("找不到會話 {key}"))?;
    session
        .stdin
        .write_all(trimmed.as_bytes())
        .and_then(|_| session.stdin.write_all(b"\n"))
        .and_then(|_| session.stdin.flush())
        .map_err(|e| format!("寫入 pi 失敗：{e}"))
}

/// 收掉全部的 pi 子進程（不經過前端，AppHandle 版本；關窗時用）。
/// Windows 上 pi.exe 是 bun 的啟動殼，殼死了 node 小孩還在，所以連小孩一起砍。
pub fn kill_child(app: &AppHandle) {
    let Some(pool) = app.try_state::<RpcPool>() else {
        return;
    };
    let Ok(mut guard) = pool.0.lock() else {
        return;
    };
    let drained: Vec<SessionRuntime> = guard.drain().map(|(_, runtime)| runtime).collect();
    drop(guard);
    for mut runtime in drained {
        kill_tree(runtime.pid);
        let _ = runtime.child.kill();
        let _ = runtime.child.wait();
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

/// 收掉指定會話（不指名就收唯一那一顆）。
#[tauri::command]
pub fn rpc_close_session(pool: State<'_, RpcPool>, session_id: Option<String>) -> Result<(), String> {
    let mut guard = pool.0.lock().map_err(|_| "RPC 池的鎖壞了".to_string())?;
    let keys: Vec<String> = guard.keys().cloned().collect();
    let key = pick_session_id(&keys, session_id.as_deref())?;
    if let Some(mut session) = guard.remove(&key) {
        // 先連小孩一起砍（bun 啟動殼 → node），再收殼本身
        kill_tree(session.pid);
        let _ = session.child.kill();
        let _ = session.child.wait();
    }
    Ok(())
}

/// 舊介面：收掉全部（以前只有一顆，現在呼叫 end-all，前端第 2 期改完就拔掉）。
#[tauri::command]
pub fn rpc_stop(pool: State<'_, RpcPool>) -> Result<(), String> {
    let mut guard = pool.0.lock().map_err(|_| "RPC 池的鎖壞了".to_string())?;
    let drained: Vec<SessionRuntime> = guard.drain().map(|(_, runtime)| runtime).collect();
    drop(guard);
    for mut session in drained {
        kill_tree(session.pid);
        let _ = session.child.kill();
        let _ = session.child.wait();
    }
    Ok(())
}

/// 指定會話的 pid（沒指名就是唯一那顆）。
#[tauri::command]
pub fn rpc_pid(pool: State<'_, RpcPool>, session_id: Option<String>) -> Result<Option<u32>, String> {
    let mut guard = pool.0.lock().map_err(|_| "RPC 池的鎖壞了".to_string())?;
    let keys: Vec<String> = guard.keys().cloned().collect();
    let key = match session_id.as_deref() {
        Some(id) => id.to_string(),
        None => match keys.len() {
            0 => return Ok(None),
            1 => keys[0].clone(),
            _ => return Err("同時有多個會話在跑，要指名 sessionId".to_string()),
        },
    };
    let Some(session) = guard.get_mut(&key) else {
        return Ok(None);
    };
    // 進程自己死掉的話回 null
    if let Ok(Some(_)) = session.child.try_wait() {
        return Ok(None);
    }
    Ok(Some(session.pid))
}

/// 池子的現況：給前端對帳（誰還活著、跑多久），也給人看「關分頁後 pid 真的消失」。
#[tauri::command]
pub fn rpc_pool_status(pool: State<'_, RpcPool>) -> Result<Vec<PoolEntry>, String> {
    let mut guard = pool.0.lock().map_err(|_| "RPC 池的鎖壞了".to_string())?;
    let mut out: Vec<PoolEntry> = guard
        .values_mut()
        .map(|runtime| {
            let alive = !matches!(runtime.child.try_wait(), Ok(Some(_)));
            PoolEntry {
                session_id: runtime.session_id.clone(),
                pid: runtime.pid,
                workspace: runtime.workspace.clone(),
                tier: runtime.tier.as_str().to_string(),
                alive,
                running_ms: runtime.started_at.elapsed().as_millis() as u64,
            }
        })
        .collect();
    out.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    Ok(out)
}

fn spawn_stdout_reader(
    app: AppHandle,
    stream: impl Read + Send + 'static,
    shared: Arc<Mutex<HashMap<String, SessionRuntime>>>,
    session_id: String,
    pid: u32,
    legacy: bool,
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
                    crate::logln!("[rpc:{session_id}] {}", truncate_for_log(&line));
                    let payload = match serde_json::from_str::<serde_json::Value>(&line) {
                        Ok(value) => RecordPayload::Json(value),
                        Err(_) => RecordPayload::Raw(line),
                    };
                    if legacy {
                        let _ = app.emit(EVENT_RECORD, payload.clone());
                    }
                    let _ = app.emit(
                        EVENT_SESSION_RECORD,
                        SessionRecordPayload {
                            session_id: session_id.clone(),
                            record: payload,
                        },
                    );
                }
                Err(_) => break,
            }
        }

        // EOF：從池裡移除。只有 pid 對得上才拆（同一個 id 可能已經被重開成新顆）
        let mut code: Option<i32> = None;
        if let Ok(mut guard) = shared.lock() {
            let stale = guard.get(&session_id).map(|runtime| runtime.pid) == Some(pid);
            if stale {
                if let Some(mut runtime) = guard.remove(&session_id) {
                    if let Ok(Some(status)) = runtime.child.try_wait() {
                        code = status.code();
                    }
                }
            }
        }
        if legacy {
            let _ = app.emit(EVENT_EXIT, ExitPayload { code, pid });
        }
        let _ = app.emit(
            EVENT_SESSION_EXIT,
            SessionExitPayload {
                session_id,
                pid,
                code,
            },
        );
    });
}

fn spawn_stderr_reader(
    app: AppHandle,
    stream: impl Read + Send + 'static,
    _shared: Arc<Mutex<HashMap<String, SessionRuntime>>>,
    session_id: String,
    legacy: bool,
) {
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
                    crate::logln!("[rpc:{session_id}:stderr] {}", truncate_for_log(&line));
                    if legacy {
                        let _ = app.emit(EVENT_STDERR, line.clone());
                    }
                    let _ = app.emit(
                        EVENT_SESSION_STDERR,
                        SessionStderrPayload {
                            session_id: session_id.clone(),
                            line,
                        },
                    );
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

    /// 名額上限：第 7 顆要擋下来，但同一個 id 重開不算新增
    #[test]
    fn pool_rejects_the_seventh_session() {
        assert!(ensure_capacity(0, false).is_ok());
        assert!(ensure_capacity(MAX_SESSIONS - 1, false).is_ok());
        assert!(ensure_capacity(MAX_SESSIONS, false).is_err());
        assert!(ensure_capacity(MAX_SESSIONS, true).is_ok());
    }

    /// 沒指名就要「只有一顆才敢送」；指名但不在池裡就是錯誤，不能默默送錯人
    #[test]
    fn send_without_a_name_needs_exactly_one_session() {
        let none: Vec<String> = vec![];
        let one = vec!["a".to_string()];
        let two = vec!["a".to_string(), "b".to_string()];
        assert!(pick_session_id(&none, None).is_err());
        assert_eq!(pick_session_id(&one, None).unwrap(), "a");
        assert!(pick_session_id(&two, None).is_err());
        assert_eq!(pick_session_id(&two, Some("b")).unwrap(), "b");
        assert!(pick_session_id(&two, Some("c")).is_err());
    }

    /// 每顆會話都要有自己的 gate 檔：純換字會讓 `a/b` 跟 `a_b` 撞名（權限互相蓋）
    #[test]
    fn gate_file_names_never_collide() {
        assert_eq!(sanitize_session_id("a/b"), sanitize_session_id("a/b"));
        assert_ne!(sanitize_session_id("a/b"), sanitize_session_id("a_b"));
        assert_ne!(sanitize_session_id("x"), sanitize_session_id("X"));
        // 不允許跳脱 gates\ 目錄
        let name = sanitize_session_id("../../escape");
        assert!(!name.contains('/') && !name.contains('\\') && !name.contains(".."));
    }

    /// 新事件一定要帶 sessionId，不然前端分不出那句是哪一顆吐的
    #[test]
    fn session_events_carry_the_session_id() {
        let payload = SessionRecordPayload {
            session_id: "s1".to_string(),
            record: RecordPayload::Json(serde_json::json!({"type": "agent_start"})),
        };
        let value = serde_json::to_value(&payload).expect("serialize");
        assert_eq!(value["sessionId"], serde_json::json!("s1"));
        // record 是 untagged：物件要原樣、不是 JSON 字串
        assert_eq!(value["record"]["type"], serde_json::json!("agent_start"));

        let raw = SessionRecordPayload {
            session_id: "s2".to_string(),
            record: RecordPayload::Raw("not json".to_string()),
        };
        let value = serde_json::to_value(&raw).expect("serialize");
        assert_eq!(value["record"], serde_json::json!("not json"));

        let exit = SessionExitPayload {
            session_id: "s1".to_string(),
            pid: 42,
            code: Some(0),
        };
        let value = serde_json::to_value(&exit).expect("serialize");
        assert_eq!(value["sessionId"], serde_json::json!("s1"));
        assert_eq!(value["pid"], serde_json::json!(42));
    }

    /// 兩顆 pi 同時跑：各自回自己的 get_state，sessionId 不能一樣（多實例真的可行）
    #[test]
    fn two_pi_instances_run_side_by_side() {
        let bin = resolve_pi_bin();
        let cwd = std::env::temp_dir();
        let mut children = Vec::new();
        for _ in 0..2 {
            let mut child = build_pi_command(&bin, &cwd, None, &[], None, None)
                .spawn()
                .expect("spawn pi");
            let mut stdin = child.stdin.take().expect("stdin");
            let stdout = child.stdout.take().expect("stdout");
            stdin
                .write_all(b"{\"id\":\"t1\",\"type\":\"get_state\"}\n")
                .expect("write get_state");
            stdin.flush().expect("flush");
            children.push((child, BufReader::new(stdout)));
        }

        let mut ids = Vec::new();
        for (_, reader) in children.iter_mut() {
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
            let value = found.expect("等不到 get_state 的 response");
            let id = value["data"]["sessionId"]
                .as_str()
                .expect("sessionId 應該是字串")
                .to_string();
            ids.push(id);
        }

        for (mut child, _) in children {
            let _ = child.kill();
            let _ = child.wait();
        }

        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1], "兩顆進程不能擠到同一個 sessionId");
    }
}
