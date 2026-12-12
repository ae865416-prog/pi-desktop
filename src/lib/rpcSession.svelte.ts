import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isSessionViewed } from "$lib/active.js";
import { agentRule } from "$lib/agentRule.svelte.js";
import { ChangesStore } from "$lib/changes.svelte.js";
import { ComposerStore } from "$lib/composer.svelte.js";
import { OperationsStore } from "$lib/operations.svelte.js";
import { settings, type ModelRef } from "$lib/settings.svelte.js";
import { sound } from "$lib/sound.svelte.js";
import { DEFAULT_TIER, TIERS, rememberTier, tierFor, tierKey, type Tier } from "$lib/tiers.js";
import { cleanWorkspacePath, samePath } from "$lib/utils.js";
import { isOwnedHere } from "$lib/windows.js";

/** pi 的 RPC 記錄（docs/rpc.md）：response / session 事件 / extension_ui_request */
type RpcRecord = Record<string, unknown>;

type ContentBlock = { type?: string } & Record<string, unknown>;

export type ChatItem = {
  id: string;
  role: "user" | "assistant" | "tool" | "system";
  text: string;
  thinking: string;
  streaming: boolean;
  /** tool 專用 */
  toolName?: string;
  toolCallId?: string;
  toolState?: "running" | "done" | "error";
  /** tool 的呼叫參數（`tool_execution_start.args`），右欄要靠它找檔案路徑 */
  toolArgs?: Record<string, unknown>;
  /** tool 跑完的細節（`tool_execution_end.result.details`，edit 會帶 patch／diff） */
  toolDetails?: ToolDetails;
  /** tool 開始時間（「本輪文件」算相對時間用；舊會話重播沒有就空著） */
  startedAt?: number;
  /** tool 結束時間 */
  endedAt?: number;
  /** 送出當下先插的佔位態：pi 還沒吐任何字，畫面拿它顯示呼吸點點 */
  pending?: boolean;
  /** 佔位開始時間（算「已等 1.2s」） */
  pendingSince?: number;
  /** 樂觀插的使用者訊息：pi 的 `message_start` 回報後就地補正，不重插 */
  optimistic?: boolean;
  /** 思考從第幾毫秒開始（第一個 thinking delta） */
  thinkStartedAt?: number;
  /** 思考花多久（思考結束時結算，畫成「已思考 3.2 秒」） */
  thinkMs?: number;
  images: number;
};

/** pi `edit` 工具的 details（實測長這樣）：`{ diff, patch, firstChangedLine }` */
export type ToolDetails = {
  patch?: string;
  diff?: string;
  firstChangedLine?: number;
};

export type ContextUsage = {
  tokens: number | null;
  contextWindow: number | null;
  percent: number | null;
};

/** `get_session_stats` 的完整統計（底排那些小格子點開看的內容） */
export type SessionStats = {
  userMessages: number;
  assistantMessages: number;
  toolCalls: number;
  tokens: {
    input: number;
    output: number;
    cacheRead: number;
    cacheWrite: number;
    total: number;
  };
  cost: number | null;
};

/** 左欄會話清單的一筆（Rust `list_sessions` 直接掃 pi 的 sessions 目錄） */
export type PiSession = {
  /** `.jsonl` 完整路徑 */
  path: string;
  id: string;
  title: string;
  updated_ms: number;
  size: number;
  cwd: string;
};

export type RpcStartInfo = {
  sessionId: string;
  pid: number;
  bin: string;
  cwd: string;
  tier: Tier;
};

/** 權限四段（ADR-0003）；真實住在 `tiers.ts`，這裡只是讓舊的 import 不用改 */
export type { Tier } from "$lib/tiers.js";

/** 模型資訊，取 `get_available_models`／`get_state` 回傳的 model 物件。 */
export type ModelInfo = {
  id: string;
  name: string;
  provider: string;
  reasoning: boolean;
  contextWindow: number;
  /** pi 的思考級距對照表；值為 `null` 代表該級別不支援（也決定下拉要顯示哪些） */
  thinkingLevelMap?: Record<string, string | null>;
};

function toModelInfo(raw: unknown): ModelInfo | null {
  const model = (raw ?? {}) as Record<string, unknown>;
  const id = typeof model.id === "string" ? model.id : null;
  const provider = typeof model.provider === "string" ? model.provider : null;
  if (!id || !provider) return null;
  return {
    id,
    name: typeof model.name === "string" && model.name ? model.name : id,
    provider,
    reasoning: model.reasoning === true,
    contextWindow: typeof model.contextWindow === "number" ? model.contextWindow : 0,
    thinkingLevelMap: toLevelMap(model.thinkingLevelMap),
  };
}

function toLevelMap(raw: unknown): Record<string, string | null> | undefined {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return undefined;
  const map: Record<string, string | null> = {};
  for (const [level, value] of Object.entries(raw as Record<string, unknown>)) {
    if (value === null) map[level] = null;
    else if (typeof value === "string") map[level] = value;
  }
  return map;
}

/** pi-ai 的完整級距順序（`dist/models.js` 的 `EXTENDED_THINKING_LEVELS`） */
const THINKING_LEVEL_ORDER = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

/**
 * pi 啟動／掃描時噴到 stderr 的無害噪音（左欄不顯示，不然永遠卡在那）。
 * 「no models match …」每個 provider 掃不到模型就一次，屬正常。
 */
const STDERR_NOISE = [/no models match/i, /No models found/i, /^\s*$/];

/**
 * 完全比照 pi-ai `getSupportedThinkingLevels(model)` 的規則算可用級距：
 * 沒有 reasoning → 只有 `off`；map 裡寫 `null` 的級別隱藏；`xhigh`／`max` 要 map 給字串才出現。
 * 自己算的好處是換模型的一瞬間就是對的，不用多來回一趟 RPC。
 */
function supportedThinkingLevels(model: ModelInfo | null): string[] {
  if (!model) return [];
  if (!model.reasoning) return ["off"];
  const map = model.thinkingLevelMap ?? {};
  return THINKING_LEVEL_ORDER.filter((level) => {
    const mapped = map[level];
    if (mapped === null) return false;
    if (level === "xhigh" || level === "max") return mapped !== undefined;
    return true;
  });
}

/** `get_commands` 回來的斜線指令（extension／prompt template／skill） */
export type SlashCommand = {
  name: string;
  description?: string;
  source: "extension" | "prompt" | "skill" | string;
};

/** pi 來的 extension_ui_request，要等使用者回答 */
export type PendingUi = {
  id: string;
  method: "select" | "confirm" | "input" | "editor";
  title: string;
  message?: string;
  options?: string[];
  placeholder?: string;
  timeout?: number;
};

function toRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  return value as Record<string, unknown>;
}

function toToolDetails(raw: Record<string, unknown>): ToolDetails {
  const details: ToolDetails = {};
  if (typeof raw.patch === "string") details.patch = raw.patch;
  if (typeof raw.diff === "string") details.diff = raw.diff;
  if (typeof raw.firstChangedLine === "number") details.firstChangedLine = raw.firstChangedLine;
  return details;
}

function blocksToText(content: unknown): { text: string; thinking: string; images: number } {
  if (typeof content === "string") {
    return { text: content, thinking: "", images: 0 };
  }
  if (!Array.isArray(content)) {
    return { text: "", thinking: "", images: 0 };
  }
  let text = "";
  let thinking = "";
  let images = 0;
  for (const raw of content as ContentBlock[]) {
    switch (raw?.type) {
      case "text":
        if (typeof raw.text === "string") text += raw.text;
        break;
      case "thinking":
        if (typeof raw.thinking === "string") thinking += raw.thinking;
        break;
      case "image":
        images += 1;
        break;
      default:
        break;
    }
  }
  return { text, thinking, images };
}

export class RpcStore {
  /** 這顆會話在 pool 裡的 key（Rust 端用同一個字串） */
  readonly key: string;
  /** 使用者真的開過這顆會話（還沒開的空殼不進分頁列） */
  opened = $state(false);
  /** 跑完了但使用者還沒點進去看（亮綠圈圈的來源，第 5 期） */
  unread = $state(false);
  /** 宣告要跑哪個工作區（還沒 spawn 就有值；`cwd` 是 pi 真的回報的） */
  workspace = $state<string | null>(null);
  /** 這個會話自己的操作紀錄（右側「變更」清單的資料源） */
  readonly operations: OperationsStore;
  /** 這個會話自己的變更檢視器（看哪個檔／diff 或純內容） */
  readonly changes: ChangesStore;
  /** 這個會話自己的輸入框草稿與待發送圖片 */
  readonly composer = new ComposerStore();

  constructor(key: string, workspace?: string | null) {
    this.key = key;
    this.workspace = workspace ? (cleanWorkspacePath(workspace) ?? workspace) : null;
    this.operations = new OperationsStore(this);
    this.changes = new ChangesStore(this);
  }

