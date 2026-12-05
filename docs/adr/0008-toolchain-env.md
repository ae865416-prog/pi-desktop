# ADR-0008 工具鏈與依賴（2026-12-05 實測）

- 狀態：已安裝（2026-12-05）；scaffold 已跑通 `tauri dev`
- 關聯：ADR-0001

## 本機已具備（實際命令輸出）

| 項目 | 實測結果 |
|---|---|
| Rust | `rustc 1.100.1 (20ddd0171 2026-11-25)`，`cargo` 在 `C:\Users\icyfirer\.cargo\bin`，toolchain `stable-x86_64-pc-windows-msvc` |
| C++ 建置工具 | VS 2022 Community，MSVC **14.44.35207**；Windows SDK **10.0.19041.0** + **10.0.26100.0** → 合格（`/usr/bin/link` 是 MSYS2 的，Rust 用的是 VS 那份，不衝突） |
| WebView2 Runtime | **158.0.4370.61**（`C:\Program Files (x86)\Microsoft\EdgeWebView\Application`）→ 已裝，不用下載 |
| Node | `v24.19.0`、`npm 12.2.1`、`npx`、`corepack 0.35.0` |
| Bun | 有（pi 是 bun 全域安裝） |
| pi | **1.8.0**，`C:\Users\icyfirer\.bun\bin\pi.exe` |
| **缺** | `pnpm`（可用 `corepack enable pnpm` 啟用，或全程用 npm）；`cargo-tauri`（**不需要**，用 npm 的 `@tauri-apps/cli`） |

## 要下載的（npm 最新穩定，2026-12-05 查證）

**核心**
| 套件 | 版本 |
|---|---|
| svelte | 5.60.2 |
| vite | 8.4.1 |
| @tauri-apps/cli (dev) | 2.13.0 |
| @tauri-apps/api | 2.13.0 |
| tailwindcss (dev) | 4.3.5 |
| @tailwindcss/vite (dev) | 4.3.5 |
| shadcn-svelte（CLI，用 npx 跑，不裝） | 1.8.2 |
| bits-ui | 2.23.0 |
| lucide-svelte | 1.0.1 |
| clsx / tailwind-merge / tailwind-variants | 最新 |

**Tauri plugin（只這兩個）**
| 套件 | 版本 |
|---|---|
| @tauri-apps/plugin-dialog | 2.9.0 |
| @tauri-apps/plugin-opener | 2.7.3 |

**顯示層**
| 套件 | 版本 |
|---|---|
| marked | 18.4.0 |
| shiki | 4.6.0 |
| codemirror | 6.0.2（+ 需要的語言包） |
| @codemirror/merge | 6.13.0 |
| diff | 9.0.0（選用，第一版可不裝） |

**Rust crates**（`cargo add` 會自動抓）
`tauri` **2.13.0**（crates.io max_stable 已查）、`tauri-build`、`tauri-plugin-dialog`、`tauri-plugin-opener`、`serde`、`serde_json`、`anyhow`、`tokio`（或純 std thread + channel 即可）。

**建置期自動下載**：NSIS（打包安裝檔時自動抓）、Rust crates（首次編譯約數百 MB）。

## 建議初始化順序（尚未執行）

```bash
# 1. 前端骨架（Vite + Svelte + TS）
npm create vite@latest . -- --template svelte-ts

# 2. Tauri 疊上去
npm i -D @tauri-apps/cli@2.13.0
npx tauri init          # frontendDist ../dist, devUrl http://localhost:1420

# 3. Tailwind 4（Vite plugin 版，不需要 postcss/tailwind.config.js）
npm i -D tailwindcss@4.3.5 @tailwindcss/vite@4.3.5

# 4. shadcn-svelte（官方 Vite 安裝路徑已查證）
npx shadcn-svelte@latest init
npx shadcn-svelte@latest add collapsible scroll-area dialog select dropdown-menu sheet tabs tooltip code-block bubble

# 5. 其餘依賴
npm i @tauri-apps/api@2.13.0 bits-ui lucide-svelte marked shiki codemirror @codemirror/merge
npm i @tauri-apps/plugin-dialog @tauri-apps/plugin-opener
```

## 實作後修正（2026-12-05 scaffold 驗證時發現，已套用）

