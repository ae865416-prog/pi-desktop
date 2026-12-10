<script lang="ts">
  /**
   * 左欄的「工作區樹」（第 3 期）。
   *
   * 一顆工作區一個節點：展開／收起、`+` 在該工作區開（或重啟）會話、`...` 移除工作區／
   * 在檔案總管顯示。**使用中**那顆的會話留給下面的會話卡（搜尋／多選／置頂都在那邊），
   * 這裡只列其他工作區的會話，免得同一份清單畫兩次。
   */
  import { open } from "@tauri-apps/plugin-dialog";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleDot from "@lucide/svelte/icons/circle-dot";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Play from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  import StatusDot from "$lib/components/app/StatusDot.svelte";
  import { rpc, type PiSession } from "$lib/rpc.svelte.js";
  import { sessionStatus, type SessionStatus } from "$lib/sessionStatus.js";
  import { sessions } from "$lib/sessions.svelte.js";
  import { settings, workspaceKey } from "$lib/settings.svelte.js";
  import { workspaceSessions } from "$lib/workspaceSessions.svelte.js";

  /** 使用中那顆收起來時，下面的會話卡也一起收（由 LeftPane 決定要不要畫） */
  let { activeCollapsed = $bindable(false) } = $props();

  let collapsed = $state<string[]>([]);
  let busyKey = $state<string | null>(null);
  let menu = $state<{ workspace: string; x: number; y: number } | null>(null);

  const activeKey = $derived(settings.workspace ? workspaceKey(settings.workspace) : null);

  function isActive(workspace: string): boolean {
    return activeKey !== null && workspaceKey(workspace) === activeKey;
  }

  function isCollapsed(workspace: string): boolean {
    return isActive(workspace)
      ? activeCollapsed
      : collapsed.some((key) => key === workspaceKey(workspace));
  }

  function toggle(workspace: string): void {
    if (isActive(workspace)) {
      activeCollapsed = !activeCollapsed;
      return;
    }
    const key = workspaceKey(workspace);
    collapsed = collapsed.includes(key)
      ? collapsed.filter((candidate) => candidate !== key)
      : [...collapsed, key];
  }

  function countOf(workspace: string): number {
    return isActive(workspace) ? rpc.sessions.length : workspaceSessions.list(workspace).length;
  }

  /** 這顆工作區有沒有在跑／跑完沒看（同一顆圈圈，左欄與分頁列共用） */
  function statusOf(workspace: string): SessionStatus {
    const mine = sessions.all.filter((store) => store.workspace === workspace);
    if (mine.some((store) => sessionStatus(store) === "running")) return "running";
    if (mine.some((store) => sessionStatus(store) === "done")) return "done";
    return "idle";
  }

  function baseName(path: string): string {
    return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
  }

  /** 換到某顆工作區：設成 active 並把它的會話設為 active（不 spawn，按 `+` 才開） */
  function focus(workspace: string): void {
    if (isActive(workspace)) return;
    settings.setWorkspace(workspace);
    sessions.openWorkspace(workspace);
    void rpc.loadTrust(workspace).catch(() => {});
  }

  /** `+`：在這顆工作區開一個**新**會話（同工作區可以同時開好幾顆，各自一個分頁） */
  async function startIn(workspace: string): Promise<void> {
    if (busyKey) return;
    busyKey = workspace;
    try {
      settings.setWorkspace(workspace);
      const store = sessions.openNewIn(workspace);
      // 名額滿了（openNewIn 已經彈過 toast）：不要再往下 spawn
      if (!store) return;
      // 沒問過信任就不要默默 spawn：LeftPane 的信任對話框會自己彈（它盯著 rpc.trust）
      await rpc.loadTrust(workspace).catch(() => {});
      if (rpc.trust === null && !settings.isTrustSnoozed(workspace)) return;
      await rpc.start(workspace).catch(() => {});
      await workspaceSessions.load(workspace, true);
    } finally {
      busyKey = null;
    }
  }

  /** 別顆工作區的會話：切過去＋開一個新分頁接續（已開著就切回那顆） */
  async function resumeIn(workspace: string, session: PiSession): Promise<void> {
    if (busyKey) return;
    busyKey = workspace;
    try {
      settings.setWorkspace(workspace);
      await sessions.openSessionIn(workspace, session.path, session.title);
      await workspaceSessions.load(workspace, true);
    } catch {
      /* rpc.error 已經有訊息 */
    } finally {
      busyKey = null;
    }
  }

  async function pickWorkspace(): Promise<void> {
    const picked = await open({ directory: true, multiple: false, title: "選擇工作區資料夾" });
    if (typeof picked !== "string") return;
    settings.addWorkspace(picked);
    sessions.openWorkspace(picked);
    await rpc.loadTrust(picked).catch(() => {});
    if (rpc.trust === null && !settings.isTrustSnoozed(picked)) return;
    await rpc.start(picked).catch(() => {});
    await workspaceSessions.load(picked, true);
  }

  async function reveal(workspace: string): Promise<void> {
    closeMenu();
    await invoke("reveal_in_file_manager", { path: workspace }).catch(() => {});
  }

  /** 從左欄移除：只動清單；那顆會話若還在跑，連進程一起收掉（不然會變背景幽靈） */
  async function remove(workspace: string): Promise<void> {
    closeMenu();
    const store = sessions.all.find((candidate) => candidate.workspace === workspace);
    settings.removeWorkspace(workspace);
    workspaceSessions.forget(workspace);
    if (store?.running) await sessions.close(store.key).catch(() => {});
  }

  function openMenu(event: MouseEvent, workspace: string): void {
    event.preventDefault();
    event.stopPropagation();
    menu = { workspace, x: event.clientX, y: event.clientY };
  }

  function closeMenu(): void {
    menu = null;
  }

  onMount(() => {
    const dismiss = () => closeMenu();
    window.addEventListener("click", dismiss);
    window.addEventListener("resize", dismiss);
    return () => {
      window.removeEventListener("click", dismiss);
      window.removeEventListener("resize", dismiss);
    };
  });

  // 樹上有哪些工作區就抓哪些清單（新加入的會自動補）
  $effect(() => {
    for (const workspace of settings.workspaces) {
      if (!isActive(workspace)) void workspaceSessions.load(workspace);
    }
  });
