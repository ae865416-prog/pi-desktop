<script lang="ts">
  import Composer from "$lib/components/app/Composer.svelte";
  import MessageList from "$lib/components/app/MessageList.svelte";
  import { rpc } from "$lib/rpc.svelte.js";
</script>

<main class="flex min-h-0 min-w-0 flex-1 flex-col">
  <header class="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
    <span class="truncate text-sm font-medium">新會話</span>
    <span class="ml-auto flex items-center gap-2 text-xs text-muted-foreground">
      {#if rpc.model}<span class="truncate">{rpc.model}</span>{/if}
      {#if rpc.thinkingLevel}<span class="rounded bg-muted px-1.5 py-0.5">{rpc.thinkingLevel}</span
        >{/if}
      {#if rpc.running}
        <span class="text-diff-add">{rpc.streaming ? "執行中…" : "待命"}</span>
      {:else}
        <span>未連線</span>
      {/if}
    </span>
  </header>

  <MessageList />
  <Composer />
</main>
