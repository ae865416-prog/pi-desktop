# HANDOFF

## 現在狀態

- **能力中心四大模組全部落地**（後端 `src-tauri/src/capabilities.rs` 9 支命令＋前端設定中心／Popover／左欄重整）。`cargo check`、`cargo test`、`svelte-check`、`npm run build` 全綠；**還沒做 CDP 實機驗收**。
- 設定中心走「直接改 pi 自己的檔案」路線：`~/.pi/agent/models.json`（`providers`）、`settings.json`（`skills` 的 `+`／`-` 前綴、`extensions`、`mcpServers`）、工作區 `.pi/*`。桌面版不另存一份，TUI 看到的就是同一份。
- 套用時機分兩種：`models.json` 改完重跑 `probe_models` 就生效；`skills`／`extensions`／`mcp.json` 沒有 RPC 熱重載（`/reload` 只在互動式 TUI 活著，`prompt` 送它不會執行）→ UI 標 `restartPending` 並給「立即重啟」。
- 左欄：工作區單行選擇器＋全寬 `+ 新會話`、`置頂／今天／過去 7 天／更早` 可摺疊分組（置頂存 `settings.pinnedSessions`）、hover 與右鍵都能置頂／改名／刪除、底部固定 `⚙️ 設定`＋`🧩 能力(N)`。
- 輸入框 `⚡ 能力 N` 是精簡開關清單（技能／MCP／擴展前 8 項），「完整設定」跳設定中心；模型選單改成按供應商分組。

## 下一步

- **實機驗收（CDP）**：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`，驗①新增供應商→測試連線→存檔→模型選單冒出該供應商分組；②`:memory` 以外的 skills 開關關掉後系統提示詞真的少了那條；③置頂重開程式還在；④右鍵選單貼邊不被裁。
- 驗收要點：`probe_models` 對自訂 `baseUrl` 的 `GET /models` 失敗時前端只給 toast，沒有重試鈕（可補）。
- 其餘等風派。

## 踩坑

- 全部在 `docs/PITFALLS.md`。這輪三條：`pi-mcp-adapter` 才是真正管 MCP 的擴展（`-builtin:mcp` 那個不碰 `mcp.json`，改它沒用）；skill 關掉的機制是 `settings.skills` 的 `-name` 前綴，不是移動檔案；`mcp.json` 段落消失了 pi 會「自動復活」（要留 `enabled:false` 才真的關）。
- 前端報 `Command xxx not found` ＝ exe 比源碼舊（`cargo test` 不算重編，`cargo build` 才算）。
- Svelte 5 `$state` 陣列：`this.tabs = next` 之後要拿 store 裡那個 proxy 改欄位。

## 索引

- 決策：`docs/adr/`；能力中心原始需求與盤點：`docs/plan-capability-center.md`。
- 驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`；探針：`scripts/README.md`。暫存、截圖、log 一律丟 `tmp/`。
- 實機驗證走 CDP：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`（直接跑 exe 不生效），`/json/list` 取 target 後 `Page.captureScreenshot` 看畫面、`Runtime.evaluate` 打 invoke 驗命令。
