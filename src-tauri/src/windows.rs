//! 分頁外移成獨立視窗（detach）／收回主視窗（dock）。
//!
//! 真相只有一份：`WindowRegistry`（managed state，sessionId → 視窗）。
//! pi 子進程屬於整個 app（`rpc::RpcPool`），不屬於任何 webview —— 所以 detach／dock
//! **都不動進程**，只是把同一顆會話換一個 webview 顯示。
//!
//! 視窗 label 是 `detached-<sanitize_session_id>`，跟 `capabilities/default.json` 的
//! `"detached-*"` 對上；沒對上＝新視窗 invoke 全被擋（症狀：白畫面＋console 權限錯誤）。
//!
//! 生命週期（唯一會殺進程的入口還是 `rpc_close_session`）：
//! - 分頁 ✕ → 殺進程、移除分頁（不動視窗）
//! - detach → 進程不動，主視窗分頁列移除，registry 記一筆
//! - dock → 進程不動，關視窗 + 通知主視窗接回分頁
//! - 使用者關掉獨立視窗 → 進程不動，`Destroyed` 時發 `dock://dock`

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

use crate::rpc::{sanitize_session_id, RpcPool};
use crate::window_state::MonitorRect;

/// 主視窗（和各獨立視窗）都聽這個：誰現在住在自己的視窗裡。
pub const EVENT_WINDOWS_CHANGED: &str = "windows://changed";
/// 只發給主視窗：這顆會話要接回分頁列。
pub const EVENT_DOCK: &str = "dock://dock";
/// 拖曳中預覽：`{ sessionId, inside }`，主視窗畫停靠槽、獨立視窗畫提示條。
pub const EVENT_DOCK_PREVIEW: &str = "dock://preview";

const LABEL_PREFIX: &str = "detached-";
/// 主視窗頂部熱區的高度（CSS px）：標題列＋分頁列，靠 `scale_factor` 換算。
/// 寧可胖一點也不要「拉回去沒反應」。
const TOP_ZONE_CSS: f64 = 80.0;
/// 熱區左右各放寬多少（CSS px）
const DOCK_PAD_CSS: f64 = 24.0;
/// 獨立視窗「剛被拖過」的判定窗（`Moved` 事件距今 < 300ms 就算正在拖它）
const DRAGGING_WINDOW: Duration = Duration::from_millis(300);
/// 游標輪詢間隔：10ms（Rust 側只是兩個 win32 呼叫，成本可忽略）
const CURSOR_POLL: Duration = Duration::from_millis(10);
/// 獨立視窗剛彈出來的冷卻期：這段時間內不參與自動吸附。
///
/// 沒有它就會出現「拉到桌面空白處放開，卻被主視窗誤吞回去」——因為視窗是跟著游標建的，
/// 放開那一瞬間游標常還在主視窗頂部附近，`down→up` 直接命中熱區。
const DOCK_COOLDOWN: Duration = Duration::from_millis(500);
/// 即時外移時，新視窗上緣要落在游標下方多少（CSS px）—— 讓標題列剛好被抓住
const FOLLOW_TOP_OFFSET_CSS: f64 = 14.0;
/// 即時外移後等多久再叫 `start_dragging`（要等 webview 出來才有錨點）
const FOLLOW_DRAG_DELAY: Duration = Duration::from_millis(60);
const DEFAULT_WIDTH: f64 = 920.0;
const DEFAULT_HEIGHT: f64 = 760.0;
const MIN_WIDTH: f64 = 420.0;
const MIN_HEIGHT: f64 = 500.0;
/// 視窗離螢幕邊緣至少留這麼多 physical px
const MARGIN: i32 = 8;
/// 沒有指定落點時，從主視窗往右下錯開這麼多
const CASCADE: i32 = 32;

/// registry 的一筆：哪顆會話住在哪個視窗。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachedInfo {
    pub session_id: String,
    pub label: String,
}

/// sessionId → 獨立視窗。前端要對帳一律問 `list_detached`，不要自己記。
#[derive(Default)]
pub struct WindowRegistry(pub Mutex<HashMap<String, DetachedInfo>>);

/// 主視窗頂部熱區（**physical px**）。前端只負責說「分頁列現在看不看得到」，
/// 矩形本身由 Rust 拿主視窗幾何算（標題列＋分頁列那 64 CSS px）。
#[derive(Default)]
pub struct DockTarget(pub Mutex<Option<ScreenRect>>);

/// 每顆獨立視窗現在的矩形與「最後一次被移動的時間」（游標判定「正在拖哪一顆」用）。
#[derive(Default)]
pub struct DockTracker(pub Mutex<HashMap<String, MoveState>>);

