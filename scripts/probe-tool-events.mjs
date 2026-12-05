// 探針：真的跑一次 pi，把 write / edit / read 的 tool_execution_start.args 與
// tool_execution_end.result 抓下來，確認右欄 diff 要吃的欄位（尤其 edit 的 details）。
//   PI_DESKTOP_PI_BIN=... node scripts/probe-tool-events.mjs
// 產出：scripts/.probe-tool-events.json（不進版控）
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const bin = process.env.PI_DESKTOP_PI_BIN;
if (!bin) {
  console.error("缺少 PI_DESKTOP_PI_BIN");
  process.exit(2);
}

const workspace = join(tmpdir(), `pi-tool-probe-${Date.now()}`);
mkdirSync(workspace, { recursive: true });

const child = spawn(bin, ["--mode", "rpc", "--no-session"], {
  cwd: workspace,
  env: process.env,
  stdio: ["pipe", "pipe", "pipe"],
});

const send = (obj) => child.stdin.write(JSON.stringify(obj) + "\n");
const clipped = (value, max = 3000) => {
  const text = JSON.stringify(value) ?? "undefined";
  return text.length > max ? `${text.slice(0, max)}…(${text.length} chars)` : text;
};

let buf = "";
let done = false;
const collected = [];
const timer = setTimeout(() => finish("TIMEOUT 180s", 1), 180_000);

function finish(note, code) {
  if (done) return;
  done = true;
  clearTimeout(timer);
  const outPath = join(import.meta.dirname, ".probe-tool-events.json");
  writeFileSync(outPath, JSON.stringify(collected, null, 2), "utf8");
  for (const entry of collected) {
    console.log(`\n### ${entry.event} ${entry.toolName} ${entry.toolCallId ?? ""}`);
    console.log(`  start.args: ${clipped(entry.args)}`);
    if (entry.result !== undefined) console.log(`  end.result: ${clipped(entry.result, 6000)}`);
    if (entry.isError !== undefined) console.log(`  isError: ${entry.isError}`);
    if (entry.fileOnDisk !== undefined) console.log(`  fileOnDisk: ${JSON.stringify(entry.fileOnDisk)}`);
  }
  console.log(`\n${note}`);
  console.log(`workspace: ${workspace}`);
  console.log(`dumped: ${outPath}`);
  child.kill();
  process.exit(code);
}

child.stderr.on("data", (chunk) => process.stderr.write(chunk));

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
    if (rec.type === "tool_execution_start") {
      collected.push({
        event: "start",
        toolName: rec.toolName,
        toolCallId: rec.toolCallId,
        args: rec.args,
      });
    } else if (rec.type === "tool_execution_end") {
      const name = rec.toolName;
      const args = collected.findLast((e) => e.toolName === name && e.toolCallId === rec.toolCallId)?.args;
      // 檔案被改完長怎樣，順便看他寫到哪個路徑
      const relPath = args?.path ?? args?.file_path ?? null;
      let fileOnDisk;
      if (relPath) {
        try {
          fileOnDisk = readFileSync(join(workspace, relPath), "utf8").slice(0, 500);
        } catch (error) {
          fileOnDisk = `(讀不到：${error.code ?? error})`;
        }
      }
      collected.push({
        event: "end",
        toolName: name,
        toolCallId: rec.toolCallId,
        args,
        result: rec.result,
        isError: rec.isError,
        fileOnDisk,
      });
    } else if (rec.type === "agent_settled") {
      finish("agent_settled（EXIT 0）", 0);
    } else if (rec.type === "response" && rec.success === false) {
      console.error(`FAIL ${rec.command}: ${rec.error ?? rec.message}`);
    }
  }
});

child.on("exit", (code) => finish(`pi exited (${code})`, code === 0 ? 0 : 1));

send({
  type: "prompt",
  message:
    "請依序做三件事，做完就停：1) 建立 a.txt，內容是 hello 2) 把 a.txt 的 hello 改成 hello world 3) 讀一次 a.txt",
});

process.on("exit", () => rmSync(workspace, { recursive: true, force: true }));
