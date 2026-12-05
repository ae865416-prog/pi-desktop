import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { settings } from "$lib/settings.svelte.js";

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

export type RpcStartInfo = { pid: number; bin: string; cwd: string; tier: Tier };

/** 權限三段（ADR-0003） */
export type Tier = "readonly" | "confirm" | "full";

/** 模型資訊，取 `get_available_models`／`get_state` 回傳的 model 物件。 */
export type ModelInfo = {
  id: string;
  name: string;
  provider: string;
  reasoning: boolean;
  contextWindow: number;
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
  };
}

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

class RpcStore {
  running = $state(false);
  pid = $state<number | null>(null);
  bin = $state<string | null>(null);
  cwd = $state<string | null>(null);
  sessionId = $state<string | null>(null);
  model = $state<string | null>(null);
  modelId = $state<string | null>(null);
  modelProvider = $state<string | null>(null);
  models = $state<ModelInfo[]>([]);
  thinkingLevel = $state<string | null>(null);
  thinkingLevels = $state<string[]>([]);
  streaming = $state(false);
  items = $state<ChatItem[]>([]);
  contextUsage = $state<ContextUsage | null>(null);
  error = $state<string | null>(null);
  stderr = $state<string[]>([]);
  statusText = $state<string | null>(null);
  tier = $state<Tier>("confirm");
  pending = $state<PendingUi | null>(null);

  #unlisten: UnlistenFn[] = [];
  #seq = 0;
  #requestSeq = 0;
  /** 這次會話已經套過思考強度／模型偏好了嗎 */
  #thinkingApplied = false;
  #modelApplied = false;

  /** 綁定工作區並開一個新的 pi 會話（會先收掉舊的）。 */
  async start(cwd: string, tier: Tier = this.tier): Promise<void> {
    await this.stop();
    this.#reset();
    // 先掛 listener 再啟動，否則會漏掉開頭的事件
    await this.#listen();
    try {
      const info = await invoke<RpcStartInfo>("rpc_start", { cwd, tier });
      this.running = true;
      this.pid = info.pid;
      this.bin = info.bin;
      this.cwd = info.cwd;
      this.tier = info.tier;
      await this.request("get_state");
      await this.request("get_available_models");
      await this.request("get_available_thinking_levels");
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
      this.running = false;
      await this.#unlistenAll();
      throw e;
    }
  }

  /** 換權限（不重啟 pi：extension 每次 tool_call 都重讀 gate.json）。 */
  async setTier(tier: Tier): Promise<void> {
    const previous = this.tier;
    this.tier = tier;
    try {
      await invoke("rpc_set_tier", { tier });
    } catch (e) {
      this.tier = previous;
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  /** 換模型（思考等級可能跟著被 pi 調整，所以順便重抓一次）。 */
  async setModel(provider: string, id: string): Promise<void> {
    settings.setModel({ provider, id });
    if (!this.running) return;
    if (this.modelId === id && this.modelProvider === provider) return;
    this.error = null;
    try {
      await this.request("set_model", { provider, modelId: id });
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  /** 換思考強度（下一則訊息生效）。 */
  async setThinkingLevel(level: string): Promise<void> {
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
    await invoke("rpc_send", { line: JSON.stringify(payload) });
  }

  async stop(): Promise<void> {
    try {
      if (this.running) await invoke("rpc_stop");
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
    await invoke("rpc_send", { line: JSON.stringify({ id, type, ...payload }) });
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
    this.streaming = true;
    try {
      await this.request("prompt", { message: text, streamingBehavior: "followUp" });
    } catch (e) {
      this.streaming = false;
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  async #listen(): Promise<void> {
    this.#unlisten.push(
      await listen<RpcRecord>("rpc://record", (event) => this.#onRecord(event.payload)),
    );
    this.#unlisten.push(
      await listen<string>("rpc://stderr", (event) => {
        this.stderr = [...this.stderr.slice(-49), event.payload];
      }),
    );
    this.#unlisten.push(
      await listen<{ code: number | null }>("rpc://exit", (event) => {
        this.running = false;
        this.streaming = false;
        this.pid = null;
        this.statusText = `pi 已結束（exit ${event.payload?.code ?? "?"}）`;
      }),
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

  #reset(): void {
    this.items = [];
    this.error = null;
    this.stderr = [];
    this.contextUsage = null;
    this.sessionId = null;
    this.model = null;
    this.modelId = null;
    this.modelProvider = null;
    this.thinkingLevel = null;
    this.thinkingLevels = [];
    this.statusText = null;
    this.streaming = false;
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

  #pushUser(text: string, images: number): void {
    this.items = [
      ...this.items,
      {
        id: `m-${++this.#seq}`,
        role: "user",
        text,
        thinking: "",
        streaming: false,
        images,
      },
    ];
  }

  #startAssistant(): number {
    const index = this.items.length;
    this.items = [
      ...this.items,
      {
        id: `m-${++this.#seq}`,
        role: "assistant",
        text: "",
        thinking: "",
        streaming: true,
        images: 0,
      },
    ];
    return index;
  }

  #findStreamingAssistant(): number {
    for (let i = this.items.length - 1; i >= 0; i--) {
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
        break;
      case "agent_settled":
        this.streaming = false;
        for (const item of this.items) {
          if (item.role === "assistant" && item.streaming) item.streaming = false;
        }
        void this.request("get_session_stats").catch(() => {});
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
    if (command === "get_session_stats") {
      const usage = data.contextUsage as ContextUsage | undefined;
      if (usage) {
        this.contextUsage = {
          tokens: usage.tokens ?? null,
          contextWindow: usage.contextWindow ?? null,
          percent: usage.percent ?? null,
        };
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
      this.#startAssistant();
    }
  }

  #onMessageEnd(message: unknown): void {
    const msg = (message ?? {}) as Record<string, unknown>;
    if (msg.role !== "assistant") return;
    const parsed = blocksToText(msg.content);
    const index = this.#findStreamingAssistant();
    const target = index >= 0 ? index : this.#startAssistant();
    this.items[target] = {
      ...this.items[target],
      text: parsed.text,
      thinking: parsed.thinking,
      images: parsed.images,
      streaming: false,
    };
  }

  #onMessageUpdate(record: RpcRecord): void {
    const event = (record.assistantMessageEvent ?? {}) as Record<string, unknown>;
    const kind = typeof event.type === "string" ? event.type : "";
    const delta = typeof event.delta === "string" ? event.delta : "";
    const index = this.#findStreamingAssistant();
    if (index < 0) return;
    if (kind === "text_delta" && delta) {
      this.items[index].text += delta;
    } else if ((kind === "thinking_delta" || kind === "reasoning_delta") && delta) {
      this.items[index].thinking += delta;
    }
  }

  #onToolStart(record: RpcRecord): void {
    const toolName =
      (typeof record.toolName === "string" && record.toolName) ||
      (typeof record.name === "string" && record.name) ||
      "tool";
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
        images: 0,
      },
    ];
  }

  #onToolEnd(record: RpcRecord): void {
    const callId = typeof record.toolCallId === "string" ? record.toolCallId : null;
    const result = toRecord(record.result);
    const details = toRecord(result?.details);
    for (let i = this.items.length - 1; i >= 0; i--) {
      const item = this.items[i];
      if (item.role !== "tool" || item.toolState !== "running") continue;
      if (callId && item.toolCallId && item.toolCallId !== callId) continue;
      if (record.isError === true) item.toolState = "error";
      else item.toolState = "done";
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

export const rpc = new RpcStore();
