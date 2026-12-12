/**
 * 分頁排序的**純邏輯**（不碰 Svelte rune、不碰 DOM）。
 *
 * 為什麼要拆出來：這幾條規則只有 CDP 合成手勢驗過，沒有回歸測試，
 * 而它們又很容易在調手感時悄悄改壞（門檻方向、排除自己、空殼留原位）。
 * `SessionTabs.svelte` 與 `sessions.svelte.ts` 都改成呼叫這裡，
 * 再由 `src/lib/__tests__/tabOrder.test.ts` 直接測。
 */

/** 只需要 `left` 與 `width`（`DOMRect` 結構上就符合） */
export interface TabRect {
  left: number;
  width: number;
}

/** 排序門檻：往右跨過鄰居 25%、往左退進鄰居 75%（對稱的 25%） */
export const SORT_CROSS_RIGHT = 0.25;
export const SORT_CROSS_LEFT = 0.75;

/**
 * 游標落在第幾個插入點（0＝最前面，`rects.length`＝最後面）。
 * 跟 Chrome 一樣：跨過那顆的 50% 中線就算插到它前面。
 */
export function insertionIndex(rects: readonly TabRect[], clientX: number): number {
  for (let index = 0; index < rects.length; index += 1) {
    const rect = rects[index];
    if (clientX < rect.left + rect.width / 2) return index;
  }
  return rects.length;
}

/**
 * 拖曳排序的目標位置。
 *
 * `rects` **必須已經排除被拖的那一顆**（它的 rect 被 `translateX` 帶到游標下，
 * 拿它一起比門檻等於自己跟自己比，永遠不會觸發）。
 * `from` 是它在「可見分頁」裡的位置，回傳值同樣是「可見分頁」的索引。
 *
 * 回傳 `null` ＝ 游標還沒跨過任何門檻，不用重排。
 */
export function sortTargetIndex(
  rects: readonly TabRect[],
  from: number,
  clientX: number,
  crossRight: number = SORT_CROSS_RIGHT,
  crossLeft: number = SORT_CROSS_LEFT,
): number | null {
  let target = from;
  // 往右：從自己右邊第一顆開始掃，跨過 25% 就插到它後面，遇到沒跨過的就停
  for (let index = from; index < rects.length; index += 1) {
    const rect = rects[index];
    if (clientX > rect.left + rect.width * crossRight) target = index + 1;
    else break;
  }
  // 往左：從自己左邊第一顆開始掃，退進 75%（＝右側 25%）才插到它前面
  for (let index = from - 1; index >= 0; index -= 1) {
    const rect = rects[index];
    if (clientX < rect.left + rect.width * crossLeft) target = index;
    else break;
  }
  if (target === from || target < 0 || target > rects.length) return null;
  return target;
}

/**
 * `order` 重排：只搬「真的有分頁」的那幾個槽位，空殼留在原位。
 *
 * `order` 是完整清單（含沒開的、外移中的），`opened` 是它在畫面上看得到的順序。
 */
export function reorderOpened(
  order: readonly string[],
  isOpened: (key: string) => boolean,
  from: number,
  to: number,
  visible: readonly string[],
): string[] {
  const keys = [...visible];
  if (from === to || from < 0 || to < 0 || from >= keys.length || to >= keys.length) {
    return [...order];
  }
  const [moved] = keys.splice(from, 1);
  keys.splice(to, 0, moved);
  let index = 0;
  return order.map((key) => {
    if (!isOpened(key)) return key;
    const next = keys[index] ?? key;
    index += 1;
    return next;
  });
}

/**
 * 把 `key` 插到「可見分頁」的第 `slot` 個位置（0＝最前面）。
 *
 * 這顆可能還在 `detachedIds` 裡（剛廣播回來、排序還沒重算），所以先排除它自己，
 * 不然索引會差一格。回傳新的完整 `order`。
 */
export function insertVisibleAt(
  order: readonly string[],
  others: readonly string[],
  key: string,
  slot: number,
): string[] {
  if (!order.includes(key)) return [...order];
  const clamped = Math.max(0, Math.min(slot, others.length));
  const anchor = others[clamped];
  const rest = order.filter((candidate) => candidate !== key);
  const at = anchor ? rest.indexOf(anchor) : rest.length;
  rest.splice(at < 0 ? rest.length : at, 0, key);
  return rest;
}

/** 分頁標題只留前面幾個字（完整文字放 title 提示） */
export function clip(text: string, max = 12): string {
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > max ? `${flat.slice(0, max)}…` : flat;
}

export interface TabLabelInput {
  key: string;
  /** 會話自己取的名字（pi 跑完一輪才會有） */
  /**
   * 會話自己取的名字（pi 跑完一輪才會有）。
   *
   * **故意設成必填**：`RpcStore` 的欄位叫 `sessionTitle`，以前把 store 直接丟進來時
   * 因為這格是 optional，TypeScript 静静放行、執行期永遠讀到 undefined，
   * 症狀就是分頁只剩「工作區名 + #2 #3」。必填才擋得住這個誤用。
   */
  title: string | null | undefined;
  /** 工作區路徑：還沒取名的分頁用資料夾名 */
  workspace?: string | null;
}

/**
 * 分頁標題：會話名 → 工作區資料夾名 → 「新會話」；撞名才補 `#2`／`#3`。
 *
 * 編號是「第幾個撞名」而不是「總數」：`a a b a` → `a a #2 b a #3`。
 */
export function tabLabels(tabs: readonly TabLabelInput[]): Map<string, string> {
  const base = new Map<string, string>();
  for (const tab of tabs) {
    const title = tab.title?.trim();
    const folder = tab.workspace?.split(/[\\/]/).filter(Boolean).pop();
    base.set(tab.key, clip(title ? title : (folder ?? "新會話")));
  }
  const seen = new Map<string, number>();
  const out = new Map<string, string>();
  for (const tab of tabs) {
    const name = base.get(tab.key) ?? "新會話";
    const count = (seen.get(name) ?? 0) + 1;
    seen.set(name, count);
    out.set(tab.key, count > 1 ? `${name} #${count}` : name);
  }
  return out;
}
