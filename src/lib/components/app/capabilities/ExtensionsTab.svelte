<script lang="ts">
  /**
   * 擴展頁：pi 的 extension（`settings.json` 的 `extensions` 陣列 ＋ 工作區的 `extensions/`）。
   *
   * 內建的那些只能停用不能刪（`removable: false`）—— 刪了會連 pi 自己的功能都不見。
   */
  import { capabilities } from "$lib/capabilities.svelte.js";
  import Toggle from "$lib/components/app/capabilities/Toggle.svelte";

  let { workspace }: { workspace: string | null } = $props();

  const scopeLabel: Record<string, string> = {
    builtin: "內建",
    user: "使用者",
    project: "工作區",
    package: "套件",
  };

  const kindLabel: Record<string, string> = {
    builtin: "內建",
    extension: "擴展",
    tui: "TUI",
    package: "套件",
  };

  const kindHint: Record<string, string> = {
    extension: "hook、工具註冊、context 注入這種都在這類，GUI 一樣生效",
    tui: "只影響 pi 終端機畫面，GUI 看不到效果，但開關還是有效",
    package: "npm 套件提供的擴展",
    builtin: "pi 自己內建的",
  };
</script>

<div class="flex flex-col gap-3 p-4">
  <p class="text-[11px] text-muted-foreground">
    關掉的擴展只是不載入；內建的只能停用，檔案刪不掉（那是 pi 自己的）。
    <span class="text-muted-foreground/80"
      >標「TUI」的只影響終端機畫面；標「擴展」或「套件」的 hook／context／工具註冊在 GUI 一樣會跑</span
    >
  </p>

  {#if capabilities.extensions.length === 0}
    <p class="px-1 py-4 text-center text-[11px] text-muted-foreground">沒有擴展</p>
  {:else}
    <ul class="flex flex-col gap-1">
      {#each capabilities.extensions as ext (ext.id)}
        <li
          class="flex items-center gap-2 rounded-md border border-border/60 px-2.5 py-2 {ext.enabled
            ? ''
            : 'opacity-55'}"
        >
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <span class="truncate text-[12px] font-medium">{ext.label}</span>
              <span class="rounded bg-muted px-1 text-[9px] text-muted-foreground">
                {scopeLabel[ext.scope] ?? ext.scope}
              </span>
              {#if ext.kind !== "builtin"}
                <span
                  class="shrink-0 rounded border border-border/60 px-1 text-[9px] text-muted-foreground/80"
                  title={kindHint[ext.kind]}
                >
                  {kindLabel[ext.kind]}
                </span>
              {/if}
            </div>
            <p class="truncate font-mono text-[9px] text-muted-foreground/70">{ext.id}</p>
          </div>
          <Toggle
            checked={ext.enabled}
            onchange={(next) =>
              void capabilities.setExtensionEnabled(ext.id, next, workspace)}
          />
        </li>
      {/each}
    </ul>
  {/if}

  {#if capabilities.paths}
    <p class="truncate font-mono text-[10px] text-muted-foreground">
      設定檔：{capabilities.paths.settings}
    </p>
  {/if}
</div>
