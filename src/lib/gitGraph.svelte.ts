/**
 * Git 分頁（ADR-0010）：提交圖 ＋ 提交詳情。
 *
 * 資料全部來自 Rust 的 `git_log` / `git_repo_state` / `git_commit_files` /
 * `git_commit_file_patch`（唯讀，不動工作區）。分支線由前端自己排 lane 畫，
 * 不用 `git log --graph` 的 ASCII 字元（那個排版一改字型就爛掉）。
 */
import { invoke } from "@tauri-apps/api/core";
import { rightPane } from "$lib/rightPane.svelte.js";
import { rpc } from "$lib/rpc.svelte.js";
import { settings } from "$lib/settings.svelte.js";

export type CommitEntry = {
  hash: string;
  short: string;
  parents: string[];
  subject: string;
  author: string;
  /** ISO 8601 */
  time: string;
  /** Unix 秒 */
  timestamp: number;
  refs: string[];
};

export type RepoState = {
  branch: string | null;
  upstream: string | null;
  ahead: number | null;
  behind: number | null;
  dirty: number;
  detached: boolean;
};

export type CommitFile = { status: string; path: string };

/** 排好的 lane：`above` = 這列上半有線的 lane、`below` = 下半有線的 lane */
export type CommitRow = {
  commit: CommitEntry;
  lane: number;
  above: boolean[];
  below: boolean[];
  /** 從 dot 拉出去的水平連線（`to` 的 lane 在下面才繼續） */
  edges: { from: number; to: number }[];
};

export type CommitLayout = { rows: CommitRow[]; laneCount: number };

/**
 * 一條時間線上排 lane：自己佔的 lane 記住期待的 hash，父提交接手，
 * 第二個以上的父（merge）就找一條空的 lane 插進去。
 */
export function layoutCommits(commits: CommitEntry[]): CommitLayout {
  let lanes: (string | null)[] = [];
  const rows: CommitRow[] = [];
  let laneCount = 1;

  for (const commit of commits) {
    let index = lanes.indexOf(commit.hash);
    if (index === -1) {
      const free = lanes.indexOf(null);
      index = free;
      if (index === -1) index = lanes.length;
      lanes[index] = commit.hash;
    }

    const above = lanes.map((hash) => hash !== null);
    const next = [...lanes];
    const parents = commit.parents;
    const edges: { from: number; to: number }[] = [];

    if (parents.length === 0) {
      next[index] = null;
    } else {
      next[index] = parents[0] ?? null;
      edges.push({ from: index, to: index });
      for (const parent of parents.slice(1)) {
        let lane = next.indexOf(parent);
        if (lane === -1) {
          const free = next.indexOf(null);
          lane = free;
          if (lane === -1) lane = next.length;
          next[lane] = parent;
        }
        edges.push({ from: index, to: lane });
      }
    }

    // 其他 lane 已經在等 parents[0] 的話，把兩條併掉（不然會長出一條平行重複線）
    const duplicate = next.indexOf(parents[0] ?? null, (parents[0] ? 0 : next.length) as number);
    if (parents[0] && duplicate !== -1 && duplicate !== index) next[duplicate] = null;

    const below = next.map((hash) => hash !== null);
    laneCount = Math.max(laneCount, above.length, below.length);
    rows.push({ commit, lane: index, above, below, edges });
    lanes = next;
  }

  return { rows, laneCount };
}

/** 分支線顏色（照 lane 循環，深色主題也看得清楚） */
export const LANE_COLORS = ["#60a5fa", "#f59e0b", "#34d399", "#f472b6", "#a78bfa", "#22d3ee"];

/** 檔案狀態的代號顏色 */
export function statusTone(status: string): string {
  if (status === "D") return "text-destructive";
  if (status === "A") return "text-sky-500";
  if (status === "R" || status === "C") return "text-amber-500";
  return "text-muted-foreground";
}

