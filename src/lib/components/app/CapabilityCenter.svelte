<script lang="ts">
  /**
   * 統一設定中心：Dialog ＋ 左側導覽四分頁（供應商／技能／MCP／擴展）。
   *
   * 開關狀態放在 `capabilities` store 而不是 props —— 入口有三個（左欄 `⚙️ 設定`、
   * 左欄 `🧩 能力`、輸入框的 `⚡ 能力` Popover 裡的「完整設定」），
   * 不同子樹的元件都要叫得動，結果只會有一份對話框。
   */
  import { capabilities } from "$lib/capabilities.svelte.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import * as Dialog from "$lib/components/ui/dialog/index.js";
  import { Button } from "$lib/components/ui/button/index.js";
  import Cpu from "@lucide/svelte/icons/cpu";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Plug from "@lucide/svelte/icons/plug";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Loader from "@lucide/svelte/icons/loader-circle";
  import ProvidersTab from "$lib/components/app/capabilities/ProvidersTab.svelte";
  import SkillsTab from "$lib/components/app/capabilities/SkillsTab.svelte";
  import McpTab from "$lib/components/app/capabilities/McpTab.svelte";
  import ExtensionsTab from "$lib/components/app/capabilities/ExtensionsTab.svelte";
  import ToolsTab from "$lib/components/app/capabilities/ToolsTab.svelte";
  import RulesTab from "$lib/components/app/capabilities/RulesTab.svelte";
  import Wrench from "@lucide/svelte/icons/wrench";
  import ScrollText from "@lucide/svelte/icons/scroll-text";

  type TabKey = "providers" | "skills" | "mcp" | "extensions" | "tools" | "rules";

  const tabs: { key: TabKey; label: string; hint: string; icon: typeof Cpu }[] = [
    { key: "providers", label: "模型供應商", hint: "models.json", icon: Cpu },
    { key: "skills", label: "技能庫", hint: "SKILL.md", icon: Sparkles },
    { key: "mcp", label: "MCP 伺服器", hint: "mcp.json", icon: Plug },
    { key: "extensions", label: "擴展", hint: "extensions", icon: Puzzle },
    { key: "tools", label: "Agent 工具", hint: "defaultTools", icon: Wrench },
    { key: "rules", label: "規則", hint: "agentrule-state.json", icon: ScrollText },
  ];

  const workspace = $derived(rpc.cwd ?? null);
  let restarting = $state(false);

  // 開著才讀（不然一啟動就掃四個目錄，跟模型探測撞在一起）
  $effect(() => {
    if (capabilities.centerOpen) void capabilities.load(workspace);
  });

  // 每輪跑完 gate extension 會重寫 runtime 快照（`turn_end`），模型一停就補讀一次，
  // 不然「執行期」徽章會停在面板打開那一刻的舊狀態
  $effect(() => {
    if (!capabilities.centerOpen) return;
    if (rpc.streaming) return;
    void capabilities.refreshRuntime(workspace);
  });

  /** 重啟 pi：skills／extensions／mcp.json 沒有熱重載，只能整支重跑 */
  async function restartPi(): Promise<void> {
    const cwd = rpc.cwd;
    if (!cwd) {
      toasts.show("還沒有開工作區", "error");
      return;
    }
    restarting = true;
    try {
      // 重啟同一顆（重載設定用），不是開新會話 → 不問規則
      await rpc.start(cwd, rpc.tier, rpc.sessionPath ?? undefined, { askRule: false });
      capabilities.markRestarted();
      toasts.show("pi 已重啟，新設定生效");
    } catch (e) {
      toasts.show(e instanceof Error ? e.message : String(e), "error");
    } finally {
      restarting = false;
    }
  }
</script>

<Dialog.Root
  open={capabilities.centerOpen}
  onOpenChange={(next) => (capabilities.centerOpen = next)}
>
  <Dialog.Content class="flex h-[min(82vh,660px)] max-w-3xl flex-col gap-0 overflow-hidden p-0 sm:max-w-3xl">
    <Dialog.Header class="shrink-0 border-b border-border/60 px-4 py-3">
      <Dialog.Title class="text-sm">設定中心</Dialog.Title>
      <Dialog.Description class="text-[11px]">
        直接改 pi 自己的設定檔，桌面版不另存一份 —— TUI 那邊看到的就是同一份
      </Dialog.Description>
    </Dialog.Header>

    {#if capabilities.restartPending}
      <div
        class="flex shrink-0 items-center gap-2 border-b border-border/60 bg-amber-500/10 px-4 py-2 text-[11px] text-amber-600 dark:text-amber-400"
      >
        <TriangleAlert class="size-3.5 shrink-0" />
        <span class="min-w-0 flex-1">技能／擴展／MCP／工具要重啟 pi 才會生效</span>
        <Button size="xs" variant="outline" disabled={restarting} onclick={() => void restartPi()}>
          {#if restarting}
            <Loader class="size-3 animate-spin" />
            重啟中
          {:else}
            立即重啟
          {/if}
        </Button>
      </div>
    {/if}

    <div class="flex min-h-0 flex-1">
      <nav class="flex w-40 shrink-0 flex-col gap-0.5 border-r border-border/60 p-2">
        {#each tabs as item (item.key)}
          {@const Icon = item.icon}
          <button
            type="button"
            class="flex items-center gap-2 rounded-md px-2 py-1.5 text-left text-[11px] transition-colors hover:bg-muted/60 {capabilities.centerTab ===
            item.key
              ? 'bg-muted font-medium text-foreground'
              : 'text-muted-foreground'}"
            onclick={() => (capabilities.centerTab = item.key)}
          >
            <Icon class="size-3.5 shrink-0" />
            <span class="min-w-0 flex-1 truncate">{item.label}</span>
            {#if item.key === "skills" && capabilities.enabledSkills > 0}
              <span class="shrink-0 tabular-nums text-[10px] opacity-60">
                {capabilities.enabledSkills}
              </span>
            {:else if item.key === "mcp" && capabilities.enabledMcp > 0}
              <span class="shrink-0 tabular-nums text-[10px] opacity-60">
                {capabilities.enabledMcp}
              </span>
            {:else if item.key === "tools" && capabilities.tools.length > 0}
              <span class="shrink-0 tabular-nums text-[10px] opacity-60">
                {capabilities.enabledTools}
              </span>
            {/if}
          </button>
        {/each}

        {#if capabilities.paths}
          <p class="mt-auto px-1 pt-2 font-mono text-[9px] leading-tight text-muted-foreground/70">
            {capabilities.paths.agentDir}
          </p>
        {/if}
      </nav>

      <div class="min-w-0 flex-1 overflow-y-auto">
        {#if capabilities.loading && !capabilities.loaded}
          <div class="flex items-center gap-2 px-4 py-6 text-[11px] text-muted-foreground">
            <Loader class="size-3 animate-spin" />
            讀取設定中…
          </div>
        {:else if capabilities.error && !capabilities.loaded}
          <div class="px-4 py-6 text-[11px] text-destructive">{capabilities.error}</div>
        {:else if capabilities.centerTab === "providers"}
          <ProvidersTab {workspace} />
        {:else if capabilities.centerTab === "skills"}
          <SkillsTab {workspace} />
        {:else if capabilities.centerTab === "mcp"}
          <McpTab {workspace} />
        {:else if capabilities.centerTab === "tools"}
          <ToolsTab {workspace} />
        {:else if capabilities.centerTab === "rules"}
          <RulesTab />
        {:else}
          <ExtensionsTab {workspace} />
        {/if}
      </div>
    </div>
  </Dialog.Content>
</Dialog.Root>
