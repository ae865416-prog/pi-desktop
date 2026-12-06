/**
 * 整段程式碼的語法高亮（shiki，ADR-0005 後續）。
 *
 * 三個原則：
 * 1. **按需載入**：語言與主題都用 `import()` 拉，沒人貼 rust 就不下載 rust 文法。
 * 2. **看到才算**：`IntersectionObserver` 確認那段程式碼真的在畫面上才跑高亮，
 *    長訊息往上滑過的歷史區塊不燒 CPU。長區塊預設收起來，**展開後才高亮**。
 * 3. **算過就記住**：`(語言, 程式碼)` 當 key 快取整段 HTML，串流重繪不會重算。
 *
 * 為什麼不用 `shiki/bundle/*`：那是一整包（幾百 KB + 全部語言），
 * 這個 app 只有右欄偶爾要看程式碼，不值得讓啟動時就背著它。
 */
import type { HighlighterCore } from "shiki/core";
import { createHighlighterCore } from "shiki/core";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";

/** 超過這個行數就先收起來（展開那一刻才高亮） */
const COLLAPSE_LINES = 18;

/** 快取上限（條）：超過就整批清掉，比逐條淘汰簡單也不會養出無界記憶體 */
const CACHE_LIMIT = 200;

/** marked 給的 `language-xxx` 對到 shiki 的語言名 */
const LANG_ALIASES: Record<string, string> = {
  ts: "typescript",
  tsx: "tsx",
  js: "javascript",
  jsx: "jsx",
  mjs: "javascript",
  cjs: "javascript",
  sh: "bash",
  shell: "bash",
  zsh: "bash",
  console: "bash",
  py: "python",
  rs: "rust",
  md: "markdown",
  yml: "yaml",
  htm: "html",
  vue: "vue",
  sv: "svelte",
  jsonc: "jsonc",
  text: "",
  plain: "",
  plaintext: "",
};

/** 真的要支援的語言（其餘一律原文顯示，不去猜） */
const LANG_LOADERS: Record<string, () => Promise<unknown>> = {
  bash: () => import("shiki/langs/bash.mjs"),
  css: () => import("shiki/langs/css.mjs"),
  diff: () => import("shiki/langs/diff.mjs"),
  go: () => import("shiki/langs/go.mjs"),
  html: () => import("shiki/langs/html.mjs"),
  javascript: () => import("shiki/langs/javascript.mjs"),
  json: () => import("shiki/langs/json.mjs"),
  jsonc: () => import("shiki/langs/jsonc.mjs"),
  jsx: () => import("shiki/langs/jsx.mjs"),
  markdown: () => import("shiki/langs/markdown.mjs"),
  python: () => import("shiki/langs/python.mjs"),
  rust: () => import("shiki/langs/rust.mjs"),
  sql: () => import("shiki/langs/sql.mjs"),
  svelte: () => import("shiki/langs/svelte.mjs"),
  toml: () => import("shiki/langs/toml.mjs"),
  tsx: () => import("shiki/langs/tsx.mjs"),
  typescript: () => import("shiki/langs/typescript.mjs"),
  yaml: () => import("shiki/langs/yaml.mjs"),
};

/** 亮／暗兩套主題都載（`index.html` 是 `<html class="dark">`，暗色才是實際看到的那套） */
const THEMES = { light: "github-light-default", dark: "github-dark-default" };

/** 快取：`語言\0程式碼` → 高亮後的 HTML */
const cache = new Map<string, string>();

let highlighterPromise: Promise<HighlighterCore> | null = null;
/** 已經載入的語言，避免重複 loadLanguage */
const loaded = new Set<string>();

function highlighter(): Promise<HighlighterCore> {
  highlighterPromise ??= createHighlighterCore({
    themes: [
      import("shiki/themes/github-light-default.mjs"),
      import("shiki/themes/github-dark-default.mjs"),
    ],
    langs: [],
    // 純 JS 引擎（不載 wasm），夠用而且啟動快
    engine: createJavaScriptRegexEngine(),
  });
  return highlighterPromise;
}

/** `language-ts`／`lang-rs` 這種字串 → shiki 認得的語言名（不支援就 null） */
export function normalizeLang(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const lower = raw.trim().toLowerCase();
  const alias = LANG_ALIASES[lower];
  if (alias === "") return null;
  const name = alias ?? lower;
  return LANG_LOADERS[name] ? name : null;
}

