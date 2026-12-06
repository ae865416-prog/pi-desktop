<script lang="ts">
  import Send from "@lucide/svelte/icons/send";
  import Check from "@lucide/svelte/icons/check";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import Cpu from "@lucide/svelte/icons/cpu";
  import DatabaseZap from "@lucide/svelte/icons/database-zap";
  import ListOrdered from "@lucide/svelte/icons/list-ordered";
  import Search from "@lucide/svelte/icons/search";
  import Zap from "@lucide/svelte/icons/zap";
  import { onMount, tick } from "svelte";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as Select from "$lib/components/ui/select/index.js";
  import PopoverPanel from "$lib/components/app/PopoverPanel.svelte";
  import { rpc, type SlashCommand, type Tier } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  const tierOptions: { value: Tier; label: string; hint: string }[] = [
    { value: "readonly", label: "僅查看", hint: "只能讀檔，任何寫入工具都會被拒絕" },
    { value: "confirm", label: "確認", hint: "寫入檔案與危險 bash 都要你同意才執行" },
    { value: "full", label: "全開", hint: "pi 預設權限（仍限制在工作區內）" },
  ];

  let draft = $state("");
  let pendingText = $state("");
  let textarea = $state<HTMLTextAreaElement | null>(null);
  /** 整個對話框的外框（拿它算「除了輸入區以外還佔多少」） */
  let composerRoot = $state<HTMLDivElement | null>(null);
  /** 斜線指令選單選到第幾筆 */
  let menuIndex = $state(0);

  const thinkingLabels: Record<string, string> = {
    off: "不思考",
    minimal: "最小",
    low: "低",
    medium: "中",
    high: "高",
    xhigh: "超高",
    max: "最大",
  };

  /**
   * 自己接的斜線指令：pi 的內建號令是 TUI 專屬，RPC 沒有對應入口，
   * 所以這裡只列真的接得上的（走 RPC 命令），其餘交给 `prompt` 展開的 extension／prompt template／skill。
   */
  const clientCommands: SlashCommand[] = [
    { name: "compact", description: "壓縮上下文，可接補充指示", source: "client" },
    { name: "new", description: "開一個新會話", source: "client" },
    { name: "stop", description: "中止目前這一轪", source: "client" },
    { name: "name", description: "命名目前會話（/name 名稱）", source: "client" },
    { name: "reload", description: "重載 extension／skill／設定（重開 pi 接續同一個會話）", source: "client" },
  ];

  /** 選單值用 `provider::id`，才不會撞名 */
  const modelKey = $derived(rpc.modelProvider && rpc.modelId ? `${rpc.modelProvider}::${rpc.modelId}` : "");
  const thinkingValue = $derived(rpc.thinkingLevel ?? settings.thinkingLevel);
  /** 思考級距（含 `off`）：由目前模型的 thinkingLevelMap 自己算，換模型立刻對上 */
  const levels = $derived(rpc.availableThinkingLevels);
  /** pi 回報 + 自接的，去重（同名以 client 為優先） */
  const allCommands = $derived.by(() => {
    const seen = new Set(clientCommands.map((command) => command.name));
    return [...clientCommands, ...rpc.commands.filter((command) => !seen.has(command.name))];
  });

  /** `/` 開頭且還沒有空白 → 開選單，邊打邊篩 */
  const query = $derived.by(() => {
    if (!draft.startsWith("/") || /\s/.test(draft)) return null;
    return draft.slice(1).toLowerCase();
  });
  const matches = $derived.by(() => {
    if (query === null) return [];
    return allCommands
      .filter((command) => command.name.toLowerCase().includes(query))
      .slice(0, 8);
  });
  const menuOpen = $derived(matches.length > 0 && draft.startsWith("/") && !/\s/.test(draft));

  function complete(command: SlashCommand): void {
    draft = `/${command.name} `;
    menuIndex = 0;
    textarea?.focus();
  }

  function onModelChange(key: string): void {
    const split = key.indexOf("::");
    if (split <= 0) return;
    void rpc.setModel(key.slice(0, split), key.slice(split + 2));
  }

  async function send(): Promise<void> {
    const text = draft;
    if (!text.trim()) return;
    draft = "";
    menuIndex = 0;
    // 自接的斜線指令先攔下來，走對應的 RPC
    const slash = /^\/([a-z-]+)(?:\s+([\s\S]*))?$/i.exec(text.trim());
    if (slash) {
      const name = slash[1].toLowerCase();
      const rest = slash[2]?.trim() ?? "";
      if (clientCommands.some((command) => command.name === name)) {
        if (name === "compact") await rpc.compact(rest || undefined);
        else if (name === "new") await rpc.newSession();
        else if (name === "stop") await rpc.stopRun();
        else if (name === "name") await rpc.nameSession(rest);
        else if (name === "reload") await rpc.reloadRuntime();
        return;
      }
    }
    await rpc.send(text);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (menuOpen) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        menuIndex = (menuIndex + 1) % matches.length;
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        menuIndex = (menuIndex - 1 + matches.length) % matches.length;
        return;
      }
      if (event.key === "Tab" || (event.key === "Enter" && !event.shiftKey)) {
        const picked = matches[menuIndex];
        if (picked) {
          event.preventDefault();
          complete(picked);
          return;
        }
      }
      if (event.key === "Escape") {
        event.preventDefault();
        draft = "";
        return;
      }
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void send();
    }
  }

  const tierLabel = (value: Tier): string =>
    tierOptions.find((option) => option.value === value)?.label ?? value;

  function formatTokens(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    // 1000.0K 很難讀，直接進位成 M
    if (value >= 1_000_000) {
      return `${(value / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
    }
    if (value >= 1000) return `${(value / 1000).toFixed(1)}k`;
    return String(value);
  }

  /** 正在跑就每 200ms 更新一次計時（agent 回報結束才停） */
  let now = $state(Date.now());
  const timerRunning = $derived(rpc.runStartedAt !== null || rpc.streaming);
  $effect(() => {
    if (!timerRunning) return;
    now = Date.now();
    const timer = setInterval(() => {
      now = Date.now();
    }, 200);
    return () => clearInterval(timer);
  });

  function formatDuration(ms: number): string {
    const total = Math.max(0, Math.round(ms / 1000));
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor((total % 3600) / 60);
    const seconds = total % 60;
    const pad = (value: number) => String(value).padStart(2, "0");
    return hours > 0
      ? `${hours}:${pad(minutes)}:${pad(seconds)}`
      : `${minutes}:${pad(seconds)}`;
  }

  const elapsedLabel = $derived.by(() => {
    if (rpc.runStartedAt !== null) return formatDuration(now - rpc.runStartedAt);
    if (rpc.lastRunMs !== null) return formatDuration(rpc.lastRunMs);
    return "";
  });

  function formatPercent(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    return `${value.toFixed(value >= 99.95 ? 0 : 1)}%`;
  }

  function formatCost(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    return `$${value.toFixed(4)}`;
  }

  function formatSpeed(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    return `${value.toFixed(value >= 10 ? 0 : 1)} tok/s`;
  }

  /** 目前模型的顯示名（清單裡有就用 name，沒有就退回 id） */
  const modelLabel = $derived(rpc.currentModelInfo?.name ?? rpc.model ?? "模型");

  // 對話框底排的控制項：不要邊框，只有滑鼠移到上面才浮出底色（跟參考畫面一樣）
  const ghostSelect =
    "h-6 gap-0.5 border-0 bg-transparent px-1.5 text-[11px] shadow-none hover:bg-muted/60 dark:bg-transparent dark:hover:bg-muted/60";
  /** 底排那些可點開的小格子 */
  const ghostChip =
    "flex items-center gap-1 rounded-md px-1.5 py-0.5 tabular-nums transition-colors hover:bg-muted/60 hover:text-foreground";

  /** 模型選單裡的搜尋字串（模型很多，跟參考畫面一樣可以邊打邊篩） */
  let modelFilter = $state("");
  const filteredModels = $derived.by(() => {
    const query = modelFilter.trim().toLowerCase();
    if (!query) return rpc.models;
    return rpc.models.filter(
      (model) =>
        model.name.toLowerCase().includes(query) || model.id.toLowerCase().includes(query),
    );
  });

  /** 上下文還剩多少可以塞 */
  const remainingTokens = $derived.by(() => {
    const usage = rpc.contextUsage;
    if (!usage?.tokens || !usage.contextWindow) return null;
    return Math.max(0, usage.contextWindow - usage.tokens);
  });

  // 模型清單是 App.svelte 開場就抓的；這裡只是保險（例如熱更新後 store 被重建）
  onMount(() => {
    if (!rpc.models.length) void rpc.loadModels();
    // 視窗變高變矮，可用高度也跟著變
    window.addEventListener("resize", fitTextarea);
    return () => window.removeEventListener("resize", fitTextarea);
  });

  /**
   * 輸入框跟著內容長高（參考畫面：打長文時整個對話框往上推，訊息區讓位）。
   * 上限是中間那一欄的一半高，再多就自己出捲軸。
   */
  function fitTextarea(): void {
    const el = textarea;
    if (!el) return;
    // 先歸零才量得到真實內容高度（不歸零只會越長越高）
    el.style.height = "auto";
    const chrome = composerRoot ? composerRoot.clientHeight - el.offsetHeight : 0;
    // 可用高度取「中間那一欄」的高度（不是外框的父節點，那只是 p-3 的 wrapper）
    const pane = composerRoot?.closest("main")?.clientHeight ?? window.innerHeight;
    const max = Math.max(72, pane * 0.5 - chrome);
    el.style.height = `${Math.min(el.scrollHeight, max)}px`;
  }

  // 內容一變就重算：draft 是 bind:value 綁的 $state，這裡讀它就會被追蹤
  $effect(() => {
    void draft;
    void tick().then(fitTextarea);
  });
</script>

<!-- 對話框不要吃滿整欄（滿版看起來很佔空間）：置中、目前試用 2/3 寬 -->
<div class="mx-auto w-2/3 shrink-0 p-3">
  <div
    bind:this={composerRoot}
    class="rounded-2xl bg-muted/50 p-2.5 transition-colors focus-within:bg-muted/70"
  >
    {#if rpc.pending}
      <div class="mb-2 rounded-md border border-primary/40 bg-primary/5 p-2 text-xs">
        <div class="font-medium whitespace-pre-wrap">{rpc.pending.title}</div>
        {#if rpc.pending.message}
          <div
            class="mt-1 max-h-32 overflow-y-auto whitespace-pre-wrap font-mono text-muted-foreground"
          >
            {rpc.pending.message}
          </div>
        {/if}
        {#if rpc.pending.method === "input" || rpc.pending.method === "editor"}
          <input
            bind:value={pendingText}
            placeholder={rpc.pending.placeholder ?? "輸入內容"}
            class="mt-2 w-full rounded border border-input bg-background px-2 py-1 text-sm outline-none"
          />
        {/if}
        <div class="mt-2 flex flex-wrap gap-1.5">
          {#if rpc.pending.method === "select"}
            {#each rpc.pending.options ?? ["允許", "拒絕"] as option (option)}
              <Button
                size="sm"
                variant={option.includes("拒絕") ? "outline" : "default"}
                onclick={() => void rpc.answer(option)}
              >
                {option}
              </Button>
            {/each}
          {:else if rpc.pending.method === "confirm"}
            <Button size="sm" onclick={() => void rpc.answer("是")}>允許</Button>
            <Button size="sm" variant="outline" onclick={() => void rpc.answer(null)}>拒絕</Button>
          {:else}
            <Button size="sm" onclick={() => void rpc.answer(pendingText)}>送出</Button>
            <Button size="sm" variant="outline" onclick={() => void rpc.answer(null)}>取消</Button>
          {/if}
          {#if rpc.pending.timeout}
            <span class="self-center text-muted-foreground">
              {Math.round(rpc.pending.timeout / 1000)} 秒內沒回就自動拒絕
            </span>
          {/if}
        </div>
      </div>
    {/if}
    <textarea
      bind:this={textarea}
      bind:value={draft}
      onkeydown={onKeydown}
      rows="2"
      class="selectable block max-h-[50vh] w-full resize-none overflow-y-auto bg-transparent text-sm outline-none placeholder:text-muted-foreground"
      placeholder={rpc.running ? "輸入訊息，Enter 送出，Shift+Enter 換行；/ 開指令選單" : "先在左欄選工作區（選完會自動開會話）"}
      disabled={!rpc.running}
    ></textarea>
    {#if menuOpen}
      <div
        class="mb-1 max-h-56 overflow-y-auto rounded-md border border-border bg-popover p-1 text-xs shadow-md"
      >
        {#each matches as command, index (command.name)}
          <button
            type="button"
            class="flex w-full items-baseline gap-2 rounded px-2 py-1 text-left transition-colors {index === menuIndex
              ? 'bg-accent text-accent-foreground'
              : 'hover:bg-accent/50'}"
            onmouseenter={() => (menuIndex = index)}
            onclick={() => complete(command)}
          >
            <span class="font-mono">/{command.name}</span>
            {#if command.description}
              <span class="truncate text-muted-foreground">{command.description}</span>
            {/if}
            <span class="ml-auto shrink-0 text-[10px] text-muted-foreground">{command.source}</span>
          </button>
        {/each}
      </div>
    {/if}
    <div class="chip-row flex flex-wrap items-center gap-x-2 gap-y-1 pt-1 text-xs text-muted-foreground">
      <!-- 權限：三段收成一個「往上展開」的選單，按鈕文字就是目前這一段 -->
      <Select.Root
        type="single"
        value={rpc.tier}
        onValueChange={(value) => {
          if (typeof value === "string") void rpc.setTier(value as Tier);
        }}
      >
        <Select.Trigger
          size="sm"
          class={ghostSelect}
          title={tierOptions.find((option) => option.value === rpc.tier)?.hint ?? "權限"}
        >
          {tierLabel(rpc.tier)}
        </Select.Trigger>
        <Select.Content side="top">
          {#each tierOptions as option (option.value)}
            <Select.Item value={option.value} label={option.label}>
              <div class="flex flex-col">
                <span>{option.label}</span>
                <span class="text-[10px] text-muted-foreground">{option.hint}</span>
              </div>
            </Select.Item>
          {/each}
        </Select.Content>
      </Select.Root>
      <!-- 上下文：點開看用量明細 -->
      <PopoverPanel width="w-72">
        {#snippet trigger(toggle)}
          <button
            type="button"
            class="{ghostChip} chip"
            title="上下文用量（點開看明細）"
            onclick={toggle}
          >
            <span class="h-1 w-12 overflow-hidden rounded-full bg-muted">
              <span
                class="block h-full bg-primary"
                style="width: {Math.min(100, rpc.contextUsage?.percent ?? 0)}%"
              ></span>
            </span>
            <span class="chip-label">上下文</span>
            {formatTokens(rpc.contextUsage?.tokens)}
          </button>
        {/snippet}
        <div class="space-y-1 p-2">
          <div class="mb-1.5 font-medium text-foreground">上下文用量</div>
          {@render statRow("已用", formatTokens(rpc.contextUsage?.tokens))}
          {@render statRow("視窗大小", formatTokens(rpc.contextUsage?.contextWindow))}
          {@render statRow("還剩", formatTokens(remainingTokens))}
          {@render statRow("使用率", formatPercent(rpc.contextUsage?.percent))}
          <div class="border-t border-border/60 pt-1.5 text-[10px] leading-relaxed text-muted-foreground">
            滿了 pi 會自己壓縮，也可以手動 <span class="font-mono">/compact</span>
          </div>
        </div>
      </PopoverPanel>

      <!-- 輪次／動作 -->
      <PopoverPanel width="w-64">
        {#snippet trigger(toggle)}
          <button type="button" class="{ghostChip} chip" title="第幾輪、這一輪第幾個動作（點開看明細）" onclick={toggle}>
            <ListOrdered class="size-3 shrink-0" />
            <span class="chip-label">輪次</span>
            {rpc.turn} 輪 · {rpc.step} 步
          </button>
        {/snippet}
        <div class="space-y-1 p-2">
          <div class="mb-1.5 font-medium text-foreground">這一輪</div>
          {@render statRow("輪數", String(rpc.turn))}
          {@render statRow("目前第幾步", String(rpc.step))}
          {@render statRow("耗時", elapsedLabel || "—")}
          <div class="mt-2 mb-1.5 font-medium text-foreground">整個會話</div>
          {@render statRow("你的訊息", String(rpc.stats?.userMessages ?? "—"))}
          {@render statRow("pi 的回覆", String(rpc.stats?.assistantMessages ?? "—"))}
          {@render statRow("工具呼叫", String(rpc.stats?.toolCalls ?? "—"))}
          {@render statRow("成本", formatCost(rpc.stats?.cost))}
        </div>
      </PopoverPanel>

      <!-- 速度 -->
      <PopoverPanel width="w-64">
        {#snippet trigger(toggle)}
          <button type="button" class="{ghostChip} chip" title="輸出速度（點開看明細）" onclick={toggle}>
            <Zap class="size-3 shrink-0" />
            <span class="chip-label">速度</span>
            {formatSpeed(rpc.tokensPerSecond)}
          </button>
        {/snippet}
        <div class="space-y-1 p-2">
          <div class="mb-1.5 font-medium text-foreground">輸出速度</div>
          {@render statRow("這一輪", formatSpeed(rpc.tokensPerSecond))}
          {@render statRow("已跑", rpc.runStartedAt === null ? (elapsedLabel || "—") : elapsedLabel)}
          {@render statRow("累計輸出", formatTokens(rpc.stats?.tokens.output))}
          <div class="border-t border-border/60 pt-1.5 text-[10px] leading-relaxed text-muted-foreground">
            跑的時候每 0.4 秒更新一次
          </div>
        </div>
      </PopoverPanel>

      <!-- 緩存命中 -->
      <PopoverPanel width="w-64">
        {#snippet trigger(toggle)}
          <button type="button" class="{ghostChip} chip" title="提示詞快取命中率（點開看明細）" onclick={toggle}>
            <DatabaseZap class="size-3 shrink-0" />
            <span class="chip-label">緩存命中</span>
            {formatPercent(rpc.cacheHitPercent)}
          </button>
        {/snippet}
        <div class="space-y-1 p-2">
          <div class="mb-1.5 font-medium text-foreground">提示詞快取</div>
          {@render statRow("命中率", formatPercent(rpc.cacheHitPercent))}
          {@render statRow("讀到快取", formatTokens(rpc.stats?.tokens.cacheRead))}
          {@render statRow("新寫快取", formatTokens(rpc.stats?.tokens.cacheWrite))}
          {@render statRow("沒命中", formatTokens(rpc.stats?.tokens.input))}
          {@render statRow("總計", formatTokens(rpc.stats?.tokens.total))}
        </div>
      </PopoverPanel>

      <div class="ml-auto flex items-center gap-1.5">
        {#if rpc.models.length}
          <!-- 模型＋思考檔位：同一顆按鈕，展開後左邊選模型、右邊選思考 -->
          <PopoverPanel align="right" width="w-[26rem]">
            {#snippet trigger(toggle)}
              <button
                type="button"
                class="chip flex h-6 max-w-56 items-center gap-1 rounded-md px-1.5 text-[11px] transition-colors hover:bg-muted/60"
                title="模型與思考檔位"
                onclick={toggle}
              >
                <Cpu class="size-3 shrink-0" />
                <span class="truncate chip-label">{modelLabel}</span>
                <span class="shrink-0 text-muted-foreground chip-label">
                  {thinkingLabels[thinkingValue] ?? thinkingValue}
                </span>
                <ChevronUp class="size-3 shrink-0 opacity-60" />
              </button>
            {/snippet}
            <div class="flex h-72">
              <div class="flex min-w-0 flex-1 flex-col border-r border-border/60">
                <div class="flex items-center gap-1 border-b border-border/60 px-2 py-1.5">
                  <Search class="size-3 shrink-0 text-muted-foreground" />
                  <input
                    class="min-w-0 flex-1 bg-transparent text-[11px] outline-none placeholder:text-muted-foreground"
                    placeholder="搜尋模型"
                    bind:value={modelFilter}
                  />
                </div>
                <div class="min-h-0 flex-1 overflow-y-auto p-1">
                  {#each filteredModels as model (`${model.provider}::${model.id}`)}
                    {@const key = `${model.provider}::${model.id}`}
                    <button
                      type="button"
                      class="flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-[11px] transition-colors hover:bg-muted/60 {key ===
                      modelKey
                        ? 'text-foreground'
                        : 'text-muted-foreground'}"
                      onclick={() => onModelChange(key)}
                    >
                      <Check class="size-3 shrink-0 {key === modelKey ? 'opacity-100' : 'opacity-0'}" />
                      <span class="truncate">{model.name}</span>
                      <span class="ml-auto shrink-0 text-[10px] opacity-60">{model.provider}</span>
                    </button>
                  {/each}
                  {#if filteredModels.length === 0}
                    <div class="px-2 py-4 text-center text-[11px] text-muted-foreground">找不到模型</div>
                  {/if}
                </div>
              </div>
              <div class="flex w-32 flex-col">
                <div class="border-b border-border/60 px-2 py-1.5 text-[11px] text-muted-foreground">思考檔位</div>
                <div class="min-h-0 flex-1 overflow-y-auto p-1">
                  {#each levels as level (level)}
                    <button
                      type="button"
                      class="flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-[11px] transition-colors hover:bg-muted/60 {level ===
                      thinkingValue
                        ? 'text-foreground'
                        : 'text-muted-foreground'}"
                      onclick={() => void rpc.setThinkingLevel(level)}
                    >
                      <Check class="size-3 shrink-0 {level === thinkingValue ? 'opacity-100' : 'opacity-0'}" />
                      <span class="truncate">{thinkingLabels[level] ?? level}</span>
                    </button>
                  {/each}
                </div>
              </div>
            </div>
          </PopoverPanel>
        {/if}
        <Button
          size="sm"
          disabled={!rpc.running || !draft.trim()}
          onclick={() => void send()}
        >
          <Send class="size-3.5" />
          <span class="chip-label">送出</span>
        </Button>
      </div>
    </div>
  </div>
</div>

<!-- 明細列：左標籤右數值（上面那些小格子點開後用） -->
{#snippet statRow(label: string, value: string)}
  <div class="flex items-baseline justify-between gap-3">
    <span class="text-muted-foreground">{label}</span>
    <span class="tabular-nums text-foreground">{value}</span>
  </div>
{/snippet}

<style>
  /* 窄欄底排：只留 icon＋數值，滑過才吐出文字（避免整排換行變成兩三層） */
  .chip-row {
    container-type: inline-size;
  }

  @container (max-width: 34rem) {
    .chip-label {
      display: none;
    }

    .chip:hover .chip-label,
    .chip:focus-visible .chip-label {
      display: inline;
    }
  }
</style>
