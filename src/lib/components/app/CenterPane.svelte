<script lang="ts">
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import Composer from "$lib/components/app/Composer.svelte";
  import MessageList from "$lib/components/app/MessageList.svelte";
  import { rpc } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";
</script>

<main class="flex min-h-0 min-w-0 flex-1 flex-col bg-sidebar">
  <header class="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
    <span class="truncate text-sm font-medium">新會話</span>
    <span class="ml-auto flex items-center gap-2 text-xs text-muted-foreground">
      {#if rpc.running}
        <span class="text-diff-add">{rpc.streaming ? "執行中…" : "待命"}</span>
      {:else}
        <span>未連線</span>
      {/if}
    </span>
    <button
      type="button"
      class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      class:bg-muted={settings.rightPaneOpen}
      title={settings.rightPaneOpen ? "收合檢視器" : "展開檢視器"}
      aria-pressed={settings.rightPaneOpen}
      onclick={() => settings.toggleRightPane()}
    >
      <PanelRight class="size-4" />
    </button>
  </header>

  <MessageList />
  <Composer />
</main>
