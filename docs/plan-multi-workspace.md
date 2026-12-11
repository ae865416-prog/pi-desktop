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
  只有 `ExitPayload.pid` 拿來分辨「舊世代的殘響」（`rpc.rs:51-58`）。
- `kill_child(app)`（`rpc.rs:328`）＋`kill_tree(pid)` 已經有
  「bun 啟動殼 → node 小孩」整棵樹砍掉的邏輯，多實例時直接複用。
- 權限：`write_gate_tier(&gate_file, tier)` 寫**唯一一份** `gate.json`。
  多實例若共用同一份，切 A 會話的權限會蓋到 B → 每顆進程要吃自己的 gate 檔。
- 專案信任（ADR-0009）：`rpc_start` 會 `trust::read_decision(trust::state_file(&app), &cwd)`，
  信任檔是全域一份、**以工作區路徑為鍵**，所以多實例不用改（同一個 cwd 共用同一筆答案）。
- 外部檔授權白名單在 `src-tauri/src/files.rs` 的 `ExternalAllowlist`，目前是全域一份。
- 工作區目前只有一個：`settings.workspace`（見 `src/lib/settings.svelte.ts`），
  `rpc.start(cwd, tier, keep)` 的 `cwd` 就是它。

### 前端：`rpc.svelte.ts` 是「單一會話」的巨人（1576 行）

- `rpc.items`（對話串流）、`rpc.streaming`、`composer.draft`／`composer.images`
  （輸入框草稿）全部是**單一實例的 state**。
  **（盤點更正）`rpc.changes` 不存在**：右側變更清單是 `operations.svelte.ts` 的
  `operations.documents`，而它只是 `rpc.items` 的推導 getter（自己沒有 state）；
  真正要拆的是 `changes.svelte.ts`（檢視器狀態：現在看哪個檔、diff／純內容、payload 快取）。
- `rpc.svelte.ts` 還有別人沒注意到的單例：`sessions` 清單、`#usageTicker`／
  `#generationTimer` 兩顆計時器、模型／思考等級的「套用過」旗標、TTFT／速度統計。
  這些都要跟著會話走，否則兩個會話同時跑會互踩。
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
  避免一次改到爆；**已於第 1 期實作**）：
  - `rpc_open_session(sessionId, cwd, sessionFile, extraArgs, tier) -> RpcStartInfo`
  - `rpc_send(sessionId | null, line)`（`null` ＝「池裡只有一顆就送它」，多顆回 Err）
  - `rpc_close_session(sessionId | null)`
  - `rpc_pool_status() -> Vec<PoolEntry{ sessionId, pid, workspace, tier, alive, runningMs }>`
- **並行上限**：`MAX_SESSIONS = 6`（常數，超過就回 `Err` 讓 UI 提示「先關一個」；
  同一個 sessionId 重開不算新增，先砍舊的再開）。
- **每顆進程一份 gate 檔**：`<app config>/gates/<session_id 正規化>-<雜湊8碼>.json`，
  `PI_DESKTOP_GATE_FILE` 指到它 → 切權限只影響那一顆。
  雜湊是必要的：只把非法字元換成 `_` 會讓 `a/b` 跟 `a_b` 撞成同一份。
  legacy 會話（`rpc_start`）仍用舊的 `<app config>/gate.json`。
- **事件**（第 1 期實際作法）：新的帶 `sessionId`，舊的裸 payload 只由 legacy 會話發，
  第 2 期前端改完就拔掉舊的：
  - 新：`rpc://session-record` `{ sessionId, record }`、`rpc://session-stderr` `{ sessionId, line }`、
    `rpc://session-exit` `{ sessionId, pid, code }`
  - 舊：`rpc://record`／`rpc://stderr`／`rpc://exit`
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

### 第 2 期實際作法（跟上面草案不完全一樣，以這為準）

元件一律**不改 import**：`rpc`／`operations`／`changes`／`composer` 還是同名 facade，
只是讀寫都轉到「active 那一顆會話」。

- `rpcSession.svelte.ts`（原 `rpc.svelte.ts` 整份搬過去）：`class RpcStore` 本身
  就是一顆會話，constructor 收 `key`（＝ Rust 的 sessionId）＋`workspace`，
  並在裡面 `new OperationsStore(this)`／`new ChangesStore(this)`／`composer`。
  自己的 items／streaming／pending／統計／兩顆計時器本來就是實例欄位，
  同時跑兩顆互不干擾。
