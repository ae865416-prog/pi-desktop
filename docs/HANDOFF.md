# HANDOFF

## 現在狀態

- **零程式碼**，只有需求與 ADR。`git init` 待使用者提供 repo 後由他初始化（本目錄目前不是 repo）。
- 9 份 ADR 在 `docs/adr/`，方向已定案（含 0009 的四項拍板：回收桶刪除／fail-closed＋30s／每資料夾問一次信任／工作區上鎖）。
- 瀏覽器定案：v1 只用系統瀏覽器，child webview 不實作也不加 unstable feature。
- 環境已查證：Rust 1.100.1 MSVC、VS2022 MSVC 14.44 + Win SDK、WebView2 158、Node 24.19、pi 1.8.0；缺 pnpm（可用 `corepack enable pnpm` 或 npm）。

## 下一步

1. 使用者給 repo 網址 → 初始化（`.gitignore`：`node_modules`、`dist`、`src-tauri/target`）。
2. `feat/scaffold`：照 ADR-0008 建骨架，只做到「按鈕 → Rust command → 回字串」跑通 `tauri dev`。
3. `x/rpc-bridge`：spawn `pi --mode rpc`、`prompt` 一句話到 `agent_settled` 跑通。
4. 之後才依 ADR-0009 的順序處理 `x/gate-extension` → `x/trust-flow` → `x/session-store` → `x/tier-switch`。

## 踩坑索引

- 完整清單見 `docs/adr/0009-high-risk-and-branching.md`（高危險操作、分支、驗收清單）。
- Vite 8 + shadcn-svelte 相容性未驗證 → 先 hello-world（ADR-0008 風險 1）。
- RPC 模式沒有內建 trust 提示，`defaultProjectTrust` 預設 `ask` 會靜默跳過專案資源（ADR-0009）。
- flex 子項少 `min-h-0` 就破版（ADR-0007）。
- `contextUsage.percent` 壓縮後是 `null`（ADR-0005）。
