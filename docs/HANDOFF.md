# HANDOFF

## 現在狀態

- **交接點**：本輪（流體三欄 clamp 寬度、Optimistic UI 即時回饋、狀態列四顆 popover 明細、單欄 diff 改自製雙欄行號、窄視窗 Sheet 降級）已完成並 commit；`npm run check` 0 error、`npm run build`、`cargo test` 32 passed。決策寫在 `docs/adr/0006-right-pane.md`、`docs/adr/0007-layout-and-hidpi.md` 的「2026-12-06 更新」段，改了什麼查 `git log`。
- **版面**：中間訊息與輸入同一組 `w-full max-w-[clamp(680px,65vw,900px)] mx-auto px-6`（`CenterPane.svelte`／`Composer.svelte`）；左右欄寬度在 `settings.svelte.ts`（沒拖過是 clamp、拖過記 px）；`viewport.svelte.ts` 依 `innerWidth` 自動收欄（`<1180` 右、`<820` 左右改 Sheet 覆蓋、`<600` narrow、`<480` compact）。
- **對話狀態機**：`rpc.svelte.ts`（送出即貼 `pending` 佔位、`message_start` 就地補正、思考計時 `thinkStartedAt`／`thinkMs`、統計 `modelMs`／`toolMs`／`ttftSamples`／`modelTokens`）；渲染在 `MessageList.svelte`；草稿與聚焦在 `composer.svelte.ts`。
- **右欄**：`RightPane.svelte` 四分頁（文件／Diff／瀏覽器／更變），單欄 diff 是自製 `UnifiedDiff.svelte`（雙欄行號來自 `src/lib/diff.ts` 的 `parseUnifiedPatch` rows），並排還是 CodeMirror `MergeView`。
- **底排**：`PopoverPanel.svelte` 走 HTML Popover API 丟 top layer（掛在 `.chip-row` 這種 `overflow-x-auto` 容器裡用 `absolute` 會被裁掉）。
- **不動的底層**：pi 子進程走 `src-tauri/src/lib.rs` 的 RPC；視窗幾何是自家 `window_state.rs`（**不要**再掛 `tauri-plugin-window-state`）；權限三段 `extensions/pi-desktop-gate.ts`；一鍵啟動 `scripts/dev-open.cmd`（存 cp950）。

## 下一步

1. 右欄拉窄（約 190px）時四個分頁標籤會直排成「文 件／瀏 覽 器」→ tab 加 `whitespace-nowrap` 或窄版只留 icon。
2. 會話清單沒有搜尋與時間分組，`list_sessions` 直接截到 50 筆，久了會找不到舊會話。
3. 信任的「稍後再問」只活到這次視窗關掉為止，重開又問一次 → 記進 `settings` 或做「這個資料夾這次不再問」。
4. `瀏覽器` 分頁沒有自動復原：dev server 中途掛掉要自己按重新載入，可以加「連不上就 3 秒重試」。
5. 刪會話一次只能一筆，沒有多選／批次清舊會話。

## 踩坑

- 詳見 **`docs/PITFALLS.md`**（pi 就是 node 不能按名字殺、`cargo build` 存取被拒＝exe 還在跑、舊世代 `rpc://exit`、dev server 空檔快取、`window.__piDesktop` 可能是 HMR 舊實例、`unifiedMergeView` 單 gutter、`.chip-row` 裁切浮層）。
- 決策索引：`docs/adr/`（工具鏈 `0008`、高風險流程 `0009`）。驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
