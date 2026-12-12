<script lang="ts">
  /**
   * 獨立視窗（`?detached=1&sessionId=…`）的外殼。
   *
   * 只裝**一顆**會話：接上手術台上已經在跑的那顆 pi（`sessions.attachDetached`，
   * 絕不呼叫 `rpc_open_session`），左欄／分頁列／設定中心都不掛 —— 那些是主視窗的事。
   * 分頁要收回去就按右上角「合併回主視窗」（`dock_session`：關 webview、進程不動）。
   */
  import { onMount } from "svelte";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import Layers from "@lucide/svelte/icons/layers";
  import X from "@lucide/svelte/icons/x";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen } from "@tauri-apps/api/event";
  import { invoke } from "@tauri-apps/api/core";
  import CenterPane from "$lib/components/app/CenterPane.svelte";
  import RightPane from "$lib/components/app/RightPane.svelte";
  import Toaster from "$lib/components/app/Toaster.svelte";
  import { Button } from "$lib/components/ui/button/index.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import { sessions } from "$lib/sessions.svelte.js";
  import { settings } from "$lib/settings.svelte.js";
  import { onTabsChanged, requestTabs, type TabSummary } from "$lib/tabsSync.js";
  import { toasts } from "$lib/toast.svelte.js";
  import { shellSessionId } from "$lib/windowShell.js";
  import {
    DOCK_PREVIEW_EVENT,
    closeDetachedSession,
    detachSession,
    dockSession,
    focusDetached as focusDetachedWindow,
    listDetached,
    type DockPreviewPayload,
  } from "$lib/windows.js";

  /** 接管結果：null＝還在接、true＝接到了、false＝那顆進程已經沒了 */
  let attached = $state<boolean | null>(null);
  let docking = $state(false);
  /** 拖到主視窗分頁列旁邊了（Rust 算好熱區才通知） */
  let dropReady = $state(false);
  /** 主視窗廣播過來的分頁清單（標題用） */
  let summaries = $state<TabSummary[]>([]);
  /** 切換器：池裡活著的會話／現在各自住在哪裡 */
  let alive = $state<string[]>([]);
  let liveDetached = $state<string[]>([]);
  let switcherOpen = $state(false);
  let switching = $state(false);

  onMount(() => {
    if (!shellSessionId) {
      attached = false;
      return;
    }
    void sessions
      .attachDetached(shellSessionId)
      .then((store) => {
        attached = store !== null && store.running;
      })
      .catch(() => {
        attached = false;
      });
    // 停手 250ms 後 Rust 會自己合併；這條只是告訴使用者「現在放開就會合併」
    void listen<DockPreviewPayload>(DOCK_PREVIEW_EVENT, (event) => {
      if (event.payload?.sessionId === shellSessionId) dropReady = Boolean(event.payload?.inside);
    });
    // 主視窗的分頁清單（切換器與標題編號都要它）
    void onTabsChanged((tabs) => {
      summaries = tabs;
    });
    // emit 不回放舊事件：這個視窗才剛開，主動要一份
    requestTabs();
  });

  // 視窗標題跟著會話跑（後端建視窗時只知道 sessionId，標題要等接上才拿到）。
  /** 開面板／切換前對帳：只有真的在跑的會話能被搬過來 */
  async function refreshPool(): Promise<void> {
    const [status, detached] = await Promise.all([
      invoke<{ sessionId: string; alive: boolean }[]>("rpc_pool_status").catch(() => []),
      listDetached().catch(() => []),
    ]);
    alive = status.filter((entry) => entry.alive).map((entry) => entry.sessionId);
    liveDetached = detached.map((entry) => entry.sessionId);
  }

  async function toggleSwitcher(): Promise<void> {
    switcherOpen = !switcherOpen;
    if (switcherOpen) await refreshPool();
  }

  function labelFor(key: string): string {
    const summary = summaries.find((entry) => entry.key === key);
    const title = summary?.title?.trim();
    if (title) return title;
    const workspace = summary?.workspace?.split(/[\\/]/).filter(Boolean).pop();
    return workspace ? `${key} · ${workspace}` : key;
  }

  /**
   * 換到另一顆會話。
   *
   * - 它已經在別的獨立視窗：把那顆叫到前景（不搬，兩顆都留著）。
   * - 它還在主視窗分頁列：先把它外移成新視窗，再把自己收回主視窗（進程都不重開）。
   */
  async function switchTo(key: string): Promise<void> {
    if (!shellSessionId || key === shellSessionId || switching) return;
    switching = true;
    try {
      if (liveDetached.includes(key)) {
        await focusDetachedWindow(key);
        switcherOpen = false;
        return;
      }
      const summary = summaries.find((entry) => entry.key === key);
      await detachSession(key, undefined, { memoryKey: summary?.sessionFile ?? null });
      // 自己回主視窗：這個 webview 會被後端 destroy，之後的事交給新視窗
      await dockSession(shellSessionId);
    } catch (e) {
      toasts.show(e instanceof Error ? e.message : String(e), "error");
    } finally {
      switching = false;
    }
  }

  const workspace = $derived(rpc.workspace ?? "");

  function clip(text: string, max = 12): string {
    const flat = text.replace(/\s+/g, " ").trim();
    return flat.length > max ? `${flat.slice(0, max)}…` : flat;
  }

  /**
   * 自己的標題：**跟主視窗分頁用完全相同的取名規則**（會話名 → 工作區資料夾名 → 編號）。
   *
   * 編號要照主視窗廣播的順序算（`summaries`），否則兩個「pi desktop」視窗會一模一樣。
   */
  const displayTitle = $derived.by(() => {
    const store = sessions.active;
    const selfKey = store?.key ?? shellSessionId ?? "";
    const list = summaries.length
      ? summaries
      : [
          {
            key: selfKey,
            title: store?.sessionTitle ?? null,
            workspace: store?.workspace ?? null,
            sessionFile: null,
            detached: true,
          },
        ];
    const base = (item: { title: string | null; workspace: string | null }) => {
      const title = item.title?.trim();
      if (title) return clip(title);
      const folder = item.workspace?.split(/[\\/]/).filter(Boolean).pop();
      return clip(folder ?? "新會話");
    };
    const seen = new Map<string, number>();
    for (const item of list) {
      const name = base(item);
      const count = (seen.get(name) ?? 0) + 1;
      seen.set(name, count);
      if (item.key === selfKey) return count > 1 ? `${name} #${count}` : name;
    }
    return base(list[0]) || shellSessionId || "獨立視窗";
  });

  /** header 顯示的名字（跟視窗標題一致） */
  const headerTitle = $derived(displayTitle);

  // 視窗標題（含 Alt-Tab）與主視窗分頁用同一套規則：會話名 → 工作區資料夾名 → sessionId。
  // 不要前綴「Pi desktop —」，不然分不出哪個是哪個。
  $effect(() => {
    if (!shellSessionId || attached !== true) return;
    const title = displayTitle;
    if (!title) return;
    document.title = title;
    void getCurrentWindow()
      .setTitle(title)
      .catch(() => {
        // 沒有 allow-set-title 的舊版就算了，不影響功能
      });
  });

  async function dock() {
    if (!shellSessionId || docking) return;
    docking = true;
    try {
      await dockSession(shellSessionId);
    } finally {
      docking = false;
    }
  }

  /**
   * 關閉並收掉進程（真的關掉，不是換個 webview 住）。
   *
   * 這裡刻意不做「按了就殺」：獨立視窗的 ✕ 很容易跟「合併回主視窗」搞混，
   * 誤按就把一顆跑很久的會話收了。所以第二次點才算數，3 秒沒點就自己取消。
   */
  let closing = $state(false);
  let confirmClose = $state(false);
  let confirmTimer: ReturnType<typeof setTimeout> | null = null;

  function askClose(): void {
    if (!shellSessionId || closing) return;
    if (!confirmClose) {
      confirmClose = true;
      if (confirmTimer) clearTimeout(confirmTimer);
      confirmTimer = setTimeout(() => {
        confirmClose = false;
        confirmTimer = null;
      }, 3000);
      return;
    }
    if (confirmTimer) {
      clearTimeout(confirmTimer);
      confirmTimer = null;
    }
    confirmClose = false;
    void closeForReal();
  }

  async function closeForReal(): Promise<void> {
    if (!shellSessionId || closing) return;
    closing = true;
    try {
      // 後端殺進程、destroy 這個 webview，順便叫主視窗把分頁收掉
      await closeDetachedSession(shellSessionId);
    } catch (e) {
      closing = false;
      const message = e instanceof Error ? e.message : String(e);
      // 最常見的是「後端還沒重編」（command not found），訊息原文是英文、看不懂，這裡說人話
      toasts.show(
        /not found|unknown command/i.test(message)
          ? "後端版本太舊（找不到 close_detached_session）：重開 app 讓 Rust 重編後再試"
          : `收掉失敗：${message}`,
        "error",
      );
    }
  }
