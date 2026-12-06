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
    // 不換行的空白用 nbsp，不然 HTML 會把它吃掉、欄位看起來像沒對齊
    context: "\u00a0",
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
      <!--
        四個欄位固定順序：舊行號│新行號│符號│程式碼。
        欄寬用 `w-10 pr-2` 自己撐（不靠 gap），`+`／`-` 才會全部落在同一條垂直線上；
        `items-start` 讓長行折成多行時，行號與符號都貼齊該段程式碼的**第一行**。
      -->
      <div
        class="flex items-start px-2 {rowTone[row.kind]}"
        data-new={row.newNo ?? undefined}
      >
        <span
          class="w-10 shrink-0 pr-2 text-right tabular-nums select-none {gutterTone[row.kind]}"
          >{row.oldNo ?? ""}</span
        >
        <span
          class="w-10 shrink-0 pr-2 text-right tabular-nums select-none {gutterTone[row.kind]}"
          >{row.newNo ?? ""}</span
        >
        <span class="w-5 shrink-0 text-center select-none {gutterTone[row.kind]}"
          >{marker[row.kind]}</span
        >
        <span class="min-w-0 flex-1 whitespace-pre-wrap break-all">{row.text || "\u00a0"}</span>
      </div>
    {/if}
  {/each}
</div>
