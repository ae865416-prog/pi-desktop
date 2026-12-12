// 分頁獨立視窗（detach／dock）驗收探針 —— **全程後台**，不碰你的滑鼠、不搶焦點
//
// 前提：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 npx tauri dev`
//
// 用法：
//   node scripts/detach-probe.mjs state      目前 tabs／ghosts／active／pool／list_detached
//   node scripts/detach-probe.mjs prepare [--tabs 2]   確保有 N 顆跑起來的分頁
//   node scripts/detach-probe.mjs smoke      外移→收回，驗 pid 不變（最常用的那條）
//   node scripts/detach-probe.mjs instant    拖曳越線「不放開就外移」（CDP 合成事件）
//   node scripts/detach-probe.mjs preview    主視窗的綠色停靠框渲染得出／熄得掉（emit 事件）
//   node scripts/detach-probe.mjs dockall    把現在所有獨立視窗收回（清場用）
//
// 全部走 CDP `Runtime.evaluate` ＋ `invoke`，**不會呼叫 SetCursorPos／mouse_event**。
//
// ⚠ 只有「游標真的進熱區」這件事沒辦法後台模擬（Rust 讀的是 `GetCursorPos` 的真實游標）：
//    那條由 `cargo test --lib windows::` 的 `cursor_in_zone`／`is_dragging_window` 單元測試
//    釘住行為，手感請人工拖 3 秒確認。腳本不會替你動滑鼠。
import { execFileSync } from "node:child_process";

const BASE = "http://127.0.0.1:9222";
const WORKSPACE = process.env.PI_DESKTOP_WORKSPACE ?? "D:\\Deepseek Projects\\pi desktop";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ── CDP ────────────────────────────────────────────────────────────────────
async function targets() {
  return await (await fetch(`${BASE}/json/list`)).json();
}

const isMain = (t) => t.type === "page" && !t.url.includes("detached=1");

/** 對某個 webview 開一條 CDP 連線（用完要 close） */
async function connect(find) {
  const target = (await targets()).find(find);
  if (!target) return null;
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
  const call = (method, params = {}) =>
    new Promise((resolve) => {
      const id = nextId++;
      pending.set(id, resolve);
      ws.send(JSON.stringify({ id, method, params }));
    });
  return {
    target,
    evaluate: async (expression) => {
      const res = await call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (res.result?.exceptionDetails) {
        const detail = res.result.exceptionDetails;
        throw new Error(detail.exception?.description ?? detail.text ?? "evaluate failed");
      }
      return res.result?.result?.value;
    },
    close: () => ws.close(),
  };
}

const mainPage = () => connect(isMain);
const json = (value) => JSON.parse(value);

/** 唯讀的視窗矩形（標題完全相等才命中）；不用時就不要呼叫，它會叫 powershell */
function windowRect(title) {
  const line = execFileSync(
    "pwsh",
    ["-NoProfile", "-File", "scripts/win-probe.ps1", "-Action", "rects", "-Title", title],
    { encoding: "utf8" },
  ).trim();
  const [hwnd, rect] = line.split("|");
  const [x, y, w, h] = rect.split(",").map(Number);
  return { hwnd: Number(hwnd), x, y, w, h };
}

// ── 共用狀態 ───────────────────────────────────────────────────────────────
async function readState() {
  const main = await mainPage();
  if (!main) throw new Error(`連不上 ${BASE}：dev app 沒開或沒帶 --remote-debugging-port=9222`);
  try {
    const raw = await main.evaluate(`(async () => JSON.stringify({
      tabs: window.__pi.sessions.openSessions.map((s) => ({ key: s.key, pid: s.pid, running: s.running, opened: s.opened })),
      ghosts: window.__pi.sessions.detachedIds,
      active: window.__pi.sessions.activeId,
      all: window.__pi.sessions.all.map((s) => s.key),
      pool: (await window.__TAURI_INTERNALS__.invoke("rpc_pool_status")).map((p) => ({ id: p.sessionId, pid: p.pid, alive: p.alive })),
      detached: await window.__TAURI_INTERNALS__.invoke("list_detached"),
    }))()`);
    return json(raw);
  } finally {
    main.close();
  }
}

/** 等某個條件成立；回傳耗時 ms，逾時回 -1 */
async function waitFor(check, timeoutMs = 3000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    if (await check()) return Date.now() - start;
    await sleep(40);
  }
  return -1;
}

const ghostsNow = async () => (await readState()).ghosts;

