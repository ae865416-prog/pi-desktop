<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Play from "@lucide/svelte/icons/play";
  import Square from "@lucide/svelte/icons/square";
  import Send from "@lucide/svelte/icons/send";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as Collapsible from "$lib/components/ui/collapsible/index.js";
  import { rpc, type Tier } from "$lib/rpc.svelte.js";

  const tierOptions: { value: Tier; label: string; hint: string }[] = [
    { value: "readonly", label: "僅查看", hint: "只能讀檔，任何寫入工具都會被拒絕" },
    { value: "confirm", label: "確認", hint: "寫入檔案與危險 bash 都要你同意才執行" },
    { value: "full", label: "全開", hint: "pi 預設權限（仍限制在工作區內）" },
  ];

  let pendingText = $state("");

  let draft = $state("");
  let workspace = $state<string | null>(null);
  let busy = $state(false);
  let openThinking = $state(true);

  async function pickWorkspace(): Promise<void> {
    const picked = await open({ directory: true, multiple: false, title: "選擇工作區資料夾" });
    if (typeof picked === "string") workspace = picked;
  }

  async function startSession(): Promise<void> {
    if (!workspace) return;
    busy = true;
    try {
      await rpc.start(workspace);
    } catch {
      /* rpc.error 已經有訊息 */
    } finally {
      busy = false;
    }
  }

  async function send(): Promise<void> {
    const text = draft;
    if (!text.trim()) return;
    draft = "";
    await rpc.send(text);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void send();
    }
  }

  function formatTokens(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    if (value >= 1000) return `${(value / 1000).toFixed(1)}k`;
    return String(value);
  }
</script>

