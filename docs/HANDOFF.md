# HANDOFF

## 現在狀態

- **本輪（實機回報的兩個坑）已修**：① 右鍵選單五個選項點了沒反應 ＝ `ContextMenu.Item` 寫成 `onselect`（bits-ui 是 `onSelect`，寫錯大小寫完全靜默）；② 會話內已刪除的檔造成 `os error 2`。`npm run check` 0 error、`npm run build` 綠、`cargo test` 36 passed／3 ignored。
- **刪檔的三種結局**（`src/lib/operations.svelte.ts`）：`documents` 多了 `status: "deleted"`。`refreshDiskState()` 用 Rust 新命令 `workspace_paths_exist`（只回布林）問哪些交付檔還在；不在的再問 `git_diff`，拿得到刪除 patch＝**本來就有、被這一輪刪掉 → `D`（全紅 diff）**，拿不到＝**先建後刪 → 直接不顯示**。清單上不會再出現「未載入 ＋ os error 2」；選中的檔消失時檢視器自動關。
- **`git_diff` 現在讀得到刪掉的檔**：以前 `resolve_in_workspace()` 靠 `canonicalize` 擋逃逸，檔不在磁碟上就一併失敗（連刪除 patch 也拿不到）。現在退回 `src-tauri/src/git.rs` 的 `lexical_relative()`（純字串、拒 `..`、磁碟機代號不分大小寫）再請 `ls-files --error-unmatch` 確認追蹤過才放行。
- **交接點（上一輪）**：右欄四件（`+N −M`、右鍵選單、opener 權限、`.svelte` 兩層 fallback）已完成（`.svelte` 實機已確認正常）；再上一輪是右欄多分頁＋**變更**分頁＋**Git 分頁**。決策在 `docs/adr/0011-right-pane-tabs.md`、`docs/adr/0012-changes-pane.md`，改了什麼查 `git log`。
- **右欄**：`rightPane.svelte.ts` 是 `PaneTab[]`（`kind` = `file`／`diff`／`browser`／`ops`／`git`／`home`，每頁自帶 `file`／`diff`／`preview` 內容槽與 `history`），`activeId` 指目前那頁，上限 8 頁（超過丟最舊的非目前頁）。分頁列在 `RightPane.svelte`（`role=tablist`、右鍵只留這個、＋ 釘在捲動區外、選中那頁自動捲進視野）。分頁隨 `settings.rightPaneTabs` 存，重開長回來、內容非同步補讀（`App.svelte` 的 `$effect` → `rightPane.fillMissing()`，等 `rpc.cwd`）。
- **變更分頁**（`docs/adr/0012-changes-pane.md`）：`operations.svelte.ts` 把 tool 呼叫壓成**一檔一列**（同檔只留最新狀態＋累計 `+N −M`，`read` 不算），`categorizePath()` 分 `doc`（`.md/.mdx/.txt/.rst` 或路徑含 `docs/`／`specs/`／`plans/`／`handover`／`spec`／`architecture`）與 `code`。UI 全在 `ChangesPane.svelte` ＋ `changes.svelte.ts`（`open`／`path`／`mode`／`listOpen`，內文與 patch 各自快取）：兩個 `Collapsible` 清單、點一列原地開檢視器（`min(208px,40%)` 窄欄 ＋ 主內容）、`[` 收合變滿版；智慧預設 `code+modified → diff`、`doc|added → clean`（文檔走 `renderMarkdown`、程式碼走 `CodeMirror` 唯讀）。捷徑 `J/K`／`↑↓` 換檔、`V` 切換、`[` 收合、`Esc` 關閉（輸入框與 `.cm-editor` 會擋掉）。舊 `OperationLog.svelte` 已刪、`PaneTab` 的 `opId`／`opFilter` 一起移除。右欄窄於 620px 時開檢視器會自動收清單；`#makeRoom()` 拉寬有預算（`innerWidth − 280 − 480`），**不要**直接拉 `MAX_RIGHT_PANE_WIDTH`，1200px 視窗會把對話欄壓爆。diff 的比對基準是「工作區對 HEAD」：`git_diff` 空的時候 `operations.sessionPatch()` 會拿本會話的 patch 補上（`origin: "session"` ＋上方一句說明），所以 commit 完還看得到這一輪改了什麼。
- **右鍵選單**：`src/lib/components/ui/context-menu/` 是自建 wrapper（bits-ui，外面套 shadcn 樣式），`{...restProps}` 直通 primitive → **callback 用小駝峰 `onSelect`**。`ContextMenu.Trigger` 會多包一層帶 `pointer-events:auto` 的 div，列項要 `class="block"` 才不會破版。`quoteFile()` 直接走 `composer.attach()`（跟「📎 附加」同一條）；路徑一律用 `src/lib/workspacePath.ts` 的 `absoluteInWorkspace()` 驗過 `rpc.cwd` 前綴（大小寫不分、`\` 已轉 `/`），要交給系統的再過一層 `nativePath()` 換回 `\`（Explorer 對 `/select,` 挑食）。Toast 由 `src/lib/toast.svelte.ts` ＋ `Toaster.svelte`（掛在 `App.svelte` 最外層）提供。
- **diff 分頁捷徑**：標題列 `FileText` 鈕（`title="開啟這個檔案"`）→ 直接跳去看該檔本體。
- **Git 分頁**：`gitGraph.svelte.ts` ＋ Rust `git_log`／`git_commit_files`／`git_sync_state`（`src-tauri/src/git.rs`）。提交圖自製字串畫 lane，refs 拆徽章；點 commit 開新分頁看該 commit 的 diff（`origin: "commit"`，不能重讀）。
- **瀏覽器分頁**：`preview_page`（srcdoc＋注入 `<base>`）與 `probe_local_url`（只放行 localhost／127.0.0.1）。`#browserTab()` 目前是瀏覽器就沿用（上下頁不會越長越多）；失敗只更新提示、**不抹掉已看到的內容**。
- **不動的底層**：pi 子進程走 `src-tauri/src/lib.rs` 的 RPC；視窗幾何是自家 `window_state.rs`（**不要**再掛 `tauri-plugin-window-state`）；權限三段 `extensions/pi-desktop-gate.ts`；一鍵啟動 `scripts/dev-open.cmd`（存 cp950）。

