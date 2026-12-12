/**
 * `rpc` 的 facade（第 2 期）。
 *
 * 元件照舊 `import { rpc } from "$lib/rpc.svelte.js"`，但資料已經不是全域單例：
 * 每次讀寫都轉到「目前 active 的那一顆會話」（`sessions.active`）。
 * 型別仍然宣告成 `RpcStore`，所以元件的用法一行都不用改。
 */
import { proxyFor } from "$lib/active.js";
import { sessions } from "$lib/sessions.svelte.js";
import { settings } from "$lib/settings.svelte.js";
import { workspaceSessions } from "$lib/workspaceSessions.svelte.js";
import { sound } from "$lib/sound.svelte.js";
import type { RpcStore } from "$lib/rpcSession.svelte.js";
import type { Tier } from "$lib/tiers.js";

export * from "$lib/rpcSession.svelte.js";

export const rpc: RpcStore = proxyFor<RpcStore>({
  /**
   * 啟動（或重啟）工作區的會話。
   *
   * 為什麼要在 facade 擋：`rpc.start(cwd)` 的意思一直是「現在這個畫面要跑這個
   * 工作區」，換工作區就等於換一顆會話。真正「開／重啟一顆既有會話」是
   * `store.start()`，呼叫端不需要知道。
   */
  start: async (
    cwd: string,
    tier?: Tier,
    session?: string,
    opts?: { askRule?: boolean },
  ): Promise<void> => {
    const store = sessions.openWorkspace(cwd);
    await store.start(cwd, tier, session, opts);
  },
});

// 開發期除錯窗口：CDP 驗收（HANDOFF 那套）直接看每顆會話的狀態。
// 正式建置 `import.meta.env.DEV` 是 false，整段會被 tree-shake 掉。
if (import.meta.env.DEV) {
  (window as unknown as Record<string, unknown>).__pi = {
    rpc,
    sessions,
    settings,
    sound,
    workspaceSessions,
  };
}