/** 把一段程式碼變成高亮 HTML（不支援的語言回 null，呼叫端就維持原文） */
export async function highlightToHtml(code: string, lang: string): Promise<string | null> {
  const name = normalizeLang(lang);
  if (!name) return null;
  const key = `${name}\u0000${code}`;
  const hit = cache.get(key);
  if (hit !== undefined) return hit;
  try {
    const instance = await highlighter();
    if (!loaded.has(name)) {
      await instance.loadLanguage(LANG_LOADERS[name]() as never);
      loaded.add(name);
    }
    const html = instance.codeToHtml(code, {
      lang: name,
      // 兩套主題同時吐（`--shiki-light`／`--shiki-dark`），顏色由 app.css 依 `.dark` 切
      themes: THEMES,
      defaultColor: false,
      // 只吐 <span class="line">…</span>，因為要塞回既有的 <code> 裡
      structure: "inline",
    });
    if (cache.size >= CACHE_LIMIT) cache.clear();
    cache.set(key, html);
    return html;
  } catch {
    // 文法載不進來（離線、版本不合）就別擋訊息顯示
    return null;
  }
}

function lineCount(code: string): number {
  return code.split("\n").length;
}

/** 收起來的區塊：高度砍到 18rem，按鈕在下面 */
function collapse(pre: HTMLElement, lines: number, onExpand: () => void): void {
  pre.style.maxHeight = "18rem";
  pre.style.overflowY = "hidden";
  const toggle = document.createElement("button");
  toggle.type = "button";
  toggle.className = "code-toggle";
  toggle.textContent = `展開（共 ${lines} 行）`;
  toggle.addEventListener("click", () => {
    pre.style.maxHeight = "";
    pre.style.overflowY = "";
    toggle.remove();
    onExpand();
  });
  pre.after(toggle);
}

/** 真的到畫面上才跑（往上滑掉的歷史區塊不燒 CPU） */
function whenVisible(element: Element, run: () => void): void {
  const observer = new IntersectionObserver((entries) => {
    if (entries.some((entry) => entry.isIntersecting)) {
      observer.disconnect();
      run();
    }
  });
  observer.observe(element);
}

/** 把單一 `<pre>` 掛上收合與（等到可見／展開後的）高亮 */
function enhancePre(pre: HTMLElement): void {
  if (pre.dataset.codeReady === "1") return;
  const code = pre.querySelector("code");
  if (!code) return;
  pre.dataset.codeReady = "1";

  const text = code.textContent ?? "";
  const match = /(?:language|lang)-([\w#+.-]+)/.exec(code.className);
  const lang = normalizeLang(match?.[1] ?? null);
  const lines = lineCount(text);

  const highlight = () => {
    if (!lang) return;
    void highlightToHtml(text, lang).then((html) => {
      if (!html) return;
      // 高亮期間訊息可能又長了一段，內容對不上就別蓋掉
      if ((code.textContent ?? "").length !== text.length) return;
      code.innerHTML = html;
      pre.classList.add("shiki");
    });
  };

  if (lines > COLLAPSE_LINES) {
    collapse(pre, lines, () => {
      if (pre.dataset.codeHighlighted === "1") return;
      pre.dataset.codeHighlighted = "1";
      highlight();
    });
    return;
  }
  pre.dataset.codeHighlighted = "1";
  whenVisible(pre, highlight);
}

/**
 * Svelte action：掛在 markdown 容器上，內容一變就重掃一次。
 *
 * 參數是「這個訊息還在串流嗎」——串流中先不動 DOM（每幀重掛會閃），
 * 等它停下來才排一次掃描。
 */
export function codeEnhance(node: HTMLElement, streaming = false) {
  let isStreaming = streaming;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let applying = false;

  const scan = () => {
    if (isStreaming || applying) return;
    applying = true;
    try {
      node.querySelectorAll("pre").forEach((pre) => enhancePre(pre as HTMLElement));
    } finally {
      applying = false;
    }
  };

  const schedule = () => {
    // 自己改 DOM 會再觸發一次 observer，用 applying 擋掉無限迴圈
    if (isStreaming || applying) return;
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(scan, 120);
  };

  const observer = new MutationObserver(schedule);
  observer.observe(node, { childList: true, subtree: true, characterData: true });
  schedule();

  return {
    update(next: boolean) {
      isStreaming = next;
      if (!next) schedule();
    },
    destroy() {
      observer.disconnect();
      if (timer !== null) clearTimeout(timer);
    },
  };
}
