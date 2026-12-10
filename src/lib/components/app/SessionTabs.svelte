<script lang="ts">
  /**
   * 會話分頁列（第 4 期）。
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
          title={[store.sessionTitle, store.workspace, store.sessionFile ?? ""]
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
          onclick={() => void sessions.close(store.key)}
        >
          <X class="size-3" />
        </button>
      </div>
    {/each}
  </div>
{/if}
