<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Play from "@lucide/svelte/icons/play";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import ShieldQuestion from "@lucide/svelte/icons/shield-question";
  import Square from "@lucide/svelte/icons/square";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { Button } from "$lib/components/ui/button/index.js";
  import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
  } from "$lib/components/ui/dialog/index.js";
  import { gitChanges } from "$lib/gitChanges.svelte.js";
  import { rpc, type PiSession } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  const workspace = $derived(settings.workspace);
  let busy = $state(false);
  /** 正在改名的那筆會話（`session.path`）與輸入中的草稿 */
  let renaming = $state<string | null>(null);
  let draftName = $state("");
  /** 正在等二次確認的那筆會話 */
  let pendingDelete = $state<PiSession | null>(null);
  let deleteBusy = $state(false);
  let deleteError = $state<string | null>(null);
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

  // 沒問過信任的資料夾就彈一次（不問的話專案 extensions／skills 會被 pi 默默跳過）；
  // 要等信任真的讀回來（`trustCheckedFor`）才判斷，不然「還在讀」會誤彈
  $effect(() => {
    const cwd = rpc.cwd ?? settings.workspace;
    if (!cwd || rpc.trust !== null || rpc.trustCheckedFor !== cwd) return;
    if (trustAskedFor === cwd) return;
    trustAskedFor = cwd;
    trustError = null;
    trustOpen = true;
  });

  async function answerTrust(trusted: boolean | null): Promise<void> {
    const target = settings.workspace ?? undefined;
    trustBusy = true;
    trustError = null;
    try {
      await rpc.setTrust(trusted, target);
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
      pendingDelete = null;
    } catch (e) {
      deleteError = e instanceof Error ? e.message : String(e);
    } finally {
      deleteBusy = false;
    }
  }

  /** 輸入框一出現就抓焦點（改名不用再點一下） */
  function autofocus(node: HTMLInputElement): void {
    node.focus();
    node.select();
  }
</script>

<aside
  class="flex min-h-0 w-72 shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground"
>
  <div class="flex h-11 shrink-0 items-center px-3 text-sm font-semibold tracking-tight">
    Pi desktop
  </div>

  <div class="min-h-0 flex-1 space-y-2 overflow-y-auto px-2 pb-2">
    <div class="rounded-lg border border-sidebar-border bg-background/40 p-2">
      <div class="truncate text-xs font-medium">工作區</div>
      <div class="mt-1 truncate text-xs text-muted-foreground" title={workspace ?? ""}>
        {workspace ?? "尚未綁定"}
      </div>
      <div class="mt-2 flex gap-1.5">
        <Button size="sm" variant="outline" class="flex-1" onclick={() => void pickWorkspace()}>
          <FolderOpen class="size-3.5" />
          {workspace ? "換資料夾" : "選擇資料夾"}
        </Button>
        <Button size="sm" disabled={!workspace || busy} onclick={() => void startSession()}>
          <Play class="size-3.5" />
          新會話
        </Button>
      </div>
      {#if workspace}
        <button
          type="button"
          class="mt-1.5 flex w-full items-center gap-1 rounded px-1 py-0.5 text-[10px] text-muted-foreground hover:bg-sidebar-accent hover:text-foreground"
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
            <span>還沒問過信任</span>
          {/if}
        </button>
      {/if}
    </div>

    <div class="rounded-lg border border-sidebar-border p-2 text-xs">
      <div class="flex items-center justify-between">
        <span class="font-medium">會話</span>
        <button
          type="button"
          class="flex items-center gap-1 rounded p-0.5 text-muted-foreground hover:text-foreground disabled:opacity-50"
          aria-label="重新整理會話清單"
          title="重掃這個路徑下的 pi 會話"
          disabled={rpc.sessionsLoading}
          onclick={() => void rpc.loadSessions()}
        >
          {#if rpc.sessions.length}
            <span class="text-[10px]">{rpc.sessions.length}</span>
          {/if}
          <RefreshCw class="size-3 {rpc.sessionsLoading ? 'animate-spin' : ''}" />
        </button>
      </div>
      {#if rpc.sessionsError}
        <div class="mt-1 break-words text-destructive">{rpc.sessionsError}</div>
      {:else if !workspace}
        <div class="mt-1 text-muted-foreground">先選一個工作區</div>
      {:else if rpc.sessionsLoading && rpc.sessions.length === 0}
        <div class="mt-1 text-muted-foreground">讀取中…</div>
      {:else if rpc.sessions.length === 0}
        <div class="mt-1 text-muted-foreground">這個路徑還沒有 pi 會話</div>
      {:else}
        <div class="mt-1 max-h-52 space-y-0.5 overflow-y-auto">
          {#each rpc.sessions as session (session.path)}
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
                class="group flex w-full items-center gap-1 rounded hover:bg-sidebar-accent {session.path ===
                rpc.sessionPath
                  ? 'text-foreground'
                  : 'text-muted-foreground'}"
              >
                <button
                  type="button"
                  class="flex min-w-0 flex-1 items-baseline gap-1.5 px-1 py-0.5 text-left"
                  aria-label={`接續會話 ${session.title}`}
                  title={`${session.path}\n${session.cwd}`}
                  disabled={busy}
                  onclick={() => void resumeSession(session.path)}
                >
                  <span class="truncate">{session.title || session.id.slice(0, 8)}</span>
                  <span class="ml-auto shrink-0 text-[10px] opacity-70">
                    {relativeTime(session.updated_ms)}
                  </span>
                </button>
                <div
                  class="flex shrink-0 items-center opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100"
                >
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
              </div>
            {/if}
          {/each}
        </div>
      {/if}
    </div>

    {#if rpc.statusText}
      <div class="rounded-lg border border-sidebar-border p-2 text-xs text-muted-foreground">
        {rpc.statusText}
      </div>
    {/if}

    {#if rpc.stderr.length}
      <div class="rounded-lg border border-destructive/40 p-2 text-xs text-destructive">
        <div class="font-medium">pi stderr</div>
        {#each rpc.stderr.slice(-5) as line}
          <div class="truncate" title={line}>{line}</div>
        {/each}
      </div>
    {/if}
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
    <div class="truncate text-muted-foreground/60" title={rpc.sessionId ?? ""}>
      session {rpc.sessionId?.slice(0, 8) ?? "—"}
    </div>
  </div>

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
            trustOpen = false;
            trustAskedFor = null;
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
</aside>
