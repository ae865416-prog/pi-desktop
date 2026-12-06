<script lang="ts">
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import { parseUnifiedPatch } from "$lib/diff.js";
  import UnifiedDiff from "$lib/components/app/UnifiedDiff.svelte";
  import { operations, OP_TONE, type OpFilter } from "$lib/operations.svelte.js";
  import { rightPane } from "$lib/rightPane.svelte.js";
  import { formatBytes, formatRelative } from "$lib/utils.js";

  /**
   * 本輪文件（ADR-0010，原本的「更變」分頁）：**每一次操作一列**，新的在上面。
   *
   * 跟舊版差在不去重 —— agent 同一個檔案改三次就是三列，使用者才看得出
   * 「什麼時候動了什麼」。每列＝`[操作] [完整路徑] [大小] [相對時間]`，
   * 點一列在下面展開那一次的內容（patch／寫入內容／讀到的文字）。
   */

  const tab = $derived(rightPane.active);
  const filter = $derived<OpFilter>((tab?.opFilter ?? "all") as OpFilter);
  const rows = $derived(operations.filter(filter));
  const counts = $derived(operations.counts);

  /** 相對時間要自己走：清單不動的時候「3 分鐘前」也得跟著變 */
  let now = $state(Date.now());
  $effect(() => {
    const timer = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(timer);
  });

  function setFilter(next: OpFilter): void {
    if (tab) tab.opFilter = next;
  }

  function toggle(id: string): void {
    if (!tab) return;
    tab.opId = tab.opId === id ? null : id;
  }

  const chips: { key: OpFilter; label: string }[] = [
    { key: "all", label: "全部" },
    { key: "write", label: "寫入" },
    { key: "edit", label: "編輯" },
    { key: "read", label: "讀取" },
  ];

  /** 一列的 patch 轉成單欄 diff rows（只有展開那一列才算，不要每次 render 全算） */
  function detailRows(patch: string | undefined) {
    if (!patch) return null;
    const sides = parseUnifiedPatch(patch);
    return sides.parsed ? sides.rows : null;
  }
</script>

<div class="absolute inset-0 flex min-h-0 flex-col">
  <div class="flex shrink-0 flex-wrap items-center gap-1 border-b border-border px-2 py-1.5">
    {#each chips as chip (chip.key)}
      <button
        type="button"
        class="rounded px-1.5 py-0.5 text-[10px] transition-colors {filter === chip.key
          ? 'bg-muted font-medium text-foreground'
          : 'text-muted-foreground hover:bg-muted/60 hover:text-foreground'}"
        aria-pressed={filter === chip.key}
        onclick={() => setFilter(chip.key)}
      >
        {chip.label}
        <span class="ml-0.5 tabular-nums opacity-60">{counts[chip.key]}</span>
      </button>
    {/each}
    <span class="ml-auto shrink-0 pr-1 text-[10px] text-muted-foreground">
      {operations.fileCount} 個檔案 · {counts.all} 次操作
    </span>
  </div>

  {#if rows.length === 0}
    <div class="flex flex-1 items-center justify-center p-6 text-center text-xs leading-relaxed text-muted-foreground">
      這一輪還沒動過檔案。agent 開始讀檔或改檔，就會逐筆列在這裡。
    </div>
  {:else}
    <div class="min-h-0 flex-1 overflow-y-auto py-1">
      {#each rows as op (op.id)}
        {@const tone = OP_TONE[op.kind]}
        {@const open = tab?.opId === op.id}
        <div class="px-1.5">
          <div
            class="group flex items-center gap-1.5 rounded px-1.5 py-1 text-[11px] transition-colors {open
              ? 'bg-muted'
              : 'hover:bg-muted/60'}"
          >
            <button
              type="button"
              class="flex min-w-0 flex-1 items-center gap-1.5 text-left"
              title={op.path}
              onclick={() => toggle(op.id)}
            >
              <span class="size-1.5 shrink-0 rounded-full {tone.dot}"></span>
              <span class="w-7 shrink-0 text-[10px] {tone.text}">{tone.label}</span>
              <span class="min-w-0 flex-1 truncate font-mono text-muted-foreground group-hover:text-foreground">
                {op.path}
              </span>
              {#if op.added > 0 || op.removed > 0}
                <span class="shrink-0 tabular-nums text-diff-add">+{op.added}</span>
                <span class="shrink-0 tabular-nums text-diff-del">−{op.removed}</span>
              {/if}
              <span class="w-10 shrink-0 text-right tabular-nums text-muted-foreground">
                {formatBytes(op.size)}
              </span>
              <span class="w-14 shrink-0 text-right text-[10px] text-muted-foreground">
                {formatRelative(op.at, now)}
              </span>
            </button>
            <button
              type="button"
              class="shrink-0 rounded p-0.5 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 hover:text-foreground"
              title={op.patch ? "在右欄 diff 分頁開這份變更" : "在這個分頁開檔案內容"}
              onclick={() => {
                if (op.patch) rightPane.showPatch(op.path, op.patch);
                else void rightPane.openFile(op.path);
              }}
            >
              <ExternalLink class="size-3" />
            </button>
          </div>

          {#if open}
            <div class="mb-1 rounded border border-border">
              <div class="flex items-baseline gap-1.5 border-b border-border px-2 py-1 text-[10px]">
                <span class="{tone.text}">{tone.label}</span>
                <span class="min-w-0 flex-1 truncate font-mono text-muted-foreground" title={op.path}>
                  {op.path}
                </span>
                {#if op.added > 0 || op.removed > 0}
                  <span class="shrink-0 tabular-nums text-diff-add">+{op.added}</span>
                  <span class="shrink-0 tabular-nums text-diff-del">−{op.removed}</span>
                {/if}
                <span class="shrink-0 text-muted-foreground">{op.toolName}</span>
              </div>
              {#if op.patch}
                {@const drows = detailRows(op.patch)}
                {#if drows}
                  <!-- 高度黏內容（行高 1.55 × 11px ≈ 17px），太多才出現自己的捲軸 -->
                  <div class="relative" style:height="{Math.min(256, drows.length * 17 + 6)}px">
                    <UnifiedDiff rows={drows} />
                  </div>
                {:else}
                  <pre
                    class="max-h-64 overflow-auto p-2 font-mono text-[10px] leading-relaxed whitespace-pre-wrap text-muted-foreground">{op.patch}</pre>
                {/if}
              {:else if op.text ?? op.content}
                <div class="border-b border-border px-2 py-1 text-[10px] text-muted-foreground">
                  這一筆沒有 diff，下面是{op.kind === "read" ? "讀到的內容" : "寫入的內容"}（最多留 6 萬字）。
                </div>
                <pre
                  class="max-h-64 overflow-auto p-2 font-mono text-[10px] leading-relaxed whitespace-pre-wrap text-muted-foreground">{op.text ??
                    op.content}</pre>
              {:else}
                <div class="px-2 py-1.5 text-[10px] text-muted-foreground">這次操作沒有內容可以看。</div>
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>
