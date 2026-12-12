# HANDOFF

## 現在狀態

- **分頁獨立視窗（detach／dock）全部完成，實機驗過**（規格：`docs/plan-detached-windows.md`）。
  - 後端 `src-tauri/src/windows.rs`：`WindowRegistry`／`DockTarget`／`DockTracker`＋ `detach_session`（**必須 async**）／`dock_session`／`list_detached`／`focus_detached`／`set_tab_strip_rect`。
  - 拉出去＝**越線即刻生視窗**：離開分頁列 28px（或游標出視窗）就 `detach_session{follow:true}`，建好 90ms 後另一條執行緒叫 `start_dragging()` 把拖曳交給 OS。
  - 拉回去＝**游標＋左鍵放開**：`spawn_dock_watcher` 10ms 輪詢 `GetCursorPos`／`GetAsyncKeyState`，熱區＝主視窗頂部 80 CSS px（左右各 24），游標進就亮綠框、`down→up` 立刻合併。
  - 前端：`windows.ts`／`windowShell.ts`／`DetachedWindow.svelte`（`main.ts` 動態分殼）／`sessions.attachDetached`→`RpcStore.attachRunning`（接管既有進程，**不**呼叫 `rpc_open_session`）。
  - 生命週期：分頁 ✕＝殺進程；detach／dock／關掉獨立視窗**都不動進程**。實測 pid 全程不變。
- 多工作區並行（六期＋第 7 輪補強）已在 `main`；同時最多 6 顆會話，上限前端先擋。
- 能力中心、對話多媒體、權限四段（`DEFAULT_TIER = "unrestricted"`）都已完成。決策在 `docs/adr/`，規格在 `docs/plan-*.md`。
- 驗證現況：`cargo test` 83 passed、`npm run check` 0 error／0 warning、`npm run build` 綠。

## 下一步

1. **正式版 exe 實機驗**：`npx tauri build --no-bundle`（產物 `src-tauri/target/release/pi-desktop.exe`）。dev 一直是綠的，release 沒跑過。
2. **獨立視窗的幾何與還原**：目前 `window_state.rs` 只服務 `main`。要做的話＝detached 視窗記自己的位置尺寸，app 重啟後把 detached 視窗擺回來（現在重啟只會回到主視窗分頁列，`attachDetached` 找不到進程就顯示「回主視窗重開」）。
3. **detached 視窗缺分頁操作**：它只有一顆會話，沒分頁列 —— 不能把別的分頁拖進來、也不能在 detach 視窗之間切換，只能回主視窗做。
4. **多螢幕／混 DPI 未驗**：只在單螢幕 150%（4K）測過；`fit_inside` 與熱區換算的跨螢幕行為要再看。
5. 小的收尾：合併回分頁時的分頁高亮動畫、`start_dragging` 前那 90ms 空窗（可壓到 60ms）、detached 視窗沒有 `core:window:allow-close`（前端不能自己關視窗，只能走 `dock_session`）。
- 其餘等風派。

## 踩坑

- 全部在 `docs/PITFALLS.md`。近五條：**同步 command 裡 `WebviewWindowBuilder::build()` 會死鎖（改 `async fn`）**、**獨立視窗載到 `App.svelte` 會把同一顆 pi 重開**、停靠判定要看**游標**而且新視窗要**先種進 `DockTracker`**、拖曳一定要 `setPointerCapture`（甩出 webview 才不斷）、**別用視窗標題掃描關窗**（會抓到終端機）。

## 索引

- 決策：`docs/adr/`；規格：`docs/plan-capability-center.md`／`plan-media-dragdrop.md`／`plan-multi-workspace.md`／**`plan-detached-windows.md`**。
- 驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`；探針清單：`scripts/README.md`。暫存、截圖、log 一律丟 `tmp/`。
- 實機驗證走 CDP：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`（直接跑 exe 不生效），`node scripts/cdp.mjs '<js>'`；前端狀態看 `window.__pi`（`sessions.all`／`sessions.detachedIds`／`sessions.activeId`）。
