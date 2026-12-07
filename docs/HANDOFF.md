# HANDOFF

## 現在狀態

- **右欄收尾三輪全部完成，已推 `origin/main`**：
  - 右欄四件事：清單 `+N −M`、`.svelte` 檢視、右鍵五動作、opener 權限。
  - 右鍵 `onselect`→`onSelect`（bits-ui 小駝峰，寫錯完全靜默）；會話內刪檔不再 `os error 2`。
  - `PaneLauncher` 拔掉獨立 `Diff` 卡；「文件」升級成**工作區檔案總管**；右鍵抽成共用 `FileContextMenu.svelte` 套到四處清單。
  - `Command list_workspace_tree not found` ＝ exe 比前端舊（重編即好）；`Not allowed to open path` ＝ capability 只給權限沒給 scope（已補 `**`）。
- 檢查全綠：`npm run check` 0 error 0 warning、`npm run build`、`cargo build`、`cargo test` 41 passed／3 ignored。
- 右欄分頁 `kind`：`file`（檔案總管＋唯讀檢視）／`diff`／`browser`／`ops`（變更）／`git`，上限 8 頁，狀態存 `settings.rightPaneTabs`；`file` 分頁點檔走 `rightPane.openFileInTab(id, path)`（不會多開頁）。
- **「右側視窗點展開就整個消失」＝ dev server 卡住，不是程式碼**：vite 把 `RightPane.svelte` 編成空元件（947 bytes），畫面整欄空白、console 零錯誤。病因是檔案寫入時 watcher 沒收到變更，對那個檔 `touch` 一下就重編好了（現在 curl 回 102KB）。診斷法見 `docs/PITFALLS.md`：先 curl 那個模組看大小。實機這邊 `pi-desktop.exe` 還在跑（PID 1208，連著 dev server）—— 它會靠 HMR 接到修好的模組，沒有的話把視窗重載／重開一次。
- **外部檔案（工作區外）唯讀預覽已完成並已 push**：`/c/Users/…` 這種 Git Bash 路徑自動轉 `C:\Users\…`（`files.rs::normalize_input`／`workspacePath.ts::toWindowsPath`），解掉 `os error 3`；讀檔走 `read_external_file`＋`ExternalAllowlist`（只放本輪 `operations.all` 碰過、還真的存在的路徑）；`FileSlice` 新增 `external`，路徑列與「最近的檔案」列項都標「外部」徽章，外部檔不畫目錄樹；右鍵的複製完整路徑／檔案總管顯示／預設程式開啟都查 `externals.resolve()`。

## 下一步

1. **上下文用量與 tok/s 兩個顯示都失真，先查這個**：
   - 「上下文已用」明細裡的**系統提示詞＋工具定義永遠 0**。目前是估的：`src/lib/rpc.svelte.ts:392-411` 的 `contextBreakdown` 拿 pi 回報的總量減掉「畫面上 `items` 用 `#estimateTokens()` 加起來的量」，而 `conversation = Math.min(total, tokens)` —— 估算一旦超過總量，`system` 就直接變 0（對話訊息也因同一份粗估而不準）。`#estimateTokens()` 在 `src/lib/rpc.svelte.ts:344-353`（中文 1.6 字/token、其他 3.8 字/token 的字數推算，完全沒有算工具定義、系統提示詞、buffer）。要真的對就必須拿到 pi 那邊的分項（`data.contextUsage` 在 `src/lib/rpc.svelte.ts:1227` 只裝了總量，看 RPC 有沒有別的分項可拿）。顯示在 `src/lib/components/app/Composer.svelte:565-600`。
   - **tok/s 會跳出好幾萬的離譜值**：計法是 `src/lib/rpc.svelte.ts` 的 `modelTokens` / `modelMsLive` → `tokensPerSecond`；`docs/PITFALLS.md` 有「tok/s 要從第一個 token 起算」的原始設計，但實際上有分母過小（`modelMsLive` 沒定住）或 `modelTokens` 重複累加的嫌疑。**先錄一輪實際 RPC 事件**（`agent_start`／`timings`／`text_delta` 的時間戳與 token 增量）對照，不要憑感覺調係數。
2. **外部檔案實機驗**：重編 exe（Rust 有改）→ 開啟 `node_modules`／全域套件的檔、`/c/…` 路徑的檔能不能直接開、徽章有沒有出來、右鍵三動作在外部檔上能不能用。
3. **實機走一輪**：檔案樹長不長得出來、過濾器打字即時篩、點檔右邊開預覽、窄欄收合鈕；四處清單（目錄樹／變更／Git commit 檔案／啟動頁最近檔案）右鍵五個動作；`Shift`＋右鍵退預設選單；「用預設應用程式開啟」。
4. **刪檔情境還沒實機看**：「改既有檔後刪掉」該冒紅 `D`、點下去全紅 diff；「新建後刪掉」該完全不見。

### 技術債（照順序）

- `opener` scope 現在是 `**`，靠前端 `absoluteInWorkspace()`／`externals.resolve()` 擋；要收緊就在綁工作區時從 Rust 端 `app.fs_scope().allow_directory(cwd, false)` 動態加白名單（capability 的 scope 抓不到 `rpc.cwd`）。
- `file` 分頁仍是唯讀檢視器，不能在這裡編輯。
- 檔案總管換工作區不自動重掃；大 repo 首次掃描沒有進度顯示。
- 分頁沒有「全部關掉／重開上次關掉的」。
- 會話清單沒有搜尋與時間分組，`list_sessions` 直接截 50 筆；刪會話一次只能一筆。
- 信任的「稍後再問」只活到這次視窗關掉，該記進 `settings`。
- `browser` 分頁 dev server 中途掛掉要自己按重新載入。
- `docs/adr/0010-run-control.md`（送出／停止同一顆按鈕）已決定未實作。

## 踩坑

- 詳見 `docs/PITFALLS.md`（pi 就是 node 不能按名字殺、`cargo build` 存取被拒＝exe 還在跑、前端報 `Command xxx not found`＝exe 比前端舊且 `cargo test` 不算重編、opener 只給權限不給 scope 一律被擋、`openFile()` vs `openFileInTab()`、`Shift` 攔截不能放元件裡、`unifiedMergeView` 單 gutter、`.chip-row` 裁切浮層、元件整個不見＝dev server transform 卡住（curl 那個模組看大小））。
- Svelte 5 `$state` 陣列：`this.tabs = next` 之後要拿 **store 裡那個 proxy** 改欄位，改剛建的 plain 物件畫面不會動。
- 決策索引 `docs/adr/`；驗收腳本 `scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
- 外部檔案的允許登記表只活在這個 Rust 進程裡（重開就重來，這是故意的）；換工作區不會清掉舊的登記。
