<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import * as Collapsible from "$lib/components/ui/collapsible/index.js";
  import { rpc } from "$lib/rpc.svelte.js";

  let openThinking = $state(true);
</script>

<div class="min-h-0 flex-1 overflow-y-auto selectable px-4 py-3 text-sm">
  {#if !rpc.items.length && !rpc.error}
    <p class="text-muted-foreground">
      綁定工作區後按「新會話」，這裡會顯示 agent 的訊息、思考與工具呼叫。
    </p>
  {/if}

  {#if rpc.error}
    <div class="mb-3 rounded-lg border border-destructive/40 px-3 py-2 text-xs text-destructive">
      {rpc.error}
    </div>
  {/if}

  <div class="space-y-3">
    {#each rpc.items as item (item.id)}
      {#if item.role === "user"}
        <div class="flex justify-end">
          <div class="max-w-[85%] break-words rounded-lg bg-primary px-3 py-2 text-primary-foreground">
            {item.text}
          </div>
        </div>
      {:else if item.role === "tool"}
        <div class="flex items-center gap-2 rounded-lg border border-border px-3 py-2 text-xs">
          <span
            class="size-1.5 rounded-full {item.toolState === 'running'
              ? 'bg-diff-add animate-pulse'
              : item.toolState === 'error'
                ? 'bg-diff-del'
                : 'bg-muted-foreground'}"
          ></span>
          <span class="font-mono">{item.toolName}</span>
          <span class="text-muted-foreground">
            {item.toolState === "running" ? "執行中" : item.toolState === "error" ? "失敗" : "完成"}
          </span>
        </div>
      {:else if item.role === "assistant"}
        <div class="space-y-2">
          {#if item.thinking}
            <Collapsible.Root bind:open={openThinking} class="rounded-lg border border-border">
              <Collapsible.Trigger
                class="flex w-full items-center gap-1.5 px-3 py-2 text-xs text-muted-foreground hover:text-foreground"
              >
                <ChevronRight class="size-3.5 transition-transform {openThinking ? 'rotate-90' : ''}" />
                思考
              </Collapsible.Trigger>
              <Collapsible.Content>
                <div
                  class="max-h-64 overflow-y-auto border-t border-border px-3 py-2 text-xs whitespace-pre-wrap text-muted-foreground"
                >
                  {item.thinking}
                </div>
              </Collapsible.Content>
            </Collapsible.Root>
          {/if}
          {#if item.text}
            <div
              class="whitespace-pre-wrap break-words leading-relaxed"
              class:text-muted-foreground={item.streaming}
            >
              {item.text}{#if item.streaming}<span class="animate-pulse">▌</span>{/if}
            </div>
          {/if}
        </div>
      {/if}
    {/each}
  </div>
</div>
