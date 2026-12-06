# ADR-0007 版面結構與高 DPI 規則

- 狀態：已決定（2026-12-05）；實作見下方「實作後修正」
- 依據：專案 `AGENTS.md`（跨解析度與高 DPI 自適應開發規範）

## 版面（三欄，參考截圖）

```
┌──────────────────────────────────────────────────────────────────────┐
│ 工作列（可省略，第一版不做自訂標題列）                                  │
├──────────────┬───────────────────────────────┬───────────────────────┤
│ 左欄 w-72    │ 中間 flex-1                   │ 右欄（可收）w-96      │
│ ┌──────────┐ │ ┌───────────────────────────┐ │ ┌───────────────────┐ │
│ │Pi desktop│ │ │ 會話標題 + 操作            │ │ │ 檔案 / Diff / 瀏覽器│ │
│ │ 新會話    │ │ ├───────────────────────────┤ │ │                   │ │
│ ├──────────┤ │ │ 訊息區（唯一垂直捲動）      │ │ │ 唯讀 CodeMirror    │ │
│ │工作區     │ │ │  ·思考（折疊）             │ │ │ 或 MergeView       │ │
│ │ ▸資料夾  │ │ │  ·工具卡（折疊 + diff徽章） │ │ │                   │ │
│ │  ·會話1  │ │ │  ·圖片                     │ │ └───────────────────┘ │
│ │  ·會話2  │ │ ├───────────────────────────┤ │                      │
│ │          │ │ │ 輸入框                     │ │                      │
│ │          │ │ │ 左下權限｜右下模型+思考    │ │                      │
│ │          │ │ │ 上下文用量進度條            │ │                      │
│ └──────────┘ │ └───────────────────────────┘ │                      │
└──────────────┴───────────────────────────────┴──────────────────────┘
```

## 硬規則（照 AGENTS.md 執行）

1. **禁寫死 px**：字級、間距、元件高一律用 Tailwind 相對單位（`text-xs/sm/base`、`p-2`、`gap-1.5`、`h-9`）。禁 `text-[14px]`、`w-[800px]`、`h-[220px]`。
2. **根容器**：`h-screen w-screen overflow-hidden flex flex-col`；水平區塊列用 `flex-1 min-h-0`。
   ⚠️ **`min-h-0` 是關鍵**——少了它，flex 子項會被內容撐高，外層就出現捲軸，這是最常見的破版原因。
3. **只有訊息區捲動**：`overflow-y-auto`；程式碼區塊橫向 `overflow-x-auto`（區域內捲，不外溢）。
4. **動態文字**：檔名／模型名／會話標題一律 `truncate` + `title` 屬性；訊息內文 `break-words`（長 URL／base64 不撐爆）。
5. **響應式**：`lg` 以上三欄；`md` 以下右欄預設收起；`< md` 左欄改 overlay（shadcn Sheet），用漢堡鍵開。

## Tauri 視窗（`src-tauri/tauri.conf.json`）

```jsonc
{ "width": 2560, "height": 1440, "minWidth": 1280, "minHeight": 800, "center": true }
```

- 這裡的數字是**邏輯像素**，不是 CSS px，不算違反第 1 條。
- 主人環境：3840×2160 實體 + Windows 150% 縮放 ＝ 邏輯 2560×1440，所以預設窗即螢幕滿版；Win+↓ 或雙擊標題列可最大化還原。
- 小螢幕（1080p 100%）會被系統夾到可用區域，`minWidth/Height` 1280×800 保證三欄不壞。
- `devUrl: "http://localhost:1420"`，Vite `strictPort: true`（Tauri 慣例）。

## 自測矩陣（交付前必跑）

| 解析度／縮放 | 視窗尺寸 | 檢查點 |
|---|---|---|
| 3840×2160 / 150%（主人環境） | 預設 2560×1440 ＝ 滿版 | 三欄比例、字級不糊、行高不擁擠 |
| 1920×1080 / 100% | 最小 1280×800 | 無水平捲軸、輸入框不被擠壓、按鈕不換行破版 |
| 3840×2160 / 200% | 縮到 min 1280×800 | 左欄不塌、右欄收起後中間區正常 |

## 深色主題

參考圖是深色。用 shadcn-svelte 的 CSS 變數主題（`--background`／`--sidebar` 等），預設 dark，`class="dark"` 掛在 `html`；不要硬寫 `bg-[#0d1117]`（寫死顏色等於寫死對比度）。

