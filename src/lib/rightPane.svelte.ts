/**
 * 右欄狀態（ADR-0006）：檔案內容 + diff。只依賴 `rpc.cwd`（已綁定的工作區），
 * 實際讀檔走 Rust `read_workspace_file`（有工作區前綴閘門）。
 */
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { parseUnifiedPatch, type DiffSides } from "$lib/diff.js";
import { rpc, type ChatItem } from "$lib/rpc.svelte.js";
import { settings, type RightPaneTab } from "$lib/settings.svelte.js";
import { revealRightPane } from "$lib/viewport.svelte.js";

export type FileSlice = {
  path: string;
  workspace: string;
  text: string;
  size: number;
  truncated: boolean;
  lines: number;
};

export type DiffPayload = {
  /** 工作區內路徑（畫面顯示） */
  path: string;
  /** pi 給的 unified patch 原文 */
  patch: string;
  sides: DiffSides;
};

/** diff 呈現方式：auto = 依右欄寬度自動選（< 560px 單欄），使用者按了就以按的為準 */
export type DiffMode = "auto" | "split" | "unified";

/** 右欄寬度低於這個值就自動改用單欄（並排兩邊各 280px 以下讀不下去） */
export const SPLIT_DIFF_MIN_WIDTH = 560;

/** Rust `preview_page` 的回傳：網頁檔內容 + 給 iframe srcdoc 用的 base */
export type PreviewPage = {
  path: string;
  text: string;
  baseUrl: string;
  origin: string;
  size: number;
  truncated: boolean;
};

/** 看起來像網頁檔就交給右欄瀏覽器（agent 產出的 .html 就是這個入口） */
export function isWebPage(path: string): boolean {
  return /\.html?$/i.test(path.trim());
}

class RightPaneStore {
  file = $state<FileSlice | null>(null);
  diff = $state<DiffPayload | null>(null);
  /** diff 只看單欄或並排（跨分頁存活；重開程式回到 auto） */
  diffMode = $state<DiffMode>("auto");
  loading = $state(false);
  error = $state<string | null>(null);

  /** 瀏覽器分頁：只活在這一次，重開程式一定是空的（ADR-0006 修正：不記任何網址） */
  preview = $state<PreviewPage | null>(null);
  /**
   * 在本欄用 iframe 直接開的本機 dev server 網址（`http://localhost:1420`）。
   * 跟 `preview` 二選一：這個有值就用 iframe `src`，檔案預覽才用 `srcdoc`。
   * 外面的網站一律丟系統瀏覽器（ADR-0006）。
   */
  remoteUrl = $state<string | null>(null);
  previewError = $state<string | null>(null);
  previewLoading = $state(false);
  /** iframe 重掛用（換 key 就重新載入） */
  previewNonce = $state(0);
  /** 網址列內容，不持久化 */
  addressBar = $state("");
  /** 網址列下面那行提示（例如「已在系統瀏覽器開啟」） */
  addressNote = $state<string | null>(null);
  /** 本次執行期間的預覽紀錄，只給上一頁／下一頁用 */
  #history = $state<string[]>([]);
  #cursor = $state(-1);

  get canGoBack(): boolean {
    return this.#cursor > 0;
  }

  get canGoForward(): boolean {
    return this.#cursor >= 0 && this.#cursor < this.#history.length - 1;
  }

  /** 分頁狀態放在 settings，重開程式會沿用上一次看的分頁 */
  get tab(): RightPaneTab {
    return settings.rightPaneTab;
  }

  set tab(value: RightPaneTab) {
    settings.setRightPaneTab(value);
  }

  /** 開某個檔案（路徑可以是相對工作區或絕對） */
  async openFile(
    path: string,
    options: { switchTab?: boolean } = {},
  ): Promise<void> {
    const workspace = rpc.cwd;
    if (!workspace) {
      this.error = "還沒綁定工作區";
      return;
    }
    if (options.switchTab !== false) this.tab = "file";
    this.loading = true;
    this.error = null;
    try {
      const slice = await invoke<FileSlice>("read_workspace_file", {
        workspace,
        path,
      });
      this.file = slice;
    } catch (e) {
      this.file = null;
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.loading = false;
    }
  }

  /** 從工具卡開啟：有 patch 就跳 diff，網頁檔就跳瀏覽器，其餘開檔案 */
  async openTool(item: ChatItem): Promise<void> {
    const rawPath = item.toolArgs?.path ?? item.toolArgs?.file_path;
    const path = typeof rawPath === "string" ? rawPath : null;
    const patch = item.toolDetails?.patch;
    revealRightPane();
    if (path && isWebPage(path) && item.toolState !== "running") {
      await this.openPreview(path);
      return;
    }
    if (patch) {
      const sides = parseUnifiedPatch(patch);
      this.diff = { path: path ?? "（未知檔案）", patch, sides };
      this.tab = "diff";
      if (path) void this.openFile(path, { switchTab: false });
      return;
    }
    if (path) {
      void this.openFile(path);
      return;
    }
    this.error = "這個工具沒有檔案路徑可以檢視";
  }

  /** 直接吐一份 patch 到 diff 分頁（左欄「變更」清單點檔名時用） */
  showPatch(path: string, patch: string): void {
    revealRightPane();
    this.error = null;
    this.diff = { path, patch, sides: parseUnifiedPatch(patch) };
    this.tab = "diff";
    // 順手把檔案內容也載進來，side-by-side 才有右邊可對照；載不到（剛刪掉）就算了
    void this.openFile(path, { switchTab: false }).then(() => {
      if (!this.file) this.error = null;
    });
  }

  /** 顯示錯誤橫幅（例如 git 抓 patch 失敗） */
  fail(message: string): void {
    this.loading = false;
    this.diff = null;
    this.error = message;
  }

