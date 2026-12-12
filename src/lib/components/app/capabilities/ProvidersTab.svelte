<script lang="ts">
  /**
   * 供應商頁：讀／寫 `~/.pi/agent/models.json`。
   *
   * 存檔流程是「先測連線拉 `/models`，確認 id 對得上才存」—— pi 對模型 id 很挑，
   * 打錯一個字只會在真正對話時噴 404，當場看不到。
   */
  import { capabilities, API_KINDS, type ProviderInfo, type ProviderModel } from "$lib/capabilities.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import { Button } from "$lib/components/ui/button/index.js";
  import ModelAdvanced from "$lib/components/app/capabilities/ModelAdvanced.svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Loader from "@lucide/svelte/icons/loader-circle";
  import Plug from "@lucide/svelte/icons/plug";
  import Check from "@lucide/svelte/icons/check";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";

  let { workspace }: { workspace: string | null } = $props();

  let editing = $state<ProviderInfo | null>(null);
  let creating = $state(false);
  let form = $state({ name: "", baseUrl: "", api: "openai-completions", apiKey: "" });
  /** 要把既有金鑰清掉（前端留空＝不改，清掉要另外按） */
  let clearKey = $state(false);
  /** 一行一個模型 id（pi 的 models.json 就是這樣存） */
  let modelText = $state("");
  let probing = $state(false);
  let probed = $state<string[]>([]);
  let saving = $state(false);
  /** 目前展開進階設定的模型（同一個再點一下收起來） */
  let advanced = $state<{ provider: string; model: ProviderModel } | null>(null);

  /**
   * 清單上每列的連線測試狀態（跟表單那份 `probing`／`probed` 分開）。
   *
   * 存檔時才會「先測再存」，但既有供應商可能是昨天存的——金鑰被退、端點搬走
   * 都要到真的對話才發現。所以每列給一顆：測通了標綠，失敗就地變「重試」，
   * 不用為了重測再進編輯（金鑰不用重打，後端會撈 models.json 那把）。
   */
  let rowProbe = $state<
    Record<string, { busy: boolean; error: string | null; count: number }>
  >({});

  function setRowProbe(
    name: string,
    value: { busy: boolean; error: string | null; count: number },
  ): void {
    rowProbe = { ...rowProbe, [name]: value };
  }

  async function probeRow(provider: ProviderInfo): Promise<void> {
    if (rowProbe[provider.name]?.busy) return;
    setRowProbe(provider.name, { busy: true, error: null, count: 0 });
    try {
      const ids = await capabilities.testProvider(
        provider.baseUrl,
        "",
        provider.api,
        provider.name,
      );
      setRowProbe(provider.name, {
        busy: false,
        error: ids.length === 0 ? "連得上，但 /models 沒回任何模型" : null,
        count: ids.length,
      });
    } catch (e) {
      setRowProbe(provider.name, {
        busy: false,
        error: e instanceof Error ? e.message : String(e),
        count: 0,
      });
    }
  }

  function editAdvanced(providerName: string, model: ProviderModel): void {
    advanced =
      advanced && advanced.provider === providerName && advanced.model.id === model.id
        ? null
        : { provider: providerName, model };
  }

  /** 模型 chip 上的小摘要（有設才顯示，沒設就不占位） */
  function modelHint(model: ProviderModel): string {
    const parts: string[] = [];
    if (model.contextWindow) parts.push(`${Math.round(model.contextWindow / 1024)}K`);
    if (model.vision) parts.push("vision");
    const temperature = model.sampling?.temperature;
    if (typeof temperature === "number") parts.push(`T${temperature}`);
    return parts.join(" · ");
  }

  const formOpen = $derived(creating || editing !== null);

  function startCreate(): void {
    creating = true;
    editing = null;
    form = { name: "", baseUrl: "", api: "openai-completions", apiKey: "" };
    clearKey = false;
    modelText = "";
    probed = [];
  }

  function startEdit(provider: ProviderInfo): void {
    creating = false;
    editing = provider;
    // 金鑰不會回傳到前端，欄位一律留空：留空＝保留原本那把
    form = {
      name: provider.name,
      baseUrl: provider.baseUrl,
      api: provider.api,
      apiKey: "",
    };
    clearKey = false;
    modelText = provider.models.map((model) => model.id).join("\n");
    probed = [];
  }

  function close(): void {
    creating = false;
    editing = null;
    probed = [];
  }

  const modelIds = $derived(
    modelText
      .split(/[\n,]/)
      .map((line) => line.trim())
      .filter(Boolean),
  );

  async function test(): Promise<void> {
    if (!form.baseUrl.trim()) {
      toasts.show("先填 Base URL", "error");
      return;
    }
    probing = true;
    try {
      probed = await capabilities.testProvider(
        form.baseUrl.trim(),
        form.apiKey.trim(),
        form.api,
        editing?.name ?? null,
      );
      if (probed.length === 0) {
        toasts.show("連得上，但 /models 沒回任何模型", "error");
      } else {
        toasts.show(`連線成功，讀到 ${probed.length} 個模型`);
      }
    } catch (e) {
      probed = [];
      toasts.show(e instanceof Error ? e.message : String(e), "error");
    } finally {
      probing = false;
    }
  }

  async function save(): Promise<void> {
    if (!form.name.trim()) {
      toasts.show("供應商名稱不能空白", "error");
      return;
    }
    if (!form.baseUrl.trim()) {
      toasts.show("Base URL 不能空白", "error");
      return;
    }
    if (modelIds.length === 0) {
      toasts.show("至少要有一個模型 id", "error");
      return;
    }
    saving = true;
    try {
      await capabilities.saveProvider(
        {
          name: form.name.trim(),
          baseUrl: form.baseUrl.trim(),
          api: form.api,
          apiKey: form.apiKey.trim(),
          clearKey,
          modelIds,
          originalName: editing?.name ?? null,
        },
        workspace,
      );
      close();
    } catch (e) {
      toasts.show(e instanceof Error ? e.message : String(e), "error");
    } finally {
      saving = false;
    }
  }

  async function remove(provider: ProviderInfo): Promise<void> {
    if (
      !confirm(
        `刪掉供應商「${provider.name}」？\n\n` +
          "・models.json 裡的這一段會直接消失\n" +
          "・settings.json 的 enabledModels（scoped models）裡這家的殘留也會一併收掉\n" +
          "・預設模型若指到這家，兩個鍵會一起清掉（pi 回落自己的預設）",
      )
    )
      return;
    try {
      await capabilities.deleteProvider(provider.name, workspace);
    } catch (e) {
      toasts.show(e instanceof Error ? e.message : String(e), "error");
    }
  }
