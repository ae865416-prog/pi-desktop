# HANDOFF

## 現在狀態

- **分頁獨立視窗（detach／dock）全部完成，實機驗過**（規格：`docs/plan-detached-windows.md`）。
  - 後端 `src-tauri/src/windows.rs`：`WindowRegistry`／`DockTarget`／`DockTracker`＋ `detach_session`（**必須 async**）／`dock_session`／`list_detached`／`focus_detached`／`set_tab_strip_rect`。
  - 拉出去＝**越線即刻生視窗**：離開分頁列 28px（或游標出視窗）就 `detach_session{follow:true}`，建好 90ms 後另一條執行緒叫 `start_dragging()` 把拖曳交給 OS。
  - 拉回去＝**游標＋左鍵放開**：`spawn_dock_watcher` 10ms 輪詢 `GetCursorPos`／`GetAsyncKeyState`，熱區＝主視窗頂部 80 CSS px（左右各 24），游標進就亮綠框、`down→up` 立刻合併。
  - 前端：`windows.ts`／`windowShell.ts`／`DetachedWindow.svelte`（`main.ts` 動態分殼）／`sessions.attachDetached`→`RpcStore.attachRunning`（接管既有進程，**不**呼叫 `rpc_open_session`）。
  - 生命週期：分頁 ✕＝殺進程；detach／dock／關掉獨立視窗**都不動進程**。實測 pid 全程不變。
  - **幾何記憶**：`window_state.rs` 多存一份 `detached.json`，鍵是本會話的 `sessionFile`（`detach_session` 的 `memoryKey`），拖到哪、開多大都記住（Moved／Resized 節流 600ms 寫檔）；dock 與關分頁都**不清**，靠 24 筆上限汰舊。
  - **重啟還原**：`settings.openTabs[].detached` ＋ `sessions.parkedIds`；開程式 `restoreDetached()` 最多自動擺回 2 颗（位置從 `detached.json` 回來），其餘留 ghost 等點——跟「不要一次 spawn 一堆 pi」的規則一致。
  - **獨立視窗切換會話**：頂部「切換」選單（`src/lib/tabsSync.ts` 廣播分頁清單＋`rpc_pool_status`）。選到主視窗那顆＝先 detach 它、再 `dock_session` 自己（進程都不重開）；選到別的獨立視窗＝把那顆叫到前景。
- **正式版 exe 已驗過**（`scripts/release-probe.mjs` 的 `smoke`／`ui`／`geometry`／`switch` 全綠）：pid 全程不變、detached 視窗能生能收能 render、幾何能還原尺寸、切換會話不重開進程。拖曳手感人工驗過。
  - 改完功能**一定要重編再驗**（`npx tauri build --no-bundle`）；exe 被自己開著就編不動，換 `CARGO_TARGET_DIR` 編到旁邊。其餘坑在 `docs/PITFALLS.md`「驗收環境」。
- 多工作區並行（六期＋第 7 輪補強）已在 `main`；同時最多 6 顆會話，上限前端先擋。
- 能力中心、對話多媒體、權限四段（`DEFAULT_TIER = "unrestricted"`）都已完成。決策在 `docs/adr/`，規格在 `docs/plan-*.md`。
- 驗證現況：`cargo test` 85 passed、`npm run check` 0 error／0 warning、`npm run build` 綠。

## 下一步

1. **多螢幕／混 DPI 未驗**：只在單螢幕 150%（4K）測過；`fit_inside`、幾何還原的 `is_reachable` 與熱區換算的跨螢幕行為要再看。
2. **跨視窗拖曳分頁**：現在獨立視窗只能在「切換」選單裡換會話；把主視窗的分頁**直接拖進**獨立視窗還沒做。
3. 小的收尾：合併回分頁時的分頁高亮動畫、`start_dragging` 前那 90ms 空窗（可壓到 60ms）、detached 視窗沒有 `core:window:allow-close`（前端不能自己關視窗，只能走 `dock_session`）、detached 視窗標題還是 `Pi desktop — s1` 而不是會話標題。
- 其餘等風派。

## 踩坑

- 全部在 `docs/PITFALLS.md`。近五條：**幾何記憶的鍵不能用 `sessionId`（每次啟動重編）**、**兩個 exe 同時開會撞 WebView2（`0x8007139F`），驗收要獨立 `WEBVIEW2_USER_DATA_FOLDER`**、**`cargo build --release` 編出來的不是正式版（會載 `localhost:1420`）**、**`detachedIds` 與 `parkedIds` 不能混用**、**同步 command 裡 `WebviewWindowBuilder::build()` 會死鎖（改 `async fn`）**。

## 索引

- 決策：`docs/adr/`；規格：`docs/plan-capability-center.md`／`plan-media-dragdrop.md`／`plan-multi-workspace.md`／**`plan-detached-windows.md`**。
- 驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`；探針清單：`scripts/README.md`。暫存、截圖、log 一律丟 `tmp/`。
- 實機驗證走 CDP：dev 用 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`，**release exe 同樣吃這個環境變數**；`node scripts/cdp.mjs '<js>'`。dev 版看 `window.__pi`，release 版沒有（tree-shake），改直呼 `__TAURI_INTERNALS__.invoke`。
