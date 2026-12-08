# HANDOFF

## 現在狀態

- **會話清單空白的 bug 修好了（`3883591`）**：凶首是設定檔裡的 `workspace` 沉積了重複分隔符（`D:\\\\Deepseek…`），算出來的 `workspace_key()` 對不上 pi 建的會話資料夾，所以畫面一直說「這個路徑沒有 Pi 會話」，按重新整理也只是重打同一個壞路徑。現在讀設定就收斂分隔符並自己寫回（`Stored.rawWorkspace` 比到不同就 `#persist()`）、`rpc.loadSessions()` 不再把「pi 還沒綁 cwd」當成「沒有會話」（顯示「pi 還沒綁上這個資料夾」）、`refreshSessions()` 會先把 pi 叫起來再問、Rust 的 `workspace_dir()` 多了大小寫 fallback。正式版（`npx tauri build --no-bundle`）驗收：左欄 12 筆分組正常、`pi-desktop:settings` 裡的 workspace 已是 2 個反斜線。

- **右欄六項技術債全清掉了**：`file` 分頁可以真的改（CodeMirror `readOnly:false`＋「編輯」鈕切成 `contenteditable`、改到就冒 dirty 點與`儲存`鈕、`Ctrl+S` 也存）—— 寫回走新的 `write_workspace_file`（同一道 `resolve_in_workspace`、只寫已存在的檔、8 MB 上限，回 `FileWrite { path, bytes }`），存完 `rightPane.markFileSaved()` 把同一個檔的所有分頁一起換成新內容；檔案總管換成 `list_workspace_tree_stream`（邊走邊丟 `briefing-tree-progress`，前端顯示「掃描中… 已找到 N 筆」），換工作區就自動重掃並清掉展開／過濾狀態；分頁多了 `closeAll()` 與 `reopenLast()`（`MAX_CLOSED_TABS=10`、後進先出、只活在這次執行期）；會話清單 `list_sessions` 多了 `limit`（預設 200、上限 500，以前死 50）。
- **會話清單搜尋／分組／多選刪除**：超過 3 筆才冒出搜尋框（標題／id／路徑）、清單按「今天／昨天／更早」分組、`多選刪除` 進去後一鍵丟資源回收桶（`rpc.deleteSessions()`，動到正在聊的那筆就先開新會話，最後只重掃一次清單，二次確認框會把要刪的列出來）。
- **`browser` 分頁自己會回來**：dev server 中途掛掉就顯示「連不上 —— 它回來就自動重新載入」＋`馬上重試`，探測回來後 iframe 自動重載（`probe_local_url` 現在把所有解析位址都試一輪，`localhost` 先給 `::1` 而 server 只聽 v4 時不會再誤報）。
- **ADR 0010 收尾**：`/stop` 從 `Composer.svelte` 的自接指令清單與 `send()` 分支移除，停止統一走忙碌時那顆圓形鍵（`rpc.stopRun()`）；ADR 狀態改成已實作。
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

- **能力中心大改（風指定的四大模組）—— 需求、盤點、待查證全寫在 `docs/plan-capability-center.md`**，下個視窗直接從那份的〈待查證〉開始，先別寫碼：
  - 左欄重整（緊湊工作區＋全寬 `+ 新會話`、`置頂/今天/過去 7 天/更早` 分組、hover 右鍵置頂／改名／刪除、底部 `⚙️ 設定`＋`🧩 能力(N)`）。
  - 統一設定中心四分頁：自訂模型供應商（寫 `~/.pi/agent/models.json` 的 `providers`）、Skills 暴露開關（`settings.json` 的 `skills` 帶 `+`/`-` 前綴）、MCP（先確認 `pi-mcp-adapter` 跟 `-builtin:mcp` 誰在管）、擴展開關。
  - 輸入框底部 `⚡ 能力` Popover（即時開關）。
- 技術債清單清空了，其餘等風派。

## 踩坑

- 全部在 `docs/PITFALLS.md`。這輪新增三條最容易再犯的：**前端報 `Command xxx not found` ＝ exe 比源碼舊**（`cargo test` 不算重編，`cargo build` 才算）；**不要為了省事把 `opener:allow-open-path` 的 `**` 加回去**（等於讓 webview 叫系統開整顆硬碟）。
- Svelte 5 `$state` 陣列：`this.tabs = next` 之後要拿 store 裡那個 proxy 改欄位。
- 診斷「元件整個不見」：先 `curl` 那個模組看大小（dev server transform 卡住，`touch` 一下就好）。

## 索引

- 決策：`docs/adr/`；大改計畫：`docs/plan-capability-center.md`；驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
- 探針：`scripts/README.md`（`cdp.mjs` 打執行中的視窗、`probe2/3/4.mjs` 打 headless chrome）；暫存、截圖、log 一律丟 `tmp/`（不進版控）。
- 實機驗證走 CDP：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`（直接跑 exe 不生效），`/json/list` 取 target 後 `Page.captureScreenshot` 看畫面、`Runtime.evaluate` 打 invoke 驗命令。