- `sessions.svelte.ts`：`#runtimes = $state(new Map())`、`order`、`activeId`；
  `openWorkspace(cwd)` 找同工作區（或尚未綁定的空殼）再啟動、`activate(key)`、
  `close(key)`（收進程再移除，一顆不剩就補空殼，維持 active 永不為 null）。
  建構時先擺一顆空殼：元件的第一次渲染就會讀 `rpc.items`，active 不能是 null。
- `active.ts`：零 runtime import 的插槽（`bindActiveSession`／`activeSession`／
  `proxyFor`）。這是為了避開 ESM 迴圈：facade 要拿 active，`sessions` 又要 import
  各 store 的 class。`proxyFor` 做的就三件：讀轉到 active、寫寫回 active、函式自動
  bind 到那一顆（不然 `this` 會是 proxy）。
- `rpc.svelte.ts`：只剩 facade＋`export * from "./rpcSession.svelte.js"`（型別全部照舊），
  外加一個 override：`start(cwd, …)`＝`sessions.openWorkspace(cwd)` 後再叫那一顆的
  `start`（「換工作區」在 UI 上就是換一顆會話）。
- 命令全部帶 `sessionId`；事件只聽 `rpc://session-*` 並按 `payload.sessionId` 過濾，
  舊的裸 payload 事件前端已不再聽（Rust 端 legacy 路徑留給舊介面）。
- 開發期在 `rpc.svelte.ts` 尾部掛 `window.__pi = { rpc, sessions }`（`import.meta.env.DEV`
  才會有），CDP 驗收直接看每顆會話的 pid／items／changes／draft。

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

0. **盤點落地** ✅（兩個更正：`rpc.changes` 不存在→`operations`／`changes` 兩個 store；
   前端單例還多了 sessions 清單與兩顆計時器）
1. **Rust 進程池** ✅ `RpcPool`＋`rpc_open_session`／`rpc_close_session`／`rpc_pool_status`＋
   事件帶 sessionId＋每 session gate 檔＋`MAX_SESSIONS`；舊命令轉呼叫，現有前端不動也能跑。
   測試：池滿拒絕、沒指名且多顆要報錯、gate 檔不撞名、payload 帶 id、**兩顆 pi 真的同時跑**。
2. **前端分層** ✅ `sessions.svelte.ts`＋`active.ts`（插槽）＋`rpc.svelte.ts` 只剩
   facade；`operations`／`changes`／`composer` 都變成一顆會話一份、對外同名 facade。
   CDP 實機驗收：兩顆會話同時跑（pid 22212／15888）、各自拿到自己的 pi sessionId、
   inactive 那顆的 `get_state` 不會污染 active、`s1.changes.open=true` 不影響 `s2`、
   關掉 s2 後該 pid 真的消失且 pool 只剩 s1；1 顆會話時畫面跟改動前一模一樣。
3. **多工作區** ✅ `settings.workspaces` 持久化（舊的 `workspace` 讀進來就升級成
   `[workspace]`，實測清掉欄位重載後有還原）；新增 `WorkspaceTree.svelte`（一顆工作區
   一個節點：展開／收起、`+` 開或重開會話、`...` 切換／開新會話／在檔案總管顯示／
   重新整理／從左欄移除）；新增 `workspaceSessions.svelte.ts` 按工作區快取會話清單。
   收合使用中那顆時，下面的會話卡也一起收（`bind:activeCollapsed`）。
   移除工作區會把那顆還活著的 pi 一起收掉，不留下看不見的背景進程。
   實機驗：兩顆工作區同時跑（pid 5692／3352）、切換後 active 跟著換、
   移除後那顆 pid 消失且 `workspaces` 只剩一筆、舊設定自動升級。
4. **條件式分頁** ✅ `SessionTabs.svelte`：只看 `sessions.openSessions`（真的被開過才算，
   空殼不進分頁），`>= 2` 才畫、關回 1 個就消失。標籤＝工作區名（同工作區多顆
   補 `#2`），✕＝`sessions.close(key)`（收進程＋移除 runtime，關掉 active 時新手
   的分頁也會同步 `settings.workspace`）。
   **`+` 的語意改了**：同一個工作區再按 `+` 就是再開一顆（`sessions.openNewIn`），
   手上那顆不動；只有「沒開過的空殼」才拿來重用。
   實機驗：同工作區兩顆同時跑（pid 19448／9908）、兩個分頁標籤正確、
   草稿分開（D1／D2 互不影響）、關 #2 → pid 消失、分頁列消失。
