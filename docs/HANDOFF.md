# HANDOFF

## 現在狀態

- **上下文分項＋tok/s 已修好（只動前端，HMR 就會接）**：分項不再拿畫面字數反推 —— 系統提示詞與工具定義取 pi 回的原文（`get_messages` 的 `sections`／`toolsAdded`），對話是扣完的差額；tok/s 的真凶是 token 基準永遠停在 0（`send()` 先把 `runStartedAt` 佔走，`agent_start` 的 `runStartedAt === null` 判斷永不成立）導致每輪都拿整場累計去除，現在 `send()`／`agent_start` 都無條件重抓基準、`agent_settled` 結算幂等。同一份 log 舊算法 27,420 tok/s → 新算法 90 tok/s。
- **右欄整套實機驗完了**：工作區檔案總管（285 筆、過濾框）、點檔開唯讀預覽（`54 行 · 1.5 KB`）、右鍵五動作、狀態列三顆 chip、`diff`／`ops`／`git` 分頁、`Shift`＋右鍵退預設選單、「用預設應用程式開啟」實際叫得動。外部檔（`/c/…` → `C:\…`）走 `read_external_file`＋`ExternalAllowlist`，只認本輪碰過的路徑，路徑列與「最近的檔案」標「外部」徽章。
- **opener 的 `**` scope 收掉了**：`capabilities/default.json` 只留 `opener:default`；「在檔案總管中顯示」「用預設應用程式開啟」改走 `files.rs` 的 `reveal_in_file_manager`／`open_with_default_app`，共用 `authorize_system_target()`（工作區內走 `resolve_in_workspace`，外面必須是登記過的外部檔）。前端 `FileContextMenu.svelte` 收斂成 `systemAction()`。
- **中欄標題列接上會話標題**：`CenterPane.svelte` 的 `sessionTitle` 拿 `rpc.sessionFile` 去 `rpc.sessions` 對（不用 `sessionPath` —— `/new` 之後它還指著舊檔）；長標題 `min-w-0 flex-1 truncate`、「待命」徽章 `shrink-0`，否則會被壓成直排兩行。
- **對話區智慧貼底**：`MessageList.svelte` 用 `ResizeObserver` 盯內層高度（串流時訊息數不變、高度一直長，盯 `items` 會漏），`isAtBottom` 只在距離 ≤ 48px 時跟，自己造成的捲動用 `autoScrolling` 擋掉；往上翻時底部冒「回到底部」鈕；使用者自己送訊息無條件貼底。
- 右欄分頁 `kind`：`file`（檔案總管＋唯讀檢視）／`diff`／`browser`／`ops`（變更）／`git`，上限 8 頁，狀態存 `settings.rightPaneTabs`；`file` 分頁點檔走 `rightPane.openFileInTab(id, path)`。
- **「稍後再問」活過關程式了**：存 `settings.trustSnoozed`（localStorage，按路徑比、忽略大小寫與分隔符），彈窗條件多一條 `settings.isTrustSnoozed(cwd)`；真的答了才 `clearTrustSnooze()`。實機驗過：跳過後重載不再彈、換資料夾照彈、答完徽章變「已信任專案資源」。
- **交接那兩項實機驗完了**：上下文明細三格合得起來（系統 ~3.6k／工具 ~9.2k／對話差額 ~5.2k，總和 18.0k ≈ pi 回報 18.1k，視窗 1M），速度 30～53 tok/s 不再跳幾萬。刪檔情境在臨時 git repo 驗：「改既有檔後刪掉」清單冒紅 `D`、點下去全紅 diff（`1 - one`／`2 - two`／`3 - three`），「新建後刪掉」整個不出現。
- **「變更」清單的行數不再騙人**：`operations.documents` 遇到 `status === "deleted"` 就把 `added`／`removed` 歸零（那兩個只是檔案「生前」被改了幾行），清單與「整輪交付」標題列的 `+N −N` 都改成 `> 0` 才顯示 —— 只刪檔的那一輪，標題列不會再冒 `+0 −0`。

## 下一步

1. 技術債照順序往下推（`file` 分頁還只是唯讀檢視器）。

### 技術債（照順序）

- `file` 分頁仍是唯讀檢視器，不能在這裡編輯。
- 檔案總管換工作區不自動重掃；大 repo 首次掃描沒有進度顯示。
- 分頁沒有「全部關掉／重開上次關掉的」。
- 會話清單沒有搜尋與時間分組，`list_sessions` 直接截 50 筆；刪會話一次只能一筆。
- `browser` 分頁 dev server 中途掛掉要自己按重新載入。
- `docs/adr/0010-run-control.md`（送出／停止同一顆按鈕）已決定未實作。

## 踩坑

- 全部在 `docs/PITFALLS.md`。這輪新增兩條最容易再犯的：**前端報 `Command xxx not found` ＝ exe 比源碼舊**（`cargo test` 不算重編，`cargo build` 才算）；**不要為了省事把 `opener:allow-open-path` 的 `**` 加回去**（等於讓 webview 叫系統開整顆硬碟）。
- Svelte 5 `$state` 陣列：`this.tabs = next` 之後要拿 store 裡那個 proxy 改欄位。
- 診斷「元件整個不見」：先 `curl` 那個模組看大小（dev server transform 卡住，`touch` 一下就好）。

## 索引

- 決策：`docs/adr/`；驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
- 實機驗證走 CDP：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`（直接跑 exe 不生效），`/json/list` 取 target 後 `Page.captureScreenshot` 看畫面、`Runtime.evaluate` 打 invoke 驗命令。