</script>

<div class="rounded-lg border border-sidebar-border p-2 text-xs">
  <div class="mb-1 flex items-center justify-between gap-1">
    <span class="font-medium">工作區</span>
    <button
      type="button"
      class="rounded p-1 text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-sidebar-foreground"
      title="重新整理所有工作區的會話清單"
      onclick={() => {
        void workspaceSessions.refreshAll(settings.workspaces);
        void rpc.loadSessions();
      }}
    >
      <RefreshCw class="size-3.5" />
    </button>
  </div>

  {#if settings.workspaces.length === 0}
    <p class="px-1 py-1.5 text-[11px] leading-relaxed text-muted-foreground">
      還沒有工作區，按下面的「新增工作區」挑一個資料夾。
    </p>
  {:else}
    <div class="space-y-1">
      {#each settings.workspaces as workspace (workspace)}
        {@const active = isActive(workspace)}
        {@const collapsedNow = isCollapsed(workspace)}
        <div class="rounded-md border border-sidebar-border/60">
          <div
            class="group flex items-center gap-1 rounded px-1 py-1 {active
              ? 'bg-sidebar-accent/60'
              : 'hover:bg-sidebar-accent/40'}"
            role="group"
            oncontextmenu={(event) => openMenu(event, workspace)}
          >
            <button
              type="button"
              class="shrink-0 rounded p-0.5 text-muted-foreground transition-transform hover:text-sidebar-foreground"
              class:rotate-90={!collapsedNow}
              title={collapsedNow ? "展開" : "收起"}
              aria-expanded={!collapsedNow}
              onclick={() => toggle(workspace)}
            >
              <ChevronRight class="size-3" />
            </button>
            <FolderOpen class="size-3.5 shrink-0 {active ? 'text-foreground' : 'text-muted-foreground'}" />
            <button
              type="button"
              class="min-w-0 flex-1 truncate text-left {active ? 'text-foreground' : 'text-muted-foreground'}"
              title={workspace}
              onclick={() => focus(workspace)}
            >
              {baseName(workspace)}
            </button>
            <StatusDot status={statusOf(workspace)} size={7} />
            {#if active}
              <span class="shrink-0 rounded bg-emerald-500/15 px-1 text-[9px] text-emerald-500">使用中</span>
            {/if}
            <span class="shrink-0 text-[10px] tabular-nums text-muted-foreground">{countOf(workspace)}</span>
            <button
              type="button"
              class="shrink-0 rounded p-0.5 text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-sidebar-foreground disabled:opacity-40"
              title="在這個工作區開新會話"
              disabled={busyKey !== null}
              onclick={() => void startIn(workspace)}
            >
              <Plus class="size-3.5" />
            </button>
            <button
              type="button"
              class="shrink-0 rounded p-0.5 text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-sidebar-foreground"
              title="更多"
              onclick={(event) => openMenu(event, workspace)}
            >
              <EllipsisVertical class="size-3.5" />
            </button>
          </div>

          {#if !collapsedNow && !active}
            <div class="space-y-0.5 border-t border-sidebar-border/40 px-1 py-1">
              {#if workspaceSessions.isLoading(workspace) && workspaceSessions.list(workspace).length === 0}
                <p class="px-1 text-[10px] text-muted-foreground">讀取中…</p>
              {:else if workspaceSessions.error(workspace)}
                <p class="px-1 text-[10px] text-destructive">{workspaceSessions.error(workspace)}</p>
              {:else if workspaceSessions.list(workspace).length === 0}
                <p class="px-1 text-[10px] text-muted-foreground">這個資料夾還沒有 pi 會話</p>
              {:else}
                {#each workspaceSessions.list(workspace).slice(0, 8) as session (session.path)}
                  <button
                    type="button"
                    class="flex w-full items-center gap-1.5 rounded px-1 py-0.5 text-left hover:bg-sidebar-accent"
                    title={session.title || session.path}
                    disabled={busyKey !== null}
                    onclick={() => void resumeIn(workspace, session)}
                  >
                    <CircleDot class="size-2.5 shrink-0 text-muted-foreground/60" />
                    <span class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">
                      {session.title || "(未命名會話)"}
                    </span>
                  </button>
                {/each}
                {#if workspaceSessions.list(workspace).length > 8}
                  <p class="px-1 text-[10px] text-muted-foreground">
                    還有 {workspaceSessions.list(workspace).length - 8} 筆，切過去就看得到
                  </p>
                {/if}
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  <button
    type="button"
    class="mt-1.5 flex w-full items-center justify-center gap-1 rounded border border-dashed border-sidebar-border px-2 py-1 text-[11px] text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-sidebar-foreground"
    onclick={() => void pickWorkspace()}
  >
    <FolderPlus class="size-3.5" />
    新增工作區
  </button>
</div>

{#if menu}
  <div
    class="fixed inset-0 z-40"
    role="presentation"
    onclick={closeMenu}
    oncontextmenu={(event) => {
      event.preventDefault();
      closeMenu();
    }}
  ></div>
  <div
    class="fixed z-50 w-52 rounded-md border border-border bg-popover p-1 text-xs text-popover-foreground shadow-md"
    style="left: {Math.min(menu.x, window.innerWidth - 220)}px; top: {Math.min(menu.y, window.innerHeight - 190)}px;"
    role="menu"
    tabindex="-1"
  >
    <button
      type="button"
      class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
      onclick={() => {
        const target = menu?.workspace;
        closeMenu();
        if (target) focus(target);
      }}
    >
      <FolderOpen class="size-3" />
      切換到這個工作區
    </button>
    <button
      type="button"
      class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
      onclick={() => {
        const target = menu?.workspace;
        if (target) void startIn(target);
      }}
    >
      <Play class="size-3" />
      開新會話
    </button>
    <button
      type="button"
      class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
      onclick={() => {
        const target = menu?.workspace;
        if (target) void reveal(target);
      }}
    >
      <ExternalLink class="size-3" />
      在檔案總管顯示
    </button>
    <button
      type="button"
      class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
      onclick={() => {
        const target = menu?.workspace;
        if (!target) return;
        closeMenu();
        void workspaceSessions.load(target, true);
      }}
    >
      <RefreshCw class="size-3" />
      重新整理會話清單
    </button>
    <div class="my-1 h-px bg-border"></div>
    <button
      type="button"
      class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left text-destructive hover:bg-accent"
      onclick={() => {
        const target = menu?.workspace;
        if (target) void remove(target);
      }}
    >
      <Trash2 class="size-3" />
      從左欄移除
    </button>
  </div>
{/if}
