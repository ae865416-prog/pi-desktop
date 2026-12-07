# 0010 執行控制：送出／停止一顆按鈕

- 狀態：已實作（2026-12-06；按鈕本體早就在，這輪補上「移除 `/stop`」與驗收）
- 日期：2026-12-05

## 背景

現在 `src/lib/components/app/Composer.svelte` 右下角只有一顆 `送出`（`Button` + `Send` icon），
agent 跑起來之後這顆會變成 disabled，要中止只能打 `/stop` 或去別的地方找。

使用者要的是：**同一顆位置**在 agent 忙碌時變成停止鍵 —— 一顆圓形藍色按鈕、裡面白色圓角方塊（參考截圖
`Screenshot_20261205_132455_999.png` 右下角那顆），按下去就終止目前的思考／工具執行。

## 決策

1. **一顆按鈕兩個態**，不並排兩顆。`rpc.streaming`（或 `rpc.running && 有 turn 在跑`）為真時，
   只顯示停止鍵；否則顯示送出鍵。理由：位置固定、手指肌肉記憶不會誤按，也不會吃掉輸入框寬度。
2. **停止鍵走 `abort` RPC**，不是 `rpc.stop()`（那是收掉整個 pi 進程）。`abort` 只中止當前一輪，
   會話、佇列、歷史都還在。
3. **`/stop` 從自接的斜線指令清單移除**：按鈕已經承擔這個職責，指令選單列出來只會多一個
   「跟按鈕做同一件事」的冗項。`compact`／`new`／`name` 保留。
   - 已在輸入框打完 `/stop` 的舊習慣仍會走 `rpc.send()` 丟給 pi → pi 的 `prompt` 不認得，會當一般訊息回覆；
     **不要**為此在 `send()` 留分支，寧可讓它自然失效（少一條隱性行為）。
4. **進行中不要把送出藏起來**：`rpc.svelte.ts` 的 `send()` 已經是
   `prompt` + `streamingBehavior: "followUp"`（忙碌時會排隊，不會撞車），所以有草稿就照樣能送。
   按鈕因此分兩態：
   - `busy && !draft.trim()` → 停止鍵
   - 其餘（含忙碌時打了字）→ 送出鍵
   這樣比「忙碌就一律換成停止鍵」好，不然想插話得先把停止按掉。

## 規格（下一個視窗照這個做）

檔案：`src/lib/components/app/Composer.svelte`

- 新增 `const busy = $derived(rpc.streaming)`（`src/lib/rpc.svelte.ts:15` 的 `streaming` 旗標已有：
  `prompt` 送出時設真（`rpc.svelte.ts:356`）、`abort` 後由事件收假（`rpc.svelte.ts:429`）。
- 右下角按鈕（`busy && !draft.trim()` 時換成圓形停止鍵）：

  ```svelte
  {#if busy && !draft.trim()}
    <button
      type="button"
      class="grid size-8 place-items-center rounded-full bg-primary text-primary-foreground transition-colors hover:bg-primary/90"
      title="停止（中止這一輪）"
      aria-label="停止"
      onclick={() => void rpc.stopRun()}
    >
      <span class="size-3 rounded-[2px] bg-primary-foreground"></span>
    </button>
  {:else}
    <Button size="sm" disabled={!rpc.running || !draft.trim()} onclick={() => void send()}>
      <Send class="size-3.5" />
      送出
    </Button>
  {/if}
  ```

  圓形要 `rounded-full`、`size-8`（32px，跟截圖比例接近），裡面那塊白方塊是 `size-3` + `rounded-[2px]`，
  這樣才是「停止」而不是「暫停」。顏色吃主題 `bg-primary`，不要寫死藍色，換主題才不會髒。
- `rpc.stopRun()` 已在 `src/lib/rpc.svelte.ts`（送 `abort`、失敗寫 `this.error`），直接沿用。
- 從 `clientCommands` 移除 `{ name: "stop", … }`，`send()` 裡對應的 `else if (name === "stop")` 分支一起刪。
- Enter 鍵行為不變（`onKeydown` 目前把 Enter 綁 `send()`），忙碌時 Enter 就是排 follow-up。

## 驗收

1. 送一則會跑很久的訊息 → 按鈕變圓形停止鍵，按下去串流停住、`rpc.streaming` 回 false、會話仍可續聊。
2. 停止後按鈕變回送出鍵，且草稿內容沒被清掉。
3. `/` 選單裡沒有 `stop`，其餘三條仍在。
4. `npm run check` 與 `cargo clippy --all-targets -- -D warnings` 維持綠燈。
