# HANDOFF

工作區乾淨，main 與 origin/main 同步。

## 現在狀態

- **RPC 橋接**：`src-tauri/src/rpc.rs` spawn `pi --mode rpc`，JSONL 收發，事件 `rpc://record` / `rpc://stderr` / `rpc://exit`；命令 `rpc_start` / `rpc_send` / `rpc_stop` / `rpc_pid` / `rpc_set_tier`。前端 store `src/lib/rpc.svelte.ts`。
- **權限三段（ADR-0003）**：`extensions/pi-desktop-gate.ts` 由 `rpc_start` 以 `-e` 掛載，唯讀另加 `--tools read`；級別寫 `<app_config_dir>/gate.json`，`rpc_set_tier` 熱切換（下一個 tool call 生效）。三段共用 realpath 路徑閘門；confirm 對 write/edit 與危險 bash 彈 `ctx.ui.select`，30 秒沒回 fail-closed。前端：輸入框左下三顆藥丸（僅查看／確認／全開）、審批卡在輸入框上方。
- 中間欄吃真資料（訊息串流／thinking 可折疊／工具卡／上下文用量／模型與思考強度）。左欄可綁工作區、開新會話、停 pi。右欄仍是佔位。
- **前端已拆版**：`src/App.svelte` 只剩 14 行排版殼，三欄在 `src/lib/components/app/`：`LeftPane.svelte`（工作區／進程／stderr）、`CenterPane.svelte`（標題列）、`MessageList.svelte`（訊息與思考折疊）、`Composer.svelte`（審批卡／輸入框／權限藥丸／上下文）、`RightPane.svelte`（佔位）。
- 視窗 `1800×1100`、min `1280×800`、預設最大化（ADR-0007，使用者的 4K/150% 邏輯桌面是 2560×1440）。
- 綠燈：`npm run check` 0 error、`cargo clippy --all-targets -D warnings`、`cargo test --lib`（3 支：真 spawn pi 拿 `get_state`／gate 參數／tier 解析）。

## 下一步

1. `x/session-store`：左欄會話列表（讀 pi 的 sessions 目錄）、載入、資源回收桶刪除（ADR-0004）。
2. 模型與思考強度切換（輸入框右下），走 `get_available_models` + `set_model` / `set_thinking_level`。
3. 右欄檔案 diff／完整內容檢視（ADR-0006），落點是 `src/lib/components/app/RightPane.svelte`。
4. `x/trust-flow`（ADR-0009：每資料夾問一次，答案存自己的 `state.json`，絕不寫 `~/.pi/agent/trust.json`）。

## 踩坑

- **pi 自己就是 node**：`taskkill /F /IM node.exe` 會把 pi 一起殺掉 → 工具卡在 0.1 秒、`Working` 凍結、會話檔留無 toolResult 的孤兒呼叫、終端機印 `PS <路徑>` 殘骸。清場只准按 PID。規則已寫進 `~/.pi/agent/AGENTS.md`「硬規則：嚴禁按映像檔名殺進程」。
- 完整坑況索引見 `docs/adr/0009-high-risk-and-branching.md`（決策）與 `docs/adr/0008-toolchain-env.md`（工具鏈，含「實作後修正」段）。
- 最近一次真實驗收方式：`scripts/check-gate.mjs readonly|confirm|full "<prompt>" [回覆選項]`，需要 `PI_DESKTOP_PI_BIN` / `PI_DESKTOP_GATE` / `PI_DESKTOP_WORKSPACE` / `PI_DESKTOP_GATE_FILE`。
