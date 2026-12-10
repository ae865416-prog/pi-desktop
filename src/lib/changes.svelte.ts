/**
 * 「變更」分頁的檢視器狀態（ADR-0012）。
 *
 * 這個 store 只管一件事：把整輪會話交付的檔案（`operations.documents`）攤成
 * 兩堆（文檔／程式碼），並且記住「現在在看哪一個檔、要看 diff 還是純內容、
 * 左邊那欄清單收起來了沒」。檔案內文與 patch 都在這裡抓、在這裡快取，
 * 切來切去不會每一次都重讀硬碟。
 *
 * 三種版面（見 ChangesPane.svelte）：
 * 1. `open === false`：只有清單（窄側邊欄）
 * 2. `open === true`：清單 ＋ 檢視器
 * 3. `open === true && listOpen === false`：檢視器滿版
 */
import { invoke } from "@tauri-apps/api/core";
import { parseUnifiedPatch, type DiffSides } from "$lib/diff.js";
import { activeSession, proxyFor } from "$lib/active.js";
import type { DocEntry, FileCategory, FileStatus } from "$lib/operations.svelte.js";
import type { RpcStore } from "$lib/rpcSession.svelte.js";
import { MAX_RIGHT_PANE_WIDTH, MIN_RIGHT_PANE_WIDTH, settings } from "$lib/settings.svelte.js";
import { friendlyFileError } from "$lib/workspacePath.js";

/** diff＝看紅綠差異，clean＝看純內容（文檔會渲染 markdown） */
export type ViewMode = "diff" | "clean";

/** Rust `read_workspace_file` 的回傳（只取這裡用得到的欄位） */
type FileSlice = {
  path: string;
  text: string;
  size: number;
  truncated: boolean;
  lines: number;
};

export type LoadedDiff = {
  path: string;
  patch: string;
  sides: DiffSides;
};

/** 一個檔的載入結果（內文 ＋ patch，兩邊各自可能失敗） */
export type LoadedFile = {
  loading: boolean;
  loaded: boolean;
  /** 純內容（讀不到就是 null） */
  text: string | null;
  truncated: boolean;
  /** 對 HEAD 的 patch（沒有差異就是 null ＋ diffNote 說明） */
  diff: LoadedDiff | null;
  diffNote: string | null;
  error: string | null;
};

/** 清單窄欄寬度：檢視器開著時左邊那一欄 */
export const LIST_COLUMN_WIDTH = 208;
/** 開檢視器時右欄最少要這麼寬，不然「清單＋內文」會擠成一條 */
const VIEWER_MIN_PANE_WIDTH = 620;
/** 螢幕夠大就順便把右欄拉到這麼寬（實際仍受 MAX_RIGHT_PANE_WIDTH 限制） */
const VIEWER_COMFY_PANE_WIDTH = 640;
/** 對話欄至少要留這麼寬，不然輸入框會往外爆 */
const CHAT_MIN_WIDTH = 480;
/** 左側欄大概多寬（只用來箅還有多少空間） */
const LEFT_PANE_ESTIMATE = 280;

function emptyLoaded(): LoadedFile {
  return {
    loading: false,
    loaded: false,
    text: null,
    truncated: false,
    diff: null,
    diffNote: null,
    error: null,
  };
}

