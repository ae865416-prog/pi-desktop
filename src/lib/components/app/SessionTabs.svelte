<script lang="ts">
  /**
   * 會話分頁列（第 4 期；第 7 期補拖曳排序／中鍵關閉／右鍵選單；detach 期補外移／ghost 分頁）。
   *
   * 只有「真的被開過」的會話才有分頁（`sessions.openSessions`）；一個以下整條不出現，
   * 第 2 個開起來才冒出來、關回 1 個又消失 —— **但有分頁住在獨立視窗時一律顯示**
   * （`sessions.showsTabStrip`），不然使用者會找不到把分頁收回來的入口。
   *
   * 拖曳是 pointer events（**不是** HTML5 draggable）：`dragend` 的 `clientX/Y` 出不了視窗，
   * 拿不到「滑鼠在螢幕上的位置」，就沒辦法在放手的地方開視窗。這裡用
   * `pointermove` 的座標算「離開分頁列矩形多遠」，超過 40px ＝ 外移意圖，
   * `pointerup` 再拿 `screenX/screenY` 交給 `sessions.detachToWindow()`。
   */
  import AppWindow from "@lucide/svelte/icons/app-window";
  import ArrowUpRight from "@lucide/svelte/icons/arrow-up-right";
  import ArrowDownToLine from "@lucide/svelte/icons/arrow-down-to-line";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import X from "@lucide/svelte/icons/x";
  import { emit, listen } from "@tauri-apps/api/event";
  import { tick } from "svelte";

  import StatusDot from "$lib/components/app/StatusDot.svelte";
  import type { RpcStore } from "$lib/rpc.svelte.js";
  import { sessionStatus } from "$lib/sessionStatus.js";
  import { sessions } from "$lib/sessions.svelte.js";
  import { settings } from "$lib/settings.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import { isDetachedShell as isDetached } from "$lib/windowShell.js";
  import {
    DOCK_PREVIEW_EVENT,
    HANDOFF_PREVIEW_EVENT,
    dockSession,
    focusDetached,
    setTabStripRect,
    windowAt,
    type DetachedInfo,
    type DockPreviewPayload,
    type HandoffPreviewPayload,
  } from "$lib/windows.js";

  /** 離開分頁列多遠就「立刻」開新視窗（Chrome 手感：越線即生，不等放開） */
  const DETACH_THRESHOLD = 28;
  /** 移動超過這個距離才進入拖曳（低於 15px 都還算「點一下」，不然手抖就變拖曳） */
  const DRAG_THRESHOLD = 15;

  const tabs = $derived(sessions.openSessions);
  /** ghost 分頁：key 一定要用「現在在獨立視窗」那組，本地沒有 store 的（app 重開）也要畫得出來 */
  const ghosts = $derived(sessions.ghostIds);

  let menu = $state<{ key: string; x: number; y: number; kind: "tab" | "ghost" } | null>(null);
  let strip = $state<HTMLDivElement | null>(null);
  /** 拖曳中游標壓在哪顆獨立視窗上（命中就在那顆亮框，放開換過去） */
  let hoverTarget = $state<string | null>(null);
  let probingHover = false;
  let lastProbeAt = 0;

  type DragState = {
    key: string;
    from: number;
    startX: number;
    startY: number;
    pointerX: number;
    pointerY: number;
    started: boolean;
    pointerId: number;
    /** 已經越線外移（拖曳交給作業系統），後續 pointer 事件全部丟掉 */
    handedOff: boolean;
    /** 越線後正在問後端「這點有沒有別的獨立視窗」，問的過程中不要再問一次 */
    probing: boolean;
  };
  let drag = $state<DragState | null>(null);
  /** 已經拖到「放手就開新視窗」的距離外 */
  let detachIntent = $state(false);
  /** 放手會插進第幾個位置（只有排序模式有值） */
  let dropIndex = $state<number | null>(null);
  /** 拖曳中的獨立視窗現在放開會合併（Rust 算的熱區命中） */
  let dockPreview = $state(false);

  /**
   * 把分頁列的螢幕位置回報給 Rust（拖曳合併的熱區）。
   * 送的是視口座標，換算交給後端（見 `set_tab_strip_rect`）。
   */
  let reported = "";
  function reportStrip(): void {
    if (isDetached) return;
    const rect = strip?.getBoundingClientRect();
    const key = rect ? `${rect.x},${rect.y},${rect.width},${rect.height}` : "none";
    if (key === reported) return;
    reported = key;
    void setTabStripRect(rect ?? null).catch(() => {});
  }

  // 位置可能因為側欄開關／分頁增減／視窗縮放而變，卻不會觸發任何 $effect：
  // 便宜地每 500ms 比一次字串，有變才 invoke（不做 ResizeObserver 那套）。
  $effect(() => {
    void sessions.showsTabStrip;
    void tabs.length;
    void tick().then(reportStrip);
    const timer = setInterval(reportStrip, 500);
    return () => clearInterval(timer);
  });

  $effect(() => {
    if (isDetached) return;
    const off = listen<DockPreviewPayload>(DOCK_PREVIEW_EVENT, (event) => {
      const payload = event.payload;
      if (!payload) return;
      dockPreview = Boolean(payload.inside) && sessions.detachedIds.includes(payload.sessionId);
    });
    return () => void off.then((unlisten) => unlisten());
  });

  /** 分頁標題只留前面幾個字（完整文字放 title 提示） */
  function clip(text: string, max = 12): string {
    const flat = text.replace(/\s+/g, " ").trim();
    return flat.length > max ? `${flat.slice(0, max)}…` : flat;
  }

  /**
   * 分頁標題＝會話標題前幾個字（比工作區名直觀）；還沒對話的新會話用「新會話」，
   * 撞名（例如兩個都還沒開始聊）才補 #2 #3。
   */
  const labels = $derived.by(() => {
    const base = new Map<string, string>();
    for (const store of tabs) {
      const title = store.sessionTitle?.trim();
      base.set(store.key, title ? clip(title) : "新會話");
    }
    const seen = new Map<string, number>();
    const out = new Map<string, string>();
    for (const store of tabs) {
      const name = base.get(store.key) ?? "新會話";
      const count = (seen.get(name) ?? 0) + 1;
      seen.set(name, count);
      out.set(store.key, count > 1 ? `${name} #${count}` : name);
    }
    // 獨立視窗那幾顆：本地有 store 就用它的標題，沒有就用標題列上顯示的字
    for (const key of ghosts) {
      const store = sessions.all.find((item) => item.key === key);
      const title = store?.sessionTitle?.trim();
      if (!out.has(key)) out.set(key, title ? clip(title) : "獨立視窗");
    }
    return out;
  });

  function activate(store: RpcStore): void {
    sessions.activate(store.key);
    if (store.workspace && store.workspace !== settings.workspace) {
      settings.setWorkspace(store.workspace);
    }
  }

  function closeMenu(): void {
    menu = null;
  }

  function openMenu(event: MouseEvent, store: RpcStore, kind: "tab" | "ghost" = "tab"): void {
    event.preventDefault();
    event.stopPropagation();
    menu = { key: store.key, x: event.clientX, y: event.clientY, kind };
  }

  /** ghost 分頁沒有 store（app 重開過）也能開選單，只帶 key */
  function openGhostMenu(event: MouseEvent, key: string): void {
    event.preventDefault();
    event.stopPropagation();
    menu = { key, x: event.clientX, y: event.clientY, kind: "ghost" };
  }

  function onAuxClick(event: MouseEvent, store: RpcStore): void {
    // 中鍵＝關分頁（瀏覽器習慣），不要讓它變成貼上或捲動
    if (event.button !== 1) return;
    event.preventDefault();
    void sessions.close(store.key);
  }

  /** 指標落在第幾個「插入點」（0＝最前面，tabs.length＝最後面） */
  function insertionAt(clientX: number): number | null {
    if (!strip) return null;
    const items = [...strip.querySelectorAll<HTMLElement>("[data-tab-index]")];
    for (const item of items) {
      const rect = item.getBoundingClientRect();
      if (clientX < rect.left + rect.width / 2) return Number(item.dataset.tabIndex);
    }
    return items.length ? items.length : null;
  }

  function onPointerDown(event: PointerEvent, store: RpcStore, index: number): void {
    if (event.button !== 0) return;
    // 關閉鈕／右鍵選單不要啟動拖曳
    if ((event.target as HTMLElement | null)?.closest("[data-tab-action]")) return;
    // 指標捕獲：沒這一行的話，滑鼠一甩出 webview 邊界就再也收不到 pointermove，
    // 4K／多螢幕高速拖曳時會「拖到一半斷掉」。所有事件都還是會冒泡到 window。
    try {
      (event.currentTarget as HTMLElement | null)?.setPointerCapture(event.pointerId);
    } catch {
      /* 某些合成事件沒有真的 pointer，失敗就算了 */
    }
    drag = {
      key: store.key,
      from: index,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      pointerX: event.clientX,
      pointerY: event.clientY,
      started: false,
      handedOff: false,
      probing: false,
    };
    detachIntent = false;
    dropIndex = null;
  }

  /** 游標是不是已經跑到 webview 外面（拖曳中仍會收到事件，只是座標會超出視口） */
  function outsideViewport(event: PointerEvent): boolean {
    return (
      event.clientX < 0 ||
      event.clientY < 0 ||
      event.clientX > window.innerWidth ||
      event.clientY > window.innerHeight
    );
  }

  function onPointerMove(event: PointerEvent): void {
    const state = drag;
    if (!state || state.handedOff) return;
    state.pointerX = event.clientX;
    state.pointerY = event.clientY;
    if (!state.started) {
      if (
        Math.abs(event.clientX - state.startX) < DRAG_THRESHOLD &&
        Math.abs(event.clientY - state.startY) < DRAG_THRESHOLD
      ) {
        return;
      }
      state.started = true;
    }
    const rect = strip?.getBoundingClientRect();
    const far = rect
      ? Math.max(
          rect.left - event.clientX,
          event.clientX - rect.right,
          rect.top - event.clientY,
          event.clientY - rect.bottom,
        )
      : 0;
    // 兩個條件任一個成立就亮：離開分頁列超過 28px，或游標已經甩出視窗外
    detachIntent = far > DETACH_THRESHOLD || outsideViewport(event);
    dropIndex = detachIntent ? null : insertionAt(event.clientX);
    // 拖曳中持續低頻問「這點有沒有別的獨立視窗」：命中就先亮框，放開才換
    if (state.started) probeHover(state, event);
    // 越線：游標壓在別人身上時先不要開新視窗（等放開去換），否則照舊即時外移
    if (detachIntent && !hoverTarget) void resolveDrop(state, event);
  }

  /**
   * 拖曳途中低頻問後端「這個螢幕座標有沒有獨立視窗」，命中就請對方亮框。
   *
   * 120ms 節流：`windowAt` 是 invoke，每 frame 問一次太貴；拖曳手勢只求「接近了要亮」，
   * 真正的落點仍由 `pointerup` 那刻再確認一次。
   */
  function probeHover(state: DragState, event: PointerEvent): void {
    const now = performance.now();
    if (probingHover || now - lastProbeAt < 120) return;
    probingHover = true;
    lastProbeAt = now;
    void windowAt(event.screenX, event.screenY)
      .then((hit) => {
        const next = hit && hit.sessionId !== state.key ? hit.sessionId : null;
        if (next === hoverTarget) return;
        if (hoverTarget) publishHandoffPreview(hoverTarget, null);
        hoverTarget = next;
        if (next) publishHandoffPreview(next, state.key);
      })
      .catch(() => {
        /* 查不到就當沒命中，不影響外移那條路 */
      })
      .finally(() => {
        probingHover = false;
      });
  }

  /** 告訴目標視窗「有人拖著分頁壓在你身上了 / 離開了」 */
  function publishHandoffPreview(targetSession: string | null, dragged: string | null): void {
    const payload: HandoffPreviewPayload = {
      sessionId: dragged ?? "",
      targetSessionId: targetSession ?? "",
      inside: Boolean(targetSession && dragged),
    };
    void emit(HANDOFF_PREVIEW_EVENT, payload).catch(() => {});
  }

  /** 收掉拖曳時的亮框（放開、取消、換完都要叫，不要留下殘影） */
  function clearHover(): void {
    if (hoverTarget) publishHandoffPreview(hoverTarget, null);
    hoverTarget = null;
  }

  /** 放開那一刻再確認一次落點（節流版本可能已經過時） */
  async function confirmHover(event: PointerEvent): Promise<string | null> {
    try {
      const hit = await windowAt(event.screenX, event.screenY);
      return hit?.sessionId ?? null;
    } catch {
      return hoverTarget;
    }
  }

  /**
   * 越線了，決定要幹什麼：
   *
   * - 游標壓在別的獨立視窗上 → 把這顆換進那個視窗（`handOffToWindow`，原地換內容）
   * - 否則 → 在游標位置開一個新的獨立視窗（`handOff`）
   *
   * 只問一次後端：這條路徑走完分頁就交出去了（`handedOff` 鎖住）。
   */
  async function resolveDrop(state: DragState, event: PointerEvent): Promise<void> {
    if (state.handedOff || state.probing) return;
    state.probing = true;
    let target: DetachedInfo | null = null;
    try {
      target = await windowAt(event.screenX, event.screenY);
    } catch {
      target = null;
    }
    state.probing = false;
    if (target && target.sessionId !== state.key) {
      // 命中：先亮框，等使用者放開才真的換（不要一碰就抽走）
      if (target.sessionId !== hoverTarget) {
        if (hoverTarget) publishHandoffPreview(hoverTarget, null);
        hoverTarget = target.sessionId;
        publishHandoffPreview(target.sessionId, state.key);
      }
      return;
    }
    await handOff(state, event);
  }

  /**
   * 拖到別人身上放開：兩邊互換（它過來、原本那顆回主視窗）。
   *
   * 只在 `pointerup` 呼叫（拖曳中就換掉太突然，使用者看不到亮框）。
   */
  async function swapIntoWindow(
    state: DragState,
    event: PointerEvent | null,
    targetSession: string,
  ): Promise<void> {
    if (state.handedOff) return;
    state.handedOff = true;
    dropIndex = null;
    if (event) releaseCapture(event, state.pointerId);
    drag = null;
    detachIntent = false;
    clearHover();
    const ok = await sessions.handOffToWindow(state.key, targetSession);
    if (!ok) toasts.show("換不過去，回主視窗再拖一次", "error");
  }

  /**
   * 越線即刻外移（Chrome 的「拉出即開窗」）。
   *
   * 重點是**不等 `pointerup`**：立刻在游標位置建視窗，後端建完就叫 `start_dragging()`，
   * 讓使用者抓著真正的視窗繼續拖。所以這裡只送一次（`handedOff` 鎖住），
   * 之後的 pointermove 直接丟掉（那時已經是 OS 在拖那顆視窗了）。
   */
  async function handOff(state: DragState, event: PointerEvent): Promise<void> {
    if (state.handedOff) return;
    state.handedOff = true;
    dropIndex = null;
    clearHover();
    releaseCapture(event, state.pointerId);
    const ok = await sessions.detachToWindow(state.key, { x: event.screenX, y: event.screenY }, { follow: true });
    drag = null;
    detachIntent = false;
    if (!ok) toasts.show("這顆會話還不能外移（先讓它跑起來）", "error");
  }

  async function onPointerUp(event: PointerEvent): Promise<void> {
    const state = drag;
    if (!state) return;
    const intent = detachIntent;
    const target = dropIndex;
    const started = state.started;
    const handedOff = state.handedOff;
    const hovered = hoverTarget;
    drag = null;
    detachIntent = false;
    dropIndex = null;
    clearHover();
    releaseCapture(event, state.pointerId);
    // 已經越線外移：視窗是作業系統在拖，放手不干我們的事
    if (handedOff) return;
    // 單純點一下：自己叫 activate（因為 pointer capture 後 click 不一定落在內層 button）
    if (!started) {
      sessions.activate(state.key);
      return;
    }
    // 拖到別的獨立視窗上：放開才換（亮框在同一顆視窗裡，使用者看得到）
    if (hovered || intent) {
      const landing = hovered ?? (await confirmHover(event));
      if (landing && landing !== state.key) {
        await swapIntoWindow(state, null, landing);
        return;
      }
    }
    if (intent) {
      // 沒被 `handOff` 接手（例如剛好 detach 失敗，或正在開新視窗）：放開時再試一次
      await sessions.detachToWindow(state.key, { x: event.screenX, y: event.screenY }, { follow: true });
      return;
    }
    if (target === null) return;
    // 插入點在原本位置的前後都等於沒動
    if (target === state.from || target === state.from + 1) return;
    sessions.moveTab(state.from, target > state.from ? target - 1 : target);
  }

  /** 放掉指標捕獲（抓不到就算了，例如元素已經被換掉） */
  function releaseCapture(event?: PointerEvent, pointerId?: number): void {
    const id = pointerId ?? event?.pointerId;
    if (id === undefined) return;
    try {
      const element = event?.currentTarget as HTMLElement | null;
      element?.releasePointerCapture?.(id);
    } catch {
      /* ignore */
    }
  }

  function cancelDrag(event?: PointerEvent): void {
    releaseCapture(event, drag?.pointerId);
    drag = null;
    detachIntent = false;
    dropIndex = null;
    clearHover();
  }
