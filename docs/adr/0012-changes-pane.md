# 0012 右欄「變更」分頁：文檔／程式碼雙分類 ＋ 三段式版面 ＋ 快捷鍵

- 狀態：已決定，已實作
- 日期：2026-12-07
- 取代：`docs/adr/0011-right-pane-tabs.md` 裡「本輪文件（逐筆操作記錄）」那一段

## 背景

`0011` 把「更變」做成**逐筆操作記錄**（同一個檔改三次就是三列），後來又長出一個
「編輯文件 chip」把它壓成「一檔一列」。結果是兩種視角疊在同一欄裡：

- 要**看這一輪到底交了什麼**，得先點 chip、再一列一列點開 diff 分頁 —— 每次點擊都換分頁，
  比對兩個檔要來回切，回來還得重新找剛才看到哪一行。
- 交接文檔（`.md`）跟程式碼混在一張清單：**文檔要看內容、程式碼要看差異**，
  同一個 `UnifiedDiff` 對 markdown 只是「滿江紅」，讀不下去。

使用者要的是：**一個清單、兩個分類（文檔／程式碼），點一下就在原地看內文**，
而且「看程式碼的 diff」與「讀交接文檔」兩件事要各自有合理的預設視圖。

## 決策

1. **資料層壓成一筆一檔**（`src/lib/operations.svelte.ts`）：新增 `categorizePath()` 與
   `documents` getter，同一路徑只留最新狀態（`status: "added" | "modified"`）＋**累計** `+N −M`＋次數。
   `read` 不進交付清單（讀不算貢獻），`write` 過的檔一律算 `added`。
   分類只看路徑（`categorizePath`）：副檔名 `.md/.mdx/.txt/.rst` 或路徑含
   `docs/`／`specs/`／`plans/`／`handover`／`spec`／`architecture`（不分大小寫）＝ `doc`，其餘 `code`。
   **不看工具名、不看內容**——同一個 `.md` 不管怎麼改都還是文檔。
2. **清單／檢視器狀態抽出 `src/lib/changes.svelte.ts`**：`open`／`path`／`mode`／`listOpen` 四個 `$state`，
   加內文與 patch 的快取（`payloads`）。放在 store 而不是元件裡，是因為切分頁、關掉右欄再打開，
   使用者會期待「剛才看到哪」還在（`0011` 的分頁就是這個原則）。
   內文用 Rust `read_workspace_file`、差異用 `git_diff`，兩邊 `Promise.allSettled` **各自失敗各自顯示**：
   檔案讀不到不能讓 diff 一起消失，反之亦然。
3. **三段式版面用純 CSS 寬度切換，不換元件樹**：
   `open=false` 只有清單（窄側邊欄）；`open=true` 清單窄欄 ＋ 檢視器；`open && !listOpen` 檢視器滿版。
   清單那一欄的 `width` 在 `min(208px, 40%)` 與 `0` 之間過渡（`transition: width 200ms`）——
   **不要**用 `{#if}` 拆掉再掛回来，CodeMirror 會被重建、diff 捲動位置會跳。
4. **智慧預設（`smartMode()`）**：`code` ＋ `modified` → `diff`；`doc` 或 `added` → `clean`。
   理由：改過的程式碼「改了什麼」才是重點；全新的檔或文檔「整份長什麼樣」才是重點，
   而 markdown 用 `renderMarkdown()` 渲染成可讀版面（`UnifiedDiff` 對 `.md` 沒有意義）。
   使用者按 `V` 或點開關隨時可以翻案，store 記住的是他手動選的那個。
5. **右欄變窄時自動收起清單**（`select()` 裡判斷 `settings.rightPaneWidth < 620`）：
   440px 的欄寬再切一排清單，內文只剩 240px，長行折成三行比不開還難讀。
   **但 `[` 一定叫得回來** —— 自動行為只在使用者「沒講話」時生效。
6. **開檢視器時按預算把欄寬拉開**（`#makeRoom()`）：`room = innerWidth − 280（左側欄）− 480（對話欄最低）`，
   目標值 `min(640, max(280, room))`。**不能無腦拉到 `MAX_RIGHT_PANE_WIDTH`**：1200px 的視窗拉到 640
   會把中間對話欄壓到 320px，輸入框直接往外爆（實際踩過，截圖上輸入框壓在狀態列上）。
   流體寬度（`rightPaneWidth === null`）**不動**，那是使用者自己選的「跟著視窗縮放」。

## 補记（同日補）：diff 的比對基準設錯了

第一版上實機後，所有檔都變成「跟 HEAD 沒有差異」—— 因為使用者一 commit，`git_diff`（工作區對 HEAD）
就全部是空的，但清單上的 A／M 是**會話**的統計。兩個基準不一致就是 Bug。

修法：`git_diff` 還是首選（未 commit 時它最準，看到的是檔案最後的樣子），空的就降級：

1. `operations.sessionPatch(path, text)`：把本會話對這個檔的 `edit` patch 依時間串起來，
   標一句「HEAD 已經把這個檔的變更吃掉了，下面是本會話的 N 筆編輯紀錄」。
2. 沒有 patch 但讀得到內容 → 組一份「整份新增」的 unified patch（跟 git 對 untracked 檔的作法一樣）。
3. 兩者都沒有 → 老實講「跟 HEAD 沒差異、也沒留下 patch」，不要裝作沒變。

同一條備援也接到 `rightPane.#restoreDiff()`（從工具卡點 diff 分頁走的就是那條），
`origin: "session"` ＋ `note` 讓標題列下面的小横條說明這份 diff 是哪來的。

**教訓**：清單的 A／M／±N 是「會話統計」，diff 是「工作區對 HEAD」，兩者必須各自標清楚，
不能讓一個沉默的空白去冒充另一個。

## 結果

- 「變更」分頁：`變更` 一個核心分頁，兩個 `Collapsible`（`文件與規格 (N)`／`程式碼變更 (N)`），
  row ＝ 檔名（`title` 滑過看完整路徑）＋ `A`／`M` badge；不開檢視器時多顯示 `+N −M`。
- 檢視器工具列：`收合清單｜路徑＋分類＋狀態｜Diff／內容｜✕`，快捷鍵
  `J/K`（或 `↑/↓`）換檔、`V` 切 diff／內容、`[` 收合清單、`Esc` 關閉；
  跟 `Composer` 的輸入框與 CodeMirror 的 `.cm-editor` 會被 `isEditable()` 擋掉，不會搶打字。
- `OperationLog.svelte` 刪掉（`PaneTab` 的 `opId`／`opFilter` 一起移除），
  `kind: "ops"` 的分頁標題由「本輪文件」改成「變更」。
