/**
 * 右欄狀態（ADR-0006、ADR-0010 改多分頁）：每個分頁自己帶一份內容
 * （檔案內容／diff／預覽／操作記錄／git），像瀏覽器一樣可以隨時關掉。
 * 只依賴 `rpc.cwd`（已綁定的工作區），實際讀檔走 Rust `read_workspace_file`。
 */
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { parseUnifiedPatch, type DiffSides } from "$lib/diff.js";
import { operations } from "$lib/operations.svelte.js";
import { rpc, type ChatItem } from "$lib/rpc.svelte.js";
import { settings, type RightPaneTab } from "$lib/settings.svelte.js";
import { revealRightPane } from "$lib/viewport.svelte.js";
import { externals } from "$lib/externals.svelte.js";
import { friendlyFileError, isOutsideWorkspace } from "$lib/workspacePath.js";

export type FileSlice = {
  path: string;
  workspace: string;
  text: string;
  size: number;
  truncated: boolean;
  lines: number;
  /** 工作區外的檔（「最近的檔案」裡那些外部依賴）：標「外部」、不畫目錄樹 */
  external?: boolean;
};

export type DiffPayload = {
  /** 工作區內路徑（畫面顯示） */
  path: string;
  /** pi 給的 unified patch 原文（或 git show 的） */
  patch: string;
  sides: DiffSides;
  /** 這份 patch 是從哪來的（commit 的 diff 不能重新載入，標題列要說清楚） */
  origin?: "worktree" | "commit" | "session";
  /** 標題列要提示的說明（例如「工作區沒差異，下面改成本會話的編輯紀錄」） */
  note?: string;
  /** `origin === "commit"` 時的 commit short hash */
  commit?: string;
};

/** diff 呈現方式：auto = 依右欄寬度自動選（< 560px 單欄），使用者按了就以按的為準 */
export type DiffMode = "auto" | "split" | "unified";

/** 右欄寬度低於這個值就自動改用單欄（並排兩邊各 280px 以下讀不下去） */
export const SPLIT_DIFF_MIN_WIDTH = 560;

/** 同時最多幾個分頁（超過就關掉最舊的，避免記憶體被吃光） */
export const MAX_PANE_TABS = 8;
/** 「重開上次關掉的」最多記幾頁（全域執行期有效，不進 settings） */
export const MAX_CLOSED_TABS = 10;

/** Rust `preview_page` 的回傳：網頁檔內容 + 給 iframe srcdoc 用的 base */
export type PreviewPage = {
  path: string;
  text: string;
  baseUrl: string;
  origin: string;
  size: number;
  truncated: boolean;
};

/** 一個分頁：內容槽各自獨立，關掉就整包丟掉 */
export type PaneTab = {
  id: string;
  kind: RightPaneTab;
  /** file／diff 的路徑（顯示與去重都用它） */
  path: string;

  file: FileSlice | null;
  diff: DiffPayload | null;

  /** 瀏覽器 */
  preview: PreviewPage | null;
  remoteUrl: string | null;
  previewError: string | null;
  previewLoading: boolean;
  /** iframe 重掛用（換 key 就重新載入） */
  previewNonce: number;
  addressBar: string;
  addressNote: string | null;
  history: string[];
  cursor: number;

  loading: boolean;
  error: string | null;

  /** Git：選到的 commit（詳情面板） */
  commit: string | null;
};

/** 看起來像網頁檔就交給右欄瀏覽器（agent 產出的 .html 就是這個入口） */
export function isWebPage(path: string): boolean {
  return /\.html?$/i.test(path.trim());
}

/** 分頁標題：路徑取檔名，網址取 host */
export function tabTitle(tab: PaneTab): string {
  switch (tab.kind) {
    case "home":
      return "新分頁";
    case "ops":
      return "變更";
    case "git":
      return "Git";
    case "browser": {
      const raw = tab.remoteUrl ?? tab.preview?.path ?? "";
      if (!raw) return "瀏覽器";
      const host = /^https?:\/\//i.test(raw) ? raw.replace(/^https?:\/\//i, "").split("/")[0] : "";
      return host || basename(raw) || "瀏覽器";
    }
    case "diff":
      return tab.path ? basename(tab.path) : "Diff";
    default:
      return tab.path ? basename(tab.path) : "檔案";
  }
}

