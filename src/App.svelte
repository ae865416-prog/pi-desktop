<script lang="ts">
  import CenterPane from "$lib/components/app/CenterPane.svelte";
  import LeftPane from "$lib/components/app/LeftPane.svelte";
  import RightPane from "$lib/components/app/RightPane.svelte";
  import { settings } from "$lib/settings.svelte.js";
</script>

<div class="flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
  <div class="flex min-h-0 flex-1">
    <LeftPane />
    <CenterPane />
    {#if settings.rightPaneOpen}
      <RightPane />
    {/if}
  </div>
</div>
