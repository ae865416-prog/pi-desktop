<script lang="ts">
  /**
   * 會話分頁列（第 4 期；第 7 期補拖曳排序／中鍵關閉／右鍵選單）。
   *
   * 只有「真的被開過」的會話才有分頁（`sessions.openSessions`）；一個以下整條不出現，
   * 第 2 個開起來才冒出來、關回 1 個又消失。切分頁只換 `activeId`，
   * 各分頁的 items／草稿／圖片／變更清單都在自己那顆 runtime 裡，不會互蓋。
   */
  import X from "@lucide/svelte/icons/x";

  import StatusDot from "$lib/components/app/StatusDot.svelte";
  import type { RpcStore } from "$lib/rpc.svelte.js";
  import { sessionStatus } from "$lib/sessionStatus.js";
  import { sessions } from "$lib/sessions.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  const tabs = $derived(sessions.openSessions);

  let menu = $state<{ key: string; x: number; y: number } | null>(null);
  let dragFrom = $state<number | null>(null);
  let dragOver = $state<number | null>(null);

  /** 分頁標題只留前面幾個字（完整文字放 title 提示） */
  function clip(text: string, max = 12): string {
    const flat = text.replace(/\s+/g, " ").trim();
    return flat.length > max ? `${flat.slice(0, max)}…` : flat;
  }

  /**
   * 分頁標題＝會話標題前幾個字（比工作區名直觀）；還沒對話的新會話用「新會話」，
   * 撞名（例如兩個都還沒開始聊）才補 #2 #3。
   */
  const labels = $derived.by(() => {
    const base = new Map<string, string>();
    for (const store of tabs) {
      const title = store.sessionTitle?.trim();
      base.set(store.key, title ? clip(title) : "新會話");
    }
    const seen = new Map<string, number>();
    const out = new Map<string, string>();
    for (const store of tabs) {
      const name = base.get(store.key) ?? "新會話";
      const count = (seen.get(name) ?? 0) + 1;
      seen.set(name, count);
      out.set(store.key, count > 1 ? `${name} #${count}` : name);
    }
    return out;
  });

  function activate(store: RpcStore): void {
    sessions.activate(store.key);
    if (store.workspace && store.workspace !== settings.workspace) {
      settings.setWorkspace(store.workspace);
    }
  }

  function closeMenu(): void {
    menu = null;
  }

  function openMenu(event: MouseEvent, store: RpcStore): void {
    event.preventDefault();
    event.stopPropagation();
    menu = { key: store.key, x: event.clientX, y: event.clientY };
  }

  function onAuxClick(event: MouseEvent, store: RpcStore): void {
    // 中鍵＝關分頁（瀏覽器習慣），不要讓它變成貼上或捲動
    if (event.button !== 1) return;
    event.preventDefault();
    void sessions.close(store.key);
  }

  function onDragStart(event: DragEvent, index: number): void {
    dragFrom = index;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = "move";
      // Firefox 不 setData 就不會啟動拖曳
      event.dataTransfer.setData("text/plain", String(index));
    }
  }

  function onDragOver(event: DragEvent, index: number): void {
    if (dragFrom === null || dragFrom === index) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
    dragOver = index;
  }

  function onDrop(event: DragEvent, index: number): void {
    event.preventDefault();
    if (dragFrom !== null && dragFrom !== index) sessions.moveTab(dragFrom, index);
    dragFrom = null;
    dragOver = null;
  }

  function onDragEnd(): void {
    dragFrom = null;
    dragOver = null;
  }
</script>

<svelte:window
  onclick={closeMenu}
  onresize={closeMenu}
  onkeydown={(event) => {
    if (event.key === "Escape") closeMenu();
  }}
/>

{#if tabs.length >= 2}
  <div
    class="no-scrollbar flex shrink-0 items-center gap-1 overflow-x-auto border-b border-border bg-sidebar px-2 py-1"
    role="tablist"
    aria-label="開啟中的會話"
  >
    {#each tabs as store, index (store.key)}
      <div
        class="group flex max-w-[16rem] shrink-0 items-center gap-1 rounded-md border px-1.5 py-0.5 text-xs transition-colors {store.key ===
        sessions.activeId
          ? 'border-border bg-accent text-foreground'
          : 'border-transparent text-muted-foreground hover:bg-accent/50'} {dragOver ===
        index
          ? 'ring-1 ring-ring'
          : ''} {dragFrom === index ? 'opacity-50' : ''}"
        role="presentation"
        draggable="true"
        ondragstart={(event) => onDragStart(event, index)}
        ondragover={(event) => onDragOver(event, index)}
        ondragleave={() => {
          if (dragOver === index) dragOver = null;
        }}
        ondrop={(event) => onDrop(event, index)}
        ondragend={onDragEnd}
        oncontextmenu={(event) => openMenu(event, store)}
        onauxclick={(event) => onAuxClick(event, store)}
        onpointerdown={(event) => {
          if (event.button === 1) event.preventDefault();
        }}
      >
        <button
          type="button"
          role="tab"
          aria-selected={store.key === sessions.activeId}
          class="flex min-w-0 items-center gap-1"
          title={[store.sessionTitle, store.workspace, store.sessionFile ?? "", store.running ? "" : "（休眠中，點一下接續）"]
            .filter(Boolean)
            .join("\n")}
          onclick={() => activate(store)}
        >
          <StatusDot status={sessionStatus(store)} size={7} />
          <span class="truncate">{labels.get(store.key) ?? store.key}</span>
        </button>
        <button
          type="button"
          class="shrink-0 rounded p-0.5 text-muted-foreground opacity-0 transition-opacity hover:bg-background hover:text-foreground group-hover:opacity-100"
          class:opacity-100={store.key === sessions.activeId}
          aria-label="關閉這個會話"
          title="關閉（會一起收掉這顆 pi 進程）"
          onclick={(event) => {
            event.stopPropagation();
            void sessions.close(store.key);
          }}
        >
          <X class="size-3" />
        </button>
      </div>
    {/each}
  </div>
{/if}

{#if menu}
  <div
    class="fixed inset-0 z-40"
    role="presentation"
    onclick={closeMenu}
    oncontextmenu={(event) => {
      event.preventDefault();
      closeMenu();
    }}
  ></div>
  <div
    class="fixed z-50 w-44 rounded-md border border-border bg-popover p-1 text-xs text-popover-foreground shadow-md"
    style="left: {Math.min(menu.x, window.innerWidth - 190)}px; top: {Math.min(menu.y, window.innerHeight - 130)}px;"
    role="menu"
    tabindex="-1"
  >
    <button
      type="button"
      class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
      onclick={() => {
        const key = menu?.key;
        closeMenu();
        if (key) void sessions.close(key);
      }}
    >
      <X class="size-3" />
      關閉這個分頁
    </button>
    <button
      type="button"
      class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
      onclick={() => {
        const key = menu?.key;
        closeMenu();
        if (key) void sessions.closeOthers(key);
      }}
    >
      關閉其他分頁
    </button>
    <div class="my-1 h-px bg-border"></div>
    <button
      type="button"
      class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left text-destructive hover:bg-accent"
      onclick={() => {
        closeMenu();
        void sessions.closeAll();
      }}
    >
      關閉全部分頁
    </button>
  </div>
{/if}
