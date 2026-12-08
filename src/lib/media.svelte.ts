/**
 * 對話區的圖片支援：路徑辨識、`asset://` 來源、存在性快取。
 *
 * 為什麼要存在性快取：歷史訊息裡的圖片路徑可能是好幾輪以前的，檔案早被刪了。
 * 直接 `<img src>` 只會噴一個破圖圖示（WebView 的預設佔位很醜），所以先問 Rust
 * 「這批路徑還在不在」，`false` 的畫成優雅的「圖片已不存在」。
 *
 * 存在性順手走 `register_external_paths`：那支本來就會 canonicalize ＋回報實際路徑，
 * 外部圖片（例如 session 在別的磁碟）也順便登記進 allowlist，之後燈箱的
 * 「在檔案總管中顯示」才過得了 Rust 那道檢查。
 */
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { toasts } from "$lib/toast.svelte.js";
import { nativePath, normalizePath, toWindowsPath, workspaceRoot } from "$lib/workspacePath.js";

/** 支援縮圖的副檔名（`.svg` 排除：`asset://` 會當成圖片但 `<img>` 對它的縮放很怪） */
const IMAGE_EXT = /\.(png|jpe?g|webp|gif|bmp|avif|ico)$/i;

/** 訊息裡的 `@路徑`：只在 `@` 後面認到第一個圖片副檔名為止，不吃後面的字 */
const AT_IMAGE = /@([^\n@]*?\.(?:png|jpe?g|webp|gif|bmp|avif|ico))/gi;
/** 整行只有一條絕對路徑（使用者自己打的路徑，沒有 `@`） */
const BARE_IMAGE = /^\s*((?:[A-Za-z]:[\\/]|\/\/|\/)[^\n]*?\.(?:png|jpe?g|webp|gif|bmp|avif|ico))\s*$/i;

/** 這條路徑看起來是圖片嗎 */
export function isImagePath(path: string): boolean {
  return IMAGE_EXT.test(path.trim());
}

/** 檔名（給縮圖卡片底下那行用；認不得就回整個路徑尾巴） */
export function imageName(path: string): string {
  const normalized = normalizePath(toWindowsPath(path));
  const tail = normalized.slice(normalized.lastIndexOf("/") + 1);
  return tail || normalized;
}

/**
 * 從一段訊息文字裡撈出圖片路徑。
 *
 * 刻意保守：只認 `composer.attach` 產生的 `@路徑` 與「整行就是一條絕對路徑」，
 * 不用寬鬆 regex 掃全文——訊息裡常常有一堆程式碼與 diff，亂認會把整段文字當成檔名。
 */
export function imagePathsInText(text: string): string[] {
  const found = new Set<string>();
  for (const match of text.matchAll(AT_IMAGE)) {
    const path = match[1]?.trim();
    if (path) found.add(nativePath(path));
  }
  for (const line of text.split(/\r?\n/)) {
    const match = BARE_IMAGE.exec(line);
    if (match) found.add(nativePath(match[1]));
  }
  return [...found];
}

/** 比對用的鍵：`/` 分隔＋小寫（Windows 不分大小寫） */
function keyOf(path: string): string {
  return normalizePath(toWindowsPath(path)).toLowerCase();
}

class MediaStore {
  /** 正規化路徑 → 還在不在（undefined ＝ 還沒問過，先當存在） */
  exists = $state<Record<string, boolean>>({});
  /** 問過的路徑（不放進 `$state`：effect 讀它會自己咬自己） */
  #asked = new Set<string>();

  /**
   * 給 `<img src>` 用的來源。
   *
   * 走 `asset://`（`tauri.conf.json` 的 `app.security.assetProtocol`）而不是
   * `file://`：WebView2 會擋 file 協定的跨目錄載入，`asset://localhost/<路徑>` 才過得了。
   */
  src(path: string): string {
    return convertFileSrc(nativePath(path), "asset");
  }

  /** false ＝ 問過而且不在了（畫佔位圖）；true／undefined ＝ 還能顯示 */
  missing(path: string): boolean {
    return this.exists[keyOf(path)] === false;
  }

  /** `<img>` 自己 onerror（例如檔案在但讀不到）也當成不在了，畫佔位圖比破圖好看 */
  markMissing(path: string): void {
    this.exists = { ...this.exists, [keyOf(path)]: false };
  }

  /** 一批路徑問後端「還在不在」（只問沒問過的；失敗就當存在，交給 `<img>` onerror） */
  async ensure(paths: string[]): Promise<void> {
    const wanted = paths
      .map((path) => nativePath(path))
      .filter((path) => path.length > 0 && !this.#asked.has(keyOf(path)));
    if (wanted.length === 0) return;
    for (const path of wanted) this.#asked.add(keyOf(path));
    try {
      const resolved = await invoke<(string | null)[]>("register_external_paths", {
        workspace: workspaceRoot() ?? "",
        paths: wanted,
      });
      const next = { ...this.exists };
      wanted.forEach((path, index) => {
        next[keyOf(path)] = Boolean(resolved[index]);
      });
      this.exists = next;
    } catch {
      // 後端太舊或工作區沒綁：當成存在，不要因為「問不到」就把好好的圖藏起來
      for (const path of wanted) this.#asked.delete(keyOf(path));
    }
  }

  /**
   * 剪貼簿貼圖落地（`<workspace>/tmp/paste-<timestamp>.png`），回傳實際絕對路徑。
   *
   * 為什麼要在 Rust 寫檔：`write_workspace_file` 只收文字，二進位過不去；
   * 也因為圖要能被 `asset://` 讀、被 pi 當 `@路徑` 讀，落到工作區的 `tmp/` 最直。
   */
  async savePasted(name: string, base64: string): Promise<string> {
    return invoke<string>("save_pasted_image", {
      workspace: workspaceRoot() ?? "",
      name,
      base64,
    });
  }

  /** 在檔案總管／Finder 顯示（Rust 端驗白名單，外部圖要先被 `ensure` 登記過） */
  async reveal(path: string): Promise<void> {
    const workspace = workspaceRoot();
    if (!workspace) {
      toasts.show("還沒綁工作區，開了也沒東西可看", "error");
      return;
    }
    const target = nativePath(path);
    await this.ensure([target]);
    try {
      await invoke("reveal_in_file_manager", { workspace, path: target });
    } catch (reason) {
      toasts.show(reason instanceof Error ? reason.message : String(reason), "error");
    }
  }

  /** 複製完整路徑：先試 async API，被 WebView2 擋就退回 execCommand */
  async copyPath(path: string): Promise<void> {
    const text = nativePath(path);
    try {
      await navigator.clipboard.writeText(text);
      toasts.show(`已複製路徑：${text}`);
      return;
    } catch {
      // 往下走退路
    }
    try {
      const area = document.createElement("textarea");
      area.value = text;
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      toasts.show(ok ? `已複製路徑：${text}` : "複製失敗，剪貼簿被擋住了", ok ? "info" : "error");
    } catch {
      toasts.show("複製失敗，剪貼簿被擋住了", "error");
    }
  }
}

export const media = new MediaStore();
