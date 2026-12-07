# HANDOFF

## 現在狀態

- **上下文用量分項與 tok/s 修好了，還沒實機看**（只改前端，Rust 沒動 → 不用 `cargo build`，dev server HMR 會接，覺得怪就 `location.reload()`）：
  - 分項（`src/lib/rpc.svelte.ts` 的 `contextBreakdown`）不再拿畫面字數反推，改成「系統提示詞＋工具定義拿 pi 給的原文估（`get_messages` 的 `sections`／`toolsAdded`），對話是扣完的差額」。三格都可能顯示「—」（新會話還沒跑第一輪），但不會再編一個 0 出來。
  - tok/s 的真凶是 token 基準永遠停在 0（`send()` 先把 `runStartedAt` 佔走，`agent_start` 的 `runStartedAt === null` 判斷就永不成立）→ 每輪 token 變成整場累計。實測同一份 runtime log：舊算法 27,420 tok/s，新算法 90 tok/s（整場 54～110 合理）。現在 `send()` 與 `agent_start` 都無條件重抓基準，`agent_settled` 結算幂等，基準比累計大（換會話）時自動歸零。
  - 檢查：`npm run check` 0 error 0 warning、`npm run build` 過。
- **右欄收尾三輪全部完成，已推 `origin/main`**：
  - 右欄四件事：清單 `+N −M`、`.svelte` 檢視、右鍵五動作、opener 權限。
  - 右鍵 `onselect`→`onSelect`（bits-ui 小駝峰，寫錯完全靜默）；會話內刪檔不再 `os error 2`。
  - `PaneLauncher` 拔掉獨立 `Diff` 卡；「文件」升級成**工作區檔案總管**；右鍵抽成共用 `FileContextMenu.svelte` 套到四處清單。
  - `Command list_workspace_tree not found` ＝ exe 比前端舊（重編即好）；`Not allowed to open path` ＝ capability 只給權限沒給 scope（已補 `**`）。
- **中欄標題列接上會話標題**：`CenterPane.svelte` 的 `sessionTitle` 拿 `rpc.sessionFile`（pi 在 `agent_start` 回報的那顆檔）去 `rpc.sessions` 對，不用 `sessionPath`（`/new` 之後它還指著舊檔）。長標題靠 `min-w-0 flex-1 truncate` 收、右邊「待命」徽章 `shrink-0`＋`whitespace-nowrap`，不然會各自搶寬度把「待命」壓成直排兩行。
- 右欄分頁 `kind`：`file`（檔案總管＋唯讀檢視）／`diff`／`browser`／`ops`（變更）／`git`，上限 8 頁，狀態存 `settings.rightPaneTabs`；`file` 分頁點檔走 `rightPane.openFileInTab(id, path)`（不會多開頁）。
- **「右側視窗點展開就整個消失」＝ dev server 卡住，不是程式碼**：vite 把 `RightPane.svelte` 編成空元件（947 bytes），畫面整欄空白、console 零錯誤。病因是檔案寫入時 watcher 沒收到變更，對那個檔 `touch` 一下就重編好了（現在 curl 回 102KB）。診斷法見 `docs/PITFALLS.md`：先 curl 那個模組看大小。實機這邊 `pi-desktop.exe` 還在跑（PID 1208，連著 dev server）—— 它會靠 HMR 接到修好的模組，沒有的話把視窗重載／重開一次。
- **外部檔案（工作區外）唯讀預覽已完成並已 push**：`/c/Users/…` 這種 Git Bash 路徑自動轉 `C:\Users\…`（`files.rs::normalize_input`／`workspacePath.ts::toWindowsPath`），解掉 `os error 3`；讀檔走 `read_external_file`＋`ExternalAllowlist`（只放本輪 `operations.all` 碰過、還真的存在的路徑）；`FileSlice` 新增 `external`，路徑列與「最近的檔案」列項都標「外部」徽章，外部檔不畫目錄樹；右鍵的複製完整路徑／檔案總管顯示／預設程式開啟都查 `externals.resolve()`。

## 下一步

1. **實機看這兩格**：跑一輪後點「上下文」，看系統提示詞／工具定義／對話三格是不是合理（總量不變、系統提示詞約 3～4k、工具定義約 9～10k、對話是差額），順便確認速度不會再跳好幾萬。
2. **外部檔案實機驗（exe 已重編）**：`read_external_file`／`register_external_paths` 原本不在二進位裡（exe 21:19、源碼 21:42）才會噴 `Command read_external_file not found`、右鍵又說檔沒登記。現在重編完 → 開 `node_modules`／全域套件的檔、`/c/…` 路徑的檔看能不能直接開，右鍵五動作跟「外部」徽章一起驗（右鍵落空會自己補登記一次）。
3. **實機走一輪（已走一半）**：已驗 → 檔案樹 285 筆長得出來、過濾框、點檔開唯讀預覽（`54 行 · 1.5 KB`）、右鍵五動作（引用到對話框／在檔案總管中顯示／用預設應用程式開啟／複製相對路徑／複製完整路徑）、狀態列三顆 chip（`9.4%` 上下文、`12 輪 · 11 步`、`36.1M · 98%` 累計＋快取命中）。還沒驗：右欄 `diff`／`ops`／`git` 分頁、`Shift`＋右鍵退預設選單、「用預設應用程式開啟」真的叫得動、批次審批卡。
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
