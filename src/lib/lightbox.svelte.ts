/**
 * 大圖燈箱（Lightbox）的唯一入口。
 *
 * 為什麼要一個 store：縮圖出現在兩個地方（輸入框上方的預覽列、歷史訊息氣泡），
 * 燈箱本身只掛一顆在 `CenterPane`。共用一個 `$state` 就不用兩邊各長一份 dialog，
 * 也不會出現兩層遮罩疊在一起。
 */

class LightboxStore {
  /** 目前檢視的圖片絕對路徑（null ＝ 沒開） */
  path = $state<string | null>(null);

  open(path: string): void {
    this.path = path;
  }

  close(): void {
    this.path = null;
  }
}

export const lightbox = new LightboxStore();
