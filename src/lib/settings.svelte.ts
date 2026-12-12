/**
 * UI 偏好：存在 webview 的 localStorage，關掉程式再開會沿用上次的設定。
 *
 * 視窗位置／大小不放這裡（那是 Rust 的 `window_state.rs` 在管，寫進 app_config_dir/window.json）。
 * 這裡只管「pi 會話內看得出來」的東西：工作區、模型、思考強度、左右欄開關與寬度。
 *
 * 欄寬一律用 **CSS 邏輯像素（px）**，不用 rem／固定大像素：
 * - 沒拖過 → `null`，寬度交給 `clamp()` 跟著視窗流體縮放（4K 150% 與 1080p 都不破版）
 * - 拖過 → 記住實際 px，並夾在各自的可拖範圍內
 */

import { cleanWorkspacePath } from "$lib/utils.js";

/** 模型只存識別碼，名字每次從 pi 的 `get_available_models` 重抓 */
export type ModelRef = { provider: string; id: string };
export type PaneSide = "left" | "right";

type Stored = {
  workspace?: string | null;
  /** 左欄工作區樹（之前的工作區清單，新到舊） */
  workspaces?: string[];
  /** 設定檔裡「原本」的寫法（收斂前），只用來判斷要不要把收斂後的値寫回去 */
  rawWorkspace?: string | null;
  model?: ModelRef | null;
  thinkingLevel?: string;
  leftPaneOpen?: boolean;
  rightPaneOpen?: boolean;
  rightPaneTab?: RightPaneTab;
  /** 右欄開著的分頁（只記種類＋路徑，內容重開再抓） */
  rightPaneTabs?: StoredTab[];
  rightPaneActive?: number;
  /** px；沒有 = 流體（clamp），使用者拖過才有數字 */
  leftPaneWidth?: number | null;
  rightPaneWidth?: number | null;
  /** 按過「稍後再問」的工作區（原字串）：那個資料夾不再自動彈信任詢問 */
  trustSnoozed?: string[];
  /** 置頂的會話（`session.path`）：左欄固定排在最上面 */
  pinnedSessions?: string[];
  /** 一輪跑完的提示音（預設開） */
  soundEnabled?: boolean;
  /** 上次開著的分頁（重開程式還原，休眠狀態不 spawn） */
  openTabs?: StoredTabEntry[];
  /** 上次看的是第幾個分頁 */
  activeTab?: number;
};

/** 分頁還原用：只記位置跟身分，內容重新接續 */
export type StoredTabEntry = {
  workspace: string;
  sessionPath?: string | null;
  sessionFile?: string | null;
  title?: string | null;
  /** 上次住在獨立視窗：重啟後要擺回去（幾何在後端的 detached.json） */
  detached?: boolean;
};

/**
 * 右欄分頁種類（ADR-0010 改像瀏覽器一樣多分頁）：
 * `home` 是空白分頁（裡面是啟動按鈕排）、`ops` 是本輪文件（逐筆操作記錄）。
 */
export type RightPaneTab = "home" | "file" | "diff" | "browser" | "ops" | "git";

/** 存進 localStorage 的分頁描述：只夠把外殼長回來 */
export type StoredTab = { kind: RightPaneTab; path: string };

const KEY = "pi-desktop:settings";
/** 預設思考強度：低，省 token */
export const DEFAULT_THINKING_LEVEL = "low";
export const DEFAULT_LEFT_PANE_OPEN = true;
export const DEFAULT_RIGHT_PANE_OPEN = true;

/** 拖曳範圍（px）：拖到界外就夾住，不是直接把版面撐爆 */
export const MIN_LEFT_PANE_WIDTH = 200;
export const MAX_LEFT_PANE_WIDTH = 400;
export const MIN_RIGHT_PANE_WIDTH = 280;
export const MAX_RIGHT_PANE_WIDTH = 640;

/**
 * 沒拖過就吃這個流體寬度：
 * 4K 150%（邏輯 2560px）左欄 280px／右欄 360px 三欄照樣寬鬆；
 * 1080p 開雙側欄時左欄縮到 240px、右欄 280px，中間對話區還有 700px 以上。
 */
export const LEFT_PANE_FLUID_WIDTH = "clamp(240px, 16vw, 280px)";
export const RIGHT_PANE_FLUID_WIDTH = "clamp(340px, 24vw, 440px)";

const THINKING_LEVELS = ["off", "minimal", "low", "medium", "high", "xhigh", "max"] as const;
const RIGHT_PANE_TABS: readonly RightPaneTab[] = ["home", "file", "diff", "browser", "ops", "git"];
/** 舊版（ADR-0006）存的是單一分頁名，`changes` 改名成 `ops` */
const LEGACY_TABS: Record<string, RightPaneTab> = { changes: "ops" };

