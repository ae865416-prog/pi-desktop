# 計畫：分頁拖出成獨立視窗（Detach）／拖回合併（Dock）

> 2026-12-11 風指定的下一件大事。這份是規格＋現況盤點＋同步方案＋分期。
> 動工前先讀 `docs/HANDOFF.md`（尤其「實機驗證走 CDP」與 `window.__pi` 除錯窗口）。

## 進度

- ✅ **分期 0～5 完成，三輪實機手感微調（含 Chrome 式越線即彈窗）**：
  - `windows.rs`：`detach_session{follow}`（建好視窗 → 90ms 後另開執行緒 `start_dragging()`）、`dock_session`／`list_detached`／`focus_detached`／`set_tab_strip_rect`；`spawn_dock_watcher` **10ms** 輪詢游標＋左鍵。
  - 熱區＝主視窗頂部 **80 CSS px**，左右各 **24 CSS px** 容差（寫進 zone 本體，`scale_factor` 在 Rust 換算）。
  - 候選條件＝聚焦 or 300ms 內有 `Moved`，**唯一一顆時免判斷**；`down→up` 才合併。
  - 前端：pointer events + `setPointerCapture`；**28px** 越線即刻外移（不等放開）；ghost／分頁列顯示看 `detachedIds`。
  - 新視窗建立時**同時種進 `DockTracker`**（否則剛生的視窗在停靠判定裡不存在）。
  - 實機證據：真滑鼠拖 44px 未放開 → 新 target + `start_dragging`；拖回分頁列 → 綠框 → 放開合併，pid 不變；hover 只亮框不合併。
- ✅ **正式版驗過**：`scripts/release-probe.mjs`（`smoke`／`ui`／`geometry`／`switch`）全綠；手感人工驗過。
- ✅ **幾何與還原**：`window_state.rs` 的 `detached.json`（鍵＝`sessionFile`）記位置尺寸；`settings.openTabs[].detached` ＋ `sessions.parkedIds` ＋ `restoreDetached()`（最多自動擺回 2 颗）。
- ✅ **獨立視窗切換會話**：頂部「切換」選單（`tabsSync.ts` 廣播＋`rpc_pool_status`）；選主視窗那顆＝先 detach 它再 dock 自己。
- ✅ **跨視窗拖曳換會話**：`window_at(x, y)` 命中判斷（直接讀視窗幾何，不信 tracker）＋ `hand_off_to`（同一個視窗 `navigate`，label 不變、pid 不變）。
- ✅ **拖曳預覽亮框**：拖曳中 120ms 節流問 `window_at`，命中就 `emit handoff://preview`；目標視窗整片綠框，`pointerup` 再確認一次落點才真換。
- ✅ **Chrome 式分頁模型**：水平拖曳即時排序（排除自己比 **50% 中線**、`animate:flip` 150ms 擠開、無文字框）；垂直 **28px** 零延遲外移。
- ✅ **拉回合併用缺口佔位**：`dock://preview` 帶游標 X，主視窗留一個分頁寬的空位，放開按該位置插回。
- ❌ **不做「拖到獨立視窗互換」**：與零延遲彈窗互斥，前端／Rust／探針已整組移除。
- ✅ **新視窗不閃白（`background_color`）、拉出不誤吸（500ms 冷卻）、視窗標題＝分頁標題（含 #n）**。
- ⏭ 剩下：真滑鼠手感人工驗、多螢幕／混 DPI。

---

## 一、現況盤點（都是實際讀過的，不是猜）

### 視窗與權限

| 位置 | 現況 | 影響 |
| --- | --- | --- |
| `src-tauri/tauri.conf.json` → `app.windows` | 只有一個 `label: "main"`（1280×820，minWidth 420） | 多視窗要嘛在這裡預先宣告，要嘛執行期 `WebviewWindowBuilder` 建 |
| `src-tauri/capabilities/default.json` | `"windows": ["main"]`，權限只有 `core:default`／`dialog`／`opener` | **新視窗沒有任何權限**，`invoke` 會直接被擋（症狀：白畫面＋console 權限錯誤）。必須加 `"detached-*"`（或另開一份 capability） |
| `src-tauri/src/window_state.rs` | 只服務 `main`：`window.json` 存幾何，`watch()` 掛 `Moved`／`Resized` 節流儲存 | detached 視窗**不要**呼叫 `restore/watch`，否則會覆蓋主視窗幾何 |
| `src-tauri/src/lib.rs:70-72` | `setup` 裡只對 `main` 做 `restore`＋`watch` | 多視窗的建立點要新增（`setup` 之後由 command 觸發） |

### 進程池（重點：pi 屬於 app，不屬於 webview）

