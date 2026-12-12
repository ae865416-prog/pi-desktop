/**
 * 「規則」面板與新會話選單的 store。
 *
 * 真相在 `~/.pi/agent/agentrule-state.json`（**agentrule 擴展也讀同一份**），
 * Rust 那側負責驗證與原子寫檔；這裡只快取，外加「新會話要先問一次」那顆開關。
 *
 * 為什麼新會話的詢問在桌面版要自己畫：擴展的選單是 TUI overlay，
 * 而桌面版跑的是 `pi --mode rpc`（`ctx.mode !== "tui"`），擴展會安靜跳過。
 * 所以 GUI 問、答案用 `PI_DESKTOP_AGENTRULE_PICK` 交給擴展注入。
 */
import { invoke } from "@tauri-apps/api/core";

import { toasts } from "$lib/toast.svelte.js";

export interface RuleFile {
  name: string;
  size: number;
  /** 在候選清單（`candidates`）裡嗎 */
  listed: boolean;
}

export interface AgentRuleInfo {
  enabled: boolean;
  candidates: string[];
  /** agent 目錄直下的 `.md` */
  files: RuleFile[];
  dir: string;
  /** `extensions/agentrule.ts` 在不在 */
  extension: boolean;
}

class AgentRuleStore {
  enabled = $state(false);
  candidates = $state<string[]>([]);
  files = $state<RuleFile[]>([]);
  dir = $state("");
  /** 擴展沒裝＝選了也不會注入，面板要老實說 */
  extension = $state(true);
  loaded = $state(false);
  loading = $state(false);
  error = $state<string | null>(null);

  /** 新會話選單開著沒（元件掛在 App，自己看這個值） */
  pickerOpen = $state(false);
  #resolve: ((value: string | null) => void) | null = null;

  #apply(info: AgentRuleInfo): void {
    this.enabled = info.enabled;
    this.candidates = info.candidates;
    this.files = info.files;
    this.dir = info.dir;
    this.extension = info.extension;
    this.loaded = true;
  }

  async load(quiet = false): Promise<void> {
    if (!quiet) this.loading = true;
    this.error = null;
    try {
      this.#apply(await invoke<AgentRuleInfo>("read_agent_rule"));
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.loading = false;
    }
  }

  /** 面板第一次打開才讀：一啟動就掃目錄沒必要 */
  ensure(): void {
    if (!this.loaded && !this.loading) void this.load();
  }

  async setEnabled(enabled: boolean): Promise<void> {
    const before = this.enabled;
    this.enabled = enabled;
    try {
      this.#apply(await invoke<AgentRuleInfo>("set_agent_rule_enabled", { enabled }));
    } catch (e) {
      this.enabled = before;
      this.#fail(e);
    }
  }

  /** 把一份 `.md` 加進候選清單（檔案必須在 agent 目錄直下） */
  async addFile(path: string): Promise<boolean> {
    try {
      this.#apply(await invoke<AgentRuleInfo>("add_agent_rule", { path }));
      return true;
    } catch (e) {
      this.#fail(e);
      return false;
    }
  }

  async removeFile(name: string): Promise<void> {
    try {
      this.#apply(await invoke<AgentRuleInfo>("remove_agent_rule", { name }));
    } catch (e) {
      this.#fail(e);
    }
  }

  /**
   * 新會話前問一次：回傳要交給擴展的檔名（`null` ＝ 用預設 `AGENTS.md`）。
   *
   * - 開關關著／擴展沒裝／清單空 → 不問、不注入。
   * - 清單只有一份 → 直接用它（跟 TUI 那邊一樣，不用問心酸的）。
   * - 兩份以上 → 畫選單，`Esc`／關掉都是 `null`。
   */
  async askForNewSession(): Promise<string | null> {
    if (!this.loaded) await this.load(true);
    if (!this.enabled || !this.extension || this.candidates.length === 0) return null;
    if (this.candidates.length === 1) return this.candidates[0];
    this.pickerOpen = true;
    return new Promise((resolve) => {
      this.#resolve = resolve;
    });
  }

  /** 選單那顆按鈕／Esc 都走這裡 */
  choose(value: string | null): void {
    this.pickerOpen = false;
    const resolve = this.#resolve;
    this.#resolve = null;
    resolve?.(value);
  }

  #fail(e: unknown): void {
    const message = e instanceof Error ? e.message : String(e);
    this.error = message;
    toasts.show(message, "error");
  }
}

export const agentRule = new AgentRuleStore();
