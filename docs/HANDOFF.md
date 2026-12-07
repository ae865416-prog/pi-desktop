# HANDOFF

## 現在狀態

- **交接點**：右欄改多分頁（分頁列可開可關、空白分頁預設一排按鈕）、**變更**分頁（文檔／程式碼雙分類＋原地檢視器）、**Git 分頁**（提交圖＋提交詳情）三件已完成。`npm run check` 0 error、`npm run build` 綠、`cargo test` 33 passed／3 ignored。決策在 `docs/adr/0011-right-pane-tabs.md`、`docs/adr/0012-changes-pane.md`，改了什麼查 `git log`。
- **右欄**：`rightPane.svelte.ts` 是 `PaneTab[]`（`kind` = `file`／`diff`／`browser`／`ops`／`git`／`home`，每頁自帶 `file`／`diff`／`preview` 內容槽與 `history`），`activeId` 指目前那頁，上限 8 頁（超過丟最舊的非目前頁）。分頁列在 `RightPane.svelte`（`role=tablist`、右鍵只留這個、＋ 釘在捲動區外、選中那頁自動捲進視野）。分頁隨 `settings.rightPaneTabs` 存，重開長回來、內容非同步補讀（`App.svelte` 的 `$effect` → `rightPane.fillMissing()`，等 `rpc.cwd`）。
- **變更分頁**（`docs/adr/0012-changes-pane.md`）：`operations.svelte.ts` 把 tool 呼叫壓成**一檔一列**（同檔只留最新狀態＋累計 `+N −M`，`read` 不算），`categorizePath()` 分 `doc`（`.md/.mdx/.txt/.rst` 或路徑含 `docs/`／`specs/`／`plans/`／`handover`／`spec`／`architecture`）與 `code`。UI 全在 `ChangesPane.svelte` ＋ `changes.svelte.ts`（`open`／`path`／`mode`／`listOpen`，內文與 patch 各自快取）：兩個 `Collapsible` 清單、點一列原地開檢視器（`min(208px,40%)` 窄欄 ＋ 主內容）、`[` 收合變滿版；智慧預設 `code+modified → diff`、`doc|added → clean`（文檔走 `renderMarkdown`、程式碼走 `CodeMirror` 唯讀）。捷徑 `J/K`／`↑↓` 換檔、`V` 切換、`[` 收合、`Esc` 關閉（輸入框與 `.cm-editor` 會擋掉）。舊 `OperationLog.svelte` 已刪、`PaneTab` 的 `opId`／`opFilter` 一起移除。右欄窄於 620px 時開檢視器會自動收清單；`#makeRoom()` 拉寬有預算（`innerWidth − 280 − 480`），**不要**直接拉 `MAX_RIGHT_PANE_WIDTH`，1200px 視窗會把對話欄壓爆。diff 的比對基準是「工作區對 HEAD」：`git_diff` 空的時候 `operations.sessionPatch()` 會拿本會話的 patch 補上（`origin: "session"` ＋上方一句說明），所以 commit 完還看得到這一輪改了什麼。
- **diff 分頁捷徑**：標題列 `FileText` 鈕（`title="開啟這個檔案"`）→ 直接跳去看該檔本體。
- **Git 分頁**：`gitGraph.svelte.ts` ＋ Rust `git_log`／`git_commit_files`／`git_sync_state`（`src-tauri/src/git.rs`）。提交圖自製字串畫 lane，refs 拆徽章；點 commit 開新分頁看該 commit 的 diff（`origin: "commit"`，不能重讀）。
- **瀏覽器分頁**：`preview_page`（srcdoc＋注入 `<base>`）與 `probe_local_url`（只放行 localhost／127.0.0.1）。`#browserTab()` 目前是瀏覽器就沿用（上下頁不會越長越多）；失敗只更新提示、**不抹掉已看到的內容**。
- **不動的底層**：pi 子進程走 `src-tauri/src/lib.rs` 的 RPC；視窗幾何是自家 `window_state.rs`（**不要**再掛 `tauri-plugin-window-state`）；權限三段 `extensions/pi-desktop-gate.ts`；一鍵啟動 `scripts/dev-open.cmd`（存 cp950）。

