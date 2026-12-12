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
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import X from "@lucide/svelte/icons/x";
  import { emit, listen } from "@tauri-apps/api/event";
  import { flip } from "svelte/animate";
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
    type DockPreviewPayload,
    type HandoffPreviewPayload,
  } from "$lib/windows.js";

  /** 垂直離開分頁列多遠才算「拉出去」（Chrome：水平左右只是排序） */
  const DETACH_THRESHOLD = 32;
  /** 移動超過這個距離才進入拖曳（低於 15px 都還算「點一下」，不然手抖就變拖曳） */
  const DRAG_THRESHOLD = 15;
  /** 拉回合併時，缺口佔位大概一個分頁寬 */
  const DOCK_SLOT_WIDTH = 108;
  /**
   * 越線到真的彈出新視窗之間的緩衝（ms）。
   *
   * 不能「一越線就彈」：使用者從分頁列拖向別的獨立視窗時，一定會先經過 32px 邊界，
   * 彈了就把手勢交給 OS，後面的「拖到別人身上」永遠命中不到。這段緩衝讓 hover 偵測先跑。
   */
  const DETACH_DELAY = 220;

  const tabs = $derived(sessions.openSessions);
  /** ghost 分頁：key 一定要用「現在在獨立視窗」那組，本地沒有 store 的（app 重開）也要畫得出來 */
  const ghosts = $derived(sessions.ghostIds);

  let menu = $state<{ key: string; x: number; y: number; kind: "tab" | "ghost" } | null>(null);
  let strip = $state<HTMLDivElement | null>(null);
  /** 拖曳中游標壓在哪顆獨立視窗上（命中就把那顆視窗頂部亮細線，放開換過去） */
  let hoverTarget = $state<string | null>(null);
  let probingHover = false;
  let detachTimer: ReturnType<typeof setTimeout> | null = null;
  let lastProbeAt = 0;
  /** 獨立視窗拉回來時，缺口要留在第幾個分頁前（Chrome 式插槽） */
  let dockSlotIndex = $state<number | null>(null);

  type DragState = {
    key: string;
    from: number;
    startX: number;
    startY: number;
    pointerX: number;
    pointerY: number;
    /** 被拖的分頁要水平位移多少才會對到游標（分頁列內排序用） */
    dx: number;
    started: boolean;
    pointerId: number;
    /** 已經越線外移（拖曳交給作業系統），後續 pointer 事件全部丟掉 */
    handedOff: boolean;
    /** 越線後正在問後端「這點有沒有別的獨立視窗」，問的過程中不要再問一次 */
    probing: boolean;
    /** 最後一次 pointermove 的螢幕座標（延遲開窗時用） */
    screenX: number;
    screenY: number;
  };
  let drag = $state<DragState | null>(null);
  /** 已經拖到「放手就開新視窗」的距離外 */
  let detachIntent = $state(false);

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
      const scale = payload.scale || 1;
      const hasCursor = Number.isFinite(payload.cursorX) && payload.cursorX >= 0;
      const viewportX = payload.cursorX / scale - window.screenX;
      if (!payload.inside || !sessions.detachedIds.includes(payload.sessionId)) {
        dockSlotIndex = null;
        // 放開那一刻 Rust 也會送 inside:false，但帶著最終游標位置：用它定案插入點
        if (payload.sessionId && hasCursor) {
          sessions.pendingDockIndex = insertionAt(viewportX) ?? tabs.length;
        }
        return;
      }
      const index = insertionAt(viewportX) ?? tabs.length;
      dockSlotIndex = index;
      sessions.pendingDockIndex = index;
    });
    return () => void off.then((unlisten) => unlisten());
  });

  /** 分頁標題只留前面幾個字（完整文字放 title 提示） */
  function clip(text: string, max = 12): string {
    const flat = text.replace(/\s+/g, " ").trim();
    return flat.length > max ? `${flat.slice(0, max)}…` : flat;
  }

  /**
   * 分頁標題＝會話標題前幾個字；還沒取名就用工作區資料夾名（跟獨立視窗標題一致），
   * 撞名（例如同工作區兩顆新會話）才補 #2 #3。
   */
  const labels = $derived.by(() => {
    const base = new Map<string, string>();
    for (const store of tabs) {
      const title = store.sessionTitle?.trim();
      const folder = store.workspace?.split(/[\\/]/).filter(Boolean).pop();
      base.set(store.key, title ? clip(title) : clip(folder ?? "新會話"));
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
      dx: 0,
      screenX: event.screenX,
      screenY: event.screenY,
      started: false,
      handedOff: false,
      probing: false,
    };
    detachIntent = false;

    cancelDetachTimer();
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
    const dx = Math.abs(event.clientX - state.startX);
    const dy = Math.abs(event.clientY - state.startY);
    if (!state.started) {
      if (dx < DRAG_THRESHOLD && dy < DRAG_THRESHOLD) return;
      state.started = true;
    }
    // Chrome 模型：**垂直**離開分頁列才算拉出去；水平左右只是排序
    const intent = dy > DETACH_THRESHOLD || outsideViewport(event);
    detachIntent = intent;
    if (intent) {

      state.dx = 0;
      // 拖曳中持續低頻問「這點有沒有別的獨立視窗」：命中就請那顆視窗亮細線
      probeHover(state, event);
      if (hoverTarget) cancelDetachTimer();
      else scheduleDetach(state);
      return;
    }
    cancelDetachTimer();
    // 分頁列內：被拖的分頁跟游標水平走，其他分頁即時讓位（Chrome 手感）
    followPointer(state, event);
  }

  function cancelDetachTimer(): void {
    if (detachTimer) {
      clearTimeout(detachTimer);
      detachTimer = null;
    }
  }

  /**
   * 越線後等一小段再彈新視窗（`DETACH_DELAY`）。
   *
   * 這段緩衝期游標若落在某顆獨立視窗上，就不彈了，改成在那顆視窗亮細線、等放開交換。
   * 也避免「拖到一半先彈一顆新視窗，結果又被旁邊的獨立視窗接走」的鬼打牆。
   */
  function scheduleDetach(state: DragState): void {
    if (state.handedOff || detachTimer) return;
    detachTimer = setTimeout(() => {
      detachTimer = null;
      if (state.handedOff || drag !== state) return;
      if (hoverTarget) return;
      void windowAt(state.screenX, state.screenY)
        .catch(() => null)
        .then((hit) => {
          if (hit && hit.sessionId !== state.key) {
            setHover(hit.sessionId, state.key);
            return;
          }
          return handOff(state, state.screenX, state.screenY);
        });
    }, DETACH_DELAY);
  }

  function setHover(target: string | null, dragged: string | null): void {
    if (target === hoverTarget) return;
    if (hoverTarget) publishHandoffPreview(hoverTarget, null);
    hoverTarget = target;
    if (target) publishHandoffPreview(target, dragged ?? "");
  }

  /**
   * 分頁列內排序：游標過中線就即時重排，被拖的分頁用 `translateX` 釘在游標下。
   *
   * `dx` 用 `offsetLeft`（不受 transform 影響）算「自然中心」，再讓它對到游標，
   * 這樣重排後不會累積漂移；其他分頁由 `animate:flip` 補位。
   */
  function followPointer(state: DragState, event: PointerEvent): void {
    const at = insertionAt(event.clientX);
    if (at !== null) {
      const to = at > state.from ? at - 1 : at;
      if (to !== state.from && to >= 0 && to < tabs.length) {
        sessions.moveTab(state.from, to);
        state.from = to;
      }
    }

    const element = tabElement(state.key);
    if (!element || !strip) return;
    const stripRect = strip.getBoundingClientRect();
    const naturalCenter =
      stripRect.left + element.offsetLeft - strip.scrollLeft + element.offsetWidth / 2;
    state.dx = event.clientX - naturalCenter;
  }

  function tabElement(key: string): HTMLElement | null {
    return strip?.querySelector<HTMLElement>(`[data-tab-key="${key}"]`) ?? null;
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
   * 拖到別人身上放開：兩邊互換（它過來、原本那顆回主視窗）。
   *
   * 只在 `pointerup` 呼叫（拖曳中就換掉太突然，使用者看不到提示）。
   */
  async function swapIntoWindow(
    state: DragState,
    event: PointerEvent | null,
    targetSession: string,
  ): Promise<void> {
    if (state.handedOff) return;
    state.handedOff = true;

    cancelDetachTimer();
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
  async function handOff(state: DragState, screenX: number, screenY: number): Promise<void> {
    if (state.handedOff) return;
    state.handedOff = true;

    cancelDetachTimer();
    clearHover();
    drag = null;
    detachIntent = false;
    const ok = await sessions.detachToWindow(state.key, { x: screenX, y: screenY }, { follow: true });
    if (!ok) toasts.show("這顆會話還不能外移（先讓它跑起來）", "error");
  }

  async function onPointerUp(event: PointerEvent): Promise<void> {
    const state = drag;
    if (!state) return;
    const intent = detachIntent;
    const started = state.started;
    const handedOff = state.handedOff;
    const hovered = hoverTarget;
    drag = null;
    detachIntent = false;

    cancelDetachTimer();
    clearHover();
    releaseCapture(event, state.pointerId);
    // 已經外移：視窗是作業系統在拖，放手不干我們的事
    if (handedOff) return;
    // 單純點一下：自己叫 activate（因為 pointer capture 後 click 不一定落在內層 button）
    if (!started) {
      sessions.activate(state.key);
      return;
    }
    // 拖到別的獨立視窗上：只在這裡真的換（拖曳中只亮細線）
    if (hovered || intent) {
      const landing = hovered ?? (await confirmHover(event));
      if (landing && landing !== state.key) {
        await swapIntoWindow(state, null, landing);
        return;
      }
    }
    if (intent) {
      // 緩衝期还没到就放開：直接開新視窗（不要讓手勢空轉）
      await sessions.detachToWindow(state.key, { x: event.screenX, y: event.screenY }, { follow: true });
      return;
    }
    // 分頁列內排序：拖曳中已經即時重排過了，放開不需要再動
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
    cancelDetachTimer();
    drag = null;
    detachIntent = false;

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
    <!-- 獨立視窗拉回來：在游標對應的位置留一個分頁寬的缺口（Chrome 式插槽） -->
    {#if dockSlotIndex === 0}
      <div
        class="pointer-events-none h-6 shrink-0 rounded-md border border-dashed border-emerald-400/90 bg-emerald-400/10 shadow-[0_0_10px_rgba(52,211,153,0.45)]"
        style:width="{DOCK_SLOT_WIDTH}px"
        data-dock-slot
      ></div>
    {/if}
    {#each tabs as store, index (store.key)}
      <div class="flex shrink-0 items-center gap-1" animate:flip={{ duration: drag?.key === store.key ? 0 : 140 }}>
        <div
          class="group relative flex max-w-[16rem] shrink-0 items-center gap-1 rounded-md border px-1.5 py-0.5 text-xs transition-colors {store.key ===
          sessions.activeId
            ? 'border-border bg-accent text-foreground'
            : 'border-transparent text-muted-foreground hover:bg-accent/50'} {drag?.started && drag.key === store.key
            ? 'z-10 cursor-grabbing opacity-90 shadow-lg'
            : ''}"
          role="presentation"
          data-tab-index={index}
          data-tab-key={store.key}
          data-dock-flash={sessions.justDockedKey === store.key ? "" : undefined}
          style:transform={drag?.started && drag.key === store.key && !detachIntent
            ? `translateX(${drag.dx}px)`
            : undefined}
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
        {#if dockSlotIndex === index + 1}
          <div
            class="pointer-events-none h-6 shrink-0 rounded-md border border-dashed border-emerald-400/90 bg-emerald-400/10 shadow-[0_0_10px_rgba(52,211,153,0.45)]"
            style:width="{DOCK_SLOT_WIDTH}px"
            data-dock-slot
          ></div>
        {/if}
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

<!-- 只在「要拉出去」時才跟隨游標显示提示；分頁列內排序不出現任何文字框（Chrome 行為） -->
{#if drag?.started && detachIntent}
  <div
    class="pointer-events-none fixed z-50 flex items-center gap-1.5 rounded-md border border-sky-400/90 bg-popover/95 px-2 py-1 text-xs font-medium text-popover-foreground shadow-[0_0_0_1px_rgba(56,189,248,0.75),0_0_18px_rgba(56,189,248,0.6)] backdrop-blur"
    style="left: {drag.pointerX + 12}px; top: {drag.pointerY + 12}px;"
    data-detach-hint
  >
    <ArrowUpRight class="size-3.5 shrink-0 text-sky-400" />
    <span class="whitespace-nowrap">放開以在獨立視窗開啟</span>
    <span class="max-w-[10rem] truncate text-muted-foreground">{labels.get(drag.key) ?? drag.key}</span>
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
