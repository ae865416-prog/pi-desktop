<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import PanelLeftClose from "@lucide/svelte/icons/panel-left-close";
  import PanelLeftOpen from "@lucide/svelte/icons/panel-left-open";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import FileContextMenu from "$lib/components/app/FileContextMenu.svelte";
  import { rpc } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  /**
   * 工作區檔案總管（「檔案」分頁的內容）：左邊目錄樹、右邊檢視器（可切編輯）。
   *
   * 狀態全在這個元件裡（不進 store）—— 每個 `file` 分頁各自記自己的展開狀態，
   * 切分頁回来還在，關掉分頁就一起消失，比塞進 `PaneTab` 乾淨。
   *
   * 兩個刻意的地方：
   * - **沒有檔案在預覽**（`compact = false`）時佔滿整個寬度，就是一個清單；
   *   一旦右邊有內容就縮成窄欄，跟「變更」分頁同一套手感。
   * - 過濾是**本地端即時比對**，所以整棵樹一次要回來（Rust `list_workspace_tree`
   *   已經過濾掉 `.git`／`node_modules`／`target`… 並擋在 4000 筆以內）。
   */

  type TreeEntry = { path: string; name: string; isDir: boolean };
  type WorkspaceTree = { workspace: string; entries: TreeEntry[]; truncated: boolean };
  /** 對應 Rust `list_workspace_tree_stream` 的 `briefing-tree-progress` 事件 */
  type TreeProgress = { scanned: number; path: string; done: boolean; truncated: boolean };

  let {
    path = "",
    compact = false,
    onopen,
  }: {
    /** 目前預覽中的檔案（相對工作區），用來標示選中那列與自動展開祖先 */
    path?: string;
    /** 右邊有沒有內容：有就縮成窄欄，沒有就佔滿 */
    compact?: boolean;
    onopen: (path: string) => void;
  } = $props();

  const workspace = $derived(rpc.cwd ?? settings.workspace);

  let entries = $state<TreeEntry[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let truncated = $state(false);
  let filter = $state("");
  let openDirs = $state<Set<string>>(new Set());
  let listOpen = $state(true);
  let filterInput = $state<HTMLInputElement | null>(null);
  /** 掃描進度（Rust 每 50 筆丟一次事件）；null = 沒在掃 */
  let scan = $state<{ scanned: number; path: string } | null>(null);
  /** 上一次真正掃完的工作區（普通的 let，故意不讓它觸發 effect 重跑） */
  let loadedWorkspace = "";

  const fileCount = $derived(entries.filter((entry) => !entry.isDir).length);
  const query = $derived(filter.trim().toLowerCase());

  /** 讀整棵樹（開分頁時一次，換工作區或按重新整理才再掃） */
  let token = 0;
  async function load(target: string): Promise<void> {
    const mine = ++token;
    loading = true;
    error = null;
    scan = { scanned: 0, path: "" };
    let unlisten: UnlistenFn | null = null;
    try {
      // 先掛好進度 listener 再叫 Rust 掃，不然前 50 筆的進度會漏掉
      unlisten = await listen<TreeProgress>("briefing-tree-progress", (event) => {
        if (mine !== token) return;
        const { scanned, path: at, done } = event.payload;
        scan = done ? null : { scanned, path: at };
      });
      const tree = await invoke<WorkspaceTree>("list_workspace_tree_stream", {
        workspace: target,
      });
      if (mine !== token) return;
      entries = tree.entries;
      truncated = tree.truncated;
      loadedWorkspace = target;
    } catch (reason) {
      if (mine !== token) return;
      entries = [];
      truncated = false;
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      unlisten?.();
      if (mine === token) {
        loading = false;
        scan = null;
      }
    }
  }

  $effect(() => {
    const target = workspace;
    if (!target) {
      entries = [];
      error = "還沒綁定工作區";
      return;
    }
    if (target !== loadedWorkspace) {
      // 換工作區：舊的樹、展開狀態、過濾字都跟新目錄無關，先清掉再重掃，
      // 不然會看著上一個專案的檔名等新清單
      entries = [];
      truncated = false;
      openDirs = new Set();
      filter = "";
    }
    void load(target);
  });

  /** 自動展開「目前這個檔」的祖先，不然從工具卡跳進來會看不到它在哪 */
  $effect(() => {
    const current = path.trim();
    if (!current) return;
    const parts = current.split("/");
    let grew = false;
    const next = new Set(openDirs);
    for (let i = 1; i < parts.length; i += 1) {
      const dir = parts.slice(0, i).join("/");
      if (!next.has(dir)) {
        next.add(dir);
        grew = true;
      }
    }
    if (grew) openDirs = next;
  });

  type Row = { entry: TreeEntry; depth: number; label: string };

  const rows = $derived.by<Row[]>(() => {
    if (query) {
      // 過濾模式：只列檔案，用完整路徑比對（打 "store" 也想找到 rpc.svelte.ts 旁邊的東西）
      return entries
        .filter((entry) => !entry.isDir)
        .filter(
          (entry) =>
            entry.path.toLowerCase().includes(query) || entry.name.toLowerCase().includes(query),
        )
        .slice(0, 300)
        .map((entry) => ({ entry, depth: 0, label: entry.path }));
    }
    const out: Row[] = [];
    for (const entry of entries) {
      const parts = entry.path.split("/");
      const depth = parts.length - 1;
      let visible = true;
      for (let i = 1; i <= depth; i += 1) {
        if (!openDirs.has(parts.slice(0, i).join("/"))) {
          visible = false;
          break;
        }
      }
      if (visible) out.push({ entry, depth, label: entry.name });
    }
    return out;
  });

  function toggleDir(dir: string): void {
    const next = new Set(openDirs);
    if (next.has(dir)) next.delete(dir);
    else next.add(dir);
    openDirs = next;
  }

  /** Enter：有過濾字就開第一個符合的；否則當成直接貼上來的路徑 */
  function submitFilter(): void {
    const raw = filter.trim();
    if (!raw) return;
    const first = rows[0];
    if (first) {
      onopen(first.entry.path);
      return;
    }
    onopen(raw);
  }

  function clearFilter(): void {
    filter = "";
    filterInput?.focus();
  }
</script>

<div
  class="flex min-h-0 min-w-0 flex-col overflow-hidden {compact
    ? 'shrink-0 border-r border-border'
    : 'flex-1'}"
  style:width={compact ? (listOpen ? "min(220px, 45%)" : "26px") : undefined}
  style:transition="width 200ms ease-out"
