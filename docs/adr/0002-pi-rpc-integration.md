# ADR-0002 pi 整合：RPC 模式長駐子行程

- 狀態：已決定（2026-12-05）；尚未實作
- 關聯：ADR-0001、ADR-0003、ADR-0004

## 背景

pi 1.8.0（`C:\Users\icyfirer\.bun\bin\pi.exe`）有四種模式：interactive TUI、print、json、RPC。
GUI 需要雙向、長駐、可中途插入命令的控制方式。

## 決策

用 `pi --mode rpc` 長駐子行程，JSONL over stdin/stdout。由 Rust 持有 `Child`，解析 stdout 每一行 JSON。

### 已查證的 RPC 能力（docs/rpc-commands.md）

`prompt`、`steer`、`follow_up`、`abort`、`clear_queue`、`new_session`、`get_state`、`get_messages`、`set_model`、`cycle_model`、`get_available_models`、`set_thinking_level`、`cycle_thinking_level`、`get_available_thinking_levels`、`set_steering_mode`、`set_follow_up_mode`、`compact`、`set_auto_compaction`、`set_auto_retry`、`abort_retry`、`bash`、`abort_bash`、`get_session_stats`、`export_html`、`switch_session`、`fork`、`clone`、`get_fork_messages`、`get_entries`、`get_tree`、`get_last_assistant_text`、`set_session_name`、`get_commands`。

### 已查證的事件（docs/json.md）

`agent_start`／`agent_end`／`agent_settled`／`turn_start`／`turn_end`／`message_start`／`message_update`／`message_end`／`tool_execution_start`／`tool_execution_update`／`tool_execution_end`／`queue_update`／`entry_appended`／`session_info_changed`／`thinking_level_changed`／`compaction_start`／`compaction_end`／`auto_retry_*`，以及 RPC 專屬 `bash_execution_update`、`extension_error`、`extension_ui_request`。

### 關鍵缺口（RPC 沒有）

- **沒有** `list_sessions` → GUI 自己掃 session 目錄（ADR-0004）
- **沒有** `delete_session` → Rust 刪檔（ADR-0004）
- **沒有** `set_tools` → 工具集只能重啟子行程換（ADR-0003）

### 協定注意事項

- 嚴格 JSONL：一行一筆，LF 結尾；stdout 只放協議，日誌在 stderr。
- command 用 `id` 對應 response，**不可依序**（處理是非同步的）。
- 串流是 delta-only：`message_update.assistantMessageEvent` 為 `text_start|text_delta|text_end|thinking_start|thinking_delta|thinking_end|toolcall_start|toolcall_delta|toolcall_end|done|error`。
- `toolcall_delta` 是序列化參數的片段 → **不要增量 parse**，等 `toolcall_end` 拿完整 `ToolCall`，`message_end` 覆蓋整則訊息。

## 節流策略

`text_delta`／`thinking_delta` 是高頻事件（每 token 一筆）。Rust 側合併同一 contentIndex 的 delta，每 16–33ms 以一個 `ui:stream` 事件 flush；`message_end`、`tool_execution_end`、`agent_settled`、`extension_ui_request` 立即 flush（後者不能延遲，否則 agent 卡在等確認）。

## 後果

- 一支 pi 進程同時只服務一個 active session（靠 `switch_session` 換），符合 pi 的設計。
- 需要自己維護「RPC 請求 → Promise」的 id 對照表，並處理子行程異常退出（respwawn + 通知 UI）。
- 模型清單可直接吃 `get_available_models` 或 `pi --list-models`（實測 80 筆，欄位 `provider／model／context／max-out／thinking／images`），剛好餵模型選單與思考強度開關（thinking=no 的模型要隱藏思考強度）。
