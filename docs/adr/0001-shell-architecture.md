# ADR-0001 外殼架構：Tauri 2 + Svelte 5 SPA + Rust 管 pi 子行程

- 狀態：已決定（2026-12-05）；尚未實作
- 關聯：ADR-0002（pi 整合）、ADR-0008（工具鏈）

## 背景

目標是用 GUI 取代 pi 的 TUI。使用者指定 Tauri 2.0 + Svelte 5 + Tailwind CSS + shadcn-svelte。
外殼必須能：綁定工作區資料夾、建立／載入／刪除 pi 會話、串流顯示 agent 輸出（文字／思考／工具／圖片／diff）、顯示上下文用量、切換模型與思考強度、三段權限控制、右側可收合檢視面板。

## 決策

1. **前端：Vite + Svelte 5 SPA（不用 SvelteKit SSR）。**
   理由：shadcn-svelte 有官方 Vite 安裝路徑（shadcn-svelte.com/docs/installation/vite 已查證），桌面應用不需要 SSR／檔案路由，少一層 adapter-static 與 prerender 坑。
2. **Rust 側擁有 pi 子行程生命週期、JSONL 解析、檔案 IO、session 目錄操作。**
   前端不直接持有檔案系統能力。
3. **只裝兩個 Tauri plugin：`dialog`（選資料夾）、`opener`（系統瀏覽器／檔案總管）。**
   讀檔、列目錄、刪檔一律走自寫的 Rust command，把權限面壓到最小，也避開 plugin-fs scope 設定。
4. **通訊方向：** webview → Rust 用 `invoke` command；Rust → webview 用 Tauri event（合併節流，見 ADR-0002）。
5. **不用 SDK**（需要 Node/Bun 宿主，多一個 runtime）；**不用 print/json 模式**（單次執行，無法持續控制）。

## 後果

- 好處：交付單一 exe，執行期不需要 Node；pi 崩潰或重啟不會拖垮 UI；Rust 可精確控制子行程與 session 檔。
- 代價：Rust 要自己寫 JSONL framing（官方文件明確警告不能用 Node `readline` 之類會把 U+2028／U+2029 當分隔的讀取器，`docs/json.md`）；事件型別要在 TS 手寫一份對應。
- 代價：跨層除錯（Svelte ↔ Rust ↔ pi stdio）比單一 Node 進程麻煩，建議 Rust 側保留 stderr 日誌檔。