- `src-tauri/src/rpc.rs`：`RpcPool(HashMap<String, SessionRuntime>)` 是 **managed state**，
  命令有 `rpc_open_session`／`rpc_send`／`rpc_close_session`／`rpc_pid`／`rpc_pool_status`／`rpc_set_tier`。
- 事件 `rpc://session-record`／`-stderr`／`-exit` 用 `app.emit`（**全域廣播**，每個 webview 都收得到）。
- `kill_child()` 只在 `RunEvent::Exit/ExitRequested` 收全部。
- ⇒ **關視窗不會殺 pi、detach 也不需要重開 pi**，這是整個設計的地基。危險只有一個：
  兩個視窗都收到同一顆 session 的 record 並各自渲染／各自跑計時器 → 要明確規定「誰處理」。

### 前端結構

- `src/lib/sessions.svelte.ts`：module singleton，`Map<key, RpcStore>`＋`activeId`＋`order`；
  `openSessions` 只算 `opened`；`#persistTabs()` 把分頁寫進 `settings.openTabs`。
- `src/lib/settings.svelte.ts`：**localStorage**（`pi-desktop:settings`）。
- `src/lib/rpcSession.svelte.ts`：一顆會話一個 `RpcStore`（items／統計／計時器／operations／changes／composer）。
- `src/App.svelte`：`LeftPane`＋`CenterPane`＋`RightPane`＋`Toaster`＋`CapabilityCenter`。
- `src/lib/components/app/SessionTabs.svelte`：目前用 **HTML5 draggable**（`dragstart`／`dragover`／`drop`）做排序，
  右鍵選單有「關閉這個／其他／全部」。
- 開發期除錯窗口：`window.__pi = { rpc, sessions, settings, sound, workspaceSessions }`（只在 `import.meta.env.DEV`）。

---

## 二、多視窗狀態同步方案（先講清楚，再動手）

### 原則：真相放 Rust，localStorage 只由主視窗寫

1. **新增 `WindowRegistry`（Rust managed state）**
   ```rust
   pub struct DetachedWindow { label: String, session_id: String }
   pub struct WindowRegistry(pub Mutex<HashMap<String, DetachedWindow>>); // sessionId → 視窗
   ```
   這是「哪個分頁在哪個視窗」的唯一真相。前端不自己記、不寫 localStorage。

2. **新增命令**
   - `detach_session(sessionId, x: Option<i32>, y: Option<i32>) -> String`（回視窗 label）
     - label 規則：`detached-<sanitize(sessionId)>`（重用 `rpc.rs` 的 `sanitize_session_id`）
     - URL：`index.html?detached=1&sessionId=<id>`
     - 已存在就直接 `set_focus()` 回傳（避免連點開兩顆）
     - 建立後廣播 `windows://changed`
   - `dock_session(sessionId)`：`close()` 該視窗、從 registry 移除、`emit_to("main", "dock://dock", {sessionId})`、廣播 `windows://changed`
   - `list_detached() -> Vec<DetachedInfo{ label, sessionId }>`（前端開機對帳用）
   - `set_tab_strip_rect(rect)`：主視窗把分頁列的**螢幕座標矩形**（physical px）上報，Dock 熱區靠它

3. **事件**
   - `windows://changed`（全體）：`{ detached: [{label, sessionId}] }` → 主視窗據此畫「已外移」的 ghost 分頁
   - `dock://preview`（只給 `main`）：`{ sessionId, inside: bool }` → 主視窗分頁列顯示／收起虛線停靠槽
   - `dock://dock`（只給 `main`）：`{ sessionId }` → 主視窗把該分頁接回、`activate()`、`set_focus()`

4. **誰處理 record（避免重複渲染）**
   - 每個 webview 啟動時先 `list_detached()` 決定自己的角色：
     - 主視窗（`?detached` 不存在）：只訂閱「**不在 registry** 的 sessionId」的 record。
     - detached 視窗：只訂閱自己那顆。
   - 實作落點：`RpcStore.#listen()` 的 `mine(payload)` 條件加上
     `isOwnedHere(sessionId)`（主視窗＝`!registry.has(id)`；detached＝`id === myId`）。
   - 這樣兩邊都不會重複吃事件；registry 變動時（detach／dock）重新評估並補抓歷史（`get_messages`）。

5. **localStorage 衝突（一定要處理）**
   - 兩個 webview 同 origin，共用同一份 `pi-desktop:settings`。
   - 規定：**`openTabs`／`activeTab` 只有主視窗寫**（`sessions.#persistTabs()` 前面加 `if (isDetachedShell) return;`）。
   - detached 視窗自己的 `settings` 讀寫（右欄開關、寬度）也不落地（記憶體即可），否則會跟主視窗互蓋。
   - 需要「主視窗」判斷：`new URLSearchParams(location.search).has("detached")` 就夠，不必問 Rust。

