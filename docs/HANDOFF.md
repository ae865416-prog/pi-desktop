# HANDOFF

## 現在狀態

- **RPC 橋接已通並端到端驗證**：Rust `src-tauri/src/rpc.rs` spawn `pi --mode rpc`（`--no-session` 可選），JSONL stdin/stdout，事件以 `rpc://record`、`rpc://stderr`、`rpc://exit` 丟給前端；命令：`rpc_start` / `rpc_send` / `rpc_stop` / `rpc_pid`。前端 store 在 `src/lib/rpc.svelte.ts`。
- 實測（`tauri dev` + 臨時 smoke env）：`prompt` → `message_update.text_delta` 串流 → `tool_execution_start/end`（`bash ls`）→ `agent_settled` → `get_session_stats` 都收到了。
- 中間欄已接真資料：使用者訊息 / assistant 文字串流 / thinking 可折疊 / 工具卡（running-done-error） / 上下文使用量 / 模型與思考強度顯示。左欄可綁工作區＋開新會話＋停止 pi＋看 pid/pi 路徑/stderr。右欄仍是佔位。
- 綠燈：`npm run check` 0 error 0 warning、`cargo clippy --all-targets -D warnings` 過、`cargo test --lib` 過（真的 spawn pi 拿 `get_state`）。視窗 1024×720 / min 800×600（ADR-0007），標題 `Pi desktop`。

## 下一步

1. 依 ADR-0009 順序：`x/gate-extension` → `x/trust-flow` → `x/session-store` → `x/tier-switch`（權限三檔、工作區路徑閘門、會話列表/刪除、模型與思考強度切換）。
2. 右欄：檔案 diff / 完整內容檢視（ADR-0006）。
3. 把 `App.svelte` 的內容拆成 `components/{left,center,right}`。

## 踩坑索引

- 完整清單見 `docs/adr/0009-high-risk-and-branching.md`；工具鏈坑見 `docs/adr/0008-toolchain-env.md`「實作後修正」。
- pi 的 `extension_ui_request.setStatus` 會帶 ANSI 顏色碼（`\u001b[38;5;5m`），要拔掉；`conversation-timer` 每秒刷一次屬雜訊，GUI 直接忽略。
- Vite 8 缺 `esbuild` peer 會直接 `ERR_MODULE_NOT_FOUND`（已補 `esbuild@0.28.2`）。
- TypeScript 必須 `~6.0.3`，7.x 與 `svelte-check@4.7.9` 不相容。
- `vite build` 的 target 別寫 safari13，`TAURI_ENV_PLATFORM` 只有 tauri CLI 才有值。
- `shadcn-svelte init` 不帶 `--preset` 會卡在互動問答；檔案已存在時的覆寫提示可 `printf 'y\n…' |` 餵。
- RPC 模式沒有內建 trust 提示，`defaultProjectTrust` 預設 `ask` 會靜默跳過專案資源（ADR-0009）。
- flex 子項少 `min-h-0` 就破版（ADR-0007）。
- `contextUsage.percent` 壓縮後是 `null`（ADR-0005）。
