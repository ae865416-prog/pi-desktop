<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import CenterPane from "$lib/components/app/CenterPane.svelte";
  import LeftPane from "$lib/components/app/LeftPane.svelte";
  import RightPane from "$lib/components/app/RightPane.svelte";
  import { rpc } from "$lib/rpc.svelte.js";
  import { settings } from "$lib/settings.svelte.js";

  // 開程式就先抓模型清單（還沒綁工作區也能挑模型），有工作區就直接接續
  onMount(() => {
    void rpc.loadModels();
    void (async () => {
      // 命令列 `--workspace`／`PI_DESKTOP_OPEN_DIR` 優先於上次記住的工作區
      const initial = await invoke<string | null>("initial_workspace").catch(() => null);
      const cwd = initial ?? settings.workspace;
      if (initial && initial !== settings.workspace) settings.setWorkspace(initial);
      // 先問一次信任（Rust 讀 state.json 決定 spawn 要帶 `-a` 還是 `-na`）
      if (cwd) await rpc.loadTrust(cwd).catch(() => {});
      if (cwd && !rpc.running) await rpc.start(cwd).catch(() => {});
    })();
  });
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
