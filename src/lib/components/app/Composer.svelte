<script lang="ts">
  import { getCurrentWebview } from "@tauri-apps/api/webview";  import { open } from "@tauri-apps/plugin-dialog";
  import Check from "@lucide/svelte/icons/check";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import Cpu from "@lucide/svelte/icons/cpu";
  import DatabaseZap from "@lucide/svelte/icons/database-zap";
  import ListOrdered from "@lucide/svelte/icons/list-ordered";
  import Paperclip from "@lucide/svelte/icons/paperclip";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Search from "@lucide/svelte/icons/search";
  import Square from "@lucide/svelte/icons/square";
  import Send from "@lucide/svelte/icons/send";
  import Zap from "@lucide/svelte/icons/zap";
  import { onMount, tick } from "svelte";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as Select from "$lib/components/ui/select/index.js";
  import PopoverPanel from "$lib/components/app/PopoverPanel.svelte";
  import AttachmentGrid from "$lib/components/app/AttachmentGrid.svelte";
  import CapabilityPopover from "$lib/components/app/capabilities/CapabilityPopover.svelte";
  import { rpc, type SlashCommand, type Tier } from "$lib/rpc.svelte.js";
  import { composer } from "$lib/composer.svelte.js";
  import { isPreviewablePath, media } from "$lib/media.svelte.js";
  import { nativePath } from "$lib/workspacePath.js";
  import { settings } from "$lib/settings.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import { viewport } from "$lib/viewport.svelte.js";

  const tierOptions: { value: Tier; label: string; hint: string }[] = [
    { value: "readonly", label: "僅查看", hint: "只能讀檔，任何寫入工具都會被拒絕（切過去會重啟 pi，工具宣告才會真的收掉）" },
    { value: "confirm", label: "確認", hint: "寫入檔案與危險 bash 都要你同意才執行" },
    { value: "full", label: "僅工作區", hint: "不彈窗直接放行，但路徑仍限制在工作區內" },
    {
      value: "unrestricted",
      label: "完全權限",
      hint: "不彈窗也不限路徑，跟 pi 自己的預設一樣（可跑出工作區）",
    },
  ];

  let pendingText = $state("");
  let textarea = $state<HTMLTextAreaElement | null>(null);
  /** 原生拖曳進行中（畫虛線遮罩用） */
  let dragging = $state(false);
  /** 整個對話框的外框（拿它算「除了輸入區以外還佔多少」） */
  let composerRoot = $state<HTMLDivElement | null>(null);
  /** 斜線指令選單選到第幾筆 */
  let menuIndex = $state(0);

  const thinkingLabels: Record<string, string> = {
    off: "不思考",
    minimal: "最小",
    low: "低",
    medium: "中",
    high: "高",
    xhigh: "超高",
    max: "最大",
  };

  /**
   * 自己接的斜線指令：pi 的內建號令是 TUI 專屬，RPC 沒有對應入口，
   * 所以這裡只列真的接得上的（走 RPC 命令），其餘交给 `prompt` 展開的 extension／prompt template／skill。
   */
  const clientCommands: SlashCommand[] = [
    { name: "compact", description: "壓縮上下文，可接補充指示", source: "client" },
    { name: "new", description: "開一個新會話", source: "client" },
    { name: "name", description: "命名目前會話（/name 名稱）", source: "client" },
    { name: "reload", description: "重載 extension／skill／設定（重開 pi 接續同一個會話）", source: "client" },
  ];

  /** 選單值用 `provider::id`，才不會撞名 */
  const modelKey = $derived(rpc.modelProvider && rpc.modelId ? `${rpc.modelProvider}::${rpc.modelId}` : "");
  const thinkingValue = $derived(rpc.thinkingLevel ?? settings.thinkingLevel);
  /** 思考級距（含 `off`）：由目前模型的 thinkingLevelMap 自己算，換模型立刻對上 */
  const levels = $derived(rpc.availableThinkingLevels);
  /** pi 回報 + 自接的，去重（同名以 client 為優先） */
  const allCommands = $derived.by(() => {
    const seen = new Set(clientCommands.map((command) => command.name));
    return [...clientCommands, ...rpc.commands.filter((command) => !seen.has(command.name))];
  });

  /** `/` 開頭且還沒有空白 → 開選單，邊打邊篩 */
  const query = $derived.by(() => {
    if (!composer.draft.startsWith("/") || /\s/.test(composer.draft)) return null;
    return composer.draft.slice(1).toLowerCase();
  });
  const matches = $derived.by(() => {
    if (query === null) return [];
    return allCommands
      .filter((command) => command.name.toLowerCase().includes(query))
      .slice(0, 8);
  });
  const menuOpen = $derived(matches.length > 0 && composer.draft.startsWith("/") && !/\s/.test(composer.draft));

  function complete(command: SlashCommand): void {
    composer.draft = `/${command.name} `;
    menuIndex = 0;
    textarea?.focus();
  }

  /** 附加檔案：pi 的 prompt 只吃字串，所以把路徑插進草稿讓它自己讀 */
  async function pickFiles(): Promise<void> {
    if (!rpc.running) return;
    const picked = await open({
      multiple: true,
      title: "附加檔案（插入路徑，pi 會自己讀）",
    }).catch(() => null);
    if (!picked) return;
    const paths = (Array.isArray(picked) ? picked : [picked]).filter(
      (path): path is string => typeof path === "string" && path.length > 0,
    );
    if (!paths.length) return;
    composer.attach(paths);
  }

  /**
   * 拖曳進來或貼上的路徑統一走這裡。
   *
   * 圖片**不進打字框**：全部收在 `composer.images`（輸入框上方的待發送縮圖列），
   * 不然一條 `@C:\Users\…\xxx.png` 就把要打的字沖得亂七八糟。真正送出時再由
   * `send()` 把這些路徑接在訊息尾巴（含外部路徑的讀取授權）。
   *
   * 一般檔案照舊插 `@路徑`（pi 自己會讀，插在文字裡反而方便調整順序）。
   * 路徑格式一律過 `nativePath()` —— 檔案總管丟過來的是 `C:\a\b.png`，但拖曳事件在
   * 某些來源會給 `/c/a/b.png`，插進草稿前要統一。
   */
  function acceptPaths(raw: string[]): void {
    const paths = raw.map((path) => nativePath(path)).filter((path) => path.length > 0);
    if (paths.length === 0) return;
    const images = paths.filter(isPreviewablePath);
    const files = paths.filter((path) => !isPreviewablePath(path));
    if (files.length > 0) composer.attach(files);
    if (images.length > 0) {
      composer.addImages(images);
      void media.ensure(images);
    }
  }

  /** `btoa` 只吃 latin1：分段轉才不會在幾 MB 的截圖上炸 call stack */
  function toBase64(bytes: Uint8Array): string {
    let binary = "";
    const chunk = 0x8000;
    for (let index = 0; index < bytes.length; index += chunk) {
      binary += String.fromCharCode(...bytes.subarray(index, index + chunk));
    }
    return btoa(binary);
  }

  /** 剪貼簿貼圖：先落地成 `tmp/paste-<timestamp>.png`，再當一般圖片接進來 */
  async function pasteImage(file: File): Promise<void> {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (bytes.length === 0) return;
    const ext = /^image\/(\w+)$/.exec(file.type)?.[1]?.replace("jpeg", "jpg") ?? "png";
    try {
      const path = await media.savePasted(`paste-${Date.now()}.${ext}`, toBase64(bytes));
      acceptPaths([path]);
      toasts.show(`貼圖已存到 ${path}`);
    } catch (reason) {
      toasts.show(reason instanceof Error ? reason.message : String(reason), "error");
    }
  }

  /** `Ctrl+V`：剪貼簿有圖就攔下來，別讓 WebView 把它當文字塞進 textarea */
  async function onPaste(event: ClipboardEvent): Promise<void> {
    const items = event.clipboardData?.items;
    if (!items) return;
    const files: File[] = [];
    for (const item of items) {
      if (item.kind !== "file" || !item.type.startsWith("image/")) continue;
      const file = item.getAsFile();
      if (file) files.push(file);
    }
    if (files.length === 0) return;
    event.preventDefault();
    for (const file of files) await pasteImage(file);
  }

  function onModelChange(key: string): void {
    const split = key.indexOf("::");
    if (split <= 0) return;
    void rpc.setModel(key.slice(0, split), key.slice(split + 2));
  }

  async function send(): Promise<void> {
    const draft = composer.draft;
    const images = [...composer.images];
    // 只貼了圖、沒打字也算送出（純圖訊息很常見）
    if (!draft.trim() && images.length === 0) return;
    composer.draft = "";
    composer.images = [];
    menuIndex = 0;
    // 自接的斜線指令先攔下來，走對應的 RPC（指令不吃圖片，有圖就只送指令）
    const slash = images.length === 0 ? /^\/([a-z-]+)(?:\s+([\s\S]*))?$/i.exec(draft.trim()) : null;
    if (slash) {
      const name = slash[1].toLowerCase();
      const rest = slash[2]?.trim() ?? "";
      if (clientCommands.some((command) => command.name === name)) {
        if (name === "compact") await rpc.compact(rest || undefined);
        else if (name === "new") await rpc.newSession();
        else if (name === "name") await rpc.nameSession(rest);
        else if (name === "reload") await rpc.reloadRuntime();
        return;
      }
    }
    // 圖片路徑在這裡才接上：`@完整路徑` 是 pi 讀得到檔的授權方式，也是歷史訊息裡
    // 縮圖的依據（`imagePathsInText`）；送之前再登記一次外部檔，右鍵動作才放行
    if (images.length) void media.ensure(images);
    const text = [draft.trimEnd(), ...images.map((path) => `@${path}`)]
      .filter((part) => part.length > 0)
      .join("\n");
    await rpc.send(text);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (menuOpen) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        menuIndex = (menuIndex + 1) % matches.length;
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        menuIndex = (menuIndex - 1 + matches.length) % matches.length;
        return;
      }
      if (event.key === "Tab" || (event.key === "Enter" && !event.shiftKey)) {
        const picked = matches[menuIndex];
        if (picked) {
          event.preventDefault();
          complete(picked);
          return;
        }
      }
      if (event.key === "Escape") {
        event.preventDefault();
        composer.draft = "";
        return;
      }
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void send();
    }
  }

  const tierLabel = (value: Tier): string =>
    tierOptions.find((option) => option.value === value)?.label ?? value;

  function formatTokens(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    // 1000.0K 很難讀，直接進位成 M
    if (value >= 1_000_000) {
      return `${(value / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
    }
    if (value >= 1000) return `${(value / 1000).toFixed(1).replace(/\.0$/, "")}k`;
    return String(value);
  }

  /** 分段估算用的數字：null 就顯示「—」，不要編一個 0 出來 */
  function formatApprox(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    return `~${formatTokens(value)}`;
  }

  /** 正在跑就每 200ms 更新一次計時（agent 回報結束才停） */
  let now = $state(Date.now());
  const timerRunning = $derived(rpc.runStartedAt !== null || rpc.streaming);
  $effect(() => {
    if (!timerRunning) return;
    now = Date.now();
    const timer = setInterval(() => {
      now = Date.now();
    }, 200);
    return () => clearInterval(timer);
  });

  function formatDuration(ms: number): string {
    const total = Math.max(0, Math.round(ms / 1000));
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor((total % 3600) / 60);
    const seconds = total % 60;
    const pad = (value: number) => String(value).padStart(2, "0");
    return hours > 0
      ? `${hours}:${pad(minutes)}:${pad(seconds)}`
      : `${minutes}:${pad(seconds)}`;
  }

  const elapsedLabel = $derived.by(() => {
    if (rpc.runStartedAt !== null) return formatDuration(now - rpc.runStartedAt);
    if (rpc.lastRunMs !== null) return formatDuration(rpc.lastRunMs);
    return "";
  });

  /** 中文式時長：`22 分 3 秒`（popover 裡用，比 `22:03` 好讀） */
  function formatClock(ms: number): string {
    if (!ms || ms < 0) return "—";
    const total = Math.round(ms / 1000);
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor((total % 3600) / 60);
    const seconds = total % 60;
    if (hours > 0) return `${hours} 時 ${minutes} 分`;
    if (minutes > 0) return `${minutes} 分 ${seconds} 秒`;
    return `${seconds} 秒`;
  }

  function formatTtft(ms: number | null | undefined): string {
    if (ms === null || ms === undefined) return "—";
    return `${(ms / 1000).toFixed(1)} 秒`;
  }

  /** 大數字：`14,570,655`（Token 那個 popover 用，比 14.6M 精確） */
  function formatBigNumber(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    return value.toLocaleString("en-US");
  }

  /**
   * popover 裡的時間類數字：故意讀一下 `now` 讓它跟計時器一起跳，
   * 不然光靠 getter 讀 Date.now()、Svelte 不會知道要重算。
   */
  const timings = $derived.by(() => {
    void now;
    return {
      model: rpc.modelMsLive,
      tool: rpc.toolMsLive,
      ttft: rpc.ttftAvgMs,
      tps: rpc.tokensPerSecond,
    };
  });

  function formatPercent(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    return `${value.toFixed(value >= 99.95 ? 0 : 1).replace(/\.0$/, "")}%`;
  }

  function formatCost(value: number | null | undefined): string {
    if (value === null || value === undefined) return "—";
    return `$${value.toFixed(4)}`;
  }

  function formatSpeed(value: number | null | undefined): string {
    if (value === null || value === undefined) return "— tok/s";
    return `${value.toFixed(value >= 10 ? 0 : 1)} tok/s`;
  }

  /** 目前模型的顯示名（清單裡有就用 name，沒有就退回 id） */
  const modelLabel = $derived(rpc.currentModelInfo?.name ?? rpc.model ?? "模型");

  // 底排那些可點開的小格子：不要邊框，只有滑鼠移到上面才浮出底色（跟參考畫面一樣）
  const ghostChip =
    "flex items-center gap-1 whitespace-nowrap rounded-md px-1.5 py-0.5 tabular-nums transition-colors hover:bg-muted/60 hover:text-foreground";

  /** 模型選單裡的搜尋字串（模型很多，跟參考畫面一樣可以邊打邊篩） */
  let modelFilter = $state("");
  const filteredModels = $derived.by(() => {
    const query = modelFilter.trim().toLowerCase();
    if (!query) return rpc.models;
    return rpc.models.filter(
      (model) =>
        model.name.toLowerCase().includes(query) || model.id.toLowerCase().includes(query),
    );
  });

  /**
   * 按供應商分組（自訂供應商一多，平鋪清單看不出哪個模型是哪家的）。
   * 分組只影響「顯示」，改了搜尋一樣是整個清單在篩，不用先選供應商才能找。
   */
  const modelGroups = $derived.by(() => {
    const map = new Map<string, (typeof rpc.models)[number][]>();
    for (const model of filteredModels) {
      const list = map.get(model.provider);
      if (list) list.push(model);
      else map.set(model.provider, [model]);
    }
    return [...map.entries()].map(([provider, models]) => ({ provider, models }));
  });

  /** 上下文還剩多少可以塞 */
  const remainingTokens = $derived.by(() => {
    const usage = rpc.contextUsage;
    if (!usage?.tokens || !usage.contextWindow) return null;
    return Math.max(0, usage.contextWindow - usage.tokens);
  });

  // 模型清單是 App.svelte 開場就抓的；這裡只是保險（例如熱更新後 store 被重建）
  onMount(() => {
    if (!rpc.models.length) void rpc.loadModels();
    // 視窗變高變矮，可用高度也跟著變
    window.addEventListener("resize", fitTextarea);

    // 原生拖曳：HTML5 `ondrop` 拿不到本機完整路徑，只能聽 webview 的事件
    // （`unlisten()` 一定要做，熱重載會把元件重掛，不然每重載一次就多一份監聽器）
    const unlisten = getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") {
          dragging = true;
          return;
        }
        if (payload.type === "leave") {
          dragging = false;
          return;
        }
        if (payload.type === "drop") {
          dragging = false;
          acceptPaths(payload.paths ?? []);
        }
      })
      .catch(() => null);

    return () => {
      window.removeEventListener("resize", fitTextarea);
      void unlisten.then((stop) => stop?.());
    };
  });

  /**
   * 輸入框跟著內容長高（參考畫面：打長文時整個對話框往上推，訊息區讓位）。
   * 上限 `max-h-[220px]`，再高就讓 textarea 自己出捲軸——卡片高度有上限才不會吃掉對話區。
   */
  function fitTextarea(): void {
    const el = textarea;
    if (!el) return;
    // 先歸零才量得到真實內容高度（不歸零只會越長越高）
    el.style.height = "auto";
    const chrome = composerRoot ? composerRoot.clientHeight - el.offsetHeight : 0;
    // 可用高度取「中間那一欄」的高度（不是外框的父節點，那只是外框 wrapper）
    const pane = composerRoot?.closest("main")?.clientHeight ?? window.innerHeight;
    const max = Math.max(76, Math.min(220, pane * 0.5 - chrome));
    el.style.height = `${Math.min(el.scrollHeight, max)}px`;
  }

  // 內容一變就重算：composer.draft 現在住在 composer store，讀它一樣會被追蹤
  $effect(() => {
    void composer.draft;
    void tick().then(fitTextarea);
  });

  /** 外面（空白對話的建議卡）填字時把焦點帶過來，游標放到最後 */
  $effect(() => {
    if (!composer.fillTick) return;
    void composer.fillTick;
    void tick().then(() => {
      const el = textarea;
      if (!el) return;
      const end = composer.draft.length;
      el.focus();
      el.setSelectionRange(end, end);
    });
  });
</script>

<!-- 原生拖曳遮罩：固定在整個視窗上，`pointer-events-none` 才不會把 drop 事件自己吃掉 -->
{#if dragging}
  <div
    class="pointer-events-none fixed inset-0 z-40 flex items-center justify-center bg-primary/10 p-6"
  >
    <div
      class="rounded-2xl border-2 border-dashed border-primary bg-card/95 px-6 py-4 text-center shadow-lg"
    >
      <div class="text-sm font-medium">放開以附加檔案或圖片</div>
      <div class="mt-1 text-[11px] font-normal text-muted-foreground">
        圖片會多一張縮圖，其他檔案只插入路徑
      </div>
    </div>
  </div>
{/if}

<!-- 輸入卡片：寬度跟上方訊息列表完全一致（同一個 clamp），底部留白讓它懸浮、不死貼視窗底緣 -->
<div
  class="mx-auto w-full max-w-[clamp(680px,65vw,900px)] shrink-0 pb-5 {viewport.narrow
    ? 'px-3'
    : 'px-6'}"
>
  <div
    bind:this={composerRoot}
    class="relative rounded-2xl border border-border bg-card/90 shadow-sm transition-all focus-within:border-primary/50 focus-within:ring-1 focus-within:ring-primary/20"
  >
    {#if rpc.pending}
      <div class="mx-3 mt-3 rounded-lg border border-primary/40 bg-primary/5 p-2 text-xs">
        <div class="font-medium whitespace-pre-wrap">{rpc.pending.title}</div>
        {#if rpc.pending.message}
          <div
            class="mt-1 max-h-32 overflow-y-auto whitespace-pre-wrap font-mono text-muted-foreground"
          >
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

    <!-- 斜線指令選單：浮在卡片「上方」（卡片貼著視窗底，往下長會跑出畫面） -->
    {#if menuOpen}
      <div
        class="absolute inset-x-2 bottom-full z-50 mb-2 max-h-56 overflow-y-auto rounded-xl border border-border bg-popover p-1 text-xs shadow-2xl"
      >
        {#each matches as command, index (command.name)}
          <button
            type="button"
            class="flex w-full items-baseline gap-2 rounded px-2 py-1 text-left transition-colors {index === menuIndex
              ? 'bg-accent text-accent-foreground'
              : 'hover:bg-accent/50'}"
            onmouseenter={() => (menuIndex = index)}
            onclick={() => complete(command)}
          >
            <span class="font-mono">/{command.name}</span>
            {#if command.description}
              <span class="truncate text-muted-foreground">{command.description}</span>
            {/if}
            <span class="ml-auto shrink-0 text-[10px] text-muted-foreground">{command.source}</span>
          </button>
        {/each}
      </div>
    {/if}

    <!-- 待發送的附件：可移除的縮圖預覽列（拖曳與 Ctrl+V 都會進來） -->
    {#if composer.images.length}
      <div class="px-3 pt-3">
        <AttachmentGrid
          paths={composer.images}
          removable
          onremove={(path) => composer.removeImage(path)}
        />
      </div>
    {/if}

    <!-- 多行輸入：自己的邊框／陰影／focus ring 全部拿掉，交給外層卡片發光 -->
    <textarea
      bind:this={textarea}
      bind:value={composer.draft}
      onkeydown={onKeydown}
      onpaste={onPaste}
      rows="2"
      class="selectable block max-h-[220px] min-h-[76px] w-full resize-none overflow-y-auto border-0 bg-transparent px-4 pt-3.5 pb-2 text-sm outline-none focus-visible:ring-0 placeholder:text-muted-foreground"
      placeholder={rpc.running
        ? "輸入問題：Enter 送出，Shift+Enter 換行，/ 呼出指令選單"
        : "先在左欄選工作區（選完會自動開會話）"}
      disabled={!rpc.running}
    ></textarea>

    <!-- 卡片內嵌工具列：左邊附加檔案，右邊模型切換與送出 -->
    <div class="flex items-center justify-between gap-2 px-3 pt-1 pb-2.5">
      <div class="flex min-w-0 items-center gap-0.5">
        <Button
          variant="ghost"
          size="sm"
          class="gap-1 px-1.5 text-[11px] text-muted-foreground"
          disabled={!rpc.running}
          title="附加檔案：把路徑插進訊息裡（pi 會自己讀檔）"
          onclick={() => void pickFiles()}
        >
          <Paperclip class="size-3.5" />
          {#if !viewport.narrow}<span>附加</span>{/if}
        </Button>
      </div>

      <div class="flex shrink-0 items-center gap-1.5">
        <CapabilityPopover compact={viewport.narrow} />
        {#if rpc.models.length}
          <!-- 模型＋思考檔位：同一顆按鈕，展開後左邊選模型、右邊選思考 -->
          <PopoverPanel align="right" width="w-[26rem]">
            {#snippet trigger(toggle)}
              <button
                type="button"
                class="flex h-7 items-center gap-1 rounded-md px-1.5 text-[11px] transition-colors hover:bg-muted/60 {viewport.narrow
                  ? 'max-w-28'
                  : 'max-w-56'}"
                title="模型與思考檔位"
                onclick={toggle}
              >
                <Cpu class="size-3 shrink-0" />
                <span class="truncate">{modelLabel}</span>
                <span class="shrink-0 text-muted-foreground">
                  {thinkingLabels[thinkingValue] ?? thinkingValue}
                </span>
                <ChevronUp class="size-3 shrink-0 opacity-60" />
              </button>
            {/snippet}
            <div class="flex h-72">
              <div class="flex min-w-0 flex-1 flex-col border-r border-border/60">
                <div class="flex items-center gap-1 border-b border-border/60 px-2 py-1.5">
                  <Search class="size-3 shrink-0 text-muted-foreground" />
                  <input
                    class="min-w-0 flex-1 bg-transparent text-[11px] outline-none placeholder:text-muted-foreground"
                    placeholder="搜尋模型"
                    bind:value={modelFilter}
                  />
                </div>
                <div class="min-h-0 flex-1 overflow-y-auto p-1">
                  {#each modelGroups as group (group.provider)}
                    <div class="px-2 pt-1 pb-0.5 text-[10px] font-medium text-muted-foreground/70">
                      {group.provider}
                    </div>
                    {#each group.models as model (`${model.provider}::${model.id}`)}
                      {@const key = `${model.provider}::${model.id}`}
                      <button
                        type="button"
                        class="flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-[11px] transition-colors hover:bg-muted/60 {key ===
                        modelKey
                          ? 'text-foreground'
                          : 'text-muted-foreground'}"
                        onclick={() => onModelChange(key)}
                      >
                        <Check
                          class="size-3 shrink-0 {key === modelKey ? 'opacity-100' : 'opacity-0'}"
                        />
                        <span class="truncate">{model.name}</span>
                      </button>
                    {/each}
                  {/each}
                  {#if filteredModels.length === 0}
                    <div class="px-2 py-4 text-center text-[11px] text-muted-foreground">
                      找不到模型
                    </div>
                  {/if}
                </div>
              </div>
              <div class="flex w-32 flex-col">
                <div class="border-b border-border/60 px-2 py-1.5 text-[11px] text-muted-foreground">
                  思考檔位
                </div>
                <div class="min-h-0 flex-1 overflow-y-auto p-1">
                  {#each levels as level (level)}
                    <button
                      type="button"
                      class="flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-[11px] transition-colors hover:bg-muted/60 {level ===
                      thinkingValue
                        ? 'text-foreground'
                        : 'text-muted-foreground'}"
                      onclick={() => void rpc.setThinkingLevel(level)}
                    >
                      <Check
                        class="size-3 shrink-0 {level === thinkingValue ? 'opacity-100' : 'opacity-0'}"
                      />
                      <span class="truncate">{thinkingLabels[level] ?? level}</span>
                    </button>
                  {/each}
                </div>
              </div>
            </div>
          </PopoverPanel>
        {:else}
          <!-- 模型清單沒抓回來（probe_models 失敗或還在跑）：給一顆重試，不要默默空白 -->
          <button
            type="button"
            class="flex h-7 items-center gap-1 rounded-md px-1.5 text-[11px] text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground"
            title={rpc.error ?? "模型清單還沒抓回來，點一下重試"}
            disabled={rpc.modelsLoading}
            onclick={() => void rpc.loadModels()}
          >
            <RefreshCw class="size-3 shrink-0 {rpc.modelsLoading ? 'animate-spin' : ''}" />
            {#if !viewport.narrow}<span>{rpc.modelsLoading ? "讀取模型…" : "重試模型清單"}</span>{/if}
          </button>
        {/if}
        {#if rpc.streaming && !composer.draft.trim() && composer.images.length === 0}
          <Button
            size="sm"
            variant="secondary"
            title="停止這一輪（pi 進程留著）"
            onclick={() => void rpc.stopRun()}
          >
            <Square class="size-3.5" />
            {#if !viewport.narrow}<span>停止</span>{/if}
          </Button>
        {:else}
          <Button
            size="sm"
            disabled={!rpc.running || (!composer.draft.trim() && composer.images.length === 0)}
            onclick={() => void send()}
          >
            <Send class="size-3.5" />
            {#if !viewport.narrow}<span>送出</span>{/if}
          </Button>
        {/if}
      </div>
    </div>
  </div>

  <!-- 狀態列：低對比小字，貼在卡片正下方，不搶輸入卡片的視覺焦點 -->
  <div
    class="flex items-center justify-between gap-3 px-1 pt-1.5 text-xs text-muted-foreground"
  >
    <!-- 注意：這排有 container-type（見 <style>），容器寬度算「不含內容」，所以在 flex 裡一定要 flex-1，不然會縮成 0 寬、整排消失 -->
    <div class="chip-row no-scrollbar flex min-w-0 flex-1 items-center gap-2 overflow-x-auto">
      <!-- 權限：三段收成一個「往上展開」的選單，按鈕文字就是目前這一段 -->
      <Select.Root
        type="single"
        value={rpc.tier}
        onValueChange={(value) => {
          if (typeof value === "string") void rpc.setTier(value as Tier);
        }}
      >
        <Select.Trigger
          size="sm"
          class="h-5 shrink-0 gap-0.5 whitespace-nowrap border-0 bg-transparent px-1 text-[11px] shadow-none hover:bg-muted/60 dark:bg-transparent dark:hover:bg-muted/60"
          title={tierOptions.find((option) => option.value === rpc.tier)?.hint ?? "權限"}
        >
          {tierLabel(rpc.tier)}
        </Select.Trigger>
        <Select.Content side="top">
          {#each tierOptions as option (option.value)}
            <Select.Item value={option.value} label={option.label}>
              <div class="flex flex-col">
                <span>{option.label}</span>
                <span class="text-[10px] text-muted-foreground">{option.hint}</span>
              </div>
            </Select.Item>
          {/each}
        </Select.Content>
      </Select.Root>

      <!-- 上下文：點開看用量明細 -->
      <PopoverPanel width="w-72">
        {#snippet trigger(toggle)}
          <button
            type="button"
            class="{ghostChip} chip shrink-0"
            title="上下文用量（點開看明細）"
            onclick={toggle}
          >
            <span class="h-1 w-10 shrink-0 overflow-hidden rounded-full bg-muted">
              <span
                class="block h-full bg-primary"
                style="width: {Math.min(100, rpc.contextUsage?.percent ?? 0)}%"
              ></span>
            </span>
            {formatPercent(rpc.contextUsage?.percent)}
          </button>
        {/snippet}
        <div class="space-y-1 p-2">
          <div class="mb-2 flex items-baseline justify-between gap-2 border-b border-border/60 pb-1.5">
            <span class="font-medium text-foreground">上下文已用 {formatPercent(rpc.contextUsage?.percent)}</span>
            <span class="tabular-nums text-foreground">
              ~{formatTokens(rpc.contextUsage?.tokens)} / {formatTokens(rpc.contextUsage?.contextWindow)}
            </span>
          </div>
          <div class="mb-2 h-1 w-full overflow-hidden rounded-full bg-muted">
            <span
              class="block h-full bg-primary/70"
              style="width: {Math.min(100, rpc.contextUsage?.percent ?? 0)}%"
            ></span>
          </div>
          {@render statRow("系統提示詞（估算）", formatApprox(rpc.contextBreakdown?.system))}
          {@render statRow("工具定義（估算）", formatApprox(rpc.contextBreakdown?.tools))}
          {@render statRow("對話訊息（差額）", formatApprox(rpc.contextBreakdown?.conversation))}
          <div class="mt-2 border-t border-border/60 pt-1.5">
            {@render statRow("已用（pi 回報）", formatTokens(rpc.contextUsage?.tokens))}
          </div>
          {@render statRow("視窗大小", formatTokens(rpc.contextUsage?.contextWindow))}
          {@render statRow("還剩", formatTokens(remainingTokens))}
          <div class="border-t border-border/60 pt-1.5 text-[10px] leading-relaxed text-muted-foreground">
            只有總量是 pi 精報的：系統提示詞與工具定義拿 pi 給的原文估，對話是扣完的差額。滿了 pi 會自己壓縮，也可以手動
            <span class="font-mono">/compact</span>
          </div>
        </div>
      </PopoverPanel>

      <!-- 輪次／動作（窄視窗只留上下文，其餘收起來） -->
      {#if !viewport.narrow}
      <PopoverPanel width="w-64">
        {#snippet trigger(toggle)}
          <button
            type="button"
            class="{ghostChip} chip shrink-0"
            title="會話統計（點開看明細）"
            onclick={toggle}
          >
            <ListOrdered class="size-3 shrink-0" />
            {rpc.turn} 輪 · {rpc.step} 步
          </button>
        {/snippet}
        <div class="space-y-1 p-2">
          <div class="mb-2 flex items-baseline justify-between gap-2 border-b border-border/60 pb-1.5">
            <span class="font-medium text-foreground">會話統計</span>
            <span class="tabular-nums text-foreground">{rpc.turn} 輪 · {rpc.step} 步</span>
          </div>
          {@render statRow("模型用時", formatClock(timings.model))}
          {@render statRow("工具呼叫用時", formatClock(timings.tool))}
          {@render statRow("首 token 平均（TTFT）", formatTtft(timings.ttft))}
          {@render statRow("輸出速度（TPS）", formatSpeed(timings.tps))}
          <div class="mt-2 border-t border-border/60 pt-1.5">
            {@render statRow("這一輪耗時", elapsedLabel || "—")}
            {@render statRow("你的訊息", String(rpc.stats?.userMessages ?? "—"))}
            {@render statRow("pi 的回覆", String(rpc.stats?.assistantMessages ?? "—"))}
            {@render statRow("工具呼叫次數", String(rpc.stats?.toolCalls ?? "—"))}
            {@render statRow("成本", formatCost(rpc.stats?.cost))}
          </div>
          <div class="border-t border-border/60 pt-1.5 text-[10px] leading-relaxed text-muted-foreground">
            時間類統計從這次開啟 pi 算起，跑的時候每秒跟著跳
          </div>
        </div>
      </PopoverPanel>

      <!-- 速度 -->
      <PopoverPanel width="w-64">
        {#snippet trigger(toggle)}
          <button
            type="button"
            class="{ghostChip} chip shrink-0"
            title="輸出速度（點開看明細）"
            onclick={toggle}
          >
            <Zap class="size-3 shrink-0" />
            {formatSpeed(rpc.tokensPerSecond)}
          </button>
        {/snippet}
        <div class="space-y-1 p-2">
          <div class="mb-1.5 font-medium text-foreground">輸出速度</div>
          {@render statRow("這一輪", formatSpeed(rpc.tokensPerSecond))}
          {@render statRow("生成耗時（不含等待首字）", formatTtft(rpc.generationSeconds * 1000))}
          {@render statRow(
            rpc.runOutputTokens === null ? "這一輪輸出（估算）" : "這一輪輸出（pi 回報）",
            formatTokens(rpc.runOutputCount),
          )}
          {@render statRow("整個會話輸出", formatTokens(rpc.stats?.tokens.output))}
          {@render statRow("已跑", elapsedLabel || "—")}
          <div class="border-t border-border/60 pt-1.5 text-[10px] leading-relaxed text-muted-foreground">
            速度從第一個字抵達才起算（不把等待首字算進去），串流中每 0.2 秒更新；拿到 pi 回報的真實 token 就立刻校正，有
            llama.cpp 的 timings 就直接用它的數字。
          </div>
        </div>
      </PopoverPanel>

      <!-- 緩存命中 -->
      <PopoverPanel width="w-64">
        {#snippet trigger(toggle)}
          <button
            type="button"
            class="{ghostChip} chip shrink-0"
            title="Token 用量與快取命中（點開看明細）"
            onclick={toggle}
          >
            <DatabaseZap class="size-3 shrink-0" />
            {formatTokens(rpc.stats?.tokens.total)}
            <span class="opacity-60">· {formatPercent(rpc.cacheHitPercent)}</span>
          </button>
        {/snippet}
        <div class="space-y-1 p-2">
          <div class="mb-2 flex items-baseline justify-between gap-2 border-b border-border/60 pb-1.5">
            <span class="flex items-center gap-1.5 font-medium text-foreground">
              <DatabaseZap class="size-3.5 shrink-0" />
              Token 用量
            </span>
            <span class="tabular-nums text-foreground">{formatBigNumber(rpc.stats?.tokens.total)} tok</span>
          </div>
          {@render statRow("快取命中", formatPercent(rpc.cacheHitPercent))}
          {@render statRow("未快取輸入", `${formatBigNumber(rpc.stats?.tokens.input)} tok`)}
          {@render statRow("快取讀取", `${formatBigNumber(rpc.stats?.tokens.cacheRead)} tok`)}
          {@render statRow("新增快取", `${formatBigNumber(rpc.stats?.tokens.cacheWrite)} tok`)}
          {@render statRow("輸出", `${formatBigNumber(rpc.stats?.tokens.output)} tok`)}
          <div class="border-t border-border/60 pt-1.5">
            {@render statRow("成本", formatCost(rpc.stats?.cost))}
          </div>
          <div class="border-t border-border/60 pt-1.5 text-[10px] leading-relaxed text-muted-foreground">
            整個會話累計（pi 每 1.2 秒回報一次）
          </div>
        </div>
      </PopoverPanel>
      {/if}
    </div>

    <!-- 右邊：這一輪跑多久、已經完成幾步（窄視窗整組收掉） -->
    {#if !viewport.narrow}
    <div class="flex shrink-0 items-center gap-2 tabular-nums">
      {#if elapsedLabel}
        <span>{elapsedLabel}</span>
      {/if}
      <span>已完成 {rpc.step} 步</span>
    </div>
    {/if}
  </div>
</div>

<!-- 明細列：左標籤右數值（上面那些小格子點開後用） -->
{#snippet statRow(label: string, value: string)}
  <div class="flex items-baseline justify-between gap-3">
    <span class="text-muted-foreground">{label}</span>
    <span class="tabular-nums text-foreground">{value}</span>
  </div>
{/snippet}

<style>
  /* 窄的時候這排會自己橫向捲，不要撐寬中間欄（量小可以不理，但 chip 多時會擠） */
  .chip-row {
    container-type: inline-size;
  }
</style>
