<script lang="ts">
  /**
   * 技能頁：列出 pi 會載入的 `SKILL.md`，可以逐個關掉。
   *
   * 關掉的方式是往 `settings.json` 的 `skills` 陣列寫一條 `-<path>`（pi 的約定：
   * `+` 是開、`-` 是關），不是搬檔案 —— 搬走 TUI 那邊也會跟著不見。
   */
  import { capabilities, type SkillInfo } from "$lib/capabilities.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import Toggle from "$lib/components/app/capabilities/Toggle.svelte";
  import Search from "@lucide/svelte/icons/search";

  let { workspace }: { workspace: string | null } = $props();

  let filter = $state("");
  let scope = $state<"all" | "user" | "project">("all");

  const visible = $derived.by(() => {
    const query = filter.trim().toLowerCase();
    return capabilities.skills.filter((skill) => {
      if (scope !== "all" && skill.scope !== scope) return false;
      if (!query) return true;
      return (
        skill.name.toLowerCase().includes(query) ||
        skill.description.toLowerCase().includes(query)
      );
    });
  });

  const grouped = $derived.by(() => {
    const map = new Map<string, SkillInfo[]>();
    for (const skill of visible) {
      const key = skill.scope === "project" ? "工作區技能" : "使用者技能";
      const list = map.get(key) ?? [];
      list.push(skill);
      map.set(key, list);
    }
    return [...map.entries()];
  });

  async function toggle(skill: SkillInfo, next: boolean): Promise<void> {
    await capabilities.setSkillExposed(skill.path, next, workspace);
  }

  async function enableAll(): Promise<void> {
    const off = capabilities.skills.filter((skill) => !skill.exposed);
    if (off.length === 0) return;
    for (const skill of off) await capabilities.setSkillExposed(skill.path, true, workspace);
    toasts.show(`已開回 ${off.length} 個技能`);
  }
</script>

<div class="flex flex-col gap-3 p-4">
  <div class="flex items-center gap-2">
    <div class="flex h-7 min-w-0 flex-1 items-center gap-1 rounded-md border border-border px-2">
      <Search class="size-3 shrink-0 text-muted-foreground" />
      <input
        class="min-w-0 flex-1 bg-transparent text-[11px] outline-none placeholder:text-muted-foreground"
        placeholder="搜尋技能名稱／描述"
        bind:value={filter}
      />
    </div>
    <select
      class="h-7 rounded-md border border-border bg-background px-1.5 text-[11px] outline-none"
      bind:value={scope}
    >
      <option value="all">全部</option>
      <option value="user">使用者</option>
      <option value="project">工作區</option>
    </select>
  </div>

  <div class="flex items-center justify-between gap-2">
    <p class="min-w-0 flex-1 text-[11px] text-muted-foreground">
      關掉＝在 settings.json 寫一條 <code class="font-mono">-路徑</code>；改完要重啟 pi 才生效
    </p>
    {#if capabilities.skills.some((skill) => !skill.exposed)}
      <button
        type="button"
        class="shrink-0 text-[11px] text-muted-foreground underline-offset-2 hover:underline"
        onclick={() => void enableAll()}
      >
        全部打開
      </button>
    {/if}
  </div>

  {#if visible.length === 0}
    <p class="px-1 py-4 text-center text-[11px] text-muted-foreground">
      {capabilities.skills.length === 0 ? "一個技能都沒找到" : "沒有符合條件的技能"}
    </p>
  {:else}
    {#each grouped as [label, list] (label)}
      <section class="flex flex-col gap-1">
        <h3 class="px-1 text-[10px] font-medium tracking-wide text-muted-foreground uppercase">
          {label}（{list.length}）
        </h3>
        <ul class="flex flex-col gap-1">
          {#each list as skill (skill.path)}
            <li
              class="flex items-start gap-2 rounded-md border border-border/60 px-2.5 py-2 {skill.exposed
                ? ''
                : 'opacity-55'}"
            >
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1.5">
                  <span class="truncate text-[12px] font-medium">{skill.name}</span>
                  {#if skill.manualOnly}
                    <span
                      class="rounded bg-amber-500/15 px-1 text-[9px] text-amber-600 dark:text-amber-400"
                      title="frontmatter 設了 disable-model-invocation：模型不會自己叫，只能手動 /skill:name"
                    >
                      只能手動
                    </span>
                  {:else}
                    <span
                      class="rounded bg-emerald-500/15 px-1 text-[9px] text-emerald-600 dark:text-emerald-400"
                      title="會寫進系統提示詞，模型可以自己決定要不要叫這個技能"
                    >
                      agent 用
                    </span>
                  {/if}
                </div>
                {#if skill.description}
                  <p class="line-clamp-2 text-[10px] text-muted-foreground">{skill.description}</p>
                {/if}
                <p class="truncate font-mono text-[9px] text-muted-foreground/70">{skill.path}</p>
              </div>
              <Toggle checked={skill.exposed} onchange={(next) => void toggle(skill, next)} />
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  {/if}
</div>
