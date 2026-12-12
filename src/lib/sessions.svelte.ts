/**
 * 多會話的持有者（第 2 期；第 7 期補：分頁還原、上限前置檢查、分頁排序）。
 *
 * 一顆會話 ＝ 一個 `RpcStore` 實例（自己的 items／統計／計時器／operations／changes／
 * composer）。元件一律照舊 import `rpc`／`operations`／`changes`／`composer` facade，
 * facade 轉呼叫 active 那一顆；這裡只負責「誰是 active」與開／關／切。
 *
 * 分頁的生命週期：
 * 1. `opened === false`：只是空殼（開程式時的預設那顆，或 `+` 之前先佔位）。
 * 2. `opened === true && running`：分頁活著、pi 在跑。
 * 3. `opened === true && !running`：**休眠分頁**（重開程式還原回來的），點到它才
 *    `start()` 接續原先的 jsonl —— 開程式時不要一次 spawn 六顆 pi。
 */
import { invoke } from "@tauri-apps/api/core";

import { bindActiveSession, bindViewedCheck } from "$lib/active.js";
import { RpcStore } from "$lib/rpcSession.svelte.js";
import { settings } from "$lib/settings.svelte.js";
import { toasts } from "$lib/toast.svelte.js";
import { cleanWorkspacePath } from "$lib/utils.js";
import { isDetachedShell } from "$lib/windowShell.js";
import {
  DOCK_EVENT,
  detachSession,
  focusDetached as focusDetachedWindow,
  listDetached,
  onDetachedChange,
  watchDetachedWindows,
  type DockPayload,
} from "$lib/windows.js";
import { listen } from "@tauri-apps/api/event";

/** 跟 Rust 的 `MAX_SESSIONS` 對齊：前端先擋，不要等後端回錯字串 */
export const MAX_SESSIONS = 6;

class SessionsStore {
  /** key → runtime。包在 `$state` 裡，增刪才會觸發畫面重算 */
  #runtimes = $state(new Map<string, RpcStore>());
  /** 分頁順序（拖曳排序就是在動這個） */
  order = $state<string[]>([]);
  activeId = $state<string | null>(null);
  /** 現在住在獨立視窗的會話（不在分頁列上，改畫成 ghost 分頁） */
  detachedIds = $state<string[]>([]);
  #seq = 0;

  constructor() {
    bindActiveSession(() => this.active);
    // 圈圈亮綠的條件：不是「正在看的那顆」又在焦點內（第 5 期）
    bindViewedCheck((key) => key === this.activeId && document.hasFocus());
    // 視窗回到前景＝使用者已經看到 active 那顆了，綠燈熄
    globalThis.addEventListener?.("focus", () => {
      const active = this.active;
      if (active) active.unread = false;
    });

    // 獨立視窗只裝一顆會話（`?detached=1`）：分頁清單是主視窗的事，
    // 這裡既不還原分頁（還原會叫醒休眠分頁＝多 spawn 一顆 pi），也不寫回 settings。
    if (isDetachedShell) return;

    this.#restore();
    // 主視窗要知道「哪些會話已經搬到獨立視窗」（別再幫它們渲染記錄、分頁也不能畫）
    onDetachedChange((ids) => {
      this.detachedIds = ids;
      // 正在看的那顆被搬走了：換看下一個還留在主視窗的分頁
      if (this.activeId && ids.includes(this.activeId)) {
        this.activeId = this.openSessions[0]?.key ?? null;
      }
    });
    void watchDetachedWindows();
    void this.#bindDock();
    // 分頁清單變動就寫回 settings（關掉程式下次還原）
    $effect.root(() => {
      $effect(() => {
        this.#persistTabs();
      });
    });
  }

