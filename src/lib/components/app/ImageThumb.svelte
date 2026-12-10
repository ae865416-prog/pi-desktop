<script lang="ts">
  import ImageOff from "@lucide/svelte/icons/image-off";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import ImageContextMenu from "$lib/components/app/ImageContextMenu.svelte";
  import { imageName, media } from "$lib/media.svelte.js";
  import { lightbox } from "$lib/lightbox.svelte.js";

  /**
   * 對話區的一張圖片縮圖卡片（輸入框待發送區、歷史訊息、agent 訊息共用）。
   *
   * `removable` 只有輸入框那列會開（歷史訊息不能移除已送出的圖）。
   * 檔案被刪掉時畫「圖片已不存在」，不要讓 `<img>` 噴破圖圖示。
   * 卡片包在 `ImageContextMenu` 裡：右鍵有檢視大圖／引用到對話框／檔案總管…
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
    class="{imgClass} flex shrink-0 flex-col items-center justify-center gap-1 rounded-lg border border-dashed border-border/70 bg-muted/30 px-2 text-[10px] text-muted-foreground"
    title="{path}（檔案已不在）"
  >
    <ImageOff class="size-4 opacity-70" />
    <span class="w-full truncate text-center">圖片已不存在</span>
  </div>
{:else}
  <ImageContextMenu {path}>
    <div
      class="group relative shrink-0 overflow-hidden rounded-lg border border-border/60 bg-background transition-colors hover:border-border hover:bg-muted/40"
    >
      <button
        type="button"
        class="block {imgClass} cursor-zoom-in"
        title="{name}（點一下看大圖）"
        onclick={() => lightbox.open(path)}
      >
        <img
          src={media.src(path)}
          alt={name}
          class="h-full w-full rounded-lg object-cover transition-opacity group-hover:opacity-95"
          loading="lazy"
          onerror={() => media.markMissing(path)}
        />
        <!-- hover 提示可點開大圖（純視覺，pointer-events-none 才不會擋到點擊） -->
        <span
          class="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/25 opacity-0 transition-opacity group-hover:opacity-100"
        >
          <Search class="size-4 text-white/90" />
        </span>
      </button>
      <!-- 檔名條：平常藏著，hover 或窄卡片時才浮出，truncate 不會撐破版面 -->
      <span
        class="pointer-events-none absolute inset-x-0 bottom-0 truncate bg-black/45 px-1.5 py-0.5 text-[10px] leading-tight text-white/90 opacity-0 backdrop-blur-[2px] transition-opacity group-hover:opacity-100"
        >{name}</span
      >
      {#if removable}
        <button
          type="button"
          class="absolute top-1 right-1 rounded-full bg-black/60 p-0.5 text-white opacity-0 transition-opacity group-hover:opacity-100 hover:bg-destructive"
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
  </ImageContextMenu>
{/if}
