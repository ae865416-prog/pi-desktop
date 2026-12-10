<script lang="ts">
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import Composer from "$lib/components/app/Composer.svelte";
  import ImageLightbox from "$lib/components/app/ImageLightbox.svelte";
  import MessageList from "$lib/components/app/MessageList.svelte";
  import SessionTabs from "$lib/components/app/SessionTabs.svelte";
  import { rpc } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";
  import { viewport } from "$lib/viewport.svelte.js";

  /**
   * 標題列要顯示什麼：接續舊會話就秀那顆會話的標題，新開的就維持「新會話」。
   *
   * 用 `rpc.sessionFile`（pi 自己在 `agent_start` 回報的那顆檔）而不是 `sessionPath`：
   * `/new` 之後 `sessionPath` 還指著舊檔，拿它對清單會把舊標題留在上面。
   */
  const sessionTitle = $derived.by(() => {
    const path = rpc.sessionFile;
    if (!path) return null;
    return rpc.sessions.find((session) => session.path === path)?.title?.trim() || null;
  });
</script>

<main class="flex min-h-0 min-w-0 flex-1 flex-col bg-sidebar">
  <header class="flex h-11 shrink-0 items-center gap-1 border-b border-border px-2">
    <!-- 左欄收合：窄視窗自動收起後，靠這顆叫回來（Ctrl+\ 同一件事） -->
    <button
      type="button"
      class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      class:bg-muted={settings.leftPaneOpen}
      title={settings.leftPaneOpen ? "收合工作區與會話（Ctrl+\）" : "展開工作區與會話（Ctrl+\）"}
      aria-pressed={settings.leftPaneOpen}
      onclick={() => settings.toggleLeftPane()}
    >
      <PanelLeft class="size-4" />
    </button>
    <span class="min-w-0 flex-1 truncate text-sm font-medium">{sessionTitle ?? "新會話"}</span>
    <span class="ml-auto flex shrink-0 items-center gap-2 whitespace-nowrap text-xs text-muted-foreground">
      {#if rpc.running}
        <span class="flex items-center gap-1.5">
          <span
            class="size-1.5 rounded-full {rpc.streaming ? 'animate-pulse bg-diff-add' : 'bg-muted-foreground'}"
          ></span>
          <!-- 精簡模式（< 480px）只留狀態點，不要把標題擠掉 -->
          {#if !viewport.compact}
            <span class="text-diff-add">{rpc.streaming ? "執行中…" : "待命"}</span>
          {/if}
        </span>
      {:else if !viewport.compact}
        <span>未連線</span>
      {/if}
    </span>
    <button
      type="button"
      class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      class:bg-muted={!settings.soundEnabled}
      title={settings.soundEnabled ? "完成提示音：開（點一下靜音）" : "完成提示音：關（點一下開啟）"}
      aria-pressed={settings.soundEnabled}
      onclick={() => settings.toggleSound()}
    >
      {#if settings.soundEnabled}
        <Volume2 class="size-4" />
      {:else}
        <VolumeX class="size-4" />
      {/if}
    </button>

    <button
      type="button"
      class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      class:bg-muted={settings.rightPaneOpen}
      title={settings.rightPaneOpen ? "收合檢視器（Ctrl+Shift+\）" : "展開檢視器（Ctrl+Shift+\）"}
      aria-pressed={settings.rightPaneOpen}
      onclick={() => settings.toggleRightPane()}
    >
      <PanelRight class="size-4" />
    </button>
  </header>

  <SessionTabs />

  <MessageList />
  <Composer />
  <!-- 燈箱全螢幕，掛一顆就夠（輸入框預覽列與歷史訊息的縮圖共用同一個 store） -->
  <ImageLightbox />
</main>
