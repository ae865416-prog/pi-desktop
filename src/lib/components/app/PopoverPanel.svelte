<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * 往上展開的小面板（對話框底部那些小格子點開的明細）。
   *
   * ⚠️ 這裡**不能**用普通的 `absolute bottom-full`：
   * 它掛在 `.chip-row`（`overflow-x-auto` + `container-type: inline-size`）裡，
   * 那層會把超出邊界的子元素整塊裁掉，面板就永遠看不見。
   * 所以改用 HTML Popover API 丟進 top layer（`popover="manual"`），
   * 配合自己算的座標貼在 trigger 上方，任何 overflow 都裁不到它。
   *
   * - 自己管 open 狀態：點 trigger 切換、點面板外或按 Esc 就收
   * - 一律往上長，上面放不下才往下
   */
  let {
    align = "left",
    width = "w-64",
    class: className = "",
    trigger,
    children,
  }: {
    align?: "left" | "right";
    /** Tailwind 寬度 class，例如 `w-72`／`w-[30rem]` */
    width?: string;
    class?: string;
    /** `{#snippet trigger(toggle)}`：裡面放按鈕，點它會傳 toggle 進來（可直接 `onclick={toggle}`） */
    trigger: Snippet<[(event?: MouseEvent) => void]>;
    children: Snippet;
  } = $props();

  let open = $state(false);
  let root = $state<HTMLDivElement | null>(null);
  let panel = $state<HTMLDivElement | null>(null);
  let top = $state(0);
  let left = $state(0);

  /** 把面板貼在 trigger 上方；上下左右都夾在視窗裡，不要開到看不見的地方 */
  function place(): void {
    const anchor = root?.getBoundingClientRect();
    const el = panel;
    if (!anchor || !el) return;
    const gap = 8;
    const panelWidth = el.offsetWidth;
    const panelHeight = el.offsetHeight;
    const rawLeft = align === "right" ? anchor.right - panelWidth : anchor.left;
    let rawTop = anchor.top - gap - panelHeight;
    if (rawTop < gap) rawTop = anchor.bottom + gap;
    left = Math.max(gap, Math.min(rawLeft, window.innerWidth - panelWidth - gap));
    top = Math.max(gap, Math.min(rawTop, window.innerHeight - panelHeight - gap));
  }

  const supportsPopover = $derived(
    typeof HTMLElement !== "undefined" && "showPopover" in HTMLElement.prototype,
  );

  // 開／關同步到 top layer，並在開著的時候跟著視窗變化重新定位
  $effect(() => {
    const el = panel;
    if (!open || !el) return;
    if (supportsPopover) {
      try {
        el.showPopover();
      } catch {
        /* 已經開著或瀏覽器不給就當普通 fixed 面板 */
      }
    }
    place();
    const frame = requestAnimationFrame(place);
    window.addEventListener("resize", place);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("resize", place);
      if (supportsPopover) {
        try {
          el.hidePopover();
        } catch {
          /* 已經關了 */
        }
      }
    };
  });

  // 點面板外面、或按 Esc 就收起來（掛在 document 上，所以滑到哪都有效）
  $effect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (root?.contains(target) || panel?.contains(target)) return;
      open = false;
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") open = false;
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKey);
    };
  });
</script>

<div bind:this={root} class="relative flex min-w-0">
  {@render trigger(() => (open = !open))}
  {#if open}
    <div
      bind:this={panel}
      popover="manual"
      style:top="{top}px"
      style:left="{left}px"
      class="inset-auto m-0 max-h-[min(70vh,32rem)] overflow-y-auto rounded-xl border-0 bg-popover/95 p-1 text-popover-foreground shadow-2xl ring-1 ring-black/30 backdrop-blur-md {width} {className}"
    >
      {@render children()}
    </div>
  {/if}
</div>
