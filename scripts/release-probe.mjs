// 分頁獨立視窗（detach／dock）**正式版**驗收 —— 全程後台，不碰滑鼠、不搶焦點
//
// 為什麼不用 `detach-probe.mjs`：那支靠 `window.__pi`，正式建置的
// `import.meta.env.DEV` 是 false，整段除錯橋會被 tree-shake 掉，release 上是啞的。
// 這裡改走 `__TAURI_INTERNALS__.invoke` 直接打後端命令，dev／release 都能跑。
//
// 前提：exe 帶 CDP 起來（release 也吃這個環境變數，不用 tauri dev）
//   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 ./src-tauri/target/release/pi-desktop.exe
//
// 用法：
//   node scripts/release-probe.mjs state          目前 page targets／list_detached／rpc pool
//   node scripts/release-probe.mjs smoke          開會話→外移→收回，驗 pid 全程不變
//   node scripts/release-probe.mjs ui             外移後檢 detached 視窗有沒有真的 render
//   node scripts/release-probe.mjs geometry       幾何記憶：先塞一筆位置，外移時要擺回那筆
//   node scripts/release-probe.mjs switch         獨立視窗的「切換會話」能不能把別颗換進來
//   node scripts/release-probe.mjs handoff        拖到別人身上：window_at 命中判定 ＋ hand_off_to 原地換內容
//   node scripts/release-probe.mjs preview        拖到別人身上時的綠框（emit → 目標視窗亮／熄、不該亮的不要亮）
//   node scripts/release-probe.mjs dockall        把所有獨立視窗收回（清場）
//
// 拖曳手感、游標跟視窗、綠框這種要真滑鼠的，這支不驗 —— 留給人自己拖。
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

const BASE = "http://127.0.0.1:9222";
const MAIN_URL_HINT = "tauri.localhost/";
const STEP = (label, value) =>
  console.log(`[${label}]`, typeof value === "string" ? value : JSON.stringify(value));

async function listTargets() {
  const res = await fetch(`${BASE}/json/list`).catch(() => null);
  if (!res) throw new Error(`連不上 ${BASE}，exe 有帶 --remote-debugging-port=9222 嗎？`);
  return res.json();
}

async function connect(wsUrl) {
  const ws = new WebSocket(wsUrl);
  let nextId = 1;
  const pending = new Map();
  const errors = [];
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", reject, { once: true });
  });
  ws.addEventListener("message", (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    } else if (msg.method === "Runtime.exceptionThrown") {
      errors.push(msg.params?.exceptionDetails?.exception?.description ?? "exception");
    } else if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") {
      errors.push(msg.params.args.map((a) => a.value ?? a.description).join(" "));
    }
  });
  const call = (method, params = {}) =>
    new Promise((resolve) => {
      const id = nextId++;
      pending.set(id, resolve);
      ws.send(JSON.stringify({ id, method, params }));
    });
  const evaluate = async (expression) => {
    const res = await call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    const r = res.result;
    if (r?.exceptionDetails) {
      throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text ?? "evaluate failed");
    }
    return r?.result?.value;
  };
  return { ws, call, evaluate, errors };
}

async function mainTarget() {
  const targets = await listTargets();
  const main = targets.find(
    (t) => t.type === "page" && t.url.includes(MAIN_URL_HINT) && !t.url.includes("detached=1"),
  );
  if (!main) throw new Error("找不到主視窗 target");
  return main;
}

