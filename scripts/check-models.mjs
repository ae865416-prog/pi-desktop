// 用真的 pi 驗模型／思考強度三段命令（HANDOFF 第 2 項）：node scripts/check-models.mjs [level]
//   PI_DESKTOP_PI_BIN   pi 執行檔（如 %USERPROFILE%\.bun\bin\pi.exe）
// 依序打 get_state → get_available_models → get_available_thinking_levels → set_thinking_level → get_state，
// 把關鍵欄位印出來，確認前端 rpc.svelte.ts 的解析對得上。
import { spawn } from "node:child_process";

const level = process.argv[2] ?? "low";
const bin = process.env.PI_DESKTOP_PI_BIN;
if (!bin) {
  console.error("缺少 PI_DESKTOP_PI_BIN");
  process.exit(2);
}

const child = spawn(bin, ["--mode", "rpc", "--no-session"], {
  cwd: process.cwd(),
  env: process.env,
  stdio: ["pipe", "pipe", "pipe"],
});

let buf = "";
const send = (obj) => child.stdin.write(JSON.stringify(obj) + "\n");
let failed = 0;
const out = [];

const timer = setTimeout(() => {
  console.error("TIMEOUT 30s");
  child.kill();
  process.exit(1);
}, 30_000);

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
    if (rec.type !== "response") continue;
    const data = rec.data ?? {};
    if (rec.command === "get_state") {
      const model = data.model ?? {};
      out.push(`get_state: model=${model.provider}/${model.id} name=${model.name} thinkingLevel=${data.thinkingLevel}`);
    } else if (rec.command === "get_available_models") {
      const models = data.models ?? [];
      out.push(`get_available_models: ${models.length} 支`);
      for (const m of models.slice(0, 6)) out.push(`  - ${m.provider}/${m.id} reasoning=${m.reasoning} ctx=${m.contextWindow}`);
    } else if (rec.command === "get_available_thinking_levels") {
      out.push(`get_available_thinking_levels: ${(data.levels ?? []).join("/")}`);
    } else if (rec.command === "set_thinking_level") {
      out.push(`set_thinking_level(${level}): success=${rec.success}`);
    }
    if (rec.success === false) {
      failed += 1;
      out.push(`FAIL ${rec.command}: ${rec.error ?? rec.message ?? "unknown"}`);
    }
    if (rec.command === "set_thinking_level") {
      // 再抓一次 get_state 確認真的生效
      send({ type: "get_state" });
      setTimeout(() => {
        clearTimeout(timer);
        console.log(out.join("\n"));
        console.log(failed ? `EXIT 1（${failed} 個失敗）` : "EXIT 0");
        child.kill();
        process.exit(failed ? 1 : 0);
      }, 400);
    }
  }
});

send({ type: "get_state" });
send({ type: "get_available_models" });
send({ type: "get_available_thinking_levels" });
send({ type: "set_thinking_level", level });
