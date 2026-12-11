# HANDOFF

## 現在狀態

- **多工作區並行：六期＋後續補強全部完成，已合進 `main`（`9fb9d22`）**。
  - 後端：`RpcPool(HashMap<String, SessionRuntime>)` 取代全域單顆；`rpc_open_session`／`rpc_close_session`／`rpc_pool_status`，`MAX_SESSIONS = 6`；事件改成帶 `sessionId` 的 `rpc://session-record|stderr|exit`（舊裸 payload 只剩 legacy 會話在發）；每顆進程自己的 gate 檔 `<app config>/gates/<id>-<hash8>.json`。
  - 前端：原 `rpc.svelte.ts` 整份搬成 `rpcSession.svelte.ts` 的 `class RpcStore`（**一顆會話一個實例**，items／統計／兩顆計時器／operations／changes／composer 都是實例欄位）；新增 `sessions.svelte.ts`（`Map`＋`activeId`＋`order`，`openWorkspace`／`activate`／`close`）與 `active.ts`（零 import 插槽，`bindActiveSession`／`proxyFor`）；`rpc`／`operations`／`changes`／`composer` 四個 facade 同名不動，讀寫都轉到 active 那一顆，所以幾十個元件的 import 一行都沒改。
  - 驗證：`cargo test` 75 passed、`svelte-check` 0 errors、`npm run build` 綠；CDP 實機驗過分層（兩顆會話各自的 pi sessionId／inactive 不污染 active／changes 分開／關掉後 pid 消失）。
  - 第 3〜6 期：`WorkspaceTree.svelte`（工作區樹）＋`workspaceSessions.svelte.ts`（按工作區快取的會話清單）、`SessionTabs.svelte`（≥ 2 顆才出現，`opened` 圖的不含空殼）、`sessionStatus.ts`＋`StatusDot.svelte`（琥珀呼吸／亮綠／灰）、`sound.svelte.ts`（Web Audio 880→1320Hz）＋`settings.soundEnabled` 與標題列喇叭開關。
  - 整體驗收：三個工作區同時各跑一輪真的模型（pid 15956／14772／15548），各寫出 `note.txt`（c／a／b）互不串線、`operations.documents` 各自累積；全關後 pool 回空。release exe 跑起來後真的再 spawn 一顆 `pi.exe`。
  - 開發期有 `window.__pi = { rpc, sessions, settings, sound, workspaceSessions }`（只 `import.meta.env.DEV`），CDP 驗收直接看每顆會話的狀態。
