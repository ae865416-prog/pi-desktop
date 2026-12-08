// CDP：先套視窗尺寸再跑 JS，可選截圖。用法：
//   node scripts/probe2.mjs <width> <height> "<js expression>" [out.png]
const width = Number(process.argv[2] ?? 1600);
const height = Number(process.argv[3] ?? 900);
const expr = process.argv[4] ?? "1";
const shot = process.argv[5];

const list = await (await fetch("http://127.0.0.1:9223/json/list")).json();
const target = list.find((t) => t.type === "page");
const ws = new WebSocket(target.webSocketDebuggerUrl);
let id = 0;
const pending = new Map();
ws.addEventListener("message", (e) => {
  const msg = JSON.parse(e.data);
  const res = pending.get(msg.id);
  if (res) {
    pending.delete(msg.id);
    res(msg);
  }
});
await new Promise((r) => ws.addEventListener("open", r, { once: true }));
const send = (method, params = {}) =>
  new Promise((resolve) => {
    const myId = ++id;
    pending.set(myId, resolve);
    ws.send(JSON.stringify({ id: myId, method, params }));
  });

await send("Emulation.setDeviceMetricsOverride", {
  width,
  height,
  deviceScaleFactor: 1,
  mobile: false,
});
await new Promise((r) => setTimeout(r, 600));

const result = await send("Runtime.evaluate", {
  expression: `(async () => { ${expr} })()`,
  awaitPromise: true,
  returnByValue: true,
});
if (result.result?.exceptionDetails) {
  const ex = result.result.exceptionDetails;
  console.log("EXCEPTION:", ex.text, ex.exception?.description ?? "");
} else {
  console.log(JSON.stringify(result.result?.result?.value ?? result.result, null, 2));
}
if (shot) {
  const png = await send("Page.captureScreenshot", { format: "png" });
  const fs = await import("node:fs/promises");
  await fs.writeFile(shot, Buffer.from(png.result.data, "base64"));
  console.log("screenshot ->", shot);
}
ws.close();
