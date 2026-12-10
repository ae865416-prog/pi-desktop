# 計畫：多工作區並行架構（多實例 RPC 進程池／會話燈號／完成提示音）

> 2026-12-10 風指定的最終項目。**尚未動工**，這份就是規格＋現況盤點＋實作分期。
> 分支：`feat/multi-workspace`（做完驗收 OK 才合回 `main`）。
> 動工前先讀 `docs/HANDOFF.md` 的踩坑（尤其「exe 比源碼舊」與 CDP 驗證的 module 分身陷阱）。

---

## 一、現況盤點（做完就知道要動哪幾支）

### Rust 後端：單一進程，全域一把鎖

- `src-tauri/src/rpc.rs:25-33`
  ```rust
  pub struct RpcSession { child: Child, stdin: ChildStdin, pid: u32 }
  pub struct RpcState(pub Arc<Mutex<Option<RpcSession>>>);   // ← 只有一個
  ```
  全 App 只跑一顆 `pi`，`rpc_start` 進場第一件事就是把舊的 `kill()` 掉（`rpc.rs:255-263`），
  所以「切換會話」其實是「殺掉重開」。
- 事件 `rpc://record`／`rpc://stderr`／`rpc://exit`（`rpc.rs:20-22`）**不帶 session 身分**，
  只有 `ExitPayload.pid` 拿來分辨「舊世代的殘響」（`rpc.rs:52-58`）。
- `kill_child(app)`（`rpc.rs:328-346`）＋`kill_tree(pid)`（`rpc.rs:349-366`）已經有
  「bun 啟動殼 → node 小孩」整棵樹砍掉的邏輯，多實例時直接複用。
- 權限：`write_gate_tier(&gate_file, tier)` 寫**唯一一份** `gate.json`。
  多實例若共用同一份，切 A 會話的權限會蓋到 B → 每顆進程要吃自己的 gate 檔。
- 外部檔授權白名單在 `src-tauri/src/files.rs` 的 `ExternalAllowlist`，目前是全域一份。
- 工作區目前只有一個：`settings.workspace`（見 `src/lib/settings.svelte.ts`），
  `rpc.start(cwd, tier, keep)` 的 `cwd` 就是它。

### 前端：`rpc.svelte.ts` 是「單一會話」的巨人（1576 行）

- `rpc.items`（對話串流）、`rpc.changes`（右側變更清單）、`rpc.streaming`、
  `composer.draft`／`composer.images`（輸入框草稿）全部是**單一實例的 state**。
- `loadSessions()`／`refreshSessions()`（`rpc.svelte.ts:487,510`）掃
  `~/.pi/agent/sessions/<cwd-hash>` 目錄，回 `SessionMeta[]`；目前只按 cwd 分組，
  沒有「工作區 → 會話」的樹。
- `LeftPane.svelte`（1017 行）目前的結構：上方單一工作區按鈕列 → 會話清單（扁平）
  → 每個會話右鍵有置頂／改名／刪除。要改成「工作區父節點 + 子會話」。
- `CenterPane.svelte`（69 行）很薄：`<MessageList/> <Composer/> <ImageLightbox/>`，
  沒有分頁概念，標題列是 `settings.workspace` 的檔名。

---

## 二、目標架構（前後端資料結構）

### Rust：`HashMap<String, SessionRuntime>`

```rust
pub struct SessionRuntime {
    session_id: String,      // GUI 發的 key（＝ pi 的 session 檔 id）
    workspace: String,       // cwd（絕對路徑）
    child: Child,
    stdin: ChildStdin,
    pid: u32,
    gate_file: PathBuf,      // 每個 session 一份（見下）
    tier: Tier,
    started_at: Instant,
}

pub struct RpcPool(pub Arc<Mutex<HashMap<String, SessionRuntime>>>);
```

- 新命令（舊的 `rpc_start`／`rpc_send`／`rpc_stop` 保留簽名，內部轉呼叫新的，
  避免一次改到爆）：
  - `rpc_open_session(sessionId, cwd, sessionFile, tier) -> RpcStartInfo`
  - `rpc_send(sessionId, line)`
  - `rpc_close_session(sessionId)`
  - `rpc_pool_status() -> Vec<PoolEntry{ sessionId, pid, cwd, alive }>`
- **並行上限**：`MAX_SESSIONS = 6`（常數，超過就回 `Err` 讓 UI 提示「先關一個」）。
- **每顆進程一份 gate 檔**：`<app data>/gates/<session_id>.json`，
  `PI_DESKTOP_GATE_FILE` 指到它 → 切權限只影響那一顆。
- **事件路由帶 session_id**：
  ```rust
  #[derive(Serialize, Clone)]
  struct RecordPayload { sessionId: String, record: serde_json::Value }
  struct ExitPayload { sessionId: String, pid: u32, code: Option<i32> }
  ```
  之後新增的 `rpc://file-change`（若要做）也一樣。
- 進程死掉時要從 map 移除（讀執行緒發現 EOF 就 `remove(session_id)`），
  前端據 `rpc://exit` 把該分頁標成「已結束」。

