<script lang="ts">
  /**
   * 單一模型的進階設定：寫 `models.json` 那個模型物件的欄位。
   *
   * 這些欄位全部是 pi 官方欄位（`docs/models.md`）：
   * - `contextWindow`／`maxTokens`：上下文與輸出上限
   * - `reasoning` + `thinkingLevelMap`：開放哪些思考等級（off…max）
   * - `samplingParams`：temperature／top_p／top_k／min_p／presence_penalty／repetition_penalty
   * - `input: ["text","image"]`：視覺模型
   *
   * 留空＝不寫那個鍵（讓伺服器／pi 用預設），不是填 0。`samplingParams` 只對
   * OpenAI 相容 API 有作用，Anthropic 相容的會在介面上標一句。
   */
  import { untrack } from "svelte";
  import {
    capabilities,
    THINKING_LEVELS,
    type ProviderModel,
  } from "$lib/capabilities.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import { Button } from "$lib/components/ui/button/index.js";
  import Toggle from "$lib/components/app/capabilities/Toggle.svelte";
  import Loader from "@lucide/svelte/icons/loader-circle";

  let {
    provider,
    model,
    api,
    workspace,
    onclose,
  }: {
    provider: string;
    model: ProviderModel;
    api: string;
    workspace: string | null;
    onclose: () => void;
  } = $props();

  const text = (value: number | null | undefined): string =>
    value === null || value === undefined ? "" : String(value);

  // 只當初始值（之後讓使用者自由編輯），用 untrack 才不會被警告“只捕到初始值”
  const initial = untrack(() => ({
    contextWindow: text(model.contextWindow),
    maxTokens: text(model.maxTokens),
    reasoning: Boolean(model.reasoning) || model.thinkingLevels.length > 0,
    vision: model.vision,
    levels: [...model.thinkingLevels],
    temperature: text(model.sampling?.temperature),
    topP: text(model.sampling?.top_p),
    topK: text(model.sampling?.top_k),
    minP: text(model.sampling?.min_p),
    presencePenalty: text(model.sampling?.presence_penalty),
    repetitionPenalty: text(model.sampling?.repetition_penalty),
  }));

  let contextWindow = $state(initial.contextWindow);
  let maxTokens = $state(initial.maxTokens);
  let reasoning = $state(initial.reasoning);
  let vision = $state(initial.vision);
  let levels = $state<string[]>(initial.levels);
  let temperature = $state(initial.temperature);
  let topP = $state(initial.topP);
  let topK = $state(initial.topK);
  let minP = $state(initial.minP);
  let presencePenalty = $state(initial.presencePenalty);
  let repetitionPenalty = $state(initial.repetitionPenalty);
  let saving = $state(false);

  const numeric = (value: string): number | null => {
    const trimmed = value.trim();
    if (!trimmed) return null;
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) ? parsed : null;
  };

  const isOpenAi = $derived(api.startsWith("openai"));

  function toggleLevel(level: string): void {
    if (level === "off") return; // off 一定在
    levels = levels.includes(level)
      ? levels.filter((item) => item !== level)
      : [...levels, level];
    if (levels.some((item) => item !== "off")) reasoning = true;
  }

  async function save(): Promise<void> {
    const invalid = (
      [
        ["上下文大小", contextWindow],
        ["最大輸出", maxTokens],
        ["top k", topK],
      ] as const
    ).find(([, value]) => value.trim() !== "" && numeric(value) === null);
    if (invalid) {
      toasts.show(`${invalid[0]} 要填數字（或留空）`, "error");
      return;
    }
    saving = true;
    try {
      await capabilities.saveModelConfig(
        {
          provider,
          id: model.id,
          contextWindow: numeric(contextWindow),
          maxTokens: numeric(maxTokens),
          reasoning,
          vision,
          thinkingLevels: reasoning ? levels : [],
          temperature: numeric(temperature),
          topP: numeric(topP),
          topK: numeric(topK),
          minP: numeric(minP),
          presencePenalty: numeric(presencePenalty),
          repetitionPenalty: numeric(repetitionPenalty),
        },
        workspace,
      );
      onclose();
    } catch (e) {
      toasts.show(e instanceof Error ? e.message : String(e), "error");
    } finally {
      saving = false;
    }
  }
</script>

