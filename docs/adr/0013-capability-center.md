# 0013 能力中心：直接改 pi 的設定檔，不另存一份

- 狀態：已決定，已實作
- 日期：2026-12-06

## 背景

桌面版要能管模型供應商、Skills、MCP、擴展。第一直覺是在 GUI 自己的 `state.json`
再存一份「桌面版設定」，畫面讀那一份，要用的時候再同步給 pi。

但這個專案的核心情境是：**同一個 `~/.pi/agent` 同時被 TUI 與桌面版使用**。
兩份設定一定有一天會對不上——改了 GUI 但 TUI 還是舊的，或反過來。
而且 pi 重啟之後只看檔案，GUI 那份快取再漂亮也沒用。

第二個問題是「即時生效」。使用者期待開關一按就生效，但查證結果是：
`models.json` 改完重跑 `probe_models` 就有新模型，而 `skills`／`extensions`／`mcp.json`
**沒有任何 RPC 熱重載**（`/reload` 只在互動式 TUI 裡活著，走 `prompt` 送它不會執行）。

## 決策

1. **單一真相：直接讀寫 pi 的設定檔**（`src-tauri/src/capabilities.rs`）。
   - `~/.pi/agent/models.json` 的 `providers`（名稱／`baseUrl`／`api`／`apiKey`／`models`）
   - `~/.pi/agent/settings.json` 的 `skills`（`+name`／`-name` 前綴）、`extensions`（`-id` 停用）、`mcpServers`
   - 工作區層級的 `.pi/*` 同格式，project 勝過 user
   桌面版自己的 `state.json` 只放純顯示偏好（置頂、欄寬、分頁），不存放在任何能力設定。
2. **金鑰只回末四碼**：`ProviderInfo` 帶 `hasKey`／`keyHint`，金鑰本體不過 IPC、不進前端 store；
   編輯時留空＝不改，要清掉必須明確按「清除金鑰」（`ProviderInput.clearKey`）。
   寫回時用 `\n` 保留原本的 JSON 排版風格，不要把整份設定壓成一行。
3. **誠實標示套用時機**：改 `skills`／`extensions`／`mcp.json` 之後 store 設 `restartPending`，
   UI 出一條「要重啟 pi 才會生效」＋「立即重啟」（`rpc.start()`）。不假裝已經生效。
4. **一個設定中心，多個入口**：`Dialog` 左側導覽四分頁，開關狀態放 `capabilities` store
   （`openCenter(tab)`），因為入口有三個（左欄 `⚙️`、左欄 `🧩`、輸入框 `⚡` 的「完整設定」）。
   輸入框旁的 `⚡` 只做精簡開關清單，欄位編輯一律回設定中心——不要在 Popover 裡長出第二套編輯器。

## 後果

- 好處：TUI 與桌面版看到同一份設定；沒有同步邏輯、沒有「哪份才是對的」。
- 代價：GUI 的任何寫入都是**直接動使用者檔案**，所以寫入前一定先讀回、只改目標鍵，
  未知鍵原封不動（`serde_json::Value` 進出，不轉成強型別 struct）。
- 代價：`skills`／`extensions`／`mcp` 的開關一定伴隨一次 pi 重啟，正在跑的會話會被中斷——
  所以 UI 把重啟做成使用者按了才發生，不自動重啟。
- MCP 的「關掉就不暴露工具」用 `mcp.json` 的 `enabled: false`／`hidden: true`，
  **不要用刪段落**：pi 對已知預設項目會自動復活。
