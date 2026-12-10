# 能力中心（左欄重整 · 自訂供應商 · Skills／MCP／擴展開關）

> 2026-12-06 風指定的架構升級，**2026-12-10 已全部實作完成**（見下方狀態）；這份留著當「要什麼」＋「盤點到哪」＋「當初的查證結論」的紀錄。
> 開工前先把〈待查證〉那節補完，不然會邊做邊猜。
>
> **狀態：四大模組已全部實作完成**（後端 `src-tauri/src/capabilities.rs`、前端 `capabilities.svelte.ts` 與 `components/app/CapabilityCenter.svelte`），
> 現況看 `docs/HANDOFF.md`；下面留需求與當初的查證結論當紀錄。

## 目標（四大模組，原文需求濃縮）

**模組 1：左欄重整**
1. 頂部核心行動區：緊湊工作區選擇器（單行、資料夾圖示＋`truncate` 檔名＋切換小圖示、hover 顯示完整路徑、點擊就換工作區、**不再顯示多餘狀態提示字**）；下面一顆全寬的 **`+ 新會話`** 主按鈕（支援 `Ctrl+N`）。
2. 會話搜尋＋可摺疊分組：`置頂`（有才顯示）／`今天`／`過去 7 天`／`更早`；項目 hover 或右鍵要有 `置頂／取消置頂`、`重新命名（行內編輯）`、`刪除（二次確認）`。
3. 底部固定工具列：`⚙️ 設定` 與 `🧩 能力開關 (啟用數)`。

**模組 2：統一設定中心**（shadcn-svelte `Dialog`，左側導覽四分頁；從左下設定鈕或輸入框的模型／能力快捷入口都能開）
1. **模型供應商**：新增／編輯／刪除／啟用停用自訂供應商，持久化到 pi 認得的模型配置。欄位＝名稱、API 格式（`OpenAI 相容`／`Anthropic 相容`）、Base URL、API Key（可切換顯示）、模型 ID 列表、**測試連線並自動拉 `/models`**。啟用後的模型要出現在 `Composer.svelte` 的模型選單（按供應商分組）。
2. **技能庫**：掃描工作區與全域的 `SKILL.md`；每個 Skill 一顆 `Switch` 控制「是否暴露給 Agent」；**關掉時要從系統提示詞／可用技能清單完全消失**（名稱與說明都不能出現，省 token 也避免誤觸發）；列表顯示名稱、簡短描述、來源（工作區／全域），可展開看完整說明。
3. **MCP 伺服器**：新增／編輯／刪除＋即時開關；支援 `stdio` 指令與 `SSE/HTTP` URL 兩種模式、可設 `env`；要顯示連線狀態燈、可展開看該 MCP 暴露的 tools；關掉就不向 Agent 暴露任何工具。
4. **擴展**：列出專案擴展（工作區 `extensions/` 腳本或模組），獨立 `Switch` 控制啟用停用，關掉就不載入、不暴露。

**模組 3：輸入框底部 `⚡ 能力` Popover**
`Composer.svelte` 模型選擇器旁一顆按鈕（顯示開啟中的 Skills＋MCP 總數），點開精簡清單直接勾選／取消 Skill、MCP、擴展，改完即時生效（或依 pi RPC 規範熱重載）。

**執行方式要求**：先確認 pi 引擎怎麼吃自訂模型、Skills 清單、MCP 配置、Extensions 載入（哪些能動態熱切換、哪些要重啟或走 `rpc` 重載），簡要說明前後端串接方案後再分步實作。

## 盤點結果（已查證）