- 分支 `feat/multi-workspace` 已 `--no-ff` 合回 `main`；後續補強直接接在 `main` 上。
- **原生拖曳已由風實測通過**（`.png`／`.mp4` 虛線遮罩會出現），這條從待驗清單移除。
- **對話區多媒體互動＋視覺微調已完成並 CDP 實機驗收**：貼圖／拖入的圖只進「待發送縮圖列」不進打字框（送出時才把 `@路徑` 接在訊息尾巴），氣泡裡的長路徑會被 `stripImagePaths()` 拔掉（只貼圖則整川氣泡不出），agent 訊息裡的 `tmp/x.png` 或絕對路徑會經 `media.confirmed()` 確認存在後也畫縮圖，縮圖與燈箱大圖都有專屬右鍵選單（`ImageContextMenu.svelte`）。
- 多媒體的關鍵決定：① `tauri.conf.json` 開 `app.security.assetProtocol`（`enable: true`、`scope: ["**"]`），前端一律走 `media.src()`。② 貼圖落地是新 Rust 命令 `save_pasted_image`（`files.rs`），工作區在就寫 `<workspace>/tmp/`。③ 使用者訊息靠 `imagePathsInText()`（只認 `@路徑` 與整行絕對路徑），agent 訊息靠 `imagePathsInAgentText()`（多認反引號內的相對路徑，**畫之前先問存在性**）。④ 燈箱是「緊貼圖片的置中卡片」：檔名列 → 圖 → 膠囊工具列全部 `gap-3` 相鄰，圖 `max-h-[calc(100vh-140px)] max-w-[90vw]`（不要改回釘螢幕邊角，4K 150% 下會被拉開 500px 黑邊）。
- **只有「原生拖曳」沒實測**：`onDragDropEvent` 的 enter/over/leave/drop 無法用 JS 模擬，只做了程式碼檢視（`src/lib/components/app/Composer.svelte:377` 那組監聽有 `unlisten()`，`dragDropEnabled` 走 Tauri 預設 true）。虛線遮罩要人手從檔案總管拖一次才看得到。
- **能力中心的「Agent 工具」清單現在有執行期真相**：gate extension 在 `session_start` 用 `pi.getAllTools()` ＋ `getActiveTools()` 寫 `agent_dir/runtime-tools.json`，`tools.rs` 拿它對帳（`runtimeLoaded`／`runtimeActive`），ToolsTab 顯示「執行期／未宣告／未載入」徽章與快照時間，並多一區「只在執行期出現」（`ctx_*`、`bg_wait`、`compact`… 靜態掃不到的）。實測：lite 的 `Agent`／`StopAgent`／`MessageAgent`／`AgentStatus`／`Workflow` 正確標成未載入，runtime-only 補上 16 支。快照是**該次 pi 啟動**的真相，沒掛 gate（TUI）就不會更新。
- **影片附件要看三種形態**：`VideoThumb`（第一格）／`Lightbox` 用 `<video controls>` 而不是 `<img>`（以前一律 `<img>`，點 mp4 → onerror → `markMissing()`，縮圖直接消失被當成「影片不存在」）。影片解不開就退回預設程式開，**不要**標 missing。
- **實測陷阱**：dev server 給模組帶 `?t=<ts>`，CDP 裡 `import('/src/lib/composer.svelte.ts')` 會拿到**另一個 module instance**，改 store 看起來完全沒反應、媒體 store 也空。要驗就從 `fetch('/src/lib/components/app/Composer.svelte')` 的原始碼抓帶 `?t` 的 import URL，或走真實 UI 事件（對 textarea dispatch 帶 `DataTransfer` 的 `ClipboardEvent('paste')`）。
- **新增元件後元件完全沒渲染？先 `touch` 再試**：`VideoThumb.svelte` 剛寫完時 Vite 回的編譯結果是「legacy 模式 + 空 render」（整份 template 消失，只噴一行警告都沒有），`touch` 檔案後重編就正常。判斷方式：`curl http://localhost:1420/src/lib/…/X.svelte | head -25`，看到 `$.legacy_api()` 與空 render 就是中這條。
- **`asset://` 的圖／影片不可當 canvas 來源**：`drawImage()` 之後 `toDataURL()` 一定拋 `SecurityError: Tainted canvases may not be exported`（`asset.localhost` 跟頁面不同 origin）。要先用 `fetch()` 抓成 blob、再 `URL.createObjectURL()` 給 `<video>`／canvas，畫完 revoke。
- 附件三態（`src/lib/components/app/`）：`AttachmentGrid`（1 張大圖 / 2–4 兩欄 / 5+ 三欄）→ `ImageThumb`（圖）／`VideoThumb`（抓第一格，先抓 blob 再畫 canvas）／`AttachmentChip`（pdf、office、壓縮檔畫圖示＋檔名）。偵測集中在 `media.svelte.ts` 的 `MEDIA_ALT` 一條表，`mediaPathsInText()`／`mediaPathsInAgentText()`／`stripMediaPaths()` 都吃它。
- 設定中心走「直接改 pi 自己的檔案」路線：`~/.pi/agent/models.json`（`providers`）、`settings.json`（`skills` 的 `+`／`-` 前綴、`extensions`、`mcpServers`、`packages`、`defaultTools`）、工作區 `.pi/*`。桌面版不另存一份，TUI 看到的就是同一份。
- 套用時機：`models.json` 改完重跑 `probe_models` 就生效；`skills`／`extensions`／`mcp.json` 沒有 RPC 熱重載 → UI 標 `restartPending` 並給「立即重啟」。
- 權限四段（ADR-0003 已修訂）：`僅查看`／`確認`／`僅工作區`／`完全權限`；`DEFAULT_TIER = "unrestricted"`，`src/lib/tiers.ts` 的 `tierKey()` 會 normalize 路徑（`\`→`/`、磁碟機大寫、其餘小寫），新舊會話共用同一套 key。

## 下一步

- **六期全完成**（`docs/plan-multi-workspace.md` 分期 0〜6）＋**風後來補的兩個觀感修正（已落地）**：
  - 點左側任何既有會話 → **開一顆新的 pi 並估一個分頁**（`sessions.openSessionIn`），不再重啟手上那顆；同一個會話檔已經開著就只切回分頁。
  - 分頁標題改成「會話標題前 12 字」（未對話的新會話用「新會話」，撞名補 `#2`），不再只秀工作區名。
  - 實機驗：點兩個舊會話→兩顆 pi（pid 12620／12268）＋兩個帶標題分頁；再點回第一個→pool 不變只切分頁；`+`→「新會話」，送第一句後標題即時更新。