// ── 動作 ───────────────────────────────────────────────────────────────────
async function prepare(tabCount = 2) {
  const main = await mainPage();
  try {
    const raw = await main.evaluate(`(async () => {
      await window.__pi.rpc.start(${JSON.stringify(WORKSPACE)});
      await new Promise((r) => setTimeout(r, 2500));
      let guard = 0;
      while (window.__pi.sessions.openSessions.filter((s) => s.running).length < ${tabCount} && guard++ < 6) {
        const store = window.__pi.sessions.openNewIn(${JSON.stringify(WORKSPACE)});
        if (!store) break;
        await store.start(${JSON.stringify(WORKSPACE)});
        await new Promise((r) => setTimeout(r, 1500));
      }
      return JSON.stringify(window.__pi.sessions.openSessions.map((s) => ({ key: s.key, pid: s.pid, running: s.running })));
    })()`);
    return json(raw);
  } finally {
    main.close();
  }
}

async function dockAll() {
  const stuck = (await readState()).ghosts;
  if (!stuck.length) return [];
  const main = await mainPage();
  try {
    for (const id of stuck) {
      await main.evaluate(
        `window.__TAURI_INTERNALS__.invoke("dock_session", { sessionId: ${JSON.stringify(id)} })`,
      );
      await sleep(250);
    }
  } finally {
    main.close();
  }
  await waitFor(async () => (await ghostsNow()).length === 0, 2500);
  return stuck;
}

async function smoke() {
  const tabsReady = await prepare(2);
  console.log("tabs:", JSON.stringify(tabsReady));
  const main = await mainPage();
  let detached, key, pid, detachedOk;
  try {
    detached = json(
      await main.evaluate(`(async () => {
        const store = window.__pi.sessions.openSessions.filter((s) => s.running).at(-1);
        const before = store.pid;
        const ok = await window.__pi.sessions.detachToWindow(store.key);
        await new Promise((r) => setTimeout(r, 2000));
        return JSON.stringify({ key: store.key, pid: before, detachedOk: ok, ghosts: window.__pi.sessions.detachedIds });
      })()`),
    );
  } finally {
    main.close();
  }
  ({ key, pid, detachedOk } = detached);
  if (!key) throw new Error("沒有跑起來的分頁可以外移");
  console.log("detach:", key, "ok:", detachedOk, "pid:", pid);

  const ghostWait = await waitFor(async () => (await ghostsNow()).includes(key));
  console.log("ghost 出現:", ghostWait, "ms");
  const pidAfterDetach = (await readState()).pool.find((p) => p.id === key)?.pid;
  console.log("detach 後 pid:", pidAfterDetach, pidAfterDetach === pid ? "（不變 ✓）" : "（變了 ✗）");

  const m2 = await mainPage();
  try {
    await m2.evaluate(`window.__TAURI_INTERNALS__.invoke("dock_session", { sessionId: ${JSON.stringify(key)} })`);
  } finally {
    m2.close();
  }
  const dockWait = await waitFor(async () => !(await ghostsNow()).includes(key));
  const after = await readState();
  const pidAfterDock = after.pool.find((p) => p.id === key)?.pid;
  console.log("dock:", dockWait, "ms；pid:", pidAfterDock, pidAfterDock === pid ? "（不變 ✓）" : "（變了 ✗）");
  console.log("targets:", (await targets()).filter((t) => t.type === "page").map((t) => t.url).join(" | "));
  return pidAfterDock === pid && dockWait >= 0;
}

