# 踩坑清單

`HANDOFF.md` 只留索引，細節都在這。開工前掃一眼，省一次「工具卡住」。

## 進程與工具鏈

- **pi 自己就是 node**：`taskkill /F /IM node.exe` 會把 pi 一起殺 → 工具卡住、會話檔留孤兒 tool call。清場只准按 PID（`taskkill /F /PID <pid>`）。
- **改完 Rust 要重編，exe 還開著就編不過**：`cargo build` 吐 `存取被拒。 (os error 5)` ＝ `pi-desktop.exe` 還在跑。先 `tasklist | grep pi-desktop` 找 PID 收掉，**不要**用 `taskkill /IM node.exe`（會殺到自己）。
- **前端報 `Command xxx not found` ＝ binary 比前端舊**：`invoke("list_workspace_tree")` 回這句代表 `generate_handler!` 有註冊、但**跑著的 exe 是上一次編的**（前端 HMR 會熱更新，Rust 不會）。先 `ls -la src-tauri/target/debug/pi-desktop.exe` 比對 `src-tauri/src/*.rs` 的 mtime；`cargo test` **不算**重編 exe（它編的是 test harness），要真的 `cargo build` 再重開。

## pi／RPC

- **`set_model` 回應晚於 `get_state`**：命令別一次全灌進 RPC，要等 `set_model` 回完再問下一件事（ADR-0002 修訂段）。
- **pi 內建斜線號令（`/model`、`/settings`…）在 RPC 不存在**，只有 `get_commands` 那批走 `prompt`；別在 UI 列不存在的指令（`/reload` 是自己接的）。
- **重啟時舊世代的 `rpc://exit` 會晚一步到**：`rpc_start` 先 kill 舊子進程，那顆的 exit 事件可能在新進程起來之後才送到前端 → 照單全收就會把剛接上的新進程標成「已結束」（畫面「未連線」但其實有東西在跑）。現在 `ExitPayload` 帶 `pid`、前端再問一次 `rpc_pid` 對照才認，見 `src/lib/rpc.svelte.ts` 的 `#onExit`。
- **tok/s 飆到好幾萬＝這一輪的 token 基準抓錯**：`send()` 會先把 `runStartedAt` 佔走（樂觀 UI），`agent_start` 就別再拿「`runStartedAt` 還是 null」當抓基準的條件 —— 基準永遠停在 0，`runDelta` 變成整場累計（實測 241,868 tok 除以 8.5 秒 ＝ 27,420 tok/s）。基準要在 `send()` 與 `agent_start` **無條件**重抓；`agent_settled` 的結算也要做成幂等（只認第一次）。
- **`get_messages` 裡的 system 訊息 `content` 是空字串**：正文在 `sections`（`preamble`／`tools`／`rules`／`docs`／`project_context`／`skills`／`cwd`，實測 11,655 字），工具 schema 在 `toolsAdded`（陣列，35 支含 `parameters`，實測 36,207 字的 JSON）。想估系統提示詞／工具定義的 token 就是拿這兩塊算，別去唸 `content`。
- **新會話開場時 `get_messages` 是空陣列、`contextUsage.tokens` 也是 0**：pi 要跑過一輪才會把 system 訊息寫進 session，所以系統提示詞那格在第一次 `agent_settled` 之前只能是「—」。
- **`externals.sync()` 把錯誤吃掉**：`src/lib/externals.svelte.ts` 的 `sync()` 是空的 `catch`，後端沒有 `register_external_paths`／`read_external_file` 時它靜默失敗，右鍵就變成「這個檔不在工作區裡、也不是本輪看過的外部檔」—— 完全指錯方向。看到那句話先確認 exe 比 `src-tauri/src/files.rs` 新。`PaneLauncher.svelte:74` 的登記是 `void externals.sync(...)` 不等待，手快右鍵會搶在回包前，所以 `FileContextMenu.svelte` 的 `systemAction()` 會先補送一次再叫命令。
- **opener 的 `open-path` scope 已經收掉了**：capability 只留 `opener:default`（browser 分頁的 `openUrl` 用），「在檔案總管中顯示」與「用預設應用程式開啟」改走自己寫的 Rust 命令（`files.rs` 的 `reveal_in_file_manager`／`open_with_default_app`，白名單在 Rust 端驗）。不要為了省事把 `opener:allow-open-path` 加回 `**` —— 那等於讓 webview 裡任何程式碼都能叫系統開整顆硬碟。
- **MCP 是 `pi-mcp-adapter` 在管，不是 `-builtin:mcp`**：`settings.json` 的 `extensions` 裡那顆 `-builtin:mcp` 碰不到 `mcp.json`，改它的 `enabled` 對 MCP 一點影響也沒有；真正讀 `~/.pi/agent/mcp.json`、把 tools 掛進會話的是 `pi-mcp-adapter`。所以「MCP 開關」要藍在 adapter 上（`capabilities.rs` 就是這樣寫的）。
- **Skill 關掉是加 `-name` 前綴，不是擬檔**：`settings.json` 的 `skills` 陣列是 `+name`／`-name` 的覆寫清單，關掉一顆等於插一條 `-name`；如果把 `SKILL.md` 擬掉或改名，pi 下次掃描會重新找到它（而且使用者的檔案不該被我們動）。
- **`mcp.json` 的段落不能直接刪**：pi 對已知的預設項目有「自動復活」行為，移除段落後下次啟動又被補回去 —— 要真的關掉得留著段落並設 `"enabled": false`（`hidden: true` 才是從 GUI 清單徹底抽掉）。
- **pi 的 stderr 只會 append，UI 無條件顯示就永遠卡住**：啟動掃描每個沒有模型的 provider 都噴一次 `no models match …`，`rpc://stderr` 只 append、從不清（新會話才清），左欄那塊紅字就一直在。現在 `src/lib/rpc.svelte.ts` 有 `STDERR_NOISE`（`no models match` 這類無害噪音直接丟掉）＋`stderrAt` 時間戳，`LeftPane.svelte` 的 `$effect` 看到新時間戳就顯示 3 秒再收掉，又有新錯才重計。
- **`models.json` 的模型條目可以是字串也可以是物件**：`"models": ["local-7b"]` 與 `{ "id": "local-7b", … }` 都合法。要改單一模型的欄位（`contextWindow`／`thinkingLevelMap`／`samplingParams`）前得先把它升成物件，不然 `as_object_mut()` 回 `None`（`capabilities.rs` 的 `save_model_config` 已處理）。
- **`samplingParams` 只對 OpenAI 相容 API 有效**：`anthropic-messages` 那條路徑 pi 不會送這六顆參數，UI 填了也是空的 —— 介面有標一句，不要當成全供應商通用。
- **權限的「僅工作區」與「完全權限」差在路徑閘門**：`capabilities.rs`／`gate` 的 tier 字串 `full`＝不彈窗但路徑仍在工作區內，`unrestricted`＝跟 pi 預設一樣連路徑都不管。`gate.json` 的舊別名 `all` 必須留在 `full` 那一邊（`rpc.rs` 的 `Tier::parse`），底到 `unrestricted` 等於默默把使用者放寬到能跑出工作區外。
- **npm 套件擴展的名稱不能用檔名**：`package_extensions()` 回的是 `src/index.ts` 這類相對路徑，一整套掛下來整排都是 `index.ts`；名稱要拿 `settings.packages` 的 `source` 去 `npm:` 前綴（`capabilities.rs` 的 `package_name`），有回歸測試 `package_extensions_use_package_names` 頂著。
- **`--tools` 是啟動參數，切 `readonly` 不重啟就不會真的收工具**：`setTier()` 只寫 `gate.json`（熱切），gate extension 會在 `tool_call` 階段擋下來，所以功能上「僅查看」有效，但工具宣告還在系統提示詞裡。要連宣告都收得掉得重啟 pi＋`switch_session` 接回。

