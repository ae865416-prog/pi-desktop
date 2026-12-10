<script lang="ts">
  import FileCode from "@lucide/svelte/icons/file-code";
  import FileIcon from "@lucide/svelte/icons/file";
  import FileText from "@lucide/svelte/icons/file-text";
  import FileArchive from "@lucide/svelte/icons/file-archive";
  import FileSpreadsheet from "@lucide/svelte/icons/file-spreadsheet";
  import X from "@lucide/svelte/icons/x";
  import ImageContextMenu from "$lib/components/app/ImageContextMenu.svelte";
  import { imageName, media } from "$lib/media.svelte.js";

  /**
   * 不能預覽的附件（pdf、壓縮檔、程式碼…）在對話裡的身份證。
   *
   * 為什麼要有：拖進來的東西不一定都是圖，硬畫縮圖只會得到一個破圖框。
   * 這裡畫「圖示 ＋ 檔名」，點一下用系統預設程式開，右鍵選單跟縮圖共用。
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
  const ext = $derived(name.slice(name.lastIndexOf(".") + 1).toLowerCase());

  /** 副檔名 → 圖示（只分四類，夠用就好，不為了圖示多背一張對照表） */
  const Icon = $derived.by(() => {
    if (/^(ts|tsx|js|jsx|svelte|rs|py|json|toml|yml|yaml|css|html)$/.test(ext)) return FileCode;
    if (/^(md|txt|log|csv)$/.test(ext)) return FileText;
    if (/^(zip|7z|rar|tar|gz)$/.test(ext)) return FileArchive;
    if (/^(xls|xlsx|ods)$/.test(ext)) return FileSpreadsheet;
    return FileIcon;
  });

  const missing = $derived(media.missing(path));

  $effect(() => {
    void media.ensure([path]);
  });
</script>

{#if missing}
  <div
    class="flex h-12 w-56 items-center gap-2 rounded-lg border border-dashed border-border/70 bg-muted/30 px-2 text-[11px] text-muted-foreground"
    title="{path}（檔案已不在）"
  >
    <FileIcon class="size-4 shrink-0 opacity-70" />
    <span class="min-w-0 truncate">檔案已不存在</span>
  </div>
{:else}
  <ImageContextMenu {path} mode="file" viewable={false}>
    <div
      class="group relative flex h-12 w-56 items-center gap-2 rounded-lg border border-border/60 bg-card/60 pr-2 pl-2 transition-colors hover:border-border hover:bg-muted/50"
    >
      <button
        type="button"
        class="flex min-w-0 flex-1 items-center gap-2 text-left"
        title="{name}（點一下用預設程式開）"
        onclick={() => void media.openDefault(path)}
      >
        <Icon class="size-4 shrink-0 text-muted-foreground" />
        <span class="min-w-0">
          <span class="block truncate text-[11px] leading-tight">{name}</span>
          <span class="block text-[10px] leading-tight text-muted-foreground uppercase">{ext}</span>
        </span>
      </button>
      {#if removable}
        <button
          type="button"
          class="shrink-0 rounded-full p-0.5 text-muted-foreground transition-colors hover:bg-destructive hover:text-white"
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
