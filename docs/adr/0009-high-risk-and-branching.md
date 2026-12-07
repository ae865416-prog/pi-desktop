# ADR-0009 高危險操作清單與分支策略

- 狀態：已決定（2026-12-05）；尚未實作
- 關聯：ADR-0003（權限）、ADR-0004（會話）、ADR-0006（右欄）、ADR-0008（工具鏈）

## 背景

這支 GUI 會 spawn pi 子行程、直接讀寫使用者的 session 檔、改動使用者的工作區檔案。
先把「會弄壞東西的操作」與「實作風險高的模組」分開定調，避免做到一半才發現某個決定會傷到 main。

## 一、四項定案（2026-12-05 使用者拍板）

| 題目 | 決策 | 理由 |
|---|---|---|
| 刪除會話 | **走資源回收桶**（Rust `trash` crate `5.4.0`，已查證 crates.io 最新穩定版，`rust-version 1.87.0` ≤ 本機 1.100.1） | 誤刪可救；直接 `remove` 不可逆 |
| ② 審批失敗預設 | **fail-closed**（擋）＋ 30 秒無回應自動拒絕 | 漏擋=檔案被改；多擋一次只是煩 |
| 專案信任 | **每個資料夾問一次**，答案存 GUI 自己的 `state.json`，spawn 時傳 `-a`／`-na`；**絕不寫 `~/.pi/agent/trust.json`** | 不動使用者的 pi 全域狀態；TUI 與 GUI 互不干擾 |
| 同工作區多視窗 | **上鎖，只准一個 owner** | pi 端沒有檔案鎖，兩個進程開同一 session 會互踩 |

### 專案信任的查證依據

`docs/security.md:72-78`：Print／JSON／RPC 模式**無法顯示內建 trust 提示**；若無命令列覆寫、extension 決定或已存決策，`defaultProjectTrust: "ask"`（預設值）會**靜默跳過**專案受保護資源（專案 `.pi/settings.json`、專案 extensions、專案 skills）。
→ 不處理的話，GUI 內跑的 agent 行為會跟 TUI 不一致，且使用者完全看不到原因。
`docs/cli.md:304`：`-a`／`--approve` 與 `-na`／`--no-approve` 優先於一切（`docs/security.md:58-60` 決策順序第 1 步就是命令列覆寫）。

## 二、執行期高危險操作（app 對使用者機器做的事）

| # | 操作 | 危險 | 防護（必須實作） |
|---|---|---|---|
| 1 | 刪除 session 檔 | `*.jsonl` + `*.jsonl.acp.json` 不可逆 | `trash::delete` 丟回收桶；二次確認 Dialog 顯示檔名／大小／時間；只刪「本程式掃出的清單」內的路徑 |
| 2 | spawn／kill pi | 關窗沒殺乾淨→孤兒進程吃記憶體；雙開互踩 | Windows **Job Object** 綁子進程生命週期（`kill_on_drop` 不夠，孫進程會逃）；工作區鎖檔（下節） |
| 3 | 載入 session | 載入後自動壓縮會 **append `CompactionEntry` 回同一份 JSONL**（`docs/compaction.md:48`）＝GUI 會改到歷史檔 | 無法避免（那是 pi 的設計）。UI 在首次壓縮時標「已寫回歷史檔」，讓使用者知道發生什麼 |
| 4 | 碰 pi 全域設定 | `~/.pi/agent/settings.json`、`trust.json`、`auth.json` 是 TUI 也在用的 | **唯讀**，一個 byte 都不寫（見第三節紅線） |
| 5 | 掛 extension | 裝全域會影響使用者**每個** pi 進程 | 只用 `-e <path>` 逐進程載入，永不 `pi install` |
| 6 | 開瀏覽器／開檔 | 模型或網頁誘導可開 `file:///C:/Windows/…`、`javascript:` | scheme 白名單只准 `http`/`https`；檔案路徑必須在工作區內（`canonicalize` 後前綴比對） |
| 7 | gate 判定錯誤 | 擋錯＝agent 癱瘓；放錯＝檔案被改 | ② fail-closed；30s timeout 自動拒絕（reason：`審批逾時，已自動拒絕`）；`extension_error` 事件必須在 UI 跳紅色橫幅 |
| 8 | 顯示完整檔案 | 右欄唯讀，但整包丟回模型會洩漏 secrets | 「右欄檢視」與「送進 context」兩條路徑完全分離，後者只能由使用者明確觸發 |

### 工作區鎖（決策 4 的實作）

```
%APPDATA%\pi-desktop\locks\<sha256(canonicalPath)>.lock   →  { "pid": 1234, "workspace": "...", "sessionId": "...", "since": "ISO" }
```

- 開工作區時 `OpenOptions::new().create_new(true)` 取得；持有到視窗關閉／切工作區才釋放。
- 取得失敗 → 檢查 lock 內的 pid 是否還活著（Windows `OpenProcess`／`tasklist`）：死了視為 stale，提示後接手；活著就拒絕並顯示「此工作區已被另一個視窗開啟（pid 1234）」。
- 應用程式非正常結束留下的 stale lock 同樣由 pid 檢查吃掉，不靠手動清。