5. **狀態圈圈＋提示音** ✅ `sessionStatus.ts`（running／done／idle）＋`StatusDot.svelte`
   （琥珀呼吸／亮綠／灰，分頁列與左欄工作區節點共用）；`RpcStore.unread` 由
   `agent_settled` 設（只在「不是正在看的那顆」才設），`sessions.activate()` 與視窗
   focus 都會熄掉它；「是不是正在看」經由 `active.ts` 的插槽轉給 sessions store，
   避免 rpcSession ↔ sessions 循環 import。提示音 `sound.svelte.ts`（Web Audio 合成
   880→1320Hz 三角形波，音量 0.05），`settings.soundEnabled` 持久化，
   標題列一顆喇叭開關。實機驗：別分頁跑完→綠圈＋`unread=true`（音效路徑無例外、
   AudioContext 進到 running）、點進去→變灰、樹上的節點圈圈同步變綠。
6. **整體驗收** ✅ 三個工作區（主 repo／`tmp/ws-a`／`tmp/ws-b`）同時各跑一輪真的模型：
   三顆 pi（pid 15956／14772／15548）同時串流，各自寫出 `note.txt`（c／a／b）互不串線，
   `operations.documents` 各自累積自己的檔；全部關掉後 `rpc_pool_status` 回空、
   工作管理員只剩本喵自己那顆 `pi.exe`。`cargo test` 75 passed、`svelte-check` 0 errors、
   `npm run build` 綠；`npx tauri build --no-bundle` 的 release exe 跑起來後真的又
   spawn 了一顆 `pi.exe`（＝前端 boot 完、還原工作區、接上 RPC）。

## 四、風後來補的兩個要求（六期之後落地）

1. **點既有會話＝開一顆新的 pi 並估一個分頁**（不是把手上這顆重開）。
   `sessions.openSessionIn(workspace, sessionPath, title)`：
   - 已經開著同一個會話檔（`sessionFile` 或 `sessionPath` 對得上）→ 只切回那顆分頁，不重開；
     不然連點兩下就會兩顆 pi 同時寫同一份 jsonl。
   - 否則向 `openNewIn` 要一顆（空殼優先）再 `start(workspace, tier, sessionPath)`。
   - LeftPane 的會話列、WorkspaceTree 下層的會話都走這支。
2. **分頁標題＝會話標題前幾個字**（12 字，超過加 `…`），未對話的新會話用「新會話」，
   撞名才補 `#2`。標題來源：`RpcStore.sessionTitle`（接續舊會話就從清單抓 title；
   新會話在第一句訊息送出時取那一句；`newSession()` 清回 null）。

實機驗：點兩個舊會話 → 兩顆 pi、兩個分頁帶各自標題；再點回第一個 → 不新增進程、只切分頁；
`+` → 分頁「新會話」，一送訊息就變成那句的前 12 字。

## 五、驗收條件（抄自風的需求，不要偷減）

- 兩個以上會話同時跑，訊息與右側變更清單互不干擾、各自累積。
- 關分頁 → 該 `pi` 子進程真的死掉（工作管理員看不到）；上限 6 個。
- 左側多工作區樹：新增／展開收起／`+` 新會話／`...` 移除工作區與檔案總管。
- 只有 1 個會話時看不到分頁列；第 2 個開起來才出現；關到 1 個又消失。
- 三色圈圈：執行中呼吸、完成亮綠、閒置灰；綠燈要等使用者點進去看才轉灰。
- 完成提示音在失焦或看別的分頁時響，可靜音。
- `cargo test`、`svelte-check` 全綠；`npx tauri build --no-bundle` 出的 exe 實機 OK。

## 六、合併後的補強（main 上直接做）

風驗收後追加的六條，全部落地並經 CDP 實機驗證：

1. **分頁持久化**：`settings.openTabs`（`{ workspace, sessionPath, sessionFile, title }` 陣列）
   ＋`settings.activeTab`。重開程式把分頁擺回來，但**只 spawn 上次看的那一顆**，
   其餘是休眠分頁（`opened && !running`），點到才 `start()` 接續。
   `#persistTabs()` 用 `$effect.root` 監看 `openSessions`／順序／標題／active 索引。
