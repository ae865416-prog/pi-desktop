<script lang="ts">
  import Clipboard from "@lucide/svelte/icons/clipboard";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";
  import Paperclip from "@lucide/svelte/icons/paperclip";
  import type { Snippet } from "svelte";
  import * as ContextMenu from "$lib/components/ui/context-menu/index.js";
  import { composer } from "$lib/composer.svelte.js";
  import { lightbox } from "$lib/lightbox.svelte.js";
  import { media } from "$lib/media.svelte.js";
  import { isMac, nativePath } from "$lib/workspacePath.js";
  import { toasts } from "$lib/toast.svelte.js";

  /**
   * 圖片專屬右鍵選單（縮圖與燈箱大圖共用）。
   *
   * 跟 `FileContextMenu` 分開的原因：圖片多一顆「檢視大圖」、少一顆「複製相對路徑」，
   * 而且「引用到對話框」是丟進**待發送縮圖列**（`composer.addImages`），不是插 `@路徑`
   * ——插進打字框就是這輪要消掉的干擾。
   *
   * 兩個照抄 `FileContextMenu` 的坑：bits-ui 的 callback 是小駝峰 `onSelect`；
   * `ContextMenu.Trigger` 會包一層 div，子元素要 `block` 才不會被壓成行內寬度。
   */
  let {
    path,
    viewable = true,
    mode = "image",
    children,
  }: {
    path: string;
    /** 燈箱大圖自己已經是最大了，不用再一顆「檢視大圖」 */
    viewable?: boolean;
    /** `image` 引用回待發送圖片；`file` 當一般附件插 `@路徑` */
    mode?: "image" | "file";
    children: Snippet;
  } = $props();

  const revealLabel = isMac() ? "在 Finder 中顯示" : "在檔案總管中顯示";

  /** 重新丟回輸入框（圖片進待發送區，其他檔案插 `@路徑`） */
  function requote(): void {
    if (mode === "image") {
      composer.addImages([nativePath(path)]);
      toasts.show("已加回待發送圖片，送出時會一起給 agent");
    } else {
      composer.attach([nativePath(path)]);
      toasts.show("已插入 @路徑");
    }
    composer.fillTick += 1;
  }
</script>

<ContextMenu.Root>
  <ContextMenu.Trigger class="block">
    {@render children()}
  </ContextMenu.Trigger>
  <ContextMenu.Content class="min-w-44">
    {#if viewable}
      <ContextMenu.Item onSelect={() => lightbox.open(path)}>
        <Maximize2 />
        檢視大圖
      </ContextMenu.Item>
    {/if}
    <ContextMenu.Item onSelect={() => requote()}>
      <Paperclip />
      引用到對話框
    </ContextMenu.Item>
    <ContextMenu.Separator />
    <ContextMenu.Item onSelect={() => void media.reveal(path)}>
      <FolderOpen />
      {revealLabel}
    </ContextMenu.Item>
    <ContextMenu.Item onSelect={() => void media.openDefault(path)}>
      <ExternalLink />
      用預設應用程式開啟
    </ContextMenu.Item>
    <ContextMenu.Separator />
    <ContextMenu.Item onSelect={() => void media.copyPath(path)}>
      <Clipboard />
      複製完整路徑
    </ContextMenu.Item>
  </ContextMenu.Content>
</ContextMenu.Root>
