<script lang="ts">
  import type { UnifiedRow } from "$lib/diff.js";

  /**
   * 單欄（unified）diff：左邊兩欄行號（舊│新）＋中間 `+`／`-` 記號＋程式碼。
   *
   * 兩個重點：
   * 1. 行號是兩欄各自獨立的計數（`parseUnifiedPatch` 就算好了）：context 兩邊都有、
   *    刪除行只有舊的、新增行只有新的 —— 不要拿「第幾行」去湊，會跳號。
   * 2. 長行自動折行時用 `items-start` 靠上對齊：程式碼折成三行，行號仍黏在**第一行**，
   *    不會垂直居中飄到中間。
   *
   * 不用 CodeMirror 是因為它的 unified 檢視只有單一 gutter（新檔行號），做不到雙欄。
   */
  let {
    rows,
    initialScrollTop = 0,
    /** 沒有記住的捲動位置時，先跳到第一個變更行（新檔行號） */
    focusLine = null,
    onscroll,
  }: {
    rows: UnifiedRow[];
    initialScrollTop?: number;
    focusLine?: number | null;
    onscroll?: (top: number) => void;
  } = $props();

  let scroller = $state<HTMLDivElement | null>(null);

  export function getScrollTop(): number {
    return scroller?.scrollTop ?? 0;
  }

  export function setScrollTop(top: number): void {
    if (scroller) scroller.scrollTop = top;
  }

  $effect(() => {
    const el = scroller;
    if (!el) return;
    if (initialScrollTop > 0) {
      el.scrollTop = initialScrollTop;
      return;
    }
    if (focusLine && focusLine > 0) {
      // 別直接 scrollIntoView（會把整頁捲走），算相對位置就好
      const target = el.querySelector<HTMLElement>(`[data-new="${focusLine}"]`);
      if (target) el.scrollTop = Math.max(0, target.offsetTop - el.clientHeight / 3);
    }
  });

  const rowTone: Record<UnifiedRow["kind"], string> = {
    context: "",
    add: "bg-diff-add/12",
    remove: "bg-diff-del/12",
    gap: "",
  };

  const gutterTone: Record<UnifiedRow["kind"], string> = {
    context: "text-muted-foreground/60",
    add: "text-diff-add/80",
    remove: "text-diff-del/80",
    gap: "text-muted-foreground/60",
  };

  const marker: Record<UnifiedRow["kind"], string> = {
    context: " ",
    add: "+",
    remove: "-",
    gap: "",
  };
</script>

<div
  bind:this={scroller}
  onscroll={() => onscroll?.(scroller?.scrollTop ?? 0)}
  class="absolute inset-0 overflow-auto font-mono text-[11px] leading-[1.55] select-text"
>
  {#each rows as row, index (index)}
    {#if row.kind === "gap"}
      <div class="flex items-center gap-2 px-2 py-1 text-[10px] text-muted-foreground/70 select-none">
        <span class="h-px flex-1 bg-border"></span>
        <span class="tabular-nums">
          {row.skipped === null || row.skipped === undefined
            ? "⋯ 略過未變更的行"
            : `⋯ 略過 ${row.skipped} 行`}
        </span>
        <span class="h-px flex-1 bg-border"></span>
      </div>
    {:else}
      <!-- items-start：折行時行號貼齊該段程式碼的第一行 -->
      <div
        class="flex items-start gap-1.5 px-2 {rowTone[row.kind]}"
        data-new={row.newNo ?? undefined}
      >
        <span
          class="w-9 shrink-0 text-right tabular-nums select-none {gutterTone[row.kind]}"
          >{row.oldNo ?? ""}</span
        >
        <span
          class="w-9 shrink-0 text-right tabular-nums select-none {gutterTone[row.kind]}"
          >{row.newNo ?? ""}</span
        >
        <span class="w-2 shrink-0 text-center select-none {gutterTone[row.kind]}"
          >{marker[row.kind]}</span
        >
        <span class="min-w-0 flex-1 whitespace-pre-wrap break-all">{row.text || " "}</span>
      </div>
    {/if}
  {/each}
</div>
