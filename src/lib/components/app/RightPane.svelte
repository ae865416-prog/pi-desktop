<script lang="ts">
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import X from "@lucide/svelte/icons/x";
  import { mountMerge, mountViewer, type MountedViewer } from "$lib/codemirror.js";
  import { rightPane } from "$lib/rightPane.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  /** CodeMirror 掛載點：內容一變就把舊實例收掉重掛（唯讀，不用同步狀態） */
  let host = $state<HTMLElement | null>(null);

  /** patch 解析不出來時退回純文字，不要硬塞進 MergeView */
  const plainPatch = $derived(
    rightPane.tab === "diff" && rightPane.diff && !rightPane.diff.sides.parsed
      ? rightPane.diff.patch
      : null,
  );

  $effect(() => {
    const element = host;
    const tab = rightPane.tab;
    const file = rightPane.file;
    const diff = rightPane.diff;
    if (!element) return;

    let alive = true;
    let viewer: MountedViewer | null = null;
    element.replaceChildren();

    const mount = async () => {
      if (tab === "diff" && diff && diff.sides.parsed) {
        viewer = await mountMerge(
          element,
          diff.path,
          diff.sides.oldText,
          diff.sides.newText,
          diff.sides.firstChangedLine ?? undefined,
        );
      } else if (tab === "file" && file) {
        viewer = await mountViewer(element, file.path, file.text);
      }
      if (!alive) {
        viewer?.destroy();
        viewer = null;
      }
    };
    void mount();

    return () => {
      alive = false;
      viewer?.destroy();
      element.replaceChildren();
    };
  });

  /** 拖左邊界調寬（rem，20–28 之間，會存進 settings） */
  function startResize(event: PointerEvent): void {
    event.preventDefault();
    const target = event.currentTarget as HTMLElement;
    target.setPointerCapture(event.pointerId);
    const rem = (window.innerWidth - event.clientX) / 16;
    settings.setRightPaneWidth(rem);

    const move = (e: PointerEvent) => settings.setRightPaneWidth((window.innerWidth - e.clientX) / 16);
    const up = () => {
      target.releasePointerCapture?.(event.pointerId);
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
  }

  function formatSize(bytes: number): string {
    if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${bytes} B`;
  }

  const title = $derived(
    rightPane.tab === "diff" ? (rightPane.diff?.path ?? "") : (rightPane.file?.path ?? ""),
  );
</script>

<!-- 右欄：檔案／diff 唯讀檢視（ADR-0006） -->
<aside
  class="relative flex min-h-0 shrink-0 flex-col border-l border-border bg-card text-card-foreground"
  style="width: {settings.rightPaneWidth}rem"
>
  <div
    class="absolute inset-y-0 left-0 z-10 w-1 cursor-col-resize transition-colors hover:bg-ring/40"
    role="separator"
    aria-orientation="vertical"
    aria-valuenow={settings.rightPaneWidth}
    tabindex="-1"
    onpointerdown={startResize}
  ></div>

  <div class="flex h-11 shrink-0 items-center gap-1 border-b border-border px-2 text-xs">
    <div class="flex items-center rounded-md bg-muted p-0.5">
      <button
        type="button"
        class="rounded px-2 py-1 transition-colors {rightPane.tab === 'file'
          ? 'bg-background text-foreground shadow-sm'
          : 'text-muted-foreground hover:text-foreground'}"
        onclick={() => (rightPane.tab = "file")}
      >
        檔案
      </button>
      <button
        type="button"
        class="rounded px-2 py-1 transition-colors disabled:opacity-40 {rightPane.tab === 'diff'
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
    </div>

    <button
      type="button"
      class="ml-auto rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-40"
      title="重新載入"
      onclick={() => void rightPane.reload()}
      disabled={!rightPane.file}
    >
      <RefreshCw class="size-3.5" />
    </button>
    <button
      type="button"
      class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      title="收合檢視器"
      onclick={() => rightPane.close()}
    >
      <X class="size-3.5" />
    </button>
  </div>

  {#if title}
    <div class="flex shrink-0 items-center gap-2 border-b border-border px-3 py-1.5 text-xs">
      <span class="truncate font-mono" title={title}>{title}</span>
      {#if rightPane.tab === "file" && rightPane.file}
        <span class="ml-auto shrink-0 text-muted-foreground">
          {rightPane.file.lines} 行 · {formatSize(rightPane.file.size)}
        </span>
      {:else if rightPane.tab === "diff" && rightPane.diff}
        <span class="ml-auto shrink-0 text-muted-foreground">
          {rightPane.diff.sides.hunks} 段變更
        </span>
      {/if}
    </div>
  {/if}

  {#if rightPane.error}
    <div class="border-b border-destructive/40 px-3 py-2 text-xs text-destructive">
      {rightPane.error}
    </div>
  {/if}

  {#if rightPane.loading}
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
      只顯示變更區段（含 context），左舊右新。
    </div>
  {/if}

  <div class="relative min-h-0 flex-1 overflow-hidden">
    {#if plainPatch}
      <pre class="selectable absolute inset-0 overflow-auto p-3 font-mono text-xs whitespace-pre-wrap text-muted-foreground">{plainPatch}</pre>
    {:else if (rightPane.tab === "file" && rightPane.file) || (rightPane.tab === "diff" && rightPane.diff)}
      <div class="absolute inset-0" bind:this={host}></div>
    {:else}
      <div class="p-3 text-xs text-muted-foreground">
        點左邊訊息裡的工具卡（read／write／edit）就會在這裡開檔案或 diff。
      </div>
    {/if}
  </div>
</aside>
