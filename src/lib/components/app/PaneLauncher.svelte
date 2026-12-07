<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileText from "@lucide/svelte/icons/file-text";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import Globe from "@lucide/svelte/icons/globe";
  import Layers from "@lucide/svelte/icons/layers";
  import { operations, OP_TONE } from "$lib/operations.svelte.js";
  import FileContextMenu from "$lib/components/app/FileContextMenu.svelte";
  import { rightPane } from "$lib/rightPane.svelte.js";
  import { externals } from "$lib/externals.svelte.js";
  import { isOutsideWorkspace } from "$lib/workspacePath.js";

  /**
   * 空白分頁的內容：原本掛在標題列的四個標籤，變成這裡一排可按的按鈕
   * （ADR-0010）。點一個就長一個新的分頁；空白分頁是「還沒決定要看什麼」的狀態。
   */

  type Launcher = {
    label: string;
    desc: string;
    icon: typeof FileText;
    action: () => void;
  };

  const launchers: Launcher[] = [
    {
      label: "檔案",
      desc: "工作區檔案總管：目錄樹＋語法高亮檢視（可按編輯直接改、Ctrl+S 存）",
      icon: FileText,
      action: () => rightPane.openTab("file"),
    },
    {
      label: "瀏覽器",
      desc: "本機 dev server 或 agent 產的 .html",
      icon: Globe,
      action: () => rightPane.openTab("browser"),
    },
    {
      label: "變更",
      desc: "整輪交付的檔案：文檔與程式碼",
      icon: Layers,
      action: () => rightPane.openTab("ops"),
    },
    {
      label: "Git",
      desc: "提交圖、分支、檔案變更",
      icon: GitBranch,
      action: () => rightPane.openTab("git"),
    },
  ];

  /**
   * 「最近的檔案」直接抓本輪操作去重（新的在前面）。
   * 點一下開在同一個空白分頁上（openTab 的空白分頁會被填掉），不要一直長新分頁。
   */
  const recent = $derived.by(() => {
    const seen = new Set<string>();
    const out: { path: string; kind: "read" | "write" | "edit" }[] = [];
    for (const op of operations.all) {
      if (seen.has(op.path)) continue;
      seen.add(op.path);
      out.push({ path: op.path, kind: op.kind });
      if (out.length >= 8) break;
    }
    return out;
  });

  /**
   * 工作區外面的檔（agent 去讀的依賴原始碼）要先跟 Rust 登記才讀得到，
   * 這裡一次把清單裡的外部路徑都報上去；`sync` 自己會篩掉不在操作紀錄裡的。
   */
  $effect(() => {
    const paths = recent.map((entry) => entry.path);
    if (paths.some((path) => isOutsideWorkspace(path))) void externals.sync(paths);
  });

  function openRecent(entry: { path: string; kind: "read" | "write" | "edit" }): void {
    // agent 產的網頁檔直接丟右欄瀏覽器（.html 在唯讀檢視裡看不出畫面）；
    // 外部的 .html 走不了 `preview_page`（那條只認工作區），當一般文字開
    if (/[.]html?$/i.test(entry.path) && entry.kind !== "read" && !isOutsideWorkspace(entry.path)) {
      void rightPane.openPreview(entry.path);
      return;
    }
    // 目前是空白分頁的話 openTab／openFile 會直接填它，不會多長一個
    void rightPane.openFile(entry.path);
  }
</script>

<div class="absolute inset-0 overflow-y-auto">
  <div class="space-y-4 p-3">
    <section>
      <h3 class="px-1 text-[10px] font-medium tracking-wide text-muted-foreground uppercase">
        開新分頁
      </h3>
      <div class="mt-1.5 space-y-1">
        {#each launchers as entry (entry.label)}
          <button
            type="button"
            class="group flex w-full items-center gap-2.5 rounded-lg border border-border bg-background px-2.5 py-2 text-left transition-colors hover:border-primary/40 hover:bg-muted"
            onclick={entry.action}
          >
            <entry.icon class="size-3.5 shrink-0 text-muted-foreground group-hover:text-foreground" />
            <span class="min-w-0 flex-1">
              <span class="block text-xs font-medium text-foreground">{entry.label}</span>
              <span class="block truncate text-[10px] text-muted-foreground">{entry.desc}</span>
            </span>
            <ChevronRight
              class="size-3 shrink-0 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-70"
            />
          </button>
        {/each}
      </div>
    </section>

    <section>
      <h3 class="px-1 text-[10px] font-medium tracking-wide text-muted-foreground uppercase">
        最近的檔案
      </h3>
      {#if recent.length === 0}
        <p class="mt-1.5 px-1 text-[11px] leading-relaxed text-muted-foreground">
          還沒有動過任何檔案。agent 讀檔或改檔之後，這裡會列出它碰過的東西。
        </p>
      {:else}
        <div class="mt-1.5 space-y-0.5">
          {#each recent as entry (entry.path)}
            {@const tone = OP_TONE[entry.kind]}
            <FileContextMenu path={entry.path}>
              <button
                type="button"
                class="flex w-full items-center gap-2 rounded px-1.5 py-1 text-left text-[11px] transition-colors hover:bg-muted"
                title="{entry.path}（右鍵更多動作）"
                onclick={() => openRecent(entry)}
              >
                <span class="size-1.5 shrink-0 rounded-full {tone.dot}"></span>
                <span class="truncate font-mono">{entry.path}</span>
                {#if isOutsideWorkspace(entry.path)}
                  <span
                    class="shrink-0 rounded border border-border px-1 text-[9px] leading-4 text-muted-foreground"
                    title="不在工作區裡（agent 這輪讀的外部檔），只能唯讀檢視"
                  >
                    外部
                  </span>
                {/if}
                <span class="ml-auto shrink-0 text-[10px] {tone.text}">{tone.label}</span>
              </button>
            </FileContextMenu>
          {/each}
        </div>
      {/if}
    </section>
  </div>
</div>
