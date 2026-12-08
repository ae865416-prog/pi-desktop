/**
 * 能力中心 store：模型供應商／技能／MCP／擴展。
 *
 * 資料的唯一來源是 pi 自己的設定檔（`~/.pi/agent/models.json`、`settings.json`、`mcp.json`），
 * 這個 store 只是「讀回來的一份快取＋改完再讀一次」。不另存一份的原因很簡單：
 * TUI 跟桌面版如果各有一份，改哪邊都對不上，而且 pi 重啟還是看檔案。
 *
 * 套用時機（查證過）：`models.json` 改完重跑 `probe_models` 就有新模型；
 * `skills`／`extensions`／`mcp.json` 沒有 RPC 熱重載（`/reload` 只在互動式 TUI 裡活著，
 * 走 `prompt` 送它不會執行），所以改完只能重啟 pi —— 這個 store 記一筆 `restartPending`，
 * UI 老實標「需重啟套用」，不要假裝已經生效。
 */

import { invoke } from "@tauri-apps/api/core";
import { toasts } from "$lib/toast.svelte.js";

export type ProviderModel = {
  id: string;
  name: string;
  contextWindow?: number | null;
  reasoning?: boolean | null;
};

export type ProviderInfo = {
  name: string;
  baseUrl: string;
  api: string;
  /** 有沒有設金鑰（金鑰本體不會送到前端） */
  hasKey: boolean;
  /** 末四碼提示（`…a1b2`） */
  keyHint: string;
  models: ProviderModel[];
};

export type SkillInfo = {
  path: string;
  name: string;
  description: string;
  scope: "user" | "project";
  exposed: boolean;
  manualOnly: boolean;
};

export type ExtensionInfo = {
  id: string;
  label: string;
  scope: "builtin" | "user" | "project";
  enabled: boolean;
  removable: boolean;
};

export type McpServerInfo = {
  name: string;
  command: string;
  args: string[];
  url: string;
  env: Record<string, string>;
  headers: Record<string, string>;
  description: string;
  enabled: boolean;
  hidden: boolean;
};

export type CapPaths = {
  models: string;
  settings: string;
  mcp: string;
  agentDir: string;
};

export type ProviderInput = {
  name: string;
  baseUrl: string;
  api: string;
  /** 新的金鑰；留空＝不改（要清掉請設 clearKey） */
  apiKey: string;
  clearKey?: boolean;
  modelIds: string[];
  originalName?: string | null;
};

export type McpServerInput = {
  name: string;
  transport: "stdio" | "http";
  command?: string;
  args?: string[];
  url?: string;
  env?: Record<string, string>;
  headers?: Record<string, string>;
  description?: string;
  enabled?: boolean;
  hidden?: boolean;
  originalName?: string | null;
};

/** `api` 欄位在 pi 設定檔裡的值（`docs/models.md`：openai-completions / anthropic-messages） */
export const API_KINDS = [
  { value: "openai-completions", label: "OpenAI 相容" },
  { value: "anthropic-messages", label: "Anthropic 相容" },
] as const;

class CapabilitiesStore {
  providers = $state<ProviderInfo[]>([]);
  skills = $state<SkillInfo[]>([]);
  extensions = $state<ExtensionInfo[]>([]);
  mcpServers = $state<McpServerInfo[]>([]);
  paths = $state<CapPaths | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  /** 讀過一次了没（第一次開面板要顯示「讀取中」而不是「空清單」） */
  loaded = $state(false);
  /** 改了 skills／extensions／MCP 之後 pi 還沒重啟：UI 要誠實標示 */
  restartPending = $state(false);

  /** 設定中心開著沒（`⚙️ 設定`／`🧩 能力`／模型捷徑都叫得動，所以放 store 不放元件 props） */
  centerOpen = $state(false);
  /** 設定中心目前停在那一頁 */
  centerTab = $state<"providers" | "skills" | "mcp" | "extensions">("providers");

  openCenter(tab: "providers" | "skills" | "mcp" | "extensions" = "providers"): void {
    this.centerTab = tab;
    this.centerOpen = true;
  }

  /** `⚡ 能力` 那顆按鈕的數字：開著的技能＋MCP＋擴展 */
  get enabledCount(): number {
    return (
      this.skills.filter((skill) => skill.exposed).length +
      this.mcpServers.filter((server) => server.enabled && !server.hidden).length +
      this.extensions.filter((ext) => ext.enabled).length
    );
  }

  get enabledSkills(): number {
    return this.skills.filter((skill) => skill.exposed).length;
  }

  get enabledMcp(): number {
    return this.mcpServers.filter((server) => server.enabled && !server.hidden).length;
  }

