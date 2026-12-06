# ADR-0005 中間區：可折疊卡片、diff 徽章、圖片、上下文用量

- 狀態：已決定（2026-12-05）；尚未實作
- 關聯：ADR-0002（事件來源）、ADR-0006（右側檢視）

## 需求 → 實作對映

| 需求（參考圖） | 實作 |
|---|---|
| agent 訊息靠左、使用者訊息靠右氣泡 | 訊息列表 + `justify-end` 使用者泡泡 |
| 思考卡片可折疊、串流時自動展開 | shadcn Collapsible；`thinking_delta` 累積，`thinking_end` 覆蓋 |
| 工具卡片（編輯／運行命令／讀取圖片） | `tool_execution_start(args)` 決定標題與 icon |
| 工具卡右側狀態 | `tool_execution_end(isError, durationMs)` → 綠／紅點；收合時顯示一行摘要 |
| `編輯 src\... 1KB +4 -0` | `edit` 工具 `result.details = {diff, patch, firstChangedLine}` |
| 檔名可點 → 右側開檔 | 點擊把 `{path, diff}` 丟右側面板 |
| 圖片顯示 | tool result 的 `content[]` 可含 `{type:"image", data:"<base64>", mimeType}` |
| 底部輸入框 + 上下文用量 | `get_session_stats.contextUsage` |
| 左下的權限三選一 | ADR-0003 |
| 右下模型＋思考強度 | `get_available_models` / `set_model` / `set_thinking_level` |

## 已查證的細節（關鍵）

### diff 直接吃 pi 的 details，不要自己算

`dist/core/tools/edit.d.ts`：

```ts
export interface EditToolDetails {
    /** Display-oriented diff of the changes made */
    diff: string;
    /** Standard unified patch of the changes made */
    patch: string;
    /** Line number of the first change in the new file (for editor navigation) */
    firstChangedLine?: number;
}
```

→ `+N -M` 徽章＝數 `details.diff` 裡以 `+`／`-` 開頭的行（跳過 `+++`/`---` 標頭）。
→ 右側 diff 檢視可直接渲染 `details.patch`（unified patch）或 `details.diff`（帶行號的顯示版）。

**`write` 工具沒有 details**（`dist/core/tools/write.d.ts` 沒有 Details 介面）→ 新增檔案用 `args.content` 的行數算 `+N -0`。
`bash`／`powershell`／`read`／`grep`／`find`／`ls` 沒有 diff，不顯示徽章。

### 圖片

`docs/message-types.md:27-37`：`ImageContent { type:"image"; data: string /* base64 */; mimeType: string }`。
前端組 `data:${mimeType};base64,${data}` 直接餵 `<img>`；縮圖上限（例如卡片內高 12rem），點擊在右側開大圖。

### 上下文用量

`get_session_stats` 回 `tokens{input,output,cacheRead,cacheWrite,total}`、`cost`、`contextUsage{tokens,contextWindow,percent}`。
⚠️ `docs/rpc-commands.md` 註明：**剛壓縮完 `contextUsage.tokens` 與 `percent` 會是 `null`**（等下一次 assistant 回應才有）→ UI 顯示「—」，不要顯示 0%。

### 折疊狀態要記住

卡片折疊狀態依 `toolCallId`／`contentIndex` 存前端 Map，重新渲染（含載入舊會話）保持一致；預設：思考收合、正在串流的那一張展開、工具卡執行中展開、完成後收合成一行。

## 效能底線

- 訊息超過 ~300 則啟用虛擬滾動。
- 高亮（shiki）只在卡片展開時才計算，且結果快取。
- 串流文字不要每 delta 觸發 markdown 全量重繪：先渲染純文字，`text_end` 才轉 markdown。

## 依賴

`marked`（markdown）、`shiki`（高亮）、`lucide-svelte`（icon）、shadcn-svelte 的 `Collapsible`／`Scroll Area`／`Bubble`／`Code Block`／`Select`／`Dialog`。
`diff` 套件只在需要「自算 diff」時才裝（例如想把 `write` 前後比對）——第一版可以不要。

## 修訂（2026-xx）：串流也直接渲染 markdown

原本寫「先渲染純文字，`text_end` 才轉 markdown」，實測後推翻：

- 純文字會把 `**粗體**`、`` `src/lib/rpc.svelte.ts` `` 連記號一起印出來（截圖對照 PI TUI 與 DSH 差很多），
  而且**歷史訊息本來就是 markdown 純字串**，不渲染等於整段對話都在看記號。
- 改成一邊串流一邊渲染，靠 `src/lib/markdown.ts` 的整段字快取（上限 120 筆）撐住效能：
  同一段文字只有長度變了才重算，實測打字感沒有差。
- 一律過 `DOMPurify.sanitize` 再進 `{@html}`（內容是模型產生的）。
- 行內程式碼給深色小方塊（`.markdown :not(pre) > code`，`foreground 9%` 底 + 細邊框），
  這是「指令／路徑要一眼看出來」的主要手段，比照 DSH。
- `shiki` 高亮仍未做，整段程式碼目前只是深底等寬字；要做的時候照原規則（展開才計算＋快取）。

## 修訂（2026-xx）：整段程式碼上 shiki 高亮

原本排「之後再說」的高亮做掉了，形狀照原規則：

- 語言與主題都 `import()` 按需載（`LANG_LOADERS` 白名單 19 種，不認得的語言維持原文，不去猜），
  引擎用 `createJavaScriptRegexEngine`（不載 wasm）。`npm run build` 可以驗證：語言被切成獨立 chunk。
- **亮暗兩套主題同時吐**（`themes:{light,dark}` + `defaultColor:false`），顏色交給 `app.css` 的
  `.markdown pre.shiki span{color:var(--shiki-light)}` / `.dark … {color:var(--shiki-dark)}` 切——
  `index.html` 是 `<html class="dark">`，只寫死亮色主題會在近黑底上打出一坨看不見的深色字。
- `structure:'inline'` 只吐 `<span class="line">`，直接塞回既有的 `<code>`，不另外做一層 `<pre>` 樣式。
- **超過 18 行先收起來**（`max-height:18rem` + 「展開（共 N 行）」），展開那一刻才算；
  沒超過的用 `IntersectionObserver` 等到進畫面才算，往上滑掉的歷史區塊不燒 CPU。
- `(語言, 程式碼)` 當 key 快取整段 HTML（上限 200 筆），串流重繪不會重算；
  高亮 async 回來後會比對 `code.textContent` 長度，訊息又長了一段就放棄這次結果。
- Svelte action `use:codeEnhance={item.streaming}`：串流中不動 DOM（每幀重掛會閃），停下來才排一次掃描。
