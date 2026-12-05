import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("#app not found");

const app = mount(App, { target });

// 開發用的把手：dev 時可以在 devtools／CDP 直接驅動 store 驗畫面上的東西，
// 正式 build（import.meta.env.DEV === false）不會留這個全域。
if (import.meta.env.DEV) {
  void Promise.all([
    import("$lib/rightPane.svelte.js"),
    import("$lib/rpc.svelte.js"),
    import("$lib/settings.svelte.js"),
  ]).then(([rightPane, rpc, settings]) => {
    (window as unknown as Record<string, unknown>).__piDesktop = {
      rightPane: rightPane.rightPane,
      rpc: rpc.rpc,
      settings: settings.settings,
    };
  });
}

export default app;
