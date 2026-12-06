<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import Globe from "@lucide/svelte/icons/globe";
  import { tick } from "svelte";
  import * as Collapsible from "$lib/components/ui/collapsible/index.js";
  import { patchStat } from "$lib/diff.js";
  import { codeEnhance } from "$lib/highlight.js";
  import { isWebPage, rightPane } from "$lib/rightPane.svelte.js";
  import { renderMarkdown } from "$lib/markdown.js";
  import { rpc, type ChatItem } from "$lib/rpc.svelte.js";

  /**
   * 展開狀態：預設收成一行（跟參考畫面一樣），正在串流的那一則自動攤開，跑完就縮回去。
   * 手動點過就以使用者的選擇為準。
   */
  const openThinking = $state<Record<string, boolean>>({});

  function thinkingOpen(item: ChatItem): boolean {
    return openThinking[item.id] ?? item.streaming ?? false;
  }

  function setThinkingOpen(item: ChatItem, open: boolean): void {
    openThinking[item.id] = open;
  }

  /** 收成一行的時候顯示的第一行文字 */
  function thinkingPreview(text: string | undefined): string {
    const line =
      (text ?? "")
        .split("\n")
        .map((part) => part.trim())
        .find(Boolean) ?? "";
    return line.length > 120 ? `${line.slice(0, 120)}…` : line;
  }

  /** 訊息區的捲動容器：新內容進來要自動跟到最新 */
  let scroller = $state<HTMLDivElement | null>(null);
  /** 使用者往上捲就先不要搶他的畫面，回到接近底部才恢復跟隨 */
  let follow = $state(true);

  function onScroll(): void {
    const el = scroller;
    if (!el) return;
    follow = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
  }

  // 串流時 text／thinking 會一直長，這裡把「最後一則的長度」也當成依賴，
  // 長度變了就再貼回底部；使用者自己往上捲（follow = false）就不動。
  $effect(() => {
    const tail = rpc.items[rpc.items.length - 1];
    const tailLength = (tail?.text?.length ?? 0) + (tail?.thinking?.length ?? 0);
    void rpc.items.length;
    void tailLength;
    if (!follow) return;
    void tick().then(() => {
      const el = scroller;
      if (follow && el) el.scrollTop = el.scrollHeight;
    });
  });

  /** 工具卡上顯示的路徑：優先取 args.path，沒有就不顯示 */
  function toolPath(item: ChatItem): string | null {
    const raw = item.toolArgs?.path ?? item.toolArgs?.file_path;
    return typeof raw === "string" ? raw : null;
  }

  /** 工作區內的檔案才值得點開（bash 的 command 不算） */
  function canOpen(item: ChatItem): boolean {
    return Boolean(item.toolDetails?.patch) || toolPath(item) !== null;
  }

  /** agent 寫好的 .html：卡片上直接標「在側邊欄預覽」，點了看看實際畫面 */
  function previewable(item: ChatItem): boolean {
    const path = toolPath(item);
    return Boolean(path && isWebPage(path) && item.toolState !== "running");
  }

  function openTitle(item: ChatItem): string {
    if (previewable(item)) return "在側邊欄預覽";
    return canOpen(item) ? "在右欄開啟" : "這個工具沒有可檢視的檔案";
  }
</script>

<div
  bind:this={scroller}
  onscroll={onScroll}
  class="no-scrollbar min-h-0 flex-1 overflow-y-auto selectable px-4 py-3 text-sm"
>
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

  <div class="space-y-2.5">
    {#each rpc.items as item (item.id)}
      {#if item.role === "user"}
        <div class="flex justify-end">
          <div
            class="markdown max-w-[85%] break-words rounded-2xl bg-secondary px-3 py-2 text-secondary-foreground md:max-w-[70%]"
            use:codeEnhance
          >
            <!-- eslint-disable-next-line svelte/no-at-html-tags -- DOMPurify 已經洗過 -->
            {@html renderMarkdown(item.text)}
          </div>
        </div>
      {:else if item.role === "tool"}
        {@const path = toolPath(item)}
        {@const stat = patchStat(item.toolDetails?.patch)}
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-md px-1.5 py-1 text-left text-xs transition-colors {canOpen(
            item,
          )
            ? 'hover:bg-muted/50'
            : 'cursor-default'}"
          disabled={!canOpen(item)}
          title={openTitle(item)}
          onclick={() => void rightPane.openTool(item)}
        >
          <span
            class="size-1.5 shrink-0 rounded-full {item.toolState === 'running'
              ? 'bg-diff-add animate-pulse'
              : item.toolState === 'error'
                ? 'bg-diff-del'
                : 'bg-muted-foreground'}"
          ></span>
          <span class="shrink-0 font-mono">{item.toolName}</span>
          {#if path}
            <span class="truncate text-muted-foreground" title={path}>{path}</span>
            {#if previewable(item)}
              <span class="shrink-0 text-[10px] text-muted-foreground">在側邊欄預覽</span>
            {/if}
          {/if}
          {#if stat}
            <span class="ml-auto shrink-0 font-mono">
              <span class="text-diff-add">+{stat.added}</span>
              <span class="text-diff-del">−{stat.removed}</span>
            </span>
          {:else}
            <span class="ml-auto shrink-0 text-muted-foreground">
              {item.toolState === "running" ? "執行中" : item.toolState === "error" ? "失敗" : "完成"}
            </span>
          {/if}
          {#if canOpen(item)}
            {#if previewable(item)}
              <Globe class="size-3.5 shrink-0 text-muted-foreground" />
            {:else}
              <FileDiff class="size-3.5 shrink-0 text-muted-foreground" />
            {/if}
          {/if}
        </button>
      {:else if item.role === "assistant"}
        <div class="space-y-2">
          {#if item.thinking}
            <Collapsible.Root
              open={thinkingOpen(item)}
              onOpenChange={(open) => setThinkingOpen(item, open)}
            >
              <Collapsible.Trigger
                class="flex w-full items-center gap-1.5 rounded-md px-1.5 py-1 text-xs text-muted-foreground transition-colors hover:bg-muted/50 hover:text-foreground"
              >
                <ChevronRight
                  class="size-3.5 shrink-0 transition-transform {thinkingOpen(item) ? 'rotate-90' : ''}"
                />
                <span class="shrink-0">思考</span>
                {#if !thinkingOpen(item)}
                  <span class="truncate opacity-70">{thinkingPreview(item.thinking)}</span>
                {/if}
              </Collapsible.Trigger>
              <Collapsible.Content>
                <div
                  class="no-scrollbar max-h-64 overflow-y-auto py-1 pr-1.5 pl-6 text-xs whitespace-pre-wrap text-muted-foreground selectable"
                >
                  {item.thinking}
                </div>
              </Collapsible.Content>
            </Collapsible.Root>
          {/if}
          {#if item.text}
            <div
              class="markdown break-words leading-relaxed"
              class:text-muted-foreground={item.streaming}
              use:codeEnhance={item.streaming}
            >
              <!-- eslint-disable-next-line svelte/no-at-html-tags -- DOMPurify 已經洗過 -->
              {@html renderMarkdown(item.text)}<!--
             -->{#if item.streaming}<span class="animate-pulse">▌</span>{/if}
            </div>
          {/if}
        </div>
      {/if}
    {/each}
  </div>
</div>
