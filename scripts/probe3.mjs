// 收 console／exception：node scripts/probe3.mjs <width> "<js expression>"
const width = Number(process.argv[2] ?? 1600);
const expr = process.argv[3] ?? "1";
const list = await (await fetch("http://127.0.0.1:9223/json/list")).json();
const target = list.find((t) => t.type === "page");
const ws = new WebSocket(target.webSocketDebuggerUrl);
let id = 0;
const pending = new Map();
const events = [];
ws.addEventListener("message", (e) => {
  const msg = JSON.parse(e.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
    return;
  }
  if (msg.method === "Runtime.consoleAPICalled") {
    const args = (msg.params.args ?? []).map((a) => a.value ?? a.description ?? a.type).join(" ");
    events.push(`[console.${msg.params.type}] ${args}`.slice(0, 600));
  }
  if (msg.method === "Runtime.exceptionThrown") {
    const d = msg.params.exceptionDetails;
    events.push(`[exception] ${d.text} ${d.exception?.description ?? ""}`.slice(0, 1200));
  }
  if (msg.method === "Log.entryAdded") {
    const en = msg.params.entry;
    events.push(`[log.${en.level}] ${en.text}`.slice(0, 600));
  }
});
await new Promise((r) => ws.addEventListener("open", r, { once: true }));
const send = (method, params = {}) =>
  new Promise((resolve) => {
    const myId = ++id;
    pending.set(myId, resolve);
    ws.send(JSON.stringify({ id: myId, method, params }));
  });

await send("Runtime.enable");
await send("Log.enable");
await send("Emulation.setDeviceMetricsOverride", { width, height: 900, deviceScaleFactor: 1, mobile: false });
await send("Page.enable");
await send("Page.reload", { ignoreCache: false });
await new Promise((r) => setTimeout(r, 5000));
const res = await send("Runtime.evaluate", {
  expression: `(async () => { ${expr} })()`,
  awaitPromise: true,
  returnByValue: true,
});
await new Promise((r) => setTimeout(r, 800));
console.log("=== RESULT ===");
console.log(JSON.stringify(res.result?.result?.value ?? res.result?.exceptionDetails ?? null, null, 2));
console.log("=== EVENTS ===");
console.log(events.join("\n"));
ws.close();