#[derive(Clone, Copy, Debug)]
pub struct MoveState {
    /// 視窗外框矩形（physical px）
    pub rect: ScreenRect,
    /// 最後一次收到 `Moved` 的時間（或建立時間）
    pub last_moved: Instant,
    /// 視窗建立時間：剛彈出來的一段時間內不要自動吸附（見 `DOCK_COOLDOWN`）
    pub created: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct WindowsChangedPayload {
    detached: Vec<DetachedInfo>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DockPayload {
    session_id: String,
    /// manual＝按了「合併回主視窗」／ghost 右鍵；drag＝拖到分頁列旁邊停手；
    /// window-closed＝使用者直接關掉獨立視窗（分頁要回來，但不要殺進程）
    reason: &'static str,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DockPreviewPayload {
    session_id: String,
    inside: bool,
    /// 游標位置（physical px）：主視窗用它算「放開會插到第幾個分頁」
    cursor_x: f64,
    /// 主視窗的 scale_factor（前端把 physical 換回 CSS px）
    scale: f64,
}

/// 視窗 label。sessionId 可能帶 `/`、`:` 之類的檔名字元，全部走同一套消毒。
pub fn label_for(session_id: &str) -> String {
    format!("{LABEL_PREFIX}{}", sanitize_session_id(session_id))
}

/// 只給 query string 用的最小編碼（sessionId 正常是 uuid，這只是防守）。
fn encode_query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 獨立視窗要載入的路徑。`index.html` 帶 query 才會被 Tauri 當成「路徑＋參數」，
/// 前端靠它判斷自己是哪一種殼（`src/lib/windowShell.ts`）。
pub fn app_url(session_id: &str) -> String {
    format!(
        "index.html?detached=1&sessionId={}",
        encode_query_value(session_id)
    )
}

fn monitor_rects(app: &AppHandle) -> Vec<MonitorRect> {
    let Ok(monitors) = app.available_monitors() else {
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

/// 離該點最近（或包含該點）的螢幕。
fn nearest_monitor(point: (i32, i32), monitors: &[MonitorRect]) -> Option<&MonitorRect> {
    let (px, py) = (point.0 as i64, point.1 as i64);
    let contains = |m: &MonitorRect| {
        px >= m.x as i64
            && px < m.x as i64 + m.width as i64
            && py >= m.y as i64
            && py < m.y as i64 + m.height as i64
    };
    monitors.iter().find(|m| contains(m)).or_else(|| {
        monitors.iter().min_by_key(|m| {
            let dx = px - (m.x as i64 + m.width as i64 / 2);
            let dy = py - (m.y as i64 + m.height as i64 / 2);
            dx * dx + dy * dy
        })
    })
}

/// 把想放的位置夾進螢幕裡（純函式，方便測試）。螢幕比視窗小時就貼左上。
fn fit_inside(preferred: (i32, i32), size: (u32, u32), monitors: &[MonitorRect]) -> (i32, i32) {
    let Some(monitor) = nearest_monitor(preferred, monitors) else {
        return preferred;
    };
    let clamp_axis = |want: i32, origin: i32, extent: u32, need: u32| {
        let low = origin + MARGIN;
        let high = origin + extent as i32 - need as i32 - MARGIN;
        if high < low {
            origin
        } else {
            want.clamp(low, high)
        }
    };
    (
        clamp_axis(preferred.0, monitor.x, monitor.width, size.0),
        clamp_axis(preferred.1, monitor.y, monitor.height, size.1),
    )
}

fn lock_registry<'a>(
    registry: &'a State<'_, WindowRegistry>,
) -> Result<std::sync::MutexGuard<'a, HashMap<String, DetachedInfo>>, String> {
    registry
        .0
        .lock()
        .map_err(|_| "視窗登記簿的鎖壞了".to_string())
}

/// 清掉「視窗已經不在了」的殘留，回傳還活著的清單。
fn prune(app: &AppHandle, registry: &State<'_, WindowRegistry>) -> Result<Vec<DetachedInfo>, String> {
    let mut guard = lock_registry(registry)?;
    guard.retain(|_, info| app.get_webview_window(&info.label).is_some());
    let mut out: Vec<DetachedInfo> = guard.values().cloned().collect();
    out.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    Ok(out)
}

fn broadcast(app: &AppHandle, detached: Vec<DetachedInfo>) {
    let _ = app.emit(EVENT_WINDOWS_CHANGED, WindowsChangedPayload { detached });
}

fn dock_payload(session_id: &str, reason: &'static str) -> DockPayload {
    DockPayload {
        session_id: session_id.to_string(),
        reason,
    }
}

/// 這顆會話的 pi 進程還活著嗎？（`try_wait` 會回收已死的子進程）
fn session_alive(pool: &State<'_, RpcPool>, session_id: &str) -> bool {
    let Ok(mut guard) = pool.0.lock() else {
        return false;
    };
    match guard.get_mut(session_id) {
        Some(runtime) => !matches!(runtime.child.try_wait(), Ok(Some(_))),
        None => false,
    }
}

/// 把一顆會話搬到自己的視窗。回傳視窗 label。
///
/// `x`／`y` 是 `pointerup`／`pointermove` 的 `screenX`／`screenY`（CSS px＝邏輯 px），
/// 省略就從主視窗錯開。
///
/// `follow = Some(true)`：**即時外移** —— 視窗上緣直接對到游標下方、建立完馬上
/// `start_dragging()`，使用者放手前就已經抓著真的獨立視窗在拖（Chrome 手感）。
///
/// **一定要 `async`**：同步 command 是在 webview 的訊息執行緒（＝主執行緒）跑，
/// 而 `WebviewWindowBuilder::build()` 會把建立請求丟給事件圈再等回覆 —— 在同步
/// command 裡呼叫就是自己等自己，整個 app 卡死（因此 `async fn` 走 tokio 執行緒）。
#[tauri::command]
pub async fn detach_session(
    app: AppHandle,
    registry: State<'_, WindowRegistry>,
    pool: State<'_, RpcPool>,
    session_id: String,
    x: Option<f64>,
    y: Option<f64>,
    follow: Option<bool>,
    // 幾何記憶的穩定鍵：用 `sessionFile`（jsonl 路徑）活過重啟，
    // 省略就用 `session_id`（同一次執行間外移／收回也對得上）
    memory_key: Option<String>,
) -> Result<String, String> {
    let session_id = session_id.trim().to_string();
    if session_id.is_empty() {
        return Err("sessionId 不能是空的".to_string());
    }
    if !session_alive(&pool, &session_id) {
        return Err(format!("會話 {session_id} 沒在跑，先開起來再外移"));
    }
    let memory_key = memory_key
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
        .unwrap_or_else(|| session_id.clone());

    let label = label_for(&session_id);

    // 已經在獨立視窗裡：不要重開（重開會多一顆 webview 搶同一條事件流），聚焦就好
    if let Some(existing) = lock_registry(&registry)?.get(&session_id).cloned() {
        if let Some(window) = app.get_webview_window(&existing.label) {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            return Ok(existing.label);
        }
    }
    // 視窗真的不在了（例如被系統關掉）：先清掉殘留再重建
    prune(&app, &registry)?;

    let scale = app
        .get_webview_window("main")
        .and_then(|w| w.scale_factor().ok())
        .unwrap_or(1.0);

    let follow_drag = follow.unwrap_or(false);
    let monitors = monitor_rects(&app);

    // 上次這顆會話被拖到哪裡、開多大：能搆到螢幕才信，拔螢幕就退回預設（ADR-0007）
    let memory = crate::window_state::detached_geometry(&app, &memory_key);
    let memory_position = memory.as_ref().and_then(|geometry| {
        let remembered = crate::window_state::WindowState {
            x: geometry.x,
            y: geometry.y,
            width: geometry.width,
            height: geometry.height,
            maximized: false,
        };
        crate::window_state::is_reachable(&remembered, &monitors)
            .then_some((geometry.x, geometry.y))
    });
    let size_physical = memory
        .as_ref()
        .map(|geometry| (geometry.width, geometry.height))
        .filter(|(width, height)| {
            *width >= (MIN_WIDTH * scale).round() as u32 && *height >= (MIN_HEIGHT * scale).round() as u32
        })
        .unwrap_or((
            (DEFAULT_WIDTH * scale).round() as u32,
            (DEFAULT_HEIGHT * scale).round() as u32,
        ));

    let preferred = match (x, y) {
        (Some(px), Some(py)) => {
            let offset = if follow_drag {
                // 讓新視窗的標題列剛好落在游標下方（往左一半，寬度中心對到游標）
                (FOLLOW_TOP_OFFSET_CSS * scale).round() as i32
            } else {
                0
            };
            let center = ((px * scale).round() as i32, (py * scale).round() as i32);
            let half = ((DEFAULT_WIDTH * scale) / 2.0).round() as i32;
            (center.0 - half, center.1 - offset)
        }
        _ => memory_position.unwrap_or_else(|| {
            app.get_webview_window("main")
                .and_then(|w| w.outer_position().ok())
                .map(|p| (p.x + CASCADE, p.y + CASCADE))
                .unwrap_or((0, 0))
        }),
    };

    let (px, py) = fit_inside(preferred, size_physical, &monitors);
    // builder 的 position／size 都是邏輯座標，換回去
    let logical_x = px as f64 / scale;
    let logical_y = py as f64 / scale;
    let logical_width = size_physical.0 as f64 / scale;
    let logical_height = size_physical.1 as f64 / scale;

    let window = WebviewWindowBuilder::new(&app, &label, WebviewUrl::App(app_url(&session_id).into()))
        .title(format!("Pi desktop — {session_id}"))
        .inner_size(logical_width, logical_height)
        .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
        .position(logical_x, logical_y)
        .focused(true)
        .build()
        .map_err(|e| format!("開獨立視窗失敗：{e}"))?;
    crate::logln!("[windows] window built {label}");

    // 記住這顆獨立視窗的幾何（拖到哪裡、開多大），下次外移擺回原位
    crate::window_state::watch_detached(&window, &memory_key);

    // 把新視窗先種進 tracker：停靠判定看的是這張表，沒種就等於「這顆不存在」，
    // 游標一進熱區永遠不會亮綠框（因為剛建好的視窗還沒收到任何 Moved）。
    {
        let position = window.outer_position().unwrap_or_default();
        let size = window.outer_size().unwrap_or_default();
        if let Ok(mut tracker) = app.state::<DockTracker>().0.lock() {
            tracker.insert(
                label.clone(),
                MoveState {
                    rect: ScreenRect {
                        x: position.x as f64,
                        y: position.y as f64,
                        width: size.width as f64,
                        height: size.height as f64,
                    },
                    last_moved: Instant::now(),
                    created: Instant::now(),
                },
            );
        }
    }

    // 即時外移：等 webview 真的出來（有 HWND 可以抓）就叫作業系統接手拖曳。
    // 為何丟到另一條執行緒：`start_dragging()` 會進到 OS 的 modal move loop，
    // 命令本身要立刻回（前端才不會等到放手才收到 promise）。
    if follow_drag {
        let drag_handle = app.clone();
        let drag_label = label.clone();
        std::thread::spawn(move || {
            std::thread::sleep(FOLLOW_DRAG_DELAY);
            let Some(window) = drag_handle.get_webview_window(&drag_label) else {
                return;
            };
            let _ = window.set_focus();
            match window.start_dragging() {
                Ok(()) => crate::logln!("[windows] start_dragging {drag_label}"),
                Err(error) => crate::logln!("[windows] start_dragging failed {drag_label}: {error}"),
            }
        });
    }

    // 使用者按 X／Alt+F4：進程留著，通知主視窗把分頁接回去
    // 拖到分頁列附近停手：同一個 callback 順手餵 tracker（真正的合併交給 watcher thread，
    // 因為停手判定需要「等 250ms 沒有人再動」）
    let handle = app.clone();
    let watched = label.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Moved(position) = event {
            let Some(size) = handle
                .get_webview_window(&watched)
                .and_then(|w| w.outer_size().ok())
            else {
                return;
            };
            let rect = ScreenRect {
                x: position.x as f64,
                y: position.y as f64,
                width: size.width as f64,
                height: size.height as f64,
            };
            if let Ok(mut tracker) = handle.state::<DockTracker>().0.lock() {
                tracker.insert(
                    watched.clone(),
                    MoveState {
                        rect,
                        last_moved: Instant::now(),
                        created: Instant::now(),
                    },
                );
            }
            return;
        }
        if let WindowEvent::Resized(size) = event {
            if let Ok(mut tracker) = handle.state::<DockTracker>().0.lock() {
                if let Some(state) = tracker.get_mut(&watched) {
                    state.rect.width = size.width as f64;
                    state.rect.height = size.height as f64;
                }
            }
            return;
        }
        if !matches!(event, WindowEvent::Destroyed) {
            return;
        }
        if let Ok(mut tracker) = handle.state::<DockTracker>().0.lock() {
            tracker.remove(&watched);
        }
        let registry = handle.state::<WindowRegistry>();
        let removed = lock_registry(&registry).ok().and_then(|mut guard| {
            let session_id = guard
                .iter()
                .find(|(_, info)| info.label == watched)
                .map(|(id, _)| id.clone())?;
            guard.remove(&session_id);
            Some(session_id)
        });
        if let Some(session_id) = removed {
            // 從 registry 移除＝使用者真的關掉視窗（dock 是「先移除再 destroy」，不會走到這）
            let _ = handle.emit_to("main", EVENT_DOCK, dock_payload(&session_id, "window-closed"));
        }
        let detached = prune(&handle, &handle.state::<WindowRegistry>()).unwrap_or_default();
        broadcast(&handle, detached);
    });

