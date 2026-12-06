# HANDOFF

## 現在狀態

- **開程式就有工作區與模型**：`src-tauri/src/models.rs` 的 `probe_models`（短命 `pi --mode rpc --no-session -ne`）讓還沒 spawn 也能挑模型；`lib.rs` 的 `initial_workspace` 讀 `--workspace <路徑>`／`PI_DESKTOP_OPEN_DIR`，`App.svelte` 開場就 `rpc.start()`。
- **左欄會話清單（ADR-0004）**：Rust `src-tauri/src/sessions.rs` 的 `list_sessions` 直接掃 `~/.pi/agent/sessions/--<cwd 換字>--/*.jsonl`（只讀前幾十列取標題，不整檔吞）；前端 `rpc.loadSessions()`／`rpc.openSession(path)`。`--session` 只帶狀態不會重播事件，所以接續後要打 `get_messages`（`rpc.svelte.ts` 的 `replayHistory`）才看得到歷史。
- **`/reload`**：pi 的 `/reload` 是 TUI 專屬號令、RPC 沒這入口 → `rpc.reloadRuntime()` 改成重開 pi 子進程接同一個會話檔（歷史不丟、extension／skill 重掃）。
- **COMPOSER**：`Composer.svelte` 底排四顆 popover（`PopoverPanel.svelte`，一律往上長、點外面／Esc 收）＝模型、思考強度、權限三段、`/` 號令；送出鍵雙態（`rpc.streaming && !draft` → 圓形停止鍵 → `rpc.stopRun()` 送 `abort`）。號令選單混 `get_commands`（extension／prompt template／skill）＋自接的 `/compact`、`/new`、`/name`、`/reload`。
- **對話框寬度與長高**：外框 `mx-auto w-2/3`（現在寬度的 2/3，實測 859/1288，1/3 時底排會擠成三行所以退掉）；輸入框依內容長高，上限「`closest("main")` 高度的一半」扣底排，超過就自己出捲軸，清空縮回 40px（兩行），視窗 resize 會重算。量高度要抓 `closest("main")`，抓 `parentElement` 會拿到 `p-3` wrapper 永遠卡 72px。
- **訊息渲染（ADR-0005）**：`src/lib/markdown.ts`（`marked` GFM + `breaks:true` → `DOMPurify.sanitize` → `{@html}`，同段文字有快取，串流不重算）；樣式在 `src/app.css` 的 `.markdown`——行內程式碼是深色小方塊（`foreground 9%` + 細邊框 + mono 0.9em），整段程式碼更深底可橫捲。
- **右欄（ADR-0006）**：`文件`／`Diff`／`瀏覽器`／`更變` 四分頁；`更變` 是原左欄那張卡搬過來（`gitChanges.svelte.ts` + `git::git_changes`／`git_diff`，未追蹤新檔在 Rust 自組 patch、上限 3000 行），點一筆直接跳 Diff。拖曳界線 14–120rem。
- **左欄底下那條**：pi 進程狀態壓成 10px 細條（綠點／pid／啟停小按鈕／bin／session 前八碼），不吃滾動區空間。
- **思考級距照模型算**：前端用模型的 `thinkingLevelMap` 依 pi-ai 規則推（含 `off`，`xhigh`／`max` 要 map 給字串），換模型立刻正確（ADR-0002 修訂段）。
- **UI 偏好**：`src/lib/settings.svelte.ts`（localStorage `pi-desktop:settings`）記模型、思考強度、右欄開關、分頁、寬度。
- **視窗幾何**：`src-tauri/src/window_state.rs` 寫 `<app_config_dir>/window.json`，`lib.rs` setup 還原；位置落不到螢幕就回 `tauri.conf.json` 預設。
- **RPC 橋接**：`src-tauri/src/rpc.rs` spawn `pi --mode rpc`，事件 `rpc://record`／`rpc://stderr`／`rpc://exit`，命令 `rpc_start`／`rpc_send`／`rpc_stop`／`rpc_pid`／`rpc_set_tier`；前端 store `src/lib/rpc.svelte.ts`。
- **權限三段（ADR-0003）**：`extensions/pi-desktop-gate.ts` 由 `rpc_start` 以 `-e` 掛載，級別寫 `<app_config_dir>/gate.json` 熱切換；confirm 對 write／edit 與危險 bash 彈 `ctx.ui.select`，30 秒 fail-closed。
- **GUI 不留黑窗**：`logln!` 寫 `%TEMP%\pi-desktop.log`，spawn pi 帶 `CREATE_NO_WINDOW`；關窗走 `RunEvent::ExitRequested` 收 child。
- **一鍵開發啟動**：`scripts/dev-open.cmd`（存成 **cp950**，轉 UTF-8 會讓 cmd 把中文注解當指令）——1420 沒人服務就背景起 vite（log 進 `tmp/dev.log`）再 `start` debug exe。
- 綠燈：`npm run check` 0 error、`cargo clippy --all-targets -D warnings`、`cargo test --lib`。

## 下一步

1. 會話資源回收桶刪除與改名（ADR-0004 尾巴）：目前只能接續，不能刪不能改標題。
2. `x/trust-flow`（ADR-0009：每資料夾問一次，答案存自己的 `state.json`，絕不寫 `~/.pi/agent/trust.json`）。
3. 右欄 `http://localhost` dev server 直連預覽（要先解決 Tauri IPC 注入與 CSP）。
4. 窄欄的底排：右欄拉開、中間剩不到 700px 時「上下文字／0 輪·0 步／模型名」會擠成兩行 → 窄版只留 icon（hover 出字）。
5. 使用者訊息泡泡現在 `max-w-[85%]` 偏寬，長指令會頂到右邊界。
6. 整段程式碼還沒上 shiki 高亮（ADR-0005 有規則：展開才算＋快取）。

## 踩坑

- **pi 自己就是 node**：`taskkill /F /IM node.exe` 會把 pi 一起殺 → 工具卡住、會話檔留孤兒 tool call。清場只准按 PID。
- **`set_model` 回應晚於 `get_state`**：命令別一次全灌進 RPC，要等 `set_model` 回完再問下一件事（ADR-0002 修訂段）。
- **pi 內建斜線號令（`/model`、`/settings`…）在 RPC 不存在**，只有 `get_commands` 那批走 `prompt`；別在 UI 列不存在的指令（`/reload` 是自己接的）。
- **dev 版 exe 內建 `devUrl` `http://localhost:1420`**（`src-tauri/tauri.conf.json:8`）：直接跑 `src-tauri/target/debug/pi-desktop.exe` 前要先 `npm run dev`，否則前端沒載入、不會 spawn pi。
- **dev server 會把「空的 Composer」留在快取**：編輯 `Composer.svelte` 當下 vite 可能在寫入中途讀到空檔，把編譯結果（空元件）存進無 query 的那個 key，之後視窗就沒有輸入框。判定 `curl -s "http://localhost:1420/src/lib/components/app/Composer.svelte" | wc -c`（938 = 壞、十萬多 = 好；加 `?t=1` 一定正常，所以要看無參數那個）→ `touch` 該檔等 4 秒再 reload 就會好。改完 `.svelte` 後建議先確認一次再跟人家說「開好了」。
- 想看 UI 的 store：dev 時 `window.__piDesktop = { rightPane, rpc, settings, gitChanges }`，配 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 用 CDP 截圖（`tmp/cdp.mjs` 等，tmp/ 已 ignore）。
- 坑況索引：`docs/adr/0009-high-risk-and-branching.md`（決策）、`docs/adr/0008-toolchain-env.md`（工具鏈）。驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