1. **Vite 8 必須額外安裝 `esbuild`**：`vite@8` 把 esbuild 列在 peerDependencies（`^0.27.0 || ^0.28.0`），沒裝會直接 `ERR_MODULE_NOT_FOUND: Cannot find package 'esbuild' imported from node_modules/vite/dist/node/chunks/node.js`（`@tailwindcss/node` 也會踩到）。本機裝 `esbuild@0.28.2`。
2. **TypeScript 要釘 `~6.0.3`**：npm `latest` 已是 `7.0.2`，但 `svelte-check@4.7.9` 的 peer 只到 `^6.0.0`，裝 7 會不相容。
3. **TS 6 起 `baseUrl` 已 deprecated**：拿掉 `baseUrl` 後 `paths` 必須寫相對路徑（`"./src/lib/*"`），否則 svelte-check 會噴 `Non-relative paths are not allowed when 'baseUrl' is not set`。
4. **Vite `build.target` 不能寫死 safari13**：`TAURI_ENV_PLATFORM` 只有 tauri CLI 執行時才有值，單純跑 `npm run build` 會 fallback 成 safari13，esbuild 就噴 `Transforming destructuring to the configured target environment ("safari13") is not supported yet`。改成「非 darwin/linux 一律 `chrome105`」。
5. **npm 12 預設擋 install script**：`esbuild` 的 postinstall 被列在 allowScripts 未核准清單（有 warning，但 prebuilt 二進位仍可用，目前不影響）。

### shadcn-svelte 1.8.2 實裝補充（2026-12-05）

6. **`init` 必須帶 `--preset`**：1.8 起設計系統改用 preset（`nova, vega, maia, lyra, mira, luma, sera, rhea`），不帶的話會跳 clack 互動問答，非 TTY 環境直接卡死。本次用 `--preset nova`（灰階 neutral、`--radius: 0.625rem`）。
7. **檔案已存在時會用 clack 問「要不要覆寫」**，非 TTY 可餵答案：`printf 'y\ny\n…' | npx shadcn-svelte@latest init …`（實測有效，exit 0）。
8. **registry 的 `utils` 會裝一個叫 `cn` 的 npm 套件**（生成的 `src/lib/utils.ts` 是 `export { cn } from "cn";`）。本專案改回自有實作（`clsx` + `tailwind-merge`），保留元件需要的 `WithoutChild` / `WithoutChildren` / `WithoutChildrenOrChild` / `WithElementRef` 型別，並 `npm uninstall cn`。
9. **依賴版本被改寫**：`tailwind-variants` 從 4.x 降到 `^3.3.1`（registry 元件是 v3 API），另外進來 `bits-ui@^2.23`、`@lucide/svelte@^1.87`、`tw-animate-css@^1.4`、`@fontsource-variable/geist@^5.3`、`@internationalized/date@^3.12`。字型走 fontsource **本地打包**（產出 4 個 woff2 到 `dist/assets`），不依賴網路。
10. **`app.css` 由 CLI 合併而非蓋掉**：保留原本 `--diff-add` / `--diff-del` 與 `html, body { h-full }`，另外補上 `@import "shadcn-svelte/tailwind.css"`、`@import "tw-animate-css"`、`@custom-variant dark (&:where(.dark, .dark *))` 與一整組 `@theme inline` token。
11. **已備元件**（`src/lib/components/ui/`，共 66 個 `.svelte`）：`button input separator collapsible scroll-area dialog select dropdown-menu sheet tabs tooltip`。需要的其他元件用 `npx shadcn-svelte@latest add <name>` 補。
12. 產物大小參考：`vite build` 後 CSS 54.5 KB、JS 173 KB（bits-ui + lucide icon），
    runtime 煙霧測試（`tauri dev` + `Collapsible` + `Button`）通過，日誌仍可看到 `[ping] frontend invoked with name=Pi desktop`。

## 風險

1. **Vite 8 + Svelte 5.60 + Tailwind 4 + shadcn-svelte 1.8 是全新組合**，`shadcn-svelte init` 對 Vite 8 可能有相容問題 → 先做 hello-world（一個按鈕＋一個 Tauri command）驗證整條鏈，再寫功能。
2. Tailwind 4 沒有 `tailwind.config.js`（改用 CSS `@theme`），網路上大量 Tailwind 3 教學會誤導。
3. **不要**把 `features = ["unstable"]` 一開始就開（ADR-0006 的內嵌瀏覽器才需要），會增加建置時間與變數。
4. 專案目前**不是 git repo**（`git status` 回 `fatal: not a git repository`）→ 開工前先 `git init`，不然之後沒法 review diff 也違反專案慣例（改動查 `git log`）。
