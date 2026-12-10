/**
 * 三色狀態圈圈的資料來源（第 5 期）。
 *
 * 只有兩種「會變的」狀態：`streaming`（pi 正在吐字）與 `unread`（跑完了但使用者
 * 還沒點進去看）。`unread` 由各會話自己設、由「被切換過去」清掉；
 * 判斷「使用者現在是不是在看這顆」由 `active.ts` 的插槽轉給 sessions store。
 */
import type { RpcStore } from "$lib/rpcSession.svelte.js";

export type SessionStatus = "running" | "done" | "idle";

export function sessionStatus(store: RpcStore | null | undefined): SessionStatus {
  if (!store) return "idle";
  if (store.streaming) return "running";
  if (store.unread) return "done";
  return "idle";
}
