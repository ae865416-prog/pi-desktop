# ADR-0004 工作區與會話生命週期

- 狀態：已決定（2026-12-05）；尚未實作
- 關聯：ADR-0002

## 決策

### 工作區 = 子行程 cwd

pi 的 cwd 決定專案資源、context 檔、**session 分組**與工具路徑。
→ 綁定工作區就是 `spawn(pi, {cwd: workspace})`；切工作區＝換子行程（pi 不支援 runtime 換 cwd）。

### session 檔位置（已查證 docs/session-format.md）

```
~/.pi/agent/sessions/--<path>--/<timestamp>_<session-id>.jsonl
```

`<path>` 轉義＝去掉開頭分隔符，把 `/`、`\`、`:` 換成 `-`。
實例（本機實際存在）：

```
~/.pi/agent/sessions/--D--Deepseek Projects-pi desktop--/
  2026-12-05T02-17-07-406Z_01a243fd-aa4e-748d-afb2-679ac77f5ba2.jsonl
  2026-12-05T02-17-07-406Z_01a243fd-aa4e-748d-afb2-679ac77f5ba2.jsonl.acp.json   ← 側車，刪除時要一起刪
```

### 列表

Rust 掃該 cwd 對應目錄，**只認 `*.jsonl`**（排除 `.acp.json`）：
- 標題取 `session_info` entry 的 `name` 欄位（`session-format.md:204` 有此 entry 型別，由 `set_session_name` 寫入）。
- 沒有 name → 取第一則 user 訊息截斷 40 字。
- 副標顯示相對時間（12小時前／3天）。
- 排序：mtime 倒序。

### 新會話 / 載入 / 刪除

- 新：RPC `new_session`（同 cwd，session 檔自動建立）。
- 載入：RPC `switch_session`（帶檔案路徑），由 **pi 權威重建上下文**。
  ⚠️ 不要自己從 JSONL 拼對話——訊息樹、壓縮、branch 都由 `SessionManager` 決定；UI 要重畫就呼叫 `get_messages`。
- 刪除：RPC 無此命令，`session-format.md` 明說「Sessions can be removed by deleting their `.jsonl` files」。
  → Rust 用 `trash` crate 5.4.0 把 `.jsonl` + `.jsonl.acp.json` 一起丟資源回收桶（**已定案，不用 `remove`**）。
  刪除前二次確認 Dialog 顯示檔名／大小／時間；只允許刪本程式掃出的清單內路徑。
  若刪的是 active session：先 `new_session` 再刪檔，避免 pi 持有已刪路徑。

### GUI 自己的狀態

`%APPDATA%\pi-desktop\state.json`：工作區清單、最近使用、面板寬度、tier、右側分頁。
不放進 pi 的 `settings.json`／`.pi/`，避免污染使用者的 TUI 設定。

## 後果

- session 檔是 pi 私有格式且會版本遷移（v1→v3 已遷移過）。GUI **只讀 header 與 `session_info`**，不解析訊息樹 → 耦合度最低。
- 多工作區同時活著＝多個 pi 進程（各一個 bun 執行檔常駐）。建議「只有 active 工作區保活，其他 lazy 重建」，UI 上可接受 1–2 秒切換延遲。
- pi 端沒有檔案鎖 → **工作區上鎖**（已定案）：`%APPDATA%\pi-desktop\locks\<sha256(workspace)>.lock` 內存 pid，stale lock 靠 pid 存活檢查自動接手，細節見 ADR-0009。
- 與 TUI 並開同一 session 仍無法偵測（TUI 不拿 GUI 的鎖）；載入時比對 mtime 提示「此會話可能被其他程式開啟」。