function toStoredTab(raw: unknown): StoredTab | null {
  if (!raw || typeof raw !== "object") return null;
  const entry = raw as Record<string, unknown>;
  const kind = typeof entry.kind === "string" ? entry.kind : "";
  const normalized = LEGACY_TABS[kind] ?? kind;
  if (!(RIGHT_PANE_TABS as readonly string[]).includes(normalized)) return null;
  return { kind: normalized as RightPaneTab, path: typeof entry.path === "string" ? entry.path : "" };
}

function readStored(): Stored {
  try {
    const raw = globalThis.localStorage?.getItem(KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return {};
    const data = parsed as Record<string, unknown>;
    const model = data.model as Record<string, unknown> | null | undefined;
    const thinkingLevel =
      typeof data.thinkingLevel === "string" &&
      (THINKING_LEVELS as readonly string[]).includes(data.thinkingLevel)
        ? data.thinkingLevel
        : undefined;
    const tab = RIGHT_PANE_TABS.find((candidate) => candidate === data.rightPaneTab);
    const storedTabs = Array.isArray(data.rightPaneTabs)
      ? data.rightPaneTabs.map(toStoredTab).filter((entry): entry is StoredTab => entry !== null)
      : [];
    const storedOpenTabs = Array.isArray(data.openTabs)
      ? data.openTabs
          .map(toStoredTabEntry)
          .filter((entry): entry is StoredTabEntry => entry !== null)
      : [];
    const storedWorkspaces = Array.isArray(data.workspaces)
      ? data.workspaces
          .filter((entry): entry is string => typeof entry === "string" && entry.trim().length > 0)
          .map((entry) => cleanWorkspacePath(entry) || entry)
          .filter(
            (entry, index, list) =>
              list.findIndex((candidate) => workspaceKey(candidate) === workspaceKey(entry)) === index,
          )
      : undefined;
    return {
      workspace:
        typeof data.workspace === "string" && data.workspace
          ? cleanWorkspacePath(data.workspace)
          : undefined,
      workspaces: storedWorkspaces,
      rawWorkspace: typeof data.workspace === "string" && data.workspace ? data.workspace : undefined,
      model:
        model && typeof model.provider === "string" && typeof model.id === "string"
          ? { provider: model.provider, id: model.id }
          : null,
      thinkingLevel,
      leftPaneOpen: typeof data.leftPaneOpen === "boolean" ? data.leftPaneOpen : undefined,
      rightPaneOpen: typeof data.rightPaneOpen === "boolean" ? data.rightPaneOpen : undefined,
      rightPaneTab: tab,
      rightPaneTabs:
        storedTabs.length > 0
          ? storedTabs
          : tab
            ? [{ kind: tab, path: "" }]
            : undefined,
      rightPaneActive:
        typeof data.rightPaneActive === "number" && Number.isFinite(data.rightPaneActive)
          ? Math.max(0, Math.trunc(data.rightPaneActive))
          : 0,
      openTabs: storedOpenTabs,
      activeTab:
        typeof data.activeTab === "number" && Number.isFinite(data.activeTab)
          ? Math.max(0, Math.trunc(data.activeTab))
          : 0,
      leftPaneWidth:
        typeof data.leftPaneWidth === "number" && Number.isFinite(data.leftPaneWidth)
          ? clampPaneWidth(data.leftPaneWidth, "left")
          : undefined,
      rightPaneWidth:
        typeof data.rightPaneWidth === "number" && Number.isFinite(data.rightPaneWidth)
          ? clampPaneWidth(data.rightPaneWidth, "right")
          : undefined,
      trustSnoozed: Array.isArray(data.trustSnoozed)
        ? data.trustSnoozed.filter(
            (entry): entry is string => typeof entry === "string" && entry.trim().length > 0,
          )
        : undefined,
    };
  } catch {
    return {};
  }
}

/**
 * 工作區路徑比對用的鍵：大小寫、`\\` 與 `/`、尾端分隔符都不計。
 *
 * 這裡**不做** canonicalize（webview 拿不到），所以只保證「同一串路徑寫法」會對上：
 * 資料夾選擇器每次都回同一種寫法，夠用。
 */
/** 工作區路徑比對用的鍵（左欄樹／信任名單共用）。 */
export function workspaceKey(path: string): string {
  return path
    .trim()
    .replace(/\\/g, "/")
    .replace(/\/+$/u, "")
    .toLowerCase();
}

/** 舊版存的是 rem（14–120），換算成 px；新的一律就是 px */
function fromStored(value: number, side: PaneSide): number {
  const px = value > 0 && value < 100 ? value * 16 : value;
  return clampPaneWidth(px, side);
}

class SettingsStore {
  /** 上次綁定的工作區：開程式就自動接續（ADR-0004 修訂） */
  workspace = $state<string | null>(null);
  /** 左欄的工作區樹（新到舊；第一個是最近用過的） */
  workspaces = $state<string[]>([]);
  /** 一輪跑完要不要響提示音 */
  soundEnabled = $state(true);
  /** 分頁還原：上次開著的分頁（休眠狀態，點到才 spawn） */
  openTabs = $state<StoredTabEntry[]>([]);
  activeTab = $state(0);
  model = $state<ModelRef | null>(null);
  thinkingLevel = $state<string>(DEFAULT_THINKING_LEVEL);
  leftPaneOpen = $state<boolean>(DEFAULT_LEFT_PANE_OPEN);
  rightPaneOpen = $state<boolean>(DEFAULT_RIGHT_PANE_OPEN);
  rightPaneTab = $state<RightPaneTab>("home");
  /** 右欄分頁（只存外殼：種類＋路徑）；真正的內容在 rightPane store */
  rightPaneTabs = $state<StoredTab[]>([]);
  rightPaneActive = $state(0);
  /** `null` = 流體；數字 = 使用者拖過的固定 px */
  leftPaneWidth = $state<number | null>(null);
  rightPaneWidth = $state<number | null>(null);
  /**
   * 按過「稍後再問」的工作區。
   *
   * 為什麼進 settings：只活在記憶體的話，關掉程式再開又彈一次，等於沒回答。
   * 真正的答案（信任／不信任）在 Rust 的 `state.json`，這裡只記「別再自動問」。
   */
  trustSnoozed = $state<string[]>([]);
  /**
   * 置頂的會話（存 `session.path` 完整路徑）。
   *
   * 為什麼存在 localStorage 而不是改 pi 的會話檔：置頂純粹是本程式的顯示偏好，
   * 寫進 `.jsonl` 會讓 TUI 那邊也多出一個不認識的欄位。
   */
  pinnedSessions = $state<string[]>([]);

  constructor() {
    const stored = readStored();
    this.workspace = stored.workspace ?? null;
    // 舊版只存一顆工作區：讀進來就自動升級成清單（第 3 期），不要讓它一開就空白
    this.workspaces = stored.workspaces ?? (this.workspace ? [this.workspace] : []);
    if (
      this.workspace &&
      !this.workspaces.some((path) => workspaceKey(path) === workspaceKey(this.workspace!))
    ) {
      this.workspaces = [this.workspace, ...this.workspaces];
    }
    this.model = stored.model ?? null;
    this.thinkingLevel = stored.thinkingLevel ?? DEFAULT_THINKING_LEVEL;
    this.leftPaneOpen = stored.leftPaneOpen ?? DEFAULT_LEFT_PANE_OPEN;
    this.rightPaneOpen = stored.rightPaneOpen ?? DEFAULT_RIGHT_PANE_OPEN;
    this.rightPaneTab = stored.rightPaneTab ?? "home";
    this.rightPaneTabs = stored.rightPaneTabs ?? [];
    this.rightPaneActive = stored.rightPaneActive ?? 0;
    this.leftPaneWidth =
      typeof stored.leftPaneWidth === "number"
        ? fromStored(stored.leftPaneWidth, "left")
        : null;
    this.rightPaneWidth =
      typeof stored.rightPaneWidth === "number"
        ? fromStored(stored.rightPaneWidth, "right")
        : null;
    this.trustSnoozed = stored.trustSnoozed ?? [];
    this.pinnedSessions = stored.pinnedSessions ?? [];
    this.soundEnabled = stored.soundEnabled ?? true;
    this.openTabs = Array.isArray(stored.openTabs) ? stored.openTabs : [];
    this.activeTab = typeof stored.activeTab === "number" ? stored.activeTab : 0;
    // 舊設定裡的寫法（例如 `D:\\\\a\\\\b`）讀進來收一次就順手寫回去，
    // 不要讓它下次又被讀回來：同一顆資料夾換一種寫法，pi 的會話清單就對不上。
    if (stored.rawWorkspace && stored.rawWorkspace !== this.workspace) this.#persist();
  }

  /** 左欄實際吃的寬度：拖過就 px，沒拖過交給 clamp 流體縮放 */
  get leftPaneCssWidth(): string {
    return this.leftPaneWidth === null ? LEFT_PANE_FLUID_WIDTH : `${this.leftPaneWidth}px`;
  }

  /** 右欄實際吃的寬度（同上） */
  get rightPaneCssWidth(): string {
    return this.rightPaneWidth === null ? RIGHT_PANE_FLUID_WIDTH : `${this.rightPaneWidth}px`;
  }

  /** 記住工作區（下次開程式直接接續，不用再選一次） */
  setWorkspace(path: string | null): void {
    // 不管是資料夾選擇器回來的、還是 agent／舊設定給的，一律先收乾淨：
    // 同一顆資料夾用 `D:\\a\\b` 跟 `D:\a\b` 去問 `list_sessions`，pi 只認得後面那種寫法。
    const next = path === null ? null : cleanWorkspacePath(path) || null;
    if (next === null) {
      if (this.workspace === null) return;
      this.workspace = null;
      this.#persist();
      return;
    }
    this.#upsertWorkspace(next);
    if (this.workspace === next) return;
    this.workspace = next;
    this.#persist();
  }

  /** 把一顆工作區加進左欄樹（重複的就拉到最前面），並設成 active */
  addWorkspace(path: string): string {
    const next = cleanWorkspacePath(path) || path;
    this.#upsertWorkspace(next);
    if (this.workspace !== next) {
      this.workspace = next;
      this.#persist();
    }
    return next;
  }

  /** 從左欄移除工作區（只動清單，不碰磁碟上的任何檔） */
  removeWorkspace(path: string): void {
    const key = workspaceKey(path);
    const next = this.workspaces.filter((entry) => workspaceKey(entry) !== key);
    if (next.length === this.workspaces.length) return;
    this.workspaces = next;
    if (this.workspace && workspaceKey(this.workspace) === key) {
      this.workspace = next[0] ?? null;
    }
    this.#persist();
  }

  #upsertWorkspace(path: string): void {
    const key = workspaceKey(path);
    const rest = this.workspaces.filter((entry) => workspaceKey(entry) !== key);
    this.workspaces = [path, ...rest];
  }

  /** 記住使用者選的模型（下次開會話會自動套回去）。 */
  setModel(model: ModelRef | null): void {
    const same =
      this.model?.provider === model?.provider && this.model?.id === model?.id;
    if (same) return;
    this.model = model;
    this.#persist();
  }

  setThinkingLevel(level: string): void {
    if (this.thinkingLevel === level) return;
    this.thinkingLevel = level;
    this.#persist();
  }

  toggleLeftPane(open = !this.leftPaneOpen): void {
    if (this.leftPaneOpen === open) return;
    this.leftPaneOpen = open;
    this.#persist();
  }

  toggleRightPane(open = !this.rightPaneOpen): void {
    if (this.rightPaneOpen === open) return;
    this.rightPaneOpen = open;
    this.#persist();
  }

  setRightPaneTab(tab: RightPaneTab): void {
    if (this.rightPaneTab === tab) return;
    this.rightPaneTab = tab;
    this.#persist();
  }

  /** 右欄分頁清單（rightPane store 每次開關分頁都會寫回來） */
  setRightPaneTabs(tabs: StoredTab[], active: number): void {
    this.rightPaneTabs = tabs;
    this.rightPaneActive = active;
    this.rightPaneTab = tabs[active]?.kind ?? tabs[0]?.kind ?? "home";
    this.#persist();
  }

  /** 拖曳左欄：收 px，超出 200–400 自動夾住 */
  setLeftPaneWidth(px: number): void {
    const width = clampPaneWidth(px, "left");
    if (this.leftPaneWidth === width) return;
    this.leftPaneWidth = width;
    this.#persist();
  }

  /** 拖曳右欄：收 px，超出 240–520 自動夾住 */
  setRightPaneWidth(px: number): void {
    const width = clampPaneWidth(px, "right");
    if (this.rightPaneWidth === width) return;
    this.rightPaneWidth = width;
    this.#persist();
  }

  /** 這個工作區按過「稍後再問」嗎（開場要不要彈信任詢問就靠它） */
  isTrustSnoozed(path: string | null): boolean {
    if (!path) return false;
    const key = workspaceKey(path);
    return this.trustSnoozed.some((candidate) => workspaceKey(candidate) === key);
  }

  /** 記住「稍後再問」：關掉程式再開也不要再自動彈 */
  snoozeTrust(path: string | null): void {
    if (!path || this.isTrustSnoozed(path)) return;
    this.trustSnoozed = [...this.trustSnoozed, path];
    this.#persist();
  }

  /** 真的回答了（信任／不信任）就把「稍後再問」忘掉，下次改資料夾會重新問 */
  clearTrustSnooze(path: string | null): void {
    if (!path) return;
    const key = workspaceKey(path);
    const next = this.trustSnoozed.filter((candidate) => workspaceKey(candidate) !== key);
    if (next.length === this.trustSnoozed.length) return;
    this.trustSnoozed = next;
    this.#persist();
  }

  /** 雙擊分隔條：回到流體寬度（跟著視窗縮放） */
  resetPaneWidth(side: PaneSide): void {
    if (side === "left") {
      if (this.leftPaneWidth === null) return;
      this.leftPaneWidth = null;
    } else {
      if (this.rightPaneWidth === null) return;
      this.rightPaneWidth = null;
    }
    this.#persist();
  }

  /** 這筆會話有沒有置頂 */
  isPinned(path: string): boolean {
    return this.pinnedSessions.includes(path);
  }

  /** 置頂／取消置頂（沒有就插到最前面，最新的置頂排第一個） */
  togglePin(path: string): void {
    if (!path) return;
    this.pinnedSessions = this.isPinned(path)
      ? this.pinnedSessions.filter((item) => item !== path)
      : [path, ...this.pinnedSessions];
    this.#persist();
  }

  /** 分頁被關／新增／換位置時記一下，下次開程式把分頁還回來 */
  setOpenTabs(tabs: StoredTabEntry[], activeTab: number): void {
    this.openTabs = tabs;
    this.activeTab = activeTab;
    this.#persist();
  }

  /** 靜音開關（提示音） */
  toggleSound(enabled = !this.soundEnabled): void {
    if (this.soundEnabled === enabled) return;
    this.soundEnabled = enabled;
    this.#persist();
  }

  /** 會話被刪掉時把置頂一起清掉（不然清單上會留一條永遠對不上的路徑） */
  forgetPinned(paths: string[]): void {
    const next = this.pinnedSessions.filter((item) => !paths.includes(item));
    if (next.length === this.pinnedSessions.length) return;
    this.pinnedSessions = next;
    this.#persist();
  }

  #persist(): void {
    const body: Stored = {
      workspace: this.workspace,
      workspaces: this.workspaces.length > 0 ? this.workspaces : undefined,
      model: this.model,
      thinkingLevel: this.thinkingLevel,
      leftPaneOpen: this.leftPaneOpen,
      rightPaneOpen: this.rightPaneOpen,
      rightPaneTab: this.rightPaneTab,
      rightPaneTabs: this.rightPaneTabs,
      rightPaneActive: this.rightPaneActive,
      soundEnabled: this.soundEnabled,
      openTabs: this.openTabs.length > 0 ? this.openTabs : undefined,
      activeTab: this.openTabs.length > 0 ? this.activeTab : undefined,
      leftPaneWidth: this.leftPaneWidth,
      rightPaneWidth: this.rightPaneWidth,
      trustSnoozed: this.trustSnoozed.length > 0 ? this.trustSnoozed : undefined,
      pinnedSessions: this.pinnedSessions.length > 0 ? this.pinnedSessions : undefined,
    };
    try {
      globalThis.localStorage?.setItem(KEY, JSON.stringify(body));
    } catch {
      /* 沒有 localStorage 就只活在這一次 */
    }
  }
}

/** 分頁還原用的一筆（壞資料就丟掉，不要讓它撑爆啟動） */
function toStoredTabEntry(raw: unknown): StoredTabEntry | null {
  if (!raw || typeof raw !== "object") return null;
  const data = raw as Record<string, unknown>;
  if (typeof data.workspace !== "string" || !data.workspace) return null;
  return {
    workspace: cleanWorkspacePath(data.workspace) || data.workspace,
    sessionPath: typeof data.sessionPath === "string" ? data.sessionPath : null,
    sessionFile: typeof data.sessionFile === "string" ? data.sessionFile : null,
    title: typeof data.title === "string" ? data.title : null,
    ...(data.detached === true ? { detached: true } : {}),
  };
}

/** 夾在該側的可拖範圍內，四捨五入到整數 px */
function clampPaneWidth(px: number, side: PaneSide): number {
  const min = side === "left" ? MIN_LEFT_PANE_WIDTH : MIN_RIGHT_PANE_WIDTH;
  const max = side === "left" ? MAX_LEFT_PANE_WIDTH : MAX_RIGHT_PANE_WIDTH;
  return Math.round(Math.min(max, Math.max(min, px)));
}

export const settings = new SettingsStore();
