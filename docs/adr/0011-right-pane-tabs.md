# 0011 右側面板改多分頁：分頁列取代「文件／Diff／瀏覽器／更變」四顆標籤

- 狀態：已決定，已實作
- 日期：2026-12-07

## 背景

舊右欄（`docs/adr/0006-right-pane.md`）是「一顆大標籤 = 一種面板」，同一時間只能看一種，
而且換標籤就丟掉上一份內容：看完 `a.ts` 的 diff 想再對照 `b.ts` 得來回切、每次重讀；
agent 開著的 dev server 預覽，只要去看一眼 diff 就被換掉。

使用者要的是**像瀏覽器那樣**：右欄是分頁列，開過的檔案／diff／預覽各自活在自己的分頁裡，
隨時關、隨時開，關掉就整包丟掉；空白分頁裡預設列一排按鈕（文件／Diff／瀏覽器／本輪文件／Git），
按了就開一個新分頁做事。

同時「更變」清單要改成**本輪文件（逐筆操作記錄）**：每一次 `read`／`write`／`edit` 各一列，
不是一個檔一列（同檔改三次要三列）。

## 決策

1. **`rightPane.svelte.ts` 從「一種面板一個狀態」改成 `PaneTab[]`**：
   每個 `PaneTab` 自己帶 `file`／`diff`／`preview` 內容槽與 `history`，`activeId` 指目前那個。
   `MAX_PANE_TABS = 8`，超過就丟最舊的**非目前**分頁（不是丟目前那個，使用者正在看的不能消失）。
2. **分頁去重靠 `kind + path`**（`sameTarget`）：同一個檔已經開著就切過去，不再開第二個；
   瀏覽器例外（永遠可以再開一個）。`目前是空白分頁就填它`，所以從空白分頁按按鈕不會多一跳。
3. **`openTab()` 必須回傳 store 裡那個 proxy**（`this.tabs.find(...)`）而不是剛建的 plain 物件。
   Svelte 5 的 `$state` 陣列會在指派時換成代理，拿原始物件去改 `tab.file`／`tab.diff`，
   畫面不會有任何反應（踩過：分頁開出來永遠是空的）。`#loadFile()` 因此也改成「把內容塞進指定分頁」，
   不再透過 `openFile()` 轉一手（轉一手會把「目前分頁」改成它，restore 時把別的分頁內容蓋掉）。
4. **分頁狀態跟著 `settings` 存**（`rightPaneTabs`／`rightPaneActive`，只存 `kind`＋`path`），
   重開程式長回一樣的分頁，內容再非同步補讀。restore 可能比 pi 子進程綁 `cwd` 早，
   所以 `App.svelte` 掛一個 `$effect`：`rpc.cwd` 一有值就 `rightPane.fillMissing()` 補內容。
5. **「更變」改成「本輪文件」`operations.svelte.ts`**：直接吃 `rpc.items` 的 tool 呼叫（**不做 Map 去重**），
   每筆算 `{ toolName, kind(read/write/edit/multi_edit), path, added, removed, patch, size, time }`，
   篩選 chips `全部／寫入／編輯／讀取`，`檔案數`另外用 Set 算。點一列展開 `toolDetails.patch` 的單欄 diff，
   高度黏內容（`min(256, 行數 × 17 + 6)`）。
6. **新增 Git 分頁**：`gitGraph.svelte.ts` + Rust `git_log`／`git_commit_files`／`git_sync_state`。
   提交圖是自製（`git log --graph` 的 `* | \ /` 直接當字串畫，lane 線用 `font-mono` 等寬），
   refs 拆成徽章（`main`／`origin/main`／`tag:`）。點一筆 commit 開**新分頁**看那個 commit 的 diff
   （`origin: "commit"`，不能重讀，標題列要說清楚）。
7. **瀏覽器分頁沿用原本 `preview_page`（srcdoc）／`probe_local_url`**：
   `#browserTab()` 挑「目前就是瀏覽器就沿用」的分頁，上一頁／下一頁才不會每次長一個新分頁。
   失敗（打錯路徑／非本機網址）**只更新提示，不抹掉已經看到的內容**。
8. **「本輪文件」多一欄「編輯文件」**（`operations.documents`，`OpFilter` 加 `"doc"`）：
   把逐筆操作壓成**一檔一列**的交付清單（寫入／編輯才算，讀取不算），同一檔多次操作合成 `+N −M`／`N 次`，
   標題列顯示 `交付 N 個檔案 · +A −R`；有整份寫入過的標「新檔」（sky），否則「修改」（amber）。
   點列**不帶最後一次的 patch**（那只看到最後一段 hunk），改走 `showPatch(path)` 讓 git 給「整個檔對 HEAD」的 diff；
   新檔 `git_diff` 會自己組一份全新增的 patch，沒差異就回一句「跟 HEAD 沒有差異」不長空分頁。
9. **diff 分頁可以跳去看檔案本體**：標題列加一顆 `FileText`（`title="開啟這個檔案"`）→ `openFile(tab.path)`，
   會在分頁列尾端長（或切到）那個檔的檔案分頁。

## 結果

- 右欄現在可以同時掛著：本輪文件、Git、`a.ts`、`a.ts` 的 diff、dev server 預覽。
- `docs/HANDOFF.md` 的下一步 1、2（本輪文件／Git 分頁）與 3（窄版分頁直排）一起解決。
- 代價：分頁列在 430px 寬會橫向捲動（已加 `scrollIntoView` 把選中那個捲進視野、＋ 鈕釘在捲動區外），
  最多 8 個分頁。