- **第 7 輪（合進 `main` 後）全部做完**：
  - 分頁還原：`settings.openTabs`／`activeTab` 記住分頁（位置、會話檔、標題）；重開程式擺回來但**不一次 spawn 六顆** —— 只有上次看的那顆起，其餘是休眠分頁，點到才接續（`sessions.activate()` → `#wake()`）。
  - `sessions.reconcilePool()`：重載 webview 時 Rust 池還活著、前端 key 又從 `s1` 數 —— 先叫 Rust 收掉不屬於自己的進程，不然舊 `s1` 的事件會串到新的休眠分頁。
  - 6 個上限**前端先擋**（`MAX_SESSIONS`＋`atCapacity`），第 7 個直接 toast「最多同時 6 個會話，先關一個再開」，不會先 spawn 才看到後端錯誤。
  - 舊 legacy 路徑全拔：Rust 的 `rpc_start`／`rpc_stop`／裸 payload 事件／`gate_file_path`／`legacy` 參數，只剩帶 `sessionId` 的那套。
  - 分頁列：拖曳排序（`sessions.moveTab`）、中鍵關閉、右鍵（關閉這個／關閉其他／關閉全部）。
  - 分頁標題會跟 pi 同步（跑完一輪 `loadSessions()` 後用 `#syncTitleFromList()` 回寫）。
  - `probe_models` 失敗時模型位置變一顆「重試模型清單」按鈕。
  - 窄視窗（700px）驗過分頁列：6 個分頁橫向滾動、標題截斷、不破版。
- **等風點頭才合回 `main`**（分支 `feat/multi-workspace`）；合之前記得 `git log main..feat/multi-workspace` 自己看一次。
- **`runtime-tools.json` 現在是「每顆會話一份」且會在 `agent_start`／`agent_settled` 也寫**：
  位置 `<app config>/runtime-tools/<id>-<hash8>.json`（由 `PI_DESKTOP_RUNTIME_FILE` 指定），
  Rust 讀「最新寫入的那份」，新位置沒東西才退回舊位置（`<app config>/runtime-tools.json`、
  `~/.pi/agent/runtime-tools.json`），**不跟舊檔比時間**（不然升上來後會被舊快照卡住）。
  之前 GUI 一直看到舊快照的真因：extension 寫在 `gates/` 旁邊、Rust 讀 `agent_dir`，兩邊根本不同檔。
- **工具頁有誠實的退路**：沒快照 → 「還沒有執行期快照」＋「重讀」＋（pi 沒跑時）「啟動 pi 並取快照」；
  有快照但 pi 沒跑 → 「pi 沒在跑，快照不會更新」＋「重讀」／「啟動 pi 並刷新」；
  快照超過 30 分也提醒。沒綁工作區時直接寫「先在左欄挑一個工作區」。
- **`readonly` 現在會自動重啟 pi**：`--tools read` 只在 spawn 那一刻生效，光改 gate 檔收不掉工具宣告。
  `setTier` 進出 readonly 就重啟一次（串流中就只在狀態列提醒「跑完再切一次」）。
  實測：切 readonly → pid 換、`active` 只剩 `["read"]`；切回 full → `active` 回到 27。
- **下一個任務（尚未動工）：分頁拖出成獨立視窗／拖回合併**。規格、現況盤點、多視窗同步方案與踩坑全在 `docs/plan-detached-windows.md`，下一個視窗直接從那份的分期 0 開工（先補 `capabilities/default.json` 的 `detached-*`，不然新視窗 invoke 全被擋）。
- 其餘等風派。

## 踩坑

- 全部在 `docs/PITFALLS.md`。近幾條：pi 的 stderr 只 append，UI 無條件顯示會永遠卡住（要噪音過濾＋時間戳）；`models.json` 的模型條目可以是字串，改欄位前要先升成物件；`samplingParams` 只對 OpenAI 相容 API 生效；`bind:open` 到 store 的 `$state` 成員會靜默失效（Dialog 不渲染也不報錯，改 `open=` ＋ `onOpenChange`）。
- 前端報 `Command xxx not found` ＝ exe 比源碼舊（`cargo test` 不算重編，`cargo build` 才算；改 `tauri.conf.json` 也要重編，config 是編譯期嵌進去的）。
- 改了 `.svelte.ts` 後 dev 有時吐舊模組（檔案監聽漏事件）→ `touch` 一下該檔再 reload 就好，不要急著懷疑程式碼。

## 索引

- 決策：`docs/adr/`；能力中心原始需求與盤點：`docs/plan-capability-center.md`；多媒體規格：`docs/plan-media-dragdrop.md`；多工作區並行架構：`docs/plan-multi-workspace.md`；**分頁獨立視窗（下一個任務）：`docs/plan-detached-windows.md`**。
- 驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`；探針：`scripts/README.md`。暫存、截圖、log 一律丟 `tmp/`。
- 實機驗證走 CDP：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`（直接跑 exe 不生效），`node scripts/cdp.mjs '<js>'` 跑 `Runtime.evaluate`；前端狀態直接看 `window.__pi`（`sessions.all` 每顆的 key／workspace／running／pid／items、`sessions.activeId`）。
- 正式版 exe：`npx tauri build --no-bundle`（產物 `src-tauri/target/release/pi-desktop.exe`）。