### 前端
| 檔案 | 行數 | 現在負責什麼 |
| --- | --- | --- |
| `src/lib/components/app/LeftPane.svelte` | 801 | 工作區列、信任徽章、會話搜尋／今天-昨天分組／多選刪除、`Ctrl+N` |
| `src/lib/components/app/Composer.svelte` | 744 | 輸入框、模型選單、權限等級、Busy 圓形停止鈕 |
| `src/lib/rpc.svelte.ts` | 1548 | pi 子進程生命週期、`list_sessions`／`load_sessions`、items、token 統計、`stopRun()` |
| `src/lib/settings.svelte.ts` | 348 | localStorage `pi-desktop:settings`（`workspace`、`trustSnoozed`、`rightPaneOpen`、`model`、`permission`…），`cleanWorkspacePath()` |
| `src/lib/composer.svelte.ts` | — | 輸入框草稿／附件／slash 指令 |
| `src/lib/components/ui/` | — | shadcn-svelte 元件（已有 `Dialog`／`Popover`／`Switch`？開工前確認） |
| `src-tauri/src/rpc.rs` | — | spawn pi：`-a/-na`（信任）、`--session`、`-e <gate extension>`、`--tools read`、`extra_args`、`PI_DESKTOP_WORKSPACE`／`PI_DESKTOP_GATE_FILE` |
| `src-tauri/src/sessions.rs` | — | 會話清單／改名／刪除（`workspace_dir()` 有大小寫 fallback） |
| `extensions/pi-desktop-gate.ts` | — | 專案唯一的擴展：權限 gate（ADR-0009） |

### pi 後端配置面（使用者的機器實際長相，2026-12-06）
- `~/.pi/agent/models.json` → `{ "providers": { "<名稱>": { "baseUrl", "api", "apiKey", "models": [...] } } }`
  - 現有 7 個 provider：`llama-cpp`、`ninfer-89`、`deepseek`、`ninfer-89-dflash2`、`ninfer-89-coder390`、`ninfer-89-coder390-q3`、`local-47831`。
  - **這就是模組 2-1 的持久化目標**（`api` 對應 `OpenAI 相容` / `Anthropic 相容`）。
- `~/.pi/agent/settings.json` 相關鍵：
  - `skills`: 字串陣列，帶前綴 —— 例 `"+skills/wizard/SKILL.md"`、`"+skills/code-review/SKILL.md"`（19 筆）。**`+`/`-` 前綴就是 expose 開關**。
  - `extensions`: 字串陣列 —— 例 `["-builtin:mcp", "-builtin:tool-search"]`（`-` = 停用）。
  - `enableSkillCommands`: bool；`packages`: 18 筆 `{ source, extensions[], skills[], prompts[], themes[] }`（含 `npm:pi-mcp-adapter`）。
  - `enabledModels`（10）、`defaultProvider`／`defaultModel`、`defaultTools`、`subagents`。
- `~/.pi/agent/models-store.json`：`{ deepseek, openrouter, google, openai, opencode, opencode-go, local-47831 }`（每個 provider 拉回來的模型快取）。
- `~/.pi/agent/mcp-cache.json`：`{ version, servers }` —— 這是**工具快取**不是設定：每個 server 記 `configHash`／`tools`／`resources`／`prompts`／`cachedAt`（本機目前只有一台 `jshook`）。
- **MCP 真正的設定檔**（`docs/mcp.md:32`）：使用者級 `~/.pi/agent/mcp.json`、專案級 `.pi/mcp.json`（要先給專案信任）；格式是 `mcpServers`，專案同名會蓋掉使用者級。
  - 不暴露工具的正解不是刪設定：`docs/mcp.md:235` 的 `toolExposure` 可以整台 server 設 `hidden`、只留想給的 tool（`*` 支援 pattern，精確名優先），正是模組 2-3「關掉就不讓 Agent 看到」要用的東西。
  - `docs/mcp.md:295` —— **裝了 `pi-mcp-adapter` 就會接管 `/mcp`、pi 不再讀 `mcp.json`**。本機 `settings.json` 的 `extensions` 正好是 `["-builtin:mcp", "-builtin:tool-search"]`，`packages` 裡也有 `npm:pi-mcp-adapter` → 要先確認現在到底哪一套在管，不然寫 `mcp.json` 會寫辛酸。
  - 驗證工具：`pi mcp list`。
- `~/.pi/agent/extensions-disabled/` 資料夾已存在 → 停用的擴展可能是「搬進這裡」而不是只改 settings。
- 全域 skill 來源：`~/.agents/skills/{edithere,find-skills,research}`；`~/.pi/agent/skills` 也在。
- pi 官方文件（開工必讀）：`@earendil-works/pi-coding-agent/docs/` 的 `mcp.md`、`models-configuration.md`、`custom-provider.md`、`models.md`、`skills.md`、`extensions.md`、`configuration.md`。

## 待查證（動工前必做，別猜）

