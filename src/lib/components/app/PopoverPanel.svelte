<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * 往上展開的小面板（參考畫面的對話框底部那些小格子）。
   *
   * - 自己管 open 狀態：點 trigger 切換、點面板外或按 Esc 就收
   * - 一律往上長（`bottom-full`），因為它掛在輸入框底排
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

  // 點面板外面、或按 Esc 就收起來（掛在 document 上，所以滑到哪都有效）
  $effect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      const el = root;
      if (el && event.target instanceof Node && el.contains(event.target)) return;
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

<div bind:this={root} class="relative">
  {@render trigger(() => (open = !open))}
  {#if open}
    <div
      class="absolute bottom-full z-50 mb-2 overflow-hidden rounded-xl bg-popover/95 p-1 text-popover-foreground shadow-2xl ring-1 ring-black/30 backdrop-blur-md {align ===
      'right'
        ? 'right-0'
        : 'left-0'} {width} {className}"
    >
      {@render children()}
    </div>
  {/if}
</div>
