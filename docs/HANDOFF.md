# HANDOFF

## 現在狀態

- **交接點**：右欄改多分頁（分頁列可開可關、空白分頁預設一排按鈕）、**本輪文件**（逐筆操作記錄）、**Git 分頁**（提交圖＋提交詳情）三件已完成。`npm run check` 0 error、`npm run build` 綠、`cargo test` 33 passed／3 ignored。決策在 `docs/adr/0011-right-pane-tabs.md`，改了什麼查 `git log`。
- **右欄**：`rightPane.svelte.ts` 是 `PaneTab[]`（`kind` = `file`／`diff`／`browser`／`ops`／`git`／`home`，每頁自帶 `file`／`diff`／`preview` 內容槽與 `history`），`activeId` 指目前那頁，上限 8 頁（超過丟最舊的非目前頁）。分頁列在 `RightPane.svelte`（`role=tablist`、右鍵只留這個、＋ 釘在捲動區外、選中那頁自動捲進視野）。分頁隨 `settings.rightPaneTabs` 存，重開長回來、內容非同步補讀（`App.svelte` 的 `$effect` → `rightPane.fillMissing()`，等 `rpc.cwd`）。
- **本輪文件**：`operations.svelte.ts` 直接吃 `rpc.items` 的 tool 呼叫、**不去重**（同檔三次 edit 就是三列），chips `全部／寫入／編輯／讀取／編輯文件`，顏色 編輯＝amber／讀取＝green／寫入＝blue，點列展開 `toolDetails.patch` 的單欄 diff（`UnifiedDiff.svelte`，高度黏內容）。**編輯文件**那一欄是交付清單：一檔一列、`+N −M`／次數、標題列 `交付 N 個檔案`，點列直接開該檔對 HEAD 的 diff 分頁。`gitChanges.svelte.ts` 只剩「本會話動過的檔」給左欄用。
- **diff 分頁捷徑**：標題列 `FileText` 鈕（`title="開啟這個檔案"`）→ 直接跳去看該檔本體。
- **Git 分頁**：`gitGraph.svelte.ts` ＋ Rust `git_log`／`git_commit_files`／`git_sync_state`（`src-tauri/src/git.rs`）。提交圖自製字串畫 lane，refs 拆徽章；點 commit 開新分頁看該 commit 的 diff（`origin: "commit"`，不能重讀）。
- **瀏覽器分頁**：`preview_page`（srcdoc＋注入 `<base>`）與 `probe_local_url`（只放行 localhost／127.0.0.1）。`#browserTab()` 目前是瀏覽器就沿用（上下頁不會越長越多）；失敗只更新提示、**不抹掉已看到的內容**。
- **不動的底層**：pi 子進程走 `src-tauri/src/lib.rs` 的 RPC；視窗幾何是自家 `window_state.rs`（**不要**再掛 `tauri-plugin-window-state`）；權限三段 `extensions/pi-desktop-gate.ts`；一鍵啟動 `scripts/dev-open.cmd`（存 cp950）。

## 下一步

1. `file` 分頁只有讀（沒有語法高彩、沒有行內跳轉）；要編輯請從中間區的 diff 走。
2. 分頁沒有「全部關掉／重開上次關掉的」，只有單頁 X 與右鍵只留這個。
3. 會話清單沒有搜尋與時間分組，`list_sessions` 直接截到 50 筆。
4. 信任的「稍後再問」只活到這次視窗關掉，重開又問一次 → 記進 `settings`。
5. `瀏覽器` 分頁沒有自動復原：dev server 中途掛掉要自己按重新載入。
6. 刪會話一次只能一筆，沒有多選／批次清舊會話。
7. `docs/adr/0010-run-control.md`（送出／停止同一顆按鈕）仍是「已決定未實作」。

## 踩坑

- 詳見 **`docs/PITFALLS.md`**（pi 就是 node 不能按名字殺、`cargo build` 存取被拒＝exe 還在跑、舊世代 `rpc://exit`、dev server 空檔快取、`window.__piDesktop` 可能是 HMR 舊實例、`unifiedMergeView` 單 gutter、`.chip-row` 裁切浮層）。
- Svelte 5 `$state` 陣列：`this.tabs = next` 之後要拿 **store 裡那個 proxy** 去改欄位，改剛建的 plain 物件畫面不會動。
- 決策索引：`docs/adr/`（工具鏈 `0008`、高風險流程 `0009`、右欄多分頁 `0011`）。驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
