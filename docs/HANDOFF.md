# HANDOFF

## 現在狀態

- **交接點**：`a8015e0`（功能：會話刪除／改名、專案信任、localhost 預覽、shiki、窄欄底排、exit pid 修正）與 `beee689`（文件）都已 commit，工作區乾淨、`cargo build` 過的 debug exe 是最新的；下面「下一步」五件則還沒動。
- **開程式就有工作區與模型**：`src-tauri/src/models.rs` 的 `probe_models`（短命 `pi --mode rpc --no-session -ne`）讓還沒 spawn 也能挑模型；`lib.rs` 的 `initial_workspace` 讀 `--workspace <路徑>`／`PI_DESKTOP_OPEN_DIR`，`App.svelte` 開場就 `rpc.start()`。
- **專案信任（ADR-0009）**：`src-tauri/src/trust.rs` 存 `<app_config_dir>/state.json`（**不碰** `~/.pi/agent/trust.json`），`pi` spawn 時依答案帶 `-a`／`-na`；`LeftPane.svelte` 開場沒問過就彈一次（信任／不信任／稍後再問），答完若同資料夾正在跑會重開。判斷前先看 `rpc.trustCheckedFor`，不然讀檔中會被誤判成「沒問過」而亂彈。
- **左欄會話清單（ADR-0004）**：Rust `src-tauri/src/sessions.rs` 的 `list_sessions` 掃 `~/.pi/agent/sessions/--<cwd 換字>--/*.jsonl`（頭段拿標題、**尾段 32 KB** 拿 `session_info` 名稱，不整檔吞）；`delete_session`（`trash` 丟一整套：`.jsonl.acp.json` 側車 → `<會話>/` 子代理紀錄目錄 → `.jsonl` 本體，本體排最後所以失敗還能在 UI 重試）與 `rename_session`（往檔尾接 `session_info`）都在這裡，前端 `rpc.loadSessions()`／`openSession`／`renameSession`／`deleteSession`。`--session` 只帶狀態不重播事件，接續後要打 `get_messages`（`rpc.svelte.ts` 的 `replayHistory`）。
- **`/reload`**：pi 的 `/reload` 是 TUI 專屬號令、RPC 沒這入口 → `rpc.reloadRuntime()` 改成重開 pi 子進程接同一個會話檔（歷史不丟、extension／skill 重掃）。
- **COMPOSER**：底排四顆 popover（`PopoverPanel.svelte`，一律往上長、點外面／Esc 收）＝模型、思考強度、權限三段、`/` 號令；送出鍵雙態（`rpc.streaming && !draft` → 停止鍵 → `rpc.stopRun()`）。底排是 `container-type: inline-size` 的 `.chip-row`＝`@container (max-width: 34rem)` 時只留 icon，hover／focus 才把字吐出來。
- **對話框寬度與長高**：外框 `mx-auto w-2/3`；使用者泡泡 `max-w-[85%] md:max-w-[70%]`；輸入框依內容長高，上限「`closest("main")` 高度的一半」扣底排。量高度要抓 `closest("main")`，抓 `parentElement` 會拿到 `p-3` wrapper 永遠卡 72px。
- **訊息渲染（ADR-0005）**：`src/lib/markdown.ts`（`marked` GFM + `breaks:true` → `DOMPurify.sanitize` → `{@html}`，整段字快取）；整段程式碼走 `src/lib/highlight.ts` 的 shiki——語言與主題都 `import()` 按需載、雙主題（`--shiki-light`／`--shiki-dark` 由 `.dark` 切）、超過 18 行先收起來（按「展開」那刻才算）、`IntersectionObserver` 沒進畫面不算、`(語言, 程式碼)` 快取 200 筆。
- **右欄（ADR-0006）**：`文件`／`Diff`／`瀏覽器`／`更變` 四分頁；`更變` 是 `gitChanges.svelte.ts` + `git::git_changes`／`git_diff`，點一筆直接跳 Diff。`瀏覽器` 有 `http://localhost` 直連預覽：`preview.rs` 先探一次（1.2 秒 timeout、只准本機位址），通了才掛 sandboxed iframe 並顯示「本頁沒有 Tauri IPC」，不通就講清楚原因。
- **左欄底下那條**：pi 進程狀態壓成 10px 細條（綠點／pid／啟停小按鈕／bin／session 前八碼）。
- **思考級距照模型算**：前端用模型的 `thinkingLevelMap` 依 pi-ai 規則推（含 `off`，`xhigh`／`max` 要 map 給字串）。
- **UI 偏好**：`src/lib/settings.svelte.ts`（localStorage `pi-desktop:settings`）記模型、思考強度、右欄開關、分頁、寬度。
- **視窗幾何**：`src-tauri/src/window_state.rs` 寫 `<app_config_dir>/window.json`。
- **權限三段（ADR-0003）**：`extensions/pi-desktop-gate.ts` 由 `rpc_start` 以 `-e` 掛載，級別寫 `<app_config_dir>/gate.json` 熱切換；confirm 對 write／edit 與危險 bash 彈 `ctx.ui.select`，30 秒 fail-closed。
- **GUI 不留黑窗**：`logln!` 寫 `%TEMP%\pi-desktop.log`，spawn pi 帶 `CREATE_NO_WINDOW`；關窗走 `RunEvent::ExitRequested` 收 child。
- **一鍵開發啟動**：`scripts/dev-open.cmd`（存成 **cp950**，轉 UTF-8 會讓 cmd 把中文注解當指令）——1420 沒人服務就背景起 vite（log 進 `tmp/dev.log`）再 `start` debug exe。
- 綠燈：`npm run check` 0 error、`npm run build`、`cargo fmt --check`、`cargo clippy --all-targets`、`cargo test` 32 passed（另有 3 支 `#[ignore]`，要真的要打 pi／丟回收桶時自己跑 `-- --ignored --test-threads=1`）。

## 下一步

1. 右欄拉窄（約 190px）時四個分頁標籤會直排成「文 件／瀏 覽 器」→ 給 tab 加 `whitespace-nowrap`，或窄版只留 icon。
2. 會話清單沒有搜尋與時間分組，`list_sessions` 直接截到 50 筆，久了會找不到舊會話。
3. 信任的「稍後再問」只活到這次視窗關掉為止，重開又問一次 → 該記進 `settings` 或做「這個資料夾這次不再問」。
4. `瀏覽器` 分頁沒有自動復原：dev server 中途掛掉要自己按重新載入，可以加個「連不上就 3 秒重試」。
5. 刪會話一次只能一筆，沒有多選／批次清舊會話。

## 踩坑

- 細節都在 **`docs/PITFALLS.md`**（pi 就是 node 不能按名字殺、`cargo build` 存取被拒＝exe 還在跑、舊世代 `rpc://exit` 會把新進程標成已結束、dev server 空檔快取、`window.__piDesktop` 可能是 HMR 舊實例）。
- 坑況索引：`docs/adr/0009-high-risk-and-branching.md`（決策）、`docs/adr/0008-toolchain-env.md`（工具鏈）。驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`。