## 下一步

**下一個視窗先做這四件（使用者已排定順序，做完才碰下面的技術債）：**

1. **清單補 `+N −M`**：左側檔案列在 `A`／`M` 徽章左邊補累計異動行數（`text-[11px] font-mono tabular-nums`，綠加紅減，為 `0` 就不顯示、檔名 `truncate`）；檢視器頂部工具列的檔名徽章旁同步一份（清單收合時還看得到）。數字來自 `DocEntry.added`／`removed`。
2. **`.svelte` 打不開**：點 `.svelte`（例如 `RightPane.svelte`）內容區空白。查三處：Rust `read_workspace_file` 的副檔名白名單、`src/lib/codemirror.ts` 的語言對應表、`mountViewer()` 的 fallback。專案沒裝 Svelte 的 CodeMirror 語言包 → 把 `.svelte` 對到 HTML（`@codemirror/lang-html`）或 plain text，diff 與內容兩種模式都不能空白。
3. **檔案列右鍵選單**：現在跳出 WebView 預設選單（上一頁／重新整理／檢查）。用 shadcn-svelte `ContextMenu` 包住每個列項（`preventDefault`），由上而下：① 引用到對話框（`AtSign`／`Paperclip` 圖示，插 `@絕對路徑` 進輸入框並 `focus()`——**必須直接呼叫「📎 附加」按鈕那條現成函式**，路徑格式與空白處理要完全一致）→ 分隔線 → ② 在檔案總管中顯示（macOS 寫「在 Finder 中顯示」）③ 用預設應用程式開啟 → 分隔線 → ④ 複製相對路徑 ⑤ 複製完整路徑（兩個都給 Toast）。只蓋列項；`Shift + 右鍵` 與空白處保留預設行為方便除錯。
4. **Tauri opener 權限**：檢查 `src-tauri/capabilities/default.json` 有沒有 `opener:allow-reveal-item-in-dir`、`opener:allow-open-path`；「在資料夾顯示」走 `revealItemInDir`、「預設程式開啟」走 `openPath`，工作區前綴校驗（組絕對路徑前先確認在 `rpc.cwd` 底下）。

**之後的技術債：**

5. `file` 分頁只有讀（沒有語法高彩、沒有行內跳轉）；要編輯請從中間區的 diff 走。（`變更` 分頁的 clean 模式已經有 CodeMirror 高彩，但那是唯讀檢視器、不是 `file` 分頁）
6. 分頁沒有「全部關掉／重開上次關掉的」，只有單頁 X 與右鍵只留這個。
7. 會話清單沒有搜尋與時間分組，`list_sessions` 直接截到 50 筆。
8. 信任的「稍後再問」只活到這次視窗關掉，重開又問一次 → 記進 `settings`。
9. `瀏覽器` 分頁沒有自動復原：dev server 中途掛掉要自己按重新載入。
10. 刪會話一次只能一筆，沒有多選／批次清舊會話。
11. `docs/adr/0010-run-control.md`（送出／停止同一顆按鈕）仍是「已決定未實作」。

## 踩坑

- 詳見 **`docs/PITFALLS.md`**（pi 就是 node 不能按名字殺、`cargo build` 存取被拒＝exe 還在跑、舊世代 `rpc://exit`、dev server 空檔快取、`window.__piDesktop` 可能是 HMR 舊實例、`unifiedMergeView` 單 gutter、`.chip-row` 裁切浮層）。
- Svelte 5 `$state` 陣列：`this.tabs = next` 之後要拿 **store 裡那個 proxy** 去改欄位，改剛建的 plain 物件畫面不會動。
- 決策索引：`docs/adr/`（工具鏈 `0008`、高風險流程 `0009`、右欄多分頁 `0011`、變更分頁 `0012`）。驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