    {
        let mut guard = lock_registry(&registry)?;
        guard.insert(
            session_id.clone(),
            DetachedInfo {
                session_id: session_id.clone(),
                label: label.clone(),
            },
        );
    }
    broadcast(&app, prune(&app, &registry)?);

    crate::logln!("[windows] detach {session_id} → {label} at {px},{py}");
    Ok(label)
}

/// 把一顆會話從獨立視窗收回主視窗。進程不動，只是關掉那個 webview。
#[tauri::command]
pub async fn dock_session(app: AppHandle, session_id: String) -> Result<(), String> {
    let session_id = session_id.trim().to_string();
    if session_id.is_empty() {
        return Err("sessionId 不能是空的".to_string());
    }
    dock_internal(&app, &session_id, "manual")
}

/// 實際的合併：registry 移除 → 清 tracker → destroy 視窗 → 叫主視窗接回分頁。
///
/// 提供給命令（使用者按鈕）與 watcher thread（拖到熱區停手）共用。
fn dock_internal(app: &AppHandle, session_id: &str, reason: &'static str) -> Result<(), String> {
    // 先從 registry 移除，Destroyed 的處理器才不會把「主動 dock」誤判成「使用者關視窗」
    let registry = app.state::<WindowRegistry>();
    let entry = lock_registry(&registry)?.remove(session_id);
    if let Some(info) = &entry {
        if let Ok(mut tracker) = app.state::<DockTracker>().0.lock() {
            tracker.remove(&info.label);
        }
        if let Some(window) = app.get_webview_window(&info.label) {
            let _ = window.destroy();
        }
    }
    let _ = app.emit_to("main", EVENT_DOCK, dock_payload(session_id, reason));
    broadcast(app, prune(app, &registry)?);
    Ok(())
}

