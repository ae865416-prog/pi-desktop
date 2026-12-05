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

## 修訂 2026-12-05：開會話前的模型探測、思考級距、斜線指令

### 開會話前就能挑模型（`src-tauri/src/models.rs`）

還沒綁工作區、pi 還沒 spawn 時，模型選單也要有東西。做法是短命命一支
`pi --mode rpc --no-session -ne`（不落會話檔、不載 extension），照序問
`get_state` → `get_available_models` →（有指定模型才）`set_model` → `get_available_thinking_levels`，
收齊就 `kill`。命令是 `probe_models(want_provider, want_model)`。

- **順序不能全部一次灌進去**：實測 `set_model` 的回應比 `get_state` 晚到，一次全送會拿到「切換前」的模型與級距。所以先等 `set_model` 回來才問思考等級。
- 不用 `pi --list-models`：那是固定寬度表格、沒有 json 模式；RPC 回完整 JSON 而且 0.5～0.6 秒比表格版快。
- 前端 `rpc.svelte.ts` 的 `loadModels()` 在 `App.svelte` 開場就呼叫；`setModel()` 在還沒 spawn 時只記偏好 + 重探測，spawn 後 `#applyModelPreference()` 套回去。

### 思考級距以模型的 `thinkingLevelMap` 為準（含 `off`）

`get_available_thinking_levels` 只反映「當下那顆模型」，換模型前後容易顯示舊級距；而且
模型可以用 `"off": null` 之類的寫法把某些級別關掉。前端改成自己照 pi-ai 的規則算
（`@earendil-works/pi-ai` `dist/models.js:717` `getSupportedThinkingLevels`）：

- 沒有 `reasoning` → 只有 `["off"]`
- map 該級別是 `null` → 隱藏
- `xhigh`／`max` → map 必須給字串才出現
- 其餘 `off`／`minimal`／`low`／`medium`／`high` 一律支援

實測 `deepseek-flash` 的 map 是 `{minimal:null, medium:null, low:"low", high:"high", max:"max"}` →
可用 `off/low/high/max`；`deepseek-v4.1-flash` 另外把 `off` 設成 `null`，那顆就真的沒有 `off`（`set_thinking_level "off"` 仍會成功，只是 pi 會 clamp 回可用值）。所以 UI 跟著 map 走，不硬塞 `off`。

### 斜線指令：只有 `prompt` 一條入口

`get_commands` 回的是 extension 命令、prompt template、skill（實測本機 154 筆，含 `agent-room` 的 extension 與 `skills/` 底下的 skill:` 前綴）。這些都靠 `prompt` 在 pi 內部展開。

- **pi 的內建斜線號令（`/model`、`/settings`、`/tree`…）是 TUI 專屬**，`prompt` 不會處理，RPC 也沒有對應命令 → GUI 不列這些，改由自己的 UI 元件（下拉、按鈕）承擔。
- GUI 自己接的四條：`/compact [指示]` → `compact`、`/new` → `new_session`、`/stop` → `abort`、`/name <名稱>` → `set_session_name`。
- 輸入框打 `/` 就開選單（`Composer.svelte`）：`↑`／`↓` 移動、`Tab`／`Enter` 補完、`Esc` 關掉，篩選是子字串比對，最多顯示 8 筆。