  /** 重新載入目前檔案（agent 改完檔可以按一下） */
  async reload(): Promise<void> {
    if (!this.file) return;
    await this.openFile(this.file.path, { switchTab: false });
  }

  /** 在右欄瀏覽器裡渲染工作區的網頁檔（agent 寫完 HTML 就點這個） */
  async openPreview(
    path: string,
    options: { record?: boolean } = {},
  ): Promise<void> {
    const workspace = rpc.cwd;
    if (!workspace) {
      this.previewError = "還沒綁定工作區";
      return;
    }
    revealRightPane();
    this.tab = "browser";
    this.previewLoading = true;
    this.previewError = null;
    this.remoteUrl = null;
    try {
      const page = await invoke<PreviewPage>("preview_page", {
        workspace,
        path,
      });
      this.preview = page;
      this.previewNonce += 1;
      this.addressBar = page.path;
      this.addressNote = null;
      if (options.record !== false) this.#pushHistory(page.path);
    } catch (e) {
      this.preview = null;
      this.previewError = e instanceof Error ? e.message : String(e);
    } finally {
      this.previewLoading = false;
    }
  }

  /**
   * 在本欄 iframe 直接開本機 dev server（ADR-0006 後續）。
   *
   * 先叫 Rust 探一條 TCP：dev server 沒起來就別讓 iframe 掛在那邊空等，
   * 直接給「1420 連不上」的訊息。iframe 收得到 `__TAURI_INTERNALS__` 嗎？
   * 不會——Tauri 的 init script 全部 `for_main_frame_only: true`，子框架沒 IPC。
   */
  async openRemote(url: string, options: { record?: boolean } = {}): Promise<void> {
    revealRightPane();
    this.tab = "browser";
    this.previewLoading = true;
    this.previewError = null;
    try {
      const report = await invoke<{ reachable: boolean; message: string }>("probe_local_url", {
        url,
      });
      if (!report.reachable) {
        this.remoteUrl = null;
        this.preview = null;
        this.previewError = report.message;
        return;
      }
      this.preview = null;
      this.remoteUrl = url;
      this.previewNonce += 1;
      this.addressBar = url;
      this.addressNote = null;
      if (options.record !== false) this.#pushHistory(url);
    } catch (e) {
      this.remoteUrl = null;
      this.previewError = e instanceof Error ? e.message : String(e);
    } finally {
      this.previewLoading = false;
    }
  }

  /** 網址列 enter：本機網址在右欄開，外面網站交給系統瀏覽器，其餘當工作區路徑預覽 */
  async openAddress(): Promise<void> {
    const raw = this.addressBar.trim();
    if (!raw) return;
    this.addressNote = null;
    if (/^https?:\/\//i.test(raw)) {
      // 外面的網站本欄不接（WebView 不當瀏覽器用），只認本機
      if (!/^https?:\/\/(localhost|127\.0\.0\.1|\[::1\])[:/]/i.test(raw)) {
        await this.openInSystemBrowserFor(raw);
        return;
      }
      await this.openRemote(raw);
      return;
    }
    if (/^[a-z][a-z0-9+.-]*:/i.test(raw)) {
      this.addressNote = "只支援 http(s) 網址或工作區內的檔案路徑";
      return;
    }
    await this.openPreview(raw);
  }

  /** 外面網站一律丟系統瀏覽器（右欄只認本機） */
  async openInSystemBrowserFor(url: string): Promise<void> {
    try {
      await openUrl(url);
      this.addressNote = "已在系統瀏覽器開啟（外面網站不在這裡開）";
      this.addressBar = "";
    } catch (e) {
      this.addressNote = `開不起來：${e instanceof Error ? e.message : String(e)}`;
    }
  }

  /** 目前這個本機網址丟系統瀏覽器（想用真的瀏覽器 devtools 時用） */
  async openInSystemBrowser(): Promise<void> {
    if (!this.remoteUrl) return;
    await this.openInSystemBrowserFor(this.remoteUrl);
  }

  /**
   * 關掉瀏覽器分頁的內容（清掉 iframe 讓 WebView 把資源還回來），分頁本身留著。
   * 這是使用者要求「可以關閉清空狀態」的那顆按鈕。
   */
  closePreview(): void {
    this.preview = null;
    this.remoteUrl = null;
    this.previewError = null;
    this.previewLoading = false;
    this.addressBar = "";
    this.addressNote = null;
    this.#history = [];
    this.#cursor = -1;
    this.previewNonce += 1;
  }

  reloadPreview(): void {
    if (!this.preview && !this.remoteUrl) return;
    this.previewNonce += 1;
  }

  back(): void {
    if (!this.canGoBack) return;
    this.#cursor -= 1;
    void this.#openEntry(this.#history[this.#cursor]);
  }

  forward(): void {
    if (!this.canGoForward) return;
    this.#cursor += 1;
    void this.#openEntry(this.#history[this.#cursor]);
  }

  /** 歷史紀錄兩種都有：本機網址（iframe src）與工作區檔案（srcdoc） */
  #openEntry(entry: string): void {
    if (/^https?:\/\//i.test(entry)) void this.openRemote(entry, { record: false });
    else void this.openPreview(entry, { record: false });
  }

  #pushHistory(path: string): void {
    this.#history = [...this.#history.slice(0, this.#cursor + 1), path];
    this.#cursor = this.#history.length - 1;
  }

  close(): void {
    settings.toggleRightPane(false);
  }

  /** 按已經選中的那個就退回 auto（標題列那兩顆鈕的雙擊行為） */
  setDiffMode(mode: "split" | "unified"): void {
    this.diffMode = this.diffMode === mode ? "auto" : mode;
  }
}

export const rightPane = new RightPaneStore();
