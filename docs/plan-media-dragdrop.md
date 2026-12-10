# 計畫：對話區多媒體互動（拖曳／縮圖／燈箱）

> 交接來源：2026-12-08 風指定的下一輪工作。**已完成（2026-12-10）**，實作與驗收紀錄看 `docs/HANDOFF.md`；下面需求原封不動留著當規格。
> 動工前先讀 `docs/PITFALLS.md`，尤其是「exe 比源碼舊」與 WebView 安全協定那幾條。

## 需求原文（不要改寫，這份就是規格）

現在想為中間對話區（`Composer` 與對話歷史訊息列表）加入**「原生檔案與圖片拖曳放入 + 圖片縮圖渲染 + 點擊大圖檢視」**的完整多媒體互動體驗。

請按以下四個規格進行設計與實作：

### 1. 原生檔案與圖片拖曳（Tauri 2.0 `onDragDropEvent`）

- **監聽原生拖曳事件**：請勿依賴拿不到完整本機路徑的 HTML5 `ondrop`，請改用 `@tauri-apps/api/webview` 的 `getCurrentWebview().onDragDropEvent(...)` 監聽拖曳進入、懸停與放下事件（記得在元件卸載時執行 `unlisten()`）。
- **視覺回饋**：當拖曳檔案進入視窗或輸入框區域時，顯示半透明虛線高亮遮罩（例如「放開以附加檔案或圖片」）。
- **放下後的分類處理**：
  - 取得原生 `paths` 陣列後，統一走現有的 `nativePath()` 正規化路徑格式。
  - **一般檔案**（程式碼、文檔等）：直接複用現有「📎 附加」邏輯，將 `@完整路徑 ` 插入輸入框並聚焦。
  - **圖片檔案**（`.png`, `.jpg`, `.jpeg`, `.webp`, `.gif`）：除了將路徑（或圖片附件狀態）帶入待發送清單外，請在輸入框上方顯示**可移除的圖片縮圖預覽列**（滑鼠懸停顯示移除 `✕` 按鈕與檔名）。
- **加碼支援剪貼簿貼圖（`Ctrl+V`）**：監聽輸入框 `onpaste`，若剪貼簿包含 `image/*` 圖片資料，自動將其寫入工作區或系統暫存目錄（如 `tmp/paste-<timestamp>.png`），並同樣加入圖片縮圖預覽列與附件路徑中。

### 2. 輸入框待發送區與歷史訊息中的「圖片縮圖渲染」

- **解決 WebView 本地圖片載入限制**：請確認 `src-tauri/tauri.conf.json` 是否已開啟 `assetProtocol`（搭配 `convertFileSrc(fullPath)`），或透過 Rust 安全讀圖轉換，確保本機絕對路徑的圖片能在 `<img />` 中正常顯示而不被瀏覽器安全策略阻擋。
- **歷史對話訊息（Message Bubble）縮圖化**：
  - 在渲染使用者送出的歷史訊息時，自動識別訊息內引用的本機圖片路徑（例如 `@D:\...\shot.png` 或附件圖片列表）。
  - 在該則訊息氣泡中渲染精緻的**圓角圖片縮圖卡片**（固定最大高度如 `max-h-36`，`object-cover` 圓角邊框，底部顯示精簡檔名；若該圖片後來被刪除則顯示優雅的「圖片已不存在」佔位圖，不顯示破碎圖示）。

### 3. 點擊圖片開啟「大圖燈箱檢視器（Lightbox）」

- 無論是在**輸入框預覽列**還是**歷史對話訊息**中，點擊任何一張圖片縮圖時，彈出全螢幕半透明遮罩的**圖片燈箱（Lightbox Dialog）**：
  - 支援居中高清顯示原圖（自適應視窗大小，支援滾輪縮放或切換 100% 原始尺寸）。
  - 頂部或底部顯示完整檔案路徑、圖片尺寸資訊，並提供快捷按鈕：**「在檔案總管中顯示」**、**「複製路徑」**與**「關閉 (`Esc` 或點擊背景關閉)`**。

### 執行方式

請先檢查 `Composer.svelte`、訊息渲染元件（`CenterPane` / `MessageItem`）以及 `src-tauri/tauri.conf.json` 的安全協定設定，簡要說明你的路徑解析與縮圖渲染方案後，直接動手實作。

## 動工前必查（不是規格，是這台的實際狀況）

1. `src-tauri/tauri.conf.json` 目前**沒有** `app.security.assetProtocol`，也沒有 `csp` 以外的檔案協定設定 → 先開 `assetProtocol: { enable: true, scope: ["**"] }`（或收斂到工作區＋`$TEMP`），再改用 `convertFileSrc()`。開了記得 `cargo build`（exe 才會帶著新 capability）。
2. 現有的 `📎 附加` 在 `src/lib/components/app/Composer.svelte`（找 `attach`），插入格式是 `@路徑 ` 並聚焦 textarea——拖曳與貼圖都接同一支，不要另寫一套。
3. 路徑正規化用 `src/lib/workspacePath.ts` 的 `nativePath()`（`/` → `\`、去重複斜線），不要自己拼字串。
4. 歷史訊息渲染在 `src/lib/components/app/`（`CenterPane.svelte` 底下的 message item），圖片路徑辨識建議只認「`@` 開頭 + 圖片副檔名」與「訊息附件的絕對路徑」，不要用寬鬆 regex 掃全文。
5. 剪貼簿貼圖的落點：工作區有 `tmp/`（已在 `.gitignore`）就寫那裡，沒有工作區才退系統暫存；檔名 `paste-<timestamp>.png`。
6. Rust 端如果要「讀圖轉 base64」當後備（`read_image` command），記住大圖會爆記憶體與 IPC：先縮到 2048px 內再送，且回傳 `data:` URL 要限制大小。
7. 燈箱的「在檔案總管中顯示」現有 `reveal_path`（`files.rs`）可直接叫；「複製路徑」用 `navigator.clipboard.writeText`，Windows WebView2 可能要 `writeText` 失敗時退回 Rust 命令。

## 驗收條件

- 從檔案總管把 `.png` 拖進視窗 → 出現虛線遮罩 → 放開後輸入框上方出現縮圖列，`✕` 可移除，送出後歷史訊息裡是圓角縮圖。
- 一般檔案拖進來 → 只插入 `@路徑 `，不產生縮圖。
- `Ctrl+V` 貼圖 → `tmp/paste-*.png` 真的落地、縮圖出現。
- 點任何縮圖 → 燈箱開啟，Esc／點背景可關，「在檔案總管中顯示」與「複製路徑」都能用。
- 圖片被刪掉後重開會話 → 顯示「圖片已不存在」占位，不是破圖圖示。
