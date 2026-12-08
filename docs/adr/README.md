# ADR 索引

| 編號 | 主題 | 狀態 |
|---|---|---|
| [0001](0001-shell-architecture.md) | 外殼架構：Tauri 2 + Svelte 5 SPA + Rust 管 pi 子行程 | 已決定 |
| [0002](0002-pi-rpc-integration.md) | pi 整合：RPC 模式長駐子行程、事件與缺口 | 已決定 |
| [0003](0003-permission-tiers.md) | 三段權限：`--tools` 白名單 + extension 審批 | 已決定 |
| [0004](0004-workspaces-and-sessions.md) | 工作區與會話生命週期（列表／載入／刪除） | 已決定 |
| [0005](0005-transcript-rendering.md) | 中間區：折疊卡、diff 徽章、圖片、上下文用量 | 已決定 |
| [0006](0006-right-pane.md) | 右側面板：檔案／diff 檢視（網頁交給系統瀏覽器） | 已決定 |
| [0007](0007-layout-and-hidpi.md) | 版面結構與高 DPI 規則 | 已決定 |
| [0008](0008-toolchain-env.md) | 工具鏈與依賴版本（實測） | 已查證，未安裝 |
| [0009](0009-high-risk-and-branching.md) | 高危險操作清單、四項定案、分支策略與合併規則 | 已決定 |
| [0010](0010-run-control.md) | 執行控制：送出／停止同一顆按鈕 | 已決定，未實作 |
| [0011](0011-right-pane-tabs.md) | 右欄改多分頁；本輪文件（逐筆操作）＋ Git 分頁 | 已決定，已實作（「本輪文件」被 0012 取代） |
| [0012](0012-changes-pane.md) | 「變更」分頁：文檔／程式碼雙分類＋三段式版面＋快捷鍵 | 已決定，已實作 |
| [0013](0013-capability-center.md) | 能力中心：直接改 pi 的設定檔，不另存一份 | 已決定，已實作 |

撰寫慣例：ADR 記決策與理由，不記進度；改了什麼看 `git log`。
