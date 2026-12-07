/**
 * 工作區外面的檔案：agent 這輪在 bash 裡讀過的依賴原始碼（`node_modules`、全域安裝的套件…）。
 *
 * 它們會出現在「最近的檔案」清單裡，也想點開看。能不能讀由 Rust 的
 * `ExternalAllowlist` 決定：只有**登記過**的路徑 `read_external_file` 才放行。
 *
 * 登記的來源刻意只有一個 —— `operations.all`（pi 的工具呼叫紀錄）。所以能看的就是
 * 「這次會話真的碰過的檔」，不是整顆硬碟。這層是防手滑，不是沙箱：webview 裡的程式碼
 * 本來就能直接呼叫 IPC。
 */
import { invoke } from "@tauri-apps/api/core";
import { operations } from "$lib/operations.svelte.js";
import { externalAbsolute, normalizePath, toWindowsPath, workspaceRoot } from "$lib/workspacePath.js";

/** 比對用的鍵：一律 `/` 分隔＋小寫（Windows 不分大小寫；`/c/x` 與 `C:\x` 要對得上） */
function keyOf(path: string): string {
  return normalizePath(toWindowsPath(path)).toLowerCase();
}

class ExternalsStore {
  /** 正規化路徑 → Rust 回報的實際絕對路徑（`\` 分隔）。沒有這個鍵＝沒登記到 */
  resolved = $state<Record<string, string>>({});
  /** 已經送出去登記的路徑（刻意不放進 `$state`：effect 讀它就會自己咬自己） */
  #asked = new Set<string>();

  /** 這個路徑解析出來的實際絕對路徑（null＝不在登記表裡，右鍵動作要給提示） */
  resolve(path: string): string | null {
    return this.resolved[keyOf(path)] ?? null;
  }

  /** 操作紀錄裡碰過這個檔嗎 —— 外部檔案能不能開，就看這一關 */
  touched(path: string): boolean {
    const key = keyOf(path);
    return operations.all.some((op) => keyOf(op.path) === key);
  }

  /**
   * 跟 Rust 登記「本輪碰過的外部路徑」，順便把實際絕對路徑收回來
   * （`C:\Users\…` 這種，右鍵的「複製完整路徑」「在檔案總管中顯示」要用）。
   *
   * 沒在操作紀錄裡的一律丟掉，呼叫端不用自己先篩。
   */
  async sync(paths: string[]): Promise<void> {
    const workspace = workspaceRoot();
    if (!workspace) return;
    const wanted = paths.filter((path) => {
      const key = keyOf(path);
      return externalAbsolute(path) !== null && !this.#asked.has(key) && this.touched(path);
    });
    if (wanted.length === 0) return;
    for (const path of wanted) this.#asked.add(keyOf(path));
    try {
      const resolved = await invoke<(string | null)[]>("register_external_paths", {
        workspace,
        paths: wanted,
      });
      const next: Record<string, string> = { ...this.resolved };
      wanted.forEach((path, index) => {
        const hit = resolved[index] ?? "";
        if (!hit) return;
        // 原始寫法（`/c/Users/…`）跟正規化後的絕對路徑都要查得到
        next[keyOf(path)] = hit;
        next[keyOf(hit)] = hit;
      });
      this.resolved = next;
    } catch {
      // 後端太舊或工作區沒綁：當成不能開，右鍵那兩個動作會自己給提示
      for (const path of wanted) this.#asked.delete(keyOf(path));
    }
  }
}

export const externals = new ExternalsStore();
