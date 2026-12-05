<script lang="ts">
  import Send from "@lucide/svelte/icons/send";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as Select from "$lib/components/ui/select/index.js";
  import { rpc, type Tier } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  const tierOptions: { value: Tier; label: string; hint: string }[] = [
    { value: "readonly", label: "僅查看", hint: "只能讀檔，任何寫入工具都會被拒絕" },
    { value: "confirm", label: "確認", hint: "寫入檔案與危險 bash 都要你同意才執行" },
    { value: "full", label: "全開", hint: "pi 預設權限（仍限制在工作區內）" },
  ];

  let draft = $state("");
  let pendingText = $state("");

  const thinkingLabels: Record<string, string> = {
    off: "不思考",
    minimal: "最小",
    low: "低",
    medium: "中",
    high: "高",
    xhigh: "超高",
    max: "最大",
  };

  /** 選單值用 `provider::id`，才不會撞名 */
  const modelKey = $derived(rpc.modelProvider && rpc.modelId ? `${rpc.modelProvider}::${rpc.modelId}` : "");
  const thinkingValue = $derived(rpc.thinkingLevel ?? settings.thinkingLevel);

  function onModelChange(key: string): void {
    const split = key.indexOf("::");
    if (split <= 0) return;
    void rpc.setModel(key.slice(0, split), key.slice(split + 2));
  }

  async function send(): Promise<void> {
    const text = draft;
    if (!text.trim()) return;
    draft = "";
    await rpc.send(text);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void send();
    }
  }

  function formatTokens(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    if (value >= 1000) return `${(value / 1000).toFixed(1)}k`;
    return String(value);
  }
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
      bind:value={draft}
      onkeydown={onKeydown}
      rows="2"
      class="selectable w-full resize-none bg-transparent text-sm outline-none placeholder:text-muted-foreground"
      placeholder={rpc.running ? "輸入訊息，Enter 送出，Shift+Enter 換行" : "先綁定工作區並開新會話"}
      disabled={!rpc.running}
    ></textarea>
    <div class="flex flex-wrap items-center gap-x-2 gap-y-1 pt-1 text-xs text-muted-foreground">
      <div class="flex items-center rounded-md border border-border p-0.5" role="group" aria-label="權限">
        {#each tierOptions as option (option.value)}
          <button
            type="button"
            class="rounded px-2 py-0.5 text-[11px] transition-colors {rpc.tier === option.value
              ? 'bg-primary text-primary-foreground'
              : 'hover:text-foreground'}"
            title={option.hint}
            onclick={() => void rpc.setTier(option.value)}
          >
            {option.label}
          </button>
        {/each}
      </div>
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
        {#if rpc.thinkingLevels.length > 1}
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
              {#each rpc.thinkingLevels as level (level)}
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
