<script lang="ts">
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import FileContextMenu from "$lib/components/app/FileContextMenu.svelte";
  import { gitGraph, LANE_COLORS, statusTone, type CommitRow } from "$lib/gitGraph.svelte.js";
  import { formatRelative, formatStamp } from "$lib/utils.js";

  /**
   * Git 分頁（ADR-0010）：上面提交圖，下面選中那筆的檔案。
   * 全部唯讀 —— 只在這裡看，不提供 commit／push 按鈕（那個職責在 agent 手上的 git）。
   */

  /** 每列高度（SVG 也是照這個畫，改這裡要同步 rowHeight） */
  const ROW_HEIGHT = 26;
  const LANE_WIDTH = 12;
  const laneX = (lane: number) => lane * LANE_WIDTH + LANE_WIDTH / 2;

  const layout = $derived(gitGraph.layout);
  const rows = $derived(layout.rows);

  /** 進來就抓一次，之後每 15 秒自己更新（agent 一 commit 就跳出來） */
  $effect(() => {
    void gitGraph.target;
    void gitGraph.refresh();
    const timer = setInterval(() => void gitGraph.refresh(), 15_000);
    return () => clearInterval(timer);
  });

  function laneColor(lane: number): string {
    return LANE_COLORS[lane % LANE_COLORS.length] ?? LANE_COLORS[0];
  }

  const width = $derived(Math.max(2, layout.laneCount) * LANE_WIDTH + 4);

  /** 這列上半／下半各要畫哪些垂直線（有線才畫，不然一片雜訊） */
  function verticals(row: CommitRow): { lane: number; from: number; to: number }[] {
    const out: { lane: number; from: number; to: number }[] = [];
    const count = Math.max(row.above.length, row.below.length);
    for (let lane = 0; lane < count; lane += 1) {
      const above = row.above[lane] ?? false;
      const below = row.below[lane] ?? false;
      if (above && below) out.push({ lane, from: 0, to: ROW_HEIGHT });
      else if (above) out.push({ lane, from: 0, to: row.lane === lane ? ROW_HEIGHT / 2 : ROW_HEIGHT });
      else if (below) out.push({ lane, from: ROW_HEIGHT / 2, to: ROW_HEIGHT });
    }
    return out;
  }

  function summaryOf(commit: { short: string; author: string; timestamp: number }): string {
    return `${commit.short} · ${commit.author} · ${formatRelative(commit.timestamp * 1000)}`;
  }

  /** hash 點了就複製（面板裡沒有輸入框，用 Clipboard API 就好） */
  async function copyHash(hash: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(hash);
    } catch {
      /* WebView 擋 clipboard 就算了，別讓按鈕炸掉 */
    }
  }
</script>

