# HANDOFF

工作區乾淨，main 與 origin/main 同步。

## 現在狀態

- **視窗幾何記憶**：`src-tauri/src/window_state.rs` 把 `{x,y,width,height,maximized}` 寫到 `<app_config_dir>/window.json`，啟動在 `lib.rs` 的 `setup` 還原（`window_state::restore` + `watch`）。位置落不到任何螢幕就整份丟掉、回 `tauri.conf.json` 預設。事件節流 600ms，關窗 flush。
- **UI 偏好**：`src/lib/settings.svelte.ts`（localStorage `pi-desktop:settings`）記模型（`provider` + `id`）、思考強度、右欄開關，下次開程式自動套回去；思考強度仍是預設 `low`。
- **右欄檔案／diff／瀏覽器（ADR-0006）**：Rust `read_workspace_file(workspace, path)`（`src-tauri/src/files.rs`，canonicalize 後前綴比對、> 2MB 截斷、二進位拒絕）→ 前端 `src/lib/rightPane.svelte.ts` + `src/lib/codemirror.ts`（CodeMirror 6 唯讀、語法高亮、行號；diff 用 `@codemirror/merge` MergeView 左舊右新、捲到 `firstChangedLine`）。三顆分頁 `文件`／`Diff`／`瀏覽器`：點訊息裡的工具卡（read／write／edit）就開，`.html` 卡片標「在側邊欄預覽」、點下去切瀏覽器分頁。寬度左邊界可拖（20–28rem，中間欄同步縮放）、分頁與寬度都存在 `settings`。
- **右欄瀏覽器（ADR-0006 修訂）**：網址列不記憶任何東西（重開＝空網址＋空狀態），`http(s)` 走 `plugin-opener` 開系統瀏覽器，`javascript:`／`file:` 擋掉。本地網頁檔用 `preview_page`（`src-tauri/src/preview.rs`）拿內容 → `<base href>` + 強制 CSP 塞進 `iframe srcdoc`（`sandbox="allow-scripts allow-forms allow-modals"`），相對資源走 `pi-file://` 子資源協定（第一段 base64url 工作區根，過 `resolve_in_workspace`，逃逸 403、> 32MB 413）。`iframe src` 不能直接指 `http://pi-file.localhost`——那個 origin 會被 Tauri 當遠端而讓整頁冒 IPC 錯誤。
- **RPC 橋接**：`src-tauri/src/rpc.rs` spawn `pi --mode rpc`，JSONL 收發，事件 `rpc://record` / `rpc://stderr` / `rpc://exit`；命令 `rpc_start` / `rpc_send` / `rpc_stop` / `rpc_pid` / `rpc_set_tier`。前端 store `src/lib/rpc.svelte.ts`。
- **權限三段（ADR-0003）**：`extensions/pi-desktop-gate.ts` 由 `rpc_start` 以 `-e` 掛載，唯讀另加 `--tools read`；級別寫 `<app_config_dir>/gate.json`，`rpc_set_tier` 熱切換（下一個 tool call 生效）。三段共用 realpath 路徑閘門；confirm 對 write/edit 與危險 bash 彈 `ctx.ui.select`，30 秒沒回 fail-closed。前端：輸入框左下三顆藥丸（僅查看／確認／全開）、審批卡在輸入框上方。
- 中間欄吃真資料（訊息串流／thinking 可折疊／工具卡／上下文用量／模型與思考強度）。左欄可綁工作區、開新會話、停 pi。右欄可看檔案內容與 diff。
- **前端已拆版**：`src/App.svelte` 只剩 14 行排版殼，三欄在 `src/lib/components/app/`：`LeftPane.svelte`（工作區／進程／stderr）、`CenterPane.svelte`（標題列）、`MessageList.svelte`（訊息與思考折疊）、`Composer.svelte`（審批卡／輸入框／權限藥丸／上下文）、`RightPane.svelte`（檔案／diff 檢視）。
- **模型與思考強度**：輸入框右下兩顆下拉。清單走 `get_available_models`，切換走 `set_model`（`provider` + `modelId`），思考走 `set_thinking_level`。開會話會把上次的偏好套回來（模型清單裡沒有就跳過），**預設 `low`**（實測 `opencode-go/deepseek-v4.1-flash` 只支援 `low/high/max`）。
- 視窗預設 `1800×1100`、min `1280×800`、第一次開最大化（ADR-0007）；之後照 `window.json` 走。
- 綠燈：`npm run check` 0 error、`cargo clippy --all-targets -D warnings`、`cargo test --lib`（17 支：真 spawn pi 拿 `get_state`／gate 參數／tier 解析／視窗狀態 parse 與螢幕可達性／工作區讀檔閘門與 UTF-8 截斷）。

## 下一步

1. `x/session-store`：左欄會話列表（讀 pi 的 sessions 目錄）、載入、資源回收桶刪除（ADR-0004）。
2. `x/trust-flow`（ADR-0009：每資料夾問一次，答案存自己的 `state.json`，絕不寫 `~/.pi/agent/trust.json`）。
3. 右欄多分頁 tab strip（參考圖那種 `+` 開新分頁／分頁可關），以及 `http://localhost` dev server 直連預覽（要先想清楚 Tauri IPC 注入與 CSP）。

## 踩坑

- **pi 自己就是 node**：`taskkill /F /IM node.exe` 會把 pi 一起殺掉 → 工具卡在 0.1 秒、`Working` 凍結、會話檔留無 toolResult 的孤兒呼叫、終端機印 `PS <路徑>` 殘骸。清場只准按 PID。規則已寫進 `~/.pi/agent/AGENTS.md`「硬規則：嚴禁按映像檔名殺進程」。
- 完整坑況索引見 `docs/adr/0009-high-risk-and-branching.md`（決策）與 `docs/adr/0008-toolchain-env.md`（工具鏈，含「實作後修正」段）。
- 模型／思考強度驗收：`scripts/check-models.mjs [level]`（需 `PI_DESKTOP_PI_BIN`），打 `get_state` → `get_available_models` → `get_available_thinking_levels` → `set_thinking_level` → 再 `get_state` 確認生效。
- 權限三段驗收：`scripts/check-gate.mjs readonly|confirm|full "<prompt>" [回覆選項]`，需要 `PI_DESKTOP_PI_BIN` / `PI_DESKTOP_GATE` / `PI_DESKTOP_WORKSPACE` / `PI_DESKTOP_GATE_FILE`。
- 想看 UI 的 store：dev 時 `window.__piDesktop = { rightPane, rpc, settings }`（`src/main.ts`，正式 build 沒有）。配合 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 就能用 CDP 驅動畫面、截圖驗收。
