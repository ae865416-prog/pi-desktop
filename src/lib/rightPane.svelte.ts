/**
 * 右欄狀態（ADR-0006）：檔案內容 + diff。只依賴 `rpc.cwd`（已綁定的工作區），
 * 實際讀檔走 Rust `read_workspace_file`（有工作區前綴閘門）。
 */
import { invoke } from "@tauri-apps/api/core";
import { parseUnifiedPatch, type DiffSides } from "$lib/diff.js";
import { rpc, type ChatItem } from "$lib/rpc.svelte.js";
import { settings, type RightPaneTab } from "$lib/settings.svelte.js";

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

class RightPaneStore {
  file = $state<FileSlice | null>(null);
  diff = $state<DiffPayload | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);

  /** 分頁狀態放在 settings，重開程式會沿用上一次看的分頁 */
  get tab(): RightPaneTab {
    return settings.rightPaneTab;
  }

  set tab(value: RightPaneTab) {
    settings.setRightPaneTab(value);
  }

  /** 開某個檔案（路徑可以是相對工作區或絕對） */
  async openFile(path: string, options: { switchTab?: boolean } = {}): Promise<void> {
    const workspace = rpc.cwd;
    if (!workspace) {
      this.error = "還沒綁定工作區";
      return;
    }
    if (options.switchTab !== false) this.tab = "file";    this.loading = true;
    this.error = null;
    try {
      const slice = await invoke<FileSlice>("read_workspace_file", { workspace, path });
      this.file = slice;
    } catch (e) {
      this.file = null;
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.loading = false;
    }
  }

  /** 從工具卡開啟：有 patch 就跳 diff，否則開檔案 */
  async openTool(item: ChatItem): Promise<void> {
    const rawPath = item.toolArgs?.path ?? item.toolArgs?.file_path;
    const path = typeof rawPath === "string" ? rawPath : null;
    const patch = item.toolDetails?.patch;
    settings.toggleRightPane(true);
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

  /** 重新載入目前檔案（agent 改完檔可以按一下） */
  async reload(): Promise<void> {
    if (!this.file) return;
    await this.openFile(this.file.path, { switchTab: false });
  }

  close(): void {
    settings.toggleRightPane(false);
  }
}

export const rightPane = new RightPaneStore();