  async load(workspace: string | null, quiet = false): Promise<void> {
    if (!quiet) this.loading = true;
    this.error = null;
    try {
      const data = await invoke<{
        providers: ProviderInfo[];
        skills: SkillInfo[];
        extensions: ExtensionInfo[];
        mcpServers: McpServerInfo[];
        paths: CapPaths;
      }>("read_capabilities", { workspace: workspace ?? null });
      this.providers = data.providers;
      this.skills = data.skills;
      this.extensions = data.extensions;
      this.mcpServers = data.mcpServers;
      this.paths = data.paths;
      this.loaded = true;
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.loading = false;
    }
  }

  /** 改完之後重讀（`quiet` 不要讓整個面板閃一次載入中） */
  async refresh(workspace: string | null): Promise<void> {
    await this.load(workspace, true);
  }

  async setSkillExposed(path: string, exposed: boolean, workspace: string | null): Promise<void> {
    // 樂觀更新：開關要馬上有反應，失敗再收回來
    this.#patchSkill(path, exposed);
    try {
      await invoke("set_skill_exposed", { path, exposed });
      this.restartPending = true;
    } catch (e) {
      this.#patchSkill(path, !exposed);
      this.#fail(e);
    }
    await this.refresh(workspace);
  }

  async setExtensionEnabled(
    id: string,
    enabled: boolean,
    workspace: string | null,
  ): Promise<void> {
    this.extensions = this.extensions.map((item) =>
      item.id === id ? { ...item, enabled } : item,
    );
    try {
      await invoke("set_extension_enabled", { id, enabled });
      this.restartPending = true;
    } catch (e) {
      this.extensions = this.extensions.map((item) =>
        item.id === id ? { ...item, enabled: !enabled } : item,
      );
      this.#fail(e);
    }
    await this.refresh(workspace);
  }

  async setMcpEnabled(name: string, enabled: boolean, workspace: string | null): Promise<void> {
    this.mcpServers = this.mcpServers.map((item) =>
      item.name === name ? { ...item, enabled } : item,
    );
    try {
      await invoke("set_mcp_enabled", { name, enabled });
      this.restartPending = true;
    } catch (e) {
      this.mcpServers = this.mcpServers.map((item) =>
        item.name === name ? { ...item, enabled: !enabled } : item,
      );
      this.#fail(e);
    }
    await this.refresh(workspace);
  }

  /** 整台 MCP 藏起來（`exposure: "hidden"`）：連得上但不給 Agent 看到工具 */
  async setMcpHidden(name: string, hidden: boolean, workspace: string | null): Promise<void> {
    const server = this.mcpServers.find((item) => item.name === name);
    if (!server) return;
    try {
      await invoke("save_mcp_server", {
        input: {
          name: server.name,
          transport: server.url ? "http" : "stdio",
          command: server.command || undefined,
          args: server.args.length ? server.args : undefined,
          url: server.url || undefined,
          env: Object.keys(server.env).length ? server.env : undefined,
          headers: Object.keys(server.headers).length ? server.headers : undefined,
          description: server.description || undefined,
          enabled: server.enabled,
          hidden,
          originalName: server.name,
        } satisfies McpServerInput,
      });
      this.restartPending = true;
      await this.refresh(workspace);
    } catch (e) {
      this.#fail(e);
    }
  }

  async saveProvider(input: ProviderInput, workspace: string | null): Promise<void> {
    await invoke("save_provider", { input });
    await this.refresh(workspace);
    toasts.show(`已存供應商「${input.name}」`);
  }

  async deleteProvider(name: string, workspace: string | null): Promise<void> {
    await invoke("delete_provider", { name });
    await this.refresh(workspace);
    toasts.show(`已刪供應商「${name}」`);
  }

  /** 測連線並拉 `/models`：回模型 id 清單（失敗會 throw，呼叫端負責顯示）
   *  `provider`：apiKey 留空時去 models.json 撈這家已存的金鑰 */
  async testProvider(
    baseUrl: string,
    apiKey: string,
    api: string,
    provider?: string | null,
  ): Promise<string[]> {
    return invoke<string[]>("test_provider", {
      baseUrl,
      apiKey,
      api,
      provider: provider ?? null,
    });
  }

  async saveMcpServer(input: McpServerInput, workspace: string | null): Promise<void> {
    await invoke("save_mcp_server", { input });
    this.restartPending = true;
    await this.refresh(workspace);
    toasts.show(`已存 MCP 伺服器「${input.name}」`);
  }

  async deleteMcpServer(name: string, workspace: string | null): Promise<void> {
    await invoke("delete_mcp_server", { name });
    this.restartPending = true;
    await this.refresh(workspace);
    toasts.show(`已刪 MCP 伺服器「${name}」`);
  }

  /** pi 重啟完（真的吃到新設定了）才清掉這個旗標 */
  markRestarted(): void {
    this.restartPending = false;
  }

  #patchSkill(path: string, exposed: boolean): void {
    this.skills = this.skills.map((item) =>
      item.path === path ? { ...item, exposed } : item,
    );
  }

  #fail(e: unknown): void {
    const text = e instanceof Error ? e.message : String(e);
    this.error = text;
    toasts.show(text, "error");
  }
}

export const capabilities = new CapabilitiesStore();
