// 一次性 CDP 探針：對執行中的 pi-desktop webview 跑 Runtime.evaluate
// 用法：node scripts/cdp.mjs '<js 表達式>' [--reload]
const list = await (await fetch("http://127.0.0.1:9222/json/list")).json();
const target = list.find((t) => t.type === "page");
if (!target) throw new Error("找不到 page target");

const ws = new WebSocket(target.webSocketDebuggerUrl);
let nextId = 1;
const pending = new Map();

ws.addEventListener("message", (event) => {
  const msg = JSON.parse(event.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  }
});

await new Promise((resolve, reject) => {
  ws.addEventListener("open", resolve);
  ws.addEventListener("error", reject);
});

function call(method, params = {}) {
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    ws.send(JSON.stringify({ id, method, params }));
  });
}

const reload = process.argv.includes("--reload");
if (reload) {
  await call("Page.enable");
  await call("Page.reload", { ignoreCache: false });
  await new Promise((r) => setTimeout(r, 2500));
}

const expr = process.argv.slice(2).find((a) => !a.startsWith("--"));
const res = await call("Runtime.evaluate", {
  expression: expr,
  awaitPromise: true,
  returnByValue: true,
});
if (res.result?.exceptionDetails) {
  console.log("EXCEPTION:", JSON.stringify(res.result.exceptionDetails).slice(0, 800));
} else {
  console.log(JSON.stringify(res.result?.result?.value ?? null, null, 2));
}
ws.close();
