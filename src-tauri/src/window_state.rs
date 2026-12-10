//! 視窗位置／大小記憶：關掉程式前把幾何存到 `<app_config_dir>/window.json`，下次啟動還原。
//!
//! 座標與尺寸都用**實際像素**（physical），跟 `tauri.conf.json` 的邏輯像素不同層級；
//! 換了 DPI 或螢幕的環境下還原位置會以「左上角是否還落在某顆螢幕上」為門檻，
//! 落空就交回 `tauri.conf.json` 的預設值（ADR-0007），不要去猜。

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

const FILE: &str = "window.json";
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
}
