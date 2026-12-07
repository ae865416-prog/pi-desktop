# HANDOFF

## 現在狀態

- **右欄收尾三輪全部完成，已推 `origin/main`**：
  - 右欄四件事：清單 `+N −M`、`.svelte` 檢視、右鍵五動作、opener 權限。
  - 右鍵 `onselect`→`onSelect`（bits-ui 小駝峰，寫錯完全靜默）；會話內刪檔不再 `os error 2`。
  - `PaneLauncher` 拔掉獨立 `Diff` 卡；「文件」升級成**工作區檔案總管**；右鍵抽成共用 `FileContextMenu.svelte` 套到四處清單。
  - `Command list_workspace_tree not found` ＝ exe 比前端舊（重編即好）；`Not allowed to open path` ＝ capability 只給權限沒給 scope（已補 `**`）。
- 檢查全綠：`npm run check` 0 error 0 warning、`npm run build`、`cargo build`、`cargo test` 37 passed／3 ignored。
- 右欄分頁 `kind`：`file`（檔案總管＋唯讀檢視）／`diff`／`browser`／`ops`（變更）／`git`，上限 8 頁，狀態存 `settings.rightPaneTabs`；`file` 分頁點檔走 `rightPane.openFileInTab(id, path)`（不會多開頁）。

## 下一步

1. **實機走一輪**：檔案樹長不長得出來、過濾器打字即時篩、點檔右邊開預覽、窄欄收合鈕；四處清單（目錄樹／變更／Git commit 檔案／啟動頁最近檔案）右鍵五個動作；`Shift`＋右鍵退預設選單；「用預設應用程式開啟」。
2. **刪檔情境還沒實機看**：「改既有檔後刪掉」該冒紅 `D`、點下去全紅 diff；「新建後刪掉」該完全不見。

### 技術債（照順序）

- `opener` scope 現在是 `**`，靠前端 `absoluteInWorkspace()` 擋；要收緊就在綁工作區時從 Rust 端 `app.fs_scope().allow_directory(cwd, false)` 動態加白名單（capability 的 scope 抓不到 `rpc.cwd`）。
- `file` 分頁仍是唯讀檢視器，不能在這裡編輯。
- 檔案總管換工作區不自動重掃；大 repo 首次掃描沒有進度顯示。
- 分頁沒有「全部關掉／重開上次關掉的」。
- 會話清單沒有搜尋與時間分組，`list_sessions` 直接截 50 筆；刪會話一次只能一筆。
- 信任的「稍後再問」只活到這次視窗關掉，該記進 `settings`。
- `browser` 分頁 dev server 中途掛掉要自己按重新載入。
- `docs/adr/0010-run-control.md`（送出／停止同一顆按鈕）已決定未實作。

## 踩坑

- 詳見 `docs/PITFALLS.md`（pi 就是 node 不能按名字殺、`cargo build` 存取被拒＝exe 還在跑、前端報 `Command xxx not found`＝exe 比前端舊且 `cargo test` 不算重編、opener 只給權限不給 scope 一律被擋、`openFile()` vs `openFileInTab()`、`Shift` 攔截不能放元件裡、`unifiedMergeView` 單 gutter、`.chip-row` 裁切浮層）。
- Svelte 5 `$state` 陣列：`this.tabs = next` 之後要拿 **store 裡那個 proxy** 改欄位，改剛建的 plain 物件畫面不會動。
- 決策索引 `docs/adr/`；驗收腳本 `scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
