/**
 * CodeMirror 6 唯讀檢視器（ADR-0006）：右欄的檔案內容與 diff。
 *
 * 只做顯示——`readOnly` + `editable: false`，不給編輯能力（改檔案是 agent 的事，
 * 兩邊都能改就會打架）。主題全部吃 shadcn 的 CSS 變數，不寫死顏色。
 */
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { MergeView } from "@codemirror/merge";
import { EditorState } from "@codemirror/state";
import { EditorView, lineNumbers } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { languageExtension } from "$lib/diff.js";

const theme = EditorView.theme(
  {
    "&": {
      color: "var(--foreground)",
      backgroundColor: "transparent",
      fontSize: "0.75rem",
      height: "100%",
    },
    ".cm-scroller": {
      fontFamily: "var(--font-mono)",
      lineHeight: "1.55",
      overflow: "auto",
    },
    ".cm-content": { padding: "0.5rem 0", caretColor: "transparent" },
    ".cm-gutters": {
      backgroundColor: "transparent",
      color: "var(--muted-foreground)",
      border: "none",
      paddingRight: "0.25rem",
    },
    ".cm-lineNumbers .cm-gutterElement": { minWidth: "2.5rem" },
    "&.cm-focused": { outline: "none" },
    ".cm-selectionBackground, ::selection": { backgroundColor: "var(--accent)" },
    // merge view：左邊刪除、右邊新增
    "&.cm-merge-a .cm-changedLine, .cm-deletedChunk": {
      backgroundColor: "color-mix(in oklab, var(--diff-del) 18%, transparent)",
    },
    "&.cm-merge-b .cm-changedLine": {
      backgroundColor: "color-mix(in oklab, var(--diff-add) 18%, transparent)",
    },
    ".cm-changedText": { background: "color-mix(in oklab, var(--diff-add) 30%, transparent)" },
    ".cm-deletedText": { background: "color-mix(in oklab, var(--diff-del) 30%, transparent)" },
    ".cm-mergeSpacer": { backgroundColor: "var(--muted)" },
    // 只讀：不顯示游標／選取把手
    ".cm-cursor": { display: "none" },
  },
  { dark: true },
);

const highlight = HighlightStyle.define([
  { tag: tags.keyword, color: "oklch(0.72 0.16 300)" },
  { tag: [tags.string, tags.special(tags.string)], color: "oklch(0.75 0.14 150)" },
  { tag: [tags.number, tags.bool, tags.null], color: "oklch(0.76 0.14 60)" },
  { tag: [tags.comment, tags.lineComment, tags.blockComment], color: "var(--muted-foreground)" },
  { tag: [tags.function(tags.variableName), tags.function(tags.propertyName)], color: "oklch(0.78 0.12 220)" },
  { tag: [tags.typeName, tags.className, tags.namespace], color: "oklch(0.8 0.1 190)" },
  { tag: [tags.propertyName, tags.attributeName], color: "oklch(0.82 0.09 90)" },
  { tag: [tags.tagName], color: "oklch(0.72 0.16 25)" },
  { tag: [tags.heading, tags.strong], fontWeight: "600", color: "var(--foreground)" },
  { tag: [tags.link, tags.url], color: "oklch(0.75 0.12 250)", textDecoration: "underline" },
]);

const readOnlyExtensions = [
  lineNumbers(),
  EditorState.readOnly.of(true),
  EditorView.editable.of(false),
  syntaxHighlighting(highlight),
  theme,
];

export type MountedViewer = { destroy(): void };

/** 單一檔案的唯讀檢視器（語言依副檔名動態載入）。 */
export async function mountViewer(
  parent: HTMLElement,
  path: string,
  text: string,
): Promise<MountedViewer> {
  const language = await languageExtension(path);
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc: text,
      extensions: [...readOnlyExtensions, EditorView.lineWrapping, ...language],
    }),
  });
  return {
    destroy() {
      view.destroy();
    },
  };
}

/**
 * 左右並排的 diff（左舊右新），來源是 patch 重建出來的變更區段。
 * 兩邊不換行——換行會讓左右行對不齊，diff 就白看了；窄欄就自己往右捲。
 */
export async function mountMerge(
  parent: HTMLElement,
  path: string,
  oldText: string,
  newText: string,
  firstChangedLine?: number,
): Promise<MountedViewer> {
  const language = await languageExtension(path);
  const merge = new MergeView({
    parent,
    a: { doc: oldText, extensions: [...readOnlyExtensions, ...language] },
    b: { doc: newText, extensions: [...readOnlyExtensions, ...language] },
    highlightChanges: true,
    gutter: true,
    collapseUnchanged: { margin: 4, minSize: 8 },
  });

  // 捲到第一個變更處（行號以新檔為準，超出範圍就夾住）
  if (firstChangedLine && firstChangedLine > 0) {
    const lineNo = Math.min(firstChangedLine, merge.b.state.doc.lines);
    const line = merge.b.state.doc.line(lineNo);
    merge.b.dispatch({
      effects: EditorView.scrollIntoView(line.from, { y: "center" }),
    });
  }

  return {
    destroy() {
      merge.destroy();
    },
  };
}