## 下一步

1. **右鍵選單實機再點一輪**：`onSelect` 修好後五個動作（含 Toast）、`Shift+右鍵` 退預設選單 — 上一輪只驗到浮層會開、DOM 正確。
2. **刪檔情境還沒實機看**：找一輪「改既有檔後刪掉」與「新建後刪掉」兩種情況，確認前者清單上冒紅色 `D`、點下去是全紅 diff，後者完全不見。

**之後的技術債：**

3. `file` 分頁只有讀（沒有語法高彩、沒有行內跳轉）；要編輯請從中間區的 diff 走。（`變更` 分頁的 clean 模式已經有 CodeMirror 高彩，但那是唯讀檢視器、不是 `file` 分頁）
4. 分頁沒有「全部關掉／重開上次關掉的」，只有單頁 X 與右鍵只留這個。
5. 會話清單沒有搜尋與時間分組，`list_sessions` 直接截到 50 筆。
6. 信任的「稍後再問」只活到這次視窗關掉，重開又問一次 → 記進 `settings`。
7. `瀏覽器` 分頁沒有自動復原：dev server 中途掛掉要自己按重新載入。
8. 刪會話一次只能一筆，沒有多選／批次清舊會話。
9. `docs/adr/0010-run-control.md`（送出／停止同一顆按鈕）仍是「已決定未實作」。

## 踩坑

- 詳見 **`docs/PITFALLS.md`**（pi 就是 node 不能按名字殺、`cargo build` 存取被拒＝exe 還在跑、舊世代 `rpc://exit`、dev server 空檔快取、`window.__piDesktop` 可能是 HMR 舊實例、`unifiedMergeView` 單 gutter、`.chip-row` 裁切浮層）。
- Svelte 5 `$state` 陣列：`this.tabs = next` 之後要拿 **store 裡那個 proxy** 去改欄位，改剛建的 plain 物件畫面不會動。
- 決策索引：`docs/adr/`（工具鏈 `0008`、高風險流程 `0009`、右欄多分頁 `0011`、變更分頁 `0012`）。驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