### Detached 視窗版面

- 只渲染 `CenterPane`＋`RightPane`（**不掛 `LeftPane`**），`CapabilityCenter`／`Toaster` 仍要掛（錯誤要看得到）。
- 頂部自訂 bar（保留系統裝飾，拖曳／縮放不用自己寫）：
  `StatusDot（三色）`＋`工作區名 · 會話標題`＋右側 `[ ↙ 合併回主視窗 ]`。
- 開機流程：`?sessionId=xxx` → `sessions.attachDetached(id)`：
  先 `rpc_pool_status` 看有沒有這顆；有 → 直接接管（訂閱事件、`get_state`／`get_messages` 補歷史）；
  沒有（例如 app 重開）→ 用 `settings.openTabs` 裡那筆的 `sessionPath` 重新 `start()`。

### 生命週期規則（唯一會殺進程的入口）

| 動作 | 進程 | 分頁 |
| --- | --- | --- |
| 分頁 ✕ | **殺**（`rpc_close_session`） | 移除 |
| detach | 不動 | 從主視窗分頁列移除，registry 記錄 |
| dock | 不動 | 回主視窗、focused |
| 關掉 detached 視窗（X 按鈕／Alt+F4） | **不動** | 由 `WindowEvent::Destroyed` 廣播，主視窗自動接回分頁 |
| 關閉整個 app | 全殺（既有 `kill_child`） | — |

---

## 三、Detach 觸發：拖曳要改寫成 pointer events

**為什麼不能沿用現在的 HTML5 draggable**：拖出視窗邊界後，`dragend` 的 `clientX/Y` 會被夾在視窗內，
拿不到「滑鼠在螢幕上的位置」，也就沒辦法在新位置開視窗。

作法：
1. `SessionTabs` 的排序改成 `pointerdown` / `pointermove` / `pointerup`（自己算插入點，用 `elementFromPoint` 或矩形中線）。
2. `pointermove` 時算「指標離分頁列矩形的距離」：
   - 移動超過 **15px** 進拖曳模式（游標旁出現分頁浮動預覽卡、原分頁半透明）；
   - 垂直或水平離開分頁列 **40px** → 進入 detach 意圖：浮動卡加發光外框、顯示
     「放開以在獨立視窗開啟」小卡（`position: fixed` 跟著指標）。
   - 回到 40px 內 → 取消意圖、恢復排序模式。
3. `pointerup`：
   - 有 detach 意圖 → `invoke("detach_session", { sessionId, x: event.screenX, y: event.screenY })`
     然後 `sessions.detachLocally(key)`（從 `order`／`openSessions` 移除但**不** `stop()`）。
   - 沒有 → 走原本的排序（`moveTab`）。
4. 右鍵選單新增「移至獨立視窗」（同一個 command，`x`／`y` 傳 `null` → Rust 用主視窗位置偏移）。

---

## 四、Dock 觸發：Rust 監聽 Moved ＋ 熱區

1. 主視窗前端把分頁列的螢幕矩形上報（`getBoundingClientRect` ＋ `window.screenX/screenY` ＋ `devicePixelRatio`）：
   開機、視窗移動／縮放、分頁列高度變化時各報一次 → `set_tab_strip_rect`。
2. detached 視窗建立時掛自己的 `on_window_event`：
   - `WindowEvent::Moved(pos)`：算「視窗頂部中心點」是否落在熱區
     （分頁列矩形上下左右各放寬 **40px**），狀態變化才 `emit_to("main", "dock://preview", …)`。
   - 停手判定：最後一次 `Moved` 之後 **450ms** 沒有新事件、且仍在窄帶內 → 自動 `dock_session`（快速路過不算）。
   - 拖曳中不要誤觸：`Moved` 連續觸發時只更新 preview，不 dock。
3. 備援按鈕：detached 頂部 `[ ↙ 合併回主視窗 ]` → `dock_session`（不必在熱區內）。

---

## 五、主視窗分頁列「停靠目標區」規則

- 顯示條件改成：`openSessions.length >= 2 || detachedCount > 0`
  （**只要還有任何 detached 視窗，就算只剩 1 個分頁也要顯示**，這是風明確要求的）。
- 已外移的 session 用 **ghost 分頁**表示（虛線邊框、灰字、`⤢` 圖示，點一下＝召回）：
  - 資料來源 `windows://changed` 的 `detached` 陣列，標題取 `settings.openTabs` 裡同 session 的 title。
- Dock 熱區進入時，在分頁列末端顯示「高亮虛線停靠槽」（`dock://preview` 的 `inside`）。

---

## 六、分階段實作（每步都要 `cargo test` ＋ `svelte-check` 綠）

