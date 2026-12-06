/**
 * 左欄「變更」清單：把 agent 改過／新增的檔案直接列出來，點一下右欄就跳 diff
 * （不用等 agent 自己貼 patch）。資料來自 Rust `git_changes` / `git_diff`。
 */
import { invoke } from "@tauri-apps/api/core";
import { rightPane } from "$lib/rightPane.svelte.js";
import { rpc } from "$lib/rpc.svelte.js";
import { settings } from "$lib/settings.svelte.js";
import { revealRightPane } from "$lib/viewport.svelte.js";

export type ChangeEntry = {
  /** 相對工作區、`/` 分隔 */
  path: string;
  /** porcelain 兩碼（`M`、`A`、`??`…） */
  code: string;
  staged: boolean;
};

/** Rust 那邊「不是 git repo」的固定字串 */
const NOT_A_REPO = "NOT_A_GIT_REPO";

class GitChangesStore {
  entries = $state<ChangeEntry[]>([]);
  loading = $state(false);
  error = $state<string | null>(null);
  /** 工作區不是 git repo（當提示顯示，不當錯誤） */
  notRepo = $state(false);
  /** 上一次是拿哪個資料夾去問的（顯示用，也避免看不到「到底在問誰」） */
  workspace = $state<string | null>(null);

  #inflight = false;

  get count(): number {
    return this.entries.length;
  }

  /** 還沒綁定工作區（清單本來就該是空的，不要顯示「乾淨」誤導人） */
  get noWorkspace(): boolean {
    return !(rpc.cwd ?? settings.workspace);
  }

  /**
   * 要問哪個資料夾：pi 在跑就用它的 cwd，pi 還沒起來就先用使用者選的工作區
   * （不這樣的話剛開程式、pi 還在確時，「更變」永遠是空的）
   */
  get target(): string | null {
    return rpc.cwd ?? settings.workspace ?? null;
  }

  /** 重抓 `git status`；工作區還沒綁定就清空 */
  async refresh(): Promise<void> {
    const workspace = this.target;
    if (!workspace) {
      this.entries = [];
      this.error = null;
      this.notRepo = false;
      this.loading = false;
      this.workspace = null;
      return;
    }
    // 已經在問 git 了就不要排隊（自動更新跟手動按鈕可能同時觸發）
    if (this.#inflight) return;
    this.#inflight = true;
    this.loading = true;
    this.workspace = workspace;
    try {
      const list = await invoke<ChangeEntry[]>("git_changes", { workspace });
      if (!Array.isArray(list)) throw new Error(`git_changes 回傳格式不對：${typeof list}`);
      this.entries = list;
      this.error = null;
      this.notRepo = false;
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      this.entries = [];
      if (message === NOT_A_REPO) {
        this.notRepo = true;
        this.error = null;
      } else {
        this.notRepo = false;
        this.error = message;
      }
    } finally {
      this.loading = false;
      this.#inflight = false;
    }
  }

  /** 點檔名：抓 patch → 右欄 diff 分頁 */
  async openDiff(path: string): Promise<void> {
    const workspace = this.target;
    if (!workspace) return;
    revealRightPane();
    try {
      const patch = await invoke<string>("git_diff", { workspace, path });
      if (!patch.trim()) {
        rightPane.fail(`${path} 沒有差異（可能只是模式變更）`);
        return;
      }
      rightPane.showPatch(path, patch);
    } catch (e) {
      rightPane.fail(e instanceof Error ? e.message : String(e));
    }
  }

  /** 目錄型變更（path 以 `/` 結尾）沒有 patch 可看 */
  canDiff(entry: ChangeEntry): boolean {
    return !entry.path.endsWith("/");
  }
}

export const gitChanges = new GitChangesStore();
