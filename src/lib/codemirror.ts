/**
 * CodeMirror 6 唯讀檢視器（ADR-0006）：右欄的檔案內容與 diff。
 *
 * 只做顯示——`readOnly` + `editable: false`，不給編輯能力（改檔案是 agent 的事，
 * 兩邊都能改就會打架）。主題全部吃 shadcn 的 CSS 變數，不寫死顏色。
 */
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { MergeView } from "@codemirror/merge";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { EditorState, type Extension } from "@codemirror/state";
import { EditorView, keymap, lineNumbers } from "@codemirror/view";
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
    // 合併視圖自己就是捲動容器（官方註解：`.cm-mergeView` 要有高度＋overflow 才捲得動）
    // 兩邊的 `.cm-editor` 高度是 auto（父層 auto），所以內容多高它就多高，
    // 上下捲動發生在這一層；窄欄的左右捲動另外由各側 `.cm-scroller` 自己處理。
    // ⚠️ 這段不能寫在上面這顆 theme 裡：`EditorView.theme()` 的 selector 會綁在
    // `.cm-editor` 上（scoped），而 `.cm-mergeView` 是它的**上層**，永遠對不上。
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

/**
 * ⚠️ `.cm-mergeView`（MergeView 的外層容器）跟 `.cm-editor` 無血緣關係，
 * 它是 editor 的**上層**，所以在 `EditorView.theme()` 或 `baseTheme()` 裡寫
 * `.cm-mergeView` 都會被消成 `.ͼ1 .cm-mergeView`（`.ͼ1` 在 `.cm-editor` 上）→ 永遠不命中。
 * 它的高度／overflow 只能在全域 CSS 設定，見 `src/app.css` 的 CodeMirror MergeView 區段。
 */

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

/**
 * 編輯模式的局部覆蓋：上面那顆 `theme` 把游標藏起來（唯讀不需要），
 * 這裡在後面接一顆把 caret 還回來；同特異度時後面那組勝出。
 */
const editTheme = EditorView.theme(
  {
    ".cm-content": { caretColor: "var(--foreground)", padding: "0.5rem 0" },
    ".cm-cursor, .cm-dropCursor": {
      display: "block",
      borderLeftColor: "var(--foreground)",
      borderLeftWidth: "2px",
    },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": {
      backgroundColor: "color-mix(in oklab, var(--accent) 70%, transparent)",
    },
  },
  { dark: true },
);

export type MountedViewer = {
  destroy(): void;
  /** 目前捲到哪（重新掛載時要還原；diff 切換單欄／並排會重掛） */
  getScrollTop(): number;
  setScrollTop(top: number): void;
};

/** 單一檔案的唯讀檢視器（語言依副檔名動態載入）。 */
export async function mountViewer(
  parent: HTMLElement,
  path: string,
  text: string,
): Promise<MountedViewer> {
  const language = await languageExtension(path);
  return createView(parent, text, language, path);
}

/**
 * 真的把 EditorView 掛上去。
 *
 * 語言包（沒裝的副檔名、載不到的 chunk）不該讓整個內容區空白，所以掛失敗就
 * 拿掉語言高彩再掛一次純文字；連純文字都掛不起來才把錯誤丟給呼叫端去顯示原文。
 */
function createView(
  parent: HTMLElement,
  text: string,
  language: Extension[],
  path: string,
): MountedViewer {
  try {
    return newView(parent, text, language);
  } catch (error) {
    if (language.length === 0) throw error;
    console.warn(`[codemirror] ${path} 語言載入失敗，退回純文字`, error);
    parent.replaceChildren();
    return newView(parent, text, []);
  }
}

function newView(parent: HTMLElement, text: string, language: Extension[]): MountedViewer {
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
    getScrollTop: () => view.scrollDOM.scrollTop,
    setScrollTop(top) {
      view.scrollDOM.scrollTop = top;
    },
  };
}