0. **權限與視窗骨架**：`capabilities/default.json` 加 `"detached-*"`（必要時補
   `core:window:allow-set-focus`／`allow-start-dragging`）；Rust 新增 `WindowRegistry`＋
   `detach_session`／`dock_session`／`list_detached`／`set_tab_strip_rect`；前端讀 `?detached=1`。
1. **Detached shell**：只渲染 `CenterPane`＋`RightPane`＋自訂頂部 bar；`attachDetached()` 接管既有進程
   （`rpc_pool_status` 命中就直接用，不重開）；主視窗的 `#persistTabs()` 加 `isDetachedShell` 守衛。
2. **主視窗 ghost 分頁＋顯示規則**（含「有 detached 就保持顯示」）。
3. **Detach 觸發**：pointer 改寫＋40px 意圖＋提示卡＋右鍵選單。
4. **Dock 觸發**：`set_tab_strip_rect`／44px 窄帶計算／`dock://preview`／450ms 駐留判定／合併按鈕。
5. **生命週期**：`Destroyed` → 主視窗接回；`Exit` → 全收；dev reload 用 `list_detached()` 對帳。
6. **整體驗收**（CDP，見下）。

---

## 七、驗收條件

- 拖曳拉出後：新視窗出現在滑鼠位置、左欄消失、**pid 不變**（`rpc_pool_status` 前後比對），
  串流中的訊息繼續流入新視窗、主視窗不再重複顯示同一則。
- 主視窗只剩 1 個分頁、但有 detached → 分頁列**仍顯示**，且看得到 ghost 分頁。
- 把 detached 視窗拖到主視窗分頁列附近 → 出現綠色虛線停靠槽 → 滯留 450ms 後自動合併：
  視窗消失、分頁回來並 focused、歷史完整、pid 不變。
- `[ ↙ 合併回主視窗 ]` 在任意位置都能合併。
- 直接關掉 detached 視窗 → 分頁自動回主視窗（不是消失、不是殺進程）。
- 分頁 ✕ → 進程真的死（工作管理員看不到）。
- detached 標題列的三色圈圈與工作區名正確；跑完一輪時主視窗也會響提示音（同一顆 session 只有一個視窗在管事件）。
- `cargo test`、`svelte-check` 全綠；`npx tauri build --no-bundle` 出的 exe 實機 OK。

---

## 八、踩坑（先看，能省半天）

1. **capabilities 沒放行＝白畫面**：新視窗 `invoke` 全被擋，console 才看得到權限錯誤。`"windows": ["main", "detached-*"]`。
2. **localStorage 是共用的**：兩個 webview 同 origin。`openTabs`／`activeTab`／右欄寬度只能由主視窗落地，
   否則兩個視窗會互相覆寫（症狀：分頁隨機消失、欄寬亂跳）。
3. **`app.emit` 是全域廣播**：不篩選的話兩邊都會渲染同一則訊息、兩邊計時器一起跑、提示音響兩次。
4. **window_state 只認 main**：detached 別呼叫 `restore`／`watch`，否則 `window.json` 會被小視窗的幾何蓋掉。
5. **HTML5 draggable 拿不到視窗外座標**：一定要改 pointer events（`screenX/screenY` 才對）。
6. **`WindowEvent::Moved` 高頻**：預覽只在進出熱區時發、停手判定要 debounce（450ms）；熱區用「矩形重疊」會讓並排視窗一直被吞，必須用「頂部中心點落在窄帶」。
7. **座標系混用**：`getBoundingClientRect` 是 CSS px、`Moved` 是 physical px，換算要乘 `devicePixelRatio`。
8. **dev 模式**：每個 webview 各自連 Vite，HMR 會讓兩個視窗一起 reload；reload 後要靠
   `list_detached()` ＋ `rpc_pool_status()` 對帳（別讓新前端把 registry 裡的進程當孤兒殺掉）。
9. **不要用名稱殺進程**：一律按 pid／sessionId（見 `AGENTS.md` 硬規則）。
10. **`rpc_open_session` 同名會先殺舊的**：detached 接管時**不要**再呼叫它，直接用現有的進程。

11. **`#[tauri::command]` 同步函式裡 `WebviewWindowBuilder::build()` 會把整個 app 鎖死**（同步 command 跑在 webview 訊息執行緒＝主執行緒，build 卻要等事件圈回覆＝自己等自己）。症狀：invoke 永遠 pending、`/json/list` 多一個 `about:blank`、log 停在 build 之前。改 `pub async fn`。
12. **獨立視窗如果載到 `App.svelte`，`sessions` 建構子會還原分頁並叫醒它 → `rpc_open_session` 同名先殺舊進程**，結果「外移」變成「重開一顆 pi」（pid 會變）。一定要動態 import 分殼 ＋ `isDetachedShell` 早退。
