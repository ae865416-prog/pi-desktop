/**
 * 多會話的持有者（第 2 期）。
 *
 * 一顆會話 ＝ 一個 `RpcStore` 實例（自己的 items／統計／計時器／operations／changes／
 * composer）。元件一律照舊 import `rpc`／`operations`／`changes`／`composer` facade，
 * facade 轉呼叫 active 那一顆；這裡只負責「誰是 active」與開／關／切。
 */
import { bindActiveSession } from "$lib/active.js";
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

  /**
   * 取得（或開一個）某個工作區的會話。
   *
   * 還沒綁定工作區的空殼會直接沿用 —— 不然第一次綁工作區會多出一顆永遠沒用的
   * runtime，之後每個 facade 都要挑半天。
   */
  openWorkspace(cwd: string): RpcStore {
    const workspace = cleanWorkspacePath(cwd) || cwd;
    const existing =
      this.all.find((store) => store.workspace === workspace) ??
      this.all.find((store) => store.workspace === null);
    if (existing) {
      existing.workspace = workspace;
      this.activeId = existing.key;
      return existing;
    }
    const store = this.#create(workspace);
    this.activeId = store.key;
    return store;
  }

  /** 直接指名一顆（接續舊會話／第 4 期點分頁用） */
  activate(key: string): RpcStore | null {
    const store = this.#runtimes.get(key) ?? null;
    if (store) this.activeId = key;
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
