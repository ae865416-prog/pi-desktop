# ADR-0003 四段權限：靠 `--tools` 白名單＋自家 extension 審批

- 狀態：已決定（2026-12-05）；已實作；**2026-12-08 修訂成四段**（原本的「全開」改名「僅工作區」，另加「完全權限」）
- 關聯：ADR-0002、ADR-0009

## 背景

需求：對話框左下角 —— ①僅可查看（不能用任何寫入工具）②工作區內高危險動作要先確認 ③不彈窗但仍限制在工作區（原本叫「全開」）④完全權限（不彈窗也不限路徑，跟 pi 預設一樣）。

## 查證結果（重要）

**pi 本身沒有逐次審批機制。** `docs/security.md:3` 原文：「Pi can read, change, and execute files with the permissions of the account that started it, and **it does not ask for approval before every tool call**.」
所以第 ② 段必須由外殼自己補，不能假設 pi 內建。

## 決策

### ① 僅可查看

啟動參數 `--tools read,grep,find,ls`。
`docs/cli.md:132` 已查證：預設工具是 `read, bash, edit, write`；**`--tools` 給純名稱會整個替換**（所以要全部列出），或用 `+name/-name` 增量式。
→ 不給 `bash`／`powershell`／`write`／`edit`／`codemode`。
另外在 system prompt 追加一句「本模式只能讀取，任何寫入都會被拒絕」，避免模型反覆硬幹。

### ② 危險動作需確認

預設工具 + 自家 extension `pi-desktop-gate.ts`：

- 用 `pi.on("tool_call", async (event, ctx) => …)`（`docs/extensions.md` 第 973–1005 行區段，回 `{block:true, reason}` 可擋）。
- 判定危險：
  - `write`、`edit`：一律
  - `bash`／`powershell`：命令字串比對破壞性樣式（`rm -rf`、`del /f`、`git reset --hard`、`git clean -fd`、`format`、`diskpart`、`shutdown`、`curl … | sh`、`npm publish`、`Remove-Item -Recurse` 等）
  - **寫入目標路徑不在工作區內 → 直接 block**（不彈窗，`reason` 說明）
- 確認動線：`await ctx.ui.confirm(...)` → pi 發出 `extension_ui_request{method:"confirm"}`（`docs/rpc-extension-ui.md:48`）→ GUI 彈 shadcn Dialog → 回 `extension_ui_response{id, confirmed}`。
  - pipeline 被取消（對話框關閉）＝ `cancelled:true` ＝ 當作拒絕。
  - **失敗預設 fail-closed**（ADR-0009）：extension 拋錯、IPC 斷線、30 秒無回應 → 一律視為拒絕，並在 UI 顯示紅色橫幅。

### ③ 僅工作區（`full`）

同一份 extension 讀 tier 狀態檔後直接放行審批。
**但不代表可以出界**：路徑 canonicalize 後不在工作區內仍直接 block，③ 只是「不彈窗」，不是「解除邊界」。

### ④ 完全權限（`unrestricted`，2026-12-08 新增）

使用者要的是「跟 pi 自己的預設一樣」：不彈窗、**也不限路徑**（pi 本來就能讀寫整顆硬碟）。
實作上 `pi-desktop-gate.ts` 在 `tool_call` 最前面看到 `unrestricted` 就 `return`，連路徑閘門都不套；
`--tools` 也不加。

差別一句話：③ 是「不煩我，但只能在工作區裡」，④ 是「完全不管」。UI 上用 hint 標清楚，
預設值維持 `confirm`，不因為多一檔就放寬。

### 路徑閘門（前三段共用）

`read`／`ls`／`grep`／`find` 只做路徑 resolve，**不限制在 cwd 內**（`dist/core/tools/path-utils.d.ts` 只有 `resolveToCwd`），所以模型可以 `read` `~/.ssh/id_rsa` 再原封不動吐出來。
→ readonly／confirm／full 三段全部走同一支 extension 做 canonicalize + 工作區前綴比對，逃出去就 `{block:true, reason:"路徑不在工作區"}`；只有 `unrestricted` 不套。

### 切換策略

tier 寫在 `%APPDATA%\pi-desktop\gate.json`，extension 每次 `tool_call` 讀一次（成本可忽略）。
- ② ↔ ③ ↔ ④：熱切，即時生效。
- ① ↔ 其他：`--tools` 是**啟動參數**且 RPC 沒有 `set_tools` → 必須重啟子進程，再 `switch_session` 接回同一份對話。UI 要明確顯示「切換權限中…（重啟 pi）」，約 1–2 秒。

## 後果與風險

- 完整的高危險操作與分支策略見 ADR-0009。
- 確認框是同步阻塞：使用者不回應，agent 就停在那。GUI 必須提供「取消／拒絕」且不能讓對話框被誤關而無回應。
- 危險樣式清單永遠不完整（假陰性）。第一版定位為「防手滑」，不是沙箱；真正的隔離要靠 ADR 之外的容器化（`docs/containerization.md`）。
- extension 需要放在 pi 找得到的位置：全域 `~/.pi/agent/extensions/` 或專案 `.pi/extensions/`（專案位置要專案被信任後才載入），或用 `-e <path>` 指定。GUI 啟動時用 `-e` 明確掛載最可控。
