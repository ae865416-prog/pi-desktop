import { mount } from "svelte";
import "./app.css";
import { isDetachedShell, shellKind } from "$lib/windowShell.js";

// 獨立視窗（`?detached=1`）跟主視窗共用同一份前端，用 data-shell 讓 CSS／元件
// 知道自己在哪種殼（例如不畫左欄、不寫共用的分頁持久化）。
document.documentElement.dataset.shell = shellKind;

const target = document.getElementById("app");
if (!target) throw new Error("#app not found");

/**
 * 兩種殼分開載入（**動態 import 是必要的**）。
 *
 * `App.svelte` 那條 import 鏈一被載入就會建出主視窗的 `sessions`（還原分頁、叫醒
 * 會話＝`rpc_open_session` 同名會先把舊進程殺掉），獨立視窗載到它就會把正在跑的那顆
 * 重開一次。所以獨立視窗走 `DetachedWindow.svelte`，主視窗才走 `App.svelte`。
 */
async function boot() {
  const shell = isDetachedShell
    ? await import("./DetachedWindow.svelte")
    : await import("./App.svelte");
  const app = mount(shell.default, { target: target! });

  // 開發用的把手：dev 時可以在 devtools／CDP 直接驅動 store 驗畫面上的東西，
  // 正式 build（import.meta.env.DEV === false）不會留這個全域。
  if (import.meta.env.DEV && !isDetachedShell) {
    void Promise.all([
      import("$lib/rightPane.svelte.js"),
      import("$lib/rpc.svelte.js"),
      import("$lib/settings.svelte.js"),
      import("$lib/gitChanges.svelte.js"),
      import("$lib/composer.svelte.js"),
      import("$lib/viewport.svelte.js"),
      import("$lib/operations.svelte.js"),
      import("$lib/gitGraph.svelte.js"),
      import("$lib/changes.svelte.js"),
    ]).then(
      ([rightPane, rpc, settings, gitChanges, composer, viewport, operations, gitGraph, changesModule]) => {
        (window as unknown as Record<string, unknown>).__piDesktop = {
          rightPane: rightPane.rightPane,
          rpc: rpc.rpc,
          settings: settings.settings,
          gitChanges: gitChanges.gitChanges,
          composer: composer.composer,
          viewport: viewport.viewport,
          operations: operations.operations,
          changes: changesModule.changes,
          gitGraph: gitGraph.gitGraph,
        };
      },
    );
  }

  return app;
}

export default boot();
