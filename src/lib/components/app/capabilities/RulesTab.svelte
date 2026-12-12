<script lang="ts">
  /**
   * 規則頁：管 `agentrule` 擴展的候選清單與開關。
   *
   * 這裡不自己存一份設定：直接讀寫 `~/.pi/agent/agentrule-state.json`，
   * TUI 的 `/agentrule` 看到的就是同一份。會生效的時機是**開新會話**，
   * 改完不用重啟 pi（擴展在 `session_start` 才讀狀態）。
   */
  import { open } from "@tauri-apps/plugin-dialog";
  import FileText from "@lucide/svelte/icons/file-text";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { agentRule } from "$lib/agentRule.svelte.js";
  import Toggle from "$lib/components/app/capabilities/Toggle.svelte";
  import { Button } from "$lib/components/ui/button/index.js";

  // 候選池是全域 agent 目錄（跟 TUI 完全同一套），不需要 workspace

  let busy = $state(false);

  $effect(() => {
    agentRule.ensure();
  });

  const unlisted = $derived(agentRule.files.filter((file) => !file.listed));

  function formatSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    return `${(bytes / 1024).toFixed(1)} KB`;
  }

  /** 「新增規則」：檔案選擇器預設停在 agent 目錄（擴展只認那裡） */
  async function addRule(): Promise<void> {
    const picked = await open({
      directory: false,
      multiple: false,
      defaultPath: agentRule.dir || undefined,
      title: "挑一份 .md 加進規則清單（要放在 agent 目錄直下）",
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (typeof picked !== "string") return;
    busy = true;
    try {
      await agentRule.addFile(picked);
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto p-3">
  <section class="rounded-md border border-border/60 bg-muted/20 px-2.5 py-2">
    <h3 class="text-[12px] font-medium">這是什麼</h3>
    <p class="mt-1 text-[11px] leading-relaxed text-muted-foreground">
      開新會話時挑一份全域規則檔，<span class="text-foreground">取代</span>
      <span class="font-mono">~/.pi/agent/AGENTS.md</span>
      的位置注入系統提示詞；專案自己的 AGENTS.md 照舊，不會被動到。 清單裡的檔案每一顆會話各自選，互不干涉。
    </p>
    <p class="mt-1 text-[11px] leading-relaxed text-muted-foreground">
      用法：把檔案放進下面的 agent 目錄（只收直下的
      <span class="font-mono">.md</span>）→ 按「新增規則」加進清單 → 下次開新會話會問你要用哪份；
      <span class="text-foreground">按 Esc 就是用預設 AGENTS.md</span>。清單只有一份時不問、直接套用。
    </p>
  </section>

  {#if !agentRule.extension}
    <div
      class="flex items-start gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 px-2.5 py-2 text-[11px] text-amber-600 dark:text-amber-400"
    >
      <TriangleAlert class="mt-0.5 size-3.5 shrink-0" />
      <span>
        找不到 <span class="font-mono">extensions/agentrule.ts</span>
        —— 這裡的設定還是會存，但沒有擴展就不會注入，開新會話也不會問。
      </span>
    </div>
  {/if}

  <section class="flex items-center gap-3 rounded-md border border-border/60 px-2.5 py-2">
    <div class="min-w-0 flex-1">
      <p class="text-[12px] font-medium">替換規則</p>
      <p class="text-[10px] text-muted-foreground">
        開啟：每次開新會話問一次要載入哪份；關閉：不問，直接照 pi 原本的 AGENTS.md。
      </p>
    </div>
    <Toggle
      checked={agentRule.enabled}
      onchange={(next) => void agentRule.setEnabled(next)}
    />
  </section>

  <section class="flex flex-col gap-1.5">
    <div class="flex items-center justify-between">
      <h3 class="text-[11px] font-medium text-muted-foreground">
        清單（{agentRule.candidates.length}）
      </h3>
      <div class="flex items-center gap-1">
        <Button size="xs" variant="outline" disabled={busy} onclick={() => void addRule()}>
          {#if busy}
            <RotateCw class="size-3 animate-spin" />
            讀取中
          {:else}
            <Plus class="size-3" />
            新增規則
          {/if}
        </Button>
        <Button
          size="icon-xs"
          variant="ghost"
          title="重新掃 agent 目錄"
          onclick={() => void agentRule.load()}
        >
          <RotateCw class="size-3" />
        </Button>
      </div>
    </div>

    {#if agentRule.candidates.length === 0}
      <p
        class="rounded-md border border-dashed border-border/60 px-2.5 py-4 text-center text-[11px] text-muted-foreground"
      >
        清單是空的：按「新增規則」挑一份 .md，或開關保持關閉就不用管它
      </p>
    {:else}
      <ul class="flex flex-col gap-1">
        {#each agentRule.candidates as name (name)}
          {@const file = agentRule.files.find((item) => item.name === name)}
          <li
            class="flex items-center gap-2 rounded-md border border-border/60 px-2.5 py-1.5"
          >
            <FileText class="size-3.5 shrink-0 text-muted-foreground" />
            <span class="min-w-0 flex-1 truncate font-mono text-[11px]">{name}</span>
            {#if file}
              <span class="shrink-0 text-[10px] text-muted-foreground">
                {formatSize(file.size)}
              </span>
            {:else}
              <span class="shrink-0 text-[10px] text-destructive">檔案不在了</span>
            {/if}
            <Button
              size="icon-xs"
              variant="ghost"
              title="從清單移除（不會刪檔）"
              onclick={() => void agentRule.removeFile(name)}
            >
              <X class="size-3" />
            </Button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  {#if unlisted.length > 0}
    <section class="flex flex-col gap-1.5">
      <h3 class="text-[11px] font-medium text-muted-foreground">這個目錄還有（點一下加入）</h3>
      <div class="flex flex-wrap gap-1">
        {#each unlisted as file (file.name)}
          <button
            type="button"
            class="flex items-center gap-1 rounded border border-border/60 px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground transition-colors hover:bg-accent hover:text-accent-foreground"
            title={`${file.name}（${formatSize(file.size)}）`}
            onclick={() => void agentRule.addFile(`${agentRule.dir}/${file.name}`)}
          >
            <Plus class="size-2.5" />
            {file.name}
          </button>
        {/each}
      </div>
    </section>
  {/if}

  {#if agentRule.error}
    <p class="text-[11px] text-destructive">{agentRule.error}</p>
  {/if}

  {#if agentRule.dir}
    <p class="truncate font-mono text-[10px] text-muted-foreground">
      規則目錄：{agentRule.dir}
    </p>
  {/if}
</div>