**查證結論（已完成，2026-12-06）**
1. MCP 是 `npm:pi-mcp-adapter` 接管，設定檔仍是 `~/.pi/agent/mcp.json`（`mcpServers` 格式，`command`／`url`／`env`）；`-builtin:mcp` 那顆不碰 `mcp.json`，改它沒用。寫入後 adapter 不會熱重讀，要重啟 pi。
2. **沒有熱重載**：`rpc.rs` 只 spawn／kill，`/reload` 只在互動式 TUI 有效（`prompt` 送它不會執行）→ `skills`／`extensions`／`mcp` 改完一律標 `restartPending` 並提供重啟鈕；`models.json` 重跑 `probe_models` 即可。
3. `settings.json` 的 `skills` 是 `+name`／`-name` 覆寫清單：`-` ＝排除該檔，pi 下次掃描不會載入；**不要**搬動 `SKILL.md`。
4. 模型清單來自 pi 的 `get_available_models`／`probe_models`（Rust `probe_models` 會短命命一支 `pi --mode rpc --no-session -ne`），自訂 provider 存檔後重跑 probe 就有。
5. `packages[].extensions` 才是載入來源，`extensions-disabled/` 只是停用區；真正「不載入」＝把 `id` 寫進 `settings.json` 的 `extensions` 並加 `-` 前綴。
6. shadcn-svelte 本地已有 `dialog`／`popover`／`switch`／`tabs`（`src/lib/components/ui/`），不需要 `npx shadcn-svelte add`。

1. **MCP 現在是哪一套在管**：`settings.json` 已停用 `-builtin:mcp` 又裝了 `pi-mcp-adapter` → 要找出 adapter 的設定檔（它自己的檔案還是仍是 `mcp.json`？）與格式（`command`／`url`／`env`）。跑 `pi mcp list` 對照；別改錯地方。還要確認「寫設定後它何時重讀」。
2. **熱重載**：`rpc.rs` 只會 spawn／kill pi，**沒有任何 reload 命令**。要確認 pi 有沒有 RPC（或 slash 指令）能重讀 models／skills／MCP／extensions；沒有的話，「即時開關」只能靠「改檔＋重啟 pi」，那 UI 就要誠實標「需要重啟才會生效」並提供按鈕。
3. **Skills 的 `+`/`-` 前綴語意**：`-` 是排除、還是「取消預設載入」？工作區 skill（`.pi/skills/*/SKILL.md`？）用哪種相對路徑寫入。`docs/skills.md` 確認。
4. **模型菜單來源**：`Composer.svelte` 現在的模型清單是打哪來（`models.json` 直讀？`models-store.json`？pi 回報？）—— 決定自訂 provider 存檔後要不要自己重掃。
5. **`packages` 的 `extensions` 開關與 `extensions-disabled/` 的關係**：哪一個才是「不載入」的正解。
6. shadcn-svelte 本地有沒有 `dialog`／`popover`／`switch`／`tabs` 現成元件（`src/lib/components/ui/`），沒有就 `npx shadcn-svelte add`。

## 建議實作順序（等查證完再定）

1. 模組 2-1（模型供應商）：純檔案讀寫 `models.json`，最少依賴、立刻可用。
2. 模組 1（左欄重整）：純前端，不動後端。
3. 模組 2-4／2-2（擴展、Skills）：改 `settings.json` 的 `extensions`／`skills` 陣列。
4. 模組 2-3（MCP）：等 1、2 查證完。
5. 模組 3（`⚡ 能力` Popover）：把 2-2／2-3／2-4 的 store 拉出來共用。
6. 最後統一驗收（正式版 `npx tauri build --no-bundle` 起 exe，CDP 讀 DOM 驗，不要只看 dev）。

## 進度（2026-12-08）

- 四大模組全數落地：左欄重整＋友善時間分組、模型供應商（含進階採樣參數）、技能庫、MCP、擴展（含 `kind` 粗分類與套件名 label）。
- 新增沒在原始需求裡的第五分頁「Agent 工具」（`settings.json → defaultTools`，內建＋擴展註冊的工具都在同一張清單）。
- 權限四段：多了 `unrestricted`，並修好「每個會話記住自己那一段」（`src/lib/tiers.ts` 的 key 要 normalize，不然 `D:\a\b` 跟 `D:/a/b` 永遠對不上）。
- 剩下 `probe_models` 沒重試鈕、工具掃描抓不到動態註冊（`ctx_*`／`web_search`）—— 放在 `docs/HANDOFF.md` 的「下一步」。
