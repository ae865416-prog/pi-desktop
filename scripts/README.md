# scripts/

驗收與探針用的腳本。全部都是「為了一次驗一件事」寫的，但留下來比每次重寫快。

## 對執行中的視窗（要開 `--remote-debugging-port`）

- `cdp.mjs '<js 表達式>' [--reload]` — 對 `9222` 的 page target 跑 `Runtime.evaluate`，結果以 JSON 印出；`--reload` 先重新載入。搭 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 開 exe。
  - 截圖：`cdp.mjs` 本身不存圖，要圖就丟 `Page.captureScreenshot` 的表達式自己寫檔；習慣上用 headless chrome 那條（見下）。
- `detach-probe.mjs <state|prepare|smoke|instant|preview|dockall>` — 分頁獨立視窗（detach／dock）驗收。**全程後台**：只走 CDP `Runtime.evaluate` ＋ `invoke`，不呼叫 `SetCursorPos`／`mouse_event`，不會搶你的滑鼠或焦點。
  - `state` 看 tabs／ghosts／active／pool／list_detached；`prepare [--tabs N]` 把 N 顆分頁跑起來；`dockall` 清場。
  - `smoke` 外移→收回並比對 pid（最常用）；`instant` 用合成 pointer 事件驗「越線 28px 還沒放開就外移」；`preview` 只驗綠色停靠框的渲染（emit `dock://preview`）。
  - 游標真的進熱區那條**後台模擬不了**（Rust 讀真實 `GetCursorPos`）：行為由 `cargo test --lib windows::`（`cursor_in_zone`／`is_dragging_window`）釘住，手感請人工拖三秒。
- `release-probe.mjs <state|smoke|ui|dockall>` — **正式版**的 detach／dock 驗收。`detach-probe.mjs` 靠 `window.__pi`，正式建置那個除錯橋會被 `import.meta.env.DEV` tree-shake 掉，所以在 release 上是啞的；這支改走 `__TAURI_INTERNALS__.invoke` 直接打後端命令，dev／release 都能跑。同樣全程後台。
  - release exe **也吃** `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`，不必開 tauri dev。
  - `smoke` 開會話→外移→收回，驗 pid 全程不變；`ui` 檢 detached 視窗真的 render 出東西（title／HTML 長度／console error）；`geometry` 塞一筆 `detached.json` 再外移，驗位置尺寸有沒有擺回來（驗完把檔還原）；`switch` 在 detach 視窗的切換選單點另一顆，驗「它搬進來、自己收回、pid 不變」；`handoff` 驗拖到別人身上的命令層（`window_at` 命中、`hand_off_to` 原地換內容、同一個 label、pid 不變）；`preview` 驗拖曳提示（emit `handoff://preview` → 目標視窗頂部細線亮／熄、別人的 target 不該亮）；`dockall` 清場。
  - 注意：`smoke`／`ui`／`handoff`／`preview` 用 `rpc_open_session` 直接開會話，前端 store 不認識那顆，所以 detached 視窗會顯示「待命」——這是驗收手段的限制，不是 bug；要驗 UI 真的接上進程得從前端操作。
- `win-probe.ps1 -Action titles|rects [-Title "Pi desktop"]` — **唯讀**的 win32 視窗探測：列出所有可見視窗（JSON 寫 `tmp/win-titles.json`，UTF-8 無 BOM）或量某個標題完全相等的視窗矩形。刻意沒有「搬視窗／叫前景／送滑鼠／關視窗」：滑鼠與焦點是使用者共用的，而比對標題送 `WM_CLOSE` 會連正在跑的終端機一起關掉（已踩過兩次）。

## 對 headless chrome（`--remote-debugging-port=9223`，開 `http://localhost:1420/`）

- `probe2.mjs <width> <height> "<js>" [out.png]` — 先套視窗尺寸再跑 JS，可選截圖。驗斷點／版面最快的一條。
- `probe3.mjs <width> "<js>"` — `Page.reload` 之後跑 JS，並收 console／exception／log 事件。
- `probe4.mjs <width> [extra-js]` — `Page.addScriptToEvaluateOnNewDocument` 先掛攔截再 reload，抓「載入階段」才出現的錯誤。

## 對 pi 本身（不開視窗）

- `check-models.mjs [level]` — 打 `get_state`／`get_available_models`／`get_available_thinking_levels`／`set_thinking_level`，確認前端解析對得上。需要 `PI_DESKTOP_PI_BIN`。
- `check-gate.mjs <readonly|confirm|full> <prompt> [自動回覆]` — 用真的 pi 跑 gate extension（ADR-0009 驗收）。需要 `PI_DESKTOP_PI_BIN`／`PI_DESKTOP_GATE`／`PI_DESKTOP_WORKSPACE`／`PI_DESKTOP_GATE_FILE`。
- `probe-tool-events.mjs` — 跑一次 pi，把 `tool_execution_start.args`／`tool_execution_end.result` 抓下來（右欄 diff 要吃哪些欄位）。產出 `scripts/.probe-tool-events.json`。

## 開發用

- `dev-open.cmd` — 開一個 cmd：vite 沒在跑就背景起一份（log 進 `tmp\dev.log`），然後開 debug 版 `pi-desktop.exe`。檔案是 cp950(Big5)，改之前留意編碼。
