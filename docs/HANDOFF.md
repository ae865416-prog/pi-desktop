# HANDOFF

## 現在狀態

- **交接點**：本輪（流體三欄 clamp 寬度、Optimistic UI 即時回饋、狀態列四顆 popover 明細、單欄 diff 改自製雙欄行號、窄視窗 Sheet 降級）已完成並 commit；`npm run check` 0 error、`npm run build`、`cargo test` 32 passed。決策寫在 `docs/adr/0006-right-pane.md`、`docs/adr/0007-layout-and-hidpi.md` 的「2026-12-06 更新」段，改了什麼查 `git log`。
- **版面**：中間訊息與輸入同一組 `w-full max-w-[clamp(680px,65vw,900px)] mx-auto px-6`（`CenterPane.svelte`／`Composer.svelte`）；左右欄寬度在 `settings.svelte.ts`（沒拖過是 clamp、拖過記 px）；`viewport.svelte.ts` 依 `innerWidth` 自動收欄（`<1180` 右、`<820` 左右改 Sheet 覆蓋、`<600` narrow、`<480` compact）。
- **對話狀態機**：`rpc.svelte.ts`（送出即貼 `pending` 佔位、`message_start` 就地補正、思考計時 `thinkStartedAt`／`thinkMs`、統計 `modelMs`／`toolMs`／`ttftSamples`／`modelTokens`）；渲染在 `MessageList.svelte`；草稿與聚焦在 `composer.svelte.ts`。
- **右欄**：`RightPane.svelte` 分頁（文件／Diff／瀏覽器／更變），單欄 diff 是自製 `UnifiedDiff.svelte`（四欄：舊行號／新行號／sign／程式碼，行號來自 `src/lib/diff.ts` 的 `parseUnifiedPatch` rows），並排還是 CodeMirror `MergeView`。
- **更變清單**：`gitChanges.svelte.ts` 是「本會話動過的檔（從 `rpc.items` 的 tool `path`／`paths` 抽）∪ `git status`」，`sessionOnly` 那種列「本會話」，點開若 `git_diff` 沒東西就用寫入當下的 `toolDetails.patch`。下一輪要改成「本輪文件」＋加 Git 分頁，見下一步。
- **底排**：`PopoverPanel.svelte` 走 HTML Popover API 丟 top layer（掛在 `.chip-row` 這種 `overflow-x-auto` 容器裡用 `absolute` 會被裁掉）。
- **不動的底層**：pi 子進程走 `src-tauri/src/lib.rs` 的 RPC；視窗幾何是自家 `window_state.rs`（**不要**再掛 `tauri-plugin-window-state`）；權限三段 `extensions/pi-desktop-gate.ts`；一鍵啟動 `scripts/dev-open.cmd`（存 cp950）。

## 下一步

1. **「更變」→「本輪文件」：改成逐筆操作記錄（照參考圖 `C:\Users\icyfirer\Desktop\新增資料夾\Screenshot_20261206_235*_*.png`）**
   - 現在是「一個檔案一列」，要改成**每一次操作一列**：讀取／寫入／編輯都要列，同一檔多次編輯就多列。
   - 每列＝`[操作] [完整路徑] [大小] [相對時間（5 小時前）]`；操作用顏色分：**編輯＝amber、讀取＝green、寫入＝blue**，路徑文字用預設色，hover 才亮。
   - 頂端一排篩選 chips：`全部 N ／ 寫入 N ／ 編輯 N ／ 讀取 N`（照圖上那四顆，選中那顆高亮）。
   - 點一列：下方（或右欄下半）開「操作詳情」——標題列 `操作 路徑 ±行數`，內容就是那次 `toolDetails.patch`／`toolArgs.content`；沒有 patch 的讀取就顯示「只顯示變更區段」的說明。
   - 資料來源：`rpc.items` 的 tool 呼叫（`read`／`write`／`edit`／`multi_edit`…）逐一保留，**不要**像現在用 Map 去重（那會把「同一檔改三次」壓成一列）。`gitChanges.sessionTouches` 改回陣列即可，`count`／badge 用「檔案數」仍要另外算。
2. **新增「Git」分頁（照參考圖 1）**：`提交圖 ＋ 提交詳情`
   - Rust 加 `git_log { workspace, limit }` → `git log --graph --decorate --date=iso -n 50 --pretty=…`，回 `{ hash, short, parents, subject, author, time, refs[] }`；`refs` 要能長出 `main`／`origin/main`／`tag: v1.0.0` 那些小徽章。
   - `git_commit_files { workspace, hash }` → `git show --name-status --format=%s <hash>`（或 `git diff-tree --no-commit-id --name-status -r <hash>`），列出該筆 commit 動了哪些檔（`M`／`A`／`D` ＋ 路徑），點檔案直接開右欄 Diff。
   - 工作區髒不髒＋`ahead`／`behind` 用 `git status -sb` ＋ `git rev-list --count origin/<branch>..HEAD`，顯示「有 N 筆還沒 push」。
   - 提交詳情面板照圖：`hash`（可複製）／作者／時間／父提交／refs 徽章／檔案清單。
3. 右欄拉窄（約 190px）時分頁標籤會直排成「文 件／瀏 覽 器」→ tab 加 `whitespace-nowrap` 或窄版只留 icon（分頁變多之後更明顯，優先級升）。
4. 會話清單沒有搜尋與時間分組，`list_sessions` 直接截到 50 筆，久了會找不到舊會話。
5. 信任的「稍後再問」只活到這次視窗關掉為止，重開又問一次 → 記進 `settings` 或做「這個資料夾這次不再問」。
6. `瀏覽器` 分頁沒有自動復原：dev server 中途掛掉要自己按重新載入，可以加「連不上就 3 秒重試」。
7. 刪會話一次只能一筆，沒有多選／批次清舊會話。

## 踩坑

- 詳見 **`docs/PITFALLS.md`**（pi 就是 node 不能按名字殺、`cargo build` 存取被拒＝exe 還在跑、舊世代 `rpc://exit`、dev server 空檔快取、`window.__piDesktop` 可能是 HMR 舊實例、`unifiedMergeView` 單 gutter、`.chip-row` 裁切浮層）。
- 決策索引：`docs/adr/`（工具鏈 `0008`、高風險流程 `0009`）。驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
