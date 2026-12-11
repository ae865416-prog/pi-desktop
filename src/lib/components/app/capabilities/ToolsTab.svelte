<script lang="ts">
  /**
   * 工具頁：Agent 手上有哪些工具。
   *
   * 開關寫回 pi 的 `settings.json` 的 `defaultTools`（增量形式 `+名`／`-名`），
   * 所以 TUI 那邊叫 `pi --tools` 看到的也是同一份。清單有三個來源：
   * pi 內建、擴展原始碼裡 `registerTool` 掃到的、以及 gate extension 在
   * `session_start` 用 `pi.getAllTools()` 寫下的**執行期快照**。
   *
   * 最後那個最重要：前兩個看不出「這支擴展已被關掉」，也抓不到 Proxy 包的工具。
   */
  import { capabilities, type ToolInfo } from "$lib/capabilities.svelte.js";
  import Toggle from "$lib/components/app/capabilities/Toggle.svelte";
  import { rpc } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  // 面板自己會重讀，workspace 只是留著給未來的「工作區層工具」用
  let { workspace }: { workspace: string | null } = $props();

  let busy = $state(false);

  const builtinTools = $derived(capabilities.tools.filter((tool) => tool.kind === "builtin"));
  const extensionTools = $derived(capabilities.tools.filter((tool) => tool.kind === "extension"));
  const runtimeOnlyTools = $derived(capabilities.tools.filter((tool) => tool.kind === "runtime"));

  /** 快照時間：本地時分，讓你知道這份清單是「那次 pi 啟動時」的真相 */
  const snapshotAt = $derived.by(() => {
    const stamp = capabilities.runtime?.writtenAt;
    if (!stamp) return null;
    const at = new Date(stamp);
    if (Number.isNaN(at.getTime())) return null;
    return `${at.toLocaleDateString()} ${at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
  });

  /** 快照幾分鐘前的（算不出來就 null） */
  const snapshotAgeMin = $derived.by(() => {
    const stamp = capabilities.runtime?.writtenAt;
    if (!stamp) return null;
    const at = new Date(stamp).getTime();
    if (Number.isNaN(at)) return null;
    return Math.max(0, Math.round((Date.now() - at) / 60_000));
  });

  /**
   * 快照為什麼可能是舊的：
   * - pi 沒在跑（沒綁工作區／已停）：gate 不會掛上，快照根本不會重寫。
   * - 快照太老（> 30 分）但 pi 在跑：不對勁，提醒重新拉一次。
   */
  const staleReason = $derived.by(() => {
    if (!rpc.running) return "pi 沒在跑，快照不會更新";
    if (snapshotAgeMin !== null && snapshotAgeMin > 30) return `快照是 ${snapshotAgeMin} 分鐘前的`;
    return null;
  });

  async function reload(): Promise<void> {
    if (busy) return;
    busy = true;
    try {
      await capabilities.refreshRuntime(workspace);
    } finally {
      busy = false;
    }
  }

  /** 沒在跑就叫它起來（起來之後 gate 才會重寫快照，再拉一次就會變新的） */
  async function startPi(): Promise<void> {
    if (busy) return;
    busy = true;
    try {
      const cwd = settings.workspace;
      if (!cwd) return;
      await rpc.start(cwd).catch(() => {});
      // spawn 後 gate 寫快照需要一點時間，等一下再拉
      await new Promise((resolve) => setTimeout(resolve, 1200));
      await capabilities.refreshRuntime(cwd);
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex flex-col gap-3 p-4">
  {#snippet runtimeBadge(tool: ToolInfo)}
    {#if tool.runtimeLoaded === false}
      <span
        class="shrink-0 rounded border border-destructive/40 bg-destructive/10 px-1 text-[9px] text-destructive"
        title="static 掃到但這次 pi 沒載入它（通常是擴展被關掉了）"
        >未載入</span
      >
    {:else if tool.runtimeLoaded && tool.runtimeActive === false}
      <span
        class="shrink-0 rounded border border-border/60 bg-muted px-1 text-[9px] text-muted-foreground"
        title="擴展載入了，但 defaultTools 沒把它宣告給模型"
        >未宣告</span
      >
    {:else if tool.runtimeActive}
      <span
        class="shrink-0 rounded border border-emerald-500/30 bg-emerald-500/10 px-1 text-[9px] text-emerald-400"
        title="這次 runtime 真的把它宣告給模型了"
        >執行期</span
      >
    {/if}
  {/snippet}
  <p class="text-[11px] text-muted-foreground">
    開關直接寫進 pi 的 <code class="font-mono text-[10px]">settings.json → defaultTools</code>，
    變更要重啟 pi 才生效。關掉內建的 <code class="font-mono text-[10px]">bash</code>／<code
      class="font-mono text-[10px]">read</code
    >
    會讓代理連檔案都看不到，自己要記得。
  </p>

  <!-- 執行期快照：這才是「pi 真的載入了什麼」，靜態掃描只是輔助 -->
  {#if snapshotAt}
    <div class="rounded-md border border-border/60 bg-muted/30 px-2.5 py-1.5 text-[11px]">
      <p>
        執行期快照 <span class="tabular-nums">{snapshotAt}</span>：pi 當時載入
        <span class="font-medium">{capabilities.runtime?.tools.length ?? 0}</span> 支、宣告
        <span class="font-medium">{capabilities.runtime?.active.length ?? 0}</span> 支。
        標「未載入」的就是擴展已被關掉、但原始碼還在被打開的目錄裡。
      </p>
      {#if staleReason}
        <div class="mt-1 flex flex-wrap items-center gap-1.5 border-t border-border/50 pt-1">
          <span class="text-amber-500">{staleReason}</span>
          <button
            type="button"
            class="rounded border border-border px-1.5 py-0.5 transition-colors hover:bg-accent hover:text-accent-foreground disabled:opacity-50"
            disabled={busy}
            onclick={() => void reload()}
          >
            重讀
          </button>
          {#if !rpc.running && settings.workspace}
            <button
              type="button"
              class="rounded border border-border px-1.5 py-0.5 transition-colors hover:bg-accent hover:text-accent-foreground disabled:opacity-50"
              disabled={busy}
              onclick={() => void startPi()}
            >
              {busy ? "啟動中…" : "啟動 pi 並刷新"}
            </button>
          {:else if !rpc.running}
            <span class="text-muted-foreground">先在左欄挑一個工作區</span>
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    <div
      class="rounded-md border border-dashed border-border/60 px-2.5 py-1.5 text-[11px] text-muted-foreground"
    >
      <p>
        還沒有執行期快照（gate 要在 pi 啟動時才寫）。下面看到的是靜態掃描的結果，
        「這支擴展有沒有真的載入」看不出來。
      </p>
      <div class="mt-1 flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          class="rounded border border-border px-1.5 py-0.5 transition-colors hover:bg-accent hover:text-accent-foreground disabled:opacity-50"
          disabled={busy}
          onclick={() => void reload()}
        >
          重讀
        </button>
        {#if !rpc.running}
          {#if settings.workspace}
            <button
              type="button"
              class="rounded border border-border px-1.5 py-0.5 transition-colors hover:bg-accent hover:text-accent-foreground disabled:opacity-50"
              disabled={busy}
              onclick={() => void startPi()}
            >
              {busy ? "啟動中…" : "啟動 pi 並取快照"}
            </button>
          {:else}
            <span>先在左欄挑一個工作區</span>
          {/if}
        {:else}
          <span>pi 在跑，但這次沒寫快照（gate extension 沒掛上？）</span>
        {/if}
      </div>
    </div>
  {/if}

  <section class="flex flex-col gap-1.5">
    <h4 class="px-1 text-[10px] font-medium tracking-wide text-muted-foreground/80 uppercase">
      pi 內建（{builtinTools.filter((tool) => tool.enabled).length}/{builtinTools.length}）
    </h4>
    <ul class="flex flex-col gap-1">
      {#each builtinTools as tool (tool.name)}
        <li
          class="flex items-center gap-2 rounded-md border border-border/60 px-2.5 py-2 {tool.enabled
            ? ''
            : 'opacity-55'}"
        >
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <span class="truncate font-mono text-[12px] font-medium">{tool.name}</span>
              {#if tool.defaultEnabled}
                <span class="rounded bg-muted px-1 text-[9px] text-muted-foreground">預設開</span>
              {/if}
              {@render runtimeBadge(tool)}
            </div>
            <p class="truncate text-[10px] text-muted-foreground/80">{tool.description}</p>
          </div>
          <Toggle
            checked={tool.enabled}
            onchange={(next) => void capabilities.setToolEnabled(tool.name, next)}
          />
        </li>
      {/each}
    </ul>
  </section>

  <section class="flex flex-col gap-1.5">
    <h4 class="px-1 text-[10px] font-medium tracking-wide text-muted-foreground/80 uppercase">
      擴展提供（{extensionTools.filter((tool) => tool.enabled).length}/{extensionTools.length}）
    </h4>
    {#if extensionTools.length === 0}
      <p class="px-1 py-3 text-center text-[11px] text-muted-foreground">
        沒掃到擴展註冊的工具（動態註冊的那種只能從 TUI 的 tools 清單看）
      </p>
    {:else}
      <ul class="flex flex-col gap-1">
        {#each extensionTools as tool (tool.name)}
          <li
            class="flex items-center gap-2 rounded-md border border-border/60 px-2.5 py-2 {tool.enabled
              ? ''
              : 'opacity-55'}"
          >
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-1.5">
                <span class="truncate font-mono text-[12px] font-medium">{tool.name}</span>
                {#if tool.source}
                  <span
                    class="shrink-0 truncate rounded border border-border/60 px-1 text-[9px] text-muted-foreground/80"
                    title={tool.source}
                  >
                    {tool.source}
                  </span>
                {/if}
                {@render runtimeBadge(tool)}
              </div>
              <p class="truncate text-[10px] text-muted-foreground/80">{tool.label}</p>
            </div>
            <Toggle
              checked={tool.enabled}
              onchange={(next) => void capabilities.setToolEnabled(tool.name, next)}
            />
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  {#if runtimeOnlyTools.length}
    <section class="flex flex-col gap-1.5">
      <h4 class="px-1 text-[10px] font-medium tracking-wide text-muted-foreground/80 uppercase">
        只在執行期出現（{runtimeOnlyTools.filter((tool) => tool.enabled).length}/{runtimeOnlyTools
          .length}）
      </h4>
      <p class="px-1 text-[10px] text-muted-foreground/80">
        靜態掃原始碼掃不到的（Proxy 包、動態註冊、內建 extension）：只有 pi 自己知道它們存在。
      </p>
      <ul class="flex flex-col gap-1">
        {#each runtimeOnlyTools as tool (tool.name)}
          <li
            class="flex items-center gap-2 rounded-md border border-border/60 px-2.5 py-2 {tool.enabled
              ? ''
              : 'opacity-55'}"
          >
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-1.5">
                <span class="truncate font-mono text-[12px] font-medium">{tool.name}</span>
                {#if tool.source}
                  <span
                    class="shrink-0 truncate rounded border border-border/60 px-1 text-[9px] text-muted-foreground/80"
                    title={tool.source}
                  >
                    {tool.source}
                  </span>
                {/if}
              </div>
            </div>
            <Toggle
              checked={tool.enabled}
              onchange={(next) => void capabilities.setToolEnabled(tool.name, next)}
            />
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if capabilities.paths}
    <p class="truncate font-mono text-[10px] text-muted-foreground">
      設定檔：{capabilities.paths.settings}
    </p>
  {/if}
</div>
