/**
 * 視窗邏輯寬度（CSS px）的觀測站：響應式斷點一律看這裡，不要各自去掛 resize。
 *
 * 為什麼要管：4K 150% 縮放時 WebView 的邏輯寬度是 2560px，1080p 筆電只有
 * 1280–1920px，半螢幕分割更只剩 700 多。三欄硬塞在一起會把中間對話區壓死，
 * 所以跨越斷點時**自動收起**那一欄，但使用者的選擇不會被永久改寫（寬回來就還原）：
 *
 * - `< 1180px`：收起右欄（檢視器）
 * - `< 820px`：收起左欄（工作區／會話）
 * - `< 480px`：進入精簡模式，次要圖示與文字標籤收起來
 *
 * 斷點只在「跨過去的那一刻」動作，同一邊要再看一次才不會把使用者手動打開的欄位
 * 一直關回去（他硬要開就讓他開，頂多中間變窄）。
 */

import { settings } from "$lib/settings.svelte.js";

/** 右欄（檢視器）在這個寬度以下自動收起 */
export const RIGHT_COLLAPSE_BELOW = 1180;
/** 左欄（工作區／會話）在這個寬度以下自動收起 */
export const LEFT_COLLAPSE_BELOW = 820;
/** 精簡模式：次要圖示／文字標籤全部收起 */
export const COMPACT_BELOW = 480;
/** 窄視窗：側欄改抽屜、對話區內距縮小 */
export const NARROW_BELOW = 600;

class ViewportStore {
  /** 目前視窗的邏輯寬度（WebView 已套用系統縮放，直接就是 CSS px） */
  width = $state(globalThis.innerWidth ?? 1280);
  /** 是我們自己收起來的嗎（= 寬回來時要還給使用者）。不進 UI，純內部記帳 */
  #hidRight = false;
  #hidLeft = false;

  get compact(): boolean {
    return this.width < COMPACT_BELOW;
  }

  /** 窄視窗（< 600px）：內距縮小、狀態列只留重點 */
  get narrow(): boolean {
    return this.width < NARROW_BELOW;
  }

  /** < 820px 時側欄一律不佔版面，改用抽屜覆蓋層叫出來 */
  get overlayPanes(): boolean {
    return this.width < LEFT_COLLAPSE_BELOW;
  }

  get canFitRightPane(): boolean {
    return this.width >= RIGHT_COLLAPSE_BELOW;
  }

  get canFitLeftPane(): boolean {
    return this.width >= LEFT_COLLAPSE_BELOW;
  }

  /** 掛上 resize 監聽（`App.svelte` 開場呼叫一次），回傳解除函式 */
  listen(): () => void {
    const apply = () => this.#apply(globalThis.innerWidth);
    apply();
    globalThis.addEventListener?.("resize", apply);
    return () => globalThis.removeEventListener?.("resize", apply);
  }

  #apply(next: number): void {
    const width = Math.max(1, Math.round(next || 0));
    this.width = width;

    if (width < RIGHT_COLLAPSE_BELOW) {
      // 只在「剛跨過來」的那一刻收一次；之後使用者自己開回來就不再強制關
      if (!this.#hidRight) {
        this.#hidRight = true;
        if (settings.rightPaneOpen) settings.toggleRightPane(false);
      }
    } else if (this.#hidRight) {
      this.#hidRight = false;
      settings.toggleRightPane(true);
    }

    if (width < LEFT_COLLAPSE_BELOW) {
      if (!this.#hidLeft) {
        this.#hidLeft = true;
        if (settings.leftPaneOpen) settings.toggleLeftPane(false);
      }
    } else if (this.#hidLeft) {
      this.#hidLeft = false;
      settings.toggleLeftPane(true);
    }
  }
}

export const viewport = new ViewportStore();

/**
 * 使用者「明確要打開右欄」（點檔案／diff／預覽）：先把右欄打開，
 * 放不下三欄的寬度就順手把左欄讓出來，否則右欄一開中間就只剩一條。
 */
export function revealRightPane(): void {
  settings.toggleRightPane(true);
  if (!viewport.canFitRightPane) settings.toggleLeftPane(false);
}
