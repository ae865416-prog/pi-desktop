<script lang="ts">
  import { toasts } from "$lib/toast.svelte.js";

  /**
   * Toast 容器：固定在右下角，`pointer-events-none` 不擋下面的操作。
   * 訊息來源只有 `toasts.show()`（複製路徑這種一次性回饋）。
   */
</script>

{#if toasts.items.length > 0}
  <div
    class="pointer-events-none fixed right-3 bottom-3 z-[100] flex flex-col items-end gap-1.5"
    role="status"
    aria-live="polite"
  >
    {#each toasts.items as item (item.id)}
      <div
        class="pointer-events-auto max-w-[min(72vw,360px)] rounded-md border border-border bg-card px-2.5 py-1.5 font-mono text-[11px] leading-snug break-all shadow-lg {item.kind ===
        'error'
          ? 'text-destructive'
          : 'text-card-foreground'}"
      >
        {item.text}
      </div>
    {/each}
  </div>
{/if}
