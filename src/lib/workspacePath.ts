/**
 * 工作區路徑小工具：把 agent 給的（可能絕對、可能帶 `\`）路徑
 * 統一成「opener／檔案總管吃得住」的絕對路徑，並且擋掉跑出工作區的情況。
 *
 * 用途是「檔案列右鍵選單」那幾個動作（在檔案總管顯示、預設程式開啟、複製路徑）；
 * 讀檔本身還是由 Rust 的 `read_workspace_file` 再驗一次，這裡只是先擋一層，
 * 不要按一下右鍵就叫系統去開 `C:\Windows\System32`。
 */
import { rpc } from "$lib/rpc.svelte.js";
import { settings } from "$lib/settings.svelte.js";

/** 這一輪的根：pi 子進程的 cwd（沒起來就退回設定的工作區） */
export function workspaceRoot(): string | null {
  return rpc.cwd ?? settings.workspace ?? null;
}

/** `\` → `/`，去掉結尾斜線（Windows 路徑長度、大小寫都比對得下去） */
export function normalizePath(path: string): string {
  return path.trim().replace(/\\/g, "/").replace(/\/+$/, "");
}

/** 已經是絕對路徑了嗎（`C:/…`、`//server/share`、`/home/…`） */
export function isAbsolute(path: string): boolean {
  return /^[a-zA-Z]:\//.test(path) || path.startsWith("//") || path.startsWith("/");
}

/** 絕對路徑（不在工作區或沒有根就回 null，呼叫端自己給提示） */
export function absoluteInWorkspace(path: string): string | null {
  const root = workspaceRoot();
  if (!root) return null;
  const base = normalizePath(root);
  const target = normalizePath(path);
  const absolute = isAbsolute(target) ? target : `${base}/${target}`;
  const lowerBase = base.toLowerCase();
  const lowerAbsolute = absolute.toLowerCase();
  if (lowerAbsolute === lowerBase) return base;
  if (!lowerAbsolute.startsWith(`${lowerBase}/`)) return null;
  return absolute;
}

/** 相對工作區的路徑（本來就是相對的就原樣還原；絕對路徑去頭） */
export function relativeInWorkspace(path: string): string {
  const root = workspaceRoot();
  const target = normalizePath(path);
  if (!root) return target;
  const base = normalizePath(root);
  const lowerBase = base.toLowerCase();
  const lowerTarget = target.toLowerCase();
  if (lowerTarget === lowerBase) return "";
  if (lowerTarget.startsWith(`${lowerBase}/`)) return target.slice(base.length + 1);
  return target;
}

/** 這台是不是 Mac（右鍵選單的文案要用「Finder」） */
export function isMac(): boolean {
  return /mac/i.test(navigator.userAgent) || /mac/i.test(navigator.platform ?? "");
}

/** 這台是不是 Windows（交給系統 API 前要原生分隔符） */
export function isWindows(): boolean {
  return /windows/i.test(navigator.userAgent);
}

/**
 * 交給系統（`openPath`／`revealItemInDir`）或插進對話框用的路徑。
 *
 * 比對一律用 `/`（見 `absoluteInWorkspace`），但 Windows 的 Explorer 對
 * `D:/a/b.tsx` 這種正斜線路徑會挑食（`/select,` 尤其），所以要換回 `\` 再送。
 */
export function nativePath(path: string): string {
  const normalized = normalizePath(path);
  return isWindows() ? normalized.replace(/\//g, "\\") : normalized;
}

/**
 * 把 Rust 丟回來的檔案錯誤翻成人話。
 *
 * `os error 2` 幾乎都是「本輪把檔刪掉了」而不是程式壞了，照原文貼在畫面上
 * 看起來像當機（使用者已回報過一次）。
 */
export function friendlyFileError(message: string): string {
  if (/os error 2\b|找不到指定的檔案|No such file or directory/i.test(message)) {
    return "這個檔已經不在了（本輪被刪掉或改名）";
  }
  if (/os error 3\b|os error 5\b|存取被拒|Access is denied/i.test(message)) {
    return "沒有權限讀這個檔";
  }
  return message;
}