<div class="flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
  <div class="flex min-h-0 flex-1">
    <!-- 左欄：工作區 / 會話 -->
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
              選擇資料夾
            </Button>
            <Button size="sm" disabled={!workspace || busy} onclick={() => void startSession()}>
              <Play class="size-3.5" />
              新會話
            </Button>
          </div>
        </div>

        <div class="rounded-lg border border-sidebar-border p-2 text-xs">
          <div class="flex items-center justify-between">
            <span class="font-medium">pi 進程</span>
            <span class="text-muted-foreground">{rpc.pid ?? "未啟動"}</span>
          </div>
          <div class="mt-1 truncate text-muted-foreground" title={rpc.bin ?? ""}>
            {rpc.bin ?? "—"}
          </div>
          <div class="mt-1 truncate text-muted-foreground" title={rpc.sessionId ?? ""}>
            session {rpc.sessionId?.slice(0, 8) ?? "—"}
          </div>
          {#if rpc.running}
            <Button
              size="sm"
              variant="destructive"
              class="mt-2 w-full"
              onclick={() => void rpc.stop()}
            >
              <Square class="size-3.5" />
              停止 pi
            </Button>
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
    </aside>

    <!-- 中間：訊息區 + 輸入框 -->
    <main class="flex min-h-0 min-w-0 flex-1 flex-col">
      <header class="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
        <span class="truncate text-sm font-medium">新會話</span>
        <span class="ml-auto flex items-center gap-2 text-xs text-muted-foreground">
          {#if rpc.model}<span class="truncate">{rpc.model}</span>{/if}
          {#if rpc.thinkingLevel}<span class="rounded bg-muted px-1.5 py-0.5">{rpc.thinkingLevel}</span>{/if}
          {#if rpc.running}
            <span class="text-diff-add">{rpc.streaming ? "執行中…" : "待命"}</span>
          {:else}
            <span>未連線</span>
          {/if}
        </span>
      </header>

      <div class="min-h-0 flex-1 overflow-y-auto selectable px-4 py-3 text-sm">
        {#if !rpc.items.length && !rpc.error}
          <p class="text-muted-foreground">
            綁定工作區後按「新會話」，這裡會顯示 agent 的訊息、思考與工具呼叫。
          </p>
        {/if}

        {#if rpc.error}
          <div class="mb-3 rounded-lg border border-destructive/40 px-3 py-2 text-xs text-destructive">
            {rpc.error}
          </div>
        {/if}

        <div class="space-y-3">
          {#each rpc.items as item (item.id)}
            {#if item.role === "user"}
              <div class="flex justify-end">
                <div class="max-w-[85%] break-words rounded-lg bg-primary px-3 py-2 text-primary-foreground">
                  {item.text}
                </div>
              </div>
            {:else if item.role === "tool"}
              <div class="flex items-center gap-2 rounded-lg border border-border px-3 py-2 text-xs">
                <span
                  class="size-1.5 rounded-full {item.toolState === 'running'
                    ? 'bg-diff-add animate-pulse'
                    : item.toolState === 'error'
                      ? 'bg-diff-del'
                      : 'bg-muted-foreground'}"
                ></span>
                <span class="font-mono">{item.toolName}</span>
                <span class="text-muted-foreground">
                  {item.toolState === "running" ? "執行中" : item.toolState === "error" ? "失敗" : "完成"}
                </span>
              </div>
            {:else if item.role === "assistant"}
              <div class="space-y-2">
                {#if item.thinking}
                  <Collapsible.Root bind:open={openThinking} class="rounded-lg border border-border">
                    <Collapsible.Trigger
                      class="flex w-full items-center gap-1.5 px-3 py-2 text-xs text-muted-foreground hover:text-foreground"
                    >
                      <ChevronRight
                        class="size-3.5 transition-transform {openThinking ? 'rotate-90' : ''}"
                      />
                      思考
                    </Collapsible.Trigger>
                    <Collapsible.Content>
                      <div
                        class="max-h-64 overflow-y-auto border-t border-border px-3 py-2 text-xs whitespace-pre-wrap text-muted-foreground"
                      >
                        {item.thinking}
                      </div>
                    </Collapsible.Content>
                  </Collapsible.Root>
                {/if}
                {#if item.text}
                  <div
                    class="whitespace-pre-wrap break-words leading-relaxed"
                    class:text-muted-foreground={item.streaming}
                  >
                    {item.text}{#if item.streaming}<span class="animate-pulse">▌</span>{/if}
                  </div>
                {/if}
              </div>
            {/if}
          {/each}
        </div>
      </div>

      <div class="shrink-0 border-t border-border p-3">
        <div class="rounded-lg border border-input bg-card p-2">
          {#if rpc.pending}
            <div class="mb-2 rounded-md border border-primary/40 bg-primary/5 p-2 text-xs">
              <div class="font-medium whitespace-pre-wrap">{rpc.pending.title}</div>
              {#if rpc.pending.message}
                <div class="mt-1 max-h-32 overflow-y-auto whitespace-pre-wrap font-mono text-muted-foreground">
                  {rpc.pending.message}
                </div>
              {/if}
              {#if rpc.pending.method === "input" || rpc.pending.method === "editor"}
                <input
                  bind:value={pendingText}
                  placeholder={rpc.pending.placeholder ?? "輸入內容"}
                  class="mt-2 w-full rounded border border-input bg-background px-2 py-1 text-sm outline-none"
                />
              {/if}
              <div class="mt-2 flex flex-wrap gap-1.5">
                {#if rpc.pending.method === "select"}
                  {#each rpc.pending.options ?? ["允許", "拒絕"] as option (option)}
                    <Button
                      size="sm"
                      variant={option.includes("拒絕") ? "outline" : "default"}
                      onclick={() => void rpc.answer(option)}
                    >
                      {option}
                    </Button>
                  {/each}
                {:else if rpc.pending.method === "confirm"}
                  <Button size="sm" onclick={() => void rpc.answer("是")}>允許</Button>
                  <Button size="sm" variant="outline" onclick={() => void rpc.answer(null)}>拒絕</Button>
                {:else}
                  <Button size="sm" onclick={() => void rpc.answer(pendingText)}>送出</Button>
                  <Button size="sm" variant="outline" onclick={() => void rpc.answer(null)}>取消</Button>
                {/if}
                {#if rpc.pending.timeout}
                  <span class="self-center text-muted-foreground">
                    {Math.round(rpc.pending.timeout / 1000)} 秒內沒回就自動拒絕
                  </span>
                {/if}
              </div>
            </div>
          {/if}
          <textarea
            bind:value={draft}
            onkeydown={onKeydown}
            rows="2"
            class="selectable w-full resize-none bg-transparent text-sm outline-none placeholder:text-muted-foreground"
            placeholder={rpc.running ? "輸入訊息，Enter 送出，Shift+Enter 換行" : "先綁定工作區並開新會話"}
            disabled={!rpc.running}
          ></textarea>
          <div class="flex items-center gap-2 pt-1 text-xs text-muted-foreground">
            <div class="flex items-center rounded-md border border-border p-0.5" role="group" aria-label="權限">
              {#each tierOptions as option (option.value)}
                <button
                  type="button"
                  class="rounded px-2 py-0.5 text-[11px] transition-colors {rpc.tier === option.value
                    ? 'bg-primary text-primary-foreground'
                    : 'hover:text-foreground'}"
                  title={option.hint}
                  onclick={() => void rpc.setTier(option.value)}
                >
                  {option.label}
                </button>
              {/each}
            </div>
            <span class="flex items-center gap-1">
              <span class="h-1 w-16 overflow-hidden rounded-full bg-muted">
                <span
                  class="block h-full bg-primary"
                  style="width: {Math.min(100, rpc.contextUsage?.percent ?? 0)}%"
                ></span>
              </span>
              上下文 {formatTokens(rpc.contextUsage?.tokens)} / {formatTokens(
                rpc.contextUsage?.contextWindow,
              )}
            </span>
            <Button
              size="sm"
              class="ml-auto"
              disabled={!rpc.running || !draft.trim()}
              onclick={() => void send()}
            >
              <Send class="size-3.5" />
              送出
            </Button>
          </div>
        </div>
      </div>
    </main>

    <!-- 右欄：之後放瀏覽器 / diff 檢視 -->
    <aside
      class="flex min-h-0 w-96 shrink-0 flex-col border-l border-border bg-card text-card-foreground"
    >
      <div class="flex h-11 shrink-0 items-center border-b border-border px-3 text-xs font-medium">
        檢視器
      </div>
      <div class="min-h-0 flex-1 overflow-y-auto p-3 text-xs text-muted-foreground">
        之後這裡會是檔案 diff 與完整內容檢視。
      </div>
    </aside>
  </div>
</div>
