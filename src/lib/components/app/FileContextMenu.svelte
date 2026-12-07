<script lang="ts">
  import Clipboard from "@lucide/svelte/icons/clipboard";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Paperclip from "@lucide/svelte/icons/paperclip";
  import type { Snippet } from "svelte";
  import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
  import * as ContextMenu from "$lib/components/ui/context-menu/index.js";
  import { composer } from "$lib/composer.svelte.js";
  import { externals } from "$lib/externals.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import {
    absoluteInWorkspace,
    externalAbsolute,
    isMac,
    nativePath,
    relativeInWorkspace,
  } from "$lib/workspacePath.js";

  /**
   * 全 App 共用的「檔案右鍵選單」：五個動作都在這裡，外部只要包住一列就有效。
   *
   * ```svelte
   * <FileContextMenu path={entry.path}>
   *   <button>…</button>
   * </FileContextMenu>
   * ```
   *
   * 兩個容易踩的地方：
   * - bits-ui 的 callback 是**小駝峰** `onSelect`，寫成 `onselect` 不報錯也不會執行。
   * - `ContextMenu.Trigger` 會多包一層帶 `pointer-events:auto` 的 div，子元素要 `block`
   *   才不會被壓成行內寬度（版面破損）。
   *
   * `Shift` ＋右鍵故意不攔，交回 WebView 預設選單（除錯用）；攔截寫在 `App.svelte`
   * 的 window capture，這裡不用管。
   */

  let { path, children }: { path: string; children: Snippet } = $props();

  /** 檔案總管的說法看平台：macOS 叫 Finder */
  const revealLabel = isMac() ? "在 Finder 中顯示" : "在檔案總管中顯示";

  function messageOf(reason: unknown): string {
    return reason instanceof Error ? reason.message : String(reason);
  }

  /**
   * 這個列項的實際絕對路徑。
   *
   * 工作區內的走 `absoluteInWorkspace()` 驗前綴；工作區外（「最近的檔案」裡 agent
   * 讀過的依賴原始碼）查 Rust 的登記表 —— 只有本輪操作紀錄裡碰過、而且真的還存在
   * 的檔才會有值，其餘回 null，下面每個動作自己給提示。
   */
  function targetPath(): string | null {
    return absoluteInWorkspace(path) ?? externals.resolve(path);
  }

  /**
   * 外部檔案的實際絕對路徑。
   *
   * 登記是 async 的（`PaneLauncher` 掛載時整批 `void externals.sync(...)`，不等待），
   * 右鍵可能搶在回包之前 → `resolve()` 落空就自己補登記一次；補完還是沒有才回 null。
   */
  async function resolveExternal(): Promise<string | null> {
    const hit = externals.resolve(path);
    if (hit) return hit;
    if (!externalAbsolute(path)) return null;
    await externals.sync([path]);
    return externals.resolve(path);
  }

  /** 工作區內驗前綴，工作區外補登記完再問一次 */
  async function absoluteTarget(): Promise<string | null> {
    return absoluteInWorkspace(path) ?? (await resolveExternal());
  }

  /** ① 引用到對話框（直接走「📎 附加」那條 `composer.attach`，格式完全一致） */
  function quoteFile(): void {
    composer.attach([nativePath(targetPath() ?? path)]);
  }

  /** ② 在檔案總管／Finder 顯示（工作區前綴先驗一次才叫系統開） */
  async function revealFile(): Promise<void> {
    const absolute = await absoluteTarget();
    if (!absolute) {
      toasts.show(`這個檔不在工作區裡、也不是本輪看過的外部檔：${path}`, "error");
      return;
    }
    try {
      await revealItemInDir(nativePath(absolute));
    } catch (reason) {
      toasts.show(`開不了檔案總管：${messageOf(reason)}`, "error");
    }
  }

  /** ③ 用預設應用程式開啟（外部檔一樣只認登記過的路徑） */
  async function openWithDefaultApp(): Promise<void> {
    const absolute = await absoluteTarget();
    if (!absolute) {
      toasts.show(`這個檔不在工作區裡、也不是本輪看過的外部檔：${path}`, "error");
      return;
    }
    try {
      await openPath(nativePath(absolute));
    } catch (reason) {
      toasts.show(`打不開這個檔：${messageOf(reason)}`, "error");
    }
  }

  /** 剪貼簿：優先用 async API，被 webview 擋就退回 execCommand */
  async function copyText(text: string): Promise<boolean> {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      try {
        const area = document.createElement("textarea");
        area.value = text;
        area.style.position = "fixed";
        area.style.opacity = "0";
        document.body.appendChild(area);
        area.select();
        const ok = document.execCommand("copy");
        area.remove();
        return ok;
      } catch {
        return false;
      }
    }
  }

  /** ④⑤ 複製相對／完整路徑（兩個都給 Toast） */
  async function copyFilePath(kind: "relative" | "absolute"): Promise<void> {
    const text =
      kind === "absolute" ? (targetPath() ?? path) : relativeInWorkspace(path);
    const ok = await copyText(text);
    toasts.show(
      ok ? `已複製${kind === "absolute" ? "完整" : "相對"}路徑：${text}` : "複製失敗，剪貼簿被擋住了",
      ok ? "info" : "error",
    );
  }
</script>

<ContextMenu.Root>
  <ContextMenu.Trigger class="block">
    {@render children()}
  </ContextMenu.Trigger>
  <ContextMenu.Content class="min-w-44">
    <ContextMenu.Item onSelect={() => quoteFile()} title="把 @路徑 插進對話輸入框（跟 📎 附加一樣）">
      <Paperclip />
      引用到對話框
    </ContextMenu.Item>
    <ContextMenu.Separator />
    <ContextMenu.Item onSelect={() => void revealFile()}>
      <FolderOpen />
      {revealLabel}
    </ContextMenu.Item>
    <ContextMenu.Item onSelect={() => void openWithDefaultApp()}>
      <ExternalLink />
      用預設應用程式開啟
    </ContextMenu.Item>
    <ContextMenu.Separator />
    <ContextMenu.Item onSelect={() => void copyFilePath("relative")}>
      <Clipboard />
      複製相對路徑
    </ContextMenu.Item>
    <ContextMenu.Item onSelect={() => void copyFilePath("absolute")}>
      <Clipboard />
      複製完整路徑
    </ContextMenu.Item>
  </ContextMenu.Content>
</ContextMenu.Root>
