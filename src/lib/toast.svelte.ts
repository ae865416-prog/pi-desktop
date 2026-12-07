/**
 * Toast：右下角堆疊一行字，幾秒後自己收掉。
 *
 * 為什麼不用第三方套件：專案只有一個地方要「複製成功」這種即時回饋，
 * 裝 `svelte-sonner` 為了一個字串划不來 —— 這裡的實作就跟 `composer` 一樣是
 * 一個小 store ＋ 一顆 `Toaster.svelte` 掛在 `App.svelte` 底下。
 */

/** info＝一般提示（灰字），error＝失敗（紅字，停久一點） */
export type ToastKind = "info" | "error";

export type ToastItem = {
  id: number;
  text: string;
  kind: ToastKind;
};

class ToastStore {
  items = $state<ToastItem[]>([]);
  #next = 1;

  /** 彈一條（同一句話不重複疊，避免連點右鍵噴一整排） */
  show(text: string, kind: ToastKind = "info"): void {
    if (this.items.some((item) => item.text === text && item.kind === kind)) return;
    const id = this.#next++;
    this.items = [...this.items, { id, text, kind }];
    setTimeout(() => this.dismiss(id), kind === "error" ? 4000 : 2400);
  }

  dismiss(id: number): void {
    this.items = this.items.filter((item) => item.id !== id);
  }
}

export const toasts = new ToastStore();