</script>

<div class="flex flex-col gap-3 p-4">
  <div class="flex items-center justify-between gap-2">
    <p class="min-w-0 flex-1 text-[11px] text-muted-foreground">
      改了 providers 會直接寫進 models.json，存完重抓就有新模型（不用重啟 pi）
    </p>
    {#if !formOpen}
      <Button size="xs" variant="outline" onclick={startCreate}>
        <Plus class="size-3" />
        新增
      </Button>
    {/if}
  </div>

  {#if formOpen}
    <div class="rounded-lg border border-border/60 bg-muted/30 p-3">
      <div class="grid grid-cols-2 gap-2">
        <label class="flex flex-col gap-1">
          <span class="text-[10px] text-muted-foreground">名稱</span>
          <input
            class="h-7 rounded-md border border-border bg-background px-2 text-[11px] outline-none focus:border-ring"
            placeholder="例如 openrouter"
            bind:value={form.name}
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-[10px] text-muted-foreground">API 格式</span>
          <select
            class="h-7 rounded-md border border-border bg-background px-2 text-[11px] outline-none focus:border-ring"
            bind:value={form.api}
          >
            {#each API_KINDS as kind (kind.value)}
              <option value={kind.value}>{kind.label}（{kind.value}）</option>
            {/each}
          </select>
        </label>
        <label class="col-span-2 flex flex-col gap-1">
          <span class="text-[10px] text-muted-foreground">Base URL</span>
          <input
            class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring"
            placeholder="https://openrouter.ai/api/v1"
            bind:value={form.baseUrl}
          />
        </label>
        <label class="col-span-2 flex flex-col gap-1">
          <span class="flex items-center justify-between text-[10px] text-muted-foreground">
            <span>API Key</span>
            {#if editing?.hasKey}
              <button
                type="button"
                class="underline-offset-2 hover:underline {clearKey
                  ? 'text-destructive'
                  : ''}"
                onclick={() => (clearKey = !clearKey)}
              >
                {clearKey ? "取消清除" : `清除金鑰（已設定 ${editing.keyHint}）`}
              </button>
            {/if}
          </span>
          <input
            type="password"
            class="h-7 rounded-md border border-border bg-background px-2 font-mono text-[11px] outline-none focus:border-ring disabled:opacity-50"
            placeholder={editing?.hasKey ? "留空＝不變" : "sk-…"}
            disabled={clearKey}
            bind:value={form.apiKey}
          />
        </label>
      </div>

      <div class="mt-2 flex items-center gap-2">
        <Button size="xs" variant="outline" disabled={probing} onclick={() => void test()}>
          {#if probing}
            <Loader class="size-3 animate-spin" />
            測試中
          {:else}
            <Plug class="size-3" />
            測試連線
          {/if}
        </Button>
        {#if probed.length > 0}
          <span class="text-[10px] text-muted-foreground">點模型直接加入下面清單</span>
        {/if}
      </div>

      {#if probed.length > 0}
        <div class="mt-2 flex flex-wrap gap-1">
          {#each probed as id (id)}
            {@const picked = modelIds.includes(id)}
            <button
              type="button"
              class="flex items-center gap-1 rounded border border-border/60 px-1.5 py-0.5 font-mono text-[10px] transition-colors hover:bg-muted {picked
                ? 'text-foreground'
                : 'text-muted-foreground'}"
              onclick={() => {
                if (picked) return;
                modelText = modelText.trim() ? `${modelText.trim()}\n${id}` : id;
              }}
            >
              {#if picked}<Check class="size-2.5" />{/if}
              {id}
            </button>
          {/each}
        </div>
      {/if}

      <label class="mt-2 flex flex-col gap-1">
        <span class="text-[10px] text-muted-foreground">模型 id（一行一個）</span>
        <textarea
          class="min-h-20 rounded-md border border-border bg-background px-2 py-1 font-mono text-[11px] outline-none focus:border-ring"
          placeholder="deepseek-chat&#10;deepseek-reasoner"
          bind:value={modelText}
        ></textarea>
      </label>

      <div class="mt-3 flex items-center justify-end gap-2">
        <Button size="xs" variant="ghost" onclick={close}>取消</Button>
        <Button size="xs" disabled={saving} onclick={() => void save()}>
          {#if saving}
            <Loader class="size-3 animate-spin" />
          {/if}
          存檔
        </Button>
      </div>
    </div>
  {/if}

  {#if capabilities.providers.length === 0}
    <p class="px-1 py-4 text-center text-[11px] text-muted-foreground">
      還沒有自訂供應商（pi 用內建的那幾家跑得好好的）
    </p>
  {:else}
    <ul class="flex flex-col gap-1">
      {#each capabilities.providers as provider (provider.name)}
        {@const probe = rowProbe[provider.name]}
        <li class="flex items-start gap-2 rounded-md border border-border/60 px-2.5 py-2">
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <span class="truncate text-[12px] font-medium">{provider.name}</span>
              <span class="rounded bg-muted px-1 text-[9px] text-muted-foreground">
                {API_KINDS.find((kind) => kind.value === provider.api)?.label ?? provider.api}
              </span>
              <span class="text-[10px] text-muted-foreground">
                {provider.models.length} 個模型
              </span>
            </div>
            <div class="truncate font-mono text-[10px] text-muted-foreground">
              {provider.baseUrl}
            </div>
            <div class="mt-0.5 flex flex-wrap gap-1">
              {#each provider.models.slice(0, 6) as model (model.id)}
                <button
                  type="button"
                  class="flex items-center gap-1 rounded bg-muted/60 px-1 font-mono text-[9px] text-muted-foreground transition-colors hover:bg-muted hover:text-foreground {advanced &&
                  advanced.provider === provider.name &&
                  advanced.model.id === model.id
                    ? 'ring-1 ring-ring'
                    : ''}"
                  title="點一下改進階設定（上下文／思考強度／sampling）"
                  onclick={() => editAdvanced(provider.name, model)}
                >
                  {model.id}
                  {#if modelHint(model)}
                    <span class="opacity-70">· {modelHint(model)}</span>
                  {/if}
                </button>
              {/each}
              {#if provider.models.length > 6}
                <span class="text-[9px] text-muted-foreground">
                  +{provider.models.length - 6}
                </span>
              {/if}
            </div>

            {#if probe && !probe.busy}
              <p
                class="mt-1 truncate text-[10px] {probe.error
                  ? 'text-destructive'
                  : 'text-emerald-500'}"
                title={probe.error ?? "連線正常"}
              >
                {probe.error ?? `連線 OK · /models 回 ${probe.count} 個模型`}
              </p>
            {/if}

            {#if advanced && advanced.provider === provider.name}
              <div class="mt-2">
                <ModelAdvanced
                  provider={provider.name}
                  model={advanced.model}
                  api={provider.api}
                  {workspace}
                  onclose={() => (advanced = null)}
                />
              </div>
            {/if}
          </div>
          <Button
            size="icon-xs"
            variant="ghost"
            title={probe?.busy
              ? "測試中…"
              : probe?.error
                ? `測試失敗：${probe.error}（點一下重試）`
                : "測連線（不用重打金鑰）"}
            disabled={probe?.busy}
            onclick={() => void probeRow(provider)}
          >
            {#if probe?.busy}
              <Loader class="size-3 animate-spin" />
            {:else if probe?.error}
              <RotateCw class="size-3 text-destructive" />
            {:else}
              <Plug class="size-3" />
            {/if}
          </Button>
          <Button size="icon-xs" variant="ghost" title="進階設定" onclick={() => editAdvanced(provider.name, provider.models[0])}>
            <SlidersHorizontal class="size-3" />
          </Button>
          <Button size="icon-xs" variant="ghost" title="編輯" onclick={() => startEdit(provider)}>
            <Pencil class="size-3" />
          </Button>
          <Button size="icon-xs" variant="ghost" title="刪除" onclick={() => void remove(provider)}>
            <Trash2 class="size-3" />
          </Button>
        </li>
      {/each}
    </ul>
  {/if}

  {#if capabilities.paths}
    <p class="truncate font-mono text-[10px] text-muted-foreground">
      設定檔：{capabilities.paths.models}
    </p>
  {/if}
</div>
