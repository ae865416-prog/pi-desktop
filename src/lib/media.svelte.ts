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
/** 可以抓第一格當縮圖的影片 */
const VIDEO_EXT = /\.(mp4|webm|mov|m4v)$/i;
/** 畫成「檔案卡」的文件與壓縮檔（程式碼／設定檔不列：一條 `@src/app.ts` 不該變成一張卡） */
const FILE_EXT = /\.(pdf|docx?|xlsx?|pptx?|odt|ods|odp|rtf|csv|zip|7z|rar|tar|gz)$/i;

/** 訊息裡會畫成卡片的副檔名（三種寫法共用同一條） */
const MEDIA_ALT = "png|jpe?g|webp|gif|bmp|avif|ico|mp4|webm|mov|m4v|pdf|docx?|xlsx?|pptx?|odt|ods|odp|rtf|csv|zip|7z|rar|tar|gz";

/** 訊息裡的 `@路徑`：只在 `@` 後面認到第一個可預覽副檔名為止，不吃後面的字 */
const AT_MEDIA = new RegExp(`@([^\\n@]*?\\.(?:${MEDIA_ALT}))`, "gi");
/** 整行只有一條絕對路徑（使用者自己打的路徑，沒有 `@`） */
const BARE_MEDIA = new RegExp(`^\\s*((?:[A-Za-z]:[\\\\/]|\\/\\/|\\/)[^\\n]*?\\.(?:${MEDIA_ALT}))\\s*$`, "i");
/** 句子中間、code fence 裡、反引號裡的絕對路徑（agent 貼的路徑大多是這種） */
const ABS_MEDIA = new RegExp(`(?:[A-Za-z]:[\\\\/]|\\/\\/)[^\\n\`"'<>|]*?\\.(?:${MEDIA_ALT})`, "gi");
/** 反引號包起來的單一路徑 token（可能是工作區相對路徑，例如 `tmp/shot.png`） */
const BACKTICK_MEDIA = new RegExp("`([^`\\n]+?\\.(?:" + MEDIA_ALT + "))`", "gi");

/** 這條路徑看起來是圖片嗎 */
export function isImagePath(path: string): boolean {
  return IMAGE_EXT.test(path.trim());
}

/** 這條路徑看起來是影片嗎（能抓第一格當縮圖） */
export function isVideoPath(path: string): boolean {
  return VIDEO_EXT.test(path.trim());
}

/** 圖片或影片——這兩種在對話裡畫成縮圖，其他檔案畫成檔案卡 */
export function isPreviewablePath(path: string): boolean {
  return isImagePath(path) || isVideoPath(path);
}

/** 文件／壓縮檔：畫成「圖示＋檔名」的檔案卡 */
export function isFileCardPath(path: string): boolean {
  return FILE_EXT.test(path.trim());
}

/** 三種裡任一種（= 這條路徑在對話裡不該只當純文字） */
export function isRenderablePath(path: string): boolean {
  return isPreviewablePath(path) || isFileCardPath(path);
}

/** 檔名（給縮圖卡片底下那行用；認不得就回整個路徑尾巴） */
export function imageName(path: string): string {
  const normalized = normalizePath(toWindowsPath(path));
  const tail = normalized.slice(normalized.lastIndexOf("/") + 1);
  return tail || normalized;
}

/**
 * 從一段訊息文字裡撈出「會畫成卡片」的路徑（圖、影片、文件）。
 *
 * 刻意保守：只認 `composer.attach` 產生的 `@路徑` 與「整行就是一條絕對路徑」，
 * 不用寬鬆 regex 掃全文——訊息裡常常有一堆程式碼與 diff，亂認會把整段文字當成檔名。
 */
export function mediaPathsInText(text: string): string[] {
  const found = new Set<string>();
  for (const match of text.matchAll(AT_MEDIA)) {
    const path = match[1]?.trim();
    if (path) found.add(nativePath(path));
  }
  for (const line of text.split(/\r?\n/)) {
    const match = BARE_MEDIA.exec(line);
    if (match) found.add(nativePath(match[1]));
  }
  return [...found];
}

/** 工作區相對路徑 → 絕對路徑（沒綁工作區就回空字串，那種路徑認不得） */
function againstWorkspace(path: string): string {
  const root = workspaceRoot();
  if (!root) return "";
  return nativePath(`${normalizePath(root)}/${normalizePath(toWindowsPath(path))}`);
}

/**
 * 從 **agent** 的訊息裡撈圖片路徑（風要的：奈奈拍完截圖貼路徑也要能看圖）。
 *
 * agent 寫法比使用者鬆很多：「`tmp/nana-screenshot.png`」反引號包相對路徑、
 * code fence 裡單獨一行、句子中間直接掛絕對路徑。所以這裡多認三種，但**不在這裡過濾
 * 真假**——`MessageList` 會先用 `media.confirmed()` 篩一遍，只有真的存在才畫縮圖，
 * 免得把文章裡混到的字串當成圖片。
 */
export function mediaPathsInAgentText(text: string): string[] {
  const found = new Set<string>();
  for (const match of text.matchAll(ABS_MEDIA)) found.add(nativePath(match[0]));
  for (const match of text.matchAll(BACKTICK_MEDIA)) {
    const raw = match[1].trim();
    // 絕對路徑上面那一圈已經抓到了，這裡只補工作區相對路徑
    if (/^[A-Za-z]:[\\/]|^\/\//.test(raw)) continue;
    const absolute = againstWorkspace(raw);
    if (absolute) found.add(absolute);
  }
  return [...found];
}

/**
 * 把「已經畫成縮圖」的路徑從氣泡文字裡拿掉（避免縮圖與長路徑兩份重複）。
 *
 * 連 `@`、反引號、只剩空白的行一起收掉；收完沒字就回空字串，呼叫端據此不印文字框。
 */
export function stripMediaPaths(text: string, paths: string[]): string {
  let out = text;
  for (const path of paths) {
    const absolute = nativePath(path).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    out = out.replace(new RegExp("@?`?" + absolute + "`?", "gi"), "");
  }
  return out
    .split(/\r?\n/)
    .map((line) => line.replace(/[ \t]+$/g, ""))
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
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

  /** 問過而且確定存在（agent 訊息裡的候選路徑要先確認才畫，免得把文章誤認成圖片） */
  confirmed(path: string): boolean {
    return this.exists[keyOf(path)] === true;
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

  /** 用系統預設應用程式開啟（Rust 端驗白名單，外部圖要先被 `ensure` 登記過） */
  async openDefault(path: string): Promise<void> {
    const workspace = workspaceRoot();
    if (!workspace) {
      toasts.show("還沒綁工作區，開了也沒東西可看", "error");
      return;
    }
    const target = nativePath(path);
    await this.ensure([target]);
    try {
      await invoke("open_with_default_app", { workspace, path: target });
    } catch (reason) {
      toasts.show(reason instanceof Error ? reason.message : String(reason), "error");
    }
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
