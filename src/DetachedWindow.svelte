<script lang="ts">
  /**
   * 獨立視窗（`?detached=1&sessionId=…`）的外殼。
   *
   * 只裝**一顆**會話：接上手術台上已經在跑的那顆 pi（`sessions.attachDetached`，
   * 絕不呼叫 `rpc_open_session`），左欄／分頁列／設定中心都不掛 —— 那些是主視窗的事。
   * 分頁要收回去就按右上角「合併回主視窗」（`dock_session`：關 webview、進程不動）。
   */
  import { onMount } from "svelte";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import { listen } from "@tauri-apps/api/event";
  import CenterPane from "$lib/components/app/CenterPane.svelte";
  import RightPane from "$lib/components/app/RightPane.svelte";
  import Toaster from "$lib/components/app/Toaster.svelte";
  import { Button } from "$lib/components/ui/button/index.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import { sessions } from "$lib/sessions.svelte.js";
  import { settings } from "$lib/settings.svelte.js";
  import { shellSessionId } from "$lib/windowShell.js";
  import { DOCK_PREVIEW_EVENT, dockSession, type DockPreviewPayload } from "$lib/windows.js";

  /** 接管結果：null＝還在接、true＝接到了、false＝那顆進程已經沒了 */
  let attached = $state<boolean | null>(null);
  let docking = $state(false);
  /** 拖到主視窗分頁列旁邊了（Rust 算好熱區才通知） */
  let dropReady = $state(false);

  onMount(() => {
    if (!shellSessionId) {
      attached = false;
      return;
    }
    void sessions
      .attachDetached(shellSessionId)
      .then((store) => {
        attached = store !== null && store.running;
      })
      .catch(() => {
        attached = false;
      });
    // 停手 250ms 後 Rust 會自己合併；這條只是告訴使用者「現在放開就會合併」
    void listen<DockPreviewPayload>(DOCK_PREVIEW_EVENT, (event) => {
      if (event.payload?.sessionId === shellSessionId) dropReady = Boolean(event.payload?.inside);
    });
  });

  const workspace = $derived(rpc.workspace ?? "");
  const title = $derived(workspace.split(/[\\/]/).filter(Boolean).pop() ?? "獨立視窗");

  $effect(() => {
    if (shellSessionId) document.title = `Pi desktop — ${title}`;
  });

  async function dock() {
    if (!shellSessionId || docking) return;
    docking = true;
    try {
      await dockSession(shellSessionId);
    } finally {
      docking = false;
    }
  }
</script>

<div class="flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
  <header
    class="flex h-9 shrink-0 items-center gap-2 border-b border-border bg-sidebar px-2 text-xs {dropReady
      ? 'border-b-emerald-400 bg-emerald-400/10'
      : ''}"
  >
    <span
      class="size-2 shrink-0 rounded-full {rpc.running ? 'bg-emerald-500' : 'bg-muted-foreground/40'}"
      title={rpc.running ? "pi 在跑" : "pi 已結束"}
    ></span>
    <span class="truncate font-medium">{title}</span>
    <span class="truncate text-muted-foreground">{workspace}</span>
    <span class="ml-auto flex items-center gap-2">
      {#if attached === false}
        <span class="text-destructive">這顆會話已經結束（進程不在了）</span>
      {/if}
      {#if dropReady}
        <span class="text-emerald-600 dark:text-emerald-300">
          對準了 —— 放開滑鼠就合併
        </span>
      {/if}
      <Button variant="ghost" size="sm" class="h-6 gap-1 px-2 text-xs" onclick={dock} disabled={docking}>
        <Minimize2 class="size-3" />
        合併回主視窗
      </Button>
    </span>
  </header>

  <div class="flex min-h-0 flex-1">
    {#if attached === true}
      <CenterPane />
      {#if settings.rightPaneOpen}
        <RightPane />
      {/if}
    {:else if attached === false}
      <div class="flex flex-1 items-center justify-center p-6 text-center text-xs text-muted-foreground">
        接不上這顆會話（進程不在了）—— 按右上角「合併回主視窗」回去重開
      </div>
    {:else}
      <div class="flex flex-1 items-center justify-center p-6 text-center text-xs text-muted-foreground">
        正在接上會話……
      </div>
    {/if}
  </div>

  <Toaster />
</div>
