import { defineConfig } from "vitest/config";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";

const host = process.env.TAURI_DEV_HOST;

// https://v2.tauri.app/reference/config/
export default defineConfig({
  plugins: [tailwindcss(), svelte()],

  resolve: {
    // 與 tsconfig 的 paths 對齊，shadcn-svelte 的元件會用 $lib 匯入
    alias: { $lib: fileURLToPath(new URL("./src/lib", import.meta.url)) },
  },

  // Tauri 的 CLI 會自己印訊息，別讓 Vite 清屏蓋掉
  clearScreen: false,

  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: {
      // src-tauri 內的變動交給 cargo 監看，避免雙重 rebuild
      ignored: ["**/src-tauri/**"],
    },
  },

  envPrefix: ["VITE_", "TAURI_ENV_*"],

  // 前端單元測試：只跑純邏輯（`src/**/*.test.ts`），不載 Svelte 元件。
  // Tauri 那層照舊用 `cargo test`；UI 行為還是靠 CDP 實機驗。
  test: {
    include: ["src/**/*.test.ts"],
    environment: "node",
  },

  build: {
    // Windows 走 WebView2（Chromium）；只有 macOS/Linux 才退回 safari 基準
    target: ["darwin", "linux"].includes(process.env.TAURI_ENV_PLATFORM ?? "")
      ? "safari13"
      : "chrome105",
    minify: process.env.TAURI_ENV_DEBUG ? false : "esbuild",
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
});
