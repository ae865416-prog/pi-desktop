<script lang="ts">
  import Copy from "@lucide/svelte/icons/copy";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";
  import X from "@lucide/svelte/icons/x";
  import ZoomIn from "@lucide/svelte/icons/zoom-in";
  import ZoomOut from "@lucide/svelte/icons/zoom-out";
  import { tick } from "svelte";
  import { imageName, media } from "$lib/media.svelte.js";
  import { lightbox } from "$lib/lightbox.svelte.js";

  /**
   * 大圖燈箱：全螢幕半透明遮罩＋置中顯示原圖。
   *
   * 只掛一顆在 `CenterPane`（輸入框預覽列與歷史訊息都叫同一個 store），
   * 所以不會出現兩層遮罩。關閉：`Esc`、點背景、右上 ✕。
   */
  let scale = $state(1);
  let natural = $state<{ width: number; height: number } | null>(null);
  let image = $state<HTMLImageElement | null>(null);

  const path = $derived(lightbox.path);
  const name = $derived(path ? imageName(path) : "");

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
  <!-- 點背景關閉；圖與工具列都 stopPropagation，不然點圖就關掉了 -->
  <div
    class="fixed inset-0 z-[100] flex flex-col bg-black/75 backdrop-blur-sm"
    role="presentation"
    onclick={(event) => {
      // 只有「真的點在背景」才關：點圖、點工具列都不算
      if (event.target === event.currentTarget) lightbox.close();
    }}
  >
    <header class="flex shrink-0 items-center gap-2 px-3 py-2 text-xs text-white/85">
      <span class="min-w-0 flex-1 truncate font-mono" title={path}>{path}</span>
      {#if natural}
        <span class="shrink-0 tabular-nums"
          >{natural.width}×{natural.height} · {Math.round(scale * 100)}%</span
        >
      {/if}
      <button
        type="button"
        class="rounded p-1 transition-colors hover:bg-white/15"
        title="縮小（-）"
        onclick={(event) => {
          event.stopPropagation();
          zoomBy(1 / 1.25);
        }}
      >
        <ZoomOut class="size-4" />
      </button>
      <button
        type="button"
        class="rounded p-1 transition-colors hover:bg-white/15"
        title="放大（+）"
        onclick={(event) => {
          event.stopPropagation();
          zoomBy(1.25);
        }}
      >
        <ZoomIn class="size-4" />
      </button>
      <button
        type="button"
        class="rounded p-1 transition-colors hover:bg-white/15"
        title="100% 原始尺寸（0）"
        onclick={(event) => {
          event.stopPropagation();
          scale = 1;
        }}
      >
        <Maximize2 class="size-4" />
      </button>
      <button
        type="button"
        class="flex items-center gap-1 rounded px-1.5 py-1 transition-colors hover:bg-white/15"
        title="在檔案總管／Finder 顯示"
        onclick={(event) => {
          event.stopPropagation();
          void media.reveal(path);
        }}
      >
        <FolderOpen class="size-4" />
        顯示位置
      </button>
      <button
        type="button"
        class="flex items-center gap-1 rounded px-1.5 py-1 transition-colors hover:bg-white/15"
        title="複製完整路徑"
        onclick={(event) => {
          event.stopPropagation();
          void media.copyPath(path);
        }}
      >
        <Copy class="size-4" />
        複製路徑
      </button>
      <button
        type="button"
        class="rounded p-1 transition-colors hover:bg-white/15"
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
        onerror={(event) => {
          event.stopPropagation();
          media.markMissing(path);
          lightbox.close();
        }}
      />
    </div>

    <footer class="shrink-0 px-3 pb-2 text-center text-[11px] text-white/60">
      {name} · 滾輪縮放 · Esc 或點背景關閉
    </footer>
  </div>
{/if}
