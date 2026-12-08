# scripts/

驗收與探針用的腳本。全部都是「為了一次驗一件事」寫的，但留下來比每次重寫快。
暫存產出（截圖、log、臨時 repo）一律丟專案的 `tmp/`，那個資料夾不進版控。

## 對執行中的視窗（要開 `--remote-debugging-port`）

- `cdp.mjs '<js 表達式>' [--reload]` — 對 `9222` 的 page target 跑 `Runtime.evaluate`，結果以 JSON 印出；`--reload` 先重新載入。搭 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 開 exe。
  - 截圖：`cdp.mjs` 本身不存圖，要圖就丟 `Page.captureScreenshot` 的表達式自己寫檔；習慣上用 headless chrome 那條（見下）。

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
