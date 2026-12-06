<script lang="ts">
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import Composer from "$lib/components/app/Composer.svelte";
  import MessageList from "$lib/components/app/MessageList.svelte";
  import { rpc } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";
  import { viewport } from "$lib/viewport.svelte.js";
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
    <span class="truncate text-sm font-medium">新會話</span>
    <span class="ml-auto flex items-center gap-2 text-xs text-muted-foreground">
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
      class:bg-muted={settings.rightPaneOpen}
      title={settings.rightPaneOpen ? "收合檢視器（Ctrl+Shift+\）" : "展開檢視器（Ctrl+Shift+\）"}
      aria-pressed={settings.rightPaneOpen}
      onclick={() => settings.toggleRightPane()}
    >
      <PanelRight class="size-4" />
    </button>
  </header>

  <MessageList />
  <Composer />
</main>
