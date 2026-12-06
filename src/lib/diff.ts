/**
 * unified patch 拆解（右欄 diff 用）。
 *
 * 我們手上的 patch 是 pi 自己產生的：
 *
 * ```
 * --- C:/work/a.txt
 * +++ C:/work/a.txt
 * @@ -1,1 +1,1 @@
 * -hello
 * \ No newline at end of file
 * +hello world
 * ```
 *
 * 只有 hunk 裡的行（含 context）是可信內容，所以左右兩側就從 hunk 重建：
 * 舊側 = context + 刪除行，新側 = context + 新增行。這樣不必重讀檔案，
 * 畫面直接標「只顯示變更區段」。
 */

import type { Extension } from "@codemirror/state";

/** unified 單欄的一行：`context` 兩邊都有行號、`remove` 只有舊行號、`add` 只有新行號、`gap` 是 hunk 之間被略過的地方 */
export type UnifiedRowKind = "context" | "remove" | "add" | "gap";

export type UnifiedRow = {
  kind: UnifiedRowKind;
  /** 舊檔行號（新增行沒有 → null） */
  oldNo: number | null;
  /** 新檔行號（刪除行沒有 → null） */
  newNo: number | null;
  /** `gap` 用：兩個 hunk 之間被略過幾行（猜不到就 null） */
  skipped?: number | null;
  text: string;
};

export type DiffSides = {
  oldText: string;
  newText: string;
  added: number;
  removed: number;
  hunks: number;
  /** 第一個變更行（新檔行號），沒有 hunk 就是 null */
  firstChangedLine: number | null;
  /** 有沒有解析到東西；false 就退回原文渲染 */
  parsed: boolean;
  /** 單欄（unified）用：每行都帶好舊／新行號，畫面直接雙欄對齊 */
  rows: UnifiedRow[];
};

const NO_NEWLINE = "\\ No newline at end of file";

function hunkStart(line: string): { oldStart: number; newStart: number } | null {
  // @@ -oldStart,oldCount +newStart,newCount @@
  const match = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
  if (!match) return null;
  return { oldStart: Number(match[1]), newStart: Number(match[2]) };
}

export function parseUnifiedPatch(patch: string): DiffSides {
  const oldLines: string[] = [];
  const newLines: string[] = [];
  const rows: UnifiedRow[] = [];
  let added = 0;
  let removed = 0;
  let hunks = 0;
  let firstChangedLine: number | null = null;
  let parsed = false;
  let inHunk = false;
  /** 兩個分開的計數器：context 兩個一起 +1，`-` 只加舊、`+` 只加新 */
  let oldLineNo = 0;
  let newLineNo = 0;

  for (const raw of patch.split(/\r?\n/)) {
    if (raw === NO_NEWLINE) continue;
    if (raw.startsWith("--- ") || raw.startsWith("+++ ")) continue;

    const header = hunkStart(raw);
    if (header) {
      // 第二個以後的 hunk：中間那段沒顯示的補一行「略過 N 行」
      if (inHunk) {
        const skipped = header.newStart - newLineNo;
        rows.push({ kind: "gap", oldNo: null, newNo: null, skipped: skipped > 0 ? skipped : null, text: "" });
      }
      inHunk = true;
      parsed = true;
      hunks += 1;
      oldLineNo = header.oldStart;
      newLineNo = header.newStart;
      continue;
    }
    // hunk 之外的行（例如 commit message）不當內容
    if (!inHunk || raw === "") continue;

    const marker = raw[0];
    const body = raw.slice(1);
    if (marker === " ") {
      oldLines.push(body);
      newLines.push(body);
      rows.push({ kind: "context", oldNo: oldLineNo, newNo: newLineNo, text: body });
      oldLineNo += 1;
      newLineNo += 1;
    } else if (marker === "-") {
      oldLines.push(body);
      removed += 1;
      rows.push({ kind: "remove", oldNo: oldLineNo, newNo: null, text: body });
      if (firstChangedLine === null) firstChangedLine = newLineNo;
      oldLineNo += 1;
    } else if (marker === "+") {
      newLines.push(body);
      added += 1;
      rows.push({ kind: "add", oldNo: null, newNo: newLineNo, text: body });
      if (firstChangedLine === null) firstChangedLine = newLineNo;
      newLineNo += 1;
    } else {
      // 不是 diff 行就收攤，剩下的東西不猜
      inHunk = false;
    }
  }

  return {
    oldText: oldLines.join("\n"),
    newText: newLines.join("\n"),
    added,
    removed,
    hunks,
    firstChangedLine,
    parsed,
    rows,
  };
}

/** 給工具卡顯示的 `+n −n`（解析不了就回 null，不要亂編數字） */
export function patchStat(patch: string | undefined): { added: number; removed: number } | null {
  if (!patch) return null;
  const sides = parseUnifiedPatch(patch);
  if (!sides.parsed) return null;
  return { added: sides.added, removed: sides.removed };
}

/** 依副檔名挑 CodeMirror 語言（動態載入，沒支援就回純文字） */
export async function languageExtension(path: string): Promise<Extension[]> {
  const name = path.toLowerCase();
  const ext = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : "";
  try {
    switch (ext) {
      case "ts":
      case "tsx":
      case "mts":
      case "cts":
        return [(await import("@codemirror/lang-javascript")).javascript({ typescript: true, jsx: ext !== "ts" && ext !== "mts" && ext !== "cts" })];
      case "js":
      case "mjs":
      case "cjs":
      case "jsx":
        return [(await import("@codemirror/lang-javascript")).javascript({ jsx: ext === "jsx" })];
      case "json":
      case "jsonc":
        return [(await import("@codemirror/lang-json")).json()];
      case "md":
      case "markdown":
        return [(await import("@codemirror/lang-markdown")).markdown()];
      case "py":
        return [(await import("@codemirror/lang-python")).python()];
      case "rs":
        return [(await import("@codemirror/lang-rust")).rust()];
      case "css":
        return [(await import("@codemirror/lang-css")).css()];
      case "html":
      case "htm":
      case "svelte":
        return [(await import("@codemirror/lang-html")).html()];
      default:
        return [];
    }
  } catch {
    return [];
  }
}
