import DOMPurify from "dompurify";
import { marked } from "marked";

/**
 * 把訊息裡的 markdown 轉成 HTML。
 *
 * pi 回給我們的是 markdown（`**粗體**`、`` `行內程式碼` ``、清單、表格），
 * 直接當純文字印出來就會看到一堆 `` ` `` 跟 `**`（實測過，超醜）；
 * 這裡統一轉成 HTML，樣式交給 `app.css` 的 `.markdown` 那一段。
 *
 * 內容是模型產生的，一律過 DOMPurify 再塞進 `{@html}`，不讓 ai 有機會注入 script。
 */

marked.setOptions({
  gfm: true,
  // 對話訊息常常一行一件事，單一換行就當換行（跟純文字時期的感覺一致）
  breaks: true,
});

/** 同一段文字算過就記住：串流時每一幀都重算會卡 */
const cache = new Map<string, string>();
const CACHE_LIMIT = 120;

export function renderMarkdown(text: string): string {
  if (!text) return "";
  const hit = cache.get(text);
  if (hit !== undefined) return hit;
  const html = DOMPurify.sanitize(marked.parse(text, { async: false }), {
    USE_PROFILES: { html: true },
    // 不要讓外部連結把整個 webview 導走（點擊另外攔）
    FORBID_TAGS: ["style", "iframe", "form", "input", "button"],
  });
  if (cache.size >= CACHE_LIMIT) cache.clear();
  cache.set(text, html);
  return html;
}
