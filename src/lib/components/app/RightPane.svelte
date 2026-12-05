<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import { settings } from "$lib/settings.svelte.js";
</script>

<!-- 右欄：檔案 diff / 完整內容檢視（ADR-0006） -->
<aside class="flex min-h-0 w-96 shrink-0 flex-col border-l border-border bg-card text-card-foreground">
  <div
    class="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3 text-xs font-medium"
  >
    檢視器
    <button
      type="button"
      class="ml-auto rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      title="收合檢視器"
      onclick={() => settings.toggleRightPane(false)}
    >
      <X class="size-3.5" />
    </button>
  </div>
  <div class="min-h-0 flex-1 overflow-y-auto p-3 text-xs text-muted-foreground">
    之後這裡會是檔案 diff 與完整內容檢視。
  </div>
</aside>
