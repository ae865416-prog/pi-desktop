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