/// 游標座標落在哪一顆獨立視窗上（前端拖曳分頁時問的；座標是 CSS px）。
///
/// 直接讀視窗現況，不信 `DockTracker`：剛建好或剛搬動的視窗在 tracker 裡可能還沒更新，
/// 而這個判斷要影響「要不要把分頁換過去」，錯一次就是使用者手勢白費。
#[tauri::command]
pub fn window_at(
    app: AppHandle,
    registry: State<'_, WindowRegistry>,
    x: f64,
    y: f64,
) -> Result<Option<DetachedInfo>, String> {
    let scale = app
        .get_webview_window("main")
        .and_then(|window| window.scale_factor().ok())
        .unwrap_or(1.0);
    let (px, py) = (x * scale, y * scale);
    let guard = lock_registry(&registry)?;
    for info in guard.values() {
        let Some(window) = app.get_webview_window(&info.label) else {
            continue;
        };
        let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
            continue;
        };
        let (left, top) = (position.x as f64, position.y as f64);
        let (right, bottom) = (left + size.width as f64, top + size.height as f64);
        if px >= left && px <= right && py >= top && py <= bottom {
            return Ok(Some(info.clone()));
        }
    }
    Ok(None)
}

/// 把 `session_id` 那顆換進 `target_session` 的獨立視窗（拖著分頁丟到別人身上）。
///
/// 在同一個視窗裡 `navigate` 到新會話：不開新視窗、不殺進程，`target_session` 那顆
/// 只是變回主視窗分頁（由 `windows://changed` 廣播帶回去）。
/// 用 `async`：`navigate` 會等 webview 回應，同步 command 會自己等自己（同 detach 的坑）。
#[tauri::command]
pub async fn hand_off_to(
    app: AppHandle,
    registry: State<'_, WindowRegistry>,
    session_id: String,
    target_session: String,
) -> Result<(), String> {
    let session_id = session_id.trim().to_string();
    let target_session = target_session.trim().to_string();
    if session_id.is_empty() || target_session.is_empty() {
        return Err("兩邊的 sessionId 都不能是空的".to_string());
    }
    if session_id == target_session {
        return Ok(());
    }
    let label = lock_registry(&registry)?
        .get(&target_session)
        .map(|info| info.label.clone())
        .ok_or_else(|| format!("會話 {target_session} 不在獨立視窗裡"))?;
    let Some(window) = app.get_webview_window(&label) else {
        let _ = lock_registry(&registry)?.remove(&target_session);
        broadcast(&app, prune(&app, &registry)?);
        return Err(format!("會話 {target_session} 的視窗已經關了"));
    };

    // 用現在的 URL 組新的（dev 是 localhost:1420、正式版是 tauri.localhost）
    let base = window.url().map_err(|e| format!("讀視窗網址失敗：{e}"))?;
    let origin = match (base.scheme(), base.host_str()) {
        (scheme, Some(host)) => format!("{scheme}://{host}"),
        _ => "http://tauri.localhost".to_string(),
    };
    let target = tauri::Url::parse(&format!("{origin}/{}", app_url(&session_id)))
        .map_err(|e| format!("組視窗網址失敗：{e}"))?;
    window
        .navigate(target)
        .map_err(|e| format!("換會話失敗：{e}"))?;

    {
        let mut guard = lock_registry(&registry)?;
        guard.remove(&target_session);
        guard.insert(
            session_id.clone(),
            DetachedInfo {
                session_id: session_id.clone(),
                label: label.clone(),
            },
        );
    }
    broadcast(&app, prune(&app, &registry)?);
    crate::logln!("[windows] hand off {session_id} → {label} (was {target_session})");
    Ok(())
}

