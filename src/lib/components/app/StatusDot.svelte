<script lang="ts">
  /**
   * 會話狀態圈圈：執行中琥珀呼吸、完成（未讀）亮綠、閒置灰。
   *
   * 分頁列、左欄工作區節點、會話清單共用同一顆，顏色只有一份定義。
   */
  import type { SessionStatus } from "$lib/sessionStatus.js";

  let { status, size = 8, class: extra = "" }: {
    status: SessionStatus;
    size?: number;
    class?: string;
  } = $props();

  const TONE: Record<SessionStatus, string> = {
    running: "bg-amber-500 animate-pulse",
    done: "bg-emerald-500 shadow-[0_0_0_2px_rgba(16,185,129,0.18)]",
    idle: "bg-muted-foreground/35",
  };

  const TITLE: Record<SessionStatus, string> = {
    running: "執行中",
    done: "跑完了，還沒看",
    idle: "閒置",
  };
</script>

<span
  class="inline-block shrink-0 rounded-full {TONE[status]} {extra}"
  style="width: {size}px; height: {size}px;"
  role="img"
  aria-label={TITLE[status]}
  title={TITLE[status]}
></span>