>
  {#if compact && !listOpen}
    <button
      type="button"
      class="flex h-8 w-full items-center justify-center text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      title="展開檔案樹"
      onclick={() => (listOpen = true)}
    >
      <PanelLeftOpen class="size-3.5" />
    </button>
  {:else}
    <div
      class="flex h-8 shrink-0 items-center gap-1 border-b border-border px-2 text-[10px] text-muted-foreground"
    >
      {#if compact}
        <button
          type="button"
          class="shrink-0 rounded p-0.5 transition-colors hover:bg-muted hover:text-foreground"
          title="收起檔案樹"
          onclick={() => (listOpen = false)}
        >
          <PanelLeftClose class="size-3.5" />
        </button>
      {/if}
      <span class="truncate">工作區檔案</span>
      {#if scan}
        <span class="shrink-0 tabular-nums text-foreground/70" title={scan.path}>
          {scan.scanned}
        </span>
      {:else}
        <span class="shrink-0 tabular-nums">{fileCount}</span>
      {/if}
      <button
        type="button"
        class="ml-auto shrink-0 rounded p-0.5 transition-colors hover:bg-muted hover:text-foreground"
        title="重新掃描目錄"
        disabled={loading || !workspace}
        onclick={() => {
          if (workspace) void load(workspace);
        }}
      >
        <RefreshCw class="size-3 {loading ? 'animate-spin' : ''}" />
      </button>
    </div>

    <!-- 即時過濾：打字就篩，Enter 直接開第一個符合的（或把貼上的路徑原樣開） -->
    <div class="relative shrink-0 border-b border-border px-1.5 py-1">
      <Search
        class="pointer-events-none absolute top-1/2 left-3 size-3 -translate-y-1/2 text-muted-foreground"
      />
      <input
        bind:this={filterInput}
        bind:value={filter}
        class="w-full rounded-md border border-input bg-background py-1 pr-6 pl-6 font-mono text-[11px] outline-none placeholder:text-muted-foreground focus-visible:border-ring"
        placeholder="過濾檔名，或貼路徑按 Enter"
        spellcheck="false"
        autocomplete="off"
        onkeydown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            submitFilter();
          }
        }}
      />
      {#if filter}
        <button
          type="button"
          class="absolute top-1/2 right-2 -translate-y-1/2 rounded p-0.5 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          title="清除"
          onclick={clearFilter}
        >
          <X class="size-3" />
        </button>
      {/if}
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto px-0.5 py-1">
      {#if error}
        <p class="px-2 py-2 text-[11px] leading-relaxed text-destructive">{error}</p>
      {:else if scan}
        <p class="px-2 py-2 text-[11px] leading-relaxed text-muted-foreground">
          掃描中… 已找到 <span class="tabular-nums text-foreground/80">{scan.scanned}</span> 筆
          {#if scan.path}<span class="block truncate font-mono text-[10px] opacity-70"
              >{scan.path}</span
            >{/if}
        </p>
      {:else if loading && entries.length === 0}
        <p class="px-2 py-2 text-[11px] text-muted-foreground">讀取目錄…</p>
      {:else if rows.length === 0}
        <p class="px-2 py-2 text-[11px] leading-relaxed text-muted-foreground">
          {query ? `沒有符合「${filter.trim()}」的檔案` : "這個工作區沒有檔案"}
        </p>
      {:else}
        {#each rows as row (row.entry.path)}
          {@const entry = row.entry}
          {#if entry.isDir}
            <button
              type="button"
              class="flex w-full items-center gap-1 rounded py-0.5 pr-1.5 text-left text-[11px] text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground"
              style:padding-left={`${row.depth * 10 + 6}px`}
              title={entry.path}
              onclick={() => toggleDir(entry.path)}
            >
              {#if openDirs.has(entry.path)}
                <ChevronDown class="size-3 shrink-0 opacity-70" />
              {:else}
                <ChevronRight class="size-3 shrink-0 opacity-70" />
              {/if}
              <Folder class="size-3 shrink-0 opacity-70" />
              <span class="min-w-0 flex-1 truncate">{row.label}</span>
            </button>
          {:else}
            <FileContextMenu path={entry.path}>
              <button
                type="button"
                class="flex w-full items-center gap-1 rounded py-0.5 pr-1.5 text-left text-[11px] transition-colors {path ===
                entry.path
                  ? 'bg-muted text-foreground'
                  : 'text-muted-foreground hover:bg-muted/60 hover:text-foreground'}"
                style:padding-left={`${row.depth * 10 + 16}px`}
                title="{entry.path}（右鍵更多動作）"
                onclick={() => onopen(entry.path)}
              >
                <FileText class="size-3 shrink-0 opacity-60" />
                <span class="min-w-0 flex-1 truncate font-mono">{row.label}</span>
              </button>
            </FileContextMenu>
          {/if}
        {/each}
        {#if truncated}
          <p class="px-2 py-1.5 text-[10px] leading-relaxed text-muted-foreground">
            檔案太多，只列前面 4000 筆 —— 用上面的過濾找剩下的。
          </p>
        {/if}
      {/if}
    </div>
  {/if}
</div>