/// 主視窗點 ghost 分頁：把那顆獨立視窗叫到前景（視窗不在了就回錯誤，讓前端對帳）。
#[tauri::command]
pub async fn focus_detached(
    app: AppHandle,
    registry: State<'_, WindowRegistry>,
    session_id: String,
) -> Result<(), String> {
    let label = lock_registry(&registry)?
        .get(&session_id)
        .map(|info| info.label.clone())
        .ok_or_else(|| format!("會話 {session_id} 不在獨立視窗裡"))?;
    let Some(window) = app.get_webview_window(&label) else {
        // 視窗已經被系統收掉了：清掉殘留，前端收到錯誤後會重讀清單
        let _ = lock_registry(&registry)?.remove(&session_id);
        broadcast(&app, prune(&app, &registry)?);
        return Err(format!("會話 {session_id} 的視窗已經關了"));
    };
    let _ = window.show();
    let _ = window.unminimize();
    window.set_focus().map_err(|e| format!("切到獨立視窗失敗：{e}"))
}

/// 前端對帳用：現在有哪些會話在獨立視窗裡。
#[tauri::command]
pub async fn list_detached(
    app: AppHandle,
    registry: State<'_, WindowRegistry>,
) -> Result<Vec<DetachedInfo>, String> {
    prune(&app, &registry)
}