2. **重載 webview 的孤兒進程**：`sessions.reconcilePool()` 在 boot 時先把 Rust 池裡
   不屬於「正在跑的分頁」的 sessionId 收掉 —— 前端 key 每次重載都從 `s1` 重數，
   不收就會讓舊進程的事件串到新的休眠分頁。
3. **6 個上限前端先擋**：`MAX_SESSIONS`／`atCapacity`，`openNewIn()` 滿了就回 `null`
   ＋toast「最多同時 6 個會話，先關一個再開」，不會先 spawn 才吃到後端錯誤。
4. **拔掉 legacy**：Rust 刪 `rpc_start`／`rpc_stop`／`LEGACY_SESSION_ID`／裸 payload
   事件／`ExitPayload`／`gate_file_path`／`legacy` 參數；`rpc_set_tier` 不再寫全域
   `gate.json`（不指名就是所有會話各自寫自己的）。前端刪 `RpcStore.openSession()`
   以外的舊入口（該方法保留給「重啟這一顆」語意）。
5. **分頁列操作**：拖曳排序（`sessions.moveTab`）、中鍵關閉、右鍵選單
   （關閉這個／關閉其他／關閉全部）、橫向滾動列隱藏卷軸。
6. **標題同步＋模型重試**：`#syncTitleFromList()` 在每次 `loadSessions()` 後把
   pi 的 title 回寫到分頁；`agent_settled` 順手拉一次清單。`probe_models` 失敗時
   模型位置變「重試模型清單」按鈕。

實機證據：3 分頁重載後 2 休眠 1 活（pool 只剩活的那顆）；點休眠分頁 → 新 pid ＋歷史回來；
中鍵關分頁 → 該 pid 消失；拖曳後 `settings.openTabs` 順序跟著變；開到 6 顆後第 7 個
被擋下並跳 toast；700px 窄視窗 6 個分頁橫向滾動不破版。

## 七、最後三條待辦（已清）

### 1. 執行期快照老是舊的（真因：寫的和讀的不是同一個檔）
- extension 用 `resolve(GATE_FILE, "..", "runtime-tools.json")`，第二期之後 gate 檔搬到
  `<app config>/gates/`，快照就跟著跑去 `gates/runtime-tools.json`；
  而 Rust 的 `read_runtime_snapshot()` 讀的是 `agent_dir()/runtime-tools.json` —— 兩邊不同檔，
  GUI 永遠看到一份早就過期的東西（實測：畫面顯示 Dec 10 22:19，真正的檔案是 Dec 11 22:59）。
- 修法：`rpc_open_session` 用 `PI_DESKTOP_RUNTIME_FILE` 指定**每顆會話自己的**快照檔
  （`<app config>/runtime-tools/<id>-<hash8>.json`），Rust 讀「最新寫入的那份」；
  舊位置（`<app config>/runtime-tools.json`、`~/.pi/agent/runtime-tools.json`）只在
  新位置完全沒東西時才退回去讀，**不跟舊檔混在一起比 mtime**。
- extension 寫入時機從 `session_start`／`turn_end` 擴到 `session_start`／`agent_start`／
  `agent_settled`／`turn_end`，整輪過程都看得到現在的狀態。
- 工具頁給三種誠實狀態：沒快照（「重讀」＋「啟動 pi 並取快照」）、快照但 pi 沒跑
  （「pi 沒在跑，快照不會更新」）、快照超過 30 分（提醒）。沒綁工作區就寫「先在左欄挑一個工作區」。

### 2. `readonly` 沒重啟 → 工具宣告還在
- `--tools read` 只在 spawn 那一刻決定，光改 gate 檔只擋得住呼叫、收不掉宣告。
- `RpcStore.setTier()`：進出 readonly 就 `start()` 重啟一次（串流中不改，狀態列提醒）。
- 實測：`unrestricted` → `readonly`，pid 17592→11148，快照 `active` 從 27 支變 `["read"]`；
  切回 `full`，pid 再換、`active` 回到 27。

### 3. 工作區沒綁定 → pi 不啟動、快照不刷新
- 已由上面的工具頁狀態處理（那一句「先在左欄挑一個工作區」就是它）。

測試：`cargo test` 76 passed（新增 `tools::tests::newest_runtime_snapshot_wins`：驗
「取最新寫入」、「新位置優先於舊位置」、「新位置空時退回舊位置」、「空快照不算有快照」）。
