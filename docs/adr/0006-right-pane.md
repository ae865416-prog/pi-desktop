# ADR-0006 右側面板：檔案／diff 檢視（網頁交給系統瀏覽器）

- 狀態：已決定（2026-12-05）
- 關聯：ADR-0004

## 版面

可開／可收的右欄，寬度用 rem 級距（`w-80` / `w-96` / 可拖曳到 `28rem` 上限），收起後 `w-0` 並隱藏。
分頁（tab）型：`檔案`、`Diff`；tab 狀態放前端 store，重啟後從 `state.json` 還原。
（網頁不佔用右欄分頁，見下方瀏覽器決策。）

## 檔案檢視

- Rust command `read_workspace_file(workspace, relPath)` → 回 `{text, truncated, size}`。
- 前端用 CodeMirror 6 **唯讀**（`codemirror` 6.0.2 + 語言包），保留行號與語法高亮；不給編輯能力（改檔案是 agent 的工作，避免兩邊打架）。
- diff 檢視用 `@codemirror/merge` 6.13.0 的 MergeView（左舊右新）；只有 unified patch 時退回純文字渲染。
- `firstChangedLine` 用來把游標捲到第一個變更處。

## 安全

所有路徑必須在已綁定的工作區內：Rust 端 `canonicalize()` 後做前綴比對，不符就拒絕（防 `..\..\` 與 symlink 逃逸）。
`opener` 的 URL 只准 `http`／`https` scheme（防 `file://`、`javascript:` 被模型或網頁誘導）。

## 瀏覽器（決策：**只做 A，系統瀏覽器**）

使用者定案（2026-12-05）：**省資源，右欄只負責打開看檔案就好**，網頁一律交給系統瀏覽器。

| 方案 | 可行性 | 結論 |
|---|---|---|
| A. `plugin-opener` 開系統瀏覽器 | 穩、零風險 | **v1 唯一實作**；右欄頂端留網址列與最近開啟紀錄（記錄存 `state.json`） |
| B. `<iframe>` 內嵌 | 多數網站被 `X-Frame-Options`／CSP frame-ancestors 擋 | 不採用 |
| C. Tauri child webview | 技術上可行（已查證：`new Webview(window, label, {url,x,y,width,height})`，且 `setPosition`／`setSize`／`setFocus` 存在，需 `core:webview:allow-create-webview`、`allow-set-webview-position`、`allow-set-webview-size`、`allow-set-webview-focus`，全不在 default；Rust 側要 `tauri = { version="2", features=["unstable"] }`） | **v1 不實作，也不加 cargo feature**，避免編譯鏈依賴 unstable；留作 v2 紀錄 |

若未來要做 C 的三個已知坑（先記著）：child webview 永遠壓在最上層會蓋住 Dialog／下拉選單（開浮層前要先縮成 0 或隱藏）；拖曳右欄連續 `setSize` 會抖（用 rAF 節流）；被導覽過去的網站絕不能拿到 Tauri API（不給 `withGlobalTauri`）。

## 其他

- 右欄「查看 agent 編輯的文件」應直接吃 `edit` 的 `details.patch`，不必重新讀檔比對，避免 dirty state 誤判。
- 大檔（> 2MB）先截斷並提示，不要整包丟進 webview。

## 實作後修正（2026-12-05）

- tab 狀態與「右欄收合」目前先落前端 `localStorage` 的 `pi-desktop:settings`（`src/lib/settings.svelte.ts`），**還沒搬進 `state.json`**；等 Rust 端真的生出 `state.json` 再統一，免得現在兩邊各寫一份。
- 收合入口有兩顆：中間欄標題列的 `PanelRight` 鈕、右欄自己標題列的 `X` 鈕（`CenterPane.svelte`／`RightPane.svelte`），狀態只有 `settings.rightPaneOpen` 一個來源。

## 實作紀錄（2026-12-05，檔案／diff 檢視落地）

- Rust 端：`src-tauri/src/files.rs` 的 `read_workspace_file(workspace, path)` 回 `{path, workspace, text, size, truncated, lines}`；先 `canonicalize()` 再 `starts_with(root)`，`..\..\` 與工作區外絕對路徑都會被拒。> 2MB 截斷並回 `truncated: true`；前 8KB 有 NUL 就當二進位拒絕。單元測試 6 支（讀檔／絕對路徑放行／逃逸拒絕／資料夾拒絕／UTF-8 切點／二進位拒絕）。
- 前端：`src/lib/rightPane.svelte.ts`（狀態）、`src/lib/codemirror.ts`（`mountViewer`／`mountMerge`）、`src/lib/diff.ts`（unified patch 拆左右側 + `+n −n` 統計）。
- 工具卡直接吃 `tool_execution_start.args.path` 與 `tool_execution_end.result.details.patch`（`ChatItem.toolArgs` / `toolDetails`）；沒有 patch 就退回讀檔，`bash` 這種沒路徑的卡片是 disabled。
- MergeView 兩側**關掉 `lineWrapping`**——換行會讓左右行對不齊，窄欄寧可水平捲；單檔檢視才開換行。`firstChangedLine` 用 `EditorView.scrollIntoView` 捲到新檔側，行號超出就夾住。
- patch 解析不出 hunk（`sides.parsed === false`）就退回 `<pre>` 原文，不硬塞進 MergeView。
- 寬度可拖（左邊界 handle）：`settings.rightPaneWidth`，夾在 20–28rem、0.5rem 級距；分頁記在 `settings.rightPaneTab`，兩者都進 `localStorage`。
- 已知未做：右欄頂端網址列與「最近開啟紀錄」（A 案 `plugin-opener` 還沒接）、`state.json` 仍不存在。
