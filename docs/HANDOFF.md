# HANDOFF

## 現在狀態

- **分頁獨立視窗（detach／dock）全部完成，實機驗過**（規格：`docs/plan-detached-windows.md`）。
  - 後端 `src-tauri/src/windows.rs`：`WindowRegistry`／`DockTarget`／`DockTracker`＋ `detach_session`（**必須 async**）／`dock_session`／`list_detached`／`focus_detached`／`set_tab_strip_rect`。
  - 拉出去＝**越線即刻生視窗**：離開分頁列 28px（或游標出視窗）就 `detach_session{follow:true}`，建好 60ms 後另一條執行緒叫 `start_dragging()` 把拖曳交給 OS（零延遲，沒有判斷緩衝）。
  - 拉回去＝**游標＋左鍵放開**：`spawn_dock_watcher` 10ms 輪詢 `GetCursorPos`／`GetAsyncKeyState`，熱區＝主視窗頂部 80 CSS px（左右各 24），游標進就亮綠框、`down→up` 立刻合併。
  - 前端：`windows.ts`／`windowShell.ts`／`DetachedWindow.svelte`（`main.ts` 動態分殼）／`sessions.attachDetached`→`RpcStore.attachRunning`（接管既有進程，**不**呼叫 `rpc_open_session`）。
  - 生命週期：分頁 ✕＝殺進程；detach／dock／**關掉獨立視窗（OS 的 X）**都不動進程；只有獨立視窗那顆「關閉」按鈕會連進程一起收。實測 pid 全程不變。
  - **幾何記憶**：`window_state.rs` 多存一份 `detached.json`，鍵是本會話的 `sessionFile`（`detach_session` 的 `memoryKey`），拖到哪、開多大都記住（Moved／Resized 節流 600ms 寫檔）；dock 與關分頁都**不清**，靠 24 筆上限汰舊。
  - **重啟還原**：`settings.openTabs[].detached` ＋ `sessions.parkedIds`；開程式 `restoreDetached()` 最多自動擺回 2 颗（位置從 `detached.json` 回來），其餘留 ghost 等點——跟「不要一次 spawn 一堆 pi」的規則一致。
  - **獨立視窗切換會話**：頂部「切換」選單（`src/lib/tabsSync.ts` 廣播分頁清單＋`rpc_pool_status`）。選到主視窗那顆＝先 detach 它、再 `dock_session` 自己（進程都不重開）；選到別的獨立視窗＝把那顆叫到前景。
  - **分頁互動（Chrome 模型）**：水平拖曳＝即時排序（**對稱門檻**：往右跨右側分頁的 25% 就換（`SORT_CROSS_RIGHT`），往左要退進左側分頁的 75%（`SORT_CROSS_LEFT`）；兩條規則在 `src/lib/tabOrder.ts`，vitest 顧著。其他分頁 `animate:flip` 150ms 擠開；拖曳中不出現任何文字框）。**垂直 28px** 或游標出視窗就**零延遲**外移。
  - **拉回合併改 Chrome 式插槽**：Rust 的 `dock://preview` 帶 `cursorX`／`scale`，主視窗算出缺口位置並留一個分頁寬的空位（`data-dock-slot`），放開按那個位置插回去（`pendingDockIndex` → `insertVisibleAt`），不再一律塞最右邊。
  - **不做「拖到別的獨立視窗互換」**：那隻手勢跟「越線即彈窗」互斥，已整組移除（前端、Rust `window_at`／`hand_off_to`、探針都清掉）。
  - **新視窗不閃白**：`WebviewWindowBuilder::background_color(24,24,27)`。
  - **剛拉出不會被誤吸回**：`DOCK_COOLDOWN` 500ms 內不參與吸附（`is_dragging_window` 直接 false）。
  - **標題一致**：獨立視窗標題＝主視窗分頁標題（會話名 → 工作區資料夾名 → #n 編號），靠 `tabs://request` 主動要清單；不再是 `Pi desktop — s1`。
- **正式版 exe 已驗過**（`scripts/release-probe.mjs` 的 `smoke`／`ui`／`geometry`／`switch` 全綠）：pid 全程不變、detached 視窗能生能收能 render、幾何能還原尺寸、切換會話不重開進程。拖曳手感人工驗過。
  - 改完功能**一定要重編再驗**（`npx tauri build --no-bundle`）；exe 被自己開著就編不動，換 `CARGO_TARGET_DIR` 編到旁邊。其餘坑在 `docs/PITFALLS.md`「驗收環境」。