/** 可編輯的檢視器（右欄「編輯」模式）：多了 history、編輯 keymap 與變更回報 */
export type MountedEditor = MountedViewer & {
  getText(): string;
  isDirty(): boolean;
  /** 把「已儲存」的內容換成現在這份（存檔成功後呼叫） */
  markSaved(): void;
  focus(): void;
};

/**
 * 編輯模式。
 *
 * `onsave` 綁在 Mod-s（Ctrl/Cmd+S）—— 不接 `beforeunload` 那套，
 * 「有沒有存」讓 UI 自己顯示髒點，存檔動作永遠是使用者按下去才算。
 * 傳進來的 `changed` 只在「髒／不髒」翻轉時叫一次，不逐字回呼，
 * 不然每敲一鍵就更新一次 Svelte state，大檔會卡。
 */
export async function mountEditor(
  parent: HTMLElement,
  path: string,
  text: string,
  changed: (dirty: boolean) => void,
  onsave: () => void,
): Promise<MountedEditor> {
  const language = await languageExtension(path);
  let saved = text;
  let wasDirty = false;
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc: text,
      extensions: [
        lineNumbers(),
        syntaxHighlighting(highlight),
        theme,
        editTheme,
        EditorView.lineWrapping,
        history(),
        keymap.of([
          {
            key: "Mod-s",
            preventDefault: true,
            run: () => {
              onsave();
              return true;
            },
          },
          indentWithTab,
          ...historyKeymap,
          ...defaultKeymap,
        ]),
        EditorView.updateListener.of((update) => {
          if (!update.docChanged) return;
          const dirty = update.state.doc.toString() !== saved;
          if (dirty !== wasDirty) {
            wasDirty = dirty;
            changed(dirty);
          }
        }),
        ...language,
      ],
    }),
  });
  return {
    destroy() {
      view.destroy();
    },
    getScrollTop: () => view.scrollDOM.scrollTop,
    setScrollTop(top) {
      view.scrollDOM.scrollTop = top;
    },
    getText: () => view.state.doc.toString(),
    isDirty: () => view.state.doc.toString() !== saved,
    markSaved() {
      saved = view.state.doc.toString();
      wasDirty = false;
      changed(false);
    },
    focus() {
      view.focus();
    },
  };
}

/**
 * 左右並排的 diff（左舊右新）。來源是 patch 重建出來的變更區段。
 * 兩邊不換行——換行會讓左右行對不齊，diff 就白看了；窄欄就自己往右捲。
 * 單欄（unified）不走這裡：那裡要雙欄行號（舊│新），CodeMirror 的 unified 檢視
 * 只有單一 gutter 做不到，所以由 `components/app/UnifiedDiff.svelte` 自己渲。
 */
export async function mountMerge(
  parent: HTMLElement,
  path: string,
  oldText: string,
  newText: string,
  firstChangedLine?: number,
): Promise<MountedViewer> {
  const language = await languageExtension(path);
  /** 捲到第一個變更處（行號以新檔為準，超出範圍就夾住） */
  const changeLine = (view: EditorView) => {
    if (!firstChangedLine || firstChangedLine <= 0) return null;
    const lineNo = Math.min(firstChangedLine, view.state.doc.lines);
    return view.state.doc.line(lineNo);
  };

  const merge = new MergeView({
    parent,
    a: { doc: oldText, extensions: [...readOnlyExtensions, ...language] },
    b: { doc: newText, extensions: [...readOnlyExtensions, ...language] },
    highlightChanges: true,
    gutter: true,
    collapseUnchanged: { margin: 4, minSize: 8 },
  });

  // 捲到第一個變更處（行號以新檔為準，超出範圍就夾住）
  const changedLine = changeLine(merge.b);
  if (changedLine) {
    merge.b.dispatch({ effects: EditorView.scrollIntoView(changedLine.from, { y: "center" }) });
  }

  return {
    destroy() {
      merge.destroy();
    },
    // 並排模式的捲動容器是 `.cm-mergeView` 本身，不是各側的 scroller
    getScrollTop: () => merge.dom.scrollTop,
    setScrollTop(top) {
      merge.dom.scrollTop = top;
    },
  };
}
