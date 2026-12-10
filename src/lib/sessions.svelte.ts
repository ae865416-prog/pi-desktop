/**
 * 多會話的持有者（第 2 期）。
 *
 * 一顆會話 ＝ 一個 `RpcStore` 實例（自己的 items／統計／計時器／operations／changes／
 * composer）。元件一律照舊 import `rpc`／`operations`／`changes`／`composer` facade，
 * facade 轉呼叫 active 那一顆；這裡只負責「誰是 active」與開／關／切。
 */
import { bindActiveSession, bindViewedCheck } from "$lib/active.js";
import { RpcStore } from "$lib/rpcSession.svelte.js";
import { settings } from "$lib/settings.svelte.js";
import { cleanWorkspacePath } from "$lib/utils.js";

class SessionsStore {
  /** key → runtime。包在 `$state` 裡，增刪才會觸發畫面重算 */
  #runtimes = $state(new Map<string, RpcStore>());
  /** 分頁順序（第 4 期才畫出來，這裡先顧好順序） */
  order = $state<string[]>([]);
  activeId = $state<string | null>(null);
  #seq = 0;

  constructor() {
    bindActiveSession(() => this.active);
    // 圈圈亮綠的條件：不是「正在看的那顆」又在焦點內（第 5 期）
    bindViewedCheck((key) => key === this.activeId && document.hasFocus());
    // 視窗回到前景＝使用者已經看到 active 那顆了，綠燈熄（不然會一直在那邊閃）
    globalThis.addEventListener?.("focus", () => {
      const active = this.active;
      if (active) active.unread = false;
    });
    // 先擺一顆空殼（不 spawn）：元件第一次渲染就會讀 `rpc.items`，
    // active 不能是 null，不然每個 `{#each}` 都會炸。
    const workspace = settings.workspace ? (cleanWorkspacePath(settings.workspace) ?? null) : null;
    this.activeId = this.#create(workspace).key;
  }

  /** 依分頁順序列出（給第 4 期的分頁列用） */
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
    return this.all.filter((store) => store.opened);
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
   * 點一個既有會話：**開一顆新的 pi 並估一個分頁**（第 7 期）。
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
    if (title) store.sessionTitle = title;
    await store.start(normalized, undefined, sessionPath);
    return store;
  }

  /**
   * `+` 用：在這個工作區再開一顆會話（第 4 期分頁的前提）。
   *
   * 已經在跑的那顆不動（它是一個分頁），另外給一顆新的；只有「還沒開過的空殼」
   * 才拿來重用，不然每次 `+` 都多一顆永遠用不到的 runtime。
   */
  openNewIn(cwd: string): RpcStore {
    const workspace = cleanWorkspacePath(cwd) || cwd;
    const idle = this.all.find(
      (store) => store.workspace === workspace && !store.running && !store.opened,
    );
    if (idle) {
      this.activeId = idle.key;
      return idle;
    }
    const store = this.#create(workspace);
    this.activeId = store.key;
    return store;
  }

  /** 直接指名一顆（接續舊會話／第 4 期點分頁用）。順便把它「完成未讀」的綠燈熄掉。 */
  activate(key: string): RpcStore | null {
    const store = this.#runtimes.get(key) ?? null;
    if (store) {
      this.activeId = key;
      store.unread = false;
    }
    return store;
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

  #create(workspace: string | null): RpcStore {
    const store = new RpcStore(`s${++this.#seq}`, workspace);
    this.#runtimes.set(store.key, store);
    this.order = [...this.order, store.key];
    return store;
  }
}

export const sessions = new SessionsStore();
export type { RpcStore };