class GitGraphStore {
  commits = $state<CommitEntry[]>([]);
  state = $state<RepoState | null>(null);
  files = $state<CommitFile[]>([]);
  loading = $state(false);
  filesLoading = $state(false);
  error = $state<string | null>(null);
  notRepo = $state(false);
  workspace = $state<string | null>(null);
  /** 詳情面板選到的 commit */
  selected = $state<string | null>(null);

  #inflight = false;

  get target(): string | null {
    return rpc.cwd ?? settings.workspace ?? null;
  }

  get layout(): CommitLayout {
    return layoutCommits(this.commits);
  }

  get selectedCommit(): CommitEntry | null {
    return this.commits.find((commit) => commit.hash === this.selected) ?? null;
  }

  get noWorkspace(): boolean {
    return !this.target;
  }

  /** 工作區髒不髒、ahead／behind（給分頁標頭那行用） */
  get summary(): string {
    const state = this.state;
    if (!state) return "";
    const parts: string[] = [];
    if (state.branch) parts.push(state.branch);
    else if (state.detached) parts.push("detached HEAD");
    if (state.upstream) {
      const ahead = state.ahead ?? 0;
      const behind = state.behind ?? 0;
      if (ahead > 0) parts.push(`${ahead} 筆還沒 push`);
      if (behind > 0) parts.push(`${behind} 筆還沒 pull`);
      if (ahead === 0 && behind === 0) parts.push("跟 upstream 同步");
    } else {
      parts.push("沒有 upstream");
    }
    parts.push(state.dirty > 0 ? `${state.dirty} 個未提交` : "工作區乾淨");
    return parts.join(" · ");
  }

  async refresh(limit = 50): Promise<void> {
    const workspace = this.target;
    if (!workspace) {
      this.commits = [];
      this.state = null;
      this.error = null;
      this.notRepo = false;
      return;
    }
    if (this.#inflight) return;
    this.#inflight = true;
    this.loading = true;
    this.workspace = workspace;
    try {
      const [commits, state] = await Promise.all([
        invoke<CommitEntry[]>("git_log", { workspace, limit }),
        invoke<RepoState>("git_repo_state", { workspace }),
      ]);
      this.commits = Array.isArray(commits) ? commits : [];
      this.state = state ?? null;
      this.error = null;
      this.notRepo = false;
      // 選到的那筆被 force push 掉了就退回第一筆
      if (this.selected && !this.commits.some((commit) => commit.hash === this.selected)) {
        this.selected = this.commits[0]?.hash ?? null;
      }
      if (!this.selected) this.selected = this.commits[0]?.hash ?? null;
      // 選中的那筆順便補上檔案清單（不然開分頁時詳情面板永遠是空的）
      const target = this.selected;
      if (target) await this.select(target);
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      this.commits = [];
      this.state = null;
      this.files = [];
      if (message === "NOT_A_GIT_REPO") {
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

  /** 點一筆 commit：載入它動到的檔案（詳情面板） */
  async select(hash: string): Promise<void> {
    this.selected = hash;
    this.files = [];
    const workspace = this.target;
    if (!workspace) return;
    this.filesLoading = true;
    try {
      const files = await invoke<CommitFile[]>("git_commit_files", { workspace, hash });
      if (this.selected === hash) this.files = Array.isArray(files) ? files : [];
    } catch (e) {
      if (this.selected === hash) this.files = [];
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.filesLoading = false;
    }
  }

  /** 點詳情面板裡的檔案：右欄 diff 分頁看那筆 commit 的 patch */
  async openFile(hash: string, path: string): Promise<void> {
    const workspace = this.target;
    if (!workspace) return;
    try {
      const patch = await invoke<string>("git_commit_file_patch", { workspace, hash, path });
      if (!patch.trim()) {
        rightPane.showCommitPatch(path, "", hash);
        return;
      }
      rightPane.showCommitPatch(path, patch, hash);
    } catch (e) {
      rightPane.fail(e instanceof Error ? e.message : String(e));
    }
  }
}

export const gitGraph = new GitGraphStore();
