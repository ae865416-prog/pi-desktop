<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let reply = $state("");
  let error = $state("");
  let busy = $state(false);

  async function ping(): Promise<void> {
    busy = true;
    error = "";
    try {
      reply = await invoke<string>("ping", { name: "Pi desktop" });
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void ping();
  });
</script>

<div class="flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
  <div class="flex min-h-0 flex-1">
    <!-- 左欄：工作區 / 會話 -->
    <aside class="flex min-h-0 w-72 shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground">
      <div class="flex h-11 shrink-0 items-center px-3 text-sm font-semibold tracking-tight">
        Pi desktop
      </div>
      <div class="min-h-0 flex-1 overflow-y-auto px-2 pb-2 text-xs text-muted-foreground">
        <p class="px-2 py-1.5">尚未綁定工作區</p>
      </div>
      <div class="shrink-0 border-t border-sidebar-border p-2">
        <button
          type="button"
          class="w-full rounded-md bg-primary px-3 py-1.5 text-xs font-medium text-primary-foreground hover:opacity-90 disabled:opacity-50"
          disabled={busy}
          onclick={() => void ping()}
        >
          {busy ? "呼叫 Rust…" : "呼叫 Rust（scaffold 驗證）"}
        </button>
      </div>
    </aside>

    <!-- 中間：訊息區 + 輸入框 -->
    <main class="flex min-h-0 min-w-0 flex-1 flex-col">
      <header class="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
        <span class="truncate text-sm font-medium">新會話</span>
        <span class="ml-auto truncate text-xs text-muted-foreground">
          {#if error}
            <span class="text-destructive">IPC 失敗：{error}</span>
          {:else if reply}
            <span class="text-diff-add">{reply}</span>
          {:else}
            等待 Rust 回應…
          {/if}
        </span>
      </header>

      <div class="min-h-0 flex-1 overflow-y-auto selectable px-4 py-3 text-sm">
        <p class="text-muted-foreground">
          scaffold 階段：這裡之後會是 agent 訊息、思考、工具卡與圖片。
        </p>
      </div>

      <div class="shrink-0 border-t border-border p-3">
        <div class="rounded-lg border border-input bg-card p-2">
          <textarea
            class="selectable h-16 w-full resize-none bg-transparent text-sm outline-none placeholder:text-muted-foreground"
            placeholder="輸入訊息（尚未接上 pi）"
          ></textarea>
          <div class="flex items-center gap-2 pt-1 text-xs text-muted-foreground">
            <span>權限：—</span>
            <span class="ml-auto">模型：—</span>
          </div>
        </div>
      </div>
    </main>

    <!-- 右欄：檔案 / diff -->
    <aside class="hidden min-h-0 w-96 shrink-0 flex-col border-l border-border lg:flex">
      <header class="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3 text-xs text-muted-foreground">
        <span>檔案</span>
        <span>·</span>
        <span>Diff</span>
      </header>
      <div class="min-h-0 flex-1 overflow-auto p-3 text-xs text-muted-foreground">
        點選中間區的檔案連結會在這裡開啟。
      </div>
    </aside>
  </div>
</div>
