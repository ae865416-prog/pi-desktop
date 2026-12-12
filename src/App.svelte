<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, untrack } from "svelte";
  import CenterPane from "$lib/components/app/CenterPane.svelte";
  import LeftPane from "$lib/components/app/LeftPane.svelte";
  import RightPane from "$lib/components/app/RightPane.svelte";
  import Toaster from "$lib/components/app/Toaster.svelte";
  import CapabilityCenter from "$lib/components/app/CapabilityCenter.svelte";
  import RulePickerDialog from "$lib/components/app/RulePickerDialog.svelte";
  import * as Sheet from "$lib/components/ui/sheet/index.js";
  import { rpc } from "$lib/rpc.svelte.js";
  import { sessions } from "$lib/sessions.svelte.js";
  import { rightPane } from "$lib/rightPane.svelte.js";
  import { settings } from "$lib/settings.svelte.js";
  import { cleanWorkspacePath } from "$lib/utils.js";
  import { viewport } from "$lib/viewport.svelte.js";

  // 開程式就先抓模型清單（還沒綁工作區也能挑模型），有工作區就直接接續
  onMount(() => {
    // 視窗一變窄就把放不下的側欄收起來（斷點與還原邏輯都在 viewport.svelte.ts）
    const stopViewport = viewport.listen();

    /** Ctrl+\（或 Cmd+\）收合左欄，Ctrl+Shift+\ 收合右欄；有些鍵盤的 shift 會打成 `|` */
    const onKeydown = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      if (event.key !== "\\" && event.key !== "|") return;
      event.preventDefault();
      if (event.shiftKey) settings.toggleRightPane();
      else settings.toggleLeftPane();
    };
    window.addEventListener("keydown", onKeydown);

    // 右欄上次開著哪些分頁先長回來（內容非同步補；瀏覽器分頁只還原空殼）
    rightPane.restore();

    void rpc.loadModels();
    void (async () => {
      // 命令列 `--workspace`／`PI_DESKTOP_OPEN_DIR` 優先於上次記住的工作區
      const initial = await invoke<string | null>("initial_workspace")
        .then((value) => (value ? cleanWorkspacePath(value) : value))
        .catch(() => null);
      const cwd = initial ?? settings.workspace;
      if (initial && initial !== settings.workspace) settings.setWorkspace(initial);
      // 先問一次信任（Rust 讀 state.json 決定 spawn 要帶 `-a` 還是 `-na`）
      if (cwd) await rpc.loadTrust(cwd).catch(() => {});
      // 上次看的那顆分頁接回來（休眠分頁到這裡才真的 spawn，也只 spawn 這一顆）
      if (cwd && !rpc.running) {
        await sessions.reconcilePool().catch(() => {});
        await sessions.startActiveIn(cwd).catch(() => {});
        // 上次住在獨立視窗的分頁擺回原位（位置由後端 detached.json 決定）
        await sessions.restoreDetached().catch(() => {});
      }
      // 擺回來的分頁是休眠的、標題還是空的：用右欄那份清單把標題對帳回來
      // （不這麼做的話，分頁列只會顯示「工作區名 + #2 #3」，跟左欄對不上）
      await sessions.hydrateTitles().catch(() => {});
    })();

    return () => {
      stopViewport();
      window.removeEventListener("keydown", onKeydown);
    };
  });
  // 工作區一綁定就把右欄那些「還沒抓到內容」的分頁補回來（restore 比 pi 子進程綁 cwd 早）
  $effect(() => {
    const cwd = rpc.cwd;
    if (!cwd) return;
    untrack(() => void rightPane.fillMissing());
  });

  /**
   * `Shift` ＋右鍵不攔，交回 WebView 預設選單（要看原始選單／除錯時用）。
   * 在 window 的 capture 階段就 stopPropagation，bits-ui 的 trigger 收不到就自己不出手。
   * 放全域而不在各清單裡，是因為檔案列表現在到處都有右鍵選單（檔案總管／變更／Git／啟動頁）。
   */
  $effect(() => {
    const onCapture = (event: MouseEvent) => {
      if (event.shiftKey) event.stopPropagation();
    };
    window.addEventListener("contextmenu", onCapture, { capture: true });
    return () => window.removeEventListener("contextmenu", onCapture, { capture: true });
  });
</script>

<div class="flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
  <div class="flex min-h-0 flex-1">
    {#if viewport.overlayPanes}
      <!-- 窄視窗（< 820px）：兩側欄改成 Sheet 覆蓋層，不再擠壓中間對話區 -->
      <Sheet.Root bind:open={settings.leftPaneOpen}>
        <Sheet.Content
          side="left"
          showCloseButton={false}
          class="w-[min(88vw,340px)] gap-0 border-0 bg-sidebar p-0"
        >
          <Sheet.Title class="sr-only">工作區與會話</Sheet.Title>
          <LeftPane overlay />
        </Sheet.Content>
      </Sheet.Root>
      <Sheet.Root bind:open={settings.rightPaneOpen}>
        <Sheet.Content
          side="right"
          showCloseButton={false}
          class="w-[min(92vw,440px)] gap-0 border-0 bg-card p-0"
        >
          <Sheet.Title class="sr-only">狀態與預覽</Sheet.Title>
          <RightPane overlay />
        </Sheet.Content>
      </Sheet.Root>
    {:else if settings.leftPaneOpen}
      <LeftPane />
    {/if}
    <CenterPane />
    {#if !viewport.overlayPanes && settings.rightPaneOpen}
      <RightPane />
    {/if}
  </div>
  <!-- 全域 Toast（複製路徑這類一次性回饋），掛在最上層才不會被側欄裁掉 -->
  <Toaster />
  <!-- 新會話的「規則」選單：只有 rpcSession.start 問的時候才畫 -->
  <RulePickerDialog />
  <!-- 設定中心：左欄的 ⚙️／🧩 與輸入框的 ⚡ 都叫同一份，所以只掛這一次 -->
  <CapabilityCenter />
</div>
