<script lang="ts">
  import Clipboard from "@lucide/svelte/icons/clipboard";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";
  import X from "@lucide/svelte/icons/x";
  import ZoomIn from "@lucide/svelte/icons/zoom-in";
  import ZoomOut from "@lucide/svelte/icons/zoom-out";
  import { tick } from "svelte";
  import ImageContextMenu from "$lib/components/app/ImageContextMenu.svelte";
  import { imageName, isVideoPath as mediaIsVideo, media } from "$lib/media.svelte.js";
  import { lightbox } from "$lib/lightbox.svelte.js";
  import { toasts } from "$lib/toast.svelte.js";
  import { isMac } from "$lib/workspacePath.js";

  /**
   * 大圖燈箱：遮罩上是**一顆緊貼圖片的置中卡片**。
   *
   * 為什麼不是「標題釘左上、工具列釘螢幕底」：4K 150%（邏輯 2560×1440）時
   * 一張 906×515 的圖跟底邊工具列隔了快 500px 黑邊，滑鼠得跨半個螢幕才關得掉。
   * 現在檔名列在圖上方 12px、工具列在圖下方 12px，全部跟著圖走。
   *
   * 關閉：`Esc`、點卡片以外的黑背景、標題列 ✕、工具列 `關閉` 都行。
   */
  let scale = $state(1);
  let natural = $state<{ width: number; height: number } | null>(null);
  let image = $state<HTMLImageElement | null>(null);
  let videoElement = $state<HTMLVideoElement | null>(null);

  const path = $derived(lightbox.path);
  const name = $derived(path ? imageName(path) : "");
  const revealLabel = isMac() ? "Finder" : "檔案總管";
  /**
   * 影片要當影片看。
   *
   * 以前不分種類一律用 `<img>`，點到 mp4 就是 `onerror` → `markMissing()`，
   * 結果縮圖被當成「檔案不存在」直接消失——使用者實際踩到。
   */
  const isVideo = $derived(Boolean(path && mediaIsVideo(path)));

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
      const motion = videoElement;
      if (motion?.videoWidth) {
        natural = { width: motion.videoWidth, height: motion.videoHeight };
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
    // 影片交給 <video> 自己的控制條，主機層的縮放鍵不要搶
    if (isVideo) return;
    if (event.key === "+" || event.key === "=") zoomBy(1.25);
    else if (event.key === "-") zoomBy(1 / 1.25);
    else if (event.key === "0") scale = 1;
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if path}
  <!-- 點卡片以外的黑背景關閉：`target === currentTarget` 就是「真的打在遮罩上」 -->
  <div
    class="fixed inset-0 z-[100] flex items-center justify-center overflow-hidden bg-black/80 p-4 backdrop-blur-sm"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) lightbox.close();
    }}
  >
    <!-- 一張卡片：標題列 → 圖片 → 工具列，gap-3 = 12px，全部跟著圖走 -->
    <div class="flex max-h-full max-w-full flex-col items-center justify-center gap-3">
      <!-- 標題列：只貼在圖片正上方，不再釘螢幕左上角 -->
      <div class="flex max-w-[min(90vw,72rem)] items-center gap-2 text-xs text-white/85">
        <span class="min-w-0 truncate font-medium" title={path}>{name}</span>
        {#if natural}
          <span class="shrink-0 rounded-full bg-white/10 px-2 py-0.5 text-[11px] tabular-nums"
            >{natural.width}×{natural.height}</span
          >
        {/if}
        <button
          type="button"
          class="shrink-0 rounded-full bg-white/10 p-1 transition-colors hover:bg-white/25"
          title="關閉（Esc）"
          onclick={() => lightbox.close()}
        >
          <X class="size-3.5" />
        </button>
      </div>

      <!-- 本體：圖用 `<img>`（可縮放）、影片用 `<video>`（自己的控制條） -->
      <div class="overflow-hidden">
        <ImageContextMenu {path} viewable={false}>
          {#if isVideo}
            <!-- svelte-ignore a11y_media_has_caption -->
            <video
              bind:this={videoElement}
              src={media.src(path)}
              class="max-h-[calc(100vh-140px)] max-w-[90vw] rounded-lg shadow-2xl"
              controls
              autoplay
              loop
              onloadedmetadata={(event) => {
                const el = event.currentTarget;
                natural = { width: el.videoWidth, height: el.videoHeight };
              }}
              onerror={() => {
                // 影片解不開不代表檔不見了（編碼不支援也會走到這裡），
                // 不要把縮圖誤標成「不存在」
                toasts.show("這個影片格式 WebView 解不開，已改用預設程式開", "error");
                void media.openDefault(path);
                lightbox.close();
              }}
            ></video>
          {:else}
            <img
              bind:this={image}
              src={media.src(path)}
              alt={name}
              class="max-h-[calc(100vh-140px)] max-w-[90vw] rounded-lg shadow-2xl transition-transform duration-100"
              style="transform: scale({scale});"
              onwheel={onWheel}
              onload={(event) => {
                const el = event.currentTarget as HTMLImageElement;
                natural = { width: el.naturalWidth, height: el.naturalHeight };
              }}
              onerror={() => {
                media.markMissing(path);
                lightbox.close();
              }}
            />
          {/if}
        </ImageContextMenu>
      </div>

      <!-- 工具列：貼在圖片正下方 12px，滑鼠在圖附近微動就點得到 -->
      <div
        class="flex items-center gap-1 rounded-full border border-white/10 bg-zinc-900/90 px-3 py-1.5 text-xs text-white/90 shadow-xl backdrop-blur"
      >
        {#if !isVideo}
          <button
            type="button"
            class="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-white/15"
            title="縮小（-）"
            onclick={() => zoomBy(1 / 1.25)}
          >
            <ZoomOut class="size-4" />
            <span class="hidden sm:inline">縮小</span>
          </button>
          <button
            type="button"
            class="min-w-14 rounded-full px-2 py-1 text-center tabular-nums transition-colors hover:bg-white/15"
            title="回到 100%（0）"
            onclick={() => (scale = 1)}
          >
            {Math.round(scale * 100)}%
          </button>
          <button
            type="button"
            class="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-white/15"
            title="放大（+）"
            onclick={() => zoomBy(1.25)}
          >
            <ZoomIn class="size-4" />
            <span class="hidden sm:inline">放大</span>
          </button>
          <button
            type="button"
            class="rounded-full px-2 py-1 transition-colors hover:bg-white/15"
            title="原始尺寸（0）"
            onclick={() => (scale = 1)}
          >
            <Maximize2 class="size-4" />
          </button>
        {/if}

        <span class="mx-1 h-4 w-px bg-white/15"></span>

        <button
          type="button"
          class="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-white/15"
          title="在{revealLabel}中顯示"
          onclick={() => void media.reveal(path)}        >
          <FolderOpen class="size-4" />
          <span>顯示位置</span>
        </button>
        <button
          type="button"
          class="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-white/15"
          title="複製完整路徑"
          onclick={() => void media.copyPath(path)}
        >
          <Clipboard class="size-4" />
          <span>複製路徑</span>
        </button>

        <span class="mx-1 h-4 w-px bg-white/15"></span>

        <button
          type="button"
          class="flex items-center gap-1 rounded-full bg-white/10 px-2.5 py-1 transition-colors hover:bg-destructive"
          title="關閉（Esc）"
          onclick={() => lightbox.close()}
        >
          <X class="size-4" />
          <span>關閉</span>
        </button>
      </div>
    </div>
  </div>
{/if}
