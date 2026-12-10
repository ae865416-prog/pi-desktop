/**
 * 完成提示音（第 5 期）。
 *
 * 為什麼自己合成而不放 mp3：一個兩音的「叮咚」用 Web Audio 就夠，不用多一個檔案、
 * 也不用處理 asset protocol。第一次播放前要 `resume()`（瀏覽器要求使用者手勢後
 * 才能發聲），失敗就默默吞掉 —— 沒聲音不該讓任何東西壞掉。
 */
import { settings } from "$lib/settings.svelte.js";

class SoundStore {
  #ctx: AudioContext | null = null;

  #context(): AudioContext | null {
    if (this.#ctx) return this.#ctx;
    const Ctor =
      globalThis.AudioContext ??
      (globalThis as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Ctor) return null;
    try {
      this.#ctx = new Ctor();
    } catch {
      this.#ctx = null;
    }
    return this.#ctx;
  }

  /** 除錯用：AudioContext 的狀態（CDP 驗收看有沒有真的建起來） */
  get audioState(): string | null {
    return this.#ctx?.state ?? null;
  }

  /** 一輪跑完的「叮咚」：880Hz → 1320Hz，各 90ms，音量 0.05（不會蓋掉人聲） */
  async playDone(): Promise<void> {
    if (!settings.soundEnabled) return;
    const ctx = this.#context();
    if (!ctx) return;
    try {
      if (ctx.state === "suspended") await ctx.resume();
      if (ctx.state !== "running") return;
    } catch {
      return;
    }
    const start = ctx.currentTime;
    for (const [index, frequency] of [880, 1320].entries()) {
      const at = start + index * 0.09;
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "triangle";
      osc.frequency.setValueAtTime(frequency, at);
      // 頭尾都留一點斜坡，直接開關會「啪」一聲
      gain.gain.setValueAtTime(0.0001, at);
      gain.gain.exponentialRampToValueAtTime(0.05, at + 0.012);
      gain.gain.exponentialRampToValueAtTime(0.0001, at + 0.088);
      osc.connect(gain).connect(ctx.destination);
      osc.start(at);
      osc.stop(at + 0.09);
    }
  }

  /** 設定頁／標題列按一下試聽（也是「解鎖音訊」的手勢） */
  async preview(): Promise<void> {
    const enabled = settings.soundEnabled;
    if (!enabled) settings.toggleSound(true);
    await this.playDone();
    if (!enabled) settings.toggleSound(false);
  }
}

export const sound = new SoundStore();
