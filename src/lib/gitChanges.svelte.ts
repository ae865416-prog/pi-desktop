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
  /** 只有本會話動過（git 已經乾淨了，例如 agent 改完又 commit） */
  sessionOnly?: boolean;
  /** 本會話寫入時的 patch（git 那邊沒東西可 diff 時拿來顯示） */
  patch?: string;
};

/** 會改到檔案的工具（有這幾個就把它們的 `path` 記進「本會話動過的檔」） */
const SESSION_TOOLS = new Set([
  "edit",
  "write",
  "create",
  "multi_edit",
  "multiEdit",
  "apply_patch",
  "patch",
  "str_replace",
]);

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
    return this.merged.length;
  }

  /**
   * 本會話內 agent 改過的檔案（從 tool 呼叫的 `path` 抽）。
   * pi 改完又自己 commit 掉的話 `git status` 是乾淨的，光看 git 會讓使用者
   * 以為「都沒記錄」，所以清單一律以這份為底再疊 git 的狀態。
   */
  get sessionTouches(): Map<string, { code: string; patch?: string }> {
    const out = new Map<string, { code: string; patch?: string }>();
    for (const item of rpc.items) {
      if (item.role !== "tool") continue;
      const name = item.toolName ?? "";
      const patch = item.toolDetails?.patch;
      if (!SESSION_TOOLS.has(name) && !patch) continue;
      // 大部分工具用 `path`，少數一次多吃幾個用 `paths`
      const raw = [item.toolArgs?.path, ...(Array.isArray(item.toolArgs?.paths) ? item.toolArgs.paths : [])];
      const code = name === "write" || name === "create" ? "A" : "M";
      for (const candidate of raw) {
        if (typeof candidate !== "string" || !candidate.trim()) continue;
        const path = this.#relativize(candidate);
        if (!path) continue;
        const prev = out.get(path);
        out.set(path, { code: prev?.code ?? code, patch: patch ?? prev?.patch });
      }
    }
    return out;
  }

  /** 清單要顯示的東西：本會話動過的檔 ＋ git status（同一個 path 以 git 的狀態為主） */
  get merged(): ChangeEntry[] {
    const touched = this.sessionTouches;
    const rows: ChangeEntry[] = [];
    const seen = new Set<string>();
    for (const entry of this.entries) {
      seen.add(entry.path);
      const hit = touched.get(entry.path);
      rows.push(hit ? { ...entry, patch: hit.patch } : entry);
    }
    for (const [path, touch] of touched) {
      if (seen.has(path)) continue;
      rows.push({ path, code: touch.code, staged: false, sessionOnly: true, patch: touch.patch });
    }
    return rows;
  }

  /** 工具給的可能是絕對路徑，換成相對工作區的 `a/b/c.ts` 才好跟 git 的 path 對上 */
  #relativize(raw: string): string | null {
    const path = raw.replace(/\\/g, "/");
    const workspace = this.target?.replace(/\\/g, "/").replace(/\/+$/, "");
    if (workspace && path.toLowerCase().startsWith(`${workspace.toLowerCase()}/`)) {
      return path.slice(workspace.length + 1);
    }
    if (path.startsWith("/") || /^[a-zA-Z]:/.test(path)) return null;
    return path.replace(/^\.\//, "");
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
  async openDiff(path: string, patch?: string): Promise<void> {
    const workspace = this.target;
    if (!workspace) return;
    revealRightPane();
    try {
      const text = await invoke<string>("git_diff", { workspace, path });
      if (text.trim()) {
        rightPane.showPatch(path, text);
        return;
      }
    } catch (e) {
      // git 那邊問不到（例如檔案沒進版控、或已經 commit 掉了）就往下用工具自己的 patch
      if (!patch) {
        rightPane.fail(e instanceof Error ? e.message : String(e));
        return;
      }
    }
    // git 說沒差異：本會話寫入的當下那份 patch 才是使用者要看的東西
    if (patch) {
      rightPane.showPatch(path, patch);
      return;
    }
    rightPane.fail(`${path} 沒有差異（可能只是模式變更）`);
  }

  /** 目錄型變更（path 以 `/` 結尾）沒有 patch 可看 */
  canDiff(entry: ChangeEntry): boolean {
    return !entry.path.endsWith("/");
  }
}

export const gitChanges = new GitChangesStore();
