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

  // 換工作區、或一輪對話跑完就重抓變更清單（右欄「更變」的筆數靠它）
  $effect(() => {
    void settings.workspace;
    void rpc.cwd;
    void rpc.streaming;
    void gitChanges.refresh();
  });

  // 工作區一換就重掃那條路徑下的 pi 會話（不用等 pi 啟動）
  $effect(() => {
    void settings.workspace;
    void rpc.cwd;
    void rpc.loadSessions();
  });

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

  /** 接續舊會話：pi 會自己把歷史讀回來 */
  async function resumeSession(path: string): Promise<void> {
    if (!workspace || busy) return;
    busy = true;
    try {
      await rpc.openSession(path);
    } catch {
      /* rpc.error 已經有訊息 */
    } finally {
      busy = false;
    }
  }

  function relativeTime(ms: number): string {
    const diff = Date.now() - ms;
    const minute = 60_000;
    if (diff < minute) return "剛剛";
    if (diff < 60 * minute) return `${Math.floor(diff / minute)} 分前`;
    if (diff < 24 * 60 * minute) return `${Math.floor(diff / (60 * minute))} 小時前`;
    const days = Math.floor(diff / (24 * 60 * minute));
    if (days < 30) return `${days} 天前`;
    return new Date(ms).toLocaleDateString("zh-TW");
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
        <span class="font-medium">會話</span>
        <button
          type="button"
          class="flex items-center gap-1 rounded p-0.5 text-muted-foreground hover:text-foreground disabled:opacity-50"
          aria-label="重新整理會話清單"
          title="重掃這個路徑下的 pi 會話"
          disabled={rpc.sessionsLoading}
          onclick={() => void rpc.loadSessions()}
        >
          {#if rpc.sessions.length}
            <span class="text-[10px]">{rpc.sessions.length}</span>
          {/if}
          <RefreshCw class="size-3 {rpc.sessionsLoading ? 'animate-spin' : ''}" />
        </button>
      </div>
      {#if rpc.sessionsError}
        <div class="mt-1 break-words text-destructive">{rpc.sessionsError}</div>
      {:else if !workspace}
        <div class="mt-1 text-muted-foreground">先選一個工作區</div>
      {:else if rpc.sessionsLoading && rpc.sessions.length === 0}
        <div class="mt-1 text-muted-foreground">讀取中…</div>
      {:else if rpc.sessions.length === 0}
        <div class="mt-1 text-muted-foreground">這個路徑還沒有 pi 會話</div>
      {:else}
        <div class="mt-1 max-h-52 space-y-0.5 overflow-y-auto">
          {#each rpc.sessions as session (session.path)}
            <button
              type="button"
              class="flex w-full items-baseline gap-1.5 rounded px-1 py-0.5 text-left hover:bg-sidebar-accent {session.path ===
              rpc.sessionPath
                ? 'text-foreground'
                : 'text-muted-foreground'}"
              aria-label={`接續會話 ${session.title}`}
              title={`${session.path}\n${session.cwd}`}
              disabled={busy}
              onclick={() => void resumeSession(session.path)}
            >
              <span class="truncate">{session.title || session.id.slice(0, 8)}</span>
              <span class="ml-auto shrink-0 text-[10px] opacity-70">
                {relativeTime(session.updated_ms)}
              </span>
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

  <!-- pi 進程：壓在最左下角，小小的就好 -->
  <div class="shrink-0 border-t border-sidebar-border px-2 py-1 text-[10px] leading-tight">
    <div class="flex items-center gap-1">
      <span
        class="size-1.5 shrink-0 rounded-full {rpc.running
          ? 'bg-emerald-500'
          : 'bg-muted-foreground/40'}"
      ></span>
      <span class="shrink-0 text-muted-foreground">pi</span>
      <span class="truncate tabular-nums text-muted-foreground/80">{rpc.pid ?? "未啟動"}</span>
      <button
        type="button"
        class="ml-auto shrink-0 rounded p-0.5 text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-foreground disabled:opacity-40"
        aria-label={rpc.running ? "停止 pi" : "啟動 pi"}
        title={rpc.running ? "停止 pi" : "啟動 pi"}
        disabled={!workspace || busy}
        onclick={() => void toggleRunning()}
      >
        {#if rpc.running}
          <Square class="size-2.5" />
        {:else}
          <Play class="size-2.5" />
        {/if}
      </button>
    </div>
    <div class="truncate text-muted-foreground/60" title={rpc.bin ?? ""}>{rpc.bin ?? "—"}</div>
    <div class="truncate text-muted-foreground/60" title={rpc.sessionId ?? ""}>
      session {rpc.sessionId?.slice(0, 8) ?? "—"}
    </div>
  </div>
</aside>