  running = $state(false);
  pid = $state<number | null>(null);
  bin = $state<string | null>(null);
  cwd = $state<string | null>(null);
  sessionId = $state<string | null>(null);
  model = $state<string | null>(null);
  modelId = $state<string | null>(null);
  modelProvider = $state<string | null>(null);
  models = $state<ModelInfo[]>([]);
  /** 模型清單是否抓過了（還沒跑 pi 時靠 models::probe_models 先抓） */
  modelsLoading = $state(false);
  thinkingLevel = $state<string | null>(null);
  thinkingLevels = $state<string[]>([]);
  /** 斜線指令（`get_commands`：extension／prompt template／skill） */
  commands = $state<SlashCommand[]>([]);
  streaming = $state(false);
  items = $state<ChatItem[]>([]);
  contextUsage = $state<ContextUsage | null>(null);
  /** 系統提示詞的 token 估算：拿 `get_messages` 裡 role=system 的原文（在 `sections`）算 */
  systemPromptTokens = $state<number | null>(null);
  /** 工具定義（schema）的 token 估算：同一則 system 訊息的 `toolsAdded` */
  toolDefinitionTokens = $state<number | null>(null);
  /** token 明細／工具次數／成本（`get_session_stats`） */
  stats = $state<SessionStats | null>(null);
  /** 這一輪的輸出速度（tok/s）；後端有自報就用它的，結束後用真實 token 定住 */
  runFirstTokenAt = $state<number | null>(null);
  /** 這一輪生成結束的時間（有值就代表速度不再跳了） */
  runEndedAt = $state<number | null>(null);
  /** 串流中累積的中文／全形字元數（估算 token 用） */
  runCjkChars = $state(0);
  /** 串流中累積的其他字元數（英文、程式碼；估算 token 用） */
  runOtherChars = $state(0);
  /** 這一輪 pi 回報的真實輸出 token（null = 還沒拿到，先用字元估算） */
  runOutputTokens = $state<number | null>(null);
  /** 後端（llama.cpp）自己報的每秒預測速度，有就直接用 */
  runPredictedPerSecond = $state<number | null>(null);
  /** 生成時鐘：串流中每 200ms 走一次，速度／秒數才會跟著跳 */
  generationNow = $state(Date.now());
  /** 這次開啟 pi 之後，模型實際思考＋吐字的累計時間（ms） */
  modelMs = $state(0);
  /** 工具呼叫累計時間（ms） */
  toolMs = $state(0);
  /** 首 token 延遲取樣（ms）：送出 → 第一個 delta */
  ttftSamples = $state<number[]>([]);
  /** 這次開啟 pi 之後模型實際吐出的 token 數（算平均 TPS） */
  modelTokens = $state(0);
  /** 現在有助理訊息在跑的話，它什麼時候開始的 */
  assistantSince = $state<number | null>(null);
  /** 這個工作區的 pi 會話清單 */
  sessions = $state<PiSession[]>([]);
  sessionsLoading = $state(false);
  sessionsError = $state<string | null>(null);
  /** pi 還沒綁 cwd（還沒起來／起來失敗）→ 清單根本沒去問，別說「這個路徑沒有會話」 */
  sessionsPending = $state(false);
  /** 現在接續的是哪一個會話檔（`pi --session`） */
  sessionPath = $state<string | null>(null);
  /** 這個工作區的專案信任（ADR-0009：null = 還沒問過） */
  trust = $state<"trusted" | "untrusted" | null>(null);
  /** 信任已經問過誰家（避免「還在讀檔」就被當成「沒問過」而彈窗） */
  trustCheckedFor = $state<string | null>(null);
  /** pi 自己回報的會話檔路徑（`get_state.sessionFile`）：`/reload` 要靠它接續 */
  sessionFile = $state<string | null>(null);
  /** 這顆會話的標題（分頁列用）：接續舊會話就沿用它的 title，新會話拿第一句訊息 */
  sessionTitle = $state<string | null>(null);
  /** 第幾輪（使用者送出第幾次） */
  turn = $state(0);
  /** 這一輪的第幾個動作（助理訊息 + 工具呼叫） */
  step = $state(0);
  /** 這一輪什麼時候開始（ms）；null = 沒在跑 */
  runStartedAt = $state<number | null>(null);
  /** 上一輪實際耗時（ms） */
  lastRunMs = $state<number | null>(null);
  error = $state<string | null>(null);
  stderr = $state<string[]>([]);
  /** 最後一次真的 stderr 的時間（ms）：左欄據此 3 秒後自動收掉 */
  stderrAt = $state(0);
  statusText = $state<string | null>(null);
  /** 目前這一段：開場先讀「這個會話上次選的」，沒記錄就 `DEFAULT_TIER`（完全權限） */
  tier = $state<Tier>(tierFor(null));
  pending = $state<PendingUi | null>(null);

  #unlisten: UnlistenFn[] = [];
  /** 這一輪剛開始時累積的 output token（算速度用） */
  #outputAtRunStart = 0;
  /** 首 token 抓過了沒（每則助理訊息只取一次樣） */
  #ttftCaptured = false;
  /** 還在跑的工具：callId → 開始時間（`toolMsLive` 要算「已經跑多久」） */
  #toolStartedAt = new Map<string, number>();
  #seq = 0;
  #requestSeq = 0;
  /** 這一趟只是在補抓系統提示詞，不要拿 get_messages 覆蓋畫面 */
  #systemOnlyFetch = false;
  /** 補抓過了沒（抓不到就算了，不要每個 agent_settled 都噴一次大白歷史） */
  #systemFetchTried = false;
  /** 這次會話已經套過思考強度／模型偏好了嗎 */
  #thinkingApplied = false;
  #modelApplied = false;
  /** 串流中定期問一次上下文用量（只在 agent 跑的時候開） */
  #usageTimer: ReturnType<typeof setInterval> | null = null;
  /** 生成時鐘（200ms）；串流結束就關掉，別讓它一直跑 */
  #generationTimer: ReturnType<typeof setInterval> | null = null;

  /**
   * 這一輪生成花幾秒：**從第一個 token 抵達起算**，不含模型預填充／TTFT。
   * 起點之前那段是「等首字」，算進速度只會讓數字虛高。
   */
  get generationSeconds(): number {
    if (this.runFirstTokenAt === null) return 0;
    // 讀 generationNow 是為了讓 Svelte 每次脈街都重算，真正用哪個時間點取較新的
    const end = this.runEndedAt ?? Math.max(this.generationNow, Date.now());
    return Math.max((end - this.runFirstTokenAt) / 1000, 0.1);
  }

  /** 串流中的字元估算：中文全形約 1.8 字/token，其他約 4 字/token */
  get runEstimatedTokens(): number {
    return this.runCjkChars / 1.8 + this.runOtherChars / 4;
  }

  /** 這一輪吐了多少 token：拿到 pi 的真實值就用真的，還沒拿到就先估算 */
  get runOutputCount(): number {
    return this.runOutputTokens ?? this.runEstimatedTokens;
  }

  /**
   * 這一輪的輸出速度（tok/s）。優先序：
   * 1. 後端自報 `timings.predicted_per_second`（llama.cpp 原生欄位）
   * 2. pi 回報的真實 `usage.output` ÷ 生成秒數（收到 `message_end`／統計後才定住）
   * 3. 串流中字元估算 ÷ 生成秒數（0.2 秒跟一次）
   */
  get tokensPerSecond(): number | null {
    if (this.runPredictedPerSecond !== null) return this.runPredictedPerSecond;
    if (this.runFirstTokenAt === null) return null;
    const tokens = this.runOutputCount;
    if (!(tokens > 0)) return null;
    return tokens / this.generationSeconds;
  }

  /** 目前模型在清單裡的那筆（拿 thinkingLevelMap 用） */
  get currentModelInfo(): ModelInfo | null {
    if (!this.modelId) return null;
    return (
      this.models.find(
        (model) => model.id === this.modelId && model.provider === (this.modelProvider ?? model.provider),
      ) ?? null
    );
  }

  /**
   * 下拉要顯示的思考級距：優先用「目前模型」自己算（含 `off` 與 `xhigh`／`max` 的規則），
   * 算不出來（例如模型還沒對上清單）才退回 pi 回報的清單。
   */
  get availableThinkingLevels(): string[] {
    const computed = supportedThinkingLevels(this.currentModelInfo);
    if (computed.length) return computed;
    return this.thinkingLevels.length ? this.thinkingLevels : ["off", "low", "medium", "high"];
  }

  /** 粗估 token 數：CJK 一字符約 1.6 字/token、英數約 3.8 字/token（分段估算用） */
  #estimateTokens(text: string): number {
    if (!text) return 0;
    let cjk = 0;
    let other = 0;
    for (const ch of text) {
      if (/[\u3000-\u303f\u3400-\u9fff\uf900-\ufaff\uff00-\uff60]/.test(ch)) cjk += 1;
      else other += 1;
    }
    return Math.round(cjk / 1.6 + other / 3.8);
  }

