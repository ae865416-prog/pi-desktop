<script lang="ts">
  import Send from "@lucide/svelte/icons/send";
  import { onMount } from "svelte";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as Select from "$lib/components/ui/select/index.js";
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

  // 模型清單是 App.svelte 開場就抓的；這裡只是保險（例如熱更新後 store 被重建）
  onMount(() => {
    if (!rpc.models.length) void rpc.loadModels();
  });
</script>

<div class="shrink-0 border-t border-border p-3">
  <div class="rounded-lg border border-input bg-card p-2">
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
      class="selectable w-full resize-none bg-transparent text-sm outline-none placeholder:text-muted-foreground"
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
    <div class="flex flex-wrap items-center gap-x-2 gap-y-1 pt-1 text-xs text-muted-foreground">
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
          class="h-6 gap-0.5 px-1.5 text-[11px]"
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
      <span class="flex items-center gap-1">
        <span class="h-1 w-16 overflow-hidden rounded-full bg-muted">
          <span
            class="block h-full bg-primary"
            style="width: {Math.min(100, rpc.contextUsage?.percent ?? 0)}%"
          ></span>
        </span>
        上下文 {formatTokens(rpc.contextUsage?.tokens)} / {formatTokens(
          rpc.contextUsage?.contextWindow,
        )}
      </span>
      {#if rpc.turn > 0}
        <span class="flex items-center gap-1 tabular-nums" title="第幾輪／這一輪第幾個動作">
          <span>第 {rpc.turn} 輪</span>
          <span>· 第 {rpc.step} 步</span>
          {#if elapsedLabel}
            <span>· {elapsedLabel}</span>
          {/if}
        </span>
      {/if}
      <div class="ml-auto flex items-center gap-1.5">
        {#if rpc.models.length}
          <Select.Root
            type="single"
            value={modelKey}
            onValueChange={(value) => {
              if (typeof value === "string") onModelChange(value);
            }}
          >
            <Select.Trigger
              size="sm"
              class="h-6 max-w-40 gap-0.5 px-1.5 text-[11px]"
              title={rpc.model ?? "切換模型"}
            >
              <span class="truncate">{rpc.model ?? "模型"}</span>
            </Select.Trigger>
            <Select.Content>
              {#each rpc.models as model (`${model.provider}::${model.id}`)}
                <Select.Item value={`${model.provider}::${model.id}`} label={model.name}>
                  {model.name}
                </Select.Item>
              {/each}
            </Select.Content>
          </Select.Root>
        {/if}
        {#if levels.length > 1}
          <Select.Root
            type="single"
            value={thinkingValue}
            onValueChange={(value) => {
              if (typeof value === "string") void rpc.setThinkingLevel(value);
            }}
          >
            <Select.Trigger size="sm" class="h-6 gap-0.5 px-1.5 text-[11px]" title="思考強度">
              {thinkingLabels[thinkingValue] ?? thinkingValue}
            </Select.Trigger>
            <Select.Content>
              {#each levels as level (level)}
                <Select.Item value={level} label={thinkingLabels[level] ?? level}>
                  {thinkingLabels[level] ?? level}
                </Select.Item>
              {/each}
            </Select.Content>
          </Select.Root>
        {/if}
        <Button
          size="sm"
          disabled={!rpc.running || !draft.trim()}
          onclick={() => void send()}
        >
          <Send class="size-3.5" />
          送出
        </Button>
      </div>
    </div>
  </div>
</div>
