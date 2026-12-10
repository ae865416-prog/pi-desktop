/**
 * 輸入框草稿的共用位置。
 *
 * 為什麼要搬出元件：空白會話的「快捷建議卡片」（`MessageList.svelte`）按下去要把
 * 文字塞進 Composer，但那顆 textarea 的草稿原本是元件私有的 `$state`，外面碰不到。
 * 放這裡兩邊都能綁同一個值，又不用繞事件巴士。
 */

import { activeSession, proxyFor } from "$lib/active.js";

/**
 * 一顆會話一個實例（`rpc` 的 runtime 自己 new 一顆）。
 * 對外仍然匯出 `composer` facade 給元件用，內部一律走 active 那一顆。
 */
export class ComposerStore {
  /** 目前草稿（textarea `bind:value` 直接綁這個） */
  draft = $state("");
  /** 外部每填一次就 +1：Composer 拿它觸發 textarea 聚焦 */
  fillTick = $state(0);
  /**
   * 待發送的圖片（輸入框上方的縮圖列）。
   *
   * 路徑本身已經以 `@路徑` 插進 `draft` 了（pi 的 prompt 只吃字串），這裡純粹是給
   * 「可移除的縮圖預覽列」用的；`removeImage()` 兩邊一起清，才不會留一條沒被移除的 `@路徑`。
   */
  images = $state<string[]>([]);

  /** 從外面填字（會把游標帶到輸入框） */
  fill(text: string): void {
    this.draft = text;
    this.fillTick += 1;
  }

  /**
   * 把檔案以 `@絕對路徑` 接到草稿尾巴 —— 「📎 附加」按鈕與檔案列右鍵共用這一條，
   * 兩邊的路徑格式、空行處理、聚焦行為才會完全一致。
   */
  attach(paths: string[]): void {
    const list = paths.map((path) => path.trim()).filter((path) => path.length > 0);
    if (!list.length) return;
    const block = list.map((path) => `@${path}`).join("\n");
    this.draft = this.draft.trimEnd() ? `${this.draft.trimEnd()}\n${block}` : block;
    this.fillTick += 1;
  }

  /** 圖片加進縮圖列（拖曳與 `Ctrl+V` 共用；同一張重複加只留一張） */
  addImages(paths: string[]): void {
    const seen = new Set(this.images.map((path) => path.trim().toLowerCase()));
    const next = [...this.images];
    for (const raw of paths) {
      const path = raw.trim();
      if (!path) continue;
      const key = path.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      next.push(path);
    }
    this.images = next;
  }

  /** 從縮圖列移除一張（順便把草稿裡那一行 `@路徑` 拿掉，不然檔案還是會被送出） */
  removeImage(path: string): void {
    const key = path.trim().toLowerCase();
    this.images = this.images.filter((item) => item.trim().toLowerCase() !== key);
    const kept = this.draft
      .split("\n")
      .filter((line) => line.trim().toLowerCase() !== `@${key}`);
    this.draft = kept.join("\n");
  }

  clear(): void {
    this.draft = "";
    this.images = [];
  }
}

/** 目前 active 會話的輸入框草稿（第二期：草稿跟會話走，切分頁不會互相蓋）。 */
export const composer: ComposerStore = proxyFor<ComposerStore>(
  {},
  () => activeSession()?.composer ?? null,
);