</script>

<svelte:window
  onclick={closeMenu}
  onresize={closeMenu}
  onpointermove={onPointerMove}
  onpointerup={(event) => void onPointerUp(event)}
  onpointercancel={(event) => cancelDrag(event)}
  onkeydown={(event) => {
    if (event.key === "Escape") {
      closeMenu();
      cancelDrag();
    }
  }}
/>

{#if sessions.showsTabStrip}
  <div
    bind:this={strip}
    class="no-scrollbar relative flex shrink-0 items-center gap-1 overflow-x-auto border-b border-border bg-sidebar px-2 py-1 {drag?.started
      ? 'select-none'
      : ''}"
    role="tablist"
    aria-label="開啟中的會話"
  >
    <!-- 有人把獨立視窗對準這條窄帶：發光虛線停靠框（pointer-events-none，不會擋操作） -->
    {#if dockPreview}
      <div
        class="pointer-events-none absolute inset-0 z-10 flex items-center justify-end border-2 border-dashed border-emerald-400/90 bg-emerald-400/10 pr-2 shadow-[inset_0_0_16px_rgba(52,211,153,0.35),0_0_14px_rgba(52,211,153,0.55)]"
      >
        <span
          class="flex items-center gap-1.5 rounded bg-emerald-400/25 px-1.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-200"
        >
          <ArrowDownToLine class="size-3.5" />
          放開以合併回分頁
        </span>
      </div>
    {/if}
    {#each tabs as store, index (store.key)}
      <div
        class="group relative flex max-w-[16rem] shrink-0 items-center gap-1 rounded-md border px-1.5 py-0.5 text-xs transition-colors {store.key ===
        sessions.activeId
          ? 'border-border bg-accent text-foreground'
          : 'border-transparent text-muted-foreground hover:bg-accent/50'} {dropIndex === index ||
        dropIndex === index + 1
          ? 'ring-1 ring-ring'
          : ''} {drag?.started && drag.key === store.key ? 'opacity-40' : ''}"
        role="presentation"
        data-tab-index={index}
        data-dock-flash={sessions.justDockedKey === store.key ? "" : undefined}
        oncontextmenu={(event) => openMenu(event, store)}
        onauxclick={(event) => onAuxClick(event, store)}
        onpointerdown={(event) => onPointerDown(event, store, index)}
      >
        <span
          aria-hidden="true"
          class="pointer-events-none absolute inset-0 -z-10 rounded-md {sessions.justDockedKey === store.key
            ? 'animate-in fade-in zoom-in-95 bg-emerald-400/25 duration-700'
            : ''}"
        ></span>
        <button
          type="button"
          role="tab"
          aria-selected={store.key === sessions.activeId}
          class="flex min-w-0 items-center gap-1"
          title={[store.sessionTitle, store.workspace, store.sessionFile ?? "", store.running ? "" : "（休眠中，點一下接續）"]
            .filter(Boolean)
            .join("\n")}
          onclick={() => activate(store)}
        >
          <StatusDot status={sessionStatus(store)} size={7} />
          <span class="truncate">{labels.get(store.key) ?? store.key}</span>
        </button>
        <button
          type="button"
          data-tab-action
          class="shrink-0 rounded p-0.5 text-muted-foreground opacity-0 transition-opacity hover:bg-background hover:text-foreground group-hover:opacity-100"
          class:opacity-100={store.key === sessions.activeId}
          aria-label="關閉這個會話"
          title="關閉（會一起收掉這顆 pi 進程）"
          onclick={(event) => {
            event.stopPropagation();
            void sessions.close(store.key);
          }}
        >
          <X class="size-3" />
        </button>
      </div>
    {/each}

    <!-- ghost 分頁：這顆會話住在獨立視窗裡，主視窗只留一個入口 -->
    {#each ghosts as key (key)}
      <div
        class="flex max-w-[16rem] shrink-0 items-center gap-1 rounded-md border border-dashed border-border px-1.5 py-0.5 text-xs text-muted-foreground hover:bg-accent/50"
        role="presentation"
        data-ghost={key}
        oncontextmenu={(event) => openGhostMenu(event, key)}
      >
        <button
          type="button"
          class="flex min-w-0 items-center gap-1"
          title="在獨立視窗中（點一下切過去；按右鍵可以收回）"
          onclick={() => void sessions.focusDetached(key)}
        >
          <AppWindow class="size-3 shrink-0 text-sky-500" />
          <span class="truncate">{labels.get(key) ?? key}</span>
        </button>
      </div>
    {/each}
  </div>
{/if}

<!-- 拖曳中跟著游標的分頁浮動預覽：達到外移距離就加發光外框 -->
{#if drag?.started}
  <div
    class="pointer-events-none fixed z-50 flex items-center gap-1.5 rounded-md border px-2 py-1 text-xs backdrop-blur transition-all duration-150 {detachIntent
      ? 'border-sky-400/90 bg-popover/95 font-medium text-popover-foreground shadow-[0_0_0_1px_rgba(56,189,248,0.75),0_0_18px_rgba(56,189,248,0.6)]'
      : 'border-border bg-popover/80 text-popover-foreground/80 shadow-md'}"
    style="left: {drag.pointerX + 12}px; top: {drag.pointerY + 12}px;"
  >
    {#if detachIntent}
      <ArrowUpRight class="size-3.5 shrink-0 text-sky-400" />
      <span class="whitespace-nowrap">放開以在獨立視窗開啟</span>
      <span class="max-w-[10rem] truncate text-muted-foreground">{labels.get(drag.key) ?? drag.key}</span>
    {:else}
      <AppWindow class="size-3 shrink-0 text-muted-foreground" />
      <span class="max-w-[14rem] truncate">{labels.get(drag.key) ?? drag.key}</span>
    {/if}
  </div>
{/if}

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
    class="fixed z-50 w-44 rounded-md border border-border bg-popover p-1 text-xs text-popover-foreground shadow-md"
    style="left: {Math.min(menu.x, window.innerWidth - 190)}px; top: {Math.min(menu.y, window.innerHeight - 170)}px;"
    role="menu"
    tabindex="-1"
  >
    {#if menu.kind === "ghost"}
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
        onclick={() => {
          const key = menu?.key;
          closeMenu();
          if (key) void focusDetached(key);
        }}
      >
        <AppWindow class="size-3" />
        切換到獨立視窗
      </button>
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
        onclick={() => {
          const key = menu?.key;
          closeMenu();
          if (key) void dockSession(key);
        }}
      >
        <Minimize2 class="size-3" />
        收回主視窗
      </button>
    {:else}
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
        onclick={() => {
          const key = menu?.key;
          closeMenu();
          if (key) void sessions.detachToWindow(key);
        }}
      >
        <AppWindow class="size-3" />
        移至獨立視窗
      </button>
      <div class="my-1 h-px bg-border"></div>
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
        onclick={() => {
          const key = menu?.key;
          closeMenu();
          if (key) void sessions.close(key);
        }}
      >
        <X class="size-3" />
        關閉這個分頁
      </button>
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left hover:bg-accent hover:text-accent-foreground"
        onclick={() => {
          const key = menu?.key;
          closeMenu();
          if (key) void sessions.closeOthers(key);
        }}
      >
        關閉其他分頁
      </button>
      <div class="my-1 h-px bg-border"></div>
      <button
        type="button"
        class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left text-destructive hover:bg-accent"
        onclick={() => {
          closeMenu();
          void sessions.closeAll();
        }}
      >
        關閉全部分頁
      </button>
    {/if}
  </div>
{/if}