- 多工作區並行（六期＋第 7 輪補強）已在 `main`；同時最多 6 顆會話，上限前端先擋。
- 能力中心、對話多媒體、權限四段（`DEFAULT_TIER = "unrestricted"`）都已完成。決策在 `docs/adr/`，規格在 `docs/plan-*.md`。
- 驗證現況：`cargo test` **89 passed**（**0 warning**）、`npm test`（vitest）23 passed、`npm run check` 0 error／0 warning、`npm run build` 綠；`release-probe` 的 `smoke`／`ui`／`geometry`／`switch` 全綠；CDP 合成手勢驗過「往右 20% 不換、30% 換」、「往左 80% 不換、70% 換」、「垂直 28px 後 125ms 內視窗建好」、「`window_at` 命令已不存在」。手感已人工驗過。
- **三項收尾（12/12）**：
  - 前端單元測試接入 vitest 5（`npm test`）：純邏輯集中在 `src/lib/tabOrder.ts`（排序門檻／插槽／標題編號），`SessionTabs.svelte` 與 `sessions.moveTab`／`insertVisibleAt` 都改呼叫它，23 條測試顧著。
  - 供應商清單每列可「測連線」（`testProvider` 傳空金鑰＝後端撈已存的），失敗就地變「重試」、綠字顯示 `/models` 數量。
  - 獨立視窗多一顆「關閉」（二次確認 3 秒）→ `close_detached_session`：先 registry 移除、再殺進程、destroy 視窗、`dock://closed` 叫主視窗收分頁。OS 的 X 仍等於 dock。
  - 執行期工具快照補 `description`（gate 寫、`RuntimeTool` 帶進工具頁），`ctx_*` 不再是空說明。
  - **實機還沒點過**：獨立視窗「關閉」按鈕的 UI（後端命令已實測：detach → `close_detached_session` → 視窗消失、pool 清空）。按下去噴 `command close_detached_session not found` ＝ 跑的 exe 比前端舊，重開 dev 讓 cargo 重編就好（前端已改成中文提示）。
- **分頁標題跟左欄對不上（已修，且加了防回歸）**：
  - 真兇：`tabLabels` 吃 `title`，但傳進去的是 `RpcStore`（欄位叫 `sessionTitle`）。
    optional 欄位讓 TS 静静放行，執行期永遠 undefined → 只剩「工作區名 + #2 #3」。
    現在 `TabLabelInput.title` 改成**必填**，傳錯型別就會編譯失敗。
  - `utils.ts` 新增 `samePath`（不分大小寫、`/` 與 `\` 視為同一份），`rpcSession` 補標題與 `#syncTitleFromList` 都改用它。
  - `sessions.hydrateTitles()`：分頁一有動静（400ms 去抖）就用 `list_sessions` 把缺的標題補回來，
    休眠分頁與剛 spawn 的會話都蓋（只補空的，不蓋使用者改過的）。
  - 實機驗證：在臨時工作區造 3 顆假會話，把它們塞進 `openTabs` 選原 → 三類分頁都顯示真標題；
    `vitest` 29 passed（`utils.test.ts` 5 條＋`tabOrder` 24）。
- **規則面板（agentrule）上線，實機驗過**：左欄底部 `[規則]` → 設定中心第六頁。
  - 後端 `src-tauri/src/agentrule.rs`：`read_agent_rule`／`set_agent_rule_enabled`／`add_agent_rule`／`remove_agent_rule`，直接讀寫 `~/.pi/agent/agentrule-state.json`（保留不認識的欄位，只動 `enabled`／`candidates`），只認 agent 目錄**直下**的 `.md`。
  - 前端 `agentRule.svelte.ts`／`RulesTab.svelte`／`RulePickerDialog.svelte`：清單勾選／移除、新增規則（dialog 預設停在 agent 目錄）、「替換規則」開關、簡短用法說明。
  - **RPC 模式的關鍵**：擴展的 TUI overlay 在 `--mode rpc` 不存在（`ctx.mode !== "tui"`），所以問答搬到 GUI；選擇用 `rpc_open_session{rulePick}` → Rust 設 `PI_DESKTOP_AGENTRULE_PICK` → 擴展在 `session_start` 讀走並 `recordPick()`。沒有競態（不靠共用 pending 檔）。
  - 實機證據：選 `sasa.md` 的新會話 jsonl 有 `custom:agentrule.pick`、full prompt 內「莎莎」1 筆「奈奈」0 筆；按「用預設」的新會話沒有 pick entry、「奈奈」1 筆——**注入確實走 `contextFiles` 換檔**。
  - 改了全域檔 `~/.pi/agent/extensions/agentrule.ts`（只動 `session_start` 的 mode 分支），備份在 `tmp/agentrule.ts.bak`。

## 下一步

- 沒有排定的；其餘等風派。
- 已取消：多螢幕／混 DPI 驗證（只風自己用，環境固定，不做）。

## 踩坑

- 全部在 `docs/PITFALLS.md`。近五條：**幾何記憶的鍵不能用 `sessionId`（每次啟動重編）**、**兩個 exe 同時開會撞 WebView2（`0x8007139F`），驗收要獨立 `WEBVIEW2_USER_DATA_FOLDER`**、**`cargo build --release` 編出來的不是正式版（會載 `localhost:1420`）**、**`detachedIds` 與 `parkedIds` 不能混用**、**同步 command 裡 `WebviewWindowBuilder::build()` 會死鎖（改 `async fn`）**。

## 索引

- 決策：`docs/adr/`；規格：`docs/plan-capability-center.md`／`plan-media-dragdrop.md`／`plan-multi-workspace.md`／**`plan-detached-windows.md`**；`docs/agentrule.md`（規則擴展的原理與限制）。
- 驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`；探針清單：`scripts/README.md`。暫存、截圖、log 一律丟 `tmp/`。
- 實機驗證走 CDP：dev 用 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`，**release exe 同樣吃這個環境變數**；`node scripts/cdp.mjs '<js>'`。dev 版看 `window.__pi`，release 版沒有（tree-shake），改直呼 `__TAURI_INTERNALS__.invoke`。