/// 主視窗回報「分頁列看不看得到」。
///
/// 前端只送「有／沒有」＋分頁列自己的矩形（只用來判斷是否真的顯示），熱區矩形由 Rust
/// 拿主視窗幾何算：**外框頂端往下 64 CSS px**（標題列＋分頁列）—— 人眼對的是游標，
/// 不是視窗幾何中心，所以判定也以游標為準（見 `spawn_dock_watcher`）。
/// `rect = None` 代表分頁列現在不顯示（收起來就不該是熱區）。
#[tauri::command]
pub async fn set_tab_strip_rect(
    app: AppHandle,
    target: State<'_, DockTarget>,
    rect: Option<ScreenRect>,
) -> Result<(), String> {
    let mut guard = target
        .0
        .lock()
        .map_err(|_| "分頁列熱區的鎖壞了".to_string())?;
    *guard = match rect.filter(|r| r.width > 0.0 && r.height > 0.0) {
        None => None,
        Some(_strip) => {
            let Some(window) = app.get_webview_window("main") else {
                return Ok(());
            };
            let scale = window.scale_factor().unwrap_or(1.0);
            let origin = window.outer_position().unwrap_or_default();
            let size = window.outer_size().unwrap_or_default();
            // 左右各放寬 24 CSS px，寫進 zone 本身（窗台判定就不必再帶容差）
            let pad = DOCK_PAD_CSS * scale;
            let zone = ScreenRect {
                x: origin.x as f64 - pad,
                y: origin.y as f64,
                width: size.width as f64 + pad * 2.0,
                height: TOP_ZONE_CSS * scale,
            };
            crate::logln!(
                "[windows] dock zone {} , {} {}x{}",
                zone.x,
                zone.y,
                zone.width,
                zone.height
            );
            Some(zone)
        }
    };
    Ok(())
}

/// 游標位置（screen physical px）與左鍵狀態。
#[cfg(windows)]
mod mouse {
    #[repr(C)]
    #[derive(Default, Clone, Copy, Debug)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(point: *mut Point) -> i32;
        fn GetAsyncKeyState(vkey: i32) -> i16;
    }

    /// 目前游標位置。拿不到就回 `None`（例如在沒有互動桌面的 session）。
    pub fn cursor() -> Option<Point> {
        let mut point = Point::default();
        let ok = unsafe { GetCursorPos(&mut point) };
        if ok == 0 {
            None
        } else {
            Some(point)
        }
    }

    /// 左鍵現在是不是按著（`GetAsyncKeyState` 的最高位＝目前按下）。
    pub fn left_down() -> bool {
        (unsafe { GetAsyncKeyState(0x01) } as u16 & 0x8000) != 0
    }
}

#[cfg(not(windows))]
mod mouse {
    #[derive(Default, Clone, Copy, Debug)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }
    pub fn cursor() -> Option<Point> {
        None
    }
    pub fn left_down() -> bool {
        false
    }
}

/// 游標在不在主視窗頂部熱區裡（純函式，方便測試）。容差已經寫進 zone 了。
fn cursor_in_zone(zone: Option<ScreenRect>, cursor: (i32, i32)) -> bool {
    let Some(zone) = zone else {
        return false;
    };
    let (x, y) = (cursor.0 as f64, cursor.1 as f64);
    x >= zone.x && x <= zone.x + zone.width && y >= zone.y && y <= zone.y + zone.height
}

/// 這顆獨立視窗「現在是使用者拖著的那顆」嗎？
///
/// 兩個線索任一個成立就算（**故意寬鬆**：Windows 拖視窗時 `Moved` 會晚一點到，
/// 抓在標題列偏下方也常讓「游標壓在標題帶」這種嚴格條件失效，實機就一直不亮綠框）：
/// - 最近 300ms 內有 `Moved`（正在被拖）
/// - 視窗是聚焦的（拖曳中一定是前景）
fn is_dragging_window(state: &MoveState, focused: bool) -> bool {
    // 剛彈出來的視窗還在冷卻期：不參與吸附（拉到空白處放開就不會被誤吞）
    if state.created.elapsed() < DOCK_COOLDOWN {
        return false;
    }
    focused || state.last_moved.elapsed() < DRAGGING_WINDOW
}

