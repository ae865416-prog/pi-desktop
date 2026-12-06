<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import Globe from "@lucide/svelte/icons/globe";
  import Bug from "@lucide/svelte/icons/bug";
  import FolderTree from "@lucide/svelte/icons/folder-tree";
  import Layers from "@lucide/svelte/icons/layers";
  import Loader2 from "@lucide/svelte/icons/loader-2";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import { tick } from "svelte";
  import * as Collapsible from "$lib/components/ui/collapsible/index.js";
  import { composer } from "$lib/composer.svelte.js";
  import { viewport } from "$lib/viewport.svelte.js";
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

  /** 思考折疊標題列：還在跑就是「思考中…」，跑完才結算成秒數 */
  function thinkingLabel(item: ChatItem): string {
    if (item.thinkMs !== undefined) return `已思考 ${(item.thinkMs / 1000).toFixed(1)} 秒`;
    if (item.streaming) return "思考中…";
    return "思考";
  }

  /** 佔位泡泡的等待秒數（每 100ms 跳一次，才有「有在動」的感覺） */
  let nowMs = $state(Date.now());

  $effect(() => {
    const waiting = rpc.items.some((item) => item.pending);
    if (!waiting) return;
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 100);
    return () => clearInterval(timer);
  });

  function waitLabel(item: ChatItem): string {
    const seconds = Math.max(0, (nowMs - (item.pendingSince ?? nowMs)) / 1000);
    return seconds >= 0.1 ? ` ${seconds.toFixed(1)}s` : "";
  }

  /** 空白會話的快捷建議：點一下直接填進 Composer，不用自己打 */
  const SUGGESTIONS = [
    { icon: FolderTree, title: "檢查目錄結構", text: "檢查目前工作區目錄結構" },
    { icon: Bug, title: "分析錯誤日誌", text: "分析最近一次錯誤日誌" },
    { icon: Layers, title: "總結技術架構", text: "總結專案技術架構" },
    { icon: Sparkles, title: "建立新模組", text: "協助建立新功能模組" },
  ];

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
  class="flex min-h-0 flex-1 flex-col overflow-y-auto selectable py-3 text-sm"
>
  {#if !rpc.items.length && !rpc.error}
    <!-- 空白會話：水平＋垂直都穩穩置中（取代原本貼在頂端又偏左的那行小字） -->
    <div class="flex flex-1 flex-col items-center justify-center px-3 py-8">
      <div class="mx-auto w-full max-w-[clamp(680px,65vw,900px)] {viewport.narrow ? 'px-3' : 'px-6'}">
        <div class="mb-6 text-center">
          <h1 class="text-lg font-semibold tracking-tight">PiDesktop</h1>
          <p class="mt-1.5 text-xs text-muted-foreground">
            設定工作區後開始對話，這裡將即時顯示思考過程與工具呼叫
          </p>
        </div>
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {#each SUGGESTIONS as suggestion (suggestion.text)}
            {@const Icon = suggestion.icon}
            <button
              type="button"
              class="rounded-xl border border-border bg-card/60 p-3.5 text-left transition-colors hover:bg-card"
              onclick={() => composer.fill(suggestion.text)}
            >
              <div class="flex items-center gap-2 text-xs font-medium">
                <Icon class="size-3.5 shrink-0 text-muted-foreground" />
                <span>{suggestion.title}</span>
              </div>
              <p class="mt-1 text-[11px] leading-snug text-muted-foreground">{suggestion.text}</p>
            </button>
          {/each}
        </div>
      </div>
    </div>
  {:else}
  <!-- 內層鎖閱讀行寬：4K 150%（2560px）時停在 900px 置中，1080p 開雙側欄縮到 680–780px -->
  <div class="mx-auto w-full max-w-[clamp(680px,65vw,900px)] {viewport.narrow ? 'px-3' : 'px-6'}">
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
            {#if item.pending}
              <!-- 送出當下的佔位：還沒吐任何字就先給回饋，免得使用者以為沒送到 -->
              <div
                class="inline-flex items-center gap-2 rounded-2xl border border-border/60 bg-card/60 px-3 py-2 text-xs text-muted-foreground"
              >
                <span class="flex items-end gap-0.5">
                  <span class="thinking-dot size-1 rounded-full bg-muted-foreground"></span>
                  <span class="thinking-dot size-1 rounded-full bg-muted-foreground"></span>
                  <span class="thinking-dot size-1 rounded-full bg-muted-foreground"></span>
                </span>
                <span>正在連線並思考中{waitLabel(item)}</span>
              </div>
            {/if}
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
                  <span class="shrink-0">{thinkingLabel(item)}</span>
                  {#if item.streaming && item.thinkMs === undefined}
                    <Loader2 class="size-3.5 shrink-0 animate-spin opacity-70" />
                  {/if}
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
  {/if}
</div>

<style>
  /* 佔位泡泡的呼吸點點：用 CSS 做就不用為動畫多跑 JS */
  .thinking-dot {
    animation: thinking-dot-pulse 1.2s ease-in-out infinite;
  }

  .thinking-dot:nth-child(2) {
    animation-delay: 0.15s;
  }

  .thinking-dot:nth-child(3) {
    animation-delay: 0.3s;
  }

  @keyframes thinking-dot-pulse {
    0%,
    80%,
    100% {
      opacity: 0.25;
      transform: translateY(0);
    }
    40% {
      opacity: 1;
      transform: translateY(-2px);
    }
  }
</style>
