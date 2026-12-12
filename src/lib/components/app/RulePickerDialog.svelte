<script lang="ts">
  /**
   * 新會話的規則選單。
   *
   * 桌面版跑 `pi --mode rpc`，agentrule 擴展的 TUI overlay 不會出現
   * （`ctx.mode !== "tui"`），所以詢問搬到這裡畫；選完由 `rpcSession.start`
   * 把檔名交給 Rust，用環境變數傳給擴展注入。
   */
  import * as Dialog from "$lib/components/ui/dialog/index.js";
  import { agentRule } from "$lib/agentRule.svelte.js";
  import FileText from "@lucide/svelte/icons/file-text";
  import FileCheck2 from "@lucide/svelte/icons/file-check-2";

  /** Esc／點外面／按「用預設」都是同一個答案：不替換 */
  function cancel(): void {
    agentRule.choose(null);
  }
</script>

<Dialog.Root open={agentRule.pickerOpen} onOpenChange={(next) => !next && cancel()}>
  <Dialog.Content class="max-w-md gap-0 p-0">
    <Dialog.Header class="border-b border-border/60 px-4 py-3">
      <Dialog.Title class="text-sm">這次新會話要用哪份規則？</Dialog.Title>
      <Dialog.Description class="text-[11px]">
        選一份就取代全域 <span class="font-mono">AGENTS.md</span> 的位置；專案自己的
        AGENTS.md 照舊注入。按 <kbd class="rounded border border-border px-1">Esc</kbd>
        或用預設那一項，就是原本的行為。
      </Dialog.Description>
    </Dialog.Header>

    <div class="flex flex-col gap-1 p-2">
      <button
        type="button"
        class="flex items-center gap-2 rounded-md border border-border/60 px-2.5 py-2 text-left text-[12px] transition-colors hover:bg-accent hover:text-accent-foreground"
        onclick={cancel}
      >
        <FileCheck2 class="size-3.5 shrink-0" />
        <span class="min-w-0 flex-1">用預設的 AGENTS.md（不替換）</span>
        <span class="shrink-0 text-[10px] text-muted-foreground">Esc</span>
      </button>

      {#each agentRule.candidates as name (name)}
        <button
          type="button"
          class="flex items-center gap-2 rounded-md border border-border/60 px-2.5 py-2 text-left text-[12px] transition-colors hover:bg-accent hover:text-accent-foreground"
          onclick={() => agentRule.choose(name)}
        >
          <FileText class="size-3.5 shrink-0" />
          <span class="min-w-0 flex-1 truncate font-mono">{name}</span>
        </button>
      {/each}
    </div>
  </Dialog.Content>
</Dialog.Root>
