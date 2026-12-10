/**
 * 左欄工作區樹：每個工作區**自己**的 pi 會話清單。
 *
 * 為什麼不共用 `rpc.sessions`：那是 active 會話的 view model 清單，切工作區就被蓋掉；
 * 樹要同時看到好幾顆工作區的會話，所以另外按路徑快取（同一個 Rust `list_sessions`）。
 * active 那顆照舊由 `rpc.loadSessions()` 負責，兩邊資料來源相同，不會打架。
 */
import { invoke } from "@tauri-apps/api/core";

import type { PiSession } from "$lib/rpc.svelte.js";
import { workspaceKey } from "$lib/settings.svelte.js";

class WorkspaceSessionsStore {
  #lists = $state<Record<string, PiSession[]>>({});
  #loading = $state<Record<string, boolean>>({});
  #errors = $state<Record<string, string>>({});

  list(workspace: string | null | undefined): PiSession[] {
    if (!workspace) return [];
    return this.#lists[workspaceKey(workspace)] ?? [];
  }

  isLoading(workspace: string | null | undefined): boolean {
    return workspace ? (this.#loading[workspaceKey(workspace)] ?? false) : false;
  }

  error(workspace: string | null | undefined): string | null {
    return workspace ? (this.#errors[workspaceKey(workspace)] ?? null) : null;
  }

  async load(workspace: string, force = false): Promise<void> {
    const key = workspaceKey(workspace);
    if (!force && (this.#lists[key] !== undefined || this.#loading[key])) return;
    this.#loading = { ...this.#loading, [key]: true };
    try {
      const list = await invoke<PiSession[]>("list_sessions", { workspace, limit: 200 });
      this.#lists = { ...this.#lists, [key]: list };
      this.#errors = { ...this.#errors, [key]: "" };
    } catch (e) {
      this.#errors = { ...this.#errors, [key]: e instanceof Error ? e.message : String(e) };
    } finally {
      this.#loading = { ...this.#loading, [key]: false };
    }
  }

  /** 重新整理一棵樹上的所有工作區（「重新整理」按鈕用） */
  async refreshAll(workspaces: string[]): Promise<void> {
    await Promise.all(workspaces.map((workspace) => this.load(workspace, true)));
  }

  /** 工作區被移出左欄時把快取一起清掉 */
  forget(workspace: string): void {
    const key = workspaceKey(workspace);
    const lists = { ...this.#lists };
    const loading = { ...this.#loading };
    const errors = { ...this.#errors };
    delete lists[key];
    delete loading[key];
    delete errors[key];
    this.#lists = lists;
    this.#loading = loading;
    this.#errors = errors;
  }
}

export const workspaceSessions = new WorkspaceSessionsStore();