## 三、紅線（任何分支都不准越過）

1. 不寫 `~/.pi/agent/` 底下任何檔案（只讀）。
2. 不對全域安裝／解除安裝 pi extensions、packages。
3. 不執行 `git reset --hard`、`git push --force`、`git clean -fd`（專案 `AGENTS.md` 已寫死）。
4. 刪除類操作一律回收桶，禁止 `fs::remove_*` 直接刪使用者資料。
5. `tauri.conf.json` 的 capability 只增不減；新增 permission 要在此 ADR 補一行理由。

## 四、分支策略（依風險排序）

| 分支 | 內容 | 風險 | 為何要獨立 |
|---|---|---|---|
| `x/gate-extension` | `pi-desktop-gate.ts`：三段權限、路徑閘門、審批 UI | **最高** | 它決定每一次 tool call 的結果；bug = 使用者以為 pi 壞了 |
| `x/tier-switch` | 切 ①↔②③ 重啟子進程 + `switch_session` 接回 | 高 | 易漏殺、易重複建 session 檔 |
| `x/session-store` | 列表／載入／**刪除（回收桶）**／工作區鎖 | 高 | 破壞性，且錯刪不可回復 |
| `x/rpc-bridge` | spawn + JSONL 斷行組包 + 事件轉發 | 高 | 錯一個 frame 整個串流就掛，難除錯 |
| `x/trust-flow` | 每資料夾信任詢問 + `-a`／`-na` | 中 | 會改變 agent 載入哪些資源，行為差異難察覺 |
| `feat/scaffold` | Vite／Tauri／Tailwind／shadcn 骨架 | 低 | 壞了只是畫面爛掉 |
| `feat/transcript-ui` | 折疊卡、diff 徽章、圖片、用量條 | 低 | 純前端 |
| `feat/file-pane` | 右欄檔案／diff 檢視 | 低 | 唯讀 |
| `feat/model-picker` | 模型與思考強度切換 | 低 | 純設定寫回 |

合併規則：
- `main` 只收「能 `tauri dev` 起來且既有功能沒壞」的東西。
- `x/*` 分支合併前必須附一份驗收清單（下節）＋標出回滾點（哪一個 commit 之前是安全的）。
- `x/*` 不合併前，`main` 上不得引用其 API（避免半成品依賴）。
- 高風險分支之間**不互相 base**（`x/tier-switch` 不 base 在 `x/gate-extension` 上），否則回滾一個就拖垮另一個。

## 五、驗收清單（各高風險分支的最低門檻）

- `x/gate-extension`：①下 `write`／`bash` 必須被拒且 agent 收到 readable reason；②下允許一次／整類允許／拒絕／逾時四條路徑都走過；③下工作區外路徑仍被擋；關掉 extension 後行為必須與原生 pi 一致。
- `x/tier-switch`：連續切換 10 次不留下孤兒進程（`tasklist | findstr bun` 驗證）；切換後 `get_messages` 與切換前一致。
- `x/session-store`：在 temp 目錄造 3 個假 session 測刪除（含 `.acp.json` 側車）；回收桶內看得到；stale lock 可自動接手。
- `x/rpc-bridge`：一次 `prompt` 到 `agent_settled` 全程事件不遺漏；大訊息（>1MB 工具輸出）不被截斷；子進程 crash 時 UI 顯示錯誤且可重連。
- `x/trust-flow`：未信任資料夾下專案 extension 不載入且 UI 有提示；信任後 `-a` 生效；`~/.pi/agent/trust.json` 內容 mtime 不變。

## 後果

- 多一層鎖與信任詢問＝多兩個使用者可見的摩擦點，但換掉「誤刪」與「靜默載入失敗」兩個致命坑。
- 分支變多、merge 成本上升；以「高風險分支不合併前不被引用」換取 main 永遠可跑。

## 實作補記：`x/trust-flow` 落地

- Rust `src-tauri/src/trust.rs`：`workspace_trust`／`set_workspace_trust` 讀寫
  `<app_config_dir>/state.json` 的 `trust` map，**完全不碰** `~/.pi/agent/trust.json`（驗收看它 mtime 不變）。
- `rpc_start` spawn 前讀答案，決定帶 `-a`（信任）或 `-na`（不信任）；`null` ＝ 沒問過，先照 `-na`。
- 前端 `LeftPane.svelte` 開場若 `trust === null` 就彈一次，三顆按鈕：信任／不信任／稍後再問。
  答完若「正在跑的就是這個資料夾」會 `start()` 重開，`-a`／`-na` 才真的生效。
- 踩過的雷：彈窗條件不能只看 `trust === null`，讀檔還沒回來時也是 `null` → 每次重載都彈。
  現在多一個 `rpc.trustCheckedFor`（讀過哪個資料夾）當守門。
- 「稍後再問」存 `settings`（localStorage）的 `trustSnoozed` 陣列，不進 `state.json`：
  它只是「別再自動彈」，不是答案，混進 `trust` map 會讓 `null`（沒問過）與「跳過」分不出來。
  真的答了（信任／不信任）就 `clearTrustSnooze()` 清掉；左欄那顆信任徽章永遠可以手動叫回彈窗。