async function session() {
  const main = await mainTarget();
  const conn = await connect(main.webSocketDebuggerUrl);
  const invoke = (cmd, args = {}) =>
    conn.evaluate(`__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
  return { ...conn, invoke };
}

const CWD = process.env.PI_DESKTOP_WORKSPACE ?? "D:\\Deepseek Projects\\pi desktop";

async function cmdState() {
  const s = await session();
  STEP("pages", (await listTargets()).map((t) => ({ type: t.type, url: t.url })));
  STEP("list_detached", await s.invoke("list_detached"));
  STEP("rpc_pool", await s.invoke("rpc_pool_status"));
  s.ws.close();
}

async function cmdSmoke() {
  const s = await session();
  const sid = `release-probe-${Date.now()}`;
  let pass = true;
  const check = (label, ok) => {
    STEP(label, ok ? "PASS" : "FAIL");
    if (!ok) pass = false;
  };

  STEP("before", await s.invoke("list_detached"));
  const info = await s.invoke("rpc_open_session", { sessionId: sid, cwd: CWD, tier: "readonly" });
  STEP("open_session", info);
  const pid1 = await s.invoke("rpc_pid", { sessionId: sid });

  await s.invoke("detach_session", { sessionId: sid, x: 120, y: 120 });
  await new Promise((r) => setTimeout(r, 2500));
  const detached = (await listTargets()).find((t) => t.url.includes(`sessionId=${sid}`));
  check("detached_target", Boolean(detached));
  check("detached_registered", (await s.invoke("list_detached")).some((d) => d.sessionId === sid));

  const pid2 = await s.invoke("rpc_pid", { sessionId: sid });
  STEP("pid", `${pid1} → ${pid2}`);
  check("pid_stable_on_detach", pid1 != null && pid1 === pid2);

  await s.invoke("dock_session", { sessionId: sid });
  await new Promise((r) => setTimeout(r, 2000));
  check(
    "target_closed_on_dock",
    !(await listTargets()).some((t) => t.url.includes(`sessionId=${sid}`)),
  );
  check("unregistered_on_dock", (await s.invoke("list_detached")).every((d) => d.sessionId !== sid));
  const pid3 = await s.invoke("rpc_pid", { sessionId: sid });
  STEP("pid", `${pid2} → ${pid3}`);
  check("pid_stable_on_dock", pid1 != null && pid3 === pid1);

  await s.invoke("rpc_close_session", { sessionId: sid });
  STEP("close_session", "ok");
  s.ws.close();
  if (!pass) process.exitCode = 1;
}

async function cmdUi() {
  const s = await session();
  const sid = `release-probe-ui-${Date.now()}`;
  await s.invoke("rpc_open_session", { sessionId: sid, cwd: CWD, tier: "readonly" });
  await s.invoke("detach_session", { sessionId: sid, x: 160, y: 160 });
  await new Promise((r) => setTimeout(r, 3500));

  const det = (await listTargets()).find((t) => t.url.includes(`sessionId=${sid}`));
  STEP("detached_target", det?.url ?? "MISSING");
  if (det) {
    const d = await connect(det.webSocketDebuggerUrl);
    await d.call("Runtime.enable");
    await new Promise((r) => setTimeout(r, 1200));
    STEP("title", await d.evaluate("document.title"));
    STEP("html_len", await d.evaluate("document.body.innerHTML.length"));
    STEP("window_size", await d.evaluate("[innerWidth, innerHeight].join('x')"));
    STEP("console_errors", d.errors.slice(0, 4));
    d.ws.close();
  }

  await s.invoke("dock_session", { sessionId: sid });
  await new Promise((r) => setTimeout(r, 1500));
  await s.invoke("rpc_close_session", { sessionId: sid });
  s.ws.close();
}

// ── 幾何記憶：塞一筆位置，外移時沒給座標就要擺回那筆（HANDOFF 下一項 2）
const CONFIG_DIR = path.join(os.homedir(), "AppData", "Roaming", "dev.pi.desktop");
const GEOMETRY_FILE = path.join(CONFIG_DIR, "detached.json");

async function cmdGeometry() {
  const s = await session();
  const sid = `release-probe-geom-${Date.now()}`;
  const memoryKey = `probe-geometry-${Date.now()}`;
  const want = { x: 300, y: 180, width: 1000, height: 900 };
  const backup = fs.existsSync(GEOMETRY_FILE) ? fs.readFileSync(GEOMETRY_FILE, "utf8") : null;
  let pass = true;
  const check = (label, ok) => {
    STEP(label, ok ? "PASS" : "FAIL");
    if (!ok) pass = false;
  };

  fs.mkdirSync(CONFIG_DIR, { recursive: true });
  fs.writeFileSync(GEOMETRY_FILE, JSON.stringify([{ sessionId: memoryKey, ...want }], null, 2));
  try {
    await s.invoke("rpc_open_session", { sessionId: sid, cwd: CWD, tier: "readonly" });
    await s.invoke("detach_session", { sessionId: sid, memoryKey });
    await new Promise((r) => setTimeout(r, 3000));

    const det = (await listTargets()).find((t) => t.url.includes(`sessionId=${sid}`));
    check("detached_target", Boolean(det));
    if (det) {
      const d = await connect(det.webSocketDebuggerUrl);
      const scale = await d.evaluate("devicePixelRatio");
      const box = JSON.parse(
        await d.evaluate(
          "JSON.stringify({ x: screenX, y: screenY, width: outerWidth, height: outerHeight })",
        ),
      );
      STEP("scale", scale);
      STEP("box_css", box);
      // 尺寸要跟存進去的物理像素對得上（容差 10 是邊框跟取整）
      check(
        "size_restored",
        Math.abs(box.width - want.width / scale) <= 10 &&
          Math.abs(box.height - want.height / scale) <= 10,
      );
      // 位置：screenX／screenY 是內容區，差一個邊框＋標題列
      STEP("position_offset_css", {
        dx: Math.round(box.x - want.x / scale),
        dy: Math.round(box.y - want.y / scale),
      });
      d.ws.close();
    }
  } finally {
    await s.invoke("dock_session", { sessionId: sid }).catch(() => {});
    await new Promise((r) => setTimeout(r, 1200));
    await s.invoke("rpc_close_session", { sessionId: sid }).catch(() => {});
    // 把別人的紀錄還回去（沒有就刪檔，別留測試殘留）
    if (backup === null) fs.rmSync(GEOMETRY_FILE, { force: true });
    else fs.writeFileSync(GEOMETRY_FILE, backup);
    s.ws.close();
  }
  if (!pass) process.exitCode = 1;
}

// ── 切換會話：在 detach 視窗的選單點主視窗那顆，該顆要搬進來、自己收回去（HANDOFF 下一項 3）
async function cmdSwitch() {
  const s = await session();
  const stayKey = `switch-stay-${Date.now()}`;
  const moveKey = `switch-move-${Date.now()}`;
  let pass = true;
  const check = (label, ok) => {
    STEP(label, ok ? "PASS" : "FAIL");
    if (!ok) pass = false;
  };

  await s.invoke("rpc_open_session", { sessionId: stayKey, cwd: CWD, tier: "readonly" });
  await s.invoke("rpc_open_session", { sessionId: moveKey, cwd: CWD, tier: "readonly" });
  const pidStay = await s.invoke("rpc_pid", { sessionId: stayKey });
  const pidMove = await s.invoke("rpc_pid", { sessionId: moveKey });
  STEP("pids", { stay: pidStay, move: pidMove });

  try {
    await s.invoke("detach_session", { sessionId: moveKey });
    await new Promise((r) => setTimeout(r, 3500));
    const det = (await listTargets()).find((t) => t.url.includes(`sessionId=${moveKey}`));
    check("detached_open", Boolean(det));
    if (det) {
      const d = await connect(det.webSocketDebuggerUrl);
      await d.evaluate("new Promise(r=>setTimeout(r,600))");
      const opened = await d.evaluate(`(() => {
        const btn = [...document.querySelectorAll("button")].find(b => b.textContent.includes("切換"));
        if (!btn) return "no-switch-button";
        btn.click();
        return "clicked";
      })()`);
      check("open_switcher", opened === "clicked");
      await d.evaluate("new Promise(r=>setTimeout(r,900))");
      const clicked = await d.evaluate(`(() => {
        const btn = [...document.querySelectorAll("button")].find(b => b.textContent.includes(${JSON.stringify(stayKey)}));
        if (!btn) return "no-target-item";
        btn.click();
        return "clicked";
      })()`);
      check("switch_click", clicked === "clicked");
      await new Promise((r) => setTimeout(r, 5000));
      const pages = await listTargets();
      check(
        "target_moved_in",
        pages.some((t) => t.url.includes(`detached=1&sessionId=${stayKey}`)),
      );
      check(
        "self_docked",
        !pages.some((t) => t.url.includes(`detached=1&sessionId=${moveKey}`)),
      );
      const again = {
        stay: await s.invoke("rpc_pid", { sessionId: stayKey }),
        move: await s.invoke("rpc_pid", { sessionId: moveKey }),
      };
      STEP("pids_after", again);
      check("pid_stable", again.stay === pidStay && again.move === pidMove);
      d.ws.close();
    }
  } finally {
    await s.invoke("dock_session", { sessionId: stayKey }).catch(() => {});
    await new Promise((r) => setTimeout(r, 1200));
    await s.invoke("rpc_close_session", { sessionId: stayKey }).catch(() => {});
    await s.invoke("rpc_close_session", { sessionId: moveKey }).catch(() => {});
    s.ws.close();
  }
  if (!pass) process.exitCode = 1;
}

// ── 拖到別人身上：window_at 命中判定 ＋ hand_off_to 原地換內容
async function cmdHandoff() {
  const s = await session();
  const aKey = `ho-a-${Date.now()}`;
  const bKey = `ho-b-${Date.now()}`;
  let pass = true;
  const check = (label, ok) => {
    STEP(label, ok ? "PASS" : "FAIL");
    if (!ok) pass = false;
  };

  await s.invoke("rpc_open_session", { sessionId: aKey, cwd: CWD, tier: "readonly" });
  await s.invoke("rpc_open_session", { sessionId: bKey, cwd: CWD, tier: "readonly" });
  const pidA = await s.invoke("rpc_pid", { sessionId: aKey });
  const pidB = await s.invoke("rpc_pid", { sessionId: bKey });
  STEP("pids", { a: pidA, b: pidB });

  try {
    await s.invoke("detach_session", { sessionId: bKey });
    await new Promise((r) => setTimeout(r, 3200));
    const detached = (await listTargets()).find((t) => t.url.includes(`sessionId=${bKey}`));
    check("b_detached", Boolean(detached));
    if (!detached) return;

    const d = await connect(detached.webSocketDebuggerUrl);
    const box = JSON.parse(
      await d.evaluate(
        "JSON.stringify({x:screenX,y:screenY,w:outerWidth,h:outerHeight,dpr:devicePixelRatio})",
      ),
    );
    STEP("b_window_box", box);
    const hit = await s
      .invoke("window_at", { x: box.x + box.w / 2, y: box.y + box.h / 2 })
      .catch(() => null);
    check("window_at_hits_b", hit?.sessionId === bKey);
    check("window_at_ignores_empty", (await s.invoke("window_at", { x: 20, y: 20 })) == null);

    const labelBefore = (await s.invoke("list_detached")).find((e) => e.sessionId === bKey)?.label;
    await s.invoke("hand_off_to", { sessionId: aKey, targetSession: bKey });
    await new Promise((r) => setTimeout(r, 4000));

    const pages = await listTargets();
    check(
      "window_now_shows_a",
      pages.some((t) => t.url.includes(`detached=1&sessionId=${aKey}`)),
    );
    check(
      "window_no_longer_b",
      !pages.some((t) => t.url.includes(`detached=1&sessionId=${bKey}`)),
    );

    const registry = await s.invoke("list_detached");
    check("registry_has_a", registry.some((e) => e.sessionId === aKey));
    check("registry_dropped_b", !registry.some((e) => e.sessionId === bKey));
    const labelAfter = registry.find((e) => e.sessionId === aKey)?.label;
    // 同一個視窗被換內容，label 不會變（＝沒有開新的）
    check("same_window_label", Boolean(labelBefore) && labelBefore === labelAfter);

    const again = {
      a: await s.invoke("rpc_pid", { sessionId: aKey }),
      b: await s.invoke("rpc_pid", { sessionId: bKey }),
    };
    STEP("pids_after", again);
    check("pid_stable", again.a === pidA && again.b === pidB);

    // 新內容真的 render（不是白畫面）
    await new Promise((r) => setTimeout(r, 1500));
    const fresh = (await listTargets()).find((t) => t.url.includes(`sessionId=${aKey}`));
    if (fresh) {
      const f = await connect(fresh.webSocketDebuggerUrl);
      await new Promise((r) => setTimeout(r, 1200));
      const htmlLen = await f.evaluate("document.body.innerHTML.length");
      STEP("a_window_html_len", htmlLen);
      check("a_window_rendered", htmlLen > 5000);
      f.ws.close();
    }
    d.ws.close();
  } finally {
    await s.invoke("dock_session", { sessionId: aKey }).catch(() => {});
    await new Promise((r) => setTimeout(r, 1200));
    await s.invoke("rpc_close_session", { sessionId: aKey }).catch(() => {});
    await s.invoke("rpc_close_session", { sessionId: bKey }).catch(() => {});
    s.ws.close();
  }
  if (!pass) process.exitCode = 1;
}

// ── 拖曳預覽亮框：emit `handoff://preview`，目標視窗（且只有自己）該亮該熄
async function cmdPreview() {
  const s = await session();
  const hostKey = `prev-host-${Date.now()}`;
  const dragKey = `prev-drag-${Date.now()}`;
  const banner = "[data-handoff-indicator]";
  let pass = true;
  const check = (label, ok) => {
    STEP(label, ok ? "PASS" : "FAIL");
    if (!ok) pass = false;
  };
  const emitPreview = (targetSessionId, inside) =>
    s
      .invoke("plugin:event|emit", {
        event: "handoff://preview",
        payload: { sessionId: dragKey, targetSessionId, inside },
      })
      .catch(() => {});

  await s.invoke("rpc_open_session", { sessionId: hostKey, cwd: CWD, tier: "readonly" });
  await s.invoke("rpc_open_session", { sessionId: dragKey, cwd: CWD, tier: "readonly" });

  try {
    await s.invoke("detach_session", { sessionId: hostKey });
    await new Promise((r) => setTimeout(r, 3500));
    const det = (await listTargets()).find((t) => t.url.includes(`sessionId=${hostKey}`));
    check("target_window_open", Boolean(det));
    if (!det) return;

    const d = await connect(det.webSocketDebuggerUrl);
    await new Promise((r) => setTimeout(r, 800));
    const has = () => d.evaluate(`!!document.querySelector(${JSON.stringify(banner)})`);
    check("preview_hidden_initially", (await has()) === false);

    await emitPreview(hostKey, true);
    await new Promise((r) => setTimeout(r, 700));
    check("preview_shown", (await has()) === true);

    await emitPreview(hostKey, false);
    await new Promise((r) => setTimeout(r, 700));
    check("preview_cleared", (await has()) === false);

    // 目標不是它就不該亮（廣播是給所有 webview 的）
    await emitPreview("someone-else", true);
    await new Promise((r) => setTimeout(r, 600));
    check("preview_ignores_other_target", (await has()) === false);

    d.ws.close();
  } finally {
    await s.invoke("dock_session", { sessionId: hostKey }).catch(() => {});
    await new Promise((r) => setTimeout(r, 1200));
    await s.invoke("rpc_close_session", { sessionId: hostKey }).catch(() => {});
    await s.invoke("rpc_close_session", { sessionId: dragKey }).catch(() => {});
    s.ws.close();
  }
  if (!pass) process.exitCode = 1;
}

async function cmdDockAll() {
  const s = await session();
  const list = await s.invoke("list_detached");
  STEP("dockall:found", list);
  for (const d of list) {
    try {
      await s.invoke("dock_session", { sessionId: d.sessionId });
      STEP(`dock ${d.sessionId}`, "ok");
    } catch (e) {
      STEP(`dock ${d.sessionId}:FAIL`, String(e));
    }
  }
  STEP("after", await s.invoke("list_detached"));
  s.ws.close();
}

const { positionals } = parseArgs({ allowPositionals: true });
const cmd = positionals[0] ?? "state";
const table = {
  state: cmdState,
  smoke: cmdSmoke,
  ui: cmdUi,
  geometry: cmdGeometry,
  switch: cmdSwitch,
  handoff: cmdHandoff,
  preview: cmdPreview,
  dockall: cmdDockAll,
};
const fn = table[cmd];
if (!fn) {
  console.error(`不認識的指令：${cmd}（可用：${Object.keys(table).join(" / ")}）`);
  process.exit(2);
}
await fn();