function messageOf(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

export class ChangesStore {
  /** 這顆會話自己的 runtime（items／cwd 都從它拿） */
  readonly owner: RpcStore;

  constructor(owner: RpcStore) {
    this.owner = owner;
  }

  /** 這個會話交付的檔案（推導自 `operations.documents`） */
  get operations() {
    return this.owner.operations;
  }

  /** 清單（狀態 1）：檢視器關著 */
  open = $state(false);
  /** 正在看哪個檔（工作區相對路徑） */
  path = $state<string | null>(null);
  /** diff／純內容 */
  mode = $state<ViewMode>("diff");
  /** 檢視器裡的左側清單要不要顯示（狀態 3＝false） */
  listOpen = $state(true);
  /** 兩個摺疊區塊的開關（預設都展開） */
  docsOpen = $state(true);
  codeOpen = $state(true);
  /** 檔案內容快取（key＝路徑） */
  payloads = $state<Record<string, LoadedFile>>({});

  /** 整輪交付的檔案：文檔堆 ＋ 程式碼堆（鍵盤上下切換也照這個順序） */
  get files(): DocEntry[] {
    return [...this.operations.docFiles, ...this.operations.codeFiles];
  }

  get docs(): DocEntry[] {
    return this.operations.docFiles;
  }

  get code(): DocEntry[] {
    return this.operations.codeFiles;
  }

  get totals(): { files: number; added: number; removed: number } {
    return this.operations.docTotals;
  }

  /** 目前選中的那一筆（清單可能被清掉，所以每次重找） */
  get current(): DocEntry | null {
    if (!this.path) return null;
    return this.files.find((file) => file.path === this.path) ?? null;
  }

  get currentPayload(): LoadedFile | null {
    return this.path ? (this.payloads[this.path] ?? null) : null;
  }

  /**
   * 點一個檔：開檢視器、套「智慧預設模式」、把內容抓回來。
   * 智慧預設：`code` 且 `modified` → diff；`doc` 或 `added` → clean。
   */
  select(path: string): void {
    const file = this.files.find((candidate) => candidate.path === path) ?? null;
    this.path = path;
    this.open = true;
    if (file) this.mode = smartMode(file.category, file.status);
    this.#makeRoom();
    // 右欄太窄就別再硬塞一排清單（不然內文只剩一條），用 `[` 可以自己叫回來
    this.listOpen = !(settings.rightPaneWidth !== null && settings.rightPaneWidth < VIEWER_MIN_PANE_WIDTH);
    void this.ensure(path);
  }

  /** 檢視器頂端的「Diff｜純內容」開關 */
  toggleMode(): void {
    this.mode = this.mode === "diff" ? "clean" : "diff";
  }

  /** `[`：收合／展開檢視器裡的清單 */
  toggleList(): void {
    this.listOpen = !this.listOpen;
  }
  /** `Esc`／右上角 ✕：回到狀態 1 */
  close(): void {
    this.open = false;
    this.listOpen = true;
  }

  /** 上下換檔（J／K、↑／↓）：清單循環，換到哪就把內容抓回來 */
  step(delta: number): void {
    const list = this.files;
    if (list.length === 0) return;
    const index = this.path ? list.findIndex((file) => file.path === this.path) : -1;
    const next =
      index < 0
        ? delta > 0
          ? 0
          : list.length - 1
        : (index + delta + list.length) % list.length;
    this.select(list[next].path);
  }

  /** 已經抓過就不重抓（除非之前失敗） */
  async ensure(path: string): Promise<void> {
    const cached = this.payloads[path];
    if (cached && (cached.loaded || cached.loading) && !cached.error) return;
    await this.#load(path);
  }

  /** 內文 ＋ patch 一起抓；哪一邊失敗都不影響另一邊 */
  async #load(path: string): Promise<void> {
    const workspace = this.owner.cwd ?? settings.workspace;
    if (!workspace) {
      this.payloads[path] = {
        ...emptyLoaded(),
        loaded: true,
        error: "還沒綁定工作區",
      };
      return;
    }

    this.payloads[path] = { ...emptyLoaded(), loading: true };
    const [fileResult, diffResult] = await Promise.allSettled([
      invoke<FileSlice>("read_workspace_file", { workspace, path }),
      invoke<string>("git_diff", { workspace, path }),
    ]);

    const next = emptyLoaded();
    next.loaded = true;

    if (fileResult.status === "fulfilled") {
      next.text = fileResult.value.text;
      next.truncated = fileResult.value.truncated;
    } else {
      // 讀不到就是磁碟上沒這個檔（本輪刪掉或改名）：記起來，清單才不會一直卡在「未載入」
      next.error = friendlyFileError(messageOf(fileResult.reason));
      this.operations.markMissing(path);
    }

    if (diffResult.status === "fulfilled") {
      const patch = diffResult.value;
      if (patch.trim()) {
        next.diff = { path, patch, sides: parseUnifiedPatch(patch) };
        // 檔案讀不到但 git 給了 patch（含刪除 patch）→ 這是「本來就有、被這一輪刪掉」的檔
        if (next.text === null) this.operations.markDeleted(path);
      } else {
        // 工作區對 HEAD 沒差異（通常＝這輪的變更已經 commit 完）→ 退回本會話自己的紀錄
        const fallback = this.operations.sessionPatch(path, next.text);
        if (fallback) {
          next.diff = { path, patch: fallback.patch, sides: parseUnifiedPatch(fallback.patch) };
          next.diffNote = fallback.note;
        } else {
          next.diffNote =
            next.text === null
              ? `這個檔已經不在工作區了（${next.error ?? "讀不到"}），沒有可以顯示的差異。`
              : "這個檔跟 HEAD 已經沒有差異（工作區是乾淨的），本會話也沒留下可以還原的 patch。切到「內容」看完整檔案。";
        }
      }
    } else {
      next.diffNote = messageOf(diffResult.reason);
    }

    this.payloads[path] = next;
  }

  /**
   * 開檢視器時如果右欄太窄，就把寬度拉開一點 —— 但不能拉到把對話欄撐爆。
   * 預算：視窗寬 − 左側欄 − 對話欄最小寬度，剩下多少才給右欄。
   */
  #makeRoom(): void {
    if (!settings.rightPaneOpen) settings.toggleRightPane(true);
    const width = settings.rightPaneWidth;
    // 流體寬度（null）自己就跟著視窗縮放，不要去釘死它
    if (width === null) return;
    const room = window.innerWidth - LEFT_PANE_ESTIMATE - CHAT_MIN_WIDTH;
    const target = Math.min(VIEWER_COMFY_PANE_WIDTH, Math.max(MIN_RIGHT_PANE_WIDTH, room));
    if (width >= Math.min(VIEWER_MIN_PANE_WIDTH, target)) return;
    settings.setRightPaneWidth(Math.min(MAX_RIGHT_PANE_WIDTH, target));
  }
}

/** 智慧預設：改過的程式碼、被刪掉的檔看 diff，文檔與全新檔案看純內容（交接文件要讀得下去） */
export function smartMode(category: FileCategory, status: FileStatus): ViewMode {
  if (status === "deleted") return "diff";
  return category === "code" && status === "modified" ? "diff" : "clean";
}

/** 目前 active 會話的變更檢視器（切分頁不會互蓋）。 */
export const changes: ChangesStore = proxyFor<ChangesStore>(
  {},
  () => activeSession()?.changes ?? null,
);
