# ADR-0006 右側面板：檔案／diff 檢視（網頁交給系統瀏覽器）

- 狀態：已決定（2026-12-05）；**面板形態已被 [0011](0011-right-pane-tabs.md) 取代**（單一標籤 → 多分頁），內容規格仍有效
- 關聯：ADR-0004、ADR-0011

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

## 修訂（2026-12-05，使用者第二輪定案）：右欄自己有一個「瀏覽器」分頁

原本的「網頁一律丟系統瀏覽器、右欄不開分頁」被使用者推翻一半：**外部網址還是給系統瀏覽器，但 agent 產出的網頁檔要在右欄直接看到畫面**。

- 分頁變成三顆：`文件` / `Diff` / `瀏覽器`（使用者原話是「只要加上［瀏覽器］［文件］這兩個按鈕」，Diff 是既有功能，保留成第三顆，不吃版面）。
- 網址列 **不記憶任何東西**：重開程式就是空網址＋空狀態（推翻本 ADR 上面「最近開啟紀錄存 `state.json`」那條）。只有一次執行期間的上一頁／下一頁清單放 store（`rightPane.svelte.ts` 的 `#history`），關掉就沒了。
- 網址列 enter：`http(s)://` → `plugin-opener` 的 `openUrl()`（`opener:default` 已含 `allow-open-url` + `allow-default-urls`，實測可開）；`javascript:`／`file:` 這類 scheme 直接擋掉並提示；其餘字串當工作區相對路徑丟去預覽。
- 本地網頁檔怎麼渲染：**不能**直接把 iframe `src` 指向 `http://pi-file.localhost/...`。Tauri 的 `register_uri_scheme_protocol` 在 Windows 上會把該協定包成 `http://<scheme>.localhost`，被當成「遠端 origin」→ Tauri 注入的 IPC 一律被 ACL 擋掉（`about:srcdoc` 這種 opaque origin 才是遠端，真的拿不到 IPC）。所以改成：
  1. Rust command `preview_page(workspace, path)` 回 `{origin, baseUrl, text, size, truncated, path}`；
  2. 前端把 `<meta charset>` + 強制 CSP + `<base href={baseUrl}>` 塞進 `<head>`，整份丟 `iframe srcdoc`，iframe 掛 `sandbox="allow-scripts allow-forms allow-modals"`；
  3. 文件自己的相對資源（css／js／圖／字型）才走 `pi-file://` 子資源協定（`src-tauri/src/preview.rs` 的 `handle`），路徑第一段是 base64url 編碼的工作區根、後面是 percent-encoded 相對路徑，一律過 `files::resolve_in_workspace`（逃逸 → 403，> 32MB → 413，`no-store` + `nosniff`）。
- 文件內的 CSP：`default-src 'none'`；只放行 `img-src`／`style-src`／`font-src`／`media-src`／`script-src` 到 `origin` 與 `unsafe-inline`；`connect-src 'none'`、`frame-src 'none'`、`form-action 'none'`。也就是說頁面能畫、能跑自己的 inline script，但**打不出去也抓不到外部網路**。
- 入口：訊息裡的工具卡只要路徑是 `.html`／`.htm` 且不是 running，標題就寫「在側邊欄預覽」、圖示換地球；點下去直接切到瀏覽器分頁渲染（`rightPane.openTool` 內分流），其他檔案／patch 行為不變。
- 尚未做（已知）：參考圖那種多分頁 tab strip（`+` 開新分頁、分頁可關）、`file://` 與 `http://localhost` dev server 的直連預覽（後者要處理 Tauri IPC 注入與 CSP，牽涉較大）。

## 更新（2026-12-06）：單欄 diff 自己畫（雙欄行號）

- **CodeMirror 的 `unifiedMergeView` 不能用**：它只有一根 gutter（只吐新檔行號），做不出參考畫面那種「舊│新」雙欄行號。所以單欄改成自製 `src/lib/components/app/UnifiedDiff.svelte` 純 HTML：每列 `flex items-start`、左邊兩格 `w-9 shrink-0 text-right tabular-nums select-none`（舊、新，沒有的那側留白）、中間 `+`／`-` 記號、內容 `min-w-0 flex-1 whitespace-pre-wrap break-all`（`items-start` 讓程式碼折多行時行號仍貼第一行）；hunk 之間補「⋯ 略過 N 行」。
- **行號在 parser 就算**：`src/lib/diff.ts` 的 `parseUnifiedPatch` 除了 `sides` 之外吐 `rows: UnifiedRow[]`（`{ kind, oldNo, newNo, text }`），計數器照 git 規則走——context 兩邊各 +1、`-` 只加舊、`+` 只加新；不要用陣列 index 或新檔行號回頭湊舊行號（連續刪除會跳號）。
- `mountMerge()`（`src/lib/codemirror.ts`）只剩並排模式，`mode` 參數移除。捲動接續：並排用 `MountedViewer.getScrollTop/setScrollTop`（容器是 `.cm-mergeView` 本身），單欄由 `UnifiedDiff` 的 `onscroll` 回報給 `RightPane` ＋ `initialScrollTop`／`focusLine` 還原。
- 附帶改動：`Composer` 拿掉 `@` 提及按鈕（附加檔案就夠），`insertMention()` 一起刪。
