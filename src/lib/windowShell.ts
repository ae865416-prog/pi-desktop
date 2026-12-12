/**
 * 這個 webview 是哪一種殼。
 *
 * 獨立視窗由後端 `windows::detach_session` 開，URL 帶 `?detached=1&sessionId=…`；
 * 主視窗沒有參數。**這段一定要在任何 store 初始化之前跑完**（讓 store 知道
 * 自己不是主視窗、不要去寫共用的分頁持久化），所以做成模組層常數。
 */
const params = new URLSearchParams(window.location.search);

/** true＝這是一個「只裝一顆會話」的獨立視窗 */
export const isDetachedShell = params.get("detached") === "1";

/** 獨立視窗負責的會話；主視窗是 null */
export const shellSessionId = isDetachedShell ? params.get("sessionId") : null;

export type ShellKind = "main" | "detached";

export const shellKind: ShellKind = isDetachedShell ? "detached" : "main";
