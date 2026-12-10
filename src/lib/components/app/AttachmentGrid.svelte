<script lang="ts">
  import AttachmentChip from "$lib/components/app/AttachmentChip.svelte";
  import ImageThumb from "$lib/components/app/ImageThumb.svelte";
  import VideoThumb from "$lib/components/app/VideoThumb.svelte";
  import { isFileCardPath, isVideoPath } from "$lib/media.svelte.js";

  /**
   * 一則訊息（或待發送區）裡的附件們，統一在這裡排版。
   *
   * 為什麼要按張數換尺寸：五張圖都用 `w-48` 排下來會吃掉半個畫面。單張給大圖，
   * 兩三張縮小並排（`grid-cols-2`），四張以上再收成三欄，維持「一眼看完」。
   *
   * 圖片 → `ImageThumb`、影片 → `VideoThumb`（抓第一格）、其他文件 → `AttachmentChip`。
   */
  let {
    paths,
    align = "start",
    removable = false,
    onremove,
  }: {
    /** 要排的路径清單 */
    paths: string[];
    align?: "start" | "end";
    removable?: boolean;
    onremove?: (path: string) => void;
  } = $props();

  const list = $derived(paths);

  /** 張數 → 單張縮圖尺寸（1 張大、2–4 張中、5 張以上小） */
  const imgClass = $derived(
    list.length <= 1 ? "h-36 w-48" : list.length <= 4 ? "h-28 w-36" : "h-24 w-28",
  );

  /** 多張時用 grid 對齊，單張就讓 flex 自己決定 */
  const wrapperClass = $derived(
    list.length <= 1
      ? `flex ${align === "end" ? "justify-end" : ""}`
      : `grid gap-2 ${list.length === 2 ? "grid-cols-2" : list.length <= 4 ? "grid-cols-2" : "grid-cols-3"} ${
          align === "end" ? "justify-items-end" : ""
        }`,
  );
</script>

{#if list.length}
  <div class={wrapperClass}>
    {#each list as path (path)}
      {#if isVideoPath(path)}
        <VideoThumb {path} {removable} {onremove} />
      {:else if isFileCardPath(path)}
        <AttachmentChip {path} {removable} {onremove} />
      {:else}
        <ImageThumb {path} {removable} {onremove} {imgClass} />
      {/if}
    {/each}
  </div>
{/if}
