
## 交接文件（`docs/HANDOFF.md`）
- **簡短就好**：只寫「現在狀態」「下一步」踩坑內容超過五條另外寫一份檔案改成索引方式，其餘不寫。
- **歷史不進交接**：進度與決策查 `docs/adr/`，改了什麼查 `git log`，不要抄進 HANDOFF。
- 禁止流水帳 changelog、禁止複製 ADR 條文、禁止貼大段程式碼。
- 每次只覆寫，不往後疊；過期的段落直接刪掉。

## Git 操作規範
- 你可以直接用 `bash` 執行唯讀 Git 指令（如 `git status`、`git diff`、`git log -n 5`）來掌握目前的程式碼變更。
- 當使用者要求存檔（commit）時，請先用 `git diff` 檢視變更內容，並撰寫清晰簡潔的 Conventional Commits 訊息。
- **安全紅線**：嚴格禁止在未經使用者明確同意下，執行任何破壞性或遠端強制變更指令（如 `git reset --hard`、`git push --force`、`git clean -fd`）。

## 檔案與機密
- `.gitignore` 已排除：`node_modules`、`dist`、`src-tauri/target`、各種安裝檔、`.env*`、`*.key`／`*.pem`／`*.pfx`、`auth.json`、`*.local.json`、`*.jsonl`（pi 會話）、`.pi/local/`、`AGENTS.override.md`。
- **憑證與 token 一律不進版控**，也不寫進 ADR、HANDOFF、commit message、程式碼註解。需要範例就放 `.env.example`（已在 ignore 白名單）。
- `AGENTS.md` 本身要進版控（它是給 agent 的專案規則）；個人路徑／私事寫 `AGENTS.override.md`，該檔已被忽略。
- 發現疑似機密檔被 `git status` 列出時，先停下告知使用者，不要自行 commit 或改寫歷史。
- 一次性殘留（截圖、log、備份、臨時 repo）丟專案下 `tmp/`（不進版控），要重複用的探針／腳本放 `scripts/`，不得在專案外的C、D、E、F、G槽內留下任何殘留物。
- 正確做法：按 PID 殺（`kill <pid>` / `taskkill /F /PID <pid>`）；要用名稱就只能指定**自家程式**（`/IM pi-desktop.exe`）；vite／dev server 先 `netstat -ano | grep "<port>"`（或 `Get-NetTCPConnection -LocalPort <port>`，走 pwsh 逃生門）找 PID 再殺。


