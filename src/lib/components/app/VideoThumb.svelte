<script lang="ts">
  import Play from "@lucide/svelte/icons/play";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import ImageContextMenu from "$lib/components/app/ImageContextMenu.svelte";
  import { imageName, media } from "$lib/media.svelte.js";
  import { lightbox } from "$lib/lightbox.svelte.js";

  /**
   * 影片附件的縮圖：抓第一格畫進 canvas。
   *
   * 為什麼不用 `<video>` 直接當縮圖：每個 `<video>` 都是一顆解碼器，對話裡放五支
   * 影片就五顆；抓一次畫面成 canvas 之後就只是張圖，記憶體便宜很多。
   * 抓不到（編碼不支援／檔案不在）就退回「播放圖示＋檔名」的佔位，不會空白。
   */
  let {
    path,
    removable = false,
    onremove,
  }: {
    path: string;
    removable?: boolean;
    onremove?: (path: string) => void;
  } = $props();

  const name = $derived(imageName(path));
  const missing = $derived(media.missing(path));
  let frame = $state<string | null>(null);
  let failed = $state(false);

  $effect(() => {
    void media.ensure([path]);
  });

  /**
   * 載入 metadata → seek 到 0.2s → 畫到 canvas → 轉 data URL。
   *
   * 為什麼要先 fetch 成 blob 再用 blob URL：`asset://` 跟 dev server／`tauri.localhost`
   * 是不同 origin，直接把 `asset://` 丟給 `<video>` 再 `canvas.toDataURL()` 會拋
   * `SecurityError: Tainted canvases may not be exported`（實測踩到）。走 blob 就同源了。
   */
  $effect(() => {
    const src = media.src(path);
    void path;
    let cancelled = false;
    let objectUrl: string | null = null;
    let video: HTMLVideoElement | null = null;
    frame = null;
    failed = false;

    const cleanup = () => {
      if (video) {
        video.removeAttribute("src");
        video.load();
      }
      if (objectUrl) URL.revokeObjectURL(objectUrl);
      objectUrl = null;
    };

    const capture = () => {
      if (cancelled) return cleanup();
      if (!video) return cleanup();
      const width = video.videoWidth;
      const height = video.videoHeight;
      if (!width || !height) {
        failed = true;
        return cleanup();
      }
      const scale = Math.min(1, 480 / width);
      const canvas = document.createElement("canvas");
      canvas.width = Math.round(width * scale);
      canvas.height = Math.round(height * scale);
      const context = canvas.getContext("2d");
      if (!context) {
        failed = true;
        return cleanup();
      }
      try {
        context.drawImage(video, 0, 0, canvas.width, canvas.height);
        frame = canvas.toDataURL("image/jpeg", 0.8);
      } catch {
        // 保險：哪天 asset 協定改成會帶 CORS 標頭、或 blob 也被搞脏，不要炸整個氣泡
        failed = true;
      }
      cleanup();
    };

    void (async () => {
      try {
        const res = await fetch(src);
        if (cancelled) return;
        if (!res.ok) {
          failed = true;
          return;
        }
        // 大檔不整支抓進來：抓第一格不需要 500 MB 的影片
        const length = Number(res.headers.get("content-length") ?? 0);
        if (length > 64 * 1024 * 1024) {
          failed = true;
          return;
        }
        const blob = await res.blob();
        if (cancelled) return;
        objectUrl = URL.createObjectURL(blob);

        const element = document.createElement("video");
        element.preload = "metadata";
        element.muted = true;
        element.playsInline = true;
        element.addEventListener("loadeddata", () => {
          // 有些容器第一格是黑的，往後挪一點點比較有代表性
          try {
            element.currentTime = Math.min(0.2, (element.duration || 1) / 10);
          } catch {
            capture();
          }
        });
        element.addEventListener("seeked", capture);
        element.addEventListener("error", () => {
          if (!cancelled) failed = true;
          cleanup();
        });
        element.src = objectUrl;
        video = element;
      } catch {
        if (!cancelled) failed = true;
        cleanup();
      }
    })();

    return () => {
      cancelled = true;
      cleanup();
    };
  });
</script>

{#if missing}
  <div
    class="flex h-24 w-40 flex-col items-center justify-center gap-1 rounded-lg border border-dashed border-border/70 bg-muted/30 text-[10px] text-muted-foreground"
    title="{path}（檔案已不在）"
  >
    <Play class="size-4 opacity-70" />
    <span class="max-w-full truncate px-2">影片已不存在</span>
  </div>
{:else}
  <ImageContextMenu {path}>
    <div
      class="group relative shrink-0 overflow-hidden rounded-lg border border-border/60 bg-background transition-colors hover:border-border hover:bg-muted/40"
    >
      <button
        type="button"
        class="relative block h-24 w-40 cursor-zoom-in"
        title="{name}（點一下看大圖）"
        onclick={() => lightbox.open(path)}
      >
        {#if frame}
          <img src={frame} alt={name} class="h-full w-full rounded-lg object-cover" />
        {:else}
          <span
            class="flex h-full w-full flex-col items-center justify-center gap-1 bg-muted/40 px-2 text-[10px] text-muted-foreground"
          >
            <Play class="size-4" />
            <span class="max-w-full truncate">{failed ? "無法預覽" : "讀取中…"}</span>
          </span>
        {/if}
        <span
          class="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/25 opacity-0 transition-opacity group-hover:opacity-100"
        >
          <Search class="size-4 text-white/90" />
        </span>
      </button>
      <span
        class="pointer-events-none absolute inset-x-0 bottom-0 truncate bg-black/45 px-1.5 py-0.5 text-[10px] leading-tight text-white/90 opacity-0 backdrop-blur-[2px] transition-opacity group-hover:opacity-100"
        >{name}</span
      >
      {#if removable}
        <button
          type="button"
          class="absolute top-1 right-1 rounded-full bg-black/60 p-0.5 text-white opacity-0 transition-opacity group-hover:opacity-100 hover:bg-destructive"
          title="移除這個附件"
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
