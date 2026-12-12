import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

/** 合併 Tailwind class：後面的衝突項會覆蓋前面的。 */
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}

/** 相對時間（`5 小時前`）；時間未知回破折號，不要編一個假時間 */
export function formatRelative(ms: number | null | undefined, now = Date.now()): string {
  if (!ms || !Number.isFinite(ms)) return "—";
  const diff = Math.max(0, now - ms);
  const seconds = Math.floor(diff / 1000);
  if (seconds < 5) return "剛剛";
  if (seconds < 60) return `${seconds} 秒前`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} 分鐘前`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} 小時前`;
  const days = Math.floor(hours / 24);
  if (days < 30) return `${days} 天前`;
  const months = Math.floor(days / 30);
  if (months < 12) return `${months} 個月前`;
  return `${Math.floor(months / 12)} 年前`;
}

/** 位元組數轉人看得的單位（本輪文件的大小欄用） */
export function formatBytes(bytes: number | null | undefined): string {
  if (!bytes || !Number.isFinite(bytes) || bytes <= 0) return "—";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

/** commit 時間（`2026-12-06T12:34:56+08:00`）轉本地 `12-06 12:34` */
export function formatStamp(iso: string | null | undefined): string {
  if (!iso) return "—";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/** 工作區路徑收乾淨：連續分隔符收成一個、統一成反斜線、去掉結尾分隔符。
 *
 * 為什麼要收：Windows 吃 `D:\\a\\b`，但 pi 自己建 session 資料夾（`~/.pi/agent/sessions/<key>`）時
 * 用的是行程 cwd 那串 `D:\a\b`。同一顆資料夾的兩種寫法算出來的 key 不同，`list_sessions`
 * 就會找不到資料夾、畫面一直顯示「這個路徑還沒有 pi 會話」——而且按重新整理也救不回來。
 *
 * 這裡**不做** canonicalize（webview 拿不到），只做字串層的正規化；UNC（`\\server\share`）的開頭保留。
 */
export function cleanWorkspacePath(input: string): string {
  const trimmed = input.trim().replace(/^["'`]+|["'`]+$/g, "");
  if (!trimmed) return "";
  const looksWindows =
    /^[a-zA-Z]:[\\/]/.test(trimmed) || /^[\\/]{2}/.test(trimmed) || trimmed.includes("\\");
  const sep = looksWindows ? "\\" : "/";
  const unc = /^[\\/]{2}/.test(trimmed);
  const body = (unc ? trimmed.slice(2) : trimmed).replace(/[\\/]+/g, sep);
  const collapsed = body.replace(/[\\/]+$/, "");
  const joined = `${unc ? sep + sep : ""}${collapsed}`;
  // `C:` 這種只有磁碟機的（Windows 會當成「目前目錄」），補回根斜線
  return looksWindows && /^[a-zA-Z]:$/.test(joined) ? `${joined}\\` : joined;
}

/**
 * 兩個路徑是不是同一份檔（Windows 不分大小寫、`/` 與 `\` 也混用）。
 *
 * 為什麼要有：會話清單是 Rust 拼出來的（`dir.join(name)`），而 `sessionFile` 來自 pi 的
 * RPC 回報，兩邊磁碟機代號大小寫或斜線常常不一樣。以前用 `===` 比就很吃虧 ——
 * 比對失敗的症狀是「左欄有真標題、分頁卻只顯示工作區名 + #2 #3」。
 */
export function samePath(a: string | null | undefined, b: string | null | undefined): boolean {
  if (!a || !b) return false;
  const norm = (value: string) => value.trim().replace(/\//g, "\\").replace(/\\+/g, "\\").toLowerCase();
  return norm(a) === norm(b);
}

// shadcn-svelte 元件會用到這幾個型別工具（從 props 裡拆 child / children）
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type WithoutChild<T> = T extends { child?: any } ? Omit<T, "child"> : T;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type WithoutChildren<T> = T extends { children?: any } ? Omit<T, "children"> : T;
export type WithoutChildrenOrChild<T> = WithoutChildren<WithoutChild<T>>;
export type WithElementRef<T, U extends HTMLElement = HTMLElement> = T & { ref?: U | null };