</script>

<div
  class="relative flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground"
>
  <header
    class="flex h-9 shrink-0 items-center gap-2 border-b border-border bg-sidebar px-2 text-xs {dropReady
      ? 'border-b-emerald-400 bg-emerald-400/10'
      : ''}"
  >
    <span
      class="size-2 shrink-0 rounded-full {rpc.running ? 'bg-emerald-500' : 'bg-muted-foreground/40'}"
      title={rpc.running ? "pi 在跑" : "pi 已結束"}
    ></span>
    <span class="truncate font-medium">{headerTitle}</span>
    <span class="truncate text-muted-foreground">{workspace}</span>
    <span class="ml-auto flex items-center gap-2">
      {#if attached === false}
        <span class="text-destructive">這顆會話已經結束（進程不在了）</span>
      {/if}
      {#if dropReady}
        <span class="text-emerald-600 dark:text-emerald-300">
          對準了 —— 放開滑鼠就合併
        </span>
      {/if}
      <Button variant="ghost" size="sm" class="h-6 gap-1 px-2 text-xs" onclick={toggleSwitcher}>
        <Layers class="size-3" />
        切換
      </Button>
      {#if switcherOpen}
        <div
          class="fixed right-2 top-9 z-50 w-72 overflow-hidden rounded-md border border-border bg-popover text-popover-foreground shadow-md"
        >
          <div class="border-b border-border px-2 py-1 text-[11px] text-muted-foreground">
            換一顆會話到這個視窗
          </div>
          <div class="max-h-64 overflow-y-auto p-1">
            {#if alive.filter((key) => key !== shellSessionId).length === 0}
              <div class="px-2 py-2 text-[11px] text-muted-foreground">
                沒有其他在跑的會話（回主視窗點醒一顆）
              </div>
            {/if}
            {#each alive.filter((key) => key !== shellSessionId) as key (key)}
              <button
                type="button"
                class="flex w-full items-center gap-2 rounded px-2 py-1 text-left text-xs hover:bg-accent disabled:opacity-50"
                disabled={switching}
                onclick={() => void switchTo(key)}
              >
                <span class="truncate">{labelFor(key)}</span>
                {#if liveDetached.includes(key)}
                  <span class="ml-auto shrink-0 text-[10px] text-muted-foreground">獨立視窗</span>
                {/if}
              </button>
            {/each}
          </div>
        </div>
      {/if}
      <Button variant="ghost" size="sm" class="h-6 gap-1 px-2 text-xs" onclick={dock} disabled={docking}>
        <Minimize2 class="size-3" />
        合併回主視窗
      </Button>
      <Button
        variant={confirmClose ? "destructive" : "ghost"}
        size="sm"
        class="h-6 gap-1 px-2 text-xs"
        title="關掉這個視窗，並把 pi 進程一起收掉（跟主視窗分頁的 ✕ 一樣）"
        onclick={askClose}
        disabled={closing}
      >
        <X class="size-3" />
        {closing ? "收掉中…" : confirmClose ? "再點一次確定" : "關閉"}
      </Button>
    </span>
  </header>

  <div class="flex min-h-0 flex-1">
    {#if attached === true}
      <CenterPane />
      {#if settings.rightPaneOpen}
        <RightPane />
      {/if}
    {:else if attached === false}
      <div class="flex flex-1 items-center justify-center p-6 text-center text-xs text-muted-foreground">
        接不上這顆會話（進程不在了）—— 按右上角「合併回主視窗」回去重開
      </div>
    {:else}
      <div class="flex flex-1 items-center justify-center p-6 text-center text-xs text-muted-foreground">
        正在接上會話……
      </div>
    {/if}
  </div>

  <Toaster />
</div>
