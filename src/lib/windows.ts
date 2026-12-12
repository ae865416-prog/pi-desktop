/**
 * 分頁外移（detach）／收回（dock）的前端 API。
 *
 * 這裡只包 invoke、事件名稱，以及一份「誰住在獨立視窗」的唯讀快取（`detachedIds`，
 * 由 `windows://changed` 維護）。**真相在後端 `WindowRegistry`**
 * （`src-tauri/src/windows.rs`）與 `sessions.svelte.ts`；重開／HMR 之後一律用
 * `listDetached()` 對帳，不要相信自己記的。
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { isDetachedShell, shellSessionId } from "$lib/windowShell.js";

/** 現在住在獨立視窗的 sessionId（主視窗視角；由 `windows://changed` 維護） */
const detachedIds = new Set<string>();
/** listener 只掛一次，HMR 重載也不會疊 */
let watching = false;
/** 想知道「detached 清單變了」的人（`SessionsStore` 就是一個） */
const detachedListeners = new Set<(ids: string[]) => void>();

/** 一次 detach／dock 之後會廣播給所有視窗（payload 是下面這個） */
export const WINDOWS_CHANGED_EVENT = "windows://changed";
/** 只發給主視窗：這顆會話要接回分頁列 */
export const DOCK_EVENT = "dock://dock";
/** 拖曳中預覽（主視窗畫停靠槽、獨立視窗畫提示條） */
export const DOCK_PREVIEW_EVENT = "dock://preview";
/** 只發給主視窗：這顆會話連進程一起關掉了，分頁也要移除 */
export const CLOSED_EVENT = "dock://closed";

export interface DetachedInfo {
  sessionId: string;
  label: string;
}

export interface WindowsChangedPayload {
  detached: DetachedInfo[];
}

export interface DockPayload {
  sessionId: string;
  /**
   * manual＝按了「合併回主視窗」／ghost 右鍵；drop＝拖到主視窗頂部後放開滑鼠；
   * window-closed＝使用者直接關掉獨立視窗
   */
  reason: "manual" | "drop" | "window-closed";
}

/** 拖曳中的預覽：`inside`＝現在放開就會合併 */
export interface DockPreviewPayload {
  sessionId: string;
  inside: boolean;
  /** 游標位置（physical px）；主視窗用它算「放開要插到第幾個分頁」 */
  cursorX: number;
  /** 主視窗的 scale_factor（把 physical 換回 CSS px） */
  scale: number;
}

/** pointerup 拿到的螢幕座標（CSS px）。省略就從主視窗往右下錯開。 */
export interface ScreenPoint {
  x: number;
  y: number;
}

/**
 * 把這顆會話搬到自己的視窗。回傳視窗 label。
 *
 * 進程不會被重開（同名 `rpc_open_session` 會先殺舊的，**千萬不要**在 detach 後再呼叫它）；
 * 失敗會 throw 後端的中文錯誤字串。
 *
 * `follow: true` ＝ **即時外移**：後端建好視窗就叫 `start_dragging()`，把拖曳交給作業系統
 * （Chrome 手感：越線那一刻視窗就出現了，還抓著它繼續拖）。
 *
 * `memoryKey` 是「這顆上次開在哪」的穩定鍵，實務上給 `sessionFile`／`sessionPath`：
 * `sessionId` 每次啟動都重編（s1／s2…），拿它當鍵一重開程式位置就對不上了。
 */
export function detachSession(
  sessionId: string,
  point?: ScreenPoint,
  options?: { follow?: boolean; memoryKey?: string | null },
): Promise<string> {
  return invoke<string>("detach_session", {
    sessionId,
    x: point?.x ?? null,
    y: point?.y ?? null,
    follow: options?.follow ?? null,
    memoryKey: options?.memoryKey ?? null,
  });
}

/** 收回主視窗：關掉那個 webview，進程留著 */
export function dockSession(sessionId: string): Promise<void> {
  return invoke("dock_session", { sessionId });
}

/**
 * 關閉並收掉進程：真的把這顆會話關掉（等於主視窗分頁的 ✕）。
 *
 * 跟 `dockSession` 差在「進程還要不要」：X 按鈕走 dock，這個走真的關。
 */
export function closeDetachedSession(sessionId: string): Promise<void> {
  return invoke("close_detached_session", { sessionId });
}

/** 主視窗收到的事件：那顆會話已經連進程一起關掉了 */
export interface ClosedPayload {
  sessionId: string;
  /** 進程真的有被收掉嗎（休眠分頁早就不在池裡 → false） */
  killed: boolean;
}

/** 把某顆獨立視窗叫到前景（主視窗點 ghost 分頁用） */
export function focusDetached(sessionId: string): Promise<void> {
  return invoke("focus_detached", { sessionId });
}

/** 對帳用：現在哪些會話在獨立視窗裡（已自動清掉關閉的殘留） */
export function listDetached(): Promise<DetachedInfo[]> {
  return invoke<DetachedInfo[]>("list_detached");
}

/**
 * 主視窗回報分頁列看不看得到（`null`＝現在沒有停靠熱區）。
 *
 * 熱區矩形由 Rust 拿主視窗幾何算（頂部 64 CSS px），判定用**游標位置**，不是視窗幾何。
 */
export function setTabStripRect(rect: DOMRect | null): Promise<void> {
  return invoke("set_tab_strip_rect", {
    rect: rect ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height } : null,
  });
}

/**
 * 這一刻「誰在顯示這顆會話」的答案。
 *
 * 一顆會話同一時間只該由一個 webview 渲染記錄，不然兩個視窗會各自長出同一段對話。
 * 主視窗的答案是「不在 registry 裡的就歸我」，獨立視窗只認自己那顆；
 * registry 每次 detach／dock 都廣播，兩邊據此重算（呼叫端在 `RpcStore.#listen`）。
 */
export function isOwnedHere(sessionId: string): boolean {
  if (isDetachedShell) return sessionId === shellSessionId;
  return !detachedIds.has(sessionId);
}

/** 主視窗啟動時對帳一次，然後持續跟 `windows://changed`（只會建立一次 listener） */
export async function watchDetachedWindows(): Promise<void> {
  if (isDetachedShell) return;
  try {
    publishDetached((await listDetached()).map((entry) => entry.sessionId));
  } catch {
    /* 後端還沒起來就先當作沒有 */
  }
  if (watching) return;
  watching = true;
  await listen<WindowsChangedPayload>(WINDOWS_CHANGED_EVENT, (event) => {
    publishDetached((event.payload?.detached ?? []).map((entry) => entry.sessionId));
  });
}

/** 訂閱 detached 清單的變動（回傳取消訂閱）。建立時會先拿到目前的值一次 */
export function onDetachedChange(fn: (ids: string[]) => void): () => void {
  detachedListeners.add(fn);
  fn([...detachedIds]);
  return () => detachedListeners.delete(fn);
}

function publishDetached(ids: string[]): void {
  detachedIds.clear();
  for (const id of ids) detachedIds.add(id);
  const snapshot = [...detachedIds];
  for (const listener of detachedListeners) listener(snapshot);
}
