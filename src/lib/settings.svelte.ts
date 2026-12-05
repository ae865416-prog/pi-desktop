/**
 * UI 偏好：存在 webview 的 localStorage，關掉程式再開會沿用上次的設定。
 *
 * 視窗位置／大小不放這裡（那是 Rust 的 `window_state.rs` 在管，寫進 app_config_dir/window.json）。
 * 這裡只管「pi 會話內看得出來」的東西：工作區、模型、思考強度、右欄開關。
 */

/** 模型只存識別碼，名字每次從 pi 的 `get_available_models` 重抓 */
export type ModelRef = { provider: string; id: string };

type Stored = {
  workspace?: string | null;
  model?: ModelRef | null;
  thinkingLevel?: string;
  rightPaneOpen?: boolean;
  rightPaneTab?: RightPaneTab;
  rightPaneWidth?: number;
};

/** 右欄分頁（ADR-0006：狀態放前端 store，重開還原）；瀏覽器分頁的網址不還原 */
export type RightPaneTab = "file" | "diff" | "browser" | "changes";

const KEY = "pi-desktop:settings";
/** 預設思考強度：低，省 token */
export const DEFAULT_THINKING_LEVEL = "low";
export const DEFAULT_RIGHT_PANE_OPEN = true;
/** 右欄寬度（rem）：拖曳範圍放很大，才能把中間壓小把 diff 全部看完 */
export const DEFAULT_RIGHT_PANE_WIDTH = 24;
export const MIN_RIGHT_PANE_WIDTH = 14;
export const MAX_RIGHT_PANE_WIDTH = 120;

const THINKING_LEVELS = ["off", "minimal", "low", "medium", "high", "xhigh", "max"] as const;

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
    return {
      workspace: typeof data.workspace === "string" && data.workspace ? data.workspace : undefined,
      model:
        model && typeof model.provider === "string" && typeof model.id === "string"
          ? { provider: model.provider, id: model.id }
          : null,
      thinkingLevel,
      rightPaneOpen: typeof data.rightPaneOpen === "boolean" ? data.rightPaneOpen : undefined,
      rightPaneTab:
        data.rightPaneTab === "diff" || data.rightPaneTab === "file" || data.rightPaneTab === "browser"
          ? data.rightPaneTab
          : undefined,
      rightPaneWidth:
        typeof data.rightPaneWidth === "number" && Number.isFinite(data.rightPaneWidth)
          ? clampWidth(data.rightPaneWidth)
          : undefined,
    };
  } catch {
    return {};
  }
}

class SettingsStore {
  /** 上次綁定的工作區：開程式就自動接續（ADR-0004 修訂） */
  workspace = $state<string | null>(null);
  model = $state<ModelRef | null>(null);
  thinkingLevel = $state<string>(DEFAULT_THINKING_LEVEL);
  rightPaneOpen = $state<boolean>(DEFAULT_RIGHT_PANE_OPEN);
  rightPaneTab = $state<RightPaneTab>("file");
  rightPaneWidth = $state<number>(DEFAULT_RIGHT_PANE_WIDTH);

  constructor() {
    const stored = readStored();
    this.workspace = stored.workspace ?? null;
    this.model = stored.model ?? null;
    this.thinkingLevel = stored.thinkingLevel ?? DEFAULT_THINKING_LEVEL;
    this.rightPaneOpen = stored.rightPaneOpen ?? DEFAULT_RIGHT_PANE_OPEN;
    this.rightPaneTab = stored.rightPaneTab ?? "file";
    this.rightPaneWidth = stored.rightPaneWidth ?? DEFAULT_RIGHT_PANE_WIDTH;
  }

  /** 記住工作區（下次開程式直接接續，不用再選一次） */
  setWorkspace(path: string | null): void {
    if (this.workspace === path) return;
    this.workspace = path;
    this.#persist();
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

  /** 拖曳右欄：只收 rem 數字，超出範圍自動夾住 */
  setRightPaneWidth(rem: number): void {
    const width = clampWidth(rem);
    if (this.rightPaneWidth === width) return;
    this.rightPaneWidth = width;
    this.#persist();
  }

  #persist(): void {
    const body: Stored = {
      workspace: this.workspace,
      model: this.model,
      thinkingLevel: this.thinkingLevel,
      rightPaneOpen: this.rightPaneOpen,
      rightPaneTab: this.rightPaneTab,
      rightPaneWidth: this.rightPaneWidth,
    };
    try {
      globalThis.localStorage?.setItem(KEY, JSON.stringify(body));
    } catch {
      /* 沒有 localStorage 就只活在這一次 */
    }
  }
}

/** `20–28rem` 之間，四捨五入到 0.5rem，避免拖出怪數字 */
function clampWidth(rem: number): number {
  const clamped = Math.min(MAX_RIGHT_PANE_WIDTH, Math.max(MIN_RIGHT_PANE_WIDTH, rem));
  return Math.round(clamped * 2) / 2;
}

export const settings = new SettingsStore();