/** 快取命中率：cacheRead 佔（input + cacheRead）的比例，對應參考畫面的「快取命中」 */
  get cacheHitPercent(): number | null {
    const tokens = this.stats?.tokens;
    if (!tokens) return null;
    const total = tokens.input + tokens.cacheRead;
    if (total <= 0) return null;
    return (tokens.cacheRead / total) * 100;
  }

  /** 模型用時（含正在跑的那一則） */
  get modelMsLive(): number {
    const running = this.assistantSince !== null ? Date.now() - this.assistantSince : 0;
    return this.modelMs + running;
  }

  /** 工具用時（含還在跑的） */
  get toolMsLive(): number {
    let running = 0;
    for (const startedAt of this.#toolStartedAt.values()) running += Date.now() - startedAt;
    return this.toolMs + running;
  }

  /** 首 token 平均延遲（ms）；沒取過樣就是 null */
  get ttftAvgMs(): number | null {
    const samples = this.ttftSamples;
    if (!samples.length) return null;
    return samples.reduce((sum, value) => sum + value, 0) / samples.length;
  }

  /** 平均輸出速度：模型實際吐出的 token ÷ 模型實際跑的秒數 */
  get avgTps(): number | null {
    const seconds = this.modelMsLive / 1000;
    if (seconds <= 0 || this.modelTokens <= 0) return null;
    return this.modelTokens / seconds;
  }

  /**
   * 上下文分段：**只有總量是 pi 精報的**。
   * 系統提示詞與工具定義拿 `get_messages` 那則 system 訊息的原文估算（pi 不給 token 數），剩下的都算對話。
   * 以前是拿畫面字數去推對話、再把總量扣出「系統提示詞」—— 畫面字數（含思考鏈、完整工具輸出）比真實上下文大一個量級，
   * 扣下來永遠變 0。不要再走那條路。
   * 還沒讀到 system（新會話、還沒跑過）就該格回 null，讓 UI 顯示「—」而不是編一個 0。
   */
  get contextBreakdown(): {
    conversation: number;
    system: number | null;
    tools: number | null;
    total: number;
  } | null {
    const total = this.contextUsage?.tokens ?? null;
    if (!total || total <= 0) return null;
    const system = this.systemPromptTokens;
    const tools = this.toolDefinitionTokens;
    const fixed = Math.min((system ?? 0) + (tools ?? 0), total);
    return { conversation: Math.max(total - fixed, 0), system, tools, total };
  }

  /**
   * 綁定工作區並開一個新的 pi 會話（會先收掉舊的）。`session` 給路徑就是接續舊會話。
   *
   * `tier` 不給就自己決定：接舊會話沿用該會話記住的選擇，開新會話用 `DEFAULT_TIER`
   * （完全權限）。這裡一定要明確定決定，不能頼給 `$state` 預設值 —— `rpc_open_session`
   * 拿什麼就寫什麼進 gate 檔，頼預設值等於每次 reload 都蓋掉使用者選的。
   */
  /**
   * 接管一顆**已經在跑**的 pi（分頁外移到獨立視窗時用）。
   *
   * 關鍵：**不要**呼叫 `rpc_open_session` —— 那個命令同名會先殺舊進程再開新的
   * （見 `docs/plan-detached-windows.md` 踩坑 10），外移會變成「換一顆新的 pi」。
   * 這裡只訂閱事件、把狀態／歷史／模型／指令補回來。
   *
   * 回傳 `false`＝池裡沒有這顆（例如 app 重開過），呼叫端自己決定要不要重開。
   */
  async attachRunning(): Promise<boolean> {
    const pool = await invoke<
      { sessionId: string; pid: number; workspace: string; tier: string; alive: boolean }[]
    >("rpc_pool_status").catch(() => []);
    const entry = pool.find((item) => item.sessionId === this.key && item.alive);
    if (!entry) return false;

    this.workspace = cleanWorkspacePath(entry.workspace) ?? entry.workspace;
    this.cwd = this.workspace;
    this.pid = entry.pid;
    // 後端回的是字串（Tier::as_str），這裡收一次免得把垃圾値塞進 store
    this.tier = TIERS.includes(entry.tier as Tier) ? (entry.tier as Tier) : DEFAULT_TIER;
    this.running = true;
    this.opened = true;
    this.error = null;

    // 先掛 listener 再補狀態，否則這之間的事件會漏掉
    await this.#unlistenAll();
    await this.#listen();
    try {
      await this.request("get_state");
      await this.request("get_messages");
      await this.request("get_available_models");
      await this.request("get_available_thinking_levels");
      await this.request("get_commands");
      void this.request("get_session_stats").catch(() => {});
      void this.loadTrust().catch(() => {});
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    }
    return true;
  }

  /**
   * 外移（或主視窗 reload）期間漏掉的記錄補回來。
   *
   * 接手渲染權時呼叫：`get_messages` 會把歷史重建一次，`get_state` 補狀態列。
   * 不動進程、不重開。
   */
  async resync(): Promise<void> {
    if (!this.running) return;
    await this.request("get_state").catch(() => {});
    await this.request("get_messages").catch(() => {});
  }

  async start(
    cwd: string,
    tier?: Tier,
    session?: string,
    opts?: { askRule?: boolean },
  ): Promise<void> {
    // 進來先收乾淨：pi 自己建的 session 資料夾用的是 `D:\\a\\b` 這種單分隔符寫法，
    // 帶 `D:\\\\a\\\\b` 去問清單就永遠是空的（症狀：畫面說「這個路徑還沒有 pi 會話」）。
    const workspace = cleanWorkspacePath(cwd) || cwd;
    // 接舊會話：key 一定要跟 `rememberTier` 同一套（`tierKey`），不然記住的永遠對不上
    const sessionKey = session ? tierKey(session, workspace) : null;
    const wanted = tier ?? (sessionKey ? tierFor(sessionKey) : DEFAULT_TIER);
    // 「規則」面板：只有**新會話**才問（接續舊會話沿用當時的選擇，不要再問一次）。
    // `askRule:false` 給「不是使用者主動開新會話」的內部重啟用，例如刪除前先斷開那顆。
    // 放在 stop 之前：使用者按 Esc 只是用預設 AGENTS.md，不是取消開會話。
    const rulePick =
      (opts?.askRule ?? true) && !session ? await agentRule.askForNewSession() : null;
    await this.stop();
    this.#reset();
    // 先掛 listener 再啟動，否則會漏掉開頭的事件
    await this.#listen();
    try {
      const info = await invoke<RpcStartInfo>("rpc_open_session", {
        sessionId: this.key,
        cwd: workspace,
        tier: wanted,
        session: session ?? null,
        rulePick,
      });
      this.running = true;
      // 這顆會話從「空殼」變成「開著的」→ 分頁列才会開始畫它（第 4 期）
      this.opened = true;
      this.pid = info.pid;
      this.bin = info.bin;
      this.workspace = workspace;
      // Rust 只是把給它的字串原樣回傳，這裡再收一次：
      // `this.cwd` 後面所有 `list_sessions`／`delete_session` 都拿它當 key
      this.cwd = cleanWorkspacePath(info.cwd) || info.cwd;
      this.tier = info.tier;
      this.sessionPath = session ?? null;
      // 接續舊會話：先拿清單裡的 title（分頁列要顯示的是「會話標題」不是路徑）
      if (session) {
        const known = this.sessions.find((entry) => samePath(entry.path, session));
        if (known?.title) this.sessionTitle = known.title;
      }
      await this.request("get_state");
      // 這時 sessionFile 才真的有了：把實際套用的那一段記在「這個會話」名下
      const appliedKey = tierKey(this.sessionFile ?? this.sessionPath, this.cwd);
      rememberTier(appliedKey, info.tier);
      // 傳進來的路徑寫法可能跟 pi 回報的不一樣，兩把 key 都寫，下次才接得回來
      if (sessionKey && sessionKey !== appliedKey) rememberTier(sessionKey, info.tier);
      // 接續舊會話時 pi 不會重播歷史，要自己把訊息抓回來
      await this.request("get_messages");
      await this.request("get_available_models");
      await this.request("get_available_thinking_levels");
      await this.request("get_commands");
      void this.request("get_session_stats").catch(() => {});
      void this.loadTrust().catch(() => {});
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
      this.running = false;
      await this.#unlistenAll();
      throw e;
    }
  }

  /** 讀這個工作區的 pi 會話清單（Rust 直接掃 `~/.pi/agent/sessions/--<路徑>--`） */
  async loadSessions(): Promise<void> {
    const cwd = cleanWorkspacePath(this.cwd ?? settings.workspace ?? "");
    if (!cwd) {
      // 沒工作區是真的沒得問；有工作區但 cwd 是 null = pi 還沒起來，不能把清單清空，
      // 不然畫面會跳出「這個路徑還沒有 pi 會話」這種誤導人的結論（按重新整理也一樣）。
      this.sessionsPending = true;
      this.sessionsError = null;
      this.sessionsLoading = false;
      return;
    }
    this.sessionsPending = false;
    this.sessionsLoading = true;
    try {
      this.sessions = await invoke<PiSession[]>("list_sessions", { workspace: cwd, limit: 200 });
      this.sessionsError = null;
      // 清單一更新就把 pi 自己的標題同步回來（跑完一輪 pi 會生／改 title）
      this.#syncTitleFromList();
    } catch (e) {
      this.sessionsError = e instanceof Error ? e.message : String(e);
    } finally {
      this.sessionsLoading = false;
    }
  }

  /** 重新整理：pi 還沒綁工作區就先把 pi 叫起來，再問清單 */
  async refreshSessions(): Promise<void> {
    if (!this.cwd) {
      const cwd = settings.workspace;
      if (!cwd) {
        await this.loadSessions();
        return;
      }
      await this.start(cwd, undefined, undefined, { askRule: false }).catch(() => {});
      await this.loadSessions();
      return;
    }
    await this.loadSessions();
  }

  /**
   * 讀這個資料夾的專案信任（ADR-0009 決策三）。
   *
   * 答案存 GUI 自己的 `state.json`，`~/.pi/agent/trust.json` 一個 byte 都不碰；
   * 真正影響 pi 的是 spawn 時帶的 `-a`／`-na`（Rust `rpc_start` 自己讀）。
   */
  async loadTrust(workspace?: string): Promise<void> {
    const cwd = workspace ?? this.cwd ?? settings.workspace;
    if (!cwd) {
      this.trust = null;
      this.trustCheckedFor = null;
      return;
    }
    const answer = await invoke<"trusted" | "untrusted" | null>("workspace_trust", {
      workspace: cwd,
    });
    this.trust = answer;
    this.trustCheckedFor = cwd;
  }

  /**
   * 記下信任答案；`null` 就是忘記（下次開資料夾會再問一次）。
   *
   * `-a`／`-na` 是命令列參數，所以已經在跑的 pi 要重開才會生效。
   */
  async setTrust(trusted: boolean | null, workspace?: string): Promise<void> {
    const cwd = workspace ?? this.cwd ?? settings.workspace;
    if (!cwd) return;
    const answer = await invoke<"trusted" | "untrusted" | null>("set_workspace_trust", {
      workspace: cwd,
      trust: trusted,
    });
    this.trust = answer;
    this.trustCheckedFor = cwd;
    // 只有「正在跑的就是這個資料夾」才重開；不然等下一次 start（那時 Rust 自己會讀答案）
    if (this.running && this.cwd === cwd) {
      const keep = this.sessionFile ?? this.sessionPath ?? undefined;
      // 信任設定變更後的重開：不是「開新會話」，不要彈規則選單
      await this.start(cwd, undefined, keep, { askRule: false });
    }
  }

  /**
   * 接續某個會話檔：重跑**這一顆** pi 並帶 `--session <path>`。
   *
   * 想「多估一個分頁」用 `sessions.openSessionIn()`（點左側會話列就是那個）。
   */
  async openSession(path: string): Promise<void> {
    const cwd = this.cwd ?? settings.workspace;
    if (!cwd) return;
    await this.start(cwd, undefined, path);
    await this.loadSessions();
  }

  /**
   * 把 pi 自己生/改過的標題同步回來（分頁標題會跟著跑完一輪而變）。
   *
   * pi 的 title 存在 jsonl 的頭幾行，只有 `list_sessions` 看得到；這裡只在「找得到
   * 同一顆會話檔」時才覆寫，不要把使用者的分頁標題亂改。
   */
  #syncTitleFromList(): void {
    const file = this.sessionFile ?? this.sessionPath;
    if (!file) return;
    const hit = this.sessions.find((entry) => samePath(entry.path, file));
    if (hit?.title && hit.title !== this.sessionTitle) this.sessionTitle = hit.title;
  }

  /**
   * 改會話標題。
   *
   * 正在跑的那個會話走 RPC `set_session_name`（pi 自己接 entry，不會跟我搶 append）；
   * 其他會話叫 Rust 往檔尾補一筆 `session_info`。
   */
  async renameSession(session: PiSession, name: string): Promise<void> {
    const title = name.trim();
    if (!title) return;
    const cwd = this.cwd ?? settings.workspace;
    const active = this.sessionFile === session.path || this.sessionPath === session.path;
    if (active && this.running) {
      await this.nameSession(title);
    } else {
      if (!cwd) return;
      await invoke("rename_session", { workspace: cwd, path: session.path, name: title });
    }
    await this.loadSessions();
  }

  /**
   * 刪會話：pi 檔案丟資源回收桶（`.jsonl` + 側車）。
   *
   * 刪的是 active 會話時先開一個新的（`start` 會收掉舊進程），不然 pi 手上還握著已刪的路徑。
   * `start` 失敗（工作區剛好搬走、pi 起不來）**不能讓整個刪除流程死掉**：
   * 以前它一 throw 就跳過 `loadSessions()`，畫面會變成一顆會話都不剩 —— 看起來像清單被拔光。
   */
  async deleteSession(session: PiSession): Promise<void> {
    const cwd = this.cwd ?? settings.workspace;
    if (!cwd) return;
    const active = this.sessionFile === session.path || this.sessionPath === session.path;
    if (active && this.running) {
      // 只是「把正在接的那顆放掉」，不是使用者要開新會話 → 不要彈規則選單
      await this.start(cwd, undefined, undefined, { askRule: false }).catch(async () => {
        // 起不來就至少把舊進程收掉，不然 pi 還握著要刪的檔
        await this.stop().catch(() => {});
      });
    } else if (active) {
      this.sessionPath = null;
      this.sessionFile = null;
    }
    try {
      await invoke("delete_session", { workspace: cwd, path: session.path });
    } finally {
      // 成不成都要重掃：失敗時清單也要回到真相，不能留在空白畫面
      await this.loadSessions();
    }
  }

  /**
   * 一次刪很多會話（清單多選）。
   *
   * 抽到這裡而不是在元件裡迴圈，是因為「正在接的那個」要先放掉（而且只放一次），
   * 然後只重掃一遍清單。回傳實際刪掉幾筆、失敗的錯誤訊息列表。
   */
  async deleteSessions(targets: PiSession[]): Promise<{ deleted: number; errors: string[] }> {
    const cwd = this.cwd ?? settings.workspace;
    if (!cwd || targets.length === 0) return { deleted: 0, errors: [] };
    const isActive = (session: PiSession): boolean =>
      this.sessionFile === session.path || this.sessionPath === session.path;
    if (targets.some(isActive)) {
      // 同上：刪除流程的重開不該問規則；起不來也要把舊進程收掉再繼續刪
      if (this.running) {
        await this.start(cwd, undefined, undefined, { askRule: false }).catch(async () => {
          await this.stop().catch(() => {});
        });
      } else {
        this.sessionPath = null;
        this.sessionFile = null;
      }
    }
    let deleted = 0;
    const errors: string[] = [];
    for (const session of targets) {
      try {
        await invoke("delete_session", { workspace: cwd, path: session.path });
        deleted += 1;
      } catch (e) {
        errors.push(`${session.title || session.id.slice(0, 8)}：${e instanceof Error ? e.message : String(e)}`);
      }
    }
    // 不管砍幾顆成功都要重掃，清單不能停在舊資料（或空白）
    await this.loadSessions();
    return { deleted, errors };
  }

  /**
   * `/reload`：重開 pi 子進程並接續同一個會話檔。
   *
   * pi 的 `/reload` 是 TUI 專屬號令，RPC 沒有對應入口；重開子進程會重新掃
   * extension／skill／prompt template／設定，效果一樣而且歷史不會丢。
   */
  async reloadRuntime(): Promise<void> {
    const cwd = this.cwd ?? settings.workspace;
    if (!cwd) return;
    const keep = this.sessionFile ?? this.sessionPath ?? undefined;
    // reload 要把「現在這一段」帶回去，沒 session 檔（剛開還沒跑過）就靠這顆
    // 但「重載擴展／設定」不是開新會話 → 不要問規則
    await this.start(cwd, this.tier, keep, { askRule: false });
  }

  /** 換權限（不重啟 pi：extension 每次 tool_call 都重讀 gate.json）。 */
  /**
   * 換權限。
   *
   * 一般情況只寫這顆會話的 gate 檔（extension 每次 tool_call 都重讀，不用重啟）。
   * 但 `readonly` 會影響**工具宣告**：spawn 時得帶 `--tools read` 才算真的收掉，
   * 所以進出 readonly 要重啟一次（ADR-0003 寫的就是重啟那條路）。
   * 正在串流中就先不重啟（不要打斷使用者），標在狀態列提醒下次生效。
   */
  async setTier(tier: Tier): Promise<void> {
    const previous = this.tier;
    this.tier = tier;
    try {
      await invoke("rpc_set_tier", { sessionId: this.key, tier });
      rememberTier(tierKey(this.sessionFile ?? this.sessionPath, this.cwd), tier);
    } catch (e) {
      this.tier = previous;
      this.error = e instanceof Error ? e.message : String(e);
      return;
    }
    // 工具宣告只在 spawn 那一刻決定：進出唯讀要重啟才真的生效
    const toolsChanged = (previous === "readonly") !== (tier === "readonly");
    if (!this.running || !toolsChanged) return;
    if (this.streaming) {
      this.statusText = "權限已切換；唯讀的工具宣告要重啟 pi 才生效（跑完再切一次）";
      return;
    }
    const cwd = this.cwd ?? this.workspace ?? settings.workspace;
    if (!cwd) return;
    try {
      await this.start(cwd, tier, this.sessionFile ?? this.sessionPath ?? undefined, {
        askRule: false,
      });
    } catch {
      /* start 失敗時 error 已經有訊息 */
    }
  }

  /** 換模型（思考等級可能跟著被 pi 調整，所以順便重抓一次）。 */
  async setModel(provider: string, id: string): Promise<void> {
    settings.setModel({ provider, id });
    if (!this.running) {
      // 還沒跑 pi：先記下來，順便問新模型的思考等級（開會話時 #applyModel 會套回去）
      void this.loadModels({ provider, id });
      return;
    }
    if (this.modelId === id && this.modelProvider === provider) return;
    this.error = null;
    try {
      await this.request("set_model", { provider, modelId: id });
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  /**
   * 還沒開會話時先抓模型清單（Rust `probe_models`：短命命一個 `pi --mode rpc --no-session -ne`）。
   * 這樣「綁工作區前先選模型」也點得動，選完就存進 settings，開會話自動套。
   */
  async loadModels(want: ModelRef | null = settings.model): Promise<void> {
    if (this.modelsLoading) return;
    this.modelsLoading = true;
    try {
      const probe = await invoke<{
        models: unknown[];
        thinkingLevels: string[];
        current?: unknown;
        thinkingLevel?: string | null;
      }>("probe_models", {
        wantProvider: want?.provider ?? null,
        wantModel: want?.id ?? null,
      });
      const models = probe.models
        .map(toModelInfo)
        .filter((model): model is ModelInfo => model !== null);
      if (models.length) this.models = models;
      if (probe.thinkingLevels.length) this.thinkingLevels = probe.thinkingLevels;
      if (!this.running) {
        // 還沒跑 pi：用探測回來的那顆模型填顯示名稱
        this.#applyModel(probe.current);
        if (typeof probe.thinkingLevel === "string") this.thinkingLevel = probe.thinkingLevel;
      }
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.modelsLoading = false;
    }
  }

  /** 換思考強度（下一則訊息生效）。 */  async setThinkingLevel(level: string): Promise<void> {
    settings.setThinkingLevel(level);
    if (!this.running) return;
    if (this.thinkingLevel === level) return;
    const previous = this.thinkingLevel;
    this.thinkingLevel = level;
    this.error = null;
    try {
      await this.request("set_thinking_level", { level });
    } catch (e) {
      this.thinkingLevel = previous;
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  /** 回覆 extension_ui_request（select／input 用 value，confirm 用 confirmed，null 就是取消）。 */
  async answer(value: string | null): Promise<void> {
    const pending = this.pending;
    if (!pending) return;
    this.pending = null;
    const payload: Record<string, unknown> = { type: "extension_ui_response", id: pending.id };
    if (pending.method === "confirm") {
      payload.confirmed = value !== null && value !== "否";
    } else {
      payload.value = value;
    }
    await invoke("rpc_send", {
      sessionId: this.key,
      line: JSON.stringify(payload),
    });
  }

  /** 串流中每 1.2 秒抓一次用量，讓上下文統計是「實時」而不是整輪跑完才跳一次 */
  #startUsageTicker(): void {
    if (this.#usageTimer !== null) return;
    this.#usageTimer = setInterval(() => {
      if (!this.running) {
        this.#stopUsageTicker();
        return;
      }
      void this.request("get_session_stats").catch(() => {});
    }, 1200);
  }

  #stopUsageTicker(): void {
    if (this.#usageTimer !== null) {
      clearInterval(this.#usageTimer);
      this.#usageTimer = null;
    }
  }

  async stop(): Promise<void> {
    this.#stopUsageTicker();
    try {
      // 只收掉這一顆：多工作區並行時，別顆的 pi 不能因為我重開就跟著死
      if (this.running) await invoke("rpc_close_session", { sessionId: this.key });
    } catch {
      /* 已死就不吵 */
    }
    this.running = false;
    this.streaming = false;
    this.pid = null;
    await this.#unlistenAll();
  }

  /** 送一行命令（自動補 id）。 */
  async request(type: string, payload: Record<string, unknown> = {}): Promise<void> {
    const id = `ui-${++this.#requestSeq}`;
    await invoke("rpc_send", {
      sessionId: this.key,
      line: JSON.stringify({ id, type, ...payload }),
    });
  }

  /** 送一則使用者訊息。 */
  async send(message: string): Promise<void> {
    const text = message.trim();
    if (!text) return;
    if (!this.running) {
      this.error = "pi 還沒有在跑，先綁定工作區";
      return;
    }
    this.error = null;
    // 樂觀 UI：按下去就先把「你的訊息＋思考中佔位」貼到畫面，不然等 pi 第一個 token 會有空窗
    this.streaming = true;
    if (this.runStartedAt === null) this.runStartedAt = Date.now();
    // 輸出 token 的基準也要在這裡先抓一次：agent_start 不一定抓得到（見下面那段註解）
    this.#outputAtRunStart = this.stats?.tokens.output ?? 0;
    // 模型計時從「使用者按送出」開始算，TTFT 才是使用者真正感受到的那段延遲
    this.assistantSince = Date.now();
    this.#ttftCaptured = false;
    this.#pushUser(text, 0, true);
    const placeholder = this.#startAssistant(true);
    try {
      await this.request("prompt", { message: text, streamingBehavior: "followUp" });
    } catch (e) {
      this.streaming = false;
      this.runStartedAt = null;
      // 這則佔位還沒接到任何回覆 → 收回，不要留一顆永遠轉圈的泡泡
      this.#dropPlaceholder(placeholder);
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  /** 收掉指定的佔位氣泡（送不出去時用；已經有內容的就留著） */
  #dropPlaceholder(index: number): void {
    const item = this.items[index];
    if (!item || !item.pending) return;
    this.items = [...this.items.slice(0, index), ...this.items.slice(index + 1)];
  }

  /** 一輪結束（或中止）：所有佔位／思考中的旗子都收一收 */
  /**
   * 一輪跑完（`agent_settled`）：不是使用者正在看的那顆，才記成「完成未讀」＋響提示音。
   *
   * 正在看的那顆不響也不亮綠：使用者就看著它收尾，不需要再被通知一次。
   */
  #markRunFinished(): void {
    // pi 跑完才寫 title：順手把清單拉一次，分頁標題就跟著變（不 await，不塞住事件流）
    void this.loadSessions().catch(() => {});
    if (isSessionViewed(this.key)) return;
    this.unread = true;
    void sound.playDone();
  }

  #settleItems(): void {
    this.#closeAssistantTimer();
    // 中止時工具不會回 `tool_execution_end`，把還在跑的秒數吃掉
    for (const [key, startedAt] of this.#toolStartedAt) {
      this.toolMs += Date.now() - startedAt;
      this.#toolStartedAt.delete(key);
    }
    const now = Date.now();
    for (const item of this.items) {
      if (item.role !== "assistant") continue;
      item.pending = false;
      if (item.thinkStartedAt !== undefined && item.thinkMs === undefined) {
        item.thinkMs = Math.max(0, now - item.thinkStartedAt);
      }
    }
  }

  /** 中止目前這一轪（不是收掉 pi 進程）。 */
  async stopRun(): Promise<void> {
    if (!this.running) return;
    try {
      await this.request("abort");
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  /** 命名目前會話（會出現在 session 列表） */
  async nameSession(name: string): Promise<void> {
    if (!this.running) return;
    try {
      await this.request("set_session_name", { name });
      await this.request("get_state");
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  /** 手動壓縮上下文（`/compact [補充指示]`）。 */
  async compact(instructions?: string): Promise<void> {
    if (!this.running) return;
    this.error = null;
    this.statusText = "壓縮中…";
    try {
      await this.request("compact", instructions ? { customInstructions: instructions } : {});
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.statusText = null;
    }
  }

  /** 開新會話（`/new`）；舊的會話檔已經在磁碟上，不影響。 */
  async newSession(): Promise<void> {
    if (!this.running) return;
    this.items = [];
    this.contextUsage = null;
    this.sessionId = null;
    // 新會話＝新標題（新對話還沒內容，分頁就先用預設「新會話」）
    this.sessionTitle = null;
    this.error = null;
    // 新會話＝新統計（時間類的東西 pi 不會回報，只能自己歸零重算）
    this.modelMs = 0;
    this.toolMs = 0;
    this.ttftSamples = [];
    this.modelTokens = 0;
    this.assistantSince = null;
    this.#toolStartedAt.clear();
    try {
      await this.request("new_session");
      await this.request("get_state");
      await this.request("get_session_stats");
      await this.request("get_commands");
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  /**
   * 收到 `rpc://exit`。
   *
   * 重新啟動時 Rust 會先 kill 舊子進程，那顆的 exit 事件會晚一步才到——
   * 傻傻照單全收就會把剛接上的新進程標成「已結束」（畫面上「未連線」但其實有東西在跑）。
   * 所以先問 Rust「現在活著的還是同一顆嗎」。
   */
  async #onExit(payload: { code: number | null; pid?: number } | null): Promise<void> {
    const deadPid = payload?.pid ?? null;
    // 只問「這一顆會話」：別的 session 死掉不關我們的事
    const live = await invoke<number | null>("rpc_pid", { sessionId: this.key }).catch(() => null);
    if (live !== null && live !== deadPid) return;
    this.running = false;
    this.streaming = false;
    this.pid = null;
    this.runStartedAt = null;
    this.#stopUsageTicker();
    this.statusText = `pi 已結束（exit ${payload?.code ?? "?"}）`;
  }

  /** 只聽自己那一顆的事件：payload 帶 sessionId，別顆的直接丟掉。 */
  async #listen(): Promise<void> {
    // 一顆會話同一時間只由「一個 webview」渲染：外移之後主視窗那顆就閉嘴，
    // 反之 dock 回來就接手（見 `src/lib/windows.ts` 的 `isOwnedHere`）。
    const mine = (payload: { sessionId?: string } | null) =>
      payload?.sessionId === this.key && isOwnedHere(this.key);
    this.#unlisten.push(
      await listen<{ sessionId?: string; record: RpcRecord }>(
        "rpc://session-record",
        (event) => {
          if (!mine(event.payload)) return;
          this.#onRecord(event.payload.record);
        },
      ),
    );
    this.#unlisten.push(
      await listen<{ sessionId?: string; line: string }>("rpc://session-stderr", (event) => {
        if (!mine(event.payload)) return;
        const line = event.payload.line;
        if (STDERR_NOISE.some((pattern) => pattern.test(line))) return;
        this.stderr = [...this.stderr.slice(-49), line];
        this.stderrAt = Date.now();
      }),
    );
    this.#unlisten.push(
      await listen<{ sessionId?: string; pid?: number; code: number | null }>(
        "rpc://session-exit",
        (event) => {
          if (!mine(event.payload)) return;
          void this.#onExit(event.payload);
        },
      ),
    );
  }

  async #unlistenAll(): Promise<void> {
    for (const off of this.#unlisten) {
      try {
        off();
      } catch {
        /* ignore */
      }
    }
    this.#unlisten = [];
  }

  /** 收掉這次的模型計時（含正在跑的那一則） */
  #closeAssistantTimer(): void {
    if (this.assistantSince === null) return;
    this.modelMs += Date.now() - this.assistantSince;
    this.assistantSince = null;
  }

  /** 把這一輪的輸出計數歸零（新一輪開始、或換會話時） */
  #resetRunMeter(): void {
    this.runFirstTokenAt = null;
    this.runEndedAt = null;
    this.runCjkChars = 0;
    this.runOtherChars = 0;
    this.runOutputTokens = null;
    this.runPredictedPerSecond = null;
    this.generationNow = Date.now();
    this.#stopGenerationClock();
  }

  /** 生成時鐘：串流期間每 200ms 走一次，速度／秒數才跟得上（沒人走 Svelte 不會重算） */
  #startGenerationClock(): void {
    if (this.#generationTimer !== null) return;
    this.generationNow = Date.now();
    this.#generationTimer = setInterval(() => {
      this.generationNow = Date.now();
    }, 200);
  }

  #stopGenerationClock(): void {
    if (this.#generationTimer === null) return;
    clearInterval(this.#generationTimer);
    this.#generationTimer = null;
  }

  /** 串流片段進來：記第一個字抵達的時間（TTFT 之後才開算生成速度）＋累積字元 */
  #meterDelta(delta: string): void {
    if (this.runEndedAt !== null) {
      // 已經結算了又有字進來（重試、或工具回來後接續吐）→ 重新開算
      this.runEndedAt = null;
      this.runFirstTokenAt = null;
      this.runOutputTokens = null;
    }
    if (this.runFirstTokenAt === null) {
      this.runFirstTokenAt = Date.now();
      this.#startGenerationClock();
    }
    // 中文／全形字元大約 1.8 字一個 token，其他（英文、程式碼）大約 4 字
    const cjk = delta.match(/[\u2E80-\u9FFF\uF900-\uFAFF\uFF00-\uFFEF\u3000-\u303F]/g);
    const cjkCount = cjk ? cjk.length : 0;
    this.runCjkChars += cjkCount;
    this.runOtherChars += delta.length - cjkCount;
  }

  /** 這一輪結束：停時鐘、把真實 token 定下來（沒真實值就保留估算） */
  #settleRunMeter(): void {
    // 只認第一次結算：`agent_settled` 之後可能還有事件在排隊，重複結算會把結束時間往後推、速度被稀釋
    if (this.runFirstTokenAt !== null && this.runEndedAt === null) this.runEndedAt = Date.now();
    this.#stopGenerationClock();
  }

  #reset(): void {
    this.items = [];
    this.error = null;
    this.stderr = [];
    this.contextUsage = null;
    this.systemPromptTokens = null;
    this.toolDefinitionTokens = null;
    this.stats = null;
    this.#systemOnlyFetch = false;
    this.#systemFetchTried = false;
    this.#resetRunMeter();
    this.modelMs = 0;
    this.toolMs = 0;
    this.ttftSamples = [];
    this.modelTokens = 0;
    this.assistantSince = null;
    this.#ttftCaptured = false;
    this.#toolStartedAt.clear();
    this.trust = null;
    this.trustCheckedFor = null;
    this.#outputAtRunStart = 0;
    this.sessionId = null;
    this.model = null;
    this.modelId = null;
    this.modelProvider = null;
    this.thinkingLevel = null;
    this.thinkingLevels = [];
    this.commands = [];
    this.statusText = null;
    this.streaming = false;
    this.turn = 0;
    this.step = 0;
    this.sessionFile = null;
    this.runStartedAt = null;
    this.lastRunMs = null;
    this.#thinkingApplied = false;
    this.#modelApplied = false;
  }

  #applyModel(raw: unknown): void {
    const info = toModelInfo(raw);
    if (!info) return;
    this.model = info.name;
    this.modelId = info.id;
    this.modelProvider = info.provider;
    const index = this.models.findIndex((m) => m.provider === info.provider && m.id === info.id);
    if (index < 0) this.models = [...this.models, info];
  }

  /** 開會話時把思考強度調到偏好值（預設 low），只套一次，之後尊重使用者。 */
  #applyThinkingPreference(levels: string[]): void {
    if (this.#thinkingApplied) return;
    this.#thinkingApplied = true;
    const wanted = settings.thinkingLevel;
    if (!levels.includes(wanted) || this.thinkingLevel === wanted) return;
    void this.setThinkingLevel(wanted);
  }

  /** 把上次關程式前用的模型套回來（清單裡沒有就跳過，不要亂換）。 */
  #applyModelPreference(): void {
    if (this.#modelApplied) return;
    this.#modelApplied = true;
    const wanted = settings.model;
    if (!wanted) return;
    if (this.modelId === wanted.id && this.modelProvider === wanted.provider) return;
    const available = this.models.some((m) => m.provider === wanted.provider && m.id === wanted.id);
    if (!available) return;
    void this.setModel(wanted.provider, wanted.id);
  }

  /**
   * 用 `get_messages` 把歷史補回中間視窗。
   *
   * 接續舊會話（`pi --session`）時 pi 只把狀態讀進來，不會重播之前的事件，
   * 所以畫面會是空的 —— 這裡把歷史轉成一樣的 ChatItem（tool call 也各自變成一格）。
   */
  /** 從 `get_messages` 裡撈系統提示詞與工具定義的原文（這兩塊不在畫面上，所以另外存） */
  #loadSystemPrompt(messages: unknown): void {
    if (!Array.isArray(messages)) return;
    for (const raw of messages) {
      const msg = toRecord(raw);
      if (msg?.role !== "system") continue;
      // pi 把系統提示詞拆成 sections 存（`content` 是空字串），要拼起來才有東西估
      const sections = toRecord(msg.sections);
      const text =
        blocksToText(msg.content).text ||
        (sections
          ? Object.values(sections)
              .filter((value): value is string => typeof value === "string")
              .join("\n")
          : "");
      const system = this.#estimateTokens(text);
      if (system > 0) this.systemPromptTokens = system;
      // `toolsAdded` 是實際進 prompt 的工具 schema（含參數），拿它估工具定義那一塊
      const toolsAdded = Array.isArray(msg.toolsAdded) ? msg.toolsAdded : null;
      if (toolsAdded?.length) {
        const tools = this.#estimateTokens(JSON.stringify(toolsAdded));
        if (tools > 0) this.toolDefinitionTokens = tools;
      }
      return;
    }
  }

  #loadHistory(messages: unknown): void {
    if (!Array.isArray(messages) || messages.length === 0) return;
    const items: ChatItem[] = [];
    const toolIndex = new Map<string, number>();
    let turn = 0;
    let step = 0;
    for (const raw of messages) {
      const msg = toRecord(raw);
      if (!msg) continue;
      const role = typeof msg.role === "string" ? msg.role : "";
      const parsed = blocksToText(msg.content);
      if (role === "user") {
        turn += 1;
        step = 0;
        items.push({
          id: `m-${++this.#seq}`,
          role: "user",
          text: parsed.text,
          thinking: "",
          streaming: false,
          images: parsed.images,
        });
        continue;
      }
      if (role === "assistant") {
        step += 1;
        items.push({
          id: `m-${++this.#seq}`,
          role: "assistant",
          text: parsed.text,
          thinking: parsed.thinking,
          streaming: false,
          images: parsed.images,
        });
        // 助理訊息裡的 toolCall 區塊各自變成一格（跟即時跑的時候長一樣）
        const blocks = Array.isArray(msg.content) ? msg.content : [];
        for (const block of blocks) {
          const call = toRecord(block);
          if (call?.type !== "toolCall") continue;
          const callId = typeof call.id === "string" ? call.id : undefined;
          if (callId) toolIndex.set(callId, items.length);
          items.push({
            id: `tool-${++this.#seq}`,
            role: "tool",
            text: "",
            thinking: "",
            streaming: false,
            toolName: typeof call.name === "string" ? call.name : "tool",
            toolCallId: callId,
            toolState: "running",
            toolArgs: toRecord(call.arguments) ?? undefined,
            images: 0,
          });
        }
        continue;
      }
      if (role === "toolResult") {
        const callId = typeof msg.toolCallId === "string" ? msg.toolCallId : null;
        const index = callId ? toolIndex.get(callId) : undefined;
        if (index === undefined) continue;
        const target = items[index];
        if (!target) continue;
        target.toolState = msg.isError === true ? "error" : "done";
        if (parsed.text) target.text = parsed.text;
        const details = toRecord(msg.details);
        if (details) target.toolDetails = toToolDetails(details);
        continue;
      }
    }
    if (items.length === 0) return;
    this.items = items;
    this.turn = turn;
    this.step = step;
  }

  #pushUser(text: string, images: number, optimistic = false): void {
    // 新會話的第一句就是它的標題（分頁列用）；之後 pi 自己的 title 會從同一句生成
    if (this.sessionTitle === null) {
      const firstLine = text.split("\n").find((line) => line.trim().length > 0) ?? text;
      this.sessionTitle = firstLine.trim().slice(0, 40) || null;
    }
    // pi 回報的同一則 → 就地補正（`/指令` 展開後的文字以 pi 為準），不要長出第二顆泡泡。
    // 用最先插入的那顆（FIFO）：串流中又送一則時，pi 也是先回報先送的那則。
    if (!optimistic) {
      const same = this.items.findIndex(
        (item) => item.role === "user" && item.optimistic && item.text === text,
      );
      const target = same >= 0 ? same : this.items.findIndex((it) => it.role === "user" && it.optimistic);
      const hit = this.items[target];
      if (target >= 0 && hit?.role === "user") {
        this.items[target] = { ...hit, text, images, optimistic: false };
        return;
      }
    }
    this.turn += 1;
    this.step = 0;
    this.items = [
      ...this.items,
      {
        id: `m-${++this.#seq}`,
        role: "user",
        text,
        thinking: "",
        streaming: false,
        optimistic,
        images,
      },
    ];
  }

  #startAssistant(optimistic = false): number {
    // 已經有佔位氣泡就沿用它（`message_start` 只補掛資訊，不要再插一顆空的）
    if (!optimistic) {
      const placeholder = this.items.findIndex((item) => item.role === "assistant" && item.pending);
      if (placeholder >= 0) return placeholder;
    }
    this.step += 1;
    const index = this.items.length;
    this.items = [
      ...this.items,
      {
        id: `m-${++this.#seq}`,
        role: "assistant",
        text: "",
        thinking: "",
        streaming: true,
        pending: optimistic,
        pendingSince: optimistic ? Date.now() : undefined,
        images: 0,
      },
    ];
    return index;
  }

  #findStreamingAssistant(): number {
    // 取**最前面**還在串流的那則：pi 一次只吐一則，後面全新插的佔位不要搶走它的事件
    for (let i = 0; i < this.items.length; i++) {
      const item = this.items[i];
      if (item.role === "assistant" && item.streaming) return i;
    }
    return -1;
  }

  #onRecord(record: RpcRecord): void {
    const type = typeof record.type === "string" ? record.type : "";
    switch (type) {
      case "response":
        this.#onResponse(record);
        break;
      case "agent_start":
        this.streaming = true;
        if (this.runStartedAt === null) this.runStartedAt = Date.now();
        // 基準**無條件**重抓：`send()` 會先把 runStartedAt 佔走，用「runStartedAt 還是 null」當條件會永遠抓不到，
        // 基準停在 0 → 這一輪的 token 變成整場累計 → 速度直接飆到好幾萬／秒
        this.#outputAtRunStart = this.stats?.tokens.output ?? 0;
        this.#resetRunMeter();
        this.#startGenerationClock();
        this.#startUsageTicker();
        break;
      case "agent_settled":
        this.streaming = false;
        this.#settleRunMeter();
        this.#markRunFinished();
        if (this.runStartedAt !== null) {
          this.lastRunMs = Date.now() - this.runStartedAt;
          this.runStartedAt = null;
        }
        this.#stopUsageTicker();
        for (const item of this.items) {
          if (item.role === "assistant" && item.streaming) item.streaming = false;
        }
        this.#settleItems();
        void this.request("get_session_stats").catch(() => {});
        // 新會話開場時 get_messages 是空的（pi 要跑過一輪才有 system 那段），跑完補抓一次，只為了系統提示詞／工具定義
        if (this.systemPromptTokens === null && !this.#systemFetchTried) {
          this.#systemFetchTried = true;
          this.#systemOnlyFetch = true;
          void this.request("get_messages").catch(() => {
            this.#systemOnlyFetch = false;
          });
        }
        break;
      case "message_start":
        this.#onMessageStart(record.message);
        break;
      case "message_end":
        this.#onMessageEnd(record.message);
        break;
      case "message_update":
        this.#onMessageUpdate(record);
        break;
      case "tool_execution_start":
        this.#onToolStart(record);
        break;
      case "tool_execution_end":
        this.#onToolEnd(record);
        break;
      case "extension_ui_request":
        this.#onExtensionUi(record);
        break;
      default:
        break;
    }
  }

  #onResponse(record: RpcRecord): void {
    const command = typeof record.command === "string" ? record.command : "";
    if (record.success === false) {
      this.error = `${command} 失敗：${String(record.error ?? record.message ?? "未知錯誤")}`;
      return;
    }
    const data = (record.data ?? {}) as Record<string, unknown>;
    if (command === "get_state") {
      this.#applyModel(data.model);
      if (typeof data.thinkingLevel === "string") this.thinkingLevel = data.thinkingLevel;
      if (typeof data.sessionId === "string") this.sessionId = data.sessionId;
      if (typeof data.sessionFile === "string") this.sessionFile = data.sessionFile;
      if (typeof data.isStreaming === "boolean") this.streaming = data.isStreaming;
    }
    if (command === "get_available_models") {
      const list = Array.isArray(data.models) ? data.models : [];
      this.models = list.map(toModelInfo).filter((m): m is ModelInfo => m !== null);
      this.#applyModelPreference();
    }
    if (command === "set_model") {
      this.#applyModel(record.data);
      // 換模型後可用的思考等級可能不一樣，重新同步一次
      void this.request("get_available_thinking_levels").catch(() => {});
      void this.request("get_state").catch(() => {});
    }
    if (command === "get_available_thinking_levels") {
      const levels = Array.isArray(data.levels)
        ? data.levels.filter((level): level is string => typeof level === "string")
        : [];
      this.thinkingLevels = levels;
      this.#applyThinkingPreference(levels);
    }
    if (command === "get_commands") {
      const list = Array.isArray(data.commands) ? data.commands : [];
      this.commands = list.flatMap((raw): SlashCommand[] => {
        const command = toRecord(raw);
        const name = typeof command?.name === "string" ? command.name : null;
        if (!name) return [];
        return [
          {
            name,
            description: typeof command?.description === "string" ? command.description : undefined,
            source: typeof command?.source === "string" ? command.source : "prompt",
          },
        ];
      });
    }
    if (command === "get_messages") {
      this.#loadSystemPrompt(data.messages);
      if (this.#systemOnlyFetch) this.#systemOnlyFetch = false;
      else this.#loadHistory(data.messages);
    }
    if (command === "get_session_stats") {
      const usage = data.contextUsage as ContextUsage | undefined;
      if (usage) {
        this.contextUsage = {
          tokens: usage.tokens ?? null,
          contextWindow: usage.contextWindow ?? null,
          percent: usage.percent ?? null,
        };
      }
      const number = (value: unknown): number => (typeof value === "number" ? value : 0);
      const tokens = toRecord(data.tokens);
      this.stats = {
        userMessages: number(data.userMessages),
        assistantMessages: number(data.assistantMessages),
        toolCalls: number(data.toolCalls),
        tokens: {
          input: number(tokens?.input),
          output: number(tokens?.output),
          cacheRead: number(tokens?.cacheRead),
          cacheWrite: number(tokens?.cacheWrite),
          total: number(tokens?.total),
        },
        cost: typeof data.cost === "number" ? data.cost : null,
      };
      // 真實輸出 token：pi 累計的 output 減掉這一輪開始前的基準 ＝ 這一輪真的吐出多少
      // （串流中拿到就先用它，比字元估算準；結束後這就是最終數字）
      // 會話換過（`/new`、重開、換 session）累計值會比基準小，基準要跟著歸零，不然差額算出來是負的
      if (this.stats.tokens.output < this.#outputAtRunStart) this.#outputAtRunStart = 0;
      if (this.runFirstTokenAt !== null) {
        const runDelta = this.stats.tokens.output - this.#outputAtRunStart;
        if (runDelta > 0) this.runOutputTokens = Math.max(this.runOutputTokens ?? 0, runDelta);
      }
    }
  }

  #onMessageStart(message: unknown): void {
    const msg = (message ?? {}) as Record<string, unknown>;
    const role = typeof msg.role === "string" ? msg.role : "";
    const parsed = blocksToText(msg.content);
    if (role === "user") {
      // 使用者訊息以 pi 回報的為準（包含 /指令 展開後的內容）
      this.#pushUser(parsed.text, parsed.images);
      return;
    }
    if (role === "assistant") {
      if (this.assistantSince === null) {
        this.assistantSince = Date.now();
        this.#ttftCaptured = false;
      }
      this.#startAssistant();
    }
  }

  #onMessageEnd(message: unknown): void {
    const msg = (message ?? {}) as Record<string, unknown>;
    if (msg.role !== "assistant") return;
    const parsed = blocksToText(msg.content);
    const usage = toRecord(msg.usage);
    const output = typeof usage?.output === "number" ? usage.output : 0;
    // 真實輸出 token：一轪可能有好幾則助理訊息（工具呼叫之間），所以要累加
    if (output > 0) this.runOutputTokens = (this.runOutputTokens ?? 0) + output;
    // llama.cpp 原生欄位：有就直接用它的每秒預測速度（比我們自己除更準）
    const timings =
      toRecord(usage?.timings) ??
      toRecord(msg.timings) ??
      toRecord(usage?.timing);
    const predicted =
      typeof timings?.predicted_per_second === "number"
        ? timings.predicted_per_second
        : typeof timings?.predictedPerSecond === "number"
          ? timings.predictedPerSecond
          : null;
    if (predicted !== null && predicted > 0) this.runPredictedPerSecond = predicted;
    if (output > 0) this.modelTokens += output;
    this.#closeAssistantTimer();
    const index = this.#findStreamingAssistant();
    const target = index >= 0 ? index : this.#startAssistant();
    const item = this.items[target];
    const thinkMs =
      item.thinkStartedAt !== undefined ? Math.max(0, Date.now() - item.thinkStartedAt) : undefined;
    this.items[target] = {
      ...item,
      text: parsed.text,
      thinking: parsed.thinking,
      images: parsed.images,
      streaming: false,
      pending: false,
      thinkMs: item.thinkMs ?? thinkMs,
    };
  }

  #onMessageUpdate(record: RpcRecord): void {
    const event = (record.assistantMessageEvent ?? {}) as Record<string, unknown>;
    const kind = typeof event.type === "string" ? event.type : "";
    const delta = typeof event.delta === "string" ? event.delta : "";
    const index = this.#findStreamingAssistant();
    if (index < 0) return;
    const item = this.items[index];
    if (!delta) return;
    // 速度計量：第一個字一到就開算（TTFT 不納入），思考鏈也算產出
    this.#meterDelta(delta);
    // 第一個字到了 → 佔位點點功成身退，同一顆泡泡無縫轉成串流內容
    item.pending = false;
    if (!this.#ttftCaptured) {
      this.#ttftCaptured = true;
      if (this.assistantSince !== null) {
        const sample = Date.now() - this.assistantSince;
        // 只留最近 50 筆，避免長會話把陣列養得很大
        this.ttftSamples = [...this.ttftSamples.slice(-49), sample];
      }
    }
    if (kind === "text_delta") {
      // 正式回覆開始吐字就代表思考結束 → 標題列從「思考中…」變成「已思考 X 秒」
      if (item.thinkStartedAt !== undefined && item.thinkMs === undefined) {
        item.thinkMs = Math.max(0, Date.now() - item.thinkStartedAt);
      }
      item.text += delta;
    } else if (kind === "thinking_delta" || kind === "reasoning_delta") {
      if (item.thinkStartedAt === undefined) item.thinkStartedAt = Date.now();
      item.thinking += delta;
    }
  }

  #onToolStart(record: RpcRecord): void {
    this.step += 1;
    const toolName =
      (typeof record.toolName === "string" && record.toolName) ||
      (typeof record.name === "string" && record.name) ||
      "tool";
    this.#toolStartedAt.set(
      typeof record.toolCallId === "string" ? record.toolCallId : `anon-${this.#seq}`,
      Date.now(),
    );
    this.items = [
      ...this.items,
      {
        id: `tool-${++this.#seq}`,
        role: "tool",
        text: "",
        thinking: "",
        streaming: false,
        toolName,
        toolCallId: typeof record.toolCallId === "string" ? record.toolCallId : undefined,
        toolState: "running",
        toolArgs: toRecord(record.args) ?? undefined,
        startedAt: Date.now(),
        images: 0,
      },
    ];
  }

  #onToolEnd(record: RpcRecord): void {
    const callId = typeof record.toolCallId === "string" ? record.toolCallId : null;
    // 先把工具耗時結算掉（就算等一下找不到那顆氣泡也一樣）
    const startedAt = callId ? this.#toolStartedAt.get(callId) : undefined;
    if (startedAt !== undefined) {
      this.toolMs += Date.now() - startedAt;
      this.#toolStartedAt.delete(callId as string);
    }
    const result = toRecord(record.result);
    const details = toRecord(result?.details);
    for (let i = this.items.length - 1; i >= 0; i--) {
      const item = this.items[i];
      if (item.role !== "tool" || item.toolState !== "running") continue;
      if (callId && item.toolCallId && item.toolCallId !== callId) continue;
      if (record.isError === true) item.toolState = "error";
      else item.toolState = "done";
      item.endedAt = Date.now();
      if (details) item.toolDetails = toToolDetails(details);
      const parsed = blocksToText(result?.content);
      if (parsed.text) item.text = parsed.text;
      return;
    }
  }

  #onExtensionUi(record: RpcRecord): void {
    const method = typeof record.method === "string" ? record.method : "";
    if (method === "select" || method === "confirm" || method === "input" || method === "editor") {
      const id = typeof record.id === "string" ? record.id : "";
      if (!id) return;
      this.pending = {
        id,
        method,
        title: typeof record.title === "string" ? record.title : "需要你的決定",
        message: typeof record.message === "string" ? record.message : undefined,
        options: Array.isArray(record.options)
          ? (record.options as unknown[]).filter((o): o is string => typeof o === "string")
          : undefined,
        placeholder: typeof record.placeholder === "string" ? record.placeholder : undefined,
        timeout: typeof record.timeout === "number" ? record.timeout : undefined,
      };
      return;
    }
    // pi 的 setStatus 會帶 ANSI 顏色碼，GUI 裡要拔掉才不會看到 ESC 亂碼
    const raw =
      method === "notify"
        ? typeof record.message === "string"
          ? record.message
          : ""
        : typeof record.statusText === "string"
          ? record.statusText
          : "";
    if (!raw) return;
    // 計時器每秒刷一次，GUI 不需要這個雜訊
    if (method === "setStatus" && record.statusKey === "conversation-timer") return;
    const text = raw.replace(/\u001b\[[0-9;]*m/g, "").trim();
    if (!text) return;
    if (method === "setStatus" || method === "notify") this.statusText = text;
  }
}
