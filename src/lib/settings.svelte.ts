/**
 * UI 偏好：存在 webview 的 localStorage，關掉程式再開會沿用上次的設定。
 *
 * 視窗位置／大小不放這裡（那是 Rust 的 `window_state.rs` 在管，寫進 app_config_dir/window.json）。
 * 這裡只管「pi 會話內看得出來」的東西：模型、思考強度、右欄開關。
 */

/** 模型只存識別碼，名字每次從 pi 的 `get_available_models` 重抓 */
export type ModelRef = { provider: string; id: string };

type Stored = {
  model?: ModelRef | null;
  thinkingLevel?: string;
  rightPaneOpen?: boolean;
};

const KEY = "pi-desktop:settings";
/** 預設思考強度：低，省 token */
export const DEFAULT_THINKING_LEVEL = "low";
export const DEFAULT_RIGHT_PANE_OPEN = true;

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
      model:
        model && typeof model.provider === "string" && typeof model.id === "string"
          ? { provider: model.provider, id: model.id }
          : null,
      thinkingLevel,
      rightPaneOpen: typeof data.rightPaneOpen === "boolean" ? data.rightPaneOpen : undefined,
    };
  } catch {
    return {};
  }
}

class SettingsStore {
  model = $state<ModelRef | null>(null);
  thinkingLevel = $state<string>(DEFAULT_THINKING_LEVEL);
  rightPaneOpen = $state<boolean>(DEFAULT_RIGHT_PANE_OPEN);

  constructor() {
    const stored = readStored();
    this.model = stored.model ?? null;
    this.thinkingLevel = stored.thinkingLevel ?? DEFAULT_THINKING_LEVEL;
    this.rightPaneOpen = stored.rightPaneOpen ?? DEFAULT_RIGHT_PANE_OPEN;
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

  #persist(): void {
    const body: Stored = {
      model: this.model,
      thinkingLevel: this.thinkingLevel,
      rightPaneOpen: this.rightPaneOpen,
    };
    try {
      globalThis.localStorage?.setItem(KEY, JSON.stringify(body));
    } catch {
      /* 沒有 localStorage 就只活在這一次 */
    }
  }
}

export const settings = new SettingsStore();
