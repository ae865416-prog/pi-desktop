# HANDOFF

## 現在狀態

- **`feat/scaffold` 完成**：Tauri 2.13 + Svelte 5 + Vite 8 + Tailwind 4 骨架，三欄版面（左 `w-72` / 中 `flex-1` / 右 `w-96`，全部 `min-h-0` 沒有外層捲軸），深色主題用 CSS 變數。
- IPC 已端到端驗證：前端 `invoke("ping")` → Rust `eprintln!("[ping] frontend invoked …")` 出現在 `tauri dev` 日誌，視窗標題 `Pi desktop`，視窗 1024×720 / min 800×600。
- `npm run check` 0 error 0 warning、`npm run build` 透過、`cargo check` 52s 透過。
- 圖示由 `src-tauri/icon-source.png` 以 `npx tauri icon` 產生（PIL 畫的幾何 π）。
- `feat/scaffold` 尚未合併 main；main 目前只有 docs。

## 下一步

1. `shadcn-svelte init`（風險已降低，但仍是新組合）→ `add collapsible scroll-area dialog select dropdown-menu sheet tabs tooltip`。
2. `x/rpc-bridge`：spawn `pi --mode rpc` + JSONL 收發，`prompt` 一句話到 `agent_settled`。
3. 依 ADR-0009 順序：`x/gate-extension` → `x/trust-flow` → `x/session-store` → `x/tier-switch`。

## 踩坑索引

- 完整清單見 `docs/adr/0009-high-risk-and-branching.md`；工具鏈坑見 `docs/adr/0008-toolchain-env.md`「實作後修正」。
- Vite 8 缺 `esbuild` peer 會直接 `ERR_MODULE_NOT_FOUND`（已補 `esbuild@0.28.2`）。
- TypeScript 必須 `~6.0.3`，7.x 與 `svelte-check@4.7.9` 不相容。
- `vite build` 的 target 別寫 safari13，`TAURI_ENV_PLATFORM` 只有 tauri CLI 才有值。
- RPC 模式沒有內建 trust 提示，`defaultProjectTrust` 預設 `ask` 會靜默跳過專案資源（ADR-0009）。
- flex 子項少 `min-h-0` 就破版（ADR-0007）。
- `contextUsage.percent` 壓縮後是 `null`（ADR-0005）。
