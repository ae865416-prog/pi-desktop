/**
 * 分頁清單在主視窗與獨立視窗之間的**單向廣播**（HANDOFF 第 3 項）。
 *
 * 獨立視窗只裝一顆會話，看不到主視窗的分頁列，所以「切換到別的會話」需要知道
 * 現在有哪些分頁。做法：主視窗把清單 `emit` 出去（Tauri 的 emit 是全 webview 廣播），
 * 獨立視窗 `listen`。反過來不需要 —— 獨立視窗的任何改動都由後端廣播（`windows://changed`）
 * 回主視窗，別再開第二條真相來源。
 */
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";

export const EVENT_TABS = "tabs://changed";
/** 獨立視窗剛開好、對清單一無所知時，主動要一份（`emit` 不會回放舊事件） */
export const EVENT_TABS_REQUEST = "tabs://request";

/** 一筆分頁摘要：只放「切換器要顯示什麼」跟「搬過去要帶什麼」 */
export type TabSummary = {
  /** 前端分頁 key（`s1`／`s2`…），等於後端 RPC 池的 sessionId */
  key: string;
  title: string | null;
  workspace: string | null;
  /** 幾何記憶的穩定鍵（detach 時當 memoryKey 傳） */
  sessionFile: string | null;
  /** true＝現在住在獨立視窗 */
  detached: boolean;
};

export function publishTabs(tabs: TabSummary[]): void {
  void emit(EVENT_TABS, tabs).catch(() => {
    // 沒有獨立視窗在聽（或還沒準備好）不算錯誤
  });
}

export function onTabsChanged(handler: (tabs: TabSummary[]) => void): Promise<UnlistenFn> {
  return listen<TabSummary[]>(EVENT_TABS, (event) => handler(event.payload ?? []));
}

/** 獨立視窗用：告訴主視窗「請再廣播一次分頁清單」 */
export function requestTabs(): void {
  void emit(EVENT_TABS_REQUEST, null).catch(() => {});
}

/** 主視窗用：有人要清單就重新廣播 */
export function onTabsRequest(handler: () => void): Promise<UnlistenFn> {
  return listen(EVENT_TABS_REQUEST, () => handler());
}