async function instant() {
  await prepare(2);
  const main = await mainPage();
  let result;
  try {
    const raw = await main.evaluate(`(async () => {
      const idx = window.__pi.sessions.openSessions.findIndex((s) => s.running);
      if (idx < 0) return JSON.stringify({ error: "沒有跑起來的分頁（先 prepare）" });
      const tab = document.querySelector('[data-tab-index="' + idx + '"]');
      if (!tab) return JSON.stringify({ error: "找不到分頁元素" });
      const r = tab.getBoundingClientRect();
      const key = window.__pi.sessions.openSessions[idx].key;
      const pid = window.__pi.sessions.openSessions[idx].pid;
      const opts = (x, y) => ({ bubbles: true, cancelable: true, button: 0, buttons: 1, clientX: x, clientY: y, screenX: x + 400, screenY: y + 260, pointerId: 31, pointerType: "mouse", isPrimary: true });
      tab.dispatchEvent(new PointerEvent("pointerdown", opts(r.left + 10, r.top + 10)));
      window.dispatchEvent(new PointerEvent("pointermove", opts(r.left + 30, r.top + 20)));
      await new Promise((res) => setTimeout(res, 80));
      // 越線（28px）→ 應該在「還沒 pointerup」就外移
      window.dispatchEvent(new PointerEvent("pointermove", opts(r.left + 30, r.top + 60)));
      await new Promise((res) => setTimeout(res, 1500));
      return JSON.stringify({ key, pid, ghosts: window.__pi.sessions.detachedIds, tabs: window.__pi.sessions.openSessions.map((s) => s.key) });
    })()`);
    result = json(raw);
  } finally {
    main.close();
  }
  if (result.error) throw new Error(result.error);
  const target = (await targets()).find((t) => t.url.includes(`sessionId=${result.key}`));
  const live = (await readState()).pool.find((p) => p.id === result.key)?.pid;
  console.log("key:", result.key, "ghosts:", JSON.stringify(result.ghosts));
  console.log("還沒放開就出現獨立視窗:", Boolean(target), target ? target.url : "（沒有 ✗）");
  console.log("pid:", live, live === result.pid ? "（不變 ✓）" : "（變了 ✗）");
  return Boolean(target) && live === result.pid;
}

/**
 * 綠色停靠框的渲染驗收。
 *
 * 這是**只驗 UI**：直接 emit `dock://preview` 給主視窗，確認框會亮、會熄。
 * 真正的觸發（游標進熱區）由 Rust 單元測試 + 人工手感涵蓋，這裡不碰滑鼠。
 */
async function preview() {
  const state = await readState();
  let key = state.ghosts[0];
  if (!key) {
    const main = await mainPage();
    try {
      await main.evaluate(`(async () => {
        const store = window.__pi.sessions.openSessions.filter((s) => s.running).at(-1);
        if (!store) return false;
        await window.__pi.sessions.detachToWindow(store.key);
        return true;
      })()`);
    } finally {
      main.close();
    }
    await sleep(1500);
    key = (await readState()).ghosts[0];
  }
  if (!key) throw new Error("沒有獨立視窗可以測（先 prepare／smoke）");

  const main = await mainPage();
  try {
    const hasSlot = async () => (await main.evaluate(`document.body.innerText.includes("放開以合併回分頁")`)) === true;
    const emit = (inside) =>
      main.evaluate(
        `window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "dock://preview", payload: { sessionId: ${JSON.stringify(key)}, inside: ${inside} } })`,
      );
    await emit(true);
    const on = await waitFor(hasSlot, 1500);
    await emit(false);
    const off = await waitFor(async () => !(await hasSlot()), 1500);
    const stillDetached = (await readState()).ghosts.includes(key);
    console.log("detached:", key);
    console.log("綠框亮:", on, "ms；熄:", off, "ms；只亮框不會合併:", stillDetached);
    // 順便量一下主視窗與這顆獨立視窗的幾何（只讀，不動任何視窗）
    const mainRect = windowRect("Pi desktop");
    const detRect = windowRect(`Pi desktop — ${key}`);
    console.log("main:", JSON.stringify(mainRect), "| detached:", JSON.stringify(detRect));
    return on >= 0 && off >= 0 && stillDetached;
  } finally {
    main.close();
  }
}

// ── main ───────────────────────────────────────────────────────────────────
const command = process.argv[2] ?? "state";
const argFor = (name, fallback) => {
  const index = process.argv.indexOf(name);
  return index > 0 ? process.argv[index + 1] : fallback;
};

let ok = true;
switch (command) {
  case "state": {
    console.log(JSON.stringify(await readState(), null, 1));
    break;
  }
  case "prepare": {
    console.log("tabs:", JSON.stringify(await prepare(Number(argFor("--tabs", "2")))));
    break;
  }
  case "smoke": {
    ok = await smoke();
    break;
  }
  case "instant": {
    ok = await instant();
    break;
  }
  case "preview": {
    ok = await preview();
    break;
  }
  case "dockall": {
    const docked = await dockAll();
    console.log(docked.length ? `收回: ${docked.join(", ")}` : "沒有獨立視窗要收");
    break;
  }
  default:
    console.error(`未知指令：${command}（state／prepare／smoke／instant／preview／dockall）`);
    process.exit(2);
}

if (!ok) {
  console.error("驗收失敗");
  process.exit(1);
}
console.log("OK");
