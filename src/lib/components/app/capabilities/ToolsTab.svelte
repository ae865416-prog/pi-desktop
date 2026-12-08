<script lang="ts">
  /**
   * 工具頁：Agent 手上有哪些工具。
   *
   * 開關寫回 pi 的 `settings.json` 的 `defaultTools`（增量形式 `+名`／`-名`），
   * 所以 TUI 那邊叫 `pi --tools` 看到的也是同一份。清單有兩個來源：
   * pi 內建工具（出自 `docs/cli.md` 的表）與擴展原始碼裡 `registerTool` 註冊的
   * —— 後者抓不到的不會列出來，但也不會被動到。
   */
  import { capabilities } from "$lib/capabilities.svelte.js";
  import Toggle from "$lib/components/app/capabilities/Toggle.svelte";

  // 面板自己會重讀，workspace 只是留著給未來的「工作區層工具」用
  let { workspace: _workspace }: { workspace: string | null } = $props();

  const builtinTools = $derived(capabilities.tools.filter((tool) => tool.kind === "builtin"));
  const extensionTools = $derived(capabilities.tools.filter((tool) => tool.kind === "extension"));
</script>

<div class="flex flex-col gap-3 p-4">
  <p class="text-[11px] text-muted-foreground">
    開關直接寫進 pi 的 <code class="font-mono text-[10px]">settings.json → defaultTools</code>，
    變更要重啟 pi 才生效。關掉內建的 <code class="font-mono text-[10px]">bash</code>／<code
      class="font-mono text-[10px]">read</code
    >
    會讓代理連檔案都看不到，自己要記得。
  </p>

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

  {#if capabilities.paths}
    <p class="truncate font-mono text-[10px] text-muted-foreground">
      設定檔：{capabilities.paths.settings}
    </p>
  {/if}
</div>