<div class="rounded-lg border border-border/60 bg-muted/20 p-3">
  <div class="flex items-start justify-between gap-2">
    <div class="min-w-0">
      <div class="truncate text-[12px] font-medium">{model.id}</div>
      <div class="text-[10px] text-muted-foreground">{provider} ・ 進階設定</div>
    </div>
    <Button size="xs" variant="ghost" onclick={onclose}>收起</Button>
  </div>

  <div class="mt-2 grid grid-cols-2 gap-2">
    <label class="flex flex-col gap-1">
      <span class="text-[10px] text-muted-foreground">上下文大小（tokens）</span>
      <input
        class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
        placeholder="例如 131072（留空＝pi 預設）"
        bind:value={contextWindow}
      />
    </label>
    <label class="flex flex-col gap-1">
      <span class="text-[10px] text-muted-foreground">最大輸出（tokens）</span>
      <input
        class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
        placeholder="例如 8192（留空＝pi 預設）"
        bind:value={maxTokens}
      />
    </label>
  </div>

  <div class="mt-2 flex items-center justify-between rounded-md border border-border/60 px-2 py-1.5">
    <div class="min-w-0">
      <div class="text-[11px]">支援思考（reasoning）</div>
      <div class="text-[10px] text-muted-foreground">
        關掉就不會出現在思考強度選單
      </div>
    </div>
    <Toggle checked={reasoning} onchange={(next) => (reasoning = next)} />
  </div>

  {#if reasoning}
    <div class="mt-2">
      <div class="text-[10px] text-muted-foreground">開放的思考強度（實際用哪一級在輸入框旁邊選）</div>
      <div class="mt-1 flex flex-wrap gap-1">
        {#each THINKING_LEVELS as level (level.value)}
          {@const on = levels.includes(level.value)}
          <button
            type="button"
            class="rounded border px-1.5 py-0.5 text-[10px] transition-colors {on
              ? 'border-ring bg-muted text-foreground'
              : 'border-border/60 text-muted-foreground hover:bg-muted/60'} {level.value === 'off'
              ? 'cursor-default'
              : ''}"
            title={level.value === "off" ? "off 一律開放，不能關" : undefined}
            onclick={() => toggleLevel(level.value)}
          >
            {level.label}
          </button>
        {/each}
      </div>
      <p class="mt-1 text-[10px] text-muted-foreground/80">
        `xhigh`／`max` 要供應商真的吃得下才有效；沒開就不會出現在選單
      </p>
    </div>
  {/if}

  <div class="mt-2 flex items-center justify-between rounded-md border border-border/60 px-2 py-1.5">
    <div class="min-w-0">
      <div class="text-[11px]">視覺模型（可以丟圖）</div>
      <div class="text-[10px] text-muted-foreground">寫入 input: text + image</div>
    </div>
    <Toggle checked={vision} onchange={(next) => (vision = next)} />
  </div>

  <div class="mt-2 grid grid-cols-2 gap-2">
    <label class="flex flex-col gap-1">
      <span class="text-[10px] text-muted-foreground">溫度 temperature</span>
      <input
        class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
        placeholder="0 ~ 2，留空＝不指定"
        bind:value={temperature}
      />
    </label>
    <label class="flex flex-col gap-1">
      <span class="text-[10px] text-muted-foreground">top P</span>
      <input
        class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
        placeholder="0 ~ 1"
        bind:value={topP}
      />
    </label>
    <label class="flex flex-col gap-1">
      <span class="text-[10px] text-muted-foreground">top K</span>
      <input
        class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
        placeholder="例如 40（0＝不限）"
        bind:value={topK}
      />
    </label>
    <label class="flex flex-col gap-1">
      <span class="text-[10px] text-muted-foreground">Min P</span>
      <input
        class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
        placeholder="0 ~ 1"
        bind:value={minP}
      />
    </label>
    <label class="flex flex-col gap-1">
      <span class="text-[10px] text-muted-foreground">Presence Penalty</span>
      <input
        class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
        placeholder="-2 ~ 2"
        bind:value={presencePenalty}
      />
    </label>
    <label class="flex flex-col gap-1">
      <span class="text-[10px] text-muted-foreground">Repetition Penalty</span>
      <input
        class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
        placeholder="0 ~ 2（llama.cpp 系常用）"
        bind:value={repetitionPenalty}
      />
    </label>
  </div>

  {#if !isOpenAi}
    <p class="mt-2 text-[10px] text-amber-600 dark:text-amber-400">
      這家是 {api}：sampling 參數（溫度那六顆）pi 只對 OpenAI 相容 API 送出，這裡填了不會生效
    </p>
  {/if}

  <div class="mt-3 flex items-center justify-end gap-2">
    <Button size="xs" disabled={saving} onclick={() => void save()}>
      {#if saving}
        <Loader class="size-3 animate-spin" />
      {/if}
      存檔
    </Button>
  </div>
</div>