function basename(path: string): string {
  const clean = path.replace(/\\/g, "/").replace(/\/+$/, "");
  const index = clean.lastIndexOf("/");
  return index >= 0 ? clean.slice(index + 1) : clean;
}

function emptyTab(kind: RightPaneTab, path = ""): PaneTab {
  return {
    id: `${kind}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`,
    kind,
    path,
    file: null,
    diff: null,
    preview: null,
    remoteUrl: null,
    previewError: null,
    previewLoading: false,
    previewNonce: 0,
    addressBar: "",
    addressNote: null,
    history: [],
    cursor: -1,
    loading: false,
    error: null,
    commit: null,
  };
}

/** 哪些分頁是同一個東西（開第二次就切過去，不要長出兩個一模一樣的分頁） */
function sameTarget(tab: PaneTab, kind: RightPaneTab, path: string): boolean {
  if (tab.kind !== kind) return false;
  switch (kind) {
    case "ops":
    case "git":
    case "home":
      return true;
    case "browser":
      return false;
    default:
      return tab.path === path;
  }
}

class RightPaneStore {
  tabs = $state<PaneTab[]>([]);
  activeId = $state<string>("");
  /** diff 只看單欄或並排（跨分頁存活；重開程式回到 auto） */
  diffMode = $state<DiffMode>("auto");

  #restored = false;
  /**
   * 剛關掉的分頁（後進先出）。只活在這次執行期：重開程式回不到上一批關掉的，
   * 這是刻意的 —— 存的只是分頁物件，裡面的檔案內容早就臭掉了。
   */
  #closed = $state<PaneTab[]>([]);

  get canReopen(): boolean {
    return this.#closed.length > 0;
  }
  get active(): PaneTab | null {
    return this.tabs.find((tab) => tab.id === this.activeId) ?? this.tabs[0] ?? null;
  }

  /** 目前分頁的種類（右欄所有「這是不是某種分頁」的判斷都吃這個） */
  get tab(): RightPaneTab {
    return this.active?.kind ?? "home";
  }

  /** 只換目前分頁的種類（不是開新分頁；新分頁走 openTab／launcher） */
  set tab(value: RightPaneTab) {
    const tab = this.active;
    if (!tab) {
      this.openTab(value);
      return;
    }
    if (tab.kind === value) return;
    tab.kind = value;
    this.#persist();
  }

  // ── 目前分頁的內容（給元件用，維持舊介面） ───────────────────────────
  get file(): FileSlice | null {
    return this.active?.file ?? null;
  }
  get diff(): DiffPayload | null {
    return this.active?.diff ?? null;
  }
  get preview(): PreviewPage | null {
    return this.active?.preview ?? null;
  }
  get remoteUrl(): string | null {
    return this.active?.remoteUrl ?? null;
  }
  get previewError(): string | null {
    return this.active?.previewError ?? null;
  }
  get previewLoading(): boolean {
    return this.active?.previewLoading ?? false;
  }
  get previewNonce(): number {
    return this.active?.previewNonce ?? 0;
  }
  get addressNote(): string | null {
    return this.active?.addressNote ?? null;
  }
  get addressBar(): string {
    return this.active?.addressBar ?? "";
  }
  set addressBar(value: string) {
    const tab = this.active;
    if (tab) tab.addressBar = value;
  }
  get error(): string | null {
    return this.active?.error ?? null;
  }
  get loading(): boolean {
    return this.active?.loading ?? false;
  }
  get canGoBack(): boolean {
    return (this.active?.cursor ?? -1) > 0;
  }
  get canGoForward(): boolean {
    const tab = this.active;
    if (!tab) return false;
    return tab.cursor >= 0 && tab.cursor < tab.history.length - 1;
  }

