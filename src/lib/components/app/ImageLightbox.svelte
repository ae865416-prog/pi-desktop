<script lang="ts">
  import Clipboard from "@lucide/svelte/icons/clipboard";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";
  import X from "@lucide/svelte/icons/x";
  import ZoomIn from "@lucide/svelte/icons/zoom-in";
  import ZoomOut from "@lucide/svelte/icons/zoom-out";
  import { tick } from "svelte";
  import ImageContextMenu from "$lib/components/app/ImageContextMenu.svelte";
  import { imageName, media } from "$lib/media.svelte.js";
  import { lightbox } from "$lib/lightbox.svelte.js";
  import { isMac } from "$lib/workspacePath.js";

  /**
   * 大圖燈箱：全螢幕半透明遮罩＋置中顯示原圖。
   *
   * 版面刻意「上簡下繁」：上面只留檔名／解析度／關閉，所有操作都收在底部那顆懸浮
   * 膠囊（滑鼠不用跑到螢幕對角線才關得掉）。只掛一顆在 `CenterPane`，
   * 輸入框待發送區與歷史訊息都叫同一個 store，所以不會兩層遮罩疊在一起。
   *
   * 關閉：`Esc`、點圖片以外的黑背景、頂部 ✕、底部 ✕ 都能關。
   */
  let scale = $state(1);
  let natural = $state<{ width: number; height: number } | null>(null);
  let image = $state<HTMLImageElement | null>(null);

  const path = $derived(lightbox.path);
  const name = $derived(path ? imageName(path) : "");
  const revealLabel = isMac() ? "Finder" : "檔案總管";

  function clamp(value: number, min: number, max: number): number {
    return Math.min(max, Math.max(min, value));
  }

  function zoomBy(factor: number): void {
    scale = clamp(scale * factor, 0.2, 6);
  }

  /** 滾輪縮放：往上放大、往下縮小（`preventDefault` 才不會連背景一起捲） */
  function onWheel(event: WheelEvent): void {
    event.preventDefault();
    zoomBy(event.deltaY < 0 ? 1.1 : 1 / 1.1);
  }

  // 換一張圖就把縮放與尺寸歸零（不然會沿用上一張的 200%）
  $effect(() => {
    void path;
    scale = 1;
    natural = null;
  });

  // 已經快取過的圖，`onload` 可能比元件掛載還早跑完 → 掛上來再補問一次
  $effect(() => {
    void path;
    void tick().then(() => {
      const el = image;
      if (el?.complete && el.naturalWidth > 0) {
        natural = { width: el.naturalWidth, height: el.naturalHeight };
      }
    });
  });

  function onKeydown(event: KeyboardEvent): void {
    if (!path) return;
    if (event.key === "Escape") {
      event.preventDefault();
      lightbox.close();
      return;
    }
    if (event.key === "+" || event.key === "=") zoomBy(1.25);
    else if (event.key === "-") zoomBy(1 / 1.25);
    else if (event.key === "0") scale = 1;
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if path}
  <!-- 點背景關閉；圖與工具列會 stopPropagation，不然點圖就關掉了 -->
  <div
    class="fixed inset-0 z-[100] flex flex-col bg-black/80 backdrop-blur-sm"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) lightbox.close();
    }}
  >
    <!-- 頂部：只留檔名（hover 看完整路徑）、解析度、關閉 -->
    <header class="flex shrink-0 items-center gap-3 px-4 py-2 text-white/85">
      <span class="min-w-0 truncate text-sm font-medium" title={path}>{name}</span>
      {#if natural}
        <span class="shrink-0 rounded-full bg-white/10 px-2 py-0.5 text-[11px] tabular-nums"
          >{natural.width}×{natural.height}</span
        >
      {/if}
      <span class="flex-1"></span>
      <button
        type="button"
        class="rounded-full bg-white/10 p-2 transition-colors hover:bg-white/25"
        title="關閉（Esc）"
        onclick={(event) => {
          event.stopPropagation();
          lightbox.close();
        }}
      >
        <X class="size-4" />
      </button>
    </header>

    <div class="flex min-h-0 flex-1 items-center justify-center overflow-auto p-4" onwheel={onWheel}>
      <ImageContextMenu {path} viewable={false}>
        <img
          bind:this={image}
          src={media.src(path)}
          alt={name}
          class="max-h-full max-w-full rounded-lg shadow-2xl transition-transform duration-100"
          style="transform: scale({scale});"
          onload={(event) => {
            const el = event.currentTarget as HTMLImageElement;
            natural = { width: el.naturalWidth, height: el.naturalHeight };
          }}
          onerror={() => {
            media.markMissing(path);
            lightbox.close();
          }}
        />
      </ImageContextMenu>
    </div>

    <!-- 底部懸浮膠囊：所有操作集中在這裡，滑鼠不用跑對角線 -->
    <div class="pointer-events-none flex shrink-0 justify-center pb-5">
      <div
        class="pointer-events-auto flex items-center gap-1 rounded-full border border-white/10 bg-zinc-900/90 px-3 py-1.5 text-xs text-white/90 shadow-xl backdrop-blur"
      >
        <button
          type="button"
          class="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-white/15"
          title="縮小（-）"
          onclick={(event) => {
            event.stopPropagation();
            zoomBy(1 / 1.25);
          }}
        >
          <ZoomOut class="size-4" />
          <span class="hidden sm:inline">縮小</span>
        </button>
        <button
          type="button"
          class="min-w-14 rounded-full px-2 py-1 text-center tabular-nums transition-colors hover:bg-white/15"
          title="回到 100%（0）"
          onclick={(event) => {
            event.stopPropagation();
            scale = 1;
          }}
        >
          {Math.round(scale * 100)}%
        </button>
        <button
          type="button"
          class="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-white/15"
          title="放大（+）"
          onclick={(event) => {
            event.stopPropagation();
            zoomBy(1.25);
          }}
        >
          <ZoomIn class="size-4" />
          <span class="hidden sm:inline">放大</span>
        </button>
        <button
          type="button"
          class="rounded-full px-2 py-1 transition-colors hover:bg-white/15"
          title="原始尺寸（0）"
          onclick={(event) => {
            event.stopPropagation();
            zoomBy(1);
            scale = 1;
          }}
        >
          <Maximize2 class="size-4" />
        </button>

        <span class="mx-1 h-4 w-px bg-white/15"></span>

        <button
          type="button"
          class="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-white/15"
          title="在{revealLabel}中顯示"
          onclick={(event) => {
            event.stopPropagation();
            void media.reveal(path);
          }}
        >
          <FolderOpen class="size-4" />
          <span>顯示位置</span>
        </button>
        <button
          type="button"
          class="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-white/15"
          title="複製完整路徑"
          onclick={(event) => {
            event.stopPropagation();
            void media.copyPath(path);
          }}
        >
          <Clipboard class="size-4" />
          <span>複製路徑</span>
        </button>

        <span class="mx-1 h-4 w-px bg-white/15"></span>

        <button
          type="button"
          class="flex items-center gap-1 rounded-full bg-white/10 px-2.5 py-1 transition-colors hover:bg-destructive"
          title="關閉（Esc）"
          onclick={(event) => {
            event.stopPropagation();
            lightbox.close();
          }}
        >
          <X class="size-4" />
          <span>關閉</span>
        </button>
      </div>
    </div>
  </div>
{/if}
