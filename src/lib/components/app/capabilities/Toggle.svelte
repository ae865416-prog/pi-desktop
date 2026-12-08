<script lang="ts">
  /**
   * 小開關（能力中心共用）。用 button[role=switch]，不用 checkbox ——
   * 鍵盤可聚焦、螢幕閱讀器認得，樣式也比較好對齊右邊。
   */
  let {
    checked,
    disabled = false,
    title = "",
    onchange,
  }: {
    checked: boolean;
    disabled?: boolean;
    title?: string;
    onchange: (next: boolean) => void;
  } = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  {title}
  {disabled}
  class="relative h-4 w-7 shrink-0 rounded-full transition-colors disabled:opacity-40 {checked
    ? 'bg-primary'
    : 'bg-muted-foreground/30'}"
  onclick={() => onchange(!checked)}
>
  <span
    class="absolute top-0.5 size-3 rounded-full bg-background transition-all {checked
      ? 'left-3.5'
      : 'left-0.5'}"
  ></span>
</button>
