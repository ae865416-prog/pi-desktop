# HANDOFF

## 現在狀態

- **`feat/scaffold` 完成並合入 main**：Tauri 2.13 + Svelte 5 + Vite 8 + Tailwind 4 骨架，三欄版面（左 `w-72` / 中 `flex-1` / 右 `w-96`，全部 `min-h-0` 沒有外層捲軸），深色主題用 CSS 變數。
- **`feat/ui-kit`：shadcn-svelte 1.8.2 已裝好**（preset `nova`），元件：`button input separator collapsible scroll-area dialog select dropdown-menu sheet tabs tooltip`；`src/lib/utils.ts` 用自有 `cn()`（不用 registry 帶的 `cn` npm 套件）。
- IPC 已端到端驗證：前端 `invoke("ping")` → Rust `eprintln!("[ping] frontend invoked …")` 出現在 `tauri dev` 日誌（裝完 shadcn 後再驗一次也過）。視窗 1024×720 / min 800×600，標題 `Pi desktop`。
- 目前綠燈：`npm run check` 0 error 0 warning、`npm run build` 透過（CSS 54.5 KB / JS 173 KB）、`cargo check` 52s。
- 圖示由 `src-tauri/icon-source.png` 以 `npx tauri icon` 產生（PIL 畫的幾何 π）。

## 下一步

1. `x/rpc-bridge`：spawn `pi --mode rpc` + JSONL 收發，`prompt` 一句話到 `agent_settled`（第一個真正的功能，屬低風險）。
2. 依 ADR-0009 順序（`x/rpc-bridge` 之後）：`x/gate-extension` → `x/trust-flow` → `x/session-store` → `x/tier-switch`。
3. 三欄畫面真正接上資料前，先把 `App.svelte` 的假內容拆成 `components/{left,center,right}`。

## 踩坑索引

- 完整清單見 `docs/adr/0009-high-risk-and-branching.md`；工具鏈坑見 `docs/adr/0008-toolchain-env.md`「實作後修正」。
- Vite 8 缺 `esbuild` peer 會直接 `ERR_MODULE_NOT_FOUND`（已補 `esbuild@0.28.2`）。
- TypeScript 必須 `~6.0.3`，7.x 與 `svelte-check@4.7.9` 不相容。
- `vite build` 的 target 別寫 safari13，`TAURI_ENV_PLATFORM` 只有 tauri CLI 才有值。
- `shadcn-svelte init` 不帶 `--preset` 會卡在互動問答；檔案已存在時的覆寫提示可 `printf 'y\n…' |` 餵。
- RPC 模式沒有內建 trust 提示，`defaultProjectTrust` 預設 `ask` 會靜默跳過專案資源（ADR-0009）。
- flex 子項少 `min-h-0` 就破版（ADR-0007）。
- `contextUsage.percent` 壓縮後是 `null`（ADR-0005）。
