//! 視窗位置／大小記憶：關掉程式前把幾何存到 `<app_config_dir>/window.json`，下次啟動還原。
//! 獨立視窗（detach）另外存一份 `detached.json`：以 `sessionId` 為鍵，記住「這顆會話
//! 上次被拖到哪裡、開多大」，下次再外移就擺回原位（HANDOFF 第 2 項）。
//!
//! 座標與尺寸都用**實際像素**（physical），跟 `tauri.conf.json` 的邏輯像素不同層級；
//! 換了 DPI 或螢幕的環境下還原位置會以「左上角是否還落在某顆螢幕上」為門檻，
//! 落空就交回 `tauri.conf.json` 的預設值（ADR-0007），不要去猜。

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

const FILE: &str = "window.json";
const DETACHED_FILE: &str = "detached.json";
/// 記住幾個獨立視窗的幾何就夠了；超過就砍最久沒動到的（避免檔案長翅膀）
const DETACHED_MAX: usize = 24;
/// 拖曳／調整大小會連發事件，這個間隔內的儲存併成一次
const SAVE_EVERY: Duration = Duration::from_millis(600);

/// 一顆螢幕的可見區域（實際像素）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// 儲存節流用的狀態
#[derive(Default)]
pub struct WindowStateStore {
    last_saved: Mutex<Option<Instant>>,
    /// 最大化時要留著的「還原尺寸」
    normal: Mutex<Option<WindowState>>,
}

fn state_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|dir| dir.join(FILE))
}

fn parse_state(raw: &str) -> Option<WindowState> {
    let state: WindowState = serde_json::from_str(raw).ok()?;
    // 0 尺寸的殘檔不要用（寫一半／被截斷）
    if state.width == 0 || state.height == 0 {
        return None;
    }
    Some(state)
}

pub fn load(app: &AppHandle) -> Option<WindowState> {
    let path = state_path(app)?;
    let raw = fs::read_to_string(path).ok()?;
    parse_state(&raw)
}

pub fn store(app: &AppHandle, state: &WindowState) -> Result<(), String> {
    let path = state_path(app).ok_or("拿不到設定目錄")?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("建立設定目錄失敗：{e}"))?;
    }
    let body =
        serde_json::to_string_pretty(state).map_err(|e| format!("序列化視窗狀態失敗：{e}"))?;
    fs::write(path, format!("{body}\n")).map_err(|e| format!("寫入 window.json 失敗：{e}"))
}

/// 左上角（往內縮 40px）有沒有落在任何一顆螢幕裡。純函式，方便測試。
pub fn is_reachable(state: &WindowState, monitors: &[MonitorRect]) -> bool {
    if monitors.is_empty() {
        // 拿不到螢幕資訊時不要亂判斷，交給系統決定
        return true;
    }
    const INSET: i32 = 40;
    let x = state.x + INSET;
    let y = state.y + INSET;
    monitors.iter().any(|monitor| {
        x >= monitor.x
            && y >= monitor.y
            && x < monitor.x + monitor.width as i32
            && y < monitor.y + monitor.height as i32
    })
}

