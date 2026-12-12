# HANDOFF

## 現在狀態

- **分頁獨立視窗（detach／dock）全部完成，實機驗過**（規格：`docs/plan-detached-windows.md`）。
  - 後端 `src-tauri/src/windows.rs`：`WindowRegistry`／`DockTarget`／`DockTracker`＋ `detach_session`（**必須 async**）／`dock_session`／`list_detached`／`focus_detached`／`set_tab_strip_rect`。
  - 拉出去＝**越線即刻生視窗**：離開分頁列 28px（或游標出視窗）就 `detach_session{follow:true}`，建好 60ms 後另一條執行緒叫 `start_dragging()` 把拖曳交給 OS（零延遲，沒有判斷緩衝）。
  - 拉回去＝**游標＋左鍵放開**：`spawn_dock_watcher` 10ms 輪詢 `GetCursorPos`／`GetAsyncKeyState`，熱區＝主視窗頂部 80 CSS px（左右各 24），游標進就亮綠框、`down→up` 立刻合併。
  - 前端：`windows.ts`／`windowShell.ts`／`DetachedWindow.svelte`（`main.ts` 動態分殼）／`sessions.attachDetached`→`RpcStore.attachRunning`（接管既有進程，**不**呼叫 `rpc_open_session`）。
  - 生命週期：分頁 ✕＝殺進程；detach／dock／關掉獨立視窗**都不動進程**。實測 pid 全程不變。
  - **幾何記憶**：`window_state.rs` 多存一份 `detached.json`，鍵是本會話的 `sessionFile`（`detach_session` 的 `memoryKey`），拖到哪、開多大都記住（Moved／Resized 節流 600ms 寫檔）；dock 與關分頁都**不清**，靠 24 筆上限汰舊。
  - **重啟還原**：`settings.openTabs[].detached` ＋ `sessions.parkedIds`；開程式 `restoreDetached()` 最多自動擺回 2 颗（位置從 `detached.json` 回來），其餘留 ghost 等點——跟「不要一次 spawn 一堆 pi」的規則一致。
  - **獨立視窗切換會話**：頂部「切換」選單（`src/lib/tabsSync.ts` 廣播分頁清單＋`rpc_pool_status`）。選到主視窗那顆＝先 detach 它、再 `dock_session` 自己（進程都不重開）；選到別的獨立視窗＝把那顆叫到前景。
  - **分頁互動（Chrome 模型）**：水平拖曳＝即時排序（**對稱門檻**：往右跨右側分頁的 25% 就換（`SORT_CROSS_RIGHT`），往左要退進左側分頁的 75%（`SORT_CROSS_LEFT`）；其他分頁 `animate:flip` 150ms 擠開；拖曳中不出現任何文字框）。**垂直 28px** 或游標出視窗就**零延遲**外移。
  - **拉回合併改 Chrome 式插槽**：Rust 的 `dock://preview` 帶 `cursorX`／`scale`，主視窗算出缺口位置並留一個分頁寬的空位（`data-dock-slot`），放開按那個位置插回去（`pendingDockIndex` → `insertVisibleAt`），不再一律塞最右邊。
  - **不做「拖到別的獨立視窗互換」**：那隻手勢跟「越線即彈窗」互斥，已整組移除（前端、Rust `window_at`／`hand_off_to`、探針都清掉）。
  - **新視窗不閃白**：`WebviewWindowBuilder::background_color(24,24,27)`。
  - **剛拉出不會被誤吸回**：`DOCK_COOLDOWN` 500ms 內不參與吸附（`is_dragging_window` 直接 false）。
  - **標題一致**：獨立視窗標題＝主視窗分頁標題（會話名 → 工作區資料夾名 → #n 編號），靠 `tabs://request` 主動要清單；不再是 `Pi desktop — s1`。
- **正式版 exe 已驗過**（`scripts/release-probe.mjs` 的 `smoke`／`ui`／`geometry`／`switch` 全綠）：pid 全程不變、detached 視窗能生能收能 render、幾何能還原尺寸、切換會話不重開進程。拖曳手感人工驗過。
  - 改完功能**一定要重編再驗**（`npx tauri build --no-bundle`）；exe 被自己開著就編不動，換 `CARGO_TARGET_DIR` 編到旁邊。其餘坑在 `docs/PITFALLS.md`「驗收環境」。
- 多工作區並行（六期＋第 7 輪補強）已在 `main`；同時最多 6 顆會話，上限前端先擋。
- 能力中心、對話多媒體、權限四段（`DEFAULT_TIER = "unrestricted"`）都已完成。決策在 `docs/adr/`，規格在 `docs/plan-*.md`。
- 驗證現況：`cargo test` 86 passed（**0 warning**）、`npm run check` 0 error／0 warning、`npm run build` 綠；`release-probe` 的 `smoke`／`ui`／`geometry`／`switch` 全綠；CDP 合成手勢驗過「往右 20% 不換、30% 換」、「往左 80% 不換、70% 換」、「垂直 28px 後 125ms 內視窗建好」、「`window_at` 命令已不存在」。手感已人工驗過。

## 下一步

1. **前端單元測試（vitest）**：目前 86 條測試全在 Rust；`moveTab`／`insertVisibleAt`／排序門檻（`SORT_CROSS_RIGHT`／`LEFT`）／分頁標題編號只有 CDP 合成手勢驗過，沒有回歸測試。
2. **能力中心兩個舊缺口**（`docs/plan-capability-center.md`）：模型供應商的測試連線沒有重試鈕（`Composer` 那邊有）；工具掃描抓不到執行期註冊的工具（`ctx_*`／`web_search`）。
3. **獨立視窗缺「關閉並收掉進程」入口**：`core:window:allow-close` 已補進 capabilities 但 UI 沒用到；現在只能「合併回主視窗」或按 OS 的 X（X 等同 dock，不殺進程）。
- 已取消：多螢幕／混 DPI 驗證（只風自己用，環境固定，不做）。

## 踩坑

- 全部在 `docs/PITFALLS.md`。近五條：**幾何記憶的鍵不能用 `sessionId`（每次啟動重編）**、**兩個 exe 同時開會撞 WebView2（`0x8007139F`），驗收要獨立 `WEBVIEW2_USER_DATA_FOLDER`**、**`cargo build --release` 編出來的不是正式版（會載 `localhost:1420`）**、**`detachedIds` 與 `parkedIds` 不能混用**、**同步 command 裡 `WebviewWindowBuilder::build()` 會死鎖（改 `async fn`）**。

## 索引

- 決策：`docs/adr/`；規格：`docs/plan-capability-center.md`／`plan-media-dragdrop.md`／`plan-multi-workspace.md`／**`plan-detached-windows.md`**。
- 驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`；探針清單：`scripts/README.md`。暫存、截圖、log 一律丟 `tmp/`。
- 實機驗證走 CDP：dev 用 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`，**release exe 同樣吃這個環境變數**；`node scripts/cdp.mjs '<js>'`。dev 版看 `window.__pi`，release 版沒有（tree-shake），改直呼 `__TAURI_INTERNALS__.invoke`。
