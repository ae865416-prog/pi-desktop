<script lang="ts">
  import ImageOff from "@lucide/svelte/icons/image-off";
  import X from "@lucide/svelte/icons/x";
  import { imageName, media } from "$lib/media.svelte.js";
  import { lightbox } from "$lib/lightbox.svelte.js";

  /**
   * 對話區的一張圖片縮圖卡片（輸入框預覽列與歷史訊息共用）。
   *
   * 點縮圖開燈箱；`removable` 只有輸入框預覽列會開（歷史訊息不能移除已送出的圖）。
   * 檔案被刪掉時畫「圖片已不存在」，不要讓 `<img>` 噴破圖圖示。
   */
  let {
    path,
    removable = false,
    onremove,
    imgClass = "h-16 w-24",
  }: {
    path: string;
    removable?: boolean;
    onremove?: (path: string) => void;
    imgClass?: string;
  } = $props();

  const name = $derived(imageName(path));
  const missing = $derived(media.missing(path));

  // 掛上來就先問一次「這個檔還在嗎」（同一條路徑只問一次，store 自己會去重）
  $effect(() => {
    void media.ensure([path]);
  });
</script>

{#if missing}
  <div
    class="{imgClass} flex shrink-0 flex-col items-center justify-center gap-1 rounded-lg border border-dashed border-border bg-muted/40 px-2 text-[10px] text-muted-foreground"
    title="{path}（檔案已不在）"
  >
    <ImageOff class="size-4 opacity-70" />
    <span class="truncate">圖片已不存在</span>
  </div>
{:else}
  <div class="group relative shrink-0 overflow-hidden rounded-lg border border-border bg-background">
    <button
      type="button"
      class="block {imgClass} cursor-zoom-in"
      title="{name}（點一下看大圖）"
      onclick={() => lightbox.open(path)}
    >
      <img
        src={media.src(path)}
        alt={name}
        class="h-full w-full rounded-lg object-cover"
        loading="lazy"
        onerror={() => media.markMissing(path)}
      />
    </button>
    <!-- 底部檔名條：滑鼠移上來才浮出，平常讓圖自己講話 -->
    <span
      class="pointer-events-none absolute inset-x-0 bottom-0 truncate bg-gradient-to-t from-black/75 to-transparent px-1.5 pt-3 pb-0.5 text-[10px] text-white opacity-0 transition-opacity group-hover:opacity-100"
    >
      {name}
    </span>
    {#if removable}
      <button
        type="button"
        class="absolute top-0.5 right-0.5 rounded-full bg-black/60 p-0.5 text-white opacity-0 transition-opacity group-hover:opacity-100 hover:bg-destructive"
        title="移除這張圖"
        onclick={(event) => {
          event.stopPropagation();
          onremove?.(path);
        }}
      >
        <X class="size-3" />
      </button>
    {/if}
  </div>
{/if}
