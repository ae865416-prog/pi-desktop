<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import PanelLeftClose from "@lucide/svelte/icons/panel-left-close";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import Play from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Search from "@lucide/svelte/icons/search";
  import Settings from "@lucide/svelte/icons/settings";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import ShieldQuestion from "@lucide/svelte/icons/shield-question";
  import Square from "@lucide/svelte/icons/square";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Check from "@lucide/svelte/icons/check";
  import { Button } from "$lib/components/ui/button/index.js";
  import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
  } from "$lib/components/ui/dialog/index.js";
  import { capabilities } from "$lib/capabilities.svelte.js";
  import { gitChanges } from "$lib/gitChanges.svelte.js";
  import { rpc, type PiSession } from "$lib/rpc.svelte.js";
  import { MAX_LEFT_PANE_WIDTH, MIN_LEFT_PANE_WIDTH, settings } from "$lib/settings.svelte.js";
  import { viewport } from "$lib/viewport.svelte.js";

  const workspace = $derived(settings.workspace);

  /**
   * pi stderr 警告：只顯示 3 秒就自己收掉（不然「no models match」那種啟動噪音
   * 會一直卡在左欄）。又噴新錯时 stderrAt 會變，自動再顯示 3 秒。
   */
  let stderrShown = $state(false);
  let stderrTimer: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    void rpc.stderrAt;
    if (rpc.stderr.length === 0) {
      stderrShown = false;
      return;
    }
    stderrShown = true;
    stderrTimer = setTimeout(() => (stderrShown = false), 3000);
    return () => {
      if (stderrTimer) clearTimeout(stderrTimer);
    };
  });
  /** 左欄外框：拖曳時拿它的左邊界算寬度（靠左 0 起算，但不要假設） */
  let asideEl = $state<HTMLElement | null>(null);

  /** 窄視窗（< 820px）時外層是 Sheet 抽屜：自己不佔版面寬度，也不畫分隔線 */
  let { overlay = false }: { overlay?: boolean } = $props();
  let busy = $state(false);
  /** 正在改名的那筆會話（`session.path`）與輸入中的草稿 */
  let renaming = $state<string | null>(null);
  let draftName = $state("");
  /** 正在等二次確認的那筆會話 */
  let pendingDelete = $state<PiSession | null>(null);
  let deleteBusy = $state(false);
  let deleteError = $state<string | null>(null);
  /** 會話清單的搜尋字（比標題、id、cwd） */
  let sessionQuery = $state("");
  /** 多選刪除模式：勾選後一次丟回收桶 */
  let selectMode = $state(false);
  let picked = $state<string[]>([]);
  let batchBusy = $state(false);
  let batchError = $state<string | null>(null);
  let confirmBatch = $state(false);

  /** 篩過的會話（新到舊已經由 Rust 排好） */
  const filteredSessions = $derived.by(() => {
    const query = sessionQuery.trim().toLowerCase();
    if (!query) return rpc.sessions;
    return rpc.sessions.filter(
      (session) =>
        session.title.toLowerCase().includes(query) ||
        session.id.toLowerCase().includes(query) ||
        session.cwd.toLowerCase().includes(query),
    );
  });

  /**
   * 分組：`置頂`（有才顯示）／`今天`／`過去 7 天`／`更早`。
   * 一兩百筆平鋪在一起根本找不到人，分組之後「上週那個」至少有個方向。
   * 置頂排在前面而且是照自己排的（新加的在前），不受時間影響。
   */
  const sessionGroups = $derived.by(() => {
    const day = 24 * 60 * 60 * 1000;
    const now = new Date();
    const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const byPath = new Map(rpc.sessions.map((session) => [session.path, session]));
    /* 置頂只留「還活著的且沒被搜尋篩掉」：會話被刪了，那條 id 不該繼續黏在設定裡 */
    const visible = new Set(filteredSessions.map((session) => session.path));
    const pinned = settings.pinnedSessions
      .filter((path) => visible.has(path))
      .map((path) => byPath.get(path))
      .filter((session): session is PiSession => session !== undefined);
    const rest = filteredSessions.filter((session) => !settings.isPinned(session.path));

    const buckets: { label: string; items: PiSession[]; pinnable: boolean }[] = [];
    if (pinned.length > 0) buckets.push({ label: "置頂", items: pinned, pinnable: true });
    const today: PiSession[] = [];
    const week: PiSession[] = [];
    const older: PiSession[] = [];
    for (const session of rest) {
      if (session.updated_ms >= startOfToday) today.push(session);
      else if (session.updated_ms >= startOfToday - 7 * day) week.push(session);
      else older.push(session);
    }
    if (today.length > 0) buckets.push({ label: "今天", items: today, pinnable: false });
    if (week.length > 0) buckets.push({ label: "過去 7 天", items: week, pinnable: false });
    if (older.length > 0) buckets.push({ label: "更早", items: older, pinnable: false });
    return buckets;
  });

  /** 分組收起來了沒（預設全部展開） */
  let collapsedGroups = $state<string[]>([]);

  function toggleGroup(label: string): void {
    collapsedGroups = collapsedGroups.includes(label)
      ? collapsedGroups.filter((item) => item !== label)
      : [...collapsedGroups, label];
  }

  /** 右鍵選單：點在那一筆會話上（座標是視窗座標，選單是 fixed） */
  let menu = $state<{ session: PiSession; x: number; y: number } | null>(null);

  function openMenu(event: MouseEvent, session: PiSession): void {
    event.preventDefault();
    // 選單寬 120px、高約 92px：貼著視窗邊界翻到另一邊，不然會被切掉
    const x = Math.min(event.clientX, window.innerWidth - 130);
    const y = Math.min(event.clientY, window.innerHeight - 100);
    menu = { session, x, y };
  }

  function closeMenu(): void {
    menu = null;
  }

  function isPicked(path: string): boolean {
    return picked.includes(path);
  }

  function togglePicked(path: string): void {
    picked = isPicked(path) ? picked.filter((item) => item !== path) : [...picked, path];
  }

  function setSelectMode(next: boolean): void {
    selectMode = next;
    picked = [];
    batchError = null;
  }

  /** 只選目前篩出來、還在畫面上的（不然「全選」會選到搜尋框外面的） */
  function pickAllVisible(): void {
    const visible = filteredSessions.map((session) => session.path);
    picked = picked.length === visible.length ? [] : visible;
  }

  async function confirmBatchDelete(): Promise<void> {
    const targets = rpc.sessions.filter((session) => picked.includes(session.path));
    if (targets.length === 0) {
      confirmBatch = false;
      return;
    }
    batchBusy = true;
    batchError = null;
    try {
      const result = await rpc.deleteSessions(targets);
      if (result.errors.length) batchError = result.errors.join("；");
      else {
        confirmBatch = false;
        setSelectMode(false);
      }
      // 刪成功的那幾筆不要再黏在置頂名單裡
      settings.forgetPinned(
        targets.filter((t) => !result.errors.some((e) => e.includes(t.path))).map((t) => t.path),
      );
      picked = picked.filter((path) => rpc.sessions.some((session) => session.path === path));
    } catch (e) {
      batchError = e instanceof Error ? e.message : String(e);
    } finally {
      batchBusy = false;
    }
  }
  /** 專案信任詢問（ADR-0009：每個資料夾問一次，答案進 state.json） */
  let trustOpen = $state(false);
  let trustBusy = $state(false);
  let trustError = $state<string | null>(null);
  /** 已經問過哪個資料夾（避免 effect 反复彈窗） */
  let trustAskedFor = $state<string | null>(null);

  // 換工作區、或一輪對話跑完就重抓變更清單（右欄「更變」的筆數靠它）
  $effect(() => {
    void settings.workspace;
    void rpc.cwd;
    void rpc.streaming;
    void gitChanges.refresh();
  });

  // 工作區一換就重掃那條路徑下的 pi 會話（不用等 pi 啟動）
  $effect(() => {
    void settings.workspace;
    void rpc.cwd;
    void rpc.loadSessions();
  });

  // 底部工具列的「能力 N」要數字：開左欄就默默讀一次（store 自己防重複）
  $effect(() => {
    void settings.workspace;
    void capabilities.load(settings.workspace ?? null);
  });

  // 沒問過信任的資料夾就彈一次（不問的話專案 extensions／skills 會被 pi 默默跳過）；
  // 要等信任真的讀回來（`trustCheckedFor`）才判斷，不然「還在讀」會誤彈。
  // 按過「稍後再問」的（存在 settings，關程式也算數）就不再自動彈，改由下面的 trust
  // 徽章手動叫回來。
  $effect(() => {
    const cwd = rpc.cwd ?? settings.workspace;
    if (!cwd || rpc.trust !== null || rpc.trustCheckedFor !== cwd) return;
    if (settings.isTrustSnoozed(cwd)) return;
    if (trustAskedFor === cwd) return;
    trustAskedFor = cwd;
    trustError = null;
    trustOpen = true;
  });

  /**
   * 拖右邊界調寬（跟右欄同一套手勢）：拖的瞬間先從「流體寬度」接成固定 px，
   * 不然游標還沒動版面就先跳一下。放開就停，寬度寫進 settings。
   */
  function startResize(event: PointerEvent): void {
    event.preventDefault();
    const target = event.currentTarget as HTMLElement;
    const rect = asideEl?.getBoundingClientRect();
    if (!rect) return;
    const left = rect.left;
    target.setPointerCapture(event.pointerId);
    settings.setLeftPaneWidth(rect.width);

    const move = (e: PointerEvent) => settings.setLeftPaneWidth(e.clientX - left);
    const up = () => {
      target.releasePointerCapture?.(event.pointerId);
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
      target.removeEventListener("pointercancel", up);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
    target.addEventListener("pointercancel", up);
  }

  async function answerTrust(trusted: boolean | null): Promise<void> {
    const target = settings.workspace ?? undefined;
    trustBusy = true;
    trustError = null;
    try {
      await rpc.setTrust(trusted, target);
      // 真的回答了：把「稍後再問」忘掉，下次重選這個資料夾會重新問
      settings.clearTrustSnooze(target ?? null);
      trustOpen = false;
      // 剛選完資料夾還沒開會話（或剛剛因為沒答案而停下）就把 pi 拉起來
      if (target && !rpc.running && settings.workspace === target) await startSession();
    } catch (e) {
      trustError = e instanceof Error ? e.message : String(e);
    } finally {
      trustBusy = false;
    }
  }

  async function pickWorkspace(): Promise<void> {
    const picked = await open({ directory: true, multiple: false, title: "選擇工作區資料夾" });
    if (typeof picked !== "string") return;
    settings.setWorkspace(picked);
    // 換資料夾就重新問一次信任（ADR-0009：每個資料夾問一次）
    trustAskedFor = null;
    await rpc.loadTrust(picked).catch(() => {});
    if (rpc.trust === null) {
      // 答案還沒下來：先別 spawn，等信任對話框回答（沒問過就默默跳過專案資源才是真坑）
      trustError = null;
      trustAskedFor = picked;
      trustOpen = true;
      return;
    }
    // 選完就直接開，不用再按一次「新會話」
    await startSession();
  }

  /** 停止／啟動同一顆按鈕（停止後那顆按鈕會消失，使用者會找不到怎麼再開） */
  async function toggleRunning(): Promise<void> {
    if (rpc.running) {
      await rpc.stop();
      return;
    }
    await startSession();
  }

  async function startSession(): Promise<void> {
    const cwd = settings.workspace;
    if (!cwd) return;
    busy = true;
    try {
      await rpc.start(cwd);
    } catch {
      /* rpc.error 已經有訊息 */
    } finally {
      busy = false;
    }
  }

  /** 接續舊會話：pi 會自己把歷史讀回來 */
  async function resumeSession(path: string): Promise<void> {
    if (!workspace || busy) return;
    busy = true;
    try {
      await rpc.openSession(path);
    } catch {
      /* rpc.error 已經有訊息 */
    } finally {
      busy = false;
    }
  }

  function relativeTime(ms: number): string {
    const diff = Date.now() - ms;
    const minute = 60_000;
    if (diff < minute) return "剛剛";
    if (diff < 60 * minute) return `${Math.floor(diff / minute)} 分前`;
    if (diff < 24 * 60 * minute) return `${Math.floor(diff / (60 * minute))} 小時前`;
    const days = Math.floor(diff / (24 * 60 * minute));
    if (days < 30) return `${days} 天前`;
    return new Date(ms).toLocaleDateString("zh-TW");
  }

  function fileSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function startRename(session: PiSession): void {
    renaming = session.path;
    draftName = session.title;
  }

  function cancelRename(): void {
    renaming = null;
    draftName = "";
  }

  async function commitRename(session: PiSession): Promise<void> {
    const name = draftName.trim();
    const target = rpc.sessions.find((item) => item.path === session.path) ?? session;
    cancelRename();
    if (!name || name === target.title) return;
    busy = true;
    try {
      await rpc.renameSession(target, name);
    } catch (e) {
      rpc.sessionsError = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  function askDelete(session: PiSession): void {
    deleteError = null;
    pendingDelete = session;
  }

  async function confirmDelete(): Promise<void> {
    const target = pendingDelete;
    if (!target) return;
    deleteBusy = true;
    deleteError = null;
    try {
      await rpc.deleteSession(target);
      settings.forgetPinned([target.path]);
      pendingDelete = null;
    } catch (e) {
      deleteError = e instanceof Error ? e.message : String(e);
    } finally {
      deleteBusy = false;
    }
  }

  /** 只要檔名那一段（工作區選擇器只給一行，完整路徑在 title） */
  function baseName(path: string): string {
    const parts = path.split(/[\\/]/).filter(Boolean);
    return parts.at(-1) ?? path;
  }

  /** 輸入框一出現就抓焦點（改名不用再點一下） */
  function autofocus(node: HTMLInputElement): void {
    node.focus();
    node.select();
  }
</script>

<aside
  bind:this={asideEl}
  class="relative flex min-h-0 flex-col bg-sidebar text-sidebar-foreground {overlay
    ? 'h-full w-full border-0'
    : 'shrink-0 border-r border-sidebar-border'}"
  style:width={overlay ? undefined : settings.leftPaneCssWidth}
>
  {#if !overlay}
  <!-- 右邊界：可拖寬（200–400px，雙擊回到流體寬度），滑過／拖曳時給視覺回饋 -->
  <div
    class="absolute inset-y-0 right-0 z-10 w-1 cursor-col-resize transition-colors hover:bg-primary/40 active:bg-primary/60"
    role="separator"
    aria-orientation="vertical"
    aria-valuemin={MIN_LEFT_PANE_WIDTH}
    aria-valuemax={MAX_LEFT_PANE_WIDTH}
    aria-valuenow={settings.leftPaneWidth ?? undefined}
    title="拖曳調整寬度（雙擊回到自動）"
    tabindex="-1"
    onpointerdown={startResize}
    ondblclick={() => settings.resetPaneWidth("left")}
  ></div>
  {/if}
  <div class="flex h-11 shrink-0 items-center gap-2 px-3 text-sm font-semibold tracking-tight">
    Pi desktop
    <button
      type="button"
      class="ml-auto rounded p-1 text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-foreground"
      title="收合工作區與會話（Ctrl+\）"
      aria-label="收合左欄"
      onclick={() => settings.toggleLeftPane(false)}
    >
      <PanelLeftClose class="size-3.5" />
    </button>
  </div>

  <div class="min-h-0 flex-1 space-y-2 overflow-y-auto px-2 pb-2">
    <div class="space-y-1.5">
      <!-- 工作區：單行就夠（資料夾圖示＋截斷檔名＋切換圖示），完整路徑放 title -->
      <div class="flex items-center gap-1 rounded-md px-1 py-0.5 hover:bg-sidebar-accent">
        <FolderOpen class="size-3.5 shrink-0 text-muted-foreground" />
        <button
          type="button"
          class="min-w-0 flex-1 truncate text-left text-xs {workspace
            ? 'text-foreground'
            : 'text-muted-foreground'}"
          title={workspace ?? "尚未綁定工作區（點一下選資料夾）"}
          onclick={() => void pickWorkspace()}
        >
          {workspace ? baseName(workspace) : "選擇工作區"}
        </button>
        <button
          type="button"
          class="shrink-0 rounded p-0.5 text-muted-foreground transition-colors hover:bg-background hover:text-foreground"
          aria-label="切換工作區資料夾"
          title="換資料夾"
          onclick={() => void pickWorkspace()}
        >
          <RefreshCw class="size-3" />
        </button>
      </div>

      <Button
        class="w-full"
        size="sm"
        disabled={!workspace || busy}
        title="新會話（Ctrl+N）"
        onclick={() => void startSession()}
      >
        <Plus class="size-3.5" />
        新會話
      </Button>

      {#if workspace}
        <button
          type="button"
          class="flex w-full items-center gap-1 rounded px-1 py-0.5 text-[10px] text-muted-foreground hover:bg-sidebar-accent hover:text-foreground"
          title="專案信任：決定 pi 要不要載入這個資料夾的 .pi/settings.json、project extensions 與 skills"
          onclick={() => {
            trustError = null;
            trustOpen = true;
          }}
        >
          {#if rpc.trust === "trusted"}
            <ShieldCheck class="size-3 text-emerald-500" />
            <span>已信任專案資源</span>
          {:else if rpc.trust === "untrusted"}
            <ShieldAlert class="size-3 text-amber-500" />
            <span>未信任（專案資源不載入）</span>
          {:else}
            <ShieldQuestion class="size-3" />
            {#if settings.isTrustSnoozed(workspace)}
              <span>稍後再問（這次先跳過）</span>
            {:else}
              <span>還沒問過信任</span>
            {/if}
          {/if}
        </button>
      {/if}
    </div>

    <div class="rounded-lg border border-sidebar-border p-2 text-xs">
      <div class="flex items-center justify-between gap-1">
        <span class="font-medium">會話</span>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="rounded p-0.5 transition-colors hover:bg-sidebar-accent {selectMode
              ? 'text-foreground'
              : 'text-muted-foreground hover:text-foreground'}"
            aria-label={selectMode ? "結束多選" : "多選刪除會話"}
            aria-pressed={selectMode}
            title="多選刪除（一次挑好幾筆丟回收桶）"
            disabled={rpc.sessions.length === 0}
            onclick={() => setSelectMode(!selectMode)}
          >
            <ListChecks class="size-3" />
          </button>
          <button
            type="button"
            class="flex items-center gap-1 rounded p-0.5 text-muted-foreground hover:text-foreground disabled:opacity-50"
            aria-label="重新整理會話清單"
            title="重掃這個路徑下的 pi 會話"
            disabled={rpc.sessionsLoading}
            onclick={() => void rpc.refreshSessions()}
          >
            {#if rpc.sessions.length}
              <span class="text-[10px]">{rpc.sessions.length}</span>
            {/if}
            <RefreshCw class="size-3 {rpc.sessionsLoading ? 'animate-spin' : ''}" />
          </button>
        </div>
      </div>
      {#if rpc.sessionsError}
        <div class="mt-1 break-words text-destructive">{rpc.sessionsError}</div>
      {:else if !workspace}
        <div class="mt-1 text-muted-foreground">先選一個工作區</div>
      {:else if rpc.sessionsPending}
        <div class="mt-1 text-muted-foreground">pi 還沒綁上這個資料夾，重新整理會再叫一次</div>
      {:else if rpc.sessionsLoading && rpc.sessions.length === 0}
        <div class="mt-1 text-muted-foreground">讀取中…</div>
      {:else if rpc.sessions.length === 0}
        <div class="mt-1 text-muted-foreground">這個路徑還沒有 pi 會話</div>
      {:else}
        <!-- 搜尋：一兩百筆平鋪太難找，打幾個字就篩 -->
        {#if rpc.sessions.length > 3}
          <div class="relative mt-1">
            <Search class="pointer-events-none absolute top-1/2 left-1 size-3 -translate-y-1/2 text-muted-foreground/60" />
            <input
              bind:value={sessionQuery}
              class="w-full rounded border border-sidebar-border bg-background py-0.5 pr-1 pl-5 text-foreground outline-none placeholder:text-muted-foreground/60 focus:border-ring"
              placeholder="找會話（標題／id／路徑）"
              aria-label="搜尋會話"
              spellcheck="false"
              onkeydown={(event) => {
                if (event.key === "Escape") sessionQuery = "";
              }}
            />
          </div>
        {/if}
        {#if filteredSessions.length === 0}
          <div class="mt-1 text-muted-foreground">沒有符合「{sessionQuery}」的會話</div>
        {:else}
          <div class="mt-1 max-h-52 space-y-0.5 overflow-y-auto">
            {#each sessionGroups as group (group.label)}
              {@const collapsed = collapsedGroups.includes(group.label)}
              <!-- 分組標頭也可以點：一兩百筆的時候「先把更早收起來」比搜尋還常用 -->
              <button
                type="button"
                class="sticky top-0 z-1 flex w-full items-center gap-0.5 bg-sidebar px-1 py-0.5 text-[10px] font-medium text-muted-foreground/70 hover:text-foreground"
                aria-expanded={!collapsed}
                onclick={() => toggleGroup(group.label)}
              >
                <ChevronRight
                  class="size-2.5 shrink-0 transition-transform {collapsed ? '' : 'rotate-90'}"
                />
                <span class="truncate">{group.label}</span>
                <span class="ml-auto tabular-nums opacity-60">{group.items.length}</span>
              </button>
              {#if !collapsed}
                {#each group.items as session (session.path)}
                {#if renaming === session.path}
                  <input
                    class="w-full rounded border border-sidebar-border bg-background px-1 py-0.5 text-xs text-foreground outline-none focus:border-ring"
                    bind:value={draftName}
                    use:autofocus
                    maxlength="80"
                    aria-label="會話名稱"
                    onkeydown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        void commitRename(session);
                      } else if (event.key === "Escape") {
                        event.preventDefault();
                        cancelRename();
                      }
                    }}
                    onblur={() => void commitRename(session)}
                  />
                {:else}
                  <div
                    class="group flex w-full items-center gap-1 rounded hover:bg-sidebar-accent {isPicked(
                      session.path,
                    )
                      ? 'bg-sidebar-accent text-foreground'
                      : session.path === rpc.sessionPath
                        ? 'text-foreground'
                        : 'text-muted-foreground'}"
                    oncontextmenu={(event) => openMenu(event, session)}
                    role="group"
                  >
                    {#if selectMode}
                      <button
                        type="button"
                        class="ml-0.5 grid size-3.5 shrink-0 place-items-center rounded border transition-colors {isPicked(
                          session.path,
                        )
                          ? 'border-primary bg-primary text-primary-foreground'
                          : 'border-sidebar-border'}"
                        role="checkbox"
                        aria-checked={isPicked(session.path)}
                        aria-label={`選取 ${session.title}`}
                        onclick={() => togglePicked(session.path)}
                      >
                        {#if isPicked(session.path)}
                          <Check class="size-2.5" />
                        {/if}
                      </button>
                    {/if}
                    <button
                      type="button"
                      class="flex min-w-0 flex-1 items-baseline gap-1.5 px-1 py-0.5 text-left"
                      aria-label={selectMode ? `選取會話 ${session.title}` : `接續會話 ${session.title}`}
                      title={`${session.path}\n${session.cwd}`}
                      disabled={busy}
                      onclick={() =>
                        selectMode ? togglePicked(session.path) : void resumeSession(session.path)}
                    >
                      <span class="truncate">{session.title || session.id.slice(0, 8)}</span>
                      <span class="ml-auto shrink-0 text-[10px] opacity-70">
                        {relativeTime(session.updated_ms)}
                      </span>
                    </button>
                    {#if !selectMode}
                      <div
                        class="flex shrink-0 items-center opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100"
                      >
                        {#if settings.isPinned(session.path)}
                          <button
                            type="button"
                            class="rounded p-0.5 text-primary hover:bg-background"
                            aria-label={`取消置頂 ${session.title}`}
                            title="取消置頂"
                            onclick={() => settings.togglePin(session.path)}
                          >
                            <PinOff class="size-3" />
                          </button>
                        {:else}
                          <button
                            type="button"
                            class="rounded p-0.5 text-muted-foreground hover:bg-background hover:text-foreground"
                            aria-label={`置頂 ${session.title}`}
                            title="置頂"
                            onclick={() => settings.togglePin(session.path)}
                          >
                            <Pin class="size-3" />
                          </button>
                        {/if}
                        <button
                          type="button"
                          class="rounded p-0.5 text-muted-foreground hover:bg-background hover:text-foreground"
                          aria-label={`改名 ${session.title}`}
                          title="改名"
                          onclick={() => startRename(session)}
                        >
                          <Pencil class="size-3" />
                        </button>
                        <button
                          type="button"
                          class="rounded p-0.5 text-muted-foreground hover:bg-background hover:text-destructive"
                          aria-label={`刪除 ${session.title}`}
                          title="刪除（丟資源回收桶）"
                          onclick={() => askDelete(session)}
                        >
                          <Trash2 class="size-3" />
                        </button>
                      </div>
                    {/if}
                  </div>
                {/if}
              {/each}
              {/if}
            {/each}
          </div>
        {/if}
        {#if selectMode}
          <div class="mt-1 flex items-center gap-1 border-t border-sidebar-border pt-1">
            <button
              type="button"
              class="rounded px-1 py-0.5 text-[10px] text-muted-foreground hover:text-foreground"
              onclick={pickAllVisible}
            >
              {picked.length === filteredSessions.length ? "取消全選" : "全選"}
            </button>
            <span class="text-[10px] text-muted-foreground">已選 {picked.length}</span>
            <Button
              variant="destructive"
              size="sm"
              class="ml-auto h-6 px-2 text-[10px]"
              disabled={picked.length === 0 || batchBusy}
              onclick={() => {
                batchError = null;
                confirmBatch = true;
              }}
            >
              刪除
            </Button>
          </div>
        {/if}
      {/if}
    </div>

    {#if rpc.statusText}
      <div class="rounded-lg border border-sidebar-border p-2 text-xs text-muted-foreground">
        {rpc.statusText}
      </div>
    {/if}

    {#if rpc.stderr.length && stderrShown}
      <div class="rounded-lg border border-destructive/40 p-2 text-xs text-destructive">
        <div class="font-medium">pi stderr</div>
        {#each rpc.stderr.slice(-3) as line}
          <div class="truncate" title={line}>{line}</div>
        {/each}
      </div>
    {/if}
  </div>

  <!-- 底部固定工具列：設定與能力開關（兩個入口不要埋在會話清單裡） -->
  <div class="flex shrink-0 items-center gap-1 border-t border-sidebar-border px-2 py-1">
    <button
      type="button"
      class="flex min-w-0 flex-1 items-center gap-1 rounded px-1 py-0.5 text-[11px] text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-foreground"
      title="設定中心：模型供應商／技能／MCP／擴展"
      onclick={() => capabilities.openCenter("providers")}
    >
      <Settings class="size-3" />
      <span class="truncate">設定</span>
    </button>
    <button
      type="button"
      class="flex min-w-0 flex-1 items-center gap-1 rounded px-1 py-0.5 text-[11px] text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-foreground"
      title="能力開關（改了要重啟 pi）"
      onclick={() => capabilities.openCenter("skills")}
    >
      <Puzzle class="size-3" />
      <span class="truncate">能力</span>
      {#if capabilities.enabledCount > 0}
        <span class="tabular-nums opacity-70">{capabilities.enabledCount}</span>
      {/if}
    </button>
  </div>

  <!-- pi 進程：壓在最左下角，小小的就好 -->
  <div class="shrink-0 border-t border-sidebar-border px-2 py-1 text-[10px] leading-tight">
    <div class="flex items-center gap-1">
      <span
        class="size-1.5 shrink-0 rounded-full {rpc.running
          ? 'bg-emerald-500'
          : 'bg-muted-foreground/40'}"
      ></span>
      <span class="shrink-0 text-muted-foreground">pi</span>
      <span class="truncate tabular-nums text-muted-foreground/80">{rpc.pid ?? "未啟動"}</span>
      <button
        type="button"
        class="ml-auto shrink-0 rounded p-0.5 text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-foreground disabled:opacity-40"
        aria-label={rpc.running ? "停止 pi" : "啟動 pi"}
        title={rpc.running ? "停止 pi" : "啟動 pi"}
        disabled={!workspace || busy}
        onclick={() => void toggleRunning()}
      >
        {#if rpc.running}
          <Square class="size-2.5" />
        {:else}
          <Play class="size-2.5" />
        {/if}
      </button>
    </div>
    <div class="truncate text-muted-foreground/60" title={rpc.bin ?? ""}>{rpc.bin ?? "—"}</div>
    {#if !viewport.compact}
      <div class="truncate text-muted-foreground/60" title={rpc.sessionId ?? ""}>
        session {rpc.sessionId?.slice(0, 8) ?? "—"}
      </div>
    {/if}
  </div>

  <!-- 右鍵選單：`fixed` 定位 —— 掛在 overflow-y-auto 的清單裡用 absolute 會被裁掉 -->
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
      class="fixed z-50 min-w-30 rounded-md border border-border bg-popover p-1 text-[11px] text-popover-foreground shadow-md"
      style:left="{menu.x}px"
      style:top="{menu.y}px"
    >
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
        onclick={() => {
          const target = menu;
          if (!target) return;
          settings.togglePin(target.session.path);
          closeMenu();
        }}
      >
        {#if settings.isPinned(menu.session.path)}
          <PinOff class="size-3" />
          取消置頂
        {:else}
          <Pin class="size-3" />
          置頂
        {/if}
      </button>
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
        onclick={() => {
          const target = menu?.session;
          closeMenu();
          if (target) startRename(target);
        }}
      >
        <Pencil class="size-3" />
        重新命名
      </button>
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left text-destructive hover:bg-accent"
        onclick={() => {
          const target = menu?.session;
          closeMenu();
          if (target) askDelete(target);
        }}
      >
        <Trash2 class="size-3" />
        刪除
      </button>
    </div>
  {/if}

  <!-- 專案信任詢問（ADR-0009：答案進 GUI 自己的 state.json，絕不寫 ~/.pi/agent/trust.json） -->
  <Dialog
    open={trustOpen}
    onOpenChange={(next) => {
      if (!trustBusy) trustOpen = next;
    }}
  >
    <DialogContent class="max-w-md">
      <DialogHeader>
        <DialogTitle>信任這個資料夾？</DialogTitle>
        <DialogDescription>
          pi 的 RPC 模式看不見內建的信任提示，沒問就默默跳過專案資源。這個答案只存本程式的
          state.json，下一次換回來不再問。
        </DialogDescription>
      </DialogHeader>
      <div class="space-y-1.5 rounded-lg border p-2 text-xs">
        <div class="truncate font-medium" title={settings.workspace ?? ""}>
          {settings.workspace ?? "尚未選擇資料夾"}
        </div>
        <div class="text-muted-foreground">
          信任：載入這個資料夾的 <code class="rounded bg-muted px-1">.pi/settings.json</code>、project
          extensions 與 skills（跟 TUI 同行為）
        </div>
        <div class="text-muted-foreground">
          不信任：只跑全域設定，專案裡的資源全不載入
        </div>
      </div>
      {#if trustError}
        <div class="break-words text-xs text-destructive">{trustError}</div>
      {/if}
      <DialogFooter>
        <Button
          variant="ghost"
          size="sm"
          disabled={trustBusy}
          onclick={() => {
            const cwd = rpc.cwd ?? settings.workspace;
            // 「稍後再問」寫進 settings：只活在這個視窗的話，關掉再開又彈一次等於沒回答
            settings.snoozeTrust(cwd);
            trustError = null;
            trustOpen = false;
            trustAskedFor = cwd;
          }}
        >
          稍後再問
        </Button>
        <Button
          variant="outline"
          size="sm"
          disabled={trustBusy}
          onclick={() => void answerTrust(false)}
        >
          不信任
        </Button>
        <Button size="sm" disabled={trustBusy} onclick={() => void answerTrust(true)}>
          信任
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>

  <!-- 刪會話的二次確認（ADR-0004：顯示檔名／大小／時間，只准刪清單裡的） -->
  <Dialog
    open={pendingDelete !== null}
    onOpenChange={(next) => {
      if (!next && !deleteBusy) pendingDelete = null;
    }}
  >
    <DialogContent class="max-w-md">
      <DialogHeader>
        <DialogTitle>刪除這個會話？</DialogTitle>
        <DialogDescription>
          會話檔、ACP 側車與它的子代理紀錄都會丟到系統資源回收桶，之後還撈得回來
        </DialogDescription>
      </DialogHeader>
      {#if pendingDelete}
        <div class="space-y-1 rounded-lg border p-2 text-xs">
          <div class="truncate font-medium" title={pendingDelete.title}>{pendingDelete.title}</div>
          <div class="text-muted-foreground">
            {fileSize(pendingDelete.size)} · {relativeTime(pendingDelete.updated_ms)}
          </div>
          <div class="break-all text-[10px] text-muted-foreground/70">
            {pendingDelete.path}
          </div>
        </div>
      {/if}
      {#if deleteError}
        <div class="break-words text-xs text-destructive">{deleteError}</div>
      {/if}
      <DialogFooter>
        <Button variant="outline" size="sm" disabled={deleteBusy} onclick={() => (pendingDelete = null)}>
          取消
        </Button>
        <Button
          variant="destructive"
          size="sm"
          disabled={deleteBusy}
          onclick={() => void confirmDelete()}
        >
          {deleteBusy ? "丟回收桶…" : "刪除"}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>

  <!-- 多選刪除的二次確認：一次丟好幾筆時把清單列出來，不要按了才發現選錯 -->
  <Dialog
    open={confirmBatch}
    onOpenChange={(next) => {
      if (!batchBusy) confirmBatch = next;
    }}
  >
    <DialogContent class="max-w-md">
      <DialogHeader>
        <DialogTitle>刪除 {picked.length} 個會話？</DialogTitle>
        <DialogDescription>
          全部丟到系統資源回收桶，之後還撈得回來。現在正在聊的那個如果在裡面，會先幫你開一個新的。
        </DialogDescription>
      </DialogHeader>
      <div class="max-h-48 space-y-0.5 overflow-y-auto rounded-lg border p-2 text-xs">
        {#each rpc.sessions.filter((session) => isPicked(session.path)) as session (session.path)}
          <div class="flex items-baseline gap-1.5">
            <span class="min-w-0 truncate">{session.title || session.id.slice(0, 8)}</span>
            <span class="ml-auto shrink-0 text-[10px] text-muted-foreground">
              {relativeTime(session.updated_ms)}
            </span>
          </div>
        {/each}
      </div>
      {#if batchError}
        <div class="break-words text-xs text-destructive">{batchError}</div>
      {/if}
      <DialogFooter>
        <Button
          variant="outline"
          size="sm"
          disabled={batchBusy}
          onclick={() => (confirmBatch = false)}
        >
          取消
        </Button>
        <Button
          variant="destructive"
          size="sm"
          disabled={batchBusy}
          onclick={() => void confirmBatchDelete()}
        >
          {batchBusy ? "丟回收桶…" : `刪除 ${picked.length} 筆`}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</aside>
