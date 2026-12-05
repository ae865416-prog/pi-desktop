<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Play from "@lucide/svelte/icons/play";
  import Square from "@lucide/svelte/icons/square";
  import { Button } from "$lib/components/ui/button/index.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  const workspace = $derived(settings.workspace);
  let busy = $state(false);

  async function pickWorkspace(): Promise<void> {
    const picked = await open({ directory: true, multiple: false, title: "選擇工作區資料夾" });
    if (typeof picked !== "string") return;
    settings.setWorkspace(picked);
    // 選完就直接開，不用再按一次「新會話」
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
      {#if rpc.running}
        <Button size="sm" variant="destructive" class="mt-2 w-full" onclick={() => void rpc.stop()}>
          <Square class="size-3.5" />
          停止 pi
        </Button>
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
