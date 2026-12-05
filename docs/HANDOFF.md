# HANDOFF

工作區乾淨，main 與 origin/main 同步。

## 現在狀態

- **開程式就有工作區與模型**：`src-tauri/src/models.rs` 的 `probe_models`（短命 `pi --mode rpc --no-session -ne`）讓還沒 spawn 也能挑模型；`lib.rs` 的 `initial_workspace` 讀 `--workspace <路徑>`／`PI_DESKTOP_OPEN_DIR`，`App.svelte` 開場就 `rpc.start()`。`Composer.svelte` 的 `/` 選單接 `get_commands`（extension／prompt template／skill）＋自接的 `/compact`、`/new`、`/stop`、`/name`。
- **思考級距照模型算**：前端用模型的 `thinkingLevelMap` 依 pi-ai 規則推（含 `off`，`xhigh`／`max` 要 map 給字串），換模型立刻正確，細節看 ADR-0002 修訂段。
- **UI 偏好**：`src/lib/settings.svelte.ts`（localStorage `pi-desktop:settings`）記模型、思考強度、右欄開關與分頁。
- **視窗幾何**：`src-tauri/src/window_state.rs` 寫 `<app_config_dir>/window.json`，`lib.rs` setup 還原；位置落不到螢幕就丟掉回 `tauri.conf.json` 預設。
- **右欄（ADR-0006）**：`文件`／`Diff`／`瀏覽器` 三分頁，Rust `read_workspace_file`（`src-tauri/src/files.rs`，canonicalize 前綴比對、2MB 截斷）與 `preview_page`（`src-tauri/src/preview.rs`，`iframe srcdoc` + `pi-file://` 子資源協定）；前端 `rightPane.svelte.ts` + `codemirror.ts`。
- **RPC 橋接**：`src-tauri/src/rpc.rs` spawn `pi --mode rpc`，事件 `rpc://record`／`rpc://stderr`／`rpc://exit`，命令 `rpc_start`／`rpc_send`／`rpc_stop`／`rpc_pid`／`rpc_set_tier`；前端 store `src/lib/rpc.svelte.ts`。
- **權限三段（ADR-0003）**：`extensions/pi-desktop-gate.ts` 由 `rpc_start` 以 `-e` 掛載，級別寫 `<app_config_dir>/gate.json` 熱切換；confirm 對 write／edit 與危險 bash 彈 `ctx.ui.select`，30 秒 fail-closed。
- **左欄變更清單（ADR-0006 延伸）**：Rust `src-tauri/src/git.rs` 的 `git_changes`／`git_diff`（`--no-optional-locks`、`CREATE_NO_WINDOW`、路徑一律過 `files::resolve_in_workspace`、未追蹤新檔在 Rust 自組 patch、上限 3000 行）；前端 `src/lib/gitChanges.svelte.ts` + `LeftPane.svelte` 的「變更」卡，點檔名 → `rightPane.showPatch()` 直接跳 Diff 分頁，不用等 agent 貼 patch。
- **UI 體感**：捲軸統一深色透明底（`src/app.css`，`.no-scrollbar` 給訊息區／思考內容）；使用者訊息泡泡不再白底；訊息區自動跟隨底部（`MessageList.svelte` 的 `follow`，往上捲就讓開）；權限三段收成**往上展開**的 `Select`（文字＝當前級別，每會話預設全開）；上下文統計改成串流中每 1.2s 輪詢 `get_session_stats`，`1000.0K` 起改顯示 `1M`（`Composer.svelte` 的 `formatTokens`）；`Composer.svelte` 顯示「第 N 輪 · 第 M 步 · 計時」（`rpc.turn`／`rpc.step`／`rpc.runStartedAt`／`rpc.lastRunMs`）。
- **GUI 不留黑窗**：`lib.rs` 的 `logln!` 把除錯訊息寫到 `%TEMP%\pi-desktop.log`（取代 `eprintln!`），`rpc.rs` spawn pi 帶 `CREATE_NO_WINDOW`；關窗走 `RunEvent::ExitRequested` 收 child。
- **一鍵開發啟動**：`scripts/dev-open.cmd`（存成 **cp950**，轉 UTF-8 會讓 cmd 把中文注解成指令）——1420 沒人服務就用 `Start-Process -WindowStyle Hidden` 背景起 vite（log 進 `tmp/dev.log`）、等 30 秒、再 `start` debug exe，最後 cmd 自己 `exit`。
- 綠燈：`npm run check` 0 error、`cargo clippy --all-targets -D warnings`、`cargo test --lib`（21 支，含 2 支 `#[ignore]` 的真 pi 探測；`git.rs` 那支會自己開臨時 repo 驗清單與 patch）。

## 下一步

1. **停止按鈕（ADR-0010，規格已寫好照抄）**：`Composer.svelte` 右下角送出鍵改成雙態 ——
   `rpc.streaming && !draft.trim()` 時變圓形停止鍵（`rounded-full size-8` + 白方塊 `size-3 rounded-[2px]`），
   按下去 `rpc.stopRun()`（送 `abort`，不是 `rpc.stop()`）；同時把 `clientCommands` 裡的 `stop`
   與 `send()` 的對應分支刪掉（`/stop` 從選單下架）。
2. `x/session-store`：左欄會話列表（掃 pi 的 sessions 目錄）、載入、資源回收桶刪除（ADR-0004）。
3. `x/trust-flow`（ADR-0009：每資料夾問一次，答案存自己的 `state.json`，絕不寫 `~/.pi/agent/trust.json`）。
4. 右欄多分頁 tab strip 與 `http://localhost` dev server 直連預覽（要先解決 Tauri IPC 注入與 CSP）。

## 踩坑

- **pi 自己就是 node**：`taskkill /F /IM node.exe` 會把 pi 一起殺掉 → 工具卡住、會話檔留孤兒 tool call。清場只准按 PID（規則在 `~/.pi/agent/AGENTS.md`）。
- **`set_model` 的回應會晚於 `get_state`**：一次把命令全灌進 RPC 會拿到切換前的模型與級距，要等 `set_model` 回完再問下一件事（ADR-0002 修訂段）。
- **pi 內建斜線號令（`/model`、`/settings`…）在 RPC 不存在**，只有 `get_commands` 那批走 `prompt`；別在 UI 列不存在的指令。
- **dev 版 exe 內建 `devUrl` `http://localhost:1420`**（`src-tauri/tauri.conf.json:8`）：直接跑 `src-tauri/target/debug/pi-desktop.exe` 前要先 `npm run dev`，否則前端沒載入、`onMount` 不跑就不會 spawn pi。
- **vite 快取會吐空的 Composer**：整個輸入框不掛上去（DOM 只剩表頭＋訊息區），檔案沒壞是 transform 快取卡住。判定 `curl -s "http://localhost:1420/src/lib/components/app/Composer.svelte" | wc -c`，正常五萬多、壞掉是 938 → `touch src/lib/components/app/Composer.svelte` 重編再 reload。
- 想看 UI 的 store：dev 時 `window.__piDesktop = { rightPane, rpc, settings }`，配 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 用 CDP 驅動與截圖（`tmp/cdp.mjs`、`tmp/cdp-reload.mjs`、`tmp/cdp-net.mjs`，tmp/ 已 ignore）。
- 其他坑況索引：`docs/adr/0009-high-risk-and-branching.md`（決策）、`docs/adr/0008-toolchain-env.md`（工具鏈）。
- 驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`（皆需 `PI_DESKTOP_PI_BIN` 等環境變數）。
