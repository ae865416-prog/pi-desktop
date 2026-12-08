<script lang="ts">
  /**
   * 輸入框旁的 `⚡ 能力 N`：精簡開關清單（技能／MCP／擴展），改完就走。
   *
   * 這裡只放「最常來回切」的開關，欄位細節（金鑰、指令、路徑）留給完整設定中心 ——
   * 在 Popover 裡編設定會變成第二套編輯器。
   */
  import { capabilities } from "$lib/capabilities.svelte.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import PopoverPanelRaw from "$lib/components/app/PopoverPanel.svelte";
  import Toggle from "$lib/components/app/capabilities/Toggle.svelte";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Plug from "@lucide/svelte/icons/plug";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Zap from "@lucide/svelte/icons/zap";

  let { compact = false }: { compact?: boolean } = $props();

  const workspace = $derived(rpc.cwd ?? null);

  /** 一次最多列幾個（Popover 太長會蓋掉整個輸入框） */
  const LIMIT = 8;
</script>

<PopoverPanelRaw align="right" width="w-80">
  {#snippet trigger(toggle)}
    <button
      type="button"
      class="flex h-7 items-center gap-1 rounded-md px-1.5 text-[11px] text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground"
      title="能力開關：技能／MCP／擴展（改完要重啟 pi）"
      onclick={() => {
        void capabilities.load(workspace);
        toggle();
      }}
    >
      <Zap class="size-3" />
      {#if !compact}<span>能力</span>{/if}
      {#if capabilities.enabledCount > 0}
        <span class="tabular-nums opacity-70">{capabilities.enabledCount}</span>
      {/if}
    </button>
  {/snippet}

  <div class="flex max-h-96 flex-col">
    {#if capabilities.restartPending}
      <div
        class="flex items-center gap-1.5 border-b border-border/60 bg-amber-500/10 px-2 py-1.5 text-[10px] text-amber-600 dark:text-amber-400"
      >
        <TriangleAlert class="size-3 shrink-0" />
        改完要重啟 pi 才生效
      </div>
    {/if}

    <div class="min-h-0 flex-1 overflow-y-auto p-1">
      {#if capabilities.skills.length > 0}
        <div class="flex items-center gap-1 px-1 py-1 text-[10px] text-muted-foreground">
          <Sparkles class="size-3" />
          技能
          <span class="opacity-60">{capabilities.enabledSkills}/{capabilities.skills.length}</span>
        </div>
        {#each capabilities.skills.slice(0, LIMIT) as skill (skill.path)}
          <div class="flex items-center gap-1.5 rounded px-1 py-0.5 hover:bg-muted/50">
            <span class="min-w-0 flex-1 truncate text-[11px]" title={skill.description}>
              {skill.name}
            </span>
            <Toggle
              checked={skill.exposed}
              onchange={(next) => void capabilities.setSkillExposed(skill.path, next, workspace)}
            />
          </div>
        {/each}
        {#if capabilities.skills.length > LIMIT}
          <p class="px-1 py-0.5 text-[10px] text-muted-foreground">
            還有 {capabilities.skills.length - LIMIT} 個（完整設定裡看）
          </p>
        {/if}
      {/if}

      {#if capabilities.mcpServers.length > 0}
        <div class="mt-1 flex items-center gap-1 px-1 py-1 text-[10px] text-muted-foreground">
          <Plug class="size-3" />
          MCP
        </div>
        {#each capabilities.mcpServers.slice(0, LIMIT) as server (server.name)}
          <div class="flex items-center gap-1.5 rounded px-1 py-0.5 hover:bg-muted/50">
            <span class="min-w-0 flex-1 truncate text-[11px]">{server.name}</span>
            <Toggle
              checked={server.enabled}
              onchange={(next) => void capabilities.setMcpEnabled(server.name, next, workspace)}
            />
          </div>
        {/each}
      {/if}

      {#if capabilities.extensions.length > 0}
        <div class="mt-1 flex items-center gap-1 px-1 py-1 text-[10px] text-muted-foreground">
          <Puzzle class="size-3" />
          擴展
        </div>
        {#each capabilities.extensions.slice(0, LIMIT) as ext (ext.id)}
          <div class="flex items-center gap-1.5 rounded px-1 py-0.5 hover:bg-muted/50">
            <span class="min-w-0 flex-1 truncate text-[11px]">{ext.label}</span>
            <Toggle
              checked={ext.enabled}
              onchange={(next) =>
                void capabilities.setExtensionEnabled(ext.id, next, workspace)}
            />
          </div>
        {/each}
      {/if}

      {#if capabilities.loaded && capabilities.skills.length === 0 && capabilities.mcpServers.length === 0 && capabilities.extensions.length === 0}
        <p class="px-1 py-3 text-center text-[11px] text-muted-foreground">這裡什麼都沒設定</p>
      {/if}
    </div>

    <button
      type="button"
      class="flex shrink-0 items-center gap-1 border-t border-border/60 px-2 py-1.5 text-[11px] text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground"
      onclick={() => capabilities.openCenter("skills")}
    >
      <Settings2 class="size-3" />
      完整設定
    </button>
  </div>
</PopoverPanelRaw>
