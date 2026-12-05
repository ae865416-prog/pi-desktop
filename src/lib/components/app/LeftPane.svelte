<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Play from "@lucide/svelte/icons/play";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Square from "@lucide/svelte/icons/square";
  import { Button } from "$lib/components/ui/button/index.js";
  import { gitChanges } from "$lib/gitChanges.svelte.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  const workspace = $derived(settings.workspace);
  let busy = $state(false);

  // 換工作區、或一輪對話跑完就重抓變更清單（agent 改完檔會自動現形）
  $effect(() => {
    void settings.workspace;
    void rpc.cwd;
    void rpc.streaming;
    void gitChanges.refresh();
  });

  function codeTone(code: string): string {
    if (code.includes("D")) return "text-destructive";
    if (code.includes("?") || code.includes("A")) return "text-foreground";
    return "text-muted-foreground";
  }

  async function pickWorkspace(): Promise<void> {
    const picked = await open({ directory: true, multiple: false, title: "選擇工作區資料夾" });
    if (typeof picked !== "string") return;
    settings.setWorkspace(picked);
    // 選完就直接開，不用再按一次「新會話」
    await startSession();
  }

  /** 停止／啟動同一顆按鈕（停止後那顆按鈕會消失，使用者會找不到怎麼再開） */
  async function toggleRunning(): Promise<void> {
    if (rpc.running) {
      await rpc.stop();
      return;
    }
    await startSession();
  }

  async function startSession(): Promise<void> {
    const cwd = settings.workspace;
    if (!cwd) return;
    busy = true;
    try {
      await rpc.start(cwd);
    } catch {
      /* rpc.error 已經有訊息 */
    } finally {
      busy = false;
    }
  }
</script>

<aside
  class="flex min-h-0 w-72 shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground"
>
  <div class="flex h-11 shrink-0 items-center px-3 text-sm font-semibold tracking-tight">
    Pi desktop
  </div>

  <div class="min-h-0 flex-1 space-y-2 overflow-y-auto px-2 pb-2">
    <div class="rounded-lg border border-sidebar-border bg-background/40 p-2">
      <div class="truncate text-xs font-medium">工作區</div>
      <div class="mt-1 truncate text-xs text-muted-foreground" title={workspace ?? ""}>
        {workspace ?? "尚未綁定"}
      </div>
      <div class="mt-2 flex gap-1.5">
        <Button size="sm" variant="outline" class="flex-1" onclick={() => void pickWorkspace()}>
          <FolderOpen class="size-3.5" />
          {workspace ? "換資料夾" : "選擇資料夾"}
        </Button>
        <Button size="sm" disabled={!workspace || busy} onclick={() => void startSession()}>
          <Play class="size-3.5" />
          新會話
        </Button>
      </div>
    </div>

    <div class="rounded-lg border border-sidebar-border p-2 text-xs">
      <div class="flex items-center justify-between">
        <span class="font-medium">pi 進程</span>
        <span class="text-muted-foreground">{rpc.pid ?? "未啟動"}</span>
      </div>
      <div class="mt-1 truncate text-muted-foreground" title={rpc.bin ?? ""}>
        {rpc.bin ?? "—"}
      </div>
      <div class="mt-1 truncate text-muted-foreground" title={rpc.sessionId ?? ""}>
        session {rpc.sessionId?.slice(0, 8) ?? "—"}
      </div>
      <Button
        size="sm"
        variant={rpc.running ? "destructive" : "outline"}
        class="mt-2 w-full"
        disabled={!workspace || busy}
        onclick={() => void toggleRunning()}
      >
        {#if rpc.running}
          <Square class="size-3.5" />
          停止 pi
        {:else}
          <Play class="size-3.5" />
          啟動 pi
        {/if}
      </Button>
    </div>

    <div class="rounded-lg border border-sidebar-border p-2 text-xs">
      <div class="flex items-center justify-between">
        <span class="font-medium">變更</span>
        <button
          type="button"
          class="rounded p-0.5 text-muted-foreground hover:text-foreground disabled:opacity-50"
          aria-label="重新整理變更清單"
          title="重新整理 git status"
          disabled={gitChanges.loading}
          onclick={() => void gitChanges.refresh()}
        >
          <RefreshCw class="size-3 {gitChanges.loading ? 'animate-spin' : ''}" />
        </button>
      </div>
      {#if gitChanges.notRepo}
        <div class="mt-1 text-muted-foreground">不是 git 工作區 沒有變更可看</div>
      {:else if gitChanges.error}
        <div class="mt-1 break-words text-destructive">{gitChanges.error}</div>
      {:else if gitChanges.count === 0}
        <div class="mt-1 text-muted-foreground">
          {gitChanges.loading ? "讀取中…" : "乾淨 沒有變更"}
        </div>
      {:else}
        <div class="mt-1 max-h-52 space-y-0.5 overflow-y-auto">
          {#each gitChanges.entries as entry (entry.path)}
            <button
              type="button"
              class="flex w-full items-baseline gap-1.5 rounded px-1 py-0.5 text-left hover:bg-sidebar-accent"
              aria-label={`查看 ${entry.path} 的 diff`}
              title={`${entry.path}${entry.staged ? "（已 staged）" : ""}`}
              onclick={() => void gitChanges.openDiff(entry.path)}
            >
              <span class="shrink-0 font-mono text-[10px] {codeTone(entry.code)}">{entry.code}</span>
              <span class="truncate">{entry.path}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    {#if rpc.statusText}
      <div class="rounded-lg border border-sidebar-border p-2 text-xs text-muted-foreground">
        {rpc.statusText}
      </div>
    {/if}

    {#if rpc.stderr.length}
      <div class="rounded-lg border border-destructive/40 p-2 text-xs text-destructive">
        <div class="font-medium">pi stderr</div>
        {#each rpc.stderr.slice(-5) as line}
          <div class="truncate" title={line}>{line}</div>
        {/each}
      </div>
    {/if}
  </div>
</aside>