### 前端：`sessions.svelte.ts`（新 store）＋ 每會話一份 runtime

```
workspaces: Workspace[]        // 持久化在 settings.json 的新鍵 `workspaces`
  id, path, name, pinned                                   ← 父節點
sessionRuntime: Map<sessionId, SessionRuntime>
  sessionId, workspaceId, title, status: "running"|"done"|"idle",
  items: ChatItem[], streaming, changes: Change[], draft, images,
  tier, model, unreadDone: boolean
activeSessionId: string | null
```

- **狀態機**：`idle → running`（送 prompt／工具在跑）→ `done`（turn 結束、且
  使用者當下不在這個分頁／視窗沒焦點 → `unreadDone = true`）→ 點進去後 `idle`。
- `rpc.svelte.ts` 的既有欄位改成「目前 active 會話的 view model」：
  `get items() { return runtime(activeSessionId)?.items ?? [] }`，
  元件幾乎不用改（`MessageList`／`Composer`／右側 Changes 都照舊讀 `rpc.*`）。
- 事件進來的分流：`onEvent(payload)` 按 `payload.sessionId` 寫進對應 runtime；
  只有 `sessionId === activeSessionId` 時才同步 `rpc.items`（避免無謂重繪）。
- `changes.svelte.ts` 目前是單一清單，要改成 per-session（key 一樣是 sessionId）。

### UI 三處

1. `LeftPane.svelte`：`{#each workspaces}` → 父節點（名稱＋hover 完整路徑＋`+`＋`...`
   選單）→ 展開後列該工作區會話，保留置頂／改名／刪除，最左邊加狀態小圈圈。
2. `CenterPane.svelte`：`{#if openSessions.length >= 2}` 才顯示 `SessionTabs`；
   標籤＝`工作區名 · 會話標題 ●`＋`✕`。切分頁只換 `activeSessionId`，
   各分頁的 items／draft／images／changes 都留在自己的 runtime 裡。
3. **狀態圈圈元件** `StatusDot.svelte`：`running` → 琥珀 `animate-pulse`；
   `done(unread)` → 亮綠實心；`idle` → 灰。LeftPane 與分頁標籤共用同一顆。
4. **提示音** `sound.svelte.ts`：Web Audio 合成兩音（例：880Hz→1320Hz，各 90ms，
   gain 0.05，`triangle`），首次播放前 `resume()` 解鎖音訊；`settings.soundEnabled`
   持久化，頂部標題列／設定頁各給一顆靜音開關。

---

## 三、分階段實作（每一步都要能 `cargo test` ＋ `svelte-check` 綠）

0. **盤點落地**：把上面「現況盤點」的假設逐條驗一次（`rpc.rs` 的行號、event payload、
   `changes` 是否真的單例），有出入先改這份文件。
1. **Rust 進程池**（不動前端）：`RpcPool` ＋ 新命令 ＋ session_id 路由 ＋ 每 session gate 檔
   ＋ `MAX_SESSIONS`。舊命令轉呼叫，讓現有前端繼續動。加單元測試：
   池滿拒絕、關閉後移除、事件 payload 帶 id、gate 檔路徑不互相覆蓋。
2. **前端分層**：新增 `sessions.svelte.ts`，`rpc.svelte.ts` 改成 active 會話的 view model；
   `changes` per-session。先在「1 個會話」情境下確認行為與現在一模一樣（回歸點）。
3. **多工作區**：`settings.workspaces` 持久化、LeftPane 樹狀、`+` 開新會話、
   `...` 移除工作區／檔案總管。舊的 `settings.workspace` 讀進來時自動升級成
   `workspaces[0]`。
4. **條件式分頁**：`openSessions >= 2` 才顯示；✕ 關閉＝`rpc_close_session`；
   關到剩 1 個自動收起來。
5. **狀態圈圈＋提示音**：狀態機、`StatusDot`、`sound.svelte.ts`、靜音開關。
6. **整體驗收**（CDP）：同時開 3 個工作區各跑一輪、確認串流不串線、變更清單各自累積、
   關分頁後 `pid` 真的消失（`rpc_pool_status` 對照 `Get-Process pi`）、
   音效在失焦分頁完成時響、`Esc`/切換分頁不丟草稿。

## 四、驗收條件（抄自風的需求，不要偷減）

- 兩個以上會話同時跑，訊息與右側變更清單互不干擾、各自累積。
- 關分頁 → 該 `pi` 子進程真的死掉（工作管理員看不到）；上限 6 個。
- 左側多工作區樹：新增／展開收起／`+` 新會話／`...` 移除工作區與檔案總管。
- 只有 1 個會話時看不到分頁列；第 2 個開起來才出現；關到 1 個又消失。
- 三色圈圈：執行中呼吸、完成亮綠、閒置灰；綠燈要等使用者點進去看才轉灰。
- 完成提示音在失焦或看別的分頁時響，可靜音。
- `cargo test`、`svelte-check` 全綠；`npx tauri build --no-bundle` 出的 exe 實機 OK。
