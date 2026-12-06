<script lang="ts">
  import ArrowUpRight from "@lucide/svelte/icons/arrow-up-right";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import PanelRightClose from "@lucide/svelte/icons/panel-right-close";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import X from "@lucide/svelte/icons/x";
  import { mountMerge, mountViewer, type MountedViewer } from "$lib/codemirror.js";
  import UnifiedDiff from "$lib/components/app/UnifiedDiff.svelte";
  import { gitChanges } from "$lib/gitChanges.svelte.js";
  import { rightPane, SPLIT_DIFF_MIN_WIDTH, type PreviewPage } from "$lib/rightPane.svelte.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import { MAX_RIGHT_PANE_WIDTH, MIN_RIGHT_PANE_WIDTH, settings } from "$lib/settings.svelte.js";

  /** CodeMirror 掛載點：內容一變就把舊實例收掉重掛（唯讀，不用同步狀態） */
  let host = $state<HTMLElement | null>(null);
  /** 內容區實測寬度（ResizeObserver）：右欄拖寬拖窄時決定 diff 用單欄或並排 */
  let contentWidth = $state(0);
  let contentBox = $state<HTMLElement | null>(null);

  /** 切單欄／並排會重掛檢視器，記一下捲到哪才不會每次都跳回頂端 */
  let lastScroll = 0;
  let lastScrollKey = "";
  /** 單欄 diff 不是 CodeMirror（要雙欄行號），所以自己接 scroll 事件記位置（見 onUnifiedScroll） */
  /** 單欄 diff 開著時即時記住捲到哪（換檔／切換模式回来用） */
  function onUnifiedScroll(top: number): void {
    lastScroll = top;
    lastScrollKey = scrollKey;
  }
  const scrollKey = $derived(
    `${rightPane.tab}|${rightPane.tab === "diff" ? (rightPane.diff?.path ?? "") : (rightPane.file?.path ?? "")}`,
  );
  /** 上次這個檔案捲到哪；沒有就走「跳到第一個變更行」（不設 $state，避免每滾一下就重跑 props） */
  function resumeScroll(): number {
    return lastScrollKey === scrollKey ? lastScroll : 0;
  }

  $effect(() => {
    const el = contentBox;
    if (!el) return;
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width ?? 0;
      if (width > 0) contentWidth = width;
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  /** 目前要用哪種 diff：使用者按過就聽他的，否則看欄寬 */
  const diffSplit = $derived(
    rightPane.diffMode === "auto"
      ? contentWidth >= SPLIT_DIFF_MIN_WIDTH
      : rightPane.diffMode === "split",
  );
  const diffModeLabel = $derived(
    rightPane.diffMode === "auto" ? "自動" : rightPane.diffMode === "split" ? "並排" : "單欄",
  );

  /** 窄視窗（< 820px）時外層是 Sheet 抽屜：自己不佔版面寬度，也不畫分隔線 */
  let { overlay = false }: { overlay?: boolean } = $props();

  /** patch 解析不出來時退回純文字，不要硬塞進 MergeView */
  const plainPatch = $derived(
    rightPane.tab === "diff" && rightPane.diff && !rightPane.diff.sides.parsed
      ? rightPane.diff.patch
      : null,
  );

  /**
   * 預覽頁要跑在 `srcdoc` 裡，文件 URL 變成 `about:srcdoc`（Tauri 當遠端 origin，
   * IPC 一律被 ACL 擋掉）；相對資源靠 `<base href>` 指回 `pi-file://` 子資源協定，
   * CSP 再把對外網路切掉。細節見 `src-tauri/src/preview.rs` 開頭。
   */
  function buildSrcdoc(page: PreviewPage): string {
    const { origin, baseUrl, text } = page;
    const csp = [
      "default-src 'none'",
      `img-src ${origin} data: blob:`,
      `style-src 'unsafe-inline' ${origin}`,
      `font-src ${origin} data:`,
      `media-src ${origin} data: blob:`,
      `script-src 'unsafe-inline' ${origin}`,
      "connect-src 'none'",
      "frame-src 'none'",
      "form-action 'none'",
      `base-uri ${origin}`,
    ].join("; ");
    const head =
      `<meta charset="utf-8">` +
      `<meta http-equiv="Content-Security-Policy" content="${csp}">` +
      `<base href="${baseUrl}">`;

    if (/<head[^>]*>/i.test(text)) return text.replace(/<head[^>]*>/i, (match) => `${match}${head}`);
    if (/<html[^>]*>/i.test(text)) {
      return text.replace(/<html[^>]*>/i, (match) => `${match}<head>${head}</head>`);
    }
    return `<!doctype html><html><head>${head}</head><body>${text}</body></html>`;
  }

  const srcdoc = $derived(rightPane.preview ? buildSrcdoc(rightPane.preview) : null);

  /** 單欄 diff 走自己的 HTML 渲染（要雙欄行號），不用 CodeMirror */
  const unifiedRows = $derived(
    rightPane.tab === "diff" && rightPane.diff && rightPane.diff.sides.parsed && !diffSplit
      ? rightPane.diff.sides.rows
      : null,
  );

  /**
   * 「更變」分頁開著就每 4 秒自己重抓：agent 改完檔不用使用者手動按重新整理，
   * 也不會因為忘了刷新而看起來像「清單壞掉」。
   */
  $effect(() => {
    if (rightPane.tab !== "changes") return;
    void rpc.cwd;
    void gitChanges.refresh();
    const timer = setInterval(() => void gitChanges.refresh(), 4000);
    return () => clearInterval(timer);
  });

  $effect(() => {
    const element = host;
    const tab = rightPane.tab;
    const file = rightPane.file;
    const diff = rightPane.diff;
    // 單欄 diff 由 <UnifiedDiff> 自己管，這裡不碰
    const htmlUnified = unifiedRows !== null;
    if (!element || htmlUnified) return;

    let alive = true;
    let viewer: MountedViewer | null = null;
    element.replaceChildren();

    // 同一個檔案切換單欄／並排時接續捲動位置；換檔案就從頭（或跳到第一個變更）
    const key = `${tab}|${tab === "diff" ? (diff?.path ?? "") : (file?.path ?? "")}`;
    const resumeAt = lastScrollKey === key ? lastScroll : 0;

    const mount = async () => {
      if (tab === "diff" && diff && diff.sides.parsed) {
        viewer = await mountMerge(
          element,
          diff.path,
          diff.sides.oldText,
          diff.sides.newText,
          resumeAt > 0 ? undefined : (diff.sides.firstChangedLine ?? undefined),
        );
      } else if (tab === "file" && file) {
        viewer = await mountViewer(element, file.path, file.text);
      }
      if (!alive) {
        viewer?.destroy();
        viewer = null;
        return;
      }
      if (resumeAt > 0) viewer?.setScrollTop(resumeAt);
    };
    void mount();

    return () => {
      alive = false;
      lastScroll = viewer?.getScrollTop() ?? 0;
      lastScrollKey = key;
      viewer?.destroy();
      element.replaceChildren();
    };
  });

  /** 拖左邊界調寬（px，240–520；拖過就固定，沒拖過跟 clamp 流體縮放） */
  function startResize(event: PointerEvent): void {
    event.preventDefault();
    const target = event.currentTarget as HTMLElement;
    target.setPointerCapture(event.pointerId);
    // 拖的瞬間先把流體寬度換成實際 px，不然游標還沒動版面就先跳一下
    settings.setRightPaneWidth((target.parentElement?.getBoundingClientRect().width ?? 0) || window.innerWidth - event.clientX);

    const move = (e: PointerEvent) => settings.setRightPaneWidth(window.innerWidth - e.clientX);
    const up = () => {
      target.releasePointerCapture?.(event.pointerId);
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
      target.removeEventListener("pointercancel", up);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
    target.addEventListener("pointercancel", up);
  }

  function submitAddress(event: SubmitEvent): void {
    event.preventDefault();
    void rightPane.openAddress();
  }

  function formatSize(bytes: number): string {
    if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${bytes} B`;
  }

  /** 變更清單的代號顏色（M 一般、A 新增、D 刪除、? 未追蹤） */
  function codeTone(code: string): string {
    if (code.includes("D")) return "text-destructive";
    if (code.includes("?") || code.includes("A")) return "text-foreground";
    return "text-muted-foreground";
  }

  const title = $derived.by(() => {
    if (rightPane.tab === "diff") return rightPane.diff?.path ?? "";
    if (rightPane.tab === "browser") return rightPane.preview?.path ?? "";
    if (rightPane.tab === "changes") return "";
    return rightPane.file?.path ?? "";
  });
</script>

<!-- 右欄：文件／diff／瀏覽器（ADR-0006） -->
<aside
  class="relative flex min-h-0 min-w-0 flex-col bg-card text-card-foreground {overlay
    ? 'h-full w-full border-0'
    : 'shrink-0 border-l border-border'}"
  style:width={overlay ? undefined : settings.rightPaneCssWidth}
>
  {#if !overlay}
  <!-- 左邊界：可拖寬（280–640px，雙擊回到流體寬度） -->
  <div
    class="absolute inset-y-0 left-0 z-10 w-1 cursor-col-resize transition-colors hover:bg-primary/40 active:bg-primary/60"
    role="separator"
    aria-orientation="vertical"
    aria-valuemin={MIN_RIGHT_PANE_WIDTH}
    aria-valuemax={MAX_RIGHT_PANE_WIDTH}
    aria-valuenow={settings.rightPaneWidth ?? undefined}
    title="拖曳調整寬度（雙擊回到自動）"
    tabindex="-1"
    onpointerdown={startResize}
    ondblclick={() => settings.resetPaneWidth("right")}
  ></div>
  {/if}

  <div class="flex h-11 shrink-0 items-center gap-1 border-b border-border px-2 text-xs">
    <div class="flex shrink-0 items-center rounded-md bg-muted p-0.5">
      <button
        type="button"
        class="rounded px-2 py-1 whitespace-nowrap transition-colors {rightPane.tab === 'file'
          ? 'bg-background text-foreground shadow-sm'
          : 'text-muted-foreground hover:text-foreground'}"
        onclick={() => (rightPane.tab = "file")}
      >
        文件
      </button>
      <button
        type="button"
        class="rounded px-2 py-1 whitespace-nowrap transition-colors disabled:opacity-40 {rightPane.tab === 'diff'
          ? 'bg-background text-foreground shadow-sm'
          : 'text-muted-foreground hover:text-foreground'}"
        disabled={!rightPane.diff}
        onclick={() => (rightPane.tab = "diff")}
      >
        Diff{#if rightPane.diff?.sides.parsed}
          <span class="ml-1 text-diff-add">+{rightPane.diff.sides.added}</span>
          <span class="text-diff-del">−{rightPane.diff.sides.removed}</span>
        {/if}
      </button>
      <button
        type="button"
        class="rounded px-2 py-1 whitespace-nowrap transition-colors {rightPane.tab === 'browser'
          ? 'bg-background text-foreground shadow-sm'
          : 'text-muted-foreground hover:text-foreground'}"
        onclick={() => (rightPane.tab = "browser")}
      >
        瀏覽器
      </button>
      <button
        type="button"
        class="flex items-center gap-1 rounded px-2 py-1 whitespace-nowrap transition-colors {rightPane.tab ===
        'changes'
          ? 'bg-background text-foreground shadow-sm'
          : 'text-muted-foreground hover:text-foreground'}"
        title="這個工作區改過的檔案（點一筆直接看 diff）"
        onclick={() => {
          rightPane.tab = "changes";
          void gitChanges.refresh();
        }}
      >
        更變
        {#if gitChanges.count > 0}
          <span class="text-[10px] tabular-nums opacity-70">{gitChanges.count}</span>
        {/if}
      </button>
    </div>

    {#if rightPane.tab === "file"}
      <button
        type="button"
        class="ml-auto rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-40"
        title="重新載入檔案"
        onclick={() => void rightPane.reload()}
        disabled={!rightPane.file}
      >
        <RefreshCw class="size-3.5" />
      </button>
    {:else if rightPane.tab === "changes"}
      <button
        type="button"
        class="ml-auto rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-40"
        title="重新整理變更清單"
        onclick={() => void gitChanges.refresh()}
        disabled={gitChanges.loading}
      >
        <RefreshCw class="size-3.5 {gitChanges.loading ? 'animate-spin' : ''}" />
      </button>
    {/if}
    <button
      type="button"
      class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground {rightPane.tab ===
      'browser'
        ? ''
        : 'ml-auto'}"
      title="收起側欄"
      onclick={() => rightPane.close()}
    >
      <PanelRightClose class="size-3.5" />
    </button>
  </div>

  {#if rightPane.tab === "browser"}
    <form
      class="flex h-10 shrink-0 items-center gap-0.5 border-b border-border px-1.5"
      onsubmit={submitAddress}
    >
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="上一頁"
        disabled={!rightPane.canGoBack}
        onclick={() => rightPane.back()}
      >
        <ChevronLeft class="size-3.5" />
      </button>
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="下一頁"
        disabled={!rightPane.canGoForward}
        onclick={() => rightPane.forward()}
      >
        <ChevronRight class="size-3.5" />
      </button>
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="重新載入"
        disabled={!rightPane.preview && !rightPane.remoteUrl}
        onclick={() => rightPane.reloadPreview()}
      >
        <RotateCw class="size-3.5" />
      </button>
      <input
        bind:value={rightPane.addressBar}
        class="min-w-0 flex-1 rounded-md border border-input bg-background px-2 py-1 font-mono text-xs outline-none placeholder:text-muted-foreground focus-visible:border-ring"
        placeholder="http://localhost:1420 或工作區檔案路徑"
        spellcheck="false"
        autocomplete="off"
      />
      <button
        type="submit"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
        title="在本欄開啟（本機網址）或開檔案"
      >
        <ArrowUpRight class="size-3.5" />
      </button>
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="用系統瀏覽器開啟"
        disabled={!rightPane.remoteUrl}
        onclick={() => void rightPane.openInSystemBrowser()}
      >
        <ExternalLink class="size-3.5" />
      </button>
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="關閉並清空瀏覽器（釋放記憶體）"
        disabled={!rightPane.preview && !rightPane.remoteUrl && !rightPane.previewError}
        onclick={() => rightPane.closePreview()}
      >
        <X class="size-3.5" />
      </button>
    </form>
  {/if}

  {#if title && rightPane.tab !== "browser"}
    <div class="flex shrink-0 items-center gap-2 border-b border-border px-3 py-1.5 text-xs">
      <span class="truncate font-mono" title={title}>{title}</span>
      {#if rightPane.tab === "file" && rightPane.file}
        <span class="ml-auto shrink-0 text-muted-foreground">
          {rightPane.file.lines} 行 · {formatSize(rightPane.file.size)}
        </span>
      {:else if rightPane.tab === "diff" && rightPane.diff}
        <div class="ml-auto flex shrink-0 items-center gap-2">
          <span class="text-muted-foreground">{rightPane.diff.sides.hunks} 段變更</span>
          {#if rightPane.diff.sides.parsed}
            <!-- 右欄拖窄到看不完兩欄時就切單欄；再按一下選中那顆回到「自動」 -->
            <div
              class="flex items-center rounded bg-muted p-0.5 text-[10px]"
              title="目前：{diffModeLabel}（欄寬 {Math.round(contentWidth)}px；小於 {SPLIT_DIFF_MIN_WIDTH}px 自動用單欄）"
            >
              <button
                type="button"
                class="rounded px-1.5 py-0.5 transition-colors {!diffSplit
                  ? 'bg-background text-foreground shadow-sm'
                  : 'text-muted-foreground hover:text-foreground'}"
                aria-pressed={!diffSplit}
                title="單欄：增刪行上下交錯（再按一下回到自動）"
                onclick={() => rightPane.setDiffMode("unified")}
              >
                單欄
              </button>
              <button
                type="button"
                class="rounded px-1.5 py-0.5 transition-colors {diffSplit
                  ? 'bg-background text-foreground shadow-sm'
                  : 'text-muted-foreground hover:text-foreground'}"
                aria-pressed={diffSplit}
                title="並排：左舊右新（再按一下回到自動）"
                onclick={() => rightPane.setDiffMode("split")}
              >
                並排
              </button>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  {/if}

  {#if rightPane.tab === "browser" && (rightPane.addressNote || rightPane.previewError)}
    <div
      class="shrink-0 border-b px-3 py-1.5 text-xs {rightPane.previewError
        ? 'border-destructive/40 text-destructive'
        : 'border-border text-muted-foreground'}"
    >
      {rightPane.previewError ?? rightPane.addressNote}
    </div>
  {/if}

  {#if rightPane.error && rightPane.tab !== "browser"}
    <div class="border-b border-destructive/40 px-3 py-2 text-xs text-destructive">
      {rightPane.error}
    </div>
  {/if}

  {#if rightPane.loading && rightPane.tab === "file"}
    <div class="px-3 py-2 text-xs text-muted-foreground">載入中…</div>
  {/if}

  {#if rightPane.tab === "file" && rightPane.file?.truncated}
    <div class="border-b border-border px-3 py-2 text-xs text-muted-foreground">
      檔案超過 2 MB，只顯示前面 2 MB。
    </div>
  {:else if plainPatch}
    <div class="border-b border-border px-3 py-2 text-xs text-muted-foreground">
      這段 patch 解析不出 hunk，直接原文顯示。
    </div>
  {:else if rightPane.tab === "diff" && rightPane.diff}
    <div class="border-b border-border px-3 py-2 text-xs text-muted-foreground">
      只顯示變更區段（含 context），{diffSplit ? "左舊右新" : "上下交錯"}。
      {#if !diffSplit}長行會自動換行 不用左右拖。{/if}
    </div>
  {:else if rightPane.tab === "browser" && rightPane.preview}
    <div class="border-b border-border px-3 py-1.5 text-xs text-muted-foreground">
      {rightPane.preview.path} · {formatSize(rightPane.preview.size)}
      {#if rightPane.preview.truncated}（已截斷）{/if}
    </div>
  {/if}

  <div bind:this={contentBox} class="relative flex min-h-0 min-w-0 flex-1 overflow-hidden">
    {#if rightPane.tab === "changes"}
      {@const rows = gitChanges.merged}
      <!-- 先把「為什麼可能不完整」講清楚，但本會話改過的檔一律照列（git 沒東西時 patch 自己算） -->
      {#if gitChanges.noWorkspace}
        <div class="p-3 text-xs text-muted-foreground">還沒綁定工作區 先選一個資料夾</div>
      {:else}
        {#if gitChanges.error}
          <div
            class="absolute inset-x-0 top-0 z-10 border-b border-border bg-card/95 p-2 text-[10px] leading-relaxed break-words text-destructive"
          >
            git 讀不到變更（下列是本會話改過的檔）：{gitChanges.error}
          </div>
        {:else if gitChanges.notRepo}
          <div
            class="absolute inset-x-0 top-0 z-10 border-b border-border bg-card/95 p-2 text-[10px] leading-relaxed text-muted-foreground"
          >
            不是 git 工作區，只列本會話改過的檔{gitChanges.workspace
              ? `（${gitChanges.workspace}）`
              : ""}
          </div>
        {/if}
        {#if rows.length === 0}
          <div class="p-3 text-xs text-muted-foreground">
            {gitChanges.loading ? "讀取中…" : "乾淨 沒有變更"}
            {#if gitChanges.workspace}
              <span class="mt-1 block font-mono text-[10px] opacity-60">{gitChanges.workspace}</span>
            {/if}
          </div>
        {:else}
          <div
            class="absolute inset-0 space-y-0.5 overflow-y-auto p-1.5 text-xs {gitChanges.error ||
            gitChanges.notRepo
              ? 'pt-9'
              : ''}"
          >
            {#each rows as entry (entry.path)}
              <button
                type="button"
                class="flex w-full items-baseline gap-2 rounded px-1.5 py-1 text-left transition-colors hover:bg-muted"
                title={`${entry.path}${entry.staged ? "（已 staged）" : ""}${entry.sessionOnly ? "（本會話改的，git 已經乾淨）" : ""}`}
                onclick={() => void gitChanges.openDiff(entry.path, entry.patch)}
              >
                <span class="w-6 shrink-0 font-mono text-[10px] {codeTone(entry.code)}">
                  {entry.code}
                </span>
                <span class="truncate">{entry.path}</span>
                {#if entry.sessionOnly}
                  <span class="ml-auto shrink-0 text-[10px] text-muted-foreground/70">本會話</span>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      {/if}
    {:else if rightPane.tab === "browser"}
      {#if rightPane.previewLoading}
        <div class="p-3 text-xs text-muted-foreground">載入中…</div>
      {:else if rightPane.remoteUrl}
        {#key rightPane.previewNonce}
          <!-- dev server：真 http origin，sandbox 留 allow-same-origin 否則 HMR／storage 全炸；
               子框架拿不到 __TAURI_INTERNALS__（init script 是 main-frame-only），IPC 不可能 -->
          <iframe
            title={rightPane.remoteUrl}
            class="absolute inset-0 size-full border-0 bg-white"
            sandbox="allow-scripts allow-same-origin allow-forms allow-modals allow-popups"
            src={rightPane.remoteUrl}
          ></iframe>
        {/key}
      {:else if srcdoc}
        {#key rightPane.previewNonce}
          <iframe
            title={rightPane.preview?.path ?? "預覽"}
            class="absolute inset-0 size-full border-0 bg-white"
            sandbox="allow-scripts allow-forms allow-modals"
            srcdoc={srcdoc}
          ></iframe>
        {/key}
      {:else}
        <div class="flex h-full items-center justify-center p-6 text-center text-xs text-muted-foreground">
          輸入本機網址（例如 http://localhost:1420）在這裡看 dev server；
          <br />
          或點訊息裡 agent 產出的 .html 檔案直接看內容。
        </div>
      {/if}
    {:else if plainPatch}
      <pre
        class="selectable absolute inset-0 overflow-auto p-3 font-mono text-xs whitespace-pre-wrap text-muted-foreground">{plainPatch}</pre>
    {:else if (rightPane.tab === "file" && rightPane.file) || (rightPane.tab === "diff" && rightPane.diff)}
      {#if unifiedRows}
        <!-- 單欄：雙欄行號（舊│新），長行自己折行對齊 -->
        <div class="absolute inset-0 min-h-0 min-w-0">
          <UnifiedDiff
            rows={unifiedRows}
            initialScrollTop={resumeScroll()}
            focusLine={rightPane.diff?.sides.firstChangedLine ?? null}
            onscroll={onUnifiedScroll}
          />
        </div>
      {:else}
        <div class="absolute inset-0 min-h-0 min-w-0" bind:this={host}></div>
      {/if}
    {:else}
      <div class="p-3 text-xs text-muted-foreground">
        點左邊訊息裡的工具卡（read／write／edit）就會在這裡開檔案或 diff。
      </div>
    {/if}
  </div>
</aside>
