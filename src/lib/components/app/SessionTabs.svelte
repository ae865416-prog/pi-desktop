<script lang="ts">
  /**
   * 會話分頁列（第 4 期）。
   *
   * 只有「真的被開過」的會話才有分頁（`sessions.openSessions`）；一個以下整條不出現，
   * 第 2 個開起來才冒出來、關回 1 個又消失。切分頁只換 `activeId`，
   * 各分頁的 items／草稿／圖片／變更清單都在自己那顆 runtime 裡，不會互蓋。
   */
  import X from "@lucide/svelte/icons/x";
  import CircleDot from "@lucide/svelte/icons/circle-dot";

  import type { RpcStore } from "$lib/rpc.svelte.js";
  import { sessions } from "$lib/sessions.svelte.js";
  import { settings, workspaceKey } from "$lib/settings.svelte.js";

  const tabs = $derived(sessions.openSessions);

  function baseName(path: string | null): string {
    if (!path) return "未綁定工作區";
    return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
  }

  /** 同一個工作區開了好幾顆時，尾巴補 #2 #3，不然分頁長得一模一樣 */
  const labels = $derived.by(() => {
    const seen = new Map<string, number>();
    const out = new Map<string, string>();
    for (const store of tabs) {
      const key = store.workspace ? workspaceKey(store.workspace) : "none";
      const count = (seen.get(key) ?? 0) + 1;
      seen.set(key, count);
      out.set(store.key, `${baseName(store.workspace)}${count > 1 ? ` #${count}` : ""}`);
    }
    return out;
  });

  function activate(store: RpcStore): void {
    sessions.activate(store.key);
    if (store.workspace && store.workspace !== settings.workspace) {
      settings.setWorkspace(store.workspace);
    }
  }
</script>

{#if tabs.length >= 2}
  <div
    class="flex shrink-0 items-center gap-1 overflow-x-auto border-b border-border bg-sidebar px-2 py-1"
    role="tablist"
    aria-label="開啟中的會話"
  >
    {#each tabs as store (store.key)}
      <div
        class="group flex max-w-[16rem] shrink-0 items-center gap-1 rounded-md border px-1.5 py-0.5 text-xs transition-colors {store.key ===
        sessions.activeId
          ? 'border-border bg-accent text-foreground'
          : 'border-transparent text-muted-foreground hover:bg-accent/50'}"
      >
        <button
          type="button"
          role="tab"
          aria-selected={store.key === sessions.activeId}
          class="flex min-w-0 items-center gap-1"
          title={store.sessionFile ?? store.workspace ?? ""}
          onclick={() => activate(store)}
        >
          <CircleDot
            class="size-2.5 shrink-0 {store.streaming
              ? 'animate-pulse text-diff-add'
              : store.running
                ? 'text-muted-foreground'
                : 'text-destructive/70'}"
          />
          <span class="truncate">{labels.get(store.key) ?? store.key}</span>
        </button>
        <button
          type="button"
          class="shrink-0 rounded p-0.5 text-muted-foreground opacity-0 transition-opacity hover:bg-background hover:text-foreground group-hover:opacity-100"
          class:opacity-100={store.key === sessions.activeId}
          aria-label="關閉這個會話"
          title="關閉（會一起收掉這顆 pi 進程）"
          onclick={() => void sessions.close(store.key)}
        >
          <X class="size-3" />
        </button>
      </div>
    {/each}
  </div>
{/if}