/// 停靠判定：輪詢「游標在哪」與「左鍵還按著嗎」。
///
/// 為什麼不是看 `WindowEvent::Moved`：使用者對準的是**游標**（人眼看著滑鼠往分頁列去），
/// 還沒放開時視窗就停在那裡了，光等事件永遠等不到「放開」。
/// - 有任何一顆獨立視窗正在被拖（見 `is_dragging_window`）且游標進主視窗頂部 80px 帶
///   → 廣播預覽（綠框）
/// - 左鍵一放（`down: true → false`）→ 立刻合併，不用乾等
/// - 游標離開 → 立刻取消綠框
pub fn spawn_dock_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        let mut was_down = false;
        let mut preview: Option<String> = None;
        let mut dragging_key: Option<String> = None;
        loop {
            std::thread::sleep(CURSOR_POLL);
            // 前端要把 physical 游標換回 CSS px 才能算「插到第幾個分頁」
            let scale = app
                .get_webview_window("main")
                .and_then(|window| window.scale_factor().ok())
                .unwrap_or(1.0);
            let zone = app
                .state::<DockTarget>()
                .0
                .lock()
                .ok()
                .and_then(|guard| *guard);
            let candidates: Vec<(String, String, MoveState)> = {
                let tracker = app.state::<DockTracker>();
                let Ok(guard) = tracker.0.lock() else {
                    continue;
                };
                let registry = app.state::<WindowRegistry>();
                let Ok(windows) = lock_registry(&registry) else {
                    continue;
                };
                guard
                    .iter()
                    .filter_map(|(label, state)| {
                        let session_id = windows
                            .iter()
                            .find(|(_, info)| &info.label == label)
                            .map(|(id, _)| id.clone())?;
                        Some((label.clone(), session_id, *state))
                    })
                    .collect()
            };
            if candidates.is_empty() {
                if let Some(session_id) = preview.take() {
                    let _ = app.emit(
                        EVENT_DOCK_PREVIEW,
                        DockPreviewPayload {
                            session_id,
                            inside: false,
                            cursor_x: 0.0,
                            scale,
                        },
                    );
                }
                was_down = false;
                dragging_key = None;
                continue;
            }
            let Some(cursor) = mouse::cursor() else {
                continue;
            };
            let down = mouse::left_down();

            // 「正在拖的那一顆」：聚焦或剛移動過（多顆時取最近移動的那個）。
            // 都沒有的話，**只剩一顆獨立視窗就直接當它** —— 使用者願意把游標移到分頁列，
            // 意圖已经很清楚；真正會不會合併還要看「左鍵放開」那個瞬間（見下面的 was_down）。
            let dragging = candidates
                .iter()
                .filter(|(label, _, state)| {
                    let focused = app
                        .get_webview_window(label)
                        .and_then(|window| window.is_focused().ok())
                        .unwrap_or(false);
                    is_dragging_window(state, focused)
                })
                .max_by_key(|(_, _, state)| state.last_moved.elapsed().as_millis() as u64)
                .map(|(_, session_id, _)| session_id.clone())
                .or_else(|| {
                    // 只有一顆時不需要猜（多顆才交給焦點／Moved 決定）
                    (candidates.len() == 1).then(|| candidates[0].1.clone())
                });
            if dragging_key != dragging {
                crate::logln!(
                    "[windows] dragging {:?} cursor {},{}",
                    dragging,
                    cursor.x,
                    cursor.y
                );
                dragging_key = dragging.clone();
            }
            let inside = dragging.is_some() && cursor_in_zone(zone, (cursor.x, cursor.y));

            // 預覽狀態機：進入→開框、離開→關框、換顆→先關舊再開新
            if inside {
                if let Some(session_id) = &dragging {
                    if preview.as_deref() != Some(session_id.as_str()) {
                        if let Some(previous) = preview.take() {
                            let _ = app.emit(
                                EVENT_DOCK_PREVIEW,
                                DockPreviewPayload {
                                    session_id: previous,
                                    inside: false,
                                    cursor_x: 0.0,
                                    scale,
                                },
                            );
                        }
                        preview = Some(session_id.clone());
                        crate::logln!("[windows] dock preview on for {session_id}");
                        let _ = app.emit(
                            EVENT_DOCK_PREVIEW,
                            DockPreviewPayload {
                                session_id: session_id.clone(),
                                inside: true,
                                cursor_x: cursor.x as f64,
                                scale,
                            },
                        );
                    }
                }
            } else if let Some(previous) = preview.take() {
                // 游標一走開就取消，絕不半路硬吞
                let _ = app.emit(
                    EVENT_DOCK_PREVIEW,
                    DockPreviewPayload {
                        session_id: previous,
                        inside: false,
                        cursor_x: 0.0,
                        scale,
                    },
                );
            }

            if inside && was_down && !down {
                if let Some(session_id) = dragging.clone() {
                    preview = None;
                    let _ = app.emit(
                        EVENT_DOCK_PREVIEW,
                        DockPreviewPayload {
                            session_id: session_id.clone(),
                            inside: false,
                            // 放開的位置也帶上：前端做最後一次插入位置確認
                            cursor_x: cursor.x as f64,
                            scale,
                        },
                    );
                    if let Err(error) = dock_internal(&app, &session_id, "drop") {
                        crate::logln!("[windows] dock on release failed {session_id}: {error}");
                    } else {
                        crate::logln!("[windows] dock on release {session_id}");
                    }
                    dragging_key = None;
                }
            }
            was_down = down;
        }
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

    #[test]
    fn label_is_prefixed_and_filename_safe() {
        let label = label_for("2026/a:b");
        assert!(label.starts_with(LABEL_PREFIX));
        assert!(label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        // 同一個 id 永遠同一個 label（registry 才對得上）
        assert_eq!(label, label_for("2026/a:b"));
        // 不同 id 不會撞在一起（尾巴帶雜湊）
        assert_ne!(label_for("a/b"), label_for("a_b"));
    }

    #[test]
    fn url_carries_detached_flag_and_id() {
        assert_eq!(
            app_url("abc-123"),
            "index.html?detached=1&sessionId=abc-123"
        );
        assert_eq!(encode_query_value("a b&c"), "a%20b%26c");
    }

    #[test]
    fn fit_inside_clamps_to_the_monitor_under_the_point() {
        let monitors = [monitor(0, 0, 1920, 1080), monitor(1920, 0, 1920, 1080)];
        let size = (920, 760);
        // 點在第二顆螢幕、但視窗會凸出去 → 貼右邊界
        let (x, y) = fit_inside((3700, -50), size, &monitors);
        assert_eq!(x, 1920 + 1920 - 920 - MARGIN);
        assert_eq!(y, MARGIN);
        // 正常範圍內不動
        assert_eq!(fit_inside((200, 200), size, &monitors), (200, 200));
    }

    #[test]
    fn fit_inside_keeps_point_when_no_monitor_info() {
        assert_eq!(fit_inside((123, 456), (800, 600), &[]), (123, 456));
    }

    fn window_state(x: f64, y: f64, width: f64, height: f64) -> MoveState {
        MoveState {
            rect: ScreenRect {
                x,
                y,
                width,
                height,
            },
            // 測試預設「早就建好了」：冷卻期不參與，避免把每條測試都弄成涼的
            last_moved: Instant::now(),
            created: Instant::now() - DOCK_COOLDOWN - Duration::from_millis(1),
        }
    }

    #[test]
    fn cursor_zone_covers_the_whole_top_band_with_padding() {
        // 主視窗 (960,390)，寬 1920；熱區＝頂部 80 CSS × 1.5 = 120 physical，左右各放寬 36
        let zone = Some(ScreenRect {
            x: 960.0 - 36.0,
            y: 390.0,
            width: 1920.0 + 72.0,
            height: 120.0,
        });
        // 標題列、分頁列、以及熱區上緣 → 都算（人眼看的是游標）
        assert!(cursor_in_zone(zone, (1880, 400)));
        assert!(cursor_in_zone(zone, (1000, 392)));
        assert!(cursor_in_zone(zone, (1880, 505)));
        // 左右容差邊界（放寬 24 CSS px）
        assert!(cursor_in_zone(zone, (930, 430)));
        assert!(!cursor_in_zone(zone, (900, 430)));
        // 視窗下半部／外面 → 不算
        assert!(!cursor_in_zone(zone, (1880, 600)));
        assert!(!cursor_in_zone(zone, (500, 430)));
        // 沒有熱區（分頁列收起來）＝永遠不合併
        assert!(!cursor_in_zone(None, (1880, 430)));
    }

    #[test]
    fn dragging_window_is_focused_or_moved_within_300ms() {
        let fresh = window_state(300.0, 200.0, 1400.0, 1000.0);
        // 剛建立／剛移動過 → 算正在拖
        assert!(is_dragging_window(&fresh, false));
        // 焦點也算
        assert!(is_dragging_window(&fresh, true));
        // 很久沒動又沒焦點 → 不算（避免只是路過的綠框）
        let stale = MoveState {
            last_moved: Instant::now() - Duration::from_millis(400),
            ..fresh
        };
        assert!(!is_dragging_window(&stale, false));
        assert!(is_dragging_window(&stale, true));
    }

    #[test]
    fn freshly_created_window_is_not_a_dock_candidate() {
        // 剛彈出來的視窗：冷卻期內不參與吸附（不然「拉到桌面放開」會被主視窗誤吞）
        let brand_new = MoveState {
            rect: ScreenRect {
                x: 0.0,
                y: 0.0,
                width: 900.0,
                height: 700.0,
            },
            last_moved: Instant::now(),
            created: Instant::now(),
        };
        assert!(!is_dragging_window(&brand_new, true));
        // 過了冷卻期、而且有焦點 → 可以吸
        let settled = MoveState {
            created: Instant::now() - DOCK_COOLDOWN - Duration::from_millis(1),
            ..brand_new
        };
        assert!(is_dragging_window(&settled, true));
    }

    #[test]
    fn monitor_too_small_falls_back_to_origin() {
        let monitors = [monitor(100, 100, 400, 300)];
        assert_eq!(fit_inside((5000, 5000), (920, 760), &monitors), (100, 100));
    }
}
