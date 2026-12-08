// 抓「載入階段」的錯誤：Page.addScriptToEvaluateOnNewDocument 先掛攔截再 reload
// 用法：node scripts/probe4.mjs <width> [extra-js]
const width = Number(process.argv[2] ?? 1600);
const extra = process.argv[3] ?? "";
const list = await (await fetch("http://127.0.0.1:9223/json/list")).json();
const target = list.find((t) => t.type === "page");
const ws = new WebSocket(target.webSocketDebuggerUrl);
let id = 0;
const pending = new Map();
ws.addEventListener("message", (e) => {
  const msg = JSON.parse(e.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  }
});
await new Promise((r) => ws.addEventListener("open", r, { once: true }));
const send = (method, params = {}) =>
  new Promise((resolve) => {
    const myId = ++id;
    pending.set(myId, resolve);
    ws.send(JSON.stringify({ id: myId, method, params }));
  });

await send("Page.enable");
await send("Runtime.enable");
await send("Emulation.setDeviceMetricsOverride", { width, height: 900, deviceScaleFactor: 1, mobile: false });
await send("Page.addScriptToEvaluateOnNewDocument", {
  source: `
    window.__cap = [];
    const push = (s) => { try { window.__cap.push(String(s).slice(0, 800)); } catch {} };
    window.addEventListener("error", (e) => push("error: " + (e.message || "") + " @ " + (e.filename || "") + ":" + e.lineno));
    window.addEventListener("unhandledrejection", (e) => push("rejection: " + ((e.reason && (e.reason.stack || e.reason.message)) || e.reason)));
    const origErr = console.error.bind(console);
    console.error = (...args) => { push("console.error: " + args.map((a) => (a && a.stack) || (a && a.message) || a).join(" ")); origErr(...args); };
  `,
});
await send("Page.reload", { ignoreCache: false });
await new Promise((r) => setTimeout(r, 6000));
const res = await send("Runtime.evaluate", {
  expression: `(async () => { ${extra || "return 1;"} })()`,
  awaitPromise: true,
  returnByValue: true,
});
const cap = await send("Runtime.evaluate", { expression: "window.__cap", returnByValue: true });
console.log("=== RESULT ===");
console.log(JSON.stringify(res.result?.result?.value ?? res.result?.exceptionDetails ?? null, null, 2));
console.log("=== CAPTURED ===");
console.log(JSON.stringify(cap.result?.result?.value ?? null, null, 2));
ws.close();