fn monitor_rects(window: &WebviewWindow) -> Vec<MonitorRect> {
    let Ok(monitors) = window.available_monitors() else {
        return Vec::new();
    };
    monitors
        .iter()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            MonitorRect {
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect()
}

/// 讀當前幾何。最大化時只記「maximized」，位置尺寸沿用上一次的還原值。
pub fn capture(window: &WebviewWindow) -> Option<WindowState> {
    let maximized = window.is_maximized().unwrap_or(false);
    if maximized {
        let previous = window.app_handle().try_state::<WindowStateStore>();
        let normal = previous
            .as_ref()
            .and_then(|store| store.normal.lock().ok().and_then(|guard| guard.clone()));
        let mut state = normal.unwrap_or(WindowState {
            x: 0,
            y: 0,
            width: 1800,
            height: 1100,
            maximized: true,
        });
        state.maximized = true;
        return Some(state);
    }
    let position = window.outer_position().ok()?;
    let size = window.inner_size().ok()?;
    Some(WindowState {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized: false,
    })
}

/// 啟動時還原。沒有存檔／位置已經不在任何螢幕上就維持 `tauri.conf.json` 的預設。
pub fn restore(window: &WebviewWindow) {
    let Some(saved) = load(window.app_handle()) else {
        return;
    };
    if !is_reachable(&saved, &monitor_rects(window)) {
        #[cfg(debug_assertions)]
        crate::logln!("[window] 上次的位置不在任何螢幕上，退回預設值：{saved:?}");
        return;
    }
    let _ = window.set_position(PhysicalPosition::new(saved.x, saved.y));
    let _ = window.set_size(PhysicalSize::new(saved.width, saved.height));
    if saved.maximized {
        let _ = window.maximize();
    } else {
        let _ = window.unmaximize();
    }
    if let Some(store) = window.app_handle().try_state::<WindowStateStore>() {
        if let Ok(mut normal) = store.normal.lock() {
            if !saved.maximized {
                *normal = Some(saved.clone());
            }
        }
    }
    #[cfg(debug_assertions)]
    crate::logln!("[window] 還原上次幾何：{saved:?}");
}

fn save_now(window: &WebviewWindow) {
    let Some(state) = capture(window) else {
        return;
    };
    if let Some(store) = window.app_handle().try_state::<WindowStateStore>() {
        if !state.maximized {
            if let Ok(mut normal) = store.normal.lock() {
                *normal = Some(state.clone());
            }
        }
        if let Ok(mut last) = store.last_saved.lock() {
            *last = Some(Instant::now());
        }
    }
    if let Err(error) = store(window.app_handle(), &state) {
        // 存視窗狀態失敗不該中斷關窗；只有開發期才留痕
        #[cfg(debug_assertions)]
        crate::logln!("[window] 存視窗狀態失敗：{error}");
        #[cfg(not(debug_assertions))]
        let _ = &error;
    }
}

/// 節流儲存：拖曳中的高頻事件會被吃掉，真的關窗時另外呼叫 `flush`。
fn save_throttled(window: &WebviewWindow) {
    if let Some(store) = window.app_handle().try_state::<WindowStateStore>() {
        if let Ok(last) = store.last_saved.lock() {
            if last.is_some_and(|at| at.elapsed() < SAVE_EVERY) {
                return;
            }
        }
    }
    save_now(window);
}

/// 關窗前／收尾時無條件存一次。
pub fn flush(window: &WebviewWindow) {
    save_now(window);
}

/// 掛上事件監聽（`setup` 裡呼叫）。
pub fn watch(window: &WebviewWindow) {
    let handle = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => save_throttled(&handle),
        WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => flush(&handle),
        _ => {}
    });
}

// ───────────────────────── 獨立視窗的幾何 ─────────────────────────

/// 一顆獨立視窗上次的位置與大小（實際像素）。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DetachedGeometry {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// 節流用的時間戳表（以 sessionId 為鍵；主視窗那張是 `WindowStateStore`，兩邊不共用）。
fn detached_saves() -> &'static Mutex<HashMap<String, Instant>> {
    static TABLE: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn detached_path(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join(DETACHED_FILE))
}

/// 讀全部紀錄。檔案不存在／壞掉都當成空的，不要讓視窗開不起來。
pub fn load_detached(app: &AppHandle) -> Vec<DetachedGeometry> {
    let Some(path) = detached_path(app) else {
        return Vec::new();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_detached(app: &AppHandle, list: &[DetachedGeometry]) -> Result<(), String> {
    let Some(path) = detached_path(app) else {
        return Err("找不到設定目錄".to_string());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("建立設定目錄失敗：{e}"))?;
    }
    let body =
        serde_json::to_string_pretty(list).map_err(|e| format!("序列化獨立視窗幾何失敗：{e}"))?;
    fs::write(path, format!("{body}\n")).map_err(|e| format!("寫入 detached.json 失敗：{e}"))
}

/// 這場會話上次在哪裡。純讀檔，呼叫端自己決定要不要信（螢幕拔掉就落空）。
pub fn detached_geometry(app: &AppHandle, session_id: &str) -> Option<DetachedGeometry> {
    load_detached(app)
        .into_iter()
        .find(|geometry| geometry.session_id == session_id)
}

/// 同一顆會話只留一筆，超過上限就砍最舊的。抽成純函式方便測試。
pub fn upsert_geometry(list: &mut Vec<DetachedGeometry>, geometry: DetachedGeometry) {
    list.retain(|entry| entry.session_id != geometry.session_id);
    list.push(geometry);
    if list.len() > DETACHED_MAX {
        let overflow = list.len() - DETACHED_MAX;
        list.drain(..overflow);
    }
}

/// 記住這次的位置尺寸（節流由呼叫端決定）。
pub fn remember_detached(app: &AppHandle, geometry: DetachedGeometry) {
    let mut list = load_detached(app);
    upsert_geometry(&mut list, geometry);
    if let Err(error) = save_detached(app, &list) {
        #[cfg(debug_assertions)]
        crate::logln!("[window] 存獨立視窗幾何失敗：{error}");
        #[cfg(not(debug_assertions))]
        let _ = &error;
    }
}

/// 忘掉一顆會話的位置（目前沒地方呼叫：關分頁時刻意保留，讓同一顆 sessionFile
/// 之後重開還能擺回原位；真的需要清就從這裡叫）。
pub fn forget_detached(app: &AppHandle, session_id: &str) {
    let mut list = load_detached(app);
    let before = list.len();
    list.retain(|entry| entry.session_id != session_id);
    if list.len() != before {
        let _ = save_detached(app, &list);
    }
}

/// 讀獨立視窗的現況。最大化時不記（位置没意義、尺寸會是整個螢幕）。
fn capture_detached(window: &WebviewWindow, session_id: &str) -> Option<DetachedGeometry> {
    if window.is_maximized().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return None;
    }
    let position = window.outer_position().ok()?;
    let size = window.inner_size().ok()?;
    Some(DetachedGeometry {
        session_id: session_id.to_string(),
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    })
}

