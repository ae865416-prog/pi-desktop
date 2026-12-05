// 用真的 pi 跑 gate extension（ADR-0009 驗收門檻）：node scripts/check-gate.mjs <readonly|confirm|full> <prompt> [自動回覆選項]
// 自行補好這幾個環境變數：
//   PI_DESKTOP_PI_BIN      pi 執行檔（如 %USERPROFILE%\.bun\bin\pi.exe）
//   PI_DESKTOP_GATE        這個 repo 的 extensions/pi-desktop-gate.ts
//   PI_DESKTOP_WORKSPACE   拿來當工作區的資料夾
//   PI_DESKTOP_GATE_FILE   gate.json 要寫到哪（會自動建立目錄）
import { spawn } from "node:child_process";
import { writeFileSync, mkdirSync } from "node:fs";

const [, , tier = "readonly", prompt = "", autoAnswer = ""] = process.argv;
const cwd = process.env.PI_DESKTOP_WORKSPACE;
const gateFile = process.env.PI_DESKTOP_GATE_FILE;
mkdirSync(gateFile.replace(/[\\/][^\\/]+$/, ""), { recursive: true });
writeFileSync(gateFile, JSON.stringify({ tier }));

const args = ["--mode", "rpc", "-e", process.env.PI_DESKTOP_GATE, "--no-session"];
if (tier === "readonly" && process.env.GATE_TEST_TOOLS === "1") args.push("--tools", "read");
const child = spawn(process.env.PI_DESKTOP_PI_BIN, args, {
  cwd,
  env: process.env,
  stdio: ["pipe", "pipe", "pipe"],
});

let buf = "";
const send = (obj) => child.stdin.write(JSON.stringify(obj) + "\n");
const log = [];
let asked = 0;

child.stdout.on("data", (chunk) => {
  buf += chunk.toString("utf8");
  let idx;
  while ((idx = buf.indexOf("\n")) >= 0) {
    const line = buf.slice(0, idx).replace(/\r$/, "");
    buf = buf.slice(idx + 1);
    if (!line.trim()) continue;
    let rec;
    try {
      rec = JSON.parse(line);
    } catch {
      continue;
    }
    if (rec.type === "extension_ui_request") {
      if (rec.method === "select" || rec.method === "confirm") {
        asked += 1;
        log.push(`ASK ${rec.method}: ${String(rec.title ?? "").split("\n")[0]} | options=${(rec.options ?? []).join("/")} | timeout=${rec.timeout}`);
        if (rec.method === "select") {
          send({ type: "extension_ui_response", id: rec.id, value: autoAnswer });
        } else {
          send({ type: "extension_ui_response", id: rec.id, confirmed: autoAnswer === "yes" });
        }
      }
      continue;
    }
    if (rec.type === "tool_execution_start") log.push(`TOOL_START ${rec.toolName}`);
    if (rec.type === "tool_execution_end") log.push(`TOOL_END ${rec.toolName} isError=${rec.isError}`);
    if (rec.type === "message_end" && rec.message?.role === "assistant") {
      const text = (rec.message.content ?? []).filter((b) => b.type === "text").map((b) => b.text).join("");
      if (text.trim()) log.push(`ASSISTANT ${text.trim().slice(0, 200).replace(/\n/g, " ")}`);
    }
    if (rec.type === "agent_settled") {
      console.log(log.join("\n"));
      console.log(`ASKED=${asked}`);
      child.kill();
      process.exit(0);
    }
  }
});
child.stderr.on("data", (c) => {
  const s = c.toString("utf8").trim();
  if (s) log.push(`STDERR ${s.split("\n")[0].slice(0, 160)}`);
});
send({ id: "1", type: "prompt", message: prompt });
setTimeout(() => {
  console.log(log.join("\n"));
  console.log(`ASKED=${asked} TIMEOUT`);
  child.kill();
  process.exit(1);
}, 120_000);