  /** 依分頁順序列出（含空殼，內部用） */
  get all(): RpcStore[] {
    return this.order
      .map((key) => this.#runtimes.get(key))
      .filter((store): store is RpcStore => store !== undefined);
  }

  get active(): RpcStore | null {
    if (!this.activeId) return null;
    return this.#runtimes.get(this.activeId) ?? null;
  }

  /** 真的被開過的會話（分頁列只看這個；還沒啟動的空殼不算） */
  get openSessions(): RpcStore[] {
    return this.all.filter((store) => store.opened && !this.detachedIds.includes(store.key));
  }

  /** 已經搬到獨立視窗、而且本地還留著 store 的會話（拿得到標題用） */
  get detachedSessions(): RpcStore[] {
    return this.all.filter((store) => this.detachedIds.includes(store.key));
  }

  /**
   * 主視窗分頁列要不要顯示：兩個分頁以上，或還有分頁住在獨立視窗。
   *
   * **用 `detachedIds` 而不是 `detachedSessions`**：app 重開後本地可能沒有那顆 store
   * （分頁紀錄已不在 `order`），但獨立視窗還開著 —— 那時還是得畫分頁列，
   * 否則 `set_tab_strip_rect` 永遠不會被叫到，拖曳就無法合併回來。
   */
  get showsTabStrip(): boolean {
    return this.openSessions.length >= 2 || this.detachedIds.length > 0;
  }

  /** 還有沒有名額（前端先擋，不然要按下去才看到後端的錯誤字串） */
  get atCapacity(): boolean {
    return this.openSessions.length >= MAX_SESSIONS;
  }

  /**
   * 取得（或開一個）某個工作區的會話。
   *
   * 優先序：現在手上這顆（同工作區或還沒綁定）→ 同工作區已有的 → 新開一顆空殼。
   * 「`rpc.start(cwd)` 重啟你正在看的這顆」靠的就是第一條。
   */
  openWorkspace(cwd: string): RpcStore {
    const workspace = cleanWorkspacePath(cwd) || cwd;
    const active = this.active;
    if (active && (active.workspace === workspace || active.workspace === null)) {
      active.workspace = workspace;
      return active;
    }
    const existing = this.all.find((store) => store.workspace === workspace);
    if (existing) {
      this.activeId = existing.key;
      return existing;
    }
    const store = this.#create(workspace);
    this.activeId = store.key;
    return store;
  }

  /**
   * 點一個既有會話：**開一顆新的 pi 並估一個分頁**。
   *
   * 已經開著同一個會話檔（不管是接續遺留的 path 還是 pi 回報的 sessionFile）就切回
   * 那顆分頁，不重開——不然連點兩下會多出兩顆 pi 同時寫同一份 jsonl。
   */
  async openSessionIn(
    workspace: string,
    sessionPath: string,
    title?: string | null,
  ): Promise<RpcStore | null> {
    const normalized = cleanWorkspacePath(workspace) || workspace;
    const existing = this.all.find(
      (store) => store.sessionFile === sessionPath || store.sessionPath === sessionPath,
    );
    if (existing) {
      this.activate(existing.key);
      settings.setWorkspace(existing.workspace ?? normalized);
      return existing;
    }
    const store = this.openNewIn(normalized);
    if (!store) return null;
    if (title) store.sessionTitle = title;
    await store.start(normalized, undefined, sessionPath);
    return store;
  }

  /**
   * `+` 用：在這個工作區再開一顆會話。
   *
   * 已經在跑的那顆不動（它是一個分頁），另外給一顆新的；只有「還沒開過的空殼」
   * 才拿來重用，不然每次 `+` 都多一顆永遠用不到的 runtime。
   * 名額滿了回 `null`（順便彈一條 toast，不要讓使用者盯着空氣）。
   */
  openNewIn(cwd: string): RpcStore | null {
    const workspace = cleanWorkspacePath(cwd) || cwd;
    const idle = this.all.find(
      (store) => store.workspace === workspace && !store.running && !store.opened,
    );
    if (idle) {
      this.activeId = idle.key;
      return idle;
    }
    if (this.atCapacity) {
      toasts.show(`最多同時 ${MAX_SESSIONS} 個會話，先關一個再開`, "error");
      return null;
    }
    const store = this.#create(workspace);
    this.activeId = store.key;
    return store;
  }

  /**
   * 開程式時把 Rust 池裡「前一個 webview 世代」留下的 pi 收乾淨。
   *
   * 為什麼需要：重新載入 webview 時 Rust 進程池還活著，而前端分頁 key 是從 `s1`
   * 重數的 —— 舊的 `s1` 進程會把事件送到新的休眠分頁 `s1` 上，兩邊對不起來。
   * 所以只要池裡的 sessionId 不是我們正在跑的那顆，就交給 Rust 收掉。
   */
  async reconcilePool(): Promise<void> {
    const [entries, detached] = await Promise.all([
      invoke<{ sessionId: string }[]>("rpc_pool_status").catch(() => []),
      listDetached().catch(() => []),
    ]);
    // 住在獨立視窗的會話歸那個視窗管，主視窗 reload 也不能把它們收掉
    const owned = new Set(detached.map((entry) => entry.sessionId));
    for (const entry of entries) {
      if (owned.has(entry.sessionId)) continue;
      const store = this.#runtimes.get(entry.sessionId);
      if (store?.running) continue;
      await invoke("rpc_close_session", { sessionId: entry.sessionId }).catch(() => {});
    }
  }

  /**
   * 開程式時把「上次看的那顆」接回來（分頁已由 `#restore()` 摆好）。
   *
   * 休眠分頁在这里才真的 spawn，而且只 spawn 一顆；其他分頁點到再說。
   */
  async startActiveIn(cwd: string): Promise<void> {
    const store = this.openWorkspace(cwd);
    if (store.running) return;
    await store.start(
      store.workspace ?? cwd,
      undefined,
      store.sessionPath ?? store.sessionFile ?? undefined,
    );
  }

  /**
   * 直接指名一顆（接續舊會話／點分頁用）。
   *
   * 指到休眠分頁（重開程式還原回來、還沒 spawn）就叫醒它；叫醒失敗只留錯誤訊息，
   * 不要讓切分頁這件事整個炸掉。
   */
  activate(key: string): RpcStore | null {
    const store = this.#runtimes.get(key) ?? null;
    if (!store) return null;
    this.activeId = key;
    store.unread = false;
    if (!store.running && (store.sessionPath || store.sessionFile)) {
      void this.#wake(store);
    }
    return store;
  }

  /** 拖曳排序：把第 `from` 個分頁搬到第 `to` 個位置 */
  moveTab(from: number, to: number): void {
    const keys = this.openSessions.map((store) => store.key);
    if (from === to || from < 0 || to < 0 || from >= keys.length || to >= keys.length) return;
    const [moved] = keys.splice(from, 1);
    keys.splice(to, 0, moved);
    // 只重排「有分頁的」那幾個位置，空殼留在原位
    let index = 0;
    this.order = this.order.map((key) => {
      if (!this.#runtimes.get(key)?.opened) return key;
      const next = keys[index++] ?? key;
      return next;
    });
  }

  /**
   * 關掉一顆：先收進程再從清單移除。
   *
   * 一顆都不剩時補一顆空殼，維持「active 永遠不是 null」的不變式。
   */
  async close(key: string): Promise<void> {
    const store = this.#runtimes.get(key);
    if (!store) return;
    await store.stop().catch(() => {});
    this.#runtimes.delete(key);
    this.order = this.order.filter((candidate) => candidate !== key);
    if (this.activeId === key) this.activeId = this.order[0] ?? null;
    // 關掉 active 那顆：新接手的那颗也要把工作區同步過去，不然標題列／左欄還在舊的
    const next = this.active;
    if (next?.workspace && next.workspace !== settings.workspace) {
      settings.setWorkspace(next.workspace);
    }
    if (this.order.length === 0) {
      const workspace = settings.workspace
        ? (cleanWorkspacePath(settings.workspace) ?? null)
        : null;
      this.activeId = this.#create(workspace).key;
    }
  }

  /** 關掉其他分頁（右鍵選單用） */
  async closeOthers(keepKey: string): Promise<void> {
    const targets = this.openSessions.filter((store) => store.key !== keepKey);
    for (const store of targets) await this.close(store.key);
    this.activate(keepKey);
  }

  /** 關掉全部分頁（右鍵選單用） */
  async closeAll(): Promise<void> {
    for (const store of this.openSessions) await this.close(store.key);
  }

  /** 休眠分頁被點到：接續原本的 jsonl */
  async #wake(store: RpcStore): Promise<void> {
    if (store.running) return;
    const workspace = store.workspace;
    if (!workspace) return;
    try {
      await store.start(workspace, undefined, store.sessionPath ?? store.sessionFile ?? undefined);
    } catch {
      /* rpc.error 已經有訊息 */
    }
  }

  /**
   * 開程式時擺回上次的分頁（**不 spawn**）。
   *
   * 沒存過分頁就沿用舊行為：一顆空殼，等 App 綁工作區後啟動。
   */
  #restore(): void {
    const saved = settings.openTabs.filter((entry) => Boolean(entry.workspace));
    if (saved.length === 0) {
      const workspace = settings.workspace
        ? (cleanWorkspacePath(settings.workspace) ?? null)
        : null;
      this.activeId = this.#create(workspace).key;
      return;
    }
    const restored: RpcStore[] = [];
    for (const entry of saved) {
      const store = this.#create(entry.workspace);
      store.opened = true;
      store.sessionPath = entry.sessionPath ?? null;
      store.sessionFile = entry.sessionFile ?? null;
      store.sessionTitle = entry.title ?? null;
      restored.push(store);
    }
    const index = Math.min(Math.max(0, settings.activeTab), restored.length - 1);
    this.activeId = restored[index]?.key ?? restored[0].key;
  }