fn save_detached_now(window: &WebviewWindow, session_id: &str) {
    if let Some(geometry) = capture_detached(window, session_id) {
        remember_detached(window.app_handle(), geometry);
    }
}

fn save_detached_throttled(window: &WebviewWindow, session_id: &str) {
    if let Ok(mut table) = detached_saves().lock() {
        if table
            .get(session_id)
            .is_some_and(|at| at.elapsed() < SAVE_EVERY)
        {
            return;
        }
        table.insert(session_id.to_string(), Instant::now());
    }
    save_detached_now(window, session_id);
}

/// 掛上獨立視窗的幾何監聽（`detach_session` 建好視窗後呼叫）。
///
/// 跟主視窗的 `watch` 分開：這裡不寫 `window.json`，不會把主視窗的幾何蓋掉。
pub fn watch_detached(window: &WebviewWindow, session_id: &str) {
    let handle = window.clone();
    let id = session_id.to_string();
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => save_detached_throttled(&handle, &id),
        WindowEvent::Destroyed => save_detached_now(&handle, &id),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(x: i32, y: i32, width: u32, height: u32) -> MonitorRect {
        MonitorRect {
            x,
            y,
            width,
            height,
        }
    }

    fn state(x: i32, y: i32) -> WindowState {
        WindowState {
            x,
            y,
            width: 1800,
            height: 1100,
            maximized: false,
        }
    }

    #[test]
    fn parse_rejects_broken_or_empty_state() {
        assert!(parse_state("not json").is_none());
        assert!(parse_state(r#"{"x":0,"y":0,"width":0,"height":0,"maximized":false}"#).is_none());
        let parsed = parse_state(r#"{"x":100,"y":50,"width":1800,"height":1100,"maximized":true}"#);
        assert_eq!(
            parsed,
            Some(WindowState {
                x: 100,
                y: 50,
                width: 1800,
                height: 1100,
                maximized: true,
            })
        );
    }

    #[test]
    fn reachable_when_inside_a_monitor() {
        let monitors = [monitor(0, 0, 2560, 1440), monitor(2560, 0, 2560, 1440)];
        assert!(is_reachable(&state(0, 0), &monitors));
        assert!(is_reachable(&state(2700, 100), &monitors));
    }

    #[test]
    fn unreachable_when_monitor_was_unplugged() {
        let monitors = [monitor(0, 0, 2560, 1440)];
        // 原本在第二顆螢幕，拔掉之後就落空了
        assert!(!is_reachable(&state(3000, 200), &monitors));
        // 負座標且完全在螢幕外
        assert!(!is_reachable(&state(-2000, -1200), &monitors));
    }

    fn geometry(session_id: &str, x: i32) -> DetachedGeometry {
        DetachedGeometry {
            session_id: session_id.to_string(),
            x,
            y: 0,
            width: 920,
            height: 760,
        }
    }

    #[test]
    fn geometry_upsert_keeps_one_entry_per_session() {
        let mut list = Vec::new();
        upsert_geometry(&mut list, geometry("s1", 10));
        upsert_geometry(&mut list, geometry("s2", 20));
        upsert_geometry(&mut list, geometry("s1", 99));
        assert_eq!(list.len(), 2);
        let s1 = list.iter().find(|g| g.session_id == "s1").unwrap();
        assert_eq!(s1.x, 99, "同一顆會話要覆蓋成最新位置，不是多一筆");
    }

    #[test]
    fn geometry_upsert_drops_the_oldest_beyond_the_cap() {
        let mut list = Vec::new();
        for index in 0..(DETACHED_MAX + 3) {
            upsert_geometry(&mut list, geometry(&format!("s{index}"), index as i32));
        }
        assert_eq!(list.len(), DETACHED_MAX);
        assert!(
            !list.iter().any(|g| g.session_id == "s0"),
            "最久沒動到的那筆要先被砍"
        );
        assert!(
            !list.iter().any(|g| g.session_id == "s2"),
            "溢出的任三筆（s0／s1／s2）都要先被砍"
        );
        assert!(list.iter().any(|g| g.session_id == "s3"));
    }
}