  // ── 分頁生命週期 ──────────────────────────────────────────────────
  /**
   * 開分頁：同一個東西已經開著就切過去；目前是空白分頁就填它；
   * 都不是才真的長一個新的（超過上限關掉最舊的）。
   */
  openTab(kind: RightPaneTab, path = ""): PaneTab {
    revealRightPane();
    const existing = this.tabs.find((tab) => sameTarget(tab, kind, path));
    if (existing) {
      this.activeId = existing.id;
      this.#persist();
      return existing;
    }
    const current = this.active;
    if (current && current.kind === "home" && !current.path) {
      current.kind = kind;
      current.path = path;
      this.#persist();
      return current;
    }
    return this.#push(emptyTab(kind, path));
  }

  /**
   * 把新分頁塞進列表（超過上限就丟最舊的非目前分頁）並設成目前分頁。
   * 一定要回傳 store 裡那個（$state 的 proxy）：拿新建的 plain 物件去改內容，畫面不會更新。
   */
  #push(tab: PaneTab): PaneTab {
    let next = [...this.tabs, tab];
    if (next.length > MAX_PANE_TABS) {
      const dropIndex = next.findIndex(
        (candidate) => candidate.id !== this.activeId && candidate.id !== tab.id,
      );
      if (dropIndex >= 0) next = next.filter((_, index) => index !== dropIndex);
    }
    this.tabs = next;
    this.activeId = tab.id;
    this.#persist();
    return this.tabs.find((candidate) => candidate.id === tab.id) ?? tab;
  }

  /** 開一個空白分頁（裡面是那排啟動按鈕） */
  openHome(): PaneTab {
    return this.#push(emptyTab("home"));
  }

  activate(id: string): void {
    if (!this.tabs.some((tab) => tab.id === id)) return;
    this.activeId = id;
    this.#persist();
  }

  closeTab(id: string): void {
    const index = this.tabs.findIndex((tab) => tab.id === id);
    if (index < 0) return;
    const closing = this.tabs[index];
    const wasActive = closing?.id === this.activeId;
    if (closing) this.#remember(closing);
    this.tabs = this.tabs.filter((tab) => tab.id !== id);
    if (this.tabs.length === 0) {
      const home = emptyTab("home");
      this.tabs = [home];
      this.activeId = home.id;
    } else if (wasActive) {
      const next = this.tabs[Math.min(index, this.tabs.length - 1)];
      this.activeId = next?.id ?? this.tabs[0]?.id ?? "";
    }
    this.#persist();
  }

  /** 關掉除了指定分頁以外的其他分頁 */
  closeOthers(id: string): void {
    const keep = this.tabs.find((tab) => tab.id === id);
    if (!keep) return;
    for (const tab of this.tabs) if (tab.id !== id) this.#remember(tab);
    this.tabs = [keep];
    this.activeId = keep.id;
    this.#persist();
  }

  /** 關掉全部分頁（留一個空白分頁，不然右欄會變成一塊空的） */
  closeAll(): void {
    for (const tab of this.tabs) this.#remember(tab);
    const home = emptyTab("home");
    this.tabs = [home];
    this.activeId = home.id;
    this.#persist();
  }

  /**
   * 重開剛關掉的分頁（後進先出）。內容原樣帶回來 —— 檔案內容可能已經過期，
   * 所以 `file`／`diff` 分頁重開後會再讀一次。
   */
  reopenLast(): void {
    const tab = this.#closed.at(-1);
    if (!tab) return;
    this.#closed = this.#closed.slice(0, -1);
    if (this.tabs.some((candidate) => candidate.id === tab.id)) return;
    this.tabs = [...this.tabs, tab];
    this.activeId = tab.id;
    this.#persist();
    if (tab.kind === "file" && tab.path) void this.#loadFile(tab, tab.path);
    else if (tab.kind === "diff" && tab.path) void this.#restoreDiff(tab);
  }

  /**
   * 存檔後把分頁裡那份內容換成剛寫回去的（行數、大小一起更新）。
   *
   * 同一個檔可能同時開在兩個分頁，它們手上的都是舊內容 —— 一起換。
   */
  markFileSaved(path: string, text: string): void {
    const lines = text === "" ? 0 : text.split("\n").length;
    const size = new TextEncoder().encode(text).length;
    for (const tab of this.tabs) {
      const file = tab.file;
      if (tab.kind !== "file" || !file || file.path !== path) continue;
      tab.file = { ...file, text, size, lines, truncated: false };
    }
  }

  /** 記一筆關掉的分頁；空白分頁沒東西好重開就跳過 */
  #remember(tab: PaneTab): void {
    if (tab.kind === "home" && !tab.path) return;
    this.#closed = [...this.#closed.filter((candidate) => candidate.id !== tab.id), tab].slice(
      -MAX_CLOSED_TABS,
    );
  }

  // ── 檔案／diff ────────────────────────────────────────────────────
  /**
   * 開某個檔案（路徑可以是相對工作區或絕對）。
   * 同一個檔已經有分頁就切過去；目前是空白分頁就填它。
   */
  async openFile(path: string): Promise<void> {
    revealRightPane();
    const tab = this.openTab("file", path);
    tab.kind = "file";
    tab.path = path;
    await this.#loadFile(tab, path);
  }

  /**
   * 在**指定的既存分頁**換檔案（檔案總管點檔用）。
   *
   * `openFile()` 每點一個檔就可能多一個分頁（上限 8 頁），目錄樹點兩三下就滿了；
   * 這裡只把目前這個分頁的內容槽換掉，分頁本身不動。
   */
  async openFileInTab(id: string, path: string): Promise<void> {
    revealRightPane();
    const tab = this.tabs.find((candidate) => candidate.id === id);
    if (!tab) {
      await this.openFile(path);
      return;
    }
    if (tab.path === path && tab.kind === "file" && tab.file) {
      this.activeId = tab.id;
      return;
    }
    tab.kind = "file";
    tab.path = path;
    tab.diff = null;
    this.activeId = tab.id;
    this.#persist();
    await this.#loadFile(tab, path);
  }

  /** 把檔案內容讀進指定分頁（restore 也用這條；不碰 active 是哪一個） */
  async #loadFile(tab: PaneTab, path: string): Promise<void> {
    const workspace = rpc.cwd ?? settings.workspace;
    tab.loading = true;
    tab.error = null;
    if (!workspace) {
      tab.file = null;
      tab.loading = false;
      tab.error = "還沒綁定工作區";
      return;
    }
    try {
      tab.file = await this.#readFile(path);
    } catch (e) {
      tab.file = null;
      const message = e instanceof Error ? e.message : String(e);
      // `os error 2/3` 直接貼上去像當機，翻成人話（外部檔案的權限拒絕照原文顯示）
      tab.error = isOutsideWorkspace(path) ? message : friendlyFileError(message);
    } finally {
      tab.loading = false;
    }
  }

  /**
   * 讀檔本體：工作區外走 `read_external_file`，其餘走 `read_workspace_file`。
   *
   * 外部路徑多半長成 `/c/Users/…`（agent 在 Git Bash 裡看到的那樣），
   * 磁碟機寫法的轉換在 Rust 邊（`files.rs` 的 `normalize_input`）做，前端不重複一份。
   */
  async #readFile(path: string): Promise<FileSlice> {
    const workspace = rpc.cwd ?? settings.workspace;
    if (!workspace) throw new Error("還沒綁定工作區");
    if (isOutsideWorkspace(path)) {
      // 只有本輪操作紀錄裡碰過的會被登記，其餘 Rust 會直接拒給
      await externals.sync([path]);
      return await invoke<FileSlice>("read_external_file", { workspace, path });
    }
    return await invoke<FileSlice>("read_workspace_file", { workspace, path });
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
      this.showPatch(path ?? "（未知檔案）", patch);
      return;
    }
    if (path) {
      void this.openFile(path);
      return;
    }
    this.fail("這個工具沒有檔案路徑可以檢視");
  }

  /** 直接吐一份 patch 到新的 diff 分頁（變更清單、commit 檔案都用這條）；沒給 patch 就自己跟 git 要 */
  showPatch(path: string, patch?: string): void {
    revealRightPane();
    const tab = this.openTab("diff", path);
    tab.kind = "diff";
    tab.path = path;
    tab.error = null;
    if (patch === undefined) {
      tab.diff = null;
      void this.#restoreDiff(tab);
      return;
    }
    tab.diff = { path, patch, sides: parseUnifiedPatch(patch), origin: "worktree" };
    // 順手把檔案內容也載進來，side-by-side 才有右邊可對照；載不到（剛刪掉）就算了
    void this.#loadFileInto(tab, path);
  }

  /** commit 裡的檔案：patch 只存在那筆 commit 裡，不要標成工作區 diff */
  showCommitPatch(path: string, patch: string, commit: string): void {
    revealRightPane();
    const tab = this.openTab("diff", path);
    tab.kind = "diff";
    tab.path = path;
    tab.error = null;
    tab.diff = { path, patch, sides: parseUnifiedPatch(patch), origin: "commit", commit };
    // commit 的舊版內容抓不到（會是現在工作區的版本），所以不並排、不載檔
    tab.file = null;
  }

  async #loadFileInto(tab: PaneTab, path: string): Promise<void> {
    const workspace = rpc.cwd ?? settings.workspace;
    if (!workspace) return;
    try {
      tab.file = await this.#readFile(path);
    } catch {
      tab.file = null;
    }
  }

  /** 顯示錯誤橫幅（例如 git 抓 patch 失敗） */
  fail(message: string): void {
    const tab = this.active;
    if (tab) {
      tab.loading = false;
      tab.diff = null;
      tab.error = message;
      return;
    }
    const home = this.openTab("home");
    home.error = message;
  }

  /** 重新載入目前檔案（agent 改完檔可以按一下） */
  async reload(): Promise<void> {
    const tab = this.active;
    if (!tab?.file) return;
    const path = tab.file.path;
    const workspace = rpc.cwd ?? settings.workspace;
    if (!workspace) return;
    tab.loading = true;
    try {
      // 外部檔案 reload 也走同一條（`tab.file.path` 已經是實際絕對路徑）
      tab.file = await this.#readFile(path);
      tab.error = null;
    } catch (e) {
      tab.error = e instanceof Error ? e.message : String(e);
    } finally {
      tab.loading = false;
    }
  }

  // ── 瀏覽器 ────────────────────────────────────────────────────────
  /**
   * 瀏覽器內容要裝進哪個分頁：目前的如果就是瀏覽器就沿用（上一頁／下一頁才不會越長越多），
   * 否則長一個新的。
   */
  #browserTab(): PaneTab {
    const current = this.active;
    if (current && current.kind === "browser") return current;
    return this.openTab("browser");
  }
  /** 在右欄瀏覽器裡渲染工作區的網頁檔（agent 寫完 HTML 就點這個） */
  async openPreview(
    path: string,
    options: { record?: boolean; tab?: PaneTab } = {},
  ): Promise<void> {
    const tab = options.tab ?? this.#browserTab();
    const workspace = rpc.cwd ?? settings.workspace;
    if (!workspace) {
      tab.previewError = "還沒綁定工作區";
      return;
    }
    revealRightPane();
    tab.kind = "browser";
    tab.previewLoading = true;
    tab.previewError = null;
    try {
      const page = await invoke<PreviewPage>("preview_page", { workspace, path });
      tab.preview = page;
      tab.remoteUrl = null;
      tab.previewNonce += 1;
      tab.path = page.path;
      tab.addressBar = page.path;
      tab.addressNote = null;
      if (options.record !== false) this.#pushHistory(tab, page.path);
    } catch (e) {
      // 失敗不把已經看到的東西抹掉（打錯路徑不該把上一頁也弄不見）
      tab.previewError = e instanceof Error ? e.message : String(e);
    } finally {
      tab.previewLoading = false;
    }
  }

  /**
   * 在本欄 iframe 直接開本機 dev server（ADR-0006 後續）。
   *
   * 先叫 Rust 探一條 TCP：dev server 沒起來就別讓 iframe 掛在那邊空等，
   * 直接給「1420 連不上」的訊息。iframe 收得到 `__TAURI_INTERNALS__` 嗎？
   * 不會——Tauri 的 init script 全部 `for_main_frame_only: true`，子框架沒 IPC。
   */
  async openRemote(url: string, options: { record?: boolean; tab?: PaneTab } = {}): Promise<void> {
    const tab = options.tab ?? this.#browserTab();
    revealRightPane();
    tab.kind = "browser";
    tab.previewLoading = true;
    tab.previewError = null;
    try {
      const report = await invoke<{ reachable: boolean; message: string }>("probe_local_url", { url });
      if (!report.reachable) {
        tab.addressNote = report.message;
        return;
      }
      tab.preview = null;
      tab.remoteUrl = url;
      tab.previewNonce += 1;
      tab.path = url;
      tab.addressBar = url;
      tab.addressNote = null;
      if (options.record !== false) this.#pushHistory(tab, url);
    } catch (e) {
      // 一樣不抹掉現有內容，難得使用者已經在看的頁面
      tab.addressNote = e instanceof Error ? e.message : String(e);
    } finally {
      tab.previewLoading = false;
    }
  }

  /** 網址列 enter：本機網址在右欄開，外面網站交給系統瀏覽器，其餘當工作區路徑預覽 */
  async openAddress(): Promise<void> {
    const tab = this.active;
    if (!tab) return;
    const raw = tab.addressBar.trim();
    if (!raw) return;
    tab.addressNote = null;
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
      tab.addressNote = "只支援 http(s) 網址或工作區內的檔案路徑";
      return;
    }
    await this.openPreview(raw);
  }

  /** 外面網站一律丟系統瀏覽器（右欄只認本機） */
  async openInSystemBrowserFor(url: string): Promise<void> {
    const tab = this.active;
    try {
      await openUrl(url);
      if (tab) {
        tab.addressNote = "已在系統瀏覽器開啟（外面網站不在這裡開）";
        tab.addressBar = "";
      }
    } catch (e) {
      if (tab) tab.addressNote = `開不起來：${e instanceof Error ? e.message : String(e)}`;
    }
  }

  /** 目前這個本機網址丟系統瀏覽器（想用真的瀏覽器 devtools 時用） */
  async openInSystemBrowser(): Promise<void> {
    const url = this.active?.remoteUrl;
    if (!url) return;
    await this.openInSystemBrowserFor(url);
  }

  /**
   * 關掉瀏覽器分頁的內容（清掉 iframe 讓 WebView 把資源還回來），分頁本身留著。
   * 這是使用者要求「可以關閉清空狀態」的那顆按鈕。
   */
  closePreview(): void {
    const tab = this.active;
    if (!tab) return;
    tab.preview = null;
    tab.remoteUrl = null;
    tab.previewError = null;
    tab.previewLoading = false;
    tab.addressBar = "";
    tab.addressNote = null;
    tab.path = "";
    tab.history = [];
    tab.cursor = -1;
    tab.previewNonce += 1;
  }

  reloadPreview(): void {
    const tab = this.active;
    if (!tab?.preview && !tab?.remoteUrl) return;
    tab.previewNonce += 1;
  }

  back(): void {
    const tab = this.active;
    if (!tab || !this.canGoBack) return;
    tab.cursor -= 1;
    const entry = tab.history[tab.cursor];
    if (entry) void this.#openEntry(tab, entry);
  }

  forward(): void {
    const tab = this.active;
    if (!tab || !this.canGoForward) return;
    tab.cursor += 1;
    const entry = tab.history[tab.cursor];
    if (entry) void this.#openEntry(tab, entry);
  }

  /** 歷史紀錄兩種都有：本機網址（iframe src）與工作區檔案（srcdoc） */
  #openEntry(tab: PaneTab, entry: string): void {
    if (tab.id !== this.activeId) this.activeId = tab.id;
    if (/^https?:\/\//i.test(entry)) void this.openRemote(entry, { record: false, tab });
    else void this.openPreview(entry, { record: false, tab });
  }

  #pushHistory(tab: PaneTab, path: string): void {
    tab.history = [...tab.history.slice(0, tab.cursor + 1), path];
    tab.cursor = tab.history.length - 1;
  }

  // ── 其他 ──────────────────────────────────────────────────────────
  close(): void {
    settings.toggleRightPane(false);
  }

  /** 按已經選中的那個就退回 auto（標題列那兩顆鈕的雙擊行為） */
  setDiffMode(mode: "split" | "unified"): void {
    this.diffMode = this.diffMode === mode ? "auto" : mode;
  }

  // ── 分頁清單持久化（只記種類＋路徑，內容重開再抓） ─────────────────
  #persist(): void {
    settings.setRightPaneTabs(
      this.tabs.map((tab) => ({ kind: tab.kind, path: tab.path })),
      Math.max(
        0,
        this.tabs.findIndex((tab) => tab.id === this.activeId),
      ),
    );
  }

  /**
   * 開程式時把上次的分頁長回來：檔案分頁重新讀檔、diff 分頁重新問 git，
   * 瀏覽器分頁只留空殼（網址不還原，ADR-0006）。
   */
  restore(): void {
    if (this.#restored) return;
    this.#restored = true;
    const stored = settings.rightPaneTabs;
    const activeIndex = settings.rightPaneActive;
    if (this.tabs.length > 0) return;
    if (stored.length === 0) {
      const home = emptyTab("home");
      this.tabs = [home];
      this.activeId = home.id;
      return;
    }
    const tabs = stored.map((entry) => {
      const tab = emptyTab(entry.kind, entry.path ?? "");
      if (entry.kind === "browser") tab.addressBar = entry.path ?? "";
      return tab;
    });
    this.tabs = tabs;
    const active = tabs[Math.min(Math.max(activeIndex, 0), tabs.length - 1)];
    this.activeId = active?.id ?? tabs[0]?.id ?? "";
    // 內容非同步補回來（不要卡住第一帧）；走 store 裡的 proxy 才會有反應
    for (const tab of this.tabs) {
      if (tab.kind === "file" && tab.path) void this.#loadFile(tab, tab.path);
      else if (tab.kind === "diff" && tab.path) void this.#restoreDiff(tab);
    }
  }

  /**
   * 把「還沒抓到內容」的分頁補回來。
   * 開程式時 restore 可能早於 pi 子進程綁定工作區（`rpc.cwd` 還沒值），
   * 那幾頁會停在「還沒綁定工作區」；工作區一就緒就再跑一次。
   */
  async fillMissing(): Promise<void> {
    const workspace = rpc.cwd ?? settings.workspace;
    if (!workspace) return;
    for (const tab of this.tabs) {
      if (tab.kind === "file" && tab.path && !tab.file && !tab.loading) {
        await this.#loadFile(tab, tab.path);
      } else if (tab.kind === "diff" && tab.path && !tab.diff) {
        await this.#restoreDiff(tab);
      }
    }
  }

  async #restoreDiff(tab: PaneTab): Promise<void> {
    const workspace = rpc.cwd ?? settings.workspace;
    if (!workspace) return;
    try {
      const patch = await invoke<string>("git_diff", { workspace, path: tab.path });
      if (patch.trim()) {
        tab.diff = { path: tab.path, patch, sides: parseUnifiedPatch(patch), origin: "worktree" };
        void this.#loadFileInto(tab, tab.path);
        return;
      }
      // 工作區對 HEAD 沒差異（多半是這輪已經 commit 了）→ 用本會話自己的紀錄
      await this.#loadFileInto(tab, tab.path);
      const fallback = operations.sessionPatch(tab.path, tab.file?.text ?? null);
      if (fallback) {
        tab.diff = {
          path: tab.path,
          patch: fallback.patch,
          sides: parseUnifiedPatch(fallback.patch),
          origin: "session",
          note: fallback.note,
        };
        return;
      }
      tab.error = "這個檔跟 HEAD 已經沒有差異（工作區是乾淨的），本會話也沒留下可以還原的 patch。";
    } catch {
      /* 檔案沒了或不是 repo：留空殼，使用者按左邊工具卡就回來了 */
    }
  }
}

export const rightPane = new RightPaneStore();