## 前端／dev

- **dev 版 exe 內建 `devUrl` `http://localhost:1420`**（`src-tauri/tauri.conf.json:8`）：直接跑 `src-tauri/target/debug/pi-desktop.exe` 前要先 `npm run dev`，否則前端沒載入、不會 spawn pi。
- **dev server 會把「空的 Composer」留在快取**：編輯 `Composer.svelte` 當下 vite 可能在寫入中途讀到空檔，把編譯結果（空元件）存進無 query 的那個 key，之後視窗就沒有輸入框。判定 `curl -s "http://localhost:1420/src/lib/components/app/Composer.svelte" | wc -c`（938 = 壞、十萬多 = 好；加 `?t=1` 一定正常，所以要看無參數那個）→ `touch` 該檔等 4 秒再 reload 就會好。改完 `.svelte` 後建議先確認一次再跟人家說「開好了」。
- **`window.__piDesktop.rpc` 可能是 HMR 之前的舊實例**：熱更新換掉模組後，`main.ts` 那份 `__piDesktop` 還指著舊 store，量到的 `running`／`pid` 會跟 Rust 對不上；`await import("/src/lib/rpc.svelte.ts")` 又會再造第三份。要量狀態先 `location.reload()` 再量，別用 import 比對身分。
- **`git_diff` 比的是「工作區對 HEAD」**：這一輪 commit 完，每個檔都是空 patch —— 但清單上的 A／M／± 是**會話**統計，兩者不同基準。要嗎 offer 兩個選項，要嗎像 ADR-0012 那樣：git 空的就降級成本會話的 patch，**不要**讓一個沉默的空白冒充「沒有變」。
- **bash（MSYS）裡 `taskkill` 的旗標會被打成路徑**：`taskkill /F /PID <pid>` 會回一堆亂碼或静默失敗，要寫 `taskkill //F //PID <pid>`；殺完用 `tasklist | grep <name>` 驗一次（安靜不代表死了，我就被舊的 webview 鎖住 exe 而 cargo 寫不進去）。
- **dev 版 exe 同時只能跑一份**：網頁資料夾被佔住時，第二份會 `failed to create webview: HRESULT(0x8007139F)`。想帶 `--remote-debugging-port` 就得先把舊的那份（`tasklist | grep pi-desktop`）殺乾淨，再用 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=... npx tauri dev`（直接跑 exe 會因為少了 devUrl 的前置環境而失敗）。

- **bits-ui 的 callback 是小颙峰，寫錯大小寫完全静默**：`ContextMenu.Item` 是 `onSelect`（內部 `this.opts.onSelect.current(...)`），寫成 `onselect` 不會報錯、選單照樣彈、點下去只會關起來什麼都不做 —— 症狀像「五個動作全壞」但其實一個都沒接上。同類坑：`onOpenChange`／`onValueChange`。Svelte 5 原生事件才是全小寫（`onclick`），兩套不要混。
- **`bind:open` 到 store 的 `$state` 成員會靜默失效**：`<Dialog.Root bind:open={capabilities.centerOpen}>`（`ui/dialog/dialog.svelte` 裡面自己也有一層 `bind:open` 往 bits-ui 傳）會出現「store 真的變 `true`、但 Dialog 根本不渲染、console 一聲不坑」。要寫成 `open={capabilities.centerOpen}` ＋ `onOpenChange={(next) => (capabilities.centerOpen = next)}`。查到的時候別忘了先確認你 `await import()` 到的是不是頁面正在用的那份 store（見上一條，`.js`／`.ts` 是兩個模組實例，會給你假的 `true`）。
- **被刪掉的檔讀磁碟一定炸（`os error 2`）**：`read_workspace_file` 是 `Err`，`git_diff` 裡面的 `resolve_in_workspace` 靠 `canonicalize` 擋逃逸，檔不在磁碟上就一併失敗 —— 但我們最想拿的正好是「刪掉前的內容」。現在 `src-tauri/src/git.rs` 的 `lexical_relative()` 純字串（不碰磁碟）算出相對路徑，再請 `ls-files --error-unmatch` 確認它本來是追蹤檔，才會拿到刪除 patch；沒追蹤又不在磁碟上就回空字串，前端就當「零淨變更」直接不顯示。前端也**不要**拿錯誤字串比對「是不是不存在」，問 `workspace_paths_exist`（回傳布林、不吐內容）。
- **`rightPane.openFile()` 每點一個檔就可能多一頁（上限 8 頁）**：檔案總管點兩三下就爆了。換「同一個分頁換內容」要用 `openFileInTab(id, path)` — 它只換 `kind`／`path`／`file` 內容槽，不動分頁陣列。兩支都存 `settings`，別搞混。
- **`opener:allow-open-path` 只給權限、不給 scope ＝ 一律被擋**：`capabilities/default.json` 寫成純字串 `"opener:allow-open-path"` 時 ACL 過了，但 opener 自己的 fs scope 是空的，`open_path` 直接回 `Not allowed to open path …`（Toast 上長得像「打不開這個檔」）。要寫成 `{ "identifier": "opener:allow-open-path", "allow": [{ "path": "**" }] }`。`**` 在 Windows 上連 `\\?\` verbatim 前綴都吃得下（用 `tauri::scope::fs::Pattern` 實測過）；`**/*` 也通，glob 在 Windows 把 `/` 和 `\` 當同一個分隔字元。注意兩個不對稱：`reveal_item_in_dir`（在檔案總管中顯示）**不查** opener scope、只查 ACL，所以同一個選單可能一個能動一個被擋；scope 是靜態的，抓不到執行期才知道的 `rpc.cwd`，所以現在是前端 `absoluteInWorkspace()` 當地一道、ACL 只放 `**`。
- **右鍵選單不放元件裡綁 `Shift`**：`Shift`＋右鍵要退回 WebView 預設選單，做法是在 `App.svelte` 的 window `contextmenu` **capture** 階段 `stopPropagation()`（全域一份）；寫在各清單的 `$effect` 裡會隨清單數量增加而重複註冊，抽成 `FileContextMenu.svelte` 之後更不能留在裡面。
- **一次回整棵目錄樹是故意的**：`list_workspace_tree` 前端要做本地端即時過濾，分次懒載就搜不到還沒展開的目錄；代價是必須在 Rust 邊過濾（`.git`／`node_modules`／`target`／`dist`…）並卡 `TREE_MAX_ENTRIES=4000`／`TREE_MAX_DEPTH=16`，否則大 repo 一開分頁就卡死。
- **`os error 3` 幾乎都是 Git Bash 路徑**：agent 在 bash 裡看到的 `/c/Users/…`（MSYS 掛載點）丟進 `std::fs` 會變成「目前磁碟機根目錄的 `c` 資料夾」，回 `ERROR_PATH_NOT_FOUND`。Rust 的 `files.rs::normalize_input()`、前端的 `workspacePath.ts::toWindowsPath()` 有同一份規則（`/mnt/c/…`、`/cygdrive/c/…` 一起），兩邊都要處理：前者負責真的 `canonicalize`，後者負責顯示、比對與 opener。規則只認「`/`＋單一字母＋`/`或結尾」，所以 `/code/x` 不會被誤轉。注意 `friendlyFileError()` 以前把 `os error 3` 寫成「沒有權限」，會誤導除錯方向。
- **工作區外的檔要「登記」才讀得到**：`read_workspace_file` 一律擋工作區外的絕對路徑，外部檔走 `read_external_file`，它只放 `ExternalAllowlist` 裡登記過的（來源刻意只有一個：`operations.all`，也就是本輪工具呼叫紀錄）。前端 `externals.svelte.ts` 的 `sync()` 負責送 `register_external_paths` 並把 Rust 回的實際絕對路徑（剝掉 `\\?\` 前綴）存回 `resolved`，右鍵的「複製完整路徑／預設程式開啟／檔案總管顯示」全部改查 `externals.resolve()`。`register_external_paths` 對「不存在」「工作區內」也照樣不容錯，回 `Vec<Option<String>>`（`None` ＝ 不能用）。**這層是防手滑不是沙箱**：webview 裡的程式碼本來就能直接叫 IPC。
- **外部檔案分頁不畫目錄樹**：`RightPane.svelte` 的 `<FileExplorer>` 現在是 `kind === "file" && !rightPane.file?.external`；檔案總管是工作區限定的（`list_workspace_tree` 只認工作區），外部檔就只有右邊唯讀檢視器。`FileSlice` 多了 `external: bool`（Rust 兩種來源共用 `read_slice()` 但只有 `read_external_file` 會回 `true`），前端靠它顯示路徑列上的「外部」徽章與上面那個條件 —— 所以可空頁、載入中（`rightPane.file` 還是 `null`）跟真外部檔要分清楚。
- **元件整個不見（右欄消失）很可能不是程式碼問題，是 dev server 的 transform 卡住**：症狀是 `settings.rightPaneOpen === true`、`aria-pressed` 也 true、但 DOM 完全没有那個 `<aside>`，而且**console 零錯誤、`svelte-check` 0 error、`cargo test` 也綠**。因為 vite 把那個模組編成了空元件（已実測：`RightPane.svelte` 只剩 947 bytes，`function RightPane($$anchor, $$props) { $.push(...); return $.pop($$exports); }`，連 script 都沒有），根因是檔案寫入時 watcher 沒收到變更，模組圖留著壞掉的舊 transform。一道命令就能定性：`curl -s http://localhost:1420/src/lib/components/app/RightPane.svelte | wc -c`（正常 100KB 上下，壞掉只有幾百 bytes）。解法就是對那個檔 `touch` 一下讓它重編（或重啟 dev server），然後再看瀏覽器。**不要先懷疑元件邏輯或 Svelte 響應性**，先 curl 那個模組。
- **驗元件用 CDP 比開實機快**：`chrome --headless=new --remote-debugging-port=9223 --user-data-dir=/c/tmp/cdp-profile http://localhost:1420/` 起來後，`node scripts/probe2.mjs <width> <height> "<js>"`（可選截圖）在頁面裡跑 JS ＋量寬高，`scripts/probe3.mjs <width> "<js>"` 會 `Page.reload` 並收 console／exception，`scripts/probe4.mjs` 用 `Page.addScriptToEvaluateOnNewDocument` 攔「載入階段」的錯誤。注意 `Emulation.setDeviceMetricsOverride` 換寬度會觸發真的 resize，正好能驗斷點（`< 820px` 兩側欄變 Sheet 抽屜）。

- **`localhost` 會先解出 `::1`，dev server 只聽 `127.0.0.1`**：`probe_local_url` 以前只拿 `to_socket_addrs().next()` 那個位址去連，vite／python 只綁 v4 時就誤報「連不上」（而且吃到 1.2 秒 timeout）。現在全部解析位址都試一輪、單次 700ms。同類坑：WebView2 裡的 iframe 走的是同一套解析，只綁 `::` 的 server 反過來也會讓預覽空白。

## 想看 UI 的狀態

- **不用開 Tauri 也能驗元件**：`npm run dev` 起來後，在專案根目錄丟一個 `tmp-*.svelte` ＋ `tmp-*.html`（`mount(Comp, { target })`），`chrome --headless=new --dump-dom http://localhost:1420/tmp-x.html` 抓 DOM（驗 bits-ui 浮層有沒有 portal 出來、class 對不對）、`--screenshot=/tmp/x.png --window-size=260,140` 抓版型（驗列項會不會被擠爆）。UI 事故（`ContextMenu` 沒彈、`+N −M` 排版歪）先這樣查，比開實機快。用完記得刪暫存檔，不然 `svelte-check` 會去掃它。
- dev 時 `window.__piDesktop = { rightPane, rpc, settings, operations, changes, … }`（`src/main.ts`），配 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 開 exe，再用 `scripts/cdp.mjs`（在 `scripts/`、跟其他驗收腳本一起進版控；截圖預設丟 `tmp/`）：
  - `node scripts/cdp.mjs '<js 表達式>' [--reload]` — 在頁面裡跑並把結果用 JSON 印出來（它**不吃**截圖參數，要圖請走 `probe2.mjs`）
  - 驗收腳本：`scripts/check-models.mjs [level]`、`scripts/check-gate.mjs readonly|confirm|full "<prompt>"`
- **CodeMirror 掛不起來不能留白**：語言包（`languageExtension()` 的動態 import）失敗只會回 `[]`，但 `EditorView`／`EditorState` 真的拋錯時整個內容區就一片空白，看起來像「這個檔打不開」。`src/lib/codemirror.ts` 的 `createView()` 現在會退掉語言再掛一次純文字，`ChangesPane.svelte` 還有一層 `viewerFailed` → `<pre>` 原文，加上「還沒讀到內容」的保險字。新分支不要自己再包 `{:else}` 空節點。
- **`.cm-mergeView` 只能吃全域 CSS**：`@codemirror/merge` 自己給 `.cm-mergeView { overflow-y: auto }`，卻同時對裡面的 `.cm-editor` 下 `height: auto !important; overflow-y: visible !important`，高度完全是宿主責任 —— 沒給就是內容往外爆、被外層 `overflow-hidden` 裁掉（症狀：diff 上下左右都捲不動）。而 `EditorView.theme()` 與 `EditorView.baseTheme()` 寫的 `.cm-mergeView` 都會被加成 `.ͼ1 .cm-mergeView`（`.ͼ1` 那顆 class 在 `.cm-editor` 上，`.cm-mergeView` 是它的**父層**）→ 永遠不命中。正解：`src/app.css` 裡的全域 `.cm-mergeView { height: 100% }`。
- **單欄 diff 的雙欄行號要自己算**：git patch 的 hunk 裡有兩種行號，context 兩個一起 `+1`、`-` 只加舊、`+` 只加新（`src/lib/diff.ts` 的 `parseUnifiedPatch` 直接吐 `rows: UnifiedRow[]`，每列帶 `oldNo`／`newNo`）。不要拿「陣列 index」或「新檔行號」回頭湊舊行號，遇到連續 `-` 一定跳號。CodeMirror 的 `unifiedMergeView` 只有單一 gutter，做不到雙欄，所以單欄改成 `UnifiedDiff.svelte` 純 HTML 渲染；折行對齊靠外層 `items-start`（程式碼折三行時行號仍貼第一行）。
- **tok/s 要從第一個 token 起算**：`send → agent_start → 第一個 delta` 這段是 TTFT（預填充＋排隊），把它算進分母速度一定失真。`rpc.svelte.ts` 的計法是 `runFirstTokenAt`（第一個 `text_delta`／`thinking_delta` 才設）＋`generationSeconds`（有 `runEndedAt` 就用它定住），token 數優先序是「`timings.predicted_per_second` → pi 回報的 `usage.output` 增量 → 中文 1.8 字/token、其他 4 字/token 的字元估算」。**不要**用 `Date.now()` 直接算在 getter 裡：Svelte 不會知道要重算，要嘛讀一個每 200ms 更新的 `generationNow`，要嘛用較新的那個時間點（兩者取 max）。
- **`git_changes` 不要把 git 的錯誤吞掉**：`rev-parse --is-inside-work-tree` 失敗不一定代表「不是 repo」（`dubious ownership`／git 沒裝／路徑怪都會錯），舊版 `unwrap_or(false)` 會把清單默默變空、UI 顯示「乾淨 沒有變更」，看起來就像壞掉。現在只把 `not a git repository` 當「不是 repo」，其餘原樣回 `Err`，並且 `run_git` 一律帶 `-c safe.directory=*`。
- **「乾淨 沒有變更」≠ 這場會話沒動過檔**：`git status` 只反映當下的工作區狀態，agent 改完又 commit（或檔案被 gitignore、或改在別的 repo）就一律乾淨，但訊息裡的工具卡還看得到 patch —— 使用者會以為清單壞了。`gitChanges.svelte.ts` 的 `sessionTouches` 從 `rpc.items` 的 tool `path`／`paths` 抽「本會話動過的檔」，`merged` 再跟 git 疊起來，沒有 git diff 就用當下的 `toolDetails.patch` 開右欄。
- **工作區路徑重複分隔符 → 會話清單永遠空的**：設定檔裡的 `workspace` 曾是 `"D:\\\\Deepseek Projects\\\\pi desktop"`（4 個反斜線，JSON 解析後是 2 個），`settings.svelte.ts` 原樣吃下去交給 `list_sessions`，`workspace_key()` 把每個 `\` 換成 `-` → 算出 `--D--Deepseek Projects--pi desktop--`，對不上 pi 自己建的 `--D--Deepseek Projects-pi desktop--`，症狀就是「這個路徑沒有 Pi 會話」，按重新整理也一樣（重打同一個壞路徑）。現在 `cleanWorkspacePath()` 在讀設定時就把重複分隔符收成一個、`Stored.rawWorkspace` 比對到不同就把收斂後的值寫回；Rust 端另外有 `workspace_dir()`（大小寫敏感檔案系統的 fallback）。**新增任何吃路徑的 command 之前先過一次 `cleanWorkspacePath`。**
- **debug 時 `window.__piDesktop.rpc` 可能是另一份實例**：dev 下動態 import ＋重新 mount 會多出一份 store，CDP 打 `rpc.loadSessions()` 更新的是沒接在畫面上的那一份（症狀：手動 `invoke("list_sessions")` 回 12 筆，畫面上 0 筆，看起來像後端壞了）。判準:**讀 DOM**（`aside.innerText`）而不是讀 store 的值。
## 多視窗（detach／dock）

- **同步 command 裡開視窗＝整個 app 死鎖**：`#[tauri::command] fn` 跑在 webview 的訊息執行緒（在 Windows 上就是主執行緒），而 `WebviewWindowBuilder::build()` 是把建立請求丟給事件圈再等回覆 —— 自己等自己。症狀：invoke 永遠 pending、`/json/list` 多一個 `about:blank` target（視窗殼建了、頁面沒載進來）、Rust 的 log 停在 build 之前一行都沒有。改成 `pub async fn`（走 tokio 執行緒）就好，見 `src-tauri/src/windows.rs`。
- **獨立視窗千萬不能載 `App.svelte`**：那條 import 鏈一載入就建 `sessions` → 還原分頁 → 叫醒分頁 `rpc_open_session`（同名會**先殺舊進程**）→ 使用者以為只是「搬到新視窗」，其實 pi 被重開一顆（pid 變了、沒接上的上下文就沒了）。`src/main.ts` 用動態 import 分兩種殼，`SessionsStore` 建構子在 `isDetachedShell` 直接 return（不還原、不寫分頁持久化、不碰 `settings.openTabs`）。
- **`MessageList` 在 `sessions.active` 是 `null` 時會炸**（`Cannot read properties of undefined (reading 'length')`，整片白畫面、`#app` innerHTML 變 0）。獨立視窗要等 `attachRunning()` 回來才掛 `CenterPane`，中間給「正在接上會話……」。
- **主視窗 reload 會把 detached 那顆重開**（還沒做 `detachLocally` 之前）：reload → 還原分頁 → 叫醒 active → 同名 kill。`reconcilePool()` 已跳過 `list_detached()` 回報的 sessionId，但「叫醒休眠分頁」不歸它管，這條要等第 2 期把分頁從主視窗移掉才真的乾淨。
- **別用「視窗標題」掃描然後送 `WM_CLOSE`**：`EnumWindows` 比對 `*pi desktop*` 會抓到自己這個終端機（視窗標題就含 `pi desktop`），一按下去就把正在跑的 pi 關掉。要驗「使用者按 X」就人工按，或從 app 自己的 API 關那個視窗。
- **重開 `tauri dev` 前先確認舊的真的收了**：vite 會吐 `plugin vite:command-lock` 或 `beforeDevCommand terminated with a non-zero status code`，就是 1420 還被上一個 `tauri dev` 佔著（`pi-desktop.exe` 被殺掉時它的父進程不一定跟著退）。查法：`Get-CimInstance Win32_Process | ? { $_.CommandLine -match "tauri|vite" -and $_.Name -match "node" }` 會看到三顆（`npx-cli.js tauri dev`／`tauri.js dev`／`vite.js`），**按各自的 PID 收掉**；千萬別 `taskkill /IM node.exe`（pi 自己就是 node）。
- **拖曳合併的熱區要用「矩形重疊」比，不是「視窗左上角落在熱區裡」**：使用者是抓著標題列把視窗拖到分頁列上方，那時左上角早就在熱區外了（實測第一個版本永遠不合併）。`windows::in_zone()` 有單元測試釘住這件事。
- **前端回報的分頁列矩形是「視口 CSS px」**：`+ inner_position`、`× scale_factor` 全部留在 Rust 做。DPR 常常是 1.5，前端自己乘會飄一格（`screenX + 標題列高度` 這種算法在每個 DPI 都會錯一點）。
- **停靠熱區用「矩形重疊」會把並排視窗一路吞掉**：獨立視窗很寬，只要跟主視窗分頁列同一條水平帶就必中，使用者想左右並排會一直被吸回去。正解是「**獨立視窗頂部中心點**落在分頁列窄帶（回報高度補到 44 CSS px）內」，再配 450ms 駐留判定；快速掃過（每次停留 ~70ms）不會觸發。`windows::in_zone()` 有單元測試釘住這四種位置。
- **拖曳一定要 `setPointerCapture`**：WebView2 在指標離開視窗邊界後就不再派 `pointermove`，4K 螢幕一甩就斷（症狀：卡片停在邊界、放開才「突然」彈視窗）。`pointerdown` 抓 `e.currentTarget.setPointerCapture(e.pointerId)`，`pointerup`／`pointercancel` 放掉；事件還是會冒泡到 `window`。副作用：`click` 不一定再落在內層 button，所以「單純點一下換分頁」要在 `pointerup` 自己叫 `sessions.activate()`。
- **「拖到分頁列」這種手勢要看游標，不要看視窗幾何**：視窗頂部中心點對 44px 窄帶在寬螢幕上根本對不準，而且「停手 450ms 才合併」等於叫人按住乾等。正解＝Rust 用 `GetCursorPos` 輪詢游標（physical px）＋`GetAsyncKeyState(0x01)` 偵測左鍵放開，游標一進主視窗頂部 64px 帶就亮綠框，`down→up` 瞬間合併。
- **`set_tab_strip_rect` 是「熱區存在」的開關**：它只有分頁列真的畫出來時才會被叫到。所以 `showsTabStrip` 不能只看「本地有 store 的 detached」，要看 `detachedIds` —— 否則 app 重開後只剩獨立視窗時分頁列消失，拖曳就永遠無法合併回來（實測踩到）。
- **拖曳的「交給作業系統」寫法**：要 Chrome 那種「越線就生視窗還抓著拖」，就在 `detach_session` 建完視窗後丟一條執行緒 `sleep(90ms)` 再 `window.start_dragging()` —— `start_dragging()` 會進 OS 的 modal move loop，**不能**在命令執行緒直接叫（invoke 會等到放手才回來）。另外新視窗要**先種進 `DockTracker`**（用 `outer_position`／`outer_size`），停靠判定只看那張表，只靠 `Moved` 事件的話剛建好的視窗等於不存在，游標進熱區永遠不亮綠框。
- **停靠候選條件不要綁「游標壓在標題帶」**：Windows 拖視窗時 `Moved` 會晚到、抓點也常在標題列偏下方，嚴格條件實機幾乎不成立。改成「聚焦 or 300ms 內有 `Moved`」＋「只剩一顆獨立視窗時直接當它」，真正合併仍由 `down→up` 把關，所以 hover 只會亮框不會誤吞。
- **驗收腳本不要動使用者的滑鼠**：`SetCursorPos`／`mouse_event` 會把游標從人手上搶走（真的被抱怨過）。CDP 的合成 `PointerEvent`／`invoke` 就足以驗 detach／dock 的邏輯；只有「真游標進熱區」那條模擬不了（Rust 讀 `GetCursorPos`），交給 `cargo test --lib windows::` 的 `cursor_in_zone`／`is_dragging_window` ＋人工三秒確認。同理別用腳本叫前景或關視窗。
- **幾何記憶的鍵一定要用 `sessionFile`／`sessionPath`，不能拿 `sessionId`**：`s1`／`s2` 每次啟動都重編，拿它存 `detached.json` 的話「重開程式擺回原位」永遠對不上（同一次執行內外移／收回會對得上，所以 dev 很容易誤判已經好了）。`detach_session` 的 `memoryKey` 就是為此存在。
- **`cargo build --release` 編出來的 exe 不是「正式版」**：Tauri 用 build script 的 `TAURI_ENV_*` 決定載 `devUrl` 還是 `frontendDist`，只跑 cargo 會載到 `http://localhost:1420`（vite 沒開就是白畫面）。要驗正式版就 `npx tauri build --no-bundle`，別繞過它的 build script。
- **`#[tauri::command]` 的參數上不能放 `///`**：doc comment 展開成 `#[doc]` 屬性，編譯器直接擋 `allow, cfg, cfg_attr, deny, expect, forbid, and warn are the only allowed built-in attributes`。說明寫在函式 doc 或換成 `//`。
- **重啟還原的兩張清單不要混在一起**：`detachedIds` 是後端廣播的「現在真的有視窗」，會被整份覆寫；「上次在哪、這次還沒醒」要用另一個 `parkedIds` 自己存。混著用的症狀是畫面重整一次，獨立視窗入口就全消失了（`showsTabStrip` 跟著變 false，連拖回合併的熱區都關掉）。
- **`hand_off_to` 的視窗 label 不要跟著換**：label 是視窗的身分（`DockTracker`、`windows://changed`、`focus_detached` 全靠它），換會話只改 registry 的鍵，label 維持原樣；否則 tracker 認不出那顆視窗，停靠與焦點全會壞。
- **`window_at` 要自己讀視窗幾何，不要問 `DockTracker`**：tracker 只在 `Moved`／`Resized` 後才會更新，剛建好或剛 `navigate` 的視窗還沒被寫進去。這個判斷錯了就是使用者拖半天然後落空。
- **拖曳預覽用 `emit` 廣播、靠 `targetSessionId` 自己認領**：Tauri 的 emit 是「全 webview 廣播」，沒法只送給一顆。payload 裡必須帶「這是要給誰」（`targetSessionId`），目標視窗比對不符就忽略，否則每顆獨立視窗都會亮框。在 CDP 驗這條不用真滑鼠：`__TAURI_INTERNALS__.invoke("plugin:event|emit", {event, payload})` 就能驅動。
- **`emit` 不會回放舊事件**：獨立視窗是後來才開的，主視窗那份「分頁清單」早就發完了 → 新視窗永遠收不到，標題編號也因此算不出來。要「先問一次」（`tabs://request`），別期待訂閱就拿得到現況。
- **`animate:flip` 必須是 keyed `{#each}` 的唯一子節點**：編譯器會直接擋 `An element that uses the animate: directive must be the only child of a keyed {#each ...} block`。插槽、徽章那類额外元素要包在一層 wrapper 裡，被拖的那顆給 `duration: 0`（不然跟自己的 `translateX` 打架）。
- **水平排序要排除「被拖的那顆」再比中線**：它的 rect 被 `translateX` 帶到游標旁，拿它一起比就等於自己和自己比，永遠不會觸發 → 症狀是「要拖到整顆分頁尾巴才換位」。比對對象换成「其他分頁」並用它們的 `rect.left + width/2` 當 50% 中線。
- **「越線即彈窗」與「拖到別的視窗」無法共存**：拉出分頁的 28px 一定比目標視窗近，一彈窗手勢就交給 OS，後面的 hover 永遠不會命中。兩者只能選一；現在選擇 Chrome 行為（越線零延遲彈窗），互換功能已移除。
- **WebView2 建視窗會閃白**：`inner_size` 到第一帧之間是一片純白，深色主題下很刺眼。`WebviewWindowBuilder::background_color(Color(24,24,27,255))`（`tauri::window::Color`，tuple 是 r,g,b,a）。
- **剛拉出的視窗會被自己的熱區吞回去**：視窗是跟游標建的，放開那瞬間游標常還在主視窗頂部。`DOCK_COOLDOWN` 500ms 內讓 `is_dragging_window` 直接 false，不要只看 `last_moved`。

## 驗收環境

- **兩個 `pi-desktop.exe` 同時開會撞 WebView2**：同一份 user data folder 的第二顆會在建 webview 時直接 panic `HRESULT(0x8007139F) 群組或資源不是處在執行要求操作的正確狀態`。驗收要自己開一顆時，給它獨立 profile：`WEBVIEW2_USER_DATA_FOLDER=<某個空資料夾>`（順便讓接受測的 exe 不污染真的 `localStorage`／`settings.openTabs`）。
- **正式版 exe 也吃 CDP 環境變數**：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 對 release 一樣有效，不必開 `tauri dev`。
- **`window.__pi` 在正式建置不存在**：`import.meta.env.DEV` 會把整段除錯橋 tree-shake 掉，`scripts/detach-probe.mjs` 在 release 上是啞的（`Cannot read properties of undefined (reading 'sessions')`）。改用 `__TAURI_INTERNALS__.invoke` 直接打後端命令，見 `scripts/release-probe.mjs`。
- **exe 被自己開著就編不動**：`LNK1104: 無法開啟檔案 …pi_desktop.exe` 就是輸出檔被執行中的進程鎖住。別去殺別人的 exe，改 `CARGO_TARGET_DIR=src-tauri/target/verify npx tauri build --no-bundle` 編到旁邊去驗。
