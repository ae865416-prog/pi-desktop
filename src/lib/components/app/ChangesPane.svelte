<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Code from "@lucide/svelte/icons/code";
  import FileText from "@lucide/svelte/icons/file-text";
  import PanelLeftClose from "@lucide/svelte/icons/panel-left-close";
  import PanelLeftOpen from "@lucide/svelte/icons/panel-left-open";
  import X from "@lucide/svelte/icons/x";
  import Collapsible from "$lib/components/ui/collapsible/collapsible.svelte";
  import CollapsibleContent from "$lib/components/ui/collapsible/collapsible-content.svelte";
  import CollapsibleTrigger from "$lib/components/ui/collapsible/collapsible-trigger.svelte";
  import { changes, LIST_COLUMN_WIDTH, type ViewMode } from "$lib/changes.svelte.js";
  import UnifiedDiff from "$lib/components/app/UnifiedDiff.svelte";
  import { mountViewer, type MountedViewer } from "$lib/codemirror.js";
  import { renderMarkdown } from "$lib/markdown.js";
  import type { DocEntry } from "$lib/operations.svelte.js";
  import { rightPane } from "$lib/rightPane.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  /**
   * 「變更」分頁（ADR-0012）：整輪會話交付的檔案，分**文檔／程式碼**兩堆。
   *
   * 版面三態（狀態放在 `changes` store，切分頁回來還在）：
   * 1. 檢視器關著 → 只有清單（窄側邊欄，兩個 Collapsible）
   * 2. 點一個檔 → 左窄欄清單 ＋ 右邊檢視器
   * 3. `[` 或左上角按鈕 → 清單收起來，檢視器滿版
   *
   * diff 用 `UnifiedDiff`（雙欄行號），純內容用 CodeMirror（程式碼）
   * 或 markdown 渲染（文檔：交接文件這樣才讀得下去）。
   */

  const current = $derived(changes.current);
  const payload = $derived(changes.currentPayload);
  const rows = $derived(payload?.diff?.sides.parsed ? payload.diff.sides.rows : null);
  /** 清單是不是窄欄（檢視器開著且沒收合） */
  const narrow = $derived(changes.open && changes.listOpen);

  /** 相對時間自己走，清單不動時「3 分鐘前」也要跟著變 */
  function baseName(path: string): string {
    const clean = path.replace(/\\/g, "/").replace(/\/+$/, "");
    return clean.slice(clean.lastIndexOf("/") + 1) || clean;
  }

  function setMode(mode: ViewMode): void {
    changes.mode = mode;
  }

  /** CodeMirror 唯讀檢視器（純內容模式的程式碼） */
  let host = $state<HTMLDivElement | null>(null);
  $effect(() => {
    const element = host;
    const file = current;
    const mode = changes.mode;
    const data = changes.path ? changes.payloads[changes.path] : undefined;
    if (!element || !file || mode !== "clean" || file.category === "doc") return;
    if (!data || !data.loaded || data.text === null) return;

    let alive = true;
    let viewer: MountedViewer | null = null;
    element.replaceChildren();
    const mount = async () => {
      const mounted = await mountViewer(element, file.path, data.text ?? "");
      if (!alive) {
        mounted.destroy();
        return;
      }
      viewer = mounted;
    };
    void mount();

    return () => {
      alive = false;
      viewer?.destroy();
      element.replaceChildren();
    };
  });

  /** 輸入框／CodeMirror 裡打字時不要搶按鍵 */
  function isEditable(target: EventTarget | null): boolean {
    const element = target as HTMLElement | null;
    if (!element || !element.tagName) return false;
    const tag = element.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
    return element.isContentEditable || !!element.closest(".cm-editor");
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    if (isEditable(event.target)) return;
    // 只有這個分頁在前景時才吃快捷鍵
    if (!settings.rightPaneOpen || rightPane.tab !== "ops") return;

    switch (event.key) {
      case "j":
      case "J":
      case "ArrowDown":
        if (changes.files.length === 0) return;
        event.preventDefault();
        changes.step(1);
        break;
      case "k":
      case "K":
      case "ArrowUp":
        if (changes.files.length === 0) return;
        event.preventDefault();
        changes.step(-1);
        break;
      case "v":
      case "V":
        if (!changes.open) return;
        event.preventDefault();
        changes.toggleMode();
        break;
      case "[":
        if (!changes.open) return;
        event.preventDefault();
        changes.toggleList();
        break;
      case "Escape":
        if (!changes.open) return;
        event.preventDefault();
        changes.close();
        break;
      default:
        break;
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#snippet fileRow(file: DocEntry)}
  {@const active = changes.path === file.path}
  <button
    type="button"
    class="group flex w-full items-center gap-1 rounded px-1.5 py-0.5 text-left text-[11px] transition-colors {active
      ? 'bg-muted text-foreground'
      : 'text-muted-foreground hover:bg-muted/60 hover:text-foreground'}"
    title={file.path}
    onclick={() => changes.select(file.path)}
  >
    <span class="min-w-0 flex-1 truncate font-mono">{baseName(file.path)}</span>
    <span
      class="shrink-0 rounded-sm px-1 py-px text-[9px] leading-none font-medium {file.status === 'added'
        ? 'bg-emerald-500/15 text-emerald-500'
        : 'bg-amber-500/15 text-amber-500'}"
      title={file.status === "added" ? "新增" : "修改"}
    >
      {file.status === "added" ? "A" : "M"}
    </span>
    {#if !narrow}
      <span class="w-8 shrink-0 text-right tabular-nums text-[10px] text-diff-add">+{file.added}</span>
      <span class="w-8 shrink-0 text-right tabular-nums text-[10px] text-diff-del">−{file.removed}</span>
    {/if}
  </button>
{/snippet}

<div class="absolute inset-0 flex min-h-0 min-w-0">
  <!-- 左側清單：狀態 1 全寬；狀態 2 窄欄；狀態 3 收合成 0（寬度有過渡） -->
  <div
    class="flex min-h-0 flex-col overflow-hidden {narrow
      ? 'shrink-0 border-r border-border'
      : changes.open
        ? 'shrink-0'
        : 'min-w-0 flex-1'}"
    style:width={changes.open ? (narrow ? `min(${LIST_COLUMN_WIDTH}px, 40%)` : "0px") : undefined}
    style:transition="width 200ms ease-out"
  >
    <div
      class="flex h-8 shrink-0 items-center gap-1.5 border-b border-border px-2 text-[10px] text-muted-foreground"
    >
      {#if changes.open}
        <button
          type="button"
          class="shrink-0 rounded p-0.5 transition-colors hover:bg-muted hover:text-foreground"
          title="收起清單 ([)"
          onclick={() => changes.toggleList()}
        >
          <PanelLeftClose class="size-3.5" />
        </button>
      {/if}
      <span class="truncate">整輪交付 {changes.totals.files} 個檔</span>
      <span class="ml-auto shrink-0 tabular-nums text-diff-add">+{changes.totals.added}</span>
      <span class="shrink-0 tabular-nums text-diff-del">−{changes.totals.removed}</span>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto px-1 py-1.5">
      {#if changes.files.length === 0}
        <p class="px-2 py-3 text-[11px] leading-relaxed text-muted-foreground">
          這一輪還沒建立或修改任何檔案。agent 開始寫檔就會列在這裡。
        </p>
      {:else}
        <Collapsible bind:open={changes.docsOpen}>
          <CollapsibleTrigger
            class="flex w-full items-center gap-1 rounded px-1.5 py-1 text-[11px] font-medium transition-colors hover:bg-muted/60"
          >
            {#if changes.docsOpen}
              <ChevronDown class="size-3 shrink-0 opacity-70" />
            {:else}
              <ChevronRight class="size-3 shrink-0 opacity-70" />
            {/if}
            <FileText class="size-3 shrink-0 opacity-70" />
            <span class="truncate">文件與規格</span>
            <span class="shrink-0 tabular-nums text-muted-foreground">({changes.docs.length})</span>
          </CollapsibleTrigger>
          <CollapsibleContent>
            {#each changes.docs as file (file.path)}
              {@render fileRow(file)}
            {/each}
          </CollapsibleContent>
        </Collapsible>

        <Collapsible bind:open={changes.codeOpen}>
          <CollapsibleTrigger
            class="flex w-full items-center gap-1 rounded px-1.5 py-1 text-[11px] font-medium transition-colors hover:bg-muted/60"
          >
            {#if changes.codeOpen}
              <ChevronDown class="size-3 shrink-0 opacity-70" />
            {:else}
              <ChevronRight class="size-3 shrink-0 opacity-70" />
            {/if}
            <Code class="size-3 shrink-0 opacity-70" />
            <span class="truncate">程式碼變更</span>
            <span class="shrink-0 tabular-nums text-muted-foreground">({changes.code.length})</span>
          </CollapsibleTrigger>
          <CollapsibleContent>
            {#each changes.code as file (file.path)}
              {@render fileRow(file)}
            {/each}
          </CollapsibleContent>
        </Collapsible>

        {#if changes.open}
          <p class="mt-1.5 px-1.5 text-[10px] leading-relaxed text-muted-foreground">
            J／K 換檔 · V 切換 diff · [ 收合清單 · Esc 關閉
          </p>
        {/if}
      {/if}
    </div>
  </div>

  <!-- 右側檢視器（狀態 2／3） -->
  {#if changes.open}
    <div class="flex min-h-0 min-w-0 flex-1 flex-col">
      <!-- 工具列：收合清單｜檔名＋分類｜Diff/內容｜關閉 -->
      <div class="flex h-8 shrink-0 items-center gap-1.5 border-b border-border px-1.5 text-[11px]">
        <button
          type="button"
          class="shrink-0 rounded p-0.5 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          title={changes.listOpen ? "收起清單 ([)" : "展開清單 ([)"}
          onclick={() => changes.toggleList()}
        >
          {#if changes.listOpen}
            <PanelLeftClose class="size-3.5" />
          {:else}
            <PanelLeftOpen class="size-3.5" />
          {/if}
        </button>
        <span class="min-w-0 flex-1 truncate font-mono text-muted-foreground" title={current?.path}>
          {current?.path ?? "—"}
        </span>
        {#if current}
          <span
            class="shrink-0 rounded-sm px-1 py-px text-[9px] leading-none {current.category === 'doc'
              ? 'bg-sky-500/15 text-sky-500'
              : 'bg-violet-500/15 text-violet-500'}"
          >
            {current.category === "doc" ? "文檔" : "程式碼"}
          </span>
          <span
            class="shrink-0 rounded-sm px-1 py-px text-[9px] leading-none font-medium {current.status ===
            'added'
              ? 'bg-emerald-500/15 text-emerald-500'
              : 'bg-amber-500/15 text-amber-500'}"
          >
            {current.status === "added" ? "A" : "M"}
          </span>
        {/if}
        <div class="ml-auto flex shrink-0 items-center gap-0.5">
          <div class="flex items-center rounded-md border border-border p-px">
            <button
              type="button"
              class="rounded-sm px-1.5 py-0.5 text-[10px] transition-colors {changes.mode === 'diff'
                ? 'bg-muted font-medium text-foreground'
                : 'text-muted-foreground hover:text-foreground'}"
              title="看紅綠差異 (V)"
              aria-pressed={changes.mode === "diff"}
              onclick={() => setMode("diff")}
            >
              Diff
            </button>
            <button
              type="button"
              class="rounded-sm px-1.5 py-0.5 text-[10px] transition-colors {changes.mode === 'clean'
                ? 'bg-muted font-medium text-foreground'
                : 'text-muted-foreground hover:text-foreground'}"
              title="看純內容 (V)"
              aria-pressed={changes.mode === "clean"}
              onclick={() => setMode("clean")}
            >
              內容
            </button>
          </div>
          <button
            type="button"
            class="rounded p-0.5 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
            title="關閉檢視器 (Esc)"
            onclick={() => changes.close()}
          >
            <X class="size-3.5" />
          </button>
        </div>
      </div>

      <div class="relative min-h-0 min-w-0 flex-1">
        {#if !current}
          <div class="p-3 text-[11px] leading-relaxed text-muted-foreground">
            這個檔案已經不在交付清單裡了（可能被還原或改回原樣）。
          </div>
        {:else if payload?.loading}
          <div class="p-3 text-[11px] text-muted-foreground">載入中…</div>
        {:else if changes.mode === "diff"}
          {#if rows}
            <div class="absolute inset-0 flex min-h-0 min-w-0 flex-col">
              {#if payload?.diffNote}
                <div
                  class="shrink-0 border-b border-border bg-muted/40 px-2 py-1 text-[10px] leading-snug text-muted-foreground"
                >
                  {payload.diffNote}
                </div>
              {/if}
              <div class="relative min-h-0 flex-1">
                <UnifiedDiff {rows} focusLine={payload?.diff?.sides.firstChangedLine ?? null} />
              </div>
            </div>
          {:else if payload?.diff && !payload.diff.sides.parsed}
            <pre
              class="absolute inset-0 overflow-auto p-3 font-mono text-[11px] whitespace-pre-wrap text-muted-foreground">{payload.diff
                .patch}</pre>
          {:else}
            <div class="p-3 text-[11px] leading-relaxed text-muted-foreground">
              {payload?.diffNote ?? "這個檔案沒有可顯示的差異，切到「內容」看完整檔案。"}
            </div>
          {/if}
        {:else if payload?.error && payload.text === null}
          <div class="p-3 text-[11px] leading-relaxed text-destructive">{payload.error}</div>
        {:else if current.category === "doc"}
          <div class="absolute inset-0 overflow-y-auto px-3 py-2">
            <div class="markdown text-[12px]">
              <!-- eslint-disable-next-line svelte/no-at-html-tags -- DOMPurify 已經洗過 -->
              {@html renderMarkdown(payload?.text ?? "")}
            </div>
          </div>
        {:else}
          <div class="absolute inset-0" bind:this={host}></div>
        {/if}

        {#if payload?.truncated && changes.mode === "clean"}
          <div
            class="absolute inset-x-0 bottom-0 border-t border-border bg-card px-2 py-1 text-[10px] text-muted-foreground"
          >
            檔案太大，只顯示前面 2 MB。
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>