  /** 分頁清單（順序、身分、標題）寫回 settings */
  #persistTabs(): void {
    // localStorage／settings 是兩個 webview 共用的：獨立視窗寫回去會把主視窗的分頁清單蓋掉
    if (isDetachedShell) return;
    const tabs = this.openSessions
      .map((store) => ({
        // 空殼可能還沒綁工作區：用最後一次記住的工作區補上，不然還原時會被丟掉
        workspace: store.workspace ?? settings.workspace ?? "",
        sessionPath: store.sessionPath,
        sessionFile: store.sessionFile,
        title: store.sessionTitle,
      }))
      .filter((tab) => Boolean(tab.workspace));
    const activeIndex = Math.max(
      0,
      this.openSessions.findIndex((store) => store.key === this.activeId),
    );
    const same =
      tabs.length === settings.openTabs.length &&
      tabs.every((tab, index) => {
        const prev = settings.openTabs[index];
        return (
          prev &&
          prev.workspace === tab.workspace &&
          prev.sessionPath === tab.sessionPath &&
          prev.sessionFile === tab.sessionFile &&
          prev.title === tab.title
        );
      }) &&
      settings.activeTab === activeIndex;
    if (same) return;
    settings.setOpenTabs(tabs, activeIndex);
  }

  /**
   * 獨立視窗開機：把 `?sessionId=` 那顆接管過來（**不 spawn**）。
   *
   * 進程不在（例如 app 重開過）就回 `null`，外殼會顯示「這顆會話已經結束」——
   * 讓使用者回主視窗重新開，而不是在這裡偷偷 spawn 一顆新的、又跟誰撞名。
   */
  async attachDetached(sessionId: string): Promise<RpcStore | null> {
    let store = this.#runtimes.get(sessionId);
    if (!store) {
      store = new RpcStore(sessionId, null);
      this.#runtimes.set(sessionId, store);
      this.order = [...this.order, sessionId];
    }
    this.activeId = sessionId;
    const attached = await store.attachRunning();
    if (!attached) {
      store.error = "這顆會話的 pi 進程已經不在了（回主視窗重新開）";
      store.running = false;
      store.opened = false;
      return null;
    }
    return store;
  }

  /**
   * 把一顆分頁搬到獨立視窗（規格 `docs/plan-detached-windows.md`）。
   *
   * **不動進程**：後端只是開一個 webview 來接同一顆 pi，分頁從此不畫在主視窗分頁列，
   * 改成 ghost（`detachedSessions`）。detached 清單是後端廣播回來的，所以這裡不自己改 state。
   */
  /**
   * 把一顆分頁搬到獨立視窗（規格 `docs/plan-detached-windows.md`）。
   *
   * `follow: true` ＝拖曳途中越線就外移：後端建完視窗直接 `start_dragging()`，
   * 使用者放手前就已經抓著真的視窗在拖（不等放開）。
   *
   * **不動進程**：後端只是開一個 webview 來接同一顆 pi，分頁從此不畫在主視窗分頁列，
   * 改成 ghost（`detachedSessions`）。detached 清單是後端廣播回來的，所以這裡不自己改 state。
   */
  async detachToWindow(
    key: string,
    point?: { x: number; y: number },
    options?: { follow?: boolean },
  ): Promise<boolean> {
    const store = this.#runtimes.get(key);
    if (!store?.running) {
      toasts.show("這顆會話還沒跑起來，先送一句讓它醒來", "error");
      return false;
    }
    try {
      await detachSession(key, point, options);
      return true;
    } catch (e) {
      toasts.show(e instanceof Error ? e.message : String(e), "error");
      return false;
    }
  }

  /** 主視窗點 ghost 分頁：把那個獨立視窗叫到前景 */
  async focusDetached(key: string): Promise<void> {
    try {
      await focusDetachedWindow(key);
    } catch {
      // 視窗已經沒了（例如被系統收掉）：重新對帳，分頁自然就回到主視窗
      await watchDetachedWindows();
    }
  }

  /** 使用者按了獨立視窗上的「合併回主視窗」／直接關掉那個視窗 */
  async #bindDock(): Promise<void> {
    if (isDetachedShell) return;
    await listen<DockPayload>(DOCK_EVENT, (event) => {
      const id = event.payload?.sessionId;
      if (id) void this.attachBack(id);
    });
  }

  /**
   * 把從獨立視窗回來的會話接回主視窗：重新接管事件、補回外移期間漏掉的記錄。
   *
   * 分頁一直都在 `order` 裡（只是被 `detachedIds` 遮住），所以這裡不新建分頁。
   */
  async attachBack(sessionId: string): Promise<void> {
    const store = this.#runtimes.get(sessionId) ?? null;
    if (!store) return;
    this.activeId = store.key;
    store.unread = false;
    try {
      if (store.running) await store.resync();
      else if (!(await store.attachRunning())) await this.#wake(store);
    } catch {
      /* rpc.error 已經有訊息 */
    }
  }

  #create(workspace: string | null): RpcStore {
    const store = new RpcStore(`s${++this.#seq}`, workspace);
    this.#runtimes.set(store.key, store);
    this.order = [...this.order, store.key];
    return store;
  }
}

export const sessions = new SessionsStore();
export type { RpcStore };