<div class="absolute inset-0 flex min-h-0 flex-col">
  <div class="flex shrink-0 items-center gap-1.5 border-b border-border px-2 py-1.5">
    <GitBranch class="size-3 shrink-0 text-muted-foreground" />
    <span class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground" title={gitGraph.summary}>
      {gitGraph.noWorkspace
        ? "還沒綁定工作區"
        : gitGraph.notRepo
          ? "這個資料夾不是 git 工作區"
          : gitGraph.summary || "讀取中…"}
    </span>
    <button
      type="button"
      class="shrink-0 rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-40"
      title="重新整理提交圖"
      disabled={gitGraph.loading}
      onclick={() => void gitGraph.refresh()}
    >
      <RefreshCw class="size-3 {gitGraph.loading ? 'animate-spin' : ''}" />
    </button>
  </div>

  {#if gitGraph.error}
    <div class="shrink-0 border-b border-destructive/40 px-3 py-1.5 text-[11px] text-destructive">
      {gitGraph.error}
    </div>
  {/if}

  {#if rows.length === 0}
    <div class="flex flex-1 items-center justify-center p-6 text-center text-xs text-muted-foreground">
      {gitGraph.loading ? "讀取中…" : "沒有提交可以看"}
    </div>
  {:else}
    <div class="min-h-0 flex-1 overflow-y-auto">
      {#each rows as row (row.commit.hash)}
        {@const selected = gitGraph.selected === row.commit.hash}
        <button
          type="button"
          class="flex w-full items-center gap-1.5 px-1.5 text-left transition-colors {selected
            ? 'bg-muted'
            : 'hover:bg-muted/60'}"
          style:height="{ROW_HEIGHT}px"
          title={summaryOf(row.commit)}
          onclick={() => void gitGraph.select(row.commit.hash)}
        >
          <!-- 分支線：垂直線走 lane、merge 的水平線從 dot 拉到另一條 lane -->
          <svg
            class="shrink-0 overflow-visible"
            style:width="{width}px"
            style:height="{ROW_HEIGHT}px"
            aria-hidden="true"
          >
            {#each verticals(row) as line (line.lane)}
              <line
                x1={laneX(line.lane)}
                y1={line.from}
                x2={laneX(line.lane)}
                y2={line.to}
                stroke={laneColor(line.lane)}
                stroke-width="1.5"
                opacity="0.55"
              />
            {/each}
            {#each row.edges as edge, index (index)}
              {#if edge.to !== edge.from}
                <path
                  d="M {laneX(edge.from)} {ROW_HEIGHT / 2} H {laneX(edge.to)}"
                  fill="none"
                  stroke={laneColor(edge.to)}
                  stroke-width="1.5"
                  stroke-dasharray="2 2"
                  opacity="0.5"
                />
              {/if}
            {/each}
            <circle
              cx={laneX(row.lane)}
              cy={ROW_HEIGHT / 2}
              r="3.2"
              fill={laneColor(row.lane)}
              stroke="var(--color-card)"
              stroke-width="1.5"
            />
          </svg>

          <span class="min-w-0 flex-1 truncate text-[11px] text-foreground">
            {row.commit.subject || "(沒有訊息)"}
          </span>

          {#each row.commit.refs.slice(0, 3) as ref (ref)}
            <span
              class="max-w-24 shrink-0 truncate rounded border px-1 text-[9px] leading-4 {ref ===
              gitGraph.state?.branch
                ? 'border-primary/40 bg-primary/10 text-primary'
                : 'border-border text-muted-foreground'}"
              title={ref}
            >
              {ref}
            </span>
          {/each}

          <span class="w-10 shrink-0 text-right font-mono text-[10px] text-muted-foreground">
            {row.commit.short}
          </span>
        </button>
      {/each}
    </div>
  {/if}

  {#if gitGraph.selectedCommit}
    {@const commit = gitGraph.selectedCommit}
    <div class="max-h-64 shrink-0 overflow-y-auto border-t border-border">
      <div class="sticky top-0 z-10 space-y-1 border-b border-border bg-card px-2 py-1.5">
        <div class="flex items-baseline gap-1.5 text-[10px]">
          <button
            type="button"
            class="shrink-0 rounded font-mono text-muted-foreground transition-colors hover:text-foreground"
            title="點一下複製完整 hash"
            onclick={() => void copyHash(commit.hash)}
          >
            {commit.short}
          </button>
          <span class="min-w-0 flex-1 truncate text-[11px] text-foreground">{commit.subject}</span>
        </div>
        <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] text-muted-foreground">
          <span>{commit.author}</span>
          <span>{formatStamp(commit.time)}</span>
          <span class="opacity-70">父 {commit.parents.map((p) => p.slice(0, 7)).join(", ") || "無"}</span>
          {#each commit.refs as ref (ref)}
            <span
              class="rounded border px-1 text-[9px] leading-4 {ref === gitGraph.state?.branch
                ? 'border-primary/40 bg-primary/10 text-primary'
                : 'border-border text-muted-foreground'}"
            >
              {ref}
            </span>
          {/each}
        </div>
      </div>
      <div class="p-1.5">
        {#if gitGraph.filesLoading}
          <div class="px-1 py-1 text-[10px] text-muted-foreground">讀取檔案…</div>
        {:else if gitGraph.files.length === 0}
          <div class="px-1 py-1 text-[10px] text-muted-foreground">這筆提交沒有檔案變更</div>
        {:else}
          {#each gitGraph.files as file (file.path)}
            <FileContextMenu path={file.path}>
              <button
                type="button"
                class="flex w-full items-center gap-1.5 rounded px-1 py-0.5 text-left text-[11px] transition-colors hover:bg-muted"
                title="左鍵：在右欄 diff 分頁看這筆提交的變更｜右鍵：更多動作"
                onclick={() => void gitGraph.openFile(commit.hash, file.path)}
              >
                <span class="w-3 shrink-0 font-mono text-[10px] {statusTone(file.status)}">
                  {file.status}
                </span>
                <span class="truncate font-mono">{file.path}</span>
              </button>
            </FileContextMenu>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>
