# agentrule — 全域 AGENTS.md 替代規則選擇器

> 檔案：`~/.pi/agent/extensions/agentrule.ts`
> 狀態檔：`~/.pi/agent/agentrule-state.json`
> 本文件是這個擴展的用途與運作原理說明，跟著專案版控一起走。

## 一句話

讓每個 pi 會話自己在開頭挑一份「全域規則檔」來代替 `~/.pi/agent/AGENTS.md`，專案層的 `AGENTS.md` 不受影響，選擇互不干涉，而且注入的內容不會被歷史壓縮吃掉。

## 為什麼要有它

pi 載入規則的順序是固定的：全域 agent 目錄（`AGENTS.md` / `AGENTS.override.md` / `CLAUDE.md`）→ 專案與祖先目錄的 `AGENTS.md`，全部塞進 system prompt 的 project context。想切換「今天是哪一種人格／哪一套規則」時只有兩個爛選項：

1. 手動改 `~/.pi/agent/AGENTS.md`，改壞了每個專案都遭殃，還會被 git 之外的人發現。
2. 把規則全塞在同一份檔案裡，讓模型自己挑，token 白花又容易互相污染。

agentrule 把這件事變成「開場選單」：全域目錄下放好幾份 `.md`，開新會話時選一份，這一份就頂替全域 `AGENTS.md` 的位置。專案自己的 `AGENTS.md` 照舊注入，所以專案規範、全域人格、任務規則三層可以並存。

## 用途

- 多套人格／語氣規則切換（例如 `sasa.md`、`yoyo.md`、`AGENTS.md`）。
- 全域層的規則實驗：新規則寫成 `xxx.md`，選它跑一個會話，不滿意就關掉，不用動正本。
- 同一台機器同時跑多個會話、不同專案用不同全域規則，互不干擾。
- 需要「絕對不會被壓縮掉的常駐指示」時（長期專案的硬規則），比塞在對話裡可靠。

## 使用者看得到的行為

### 開新會話時

```
┌ 選擇本會話要注入的規則檔 ─────────────────────┐
│ 取代全域 AGENTS.md（專案 AGENTS.md 照常注入）  │
│                                                │
│ ▸ AGENTS.md                        1.2KB 預設  │
│   sasa.md                          340B        │
│   yoyo.md                          512B        │
│                                                │
│ ↑↓ 移動　Enter 選定                            │
│ Esc 用預設 AGENTS.md                           │
└────────────────────────────────────────────────┘
```

- 清單只列「已勾選」的候選檔，順序是 `AGENTS.md` 優先、其餘照檔名排。
- `Enter` 選定；`Esc`、`Ctrl+C` 不選，回到 pi 原本行為（用全域 `AGENTS.md`）。
- 只勾了一份候選時不彈選單，直接用那一份（避免每次都被煩）。
- 一份都沒勾時也不彈，完全不注入，等於沒裝這個擴展。

### `/agentrule` 指令

第一層兩個選項（迴圈操作，選完會回到這裡）：

| 選項 | 作用 |
| --- | --- |
| `開頭注入選單：ON / OFF` | 關掉後開新會話不再彈選單，也不做任何取代 |
| `勾選候選規則檔（目前 N 份）` | 進入複選清單，決定「下次新會話要提供哪幾份讓你挑」 |

> 選項裡的 `N` 是狀態檔記的數量；若某個檔案已經被刪掉，清單會自動跳過它，但數字要等你下次 `Ctrl+S` 才會校正回來。

第二層複選清單按鍵：

| 鍵 | 作用 |
| --- | --- |
| `↑` `↓` / `k` `j` / `PageUp` `PageDown` / `Home` `End` | 移動游標 |
| `Enter` / `空白` / `x` | 打勾／取消打勾（`✓` 表示已勾） |
| `A` | 全部勾選／全部取消 |
| `Ctrl+S` | 保存並離開（寫入狀態檔） |
| `Esc` / `Ctrl+C` | 取消，這次的改動不存 |

清單一次最多顯示 10 列，超過會出現 `游標/總數` 指示。

## 運作原理

### 三個資料來源

