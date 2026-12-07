<script lang="ts">
  import ArrowUpRight from "@lucide/svelte/icons/arrow-up-right";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FileText from "@lucide/svelte/icons/file-text";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import Globe from "@lucide/svelte/icons/globe";
  import Layers from "@lucide/svelte/icons/layers";
  import PanelRightClose from "@lucide/svelte/icons/panel-right-close";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Save from "@lucide/svelte/icons/save";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import SquarePlus from "@lucide/svelte/icons/square-plus";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import X from "@lucide/svelte/icons/x";
  import { invoke } from "@tauri-apps/api/core";
  import { mountEditor, mountMerge, mountViewer, type MountedEditor, type MountedViewer } from "$lib/codemirror.js";
  import GitPanel from "$lib/components/app/GitPanel.svelte";
  import ChangesPane from "$lib/components/app/ChangesPane.svelte";
  import FileExplorer from "$lib/components/app/FileExplorer.svelte";
  import PaneLauncher from "$lib/components/app/PaneLauncher.svelte";
  import UnifiedDiff from "$lib/components/app/UnifiedDiff.svelte";
  import {
    rightPane,
    SPLIT_DIFF_MIN_WIDTH,
    tabTitle,
    type PaneTab,
    type PreviewPage,
  } from "$lib/rightPane.svelte.js";
  import { MAX_RIGHT_PANE_WIDTH, MIN_RIGHT_PANE_WIDTH, settings, type RightPaneTab } from "$lib/settings.svelte.js";
  import { formatBytes } from "$lib/utils.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";

  /**
   * 右欄外殼（ADR-0006 → ADR-0010）：標題列現在是**分頁列**，
   * 原本那四顆標籤搬到空白分頁裡當啟動按鈕（見 PaneLauncher.svelte）。
   */

  /** 分頁種類的圖示（空白分頁自己不畫圖示，那顆 ＋ 就是了） */
  const TAB_ICONS: Record<RightPaneTab, typeof FileText> = {
    home: SquarePlus,
    file: FileText,
    diff: Pencil,
    browser: Globe,
    ops: Layers,
    git: GitBranch,
  };

  const active = $derived(rightPane.active);
  const kind = $derived<RightPaneTab>(rightPane.tab);

  /** CodeMirror 掛載點：內容一變就把舊實例收掉重掛 */
  let host = $state<HTMLElement | null>(null);
  /**
   * 右欄的編輯模式（ADR-0006 之後的「可存檔」擴充）。
   *
   * 狀態故意不進 store —— 草稿只在這個視窗裡有意義，而分頁一關就该丟掉：
   * - `drafts`：key = `分頁|路徑` → 編輯器裡還沒存回去的內容（切分頁回來還在）
   * - `editKeys`：哪些 key 現在是編輯模式（切回分頁不用再按一次編輯）
   */
  const drafts = new Map<string, string>();
  let editKeys = $state<Set<string>>(new Set());
  /** 現在這頁是不是編輯模式（給 UI 用，真來源是上面的 editKeys） */
  let editing = $state(false);
  let dirty = $state(false);
  let saving = $state(false);
  /** 目前掛著的編輯器實例（存檔、離開要先問有沒有髒都靠它） */
  let editor: MountedEditor | null = null;
  /** 內容區實測寬度（ResizeObserver）：右欄拖寬拖窄時決定 diff 用單欄或並排 */
  let contentWidth = $state(0);
  let contentBox = $state<HTMLElement | null>(null);
  /** 分頁列容器：切分頁時把選中那個捲進視野（分頁一多會超出可視寬） */
  let tabStrip = $state<HTMLElement | null>(null);
  $effect(() => {
    void rightPane.activeId;
    const el = tabStrip?.querySelector<HTMLElement>('[aria-selected="true"]');
    el?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  /** 切單欄／並排會重掛檢視器，記一下捲到哪才不會每次都跳回頂端 */
  let lastScroll = 0;
  let lastScrollKey = "";
  /** 單欄 diff 開著時即時記住捲到哪（換檔／切換模式回来用） */
  function onUnifiedScroll(top: number): void {
    lastScroll = top;
    lastScrollKey = scrollKey;
  }
  /** 分頁 id 也算進 key：兩個不同分頁看同一個檔也要各自的捲動位置 */
  const scrollKey = $derived(
    `${active?.id ?? ""}|${kind === "diff" ? (rightPane.diff?.path ?? "") : (rightPane.file?.path ?? "")}`,
  );
  /**
   * dev server 存活監看：本欄開著的本機網址每 2.5 秒探一次 TCP。
   *
   * 之前 dev server 中途掛掉，iframe 就永遠停在舊畫面（或白屏），使用者得自己想起來
   * 去按重新載入。現在掛掉就在上方出一條紅字條、等它回來自己把 iframe 重掛一次。
   * 探測走 `probe_local_url_async`（Rust 端 spawn_blocking），連不上時那 1.2 秒
   * 不會卡住 webview。
   */
  let devServerDown = $state(false);
  $effect(() => {
    const url = rightPane.remoteUrl;
    devServerDown = false;
    if (kind !== "browser" || !url) return;
    let live = true;
    const tick = async (): Promise<void> => {
      if (!live || document.visibilityState === "hidden") return;
      try {
        const report = await invoke<{ reachable: boolean }>("probe_local_url_async", { url });
        if (!live) return;
        if (!report.reachable) {
          devServerDown = true;
          return;
        }
        if (devServerDown) {
          devServerDown = false;
          // 回來就把 iframe 重掛一次：掛著的時候 HMR 的 websocket 早就斷了，不重載畫面不會自己醒
          rightPane.reloadPreview();
          toasts.show("dev server 回來了，已自動重新載入");
        }
      } catch {
        // 探測自己失敗（網址解析不到之類）不當成「掛了」，下一輪再看
      }
    };
    const timer = setInterval(() => void tick(), 2500);
    return () => {
      live = false;
      clearInterval(timer);
    };
  });

  /** 上次這個檔案捲到哪；沒有就走「跳到第一個變更行」 */
  function resumeScroll(): number {
    return lastScrollKey === scrollKey ? lastScroll : 0;
  }

  $effect(() => {
    const el = contentBox;
    if (!el) return;
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width ?? 0;
      if (width > 0) contentWidth = width;
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  /** 目前要用哪種 diff：使用者按過就聽他的，否則看欄寬 */
  const diffSplit = $derived(
    rightPane.diffMode === "auto"
      ? contentWidth >= SPLIT_DIFF_MIN_WIDTH
      : rightPane.diffMode === "split",
  );
  const diffModeLabel = $derived(
    rightPane.diffMode === "auto" ? "自動" : rightPane.diffMode === "split" ? "並排" : "單欄",
  );

  /** 窄視窗（< 820px）時外層是 Sheet 抽屜：自己不佔版面寬度，也不畫分隔線 */
  let { overlay = false }: { overlay?: boolean } = $props();

  /** patch 解析不出來時退回純文字，不要硬塞進 MergeView */
  const plainPatch = $derived(
    kind === "diff" && rightPane.diff && !rightPane.diff.sides.parsed ? rightPane.diff.patch : null,
  );

  /**
   * 預覽頁要跑在 `srcdoc` 裡，文件 URL 變成 `about:srcdoc`（Tauri 當遠端 origin，
   * IPC 一律被 ACL 擋掉）；相對資源靠 `<base href>` 指回 `pi-file://` 子資源協定，
   * CSP 再把對外網路切掉。細節見 `src-tauri/src/preview.rs` 開頭。
   */
  function buildSrcdoc(page: PreviewPage): string {
    const { origin, baseUrl, text } = page;
    const csp = [
      "default-src 'none'",
      `img-src ${origin} data: blob:`,
      `style-src 'unsafe-inline' ${origin}`,
      `font-src ${origin} data:`,
      `media-src ${origin} data: blob:`,
      `script-src 'unsafe-inline' ${origin}`,
      "connect-src 'none'",
      "frame-src 'none'",
      "form-action 'none'",
      `base-uri ${origin}`,
    ].join("; ");
    const head =
      `<meta charset="utf-8">` +
      `<meta http-equiv="Content-Security-Policy" content="${csp}">` +
      `<base href="${baseUrl}">`;

    if (/<head[^>]*>/i.test(text)) return text.replace(/<head[^>]*>/i, (match) => `${match}${head}`);
    if (/<html[^>]*>/i.test(text)) {
      return text.replace(/<html[^>]*>/i, (match) => `${match}<head>${head}</head>`);
    }
    return `<!doctype html><html><head>${head}</head><body>${text}</body></html>`;
  }

  const srcdoc = $derived(rightPane.preview ? buildSrcdoc(rightPane.preview) : null);

  /** 單欄 diff 走自己的 HTML 渲染（要雙欄行號），不用 CodeMirror */
  const unifiedRows = $derived(
    kind === "diff" && rightPane.diff && rightPane.diff.sides.parsed && !diffSplit
      ? rightPane.diff.sides.rows
      : null,
  );

  $effect(() => {
    const element = host;
    const current = kind;
    const file = rightPane.file;
    const diff = rightPane.diff;
    const id = active?.id ?? "";
    // 編輯模式：不讀 draft 本身（它不是 $state），但要在切模式時重掛
    const editThis = wantEdit;
    // 單欄 diff 由 <UnifiedDiff> 自己管，這裡不碰
    const htmlUnified = unifiedRows !== null;
    if (!element || htmlUnified) return;

    let alive = true;
    let viewer: MountedViewer | null = null;
    element.replaceChildren();

    // 同一個檔案切換單欄／並排時接續捲動位置；換檔案就從頭（或跳到第一個變更）
    const key = `${id}|${current === "diff" ? (diff?.path ?? "") : (file?.path ?? "")}`;
    const resumeAt = lastScrollKey === key ? lastScroll : 0;

    const mount = async () => {
      if (current === "diff" && diff && diff.sides.parsed) {
        editor = null;
        editing = false;
        dirty = false;
        viewer = await mountMerge(
          element,
          diff.path,
          diff.sides.oldText,
          diff.sides.newText,
          resumeAt > 0 ? undefined : (diff.sides.firstChangedLine ?? undefined),
        );
      } else if (current === "file" && file && editThis) {
        // 有草稿就接著打，不然從磁碟上那份開始
        const draft = drafts.get(key);
        const mounted = await mountEditor(
          element,
          file.path,
          draft ?? file.text,
          (next) => {
            dirty = next;
          },
          () => void saveFile(),
        );
        editor = mounted;
        viewer = mounted;
        editing = true;
        dirty = mounted.isDirty();
      } else if (current === "file" && file) {
        editor = null;
        editing = false;
        dirty = false;
        viewer = await mountViewer(element, file.path, file.text);
      }
      if (!alive) {
        viewer?.destroy();
        viewer = null;
        return;
      }
      if (resumeAt > 0) viewer?.setScrollTop(resumeAt);
    };
    void mount();

    return () => {
      alive = false;
      lastScroll = viewer?.getScrollTop() ?? 0;
      lastScrollKey = key;
      // 沒存的內容留在 drafts，切分頁回來還在
      if (editor?.isDirty()) drafts.set(key, editor.getText());
      editor = null;
      dirty = false;
      viewer?.destroy();
      element.replaceChildren();
    };
  });

  /** 拖左邊界調寬（px，240–520；拖過就固定，沒拖過跟 clamp 流體縮放） */
  function startResize(event: PointerEvent): void {
    event.preventDefault();
    const target = event.currentTarget as HTMLElement;
    target.setPointerCapture(event.pointerId);
    // 拖的瞬間先把流體寬度換成實際 px，不然游標還沒動版面就先跳一下
    settings.setRightPaneWidth((target.parentElement?.getBoundingClientRect().width ?? 0) || window.innerWidth - event.clientX);

    const move = (e: PointerEvent) => settings.setRightPaneWidth(window.innerWidth - e.clientX);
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

  function submitAddress(event: SubmitEvent): void {
    event.preventDefault();
    void rightPane.openAddress();
  }

  /** 檔案總管點一列：換掉這個分頁的內容（不多開分頁） */
  function openInThisTab(path: string): void {
    void rightPane.openFileInTab(rightPane.active?.id ?? "", path);
  }

  /** `file` 分頁右邊有東西可看（沒有就是純清單：目錄樹佔滿整個寬度） */
  const fileOpen = $derived(kind === "file" && !!rightPane.file);

  /** 編輯模式的 key（分頁 + 路徑）：同一頁換檔就是另一份草稿 */
  const editKey = $derived(`${active?.id ?? ""}|${rightPane.file?.path ?? ""}`);
  /**
   * 什麼可以編輯：工作區裡、沒有被 2 MB 切過的一般檔案。
   * 外部檔不給改 —— 那那些是 agent 這輪讀到的依賴原始碼，改了它下次裝回來就被盖掉。
   */
  const canEdit = $derived(
    kind === "file" && !!rightPane.file && !rightPane.file.external && !rightPane.file.truncated,
  );
  const wantEdit = $derived(canEdit && editKeys.has(editKey));

  /** 把編輯器裡的內容寫回去（Ctrl+S、存檔鈕、連點也只跑一個） */
  async function saveFile(): Promise<void> {
    const current = editor;
    const file = rightPane.file;
    if (!current || !file || saving) return;
    const workspace = rpc.cwd ?? settings.workspace;
    if (!workspace) return;
    saving = true;
    try {
      const text = current.getText();
      await invoke("write_workspace_file", { workspace, path: file.path, text });
      current.markSaved();
      drafts.delete(editKey);
      dirty = false;
      rightPane.markFileSaved(file.path, text);
      toasts.show(`已儲存 ${file.path}`);
    } catch (reason) {
      toasts.show(reason instanceof Error ? reason.message : String(reason), "error");
    } finally {
      saving = false;
    }
  }

  /** 編輯／檢視切換；帶著未存的修改要關編輯模式先問一下 */
  function toggleEdit(): void {
    const key = editKey;
    const next = new Set(editKeys);
    if (next.has(key)) {
      if (dirty && !window.confirm("這個檔還有沒存的修改，切回檢視就丟掉了。確定？")) return;
      next.delete(key);
      drafts.delete(key);
    } else {
      next.add(key);
    }
    editKeys = next;
  }

  /** 視窗層級的 Ctrl/Cmd+S：焦點不在編輯器裡（例如剛點完目錄樹）也能存 */
  function onWindowKeydown(event: KeyboardEvent): void {
    if (event.key.toLowerCase() !== "s" || !(event.ctrlKey || event.metaKey)) return;
    if (!wantEdit || !dirty || saving) return;
    event.preventDefault();
    void saveFile();
  }

  function closeTab(event: MouseEvent, tab: PaneTab): void {
    event.stopPropagation();
    rightPane.closeTab(tab.id);
  }

  const infoTitle = $derived.by(() => {
    if (kind === "diff") return rightPane.diff?.path ?? "";
    if (kind === "browser") return rightPane.preview?.path ?? "";
    if (kind === "file") return rightPane.file?.path ?? "";
    return "";
  });

  /** 空白分頁／變更分頁／Git 分頁自己有一整塊內容，不吃外層的資訊列 */
  const showInfoRow = $derived((kind === "file" || kind === "diff") && (!!infoTitle || kind === "diff"));
</script>

<!-- 右欄：分頁列 ＋ 文件／diff／瀏覽器／變更／Git（ADR-0010、ADR-0012） -->
<svelte:window onkeydown={onWindowKeydown} />

<aside
  class="relative flex min-h-0 min-w-0 flex-col bg-card text-card-foreground {overlay
    ? 'h-full w-full border-0'
    : 'shrink-0 border-l border-border'}"
  style:width={overlay ? undefined : settings.rightPaneCssWidth}
>
  {#if !overlay}
  <!-- 左邊界：可拖寬（280–640px，雙擊回到流體寬度） -->
  <div
    class="absolute inset-y-0 left-0 z-10 w-1 cursor-col-resize transition-colors hover:bg-primary/40 active:bg-primary/60"
    role="separator"
    aria-orientation="vertical"
    aria-valuemin={MIN_RIGHT_PANE_WIDTH}
    aria-valuemax={MAX_RIGHT_PANE_WIDTH}
    aria-valuenow={settings.rightPaneWidth ?? undefined}
    title="拖曳調整寬度（雙擊回到自動）"
    tabindex="-1"
    onpointerdown={startResize}
    ondblclick={() => settings.resetPaneWidth("right")}
  ></div>
  {/if}

  <!-- 分頁列：像瀏覽器一樣，一個分頁一種內容，隨時可以關 -->
  <div class="flex h-11 shrink-0 items-center gap-1 border-b border-border px-1.5 text-xs">
    <div bind:this={tabStrip} class="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto" role="tablist">
      {#each rightPane.tabs as tab (tab.id)}
        {@const Icon = TAB_ICONS[tab.kind]}
        {@const isActive = tab.id === rightPane.activeId}
        <div
          class="group flex h-7 max-w-36 min-w-0 shrink-0 items-center gap-0.5 rounded-md pr-0.5 pl-1.5 transition-colors {isActive
            ? 'bg-muted text-foreground'
            : 'text-muted-foreground hover:bg-muted/60 hover:text-foreground'}"
          role="presentation"
          oncontextmenu={(event) => {
            event.preventDefault();
            rightPane.closeOthers(tab.id);
          }}
        >
          <button
            type="button"
            class="flex min-w-0 items-center gap-1 outline-none"
            role="tab"
            aria-selected={isActive}
            title={tab.kind === "home" ? "空白分頁（把其他分頁關掉可以右鍵）" : `${tabTitle(tab)}（右鍵只留這個）`}
            onclick={() => rightPane.activate(tab.id)}
          >
            <Icon class="size-3 shrink-0 opacity-70" />
            <span class="truncate text-[11px]">{tab.kind === "diff" ? "± " : ""}{tabTitle(tab)}</span>
            {#if tab.kind === "diff" && tab.diff?.sides.parsed}
              <span class="shrink-0 text-[10px] text-diff-add">+{tab.diff.sides.added}</span>
              <span class="shrink-0 text-[10px] text-diff-del">−{tab.diff.sides.removed}</span>
            {/if}
          </button>
          <button
            type="button"
            class="shrink-0 rounded p-0.5 opacity-0 transition-opacity group-hover:opacity-100 hover:bg-background/70 hover:text-foreground"
            title="關閉這個分頁"
            onclick={(event) => closeTab(event, tab)}
          >
            <X class="size-3" />
          </button>
        </div>
      {/each}
    </div>
    <!-- ＋ 釘在捲動區外面：分頁一多、列被捲走也還按得到 -->
    <button
      type="button"
      class="shrink-0 rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      title="開新分頁"
      onclick={() => rightPane.openHome()}
    >
      <SquarePlus class="size-3.5" />
    </button>
    <button
      type="button"
      class="shrink-0 rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-40"
      title="重開剛剛關掉的分頁"
      disabled={!rightPane.canReopen}
      onclick={() => rightPane.reopenLast()}
    >
      <Undo2 class="size-3.5" />
    </button>
    <button
      type="button"
      class="shrink-0 rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-40"
      title="關掉所有分頁（留一個空白分頁）"
      disabled={rightPane.tabs.length <= 1}
      onclick={() => rightPane.closeAll()}
    >
      <CircleX class="size-3.5" />
    </button>

    {#if kind === "diff" && rightPane.active?.path}
      <!-- diff 分頁裡直接跳去看檔案本身（以前只能看到排排的 patch） -->
      <button
        type="button"
        class="shrink-0 rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
        title="開啟這個檔案"
        onclick={() => {
          const path = rightPane.active?.path;
          if (path) void rightPane.openFile(path);
        }}
      >
        <FileText class="size-3.5" />
      </button>
    {/if}
    {#if kind === "file"}
      <button
        type="button"
        class="shrink-0 rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-40"
        title="重新載入檔案"
        onclick={() => void rightPane.reload()}
        disabled={!rightPane.file}
      >
        <RefreshCw class="size-3.5" />
      </button>
    {/if}
    <button
      type="button"
      class="shrink-0 rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
      title="收起側欄"
      onclick={() => rightPane.close()}
    >
      <PanelRightClose class="size-3.5" />
    </button>
  </div>

  {#if kind === "browser"}
    <form
      class="flex h-10 shrink-0 items-center gap-0.5 border-b border-border px-1.5"
      onsubmit={submitAddress}
    >
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="上一頁"
        disabled={!rightPane.canGoBack}
        onclick={() => rightPane.back()}
      >
        <ChevronLeft class="size-3.5" />
      </button>
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="下一頁"
        disabled={!rightPane.canGoForward}
        onclick={() => rightPane.forward()}
      >
        <ChevronRight class="size-3.5" />
      </button>
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="重新載入"
        disabled={!rightPane.preview && !rightPane.remoteUrl}
        onclick={() => rightPane.reloadPreview()}
      >
        <RotateCw class="size-3.5" />
      </button>
      <input
        bind:value={rightPane.addressBar}
        class="min-w-0 flex-1 rounded-md border border-input bg-background px-2 py-1 font-mono text-xs outline-none placeholder:text-muted-foreground focus-visible:border-ring"
        placeholder="http://localhost:1420 或工作區檔案路徑"
        spellcheck="false"
        autocomplete="off"
      />
      <button
        type="submit"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
        title="在本欄開啟（本機網址）或開檔案"
      >
        <ArrowUpRight class="size-3.5" />
      </button>
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="用系統瀏覽器開啟"
        disabled={!rightPane.remoteUrl}
        onclick={() => void rightPane.openInSystemBrowser()}
      >
        <ExternalLink class="size-3.5" />
      </button>
      <button
        type="button"
        class="rounded p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-30"
        title="清空這個分頁（釋放記憶體，分頁還留著）"
        disabled={!rightPane.preview && !rightPane.remoteUrl && !rightPane.previewError}
        onclick={() => rightPane.closePreview()}
      >
        <X class="size-3.5" />
      </button>
    </form>
  {/if}

  {#if showInfoRow && infoTitle}
    <div class="flex shrink-0 items-center gap-2 border-b border-border px-3 py-1.5 text-xs">
      <span class="truncate font-mono" title={infoTitle}>{infoTitle}</span>
      {#if kind === "file" && rightPane.file?.external}
        <span
          class="shrink-0 rounded border border-border px-1 text-[10px] leading-4 text-muted-foreground"
          title="工作區外的檔案（本輪操作紀錄裡碰過的），只能唯讀檢視"
        >
          外部
        </span>
      {/if}
      {#if kind === "file" && rightPane.file}
        <div class="ml-auto flex shrink-0 items-center gap-1.5">
          {#if canEdit}
            <button
              type="button"
              class="flex items-center gap-0.5 rounded px-1 py-0.5 text-[10px] transition-colors {editing
                ? 'bg-muted text-foreground'
                : 'text-muted-foreground hover:bg-muted hover:text-foreground'}"
              aria-pressed={editing}
              title={editing ? "切回唯讀檢視（有未存的修改會先問）" : "直接改這個檔（Ctrl+S 儲存）"}
              onclick={toggleEdit}
            >
              <Pencil class="size-2.5" />
              {editing ? "編輯中" : "編輯"}
            </button>
          {/if}
          {#if wantEdit && dirty}
            <span class="size-1.5 rounded-full bg-amber-500" title="有還沒存回去的修改"></span>
            <button
              type="button"
              class="flex items-center gap-0.5 rounded bg-primary px-1 py-0.5 text-[10px] text-primary-foreground transition-opacity disabled:opacity-50"
              title="寫回磁碟（Ctrl+S）"
              disabled={saving}
              onclick={() => void saveFile()}
            >
              <Save class="size-2.5" />
              {saving ? "存檔中" : "儲存"}
            </button>
          {/if}
          <span class="text-muted-foreground">
            {rightPane.file.lines} 行 · {formatBytes(rightPane.file.size)}
          </span>
        </div>
      {:else if kind === "diff" && rightPane.diff}
        <div class="ml-auto flex shrink-0 items-center gap-2">
          {#if rightPane.diff.origin === "commit"}
            <span class="shrink-0 rounded border border-border px-1 text-[10px] text-muted-foreground">
              commit {rightPane.diff.commit?.slice(0, 7) ?? ""}
            </span>
          {/if}
          <span class="text-muted-foreground">{rightPane.diff.sides.hunks} 段變更</span>
          {#if rightPane.diff.sides.parsed}
            <!-- 右欄拖窄到看不完兩欄時就切單欄；再按一下選中那顆回到「自動」 -->
            <div
              class="flex items-center rounded bg-muted p-0.5 text-[10px]"
              title="目前：{diffModeLabel}（欄寬 {Math.round(contentWidth)}px；小於 {SPLIT_DIFF_MIN_WIDTH}px 自動用單欄）"
            >
              <button
                type="button"
                class="rounded px-1.5 py-0.5 transition-colors {!diffSplit
                  ? 'bg-background text-foreground shadow-sm'
                  : 'text-muted-foreground hover:text-foreground'}"
                aria-pressed={!diffSplit}
                title="單欄：增刪行上下交錯（再按一下回到自動）"
                onclick={() => rightPane.setDiffMode("unified")}
              >
                單欄
              </button>
              <button
                type="button"
                class="rounded px-1.5 py-0.5 transition-colors {diffSplit
                  ? 'bg-background text-foreground shadow-sm'
                  : 'text-muted-foreground hover:text-foreground'}"
                aria-pressed={diffSplit}
                title="並排：左舊右新（再按一下回到自動）"
                onclick={() => rightPane.setDiffMode("split")}
              >
                並排
              </button>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  {/if}

  {#if kind === "browser" && devServerDown}
    <div
      class="flex shrink-0 flex-wrap items-center gap-x-2 gap-y-1 border-b border-destructive/40 bg-destructive/5 px-3 py-1.5 text-xs text-destructive"
    >
      <span class="min-w-0 truncate">dev server 連不上（{rightPane.remoteUrl}）—— 它回來就自動重新載入</span>
      <button
        type="button"
        class="ml-auto shrink-0 rounded border border-destructive/40 px-1.5 py-0.5 transition-colors hover:bg-destructive/10"
        title="現在再探一次"
        onclick={() => void rightPane.openRemote(rightPane.remoteUrl ?? "", { record: false })}
      >
        馬上重試
      </button>
    </div>
  {/if}

  {#if kind === "browser" && (rightPane.addressNote || rightPane.previewError)}
    <div
      class="shrink-0 border-b px-3 py-1.5 text-xs {rightPane.previewError
        ? 'border-destructive/40 text-destructive'
        : 'border-border text-muted-foreground'}"
    >
      {rightPane.previewError ?? rightPane.addressNote}
    </div>
  {/if}

  {#if rightPane.error && kind !== "browser"}
    <div class="border-b border-destructive/40 px-3 py-2 text-xs text-destructive">
      {rightPane.error}
    </div>
  {/if}

  {#if rightPane.loading && kind === "file"}
    <div class="px-3 py-2 text-xs text-muted-foreground">載入中…</div>
  {/if}

  {#if kind === "file" && rightPane.file?.truncated}
    <div class="border-b border-border px-3 py-2 text-xs text-muted-foreground">
      檔案超過 2 MB，只顯示前面 2 MB。
    </div>
  {:else if plainPatch}
    <div class="border-b border-border px-3 py-2 text-xs text-muted-foreground">
      這段 patch 解析不出 hunk，直接原文顯示。
    </div>
  {:else if kind === "diff" && rightPane.diff}
    <div class="border-b border-border px-3 py-2 text-xs text-muted-foreground">
      只顯示變更區段（含 context），{diffSplit ? "左舊右新" : "上下交錯"}。
      {#if !diffSplit}長行會自動換行 不用左右拖。{/if}
    </div>
  {:else if kind === "browser" && rightPane.preview}
    <div class="border-b border-border px-3 py-1.5 text-xs text-muted-foreground">
      {rightPane.preview.path} · {formatBytes(rightPane.preview.size)}
      {#if rightPane.preview.truncated}（已截斷）{/if}
    </div>
  {/if}

  <div class="flex min-h-0 min-w-0 flex-1">
    {#if kind === "file" && !rightPane.file?.external}
      <!-- 工作區檔案總管：左邊目錄樹（沒在預覽時佔滿）、右邊檢視器（可切編輯） -->
      <!-- 外部檔案沒有目錄樹可畫（它不在工作區裡），直接整塊給檢視器 -->
      <FileExplorer path={rightPane.active?.path ?? ""} compact={fileOpen} onopen={openInThisTab} />
    {/if}
    {#if kind !== "file" || fileOpen}
      <div bind:this={contentBox} class="relative flex min-h-0 min-w-0 flex-1 overflow-hidden">
    {#if kind === "home"}
      <PaneLauncher />
    {:else if kind === "ops"}
      <ChangesPane />
    {:else if kind === "git"}
      <GitPanel />
    {:else if kind === "browser"}
      {#if rightPane.previewLoading}
        <div class="p-3 text-xs text-muted-foreground">載入中…</div>
      {:else if rightPane.remoteUrl}
        {#key rightPane.previewNonce}
          <!-- dev server：真 http origin，sandbox 留 allow-same-origin 否則 HMR／storage 全炸；
               子框架拿不到 __TAURI_INTERNALS__（init script 是 main-frame-only），IPC 不可能 -->
          <iframe
            title={rightPane.remoteUrl}
            class="absolute inset-0 size-full border-0 bg-white"
            sandbox="allow-scripts allow-same-origin allow-forms allow-modals allow-popups"
            src={rightPane.remoteUrl}
          ></iframe>
        {/key}
      {:else if srcdoc}
        {#key rightPane.previewNonce}
          <iframe
            title={rightPane.preview?.path ?? "預覽"}
            class="absolute inset-0 size-full border-0 bg-white"
            sandbox="allow-scripts allow-forms allow-modals"
            srcdoc={srcdoc}
          ></iframe>
        {/key}
      {:else}
        <div class="flex h-full items-center justify-center p-6 text-center text-xs leading-relaxed text-muted-foreground">
          網址列輸入本機網址（例如 http://localhost:1420）看 dev server；
          <br />
          或從左邊工具卡點 agent 產出的 .html 直接看。
        </div>
      {/if}
    {:else if kind === "diff" && !rightPane.diff}
      <div class="p-3 text-xs leading-relaxed text-muted-foreground">
        這是空的 diff 分頁。從左邊訊息裡的工具卡按 diff、或「變更」「Git」分頁點一筆檔案，
        就會把變更塞進這個分頁。
      </div>
    {:else if plainPatch}
      <pre
        class="selectable absolute inset-0 overflow-auto p-3 font-mono text-xs whitespace-pre-wrap text-muted-foreground">{plainPatch}</pre>
    {:else if (kind === "file" && rightPane.file) || (kind === "diff" && rightPane.diff)}
      {#if unifiedRows}
        <!-- 單欄：雙欄行號（舊│新），長行自己折行對齊 -->
        <div class="absolute inset-0 flex min-h-0 min-w-0 flex-col">
          {#if rightPane.diff?.note}
            <div
              class="shrink-0 border-b border-border bg-muted/40 px-2 py-1 text-[10px] leading-snug text-muted-foreground"
            >
              {rightPane.diff.note}
            </div>
          {/if}
          <div class="relative min-h-0 flex-1">
            <UnifiedDiff
              rows={unifiedRows}
              initialScrollTop={resumeScroll()}
              focusLine={rightPane.diff?.sides.firstChangedLine ?? null}
              onscroll={onUnifiedScroll}
            />
          </div>
        </div>
      {:else}
        <div class="absolute inset-0 min-h-0 min-w-0" bind:this={host}></div>
      {/if}
    {:else}
      <div class="p-3 text-xs text-muted-foreground">沒有內容</div>
    {/if}
      </div>
    {/if}
  </div>
</aside>