## 字型

介面字用系統字（`ui-sans-serif`），程式碼用 `ui-monospace`；不要為此多載 1MB 的 webfont（Windows 內建 Consolas／Cascadia 已足夠）。

## 視窗幾何記憶（2026-12-05 實作）

- 存檔位置：`<app_config_dir>/window.json`（`src-tauri/src/window_state.rs`），欄位 `{x, y, width, height, maximized}`。
- **一律實際像素**：`outer_position()` + `inner_size()`；`tauri.conf.json` 的 `1800×1100` 是「第一次開的預設」，有存檔就被覆蓋。
- 還原門檻：把左上角往內縮 40px 後必須落在任一顆螢幕內，否則整份丟掉、交回 `tauri.conf.json`（拔螢幕／換 DPI 都不會開在看不到的地方）。拿不到螢幕清單時不判斷、交給系統。
- 最大化時只記 `maximized: true` 並沿用上一次的還原尺寸，這樣「最大化 → 關 → 開」不會把尺寸寫成螢幕大小。
- 拖曳／縮放事件節流 600ms 寫一次，關窗（`CloseRequested`／`Destroyed`）無條件 flush。
- 前端偏好（模型、思考強度、右欄開關）不放這裡，走 webview 的 `localStorage` `pi-desktop:settings`。

## 更新（2026-12-06）：流體三欄＋即時回饋＋響應式降級

- **寬度全走 CSS 邏輯像素的 `clamp()`，不再有固定大像素**：中間訊息／輸入同一組 `w-full max-w-[clamp(680px,65vw,900px)] mx-auto`（4K 150% 邏輯 2560px 時鎖 900px 置中、1080p 開雙側欄縮到 680–780px）；`tauri.conf.json` 預設 `1280×820`、最小 `420×500`（邏輯像素）。
- **左右欄**：`settings.leftPaneCssWidth`／`rightPaneCssWidth` 沒拖過時是 `clamp(240px,16vw,280px)`／`clamp(340px,24vw,440px)`；拖過就記實際 px（左 `200–400`、右 `280–640`），雙擊 Resizer 回復流體。Resizer 一律 `hover:bg-primary/40 transition-colors`。
- **降級靠 `innerWidth`（`src/lib/viewport.svelte.ts`）**：`< 1180px` 自動收右欄、`< 820px` 自動收左欄並把兩欄改成 `Sheet` 覆蓋層（`App.svelte` 傳 `overlay` 給 `LeftPane`／`RightPane`：不佔寬度、不畫分隔線、不出 Resizer）、`< 600px` `narrow`（對話 `px-3`、藏按鈕文字）、`< 480px` `compact`。只在「使用者沒手動開過」時自動收，寬回來會還原。
- **浮層不要用 `absolute` 掛在會裁切的容器裡**：底排 chips 的 `.chip-row` 是 `overflow-x-auto`（且 `container-type: inline-size`），`absolute bottom-full` 的面板會被整塊裁掉。`PopoverPanel.svelte` 改走 HTML Popover API（`popover="manual"` ＋ `showPopover()`）丟 top layer，自己用 trigger 的 `getBoundingClientRect()` 算 `top/left`（往上長、上面塞不下改往下、四邊夾在視窗內），並在 `resize` 時重新定位。
- **空白會話歡迎頁置中**：`messages.length === 0` 時主區是 `flex-1 flex flex-col items-center justify-center`（`PiDesktop` 標題＋4 張快捷卡），寬度同樣吃上面那組 clamp；卡片點下去 `composer.fill()` 填進輸入框（草稿因此搬到 `src/lib/composer.svelte.ts`）。
- **送出瞬間就要有畫面**：`rpc.send()` 立刻貼上「使用者泡泡＋assistant 佔位」（`ChatItem.pending`／`pendingSince`／`optimistic`／`thinkStartedAt`／`thinkMs`），`MessageList.svelte` 在 `pending` 時畫呼吸點點＋`正在連線並思考中 1.2s`；`message_start` 就地把佔位補正成真的訊息（不重插），思考標題列串流中是 `思考中…`＋spinner、第一個 `text_delta` 才結算成 `已思考 X 秒`。生成期間送出鍵變停止鍵。