| 來源 | 內容 | 角色 |
| --- | --- | --- |
| `~/.pi/agent/*.md` | 全域目錄直下的 `.md` 檔 | 候選池（唯一允許的來源） |
| `~/.pi/agent/agentrule-state.json` | `{ enabled, candidates }` | 跨會話的偏好：開關 + 候選清單 |
| 會話 session entry（`customType: "agentrule.pick"`） | `{ file }` | 本會話選了哪份，跟著會話走 |

這三層分開是刻意的：`enabled` 與 `candidates` 是「我這個人平常想怎樣」，而「這個會話用哪一份」是「這次談話的決定」。前者全域共用，後者每會話獨立。

### 時序

```
pi 啟動 / /new
   │
   ├─ session_start (reason: startup | new)
   │    ├─ restorePick()  從 session entries 找上次的選擇
   │    ├─ enabled == false ? → 直接結束，什麼都不做
   │    ├─ candidates 解析成實際存在的 .md（只認全域目錄直下）
   │    ├─ 0 份 → 不問
   │    ├─ 1 份 → 直接採用，appendEntry 記錄
   │    └─ 2 份以上 → ctx.ui.custom() 開選單
   │                   └─ 使用者選 / Esc → 寫入 entry
   │
   ├─ before_agent_start（每次 run 開始）
   │    └─ injectPick()：改寫 systemPromptOptions.contextFiles
   │
   └─ LLM 請求（每一次都會用同樣的 contextFiles 重建 system prompt）
```

`session_start` 的處理規則：

| reason | 行為 |
| --- | --- |
| `startup`（剛開 pi）、`new`（`/new`） | 依開關決定是否彈選單 |
| `resume`、`fork` | **不問**，沿用該會話 entry 裡記的選擇 |
| `reload`（`/reload` 擴展） | **不問**，重新從 entry 還原狀態 |

`resume` 不重問是為了不煩人；同時因為選擇存在 session 裡，恢復不同會話自然拿到各自當初的答案，這就是「互不干涉」的來源。

### 注入是怎麼做的

`before_agent_start` 拿到的 `event.systemPromptOptions` 是 pi 用來組 system prompt 的結構化資料，其中 `contextFiles` 就是「AGENTS.md 們」的清單：

```ts
contextFiles: Array<{ path: string; content: string }>
```

擴展做的事只有一件：

1. 找出 `dirname(path)` 等於全域 agent 目錄、且檔名屬於 pi 會自動載入的那組（`AGENTS.md`、`AGENTS.override.md`、`AGENTS.MD`、`CLAUDE.md`、`CLAUDE.MD`）的項目，全部剔除。
2. 把選定的那份讀進來，`unshift` 到最前面。

因為只認「全域那一層」，專案目錄與祖先目錄的 `AGENTS.md` 原封不動；因為先剔除再插入，不會出現同一份規則注入兩次。

沒選（或選了 `AGENTS.md` 本身）時完全不動 `contextFiles`，交給 pi 走原本的 `AGENTS.override.md` → `AGENTS.md` 優先序。

### 為什麼不會被歷史壓縮吃掉

`compaction` 動的是對話 `messages`，system prompt 不在裡面——pi 每一次 LLM 請求都是從 `systemPromptOptions` 重新組一份 system message 送出去。只要擴展在 `before_agent_start` 把 `contextFiles` 改成對的內容，壓縮幾次之後送出的規則還是同一份。這就是「等同 `AGENTS.md`、永遠不被壓縮」的機制，不是額外做了什麼快取或補丁。

反過來說，寫在對話裡的指示（user message）會被摘要掉，寫在 system prompt 裡的不會。

### 每會話獨立是怎麼保證的

- 所有可變狀態（`activePick`、`needAsk`、`enabledCache`）都關在擴展 factory 的閉包裡。pi 每個會話各自呼叫一次 factory，所以天然就是每個會話一份。
- 跨程序／重新載入靠 session entry：沒有任何選擇紀錄時，代表這個會話從沒選過，就用預設行為。
- 沒有用模組層級變數，也沒有用全域檔案記錄「本次選擇」，所以兩個視窗、兩個專案同時跑也不會互相蓋掉。

### 邊界與防呆

| 情況 | 行為 |
| --- | --- |
| `ctx.mode` 不是 `tui`（`-p`、JSON、RPC） | 不提問、不注入，安靜跳過 |
| `session_start` 時 TUI 尚未就緒，`ui.custom` 拋錯 | 記下 `needAsk`，延到第一次 `before_agent_start` 前補問 |
| 選定的檔案被刪掉 | 跳過注入並跳一次警告通知（5 秒內不重複），本次回到預設 |
| 狀態檔被手改成含路徑穿越 | `candidates` 只取 basename、只認 `.md`、只認全域目錄，其他忽略 |
| 狀態檔不存在或壞掉 | 視為 `{ enabled: true, candidates: ["AGENTS.md"] }` |

## 檔案格式

`~/.pi/agent/agentrule-state.json`

```json
{
  "enabled": true,
  "candidates": ["AGENTS.md", "sasa.md"]
}
```

- `enabled`：`false` 時開頭選單與注入全部停用（等同沒裝）。
- `candidates`：只放檔名，限定 `~/.pi/agent` 直下的 `.md`。順序不重要，實際清單會重新排序（`AGENTS.md` 最前）。
- 這個檔不進模型 context，純粹是本機偏好。

session entry（寫在會話紀錄裡，不會送進模型）：

```json
{ "type": "custom", "customType": "agentrule.pick", "data": { "file": "sasa.md" } }
```

`file: null` 表示「這個會話明確選擇用預設 `AGENTS.md`」。

## 安裝與部署

### 全域（建議，對所有專案生效）

複製到 `~/.pi/agent/extensions/agentrule.ts`，`/reload` 或重開 pi。擴展目錄是自動掃描的，不用改 `settings.json`。

### 專案層（只讓這個專案載入這個擴展）

複製到 `<專案>/.pi/extensions/agentrule.ts`，同樣 `/reload` 或重開。要注意：

- **候選檔仍然只從全域 `~/.pi/agent` 讀**，因為 `getAgentDir()` 指向的是全域 agent 目錄。專案層安裝只是「讓這個專案載入這支程式」，不是「把候選池搬到專案」。
- 狀態檔也還是寫在全域，所以同一台機器上全域與專案層同時安裝時，兩邊會共用同一份 `enabled` / `candidates`。**只裝一處**，避免自己跟自己打架。
- 如果你要的是「專案自己的規則檔清單」，這個擴展不是那個工具——專案的 `AGENTS.md` 本來就會照常注入。

### 前置條件

- 只有 TUI 模式會互動；`pi -p`、RPC、JSON 模式會安靜跳過。
- 需要 `@earendil-works/pi-coding-agent` 與 `@earendil-works/pi-tui`，pi 本身已提供。

## 常用情境

**切人格**：全域放 `AGENTS.md`（正本）、`sasa.md`、`yoyo.md`，`/agentrule` 把三份都勾起來 → 之後每次開新會話挑一份。

**只想安靜**：`/agentrule` 把開頭選單切 OFF。整個擴展停用，恢復 pi 原生行為。

**實驗新規則**：新增 `draft.md` → `/agentrule` 勾它 → 開新會話選它 → 不滿意就取消勾選、刪檔，正本沒被動過。

**接續昨天的工作**：直接 `pi -c` / resume，不會被再問一次，沿用昨天那份。

## 已知限制

- 候選池是「全域目錄直下」，不吃子目錄（例如 `~/.pi/agent/rules/*.md`）。
- 只取代「規則檔」這個位置，不會動 `--append-system-prompt`、`sections`、skills、專案 context 的其他部分。
- 狀態檔是純 JSON，多人共用同一台機器／同一個 agent 目錄時會共用偏好。
- 選單是 overlay，開著的時候按鍵會先被它吃掉，要用 `Esc` 離開。

## 驗證方式（改動後自己跑）

1. 語法／載入：`pi -p "回覆兩個字：完成"`，能正常回話代表擴展載入沒炸。
2. 互動：開一個新會話，看開頭有沒有選單；選一份後問模型「你收到的規則第一行是什麼」，答案應該來自選定檔。
3. 隔離：同時開兩個新會話，各選不同檔，分別問同一題，答案應該不一樣。
4. 開關：`/agentrule` 切 OFF，重開新會話，選單不該出現。
