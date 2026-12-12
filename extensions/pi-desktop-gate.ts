/**
 * pi-desktop gate extension（ADR-0003 / ADR-0009）
 *
 * 由 GUI 用 `pi -e <this file>` 逐進程掛載，不做全域安裝。
 * 四段權限由 gate.json 決定（GUI 每次 tool_call 前寫入）：
 *   readonly     → 只准唯讀工具
 *   confirm      → 寫入／危險 bash 要使用者確認（30 秒沒回自動拒絕，fail-closed）
 *   full         → 不彈窗，直接放行（但路徑仍限在工作區內）
 *   unrestricted → 完全不管，跟 pi 自己的預設一樣（連路徑都不限制）
 * 前三段共用：路徑 canonicalize 後不在工作區 → 一律 block。
 *
 * 環境變數：
 *   PI_DESKTOP_WORKSPACE  工作區絕對路徑
 *   PI_DESKTOP_GATE_FILE  gate.json 路徑（內容：{ "tier": "readonly"|… }）
 *   PI_DESKTOP_RUNTIME_FILE 執行期快照路徑（每顆會話一份；沒給就用 gate 檔隔壁）
 */
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { readFileSync, realpathSync, statSync, writeFileSync } from "node:fs";
import { isAbsolute, resolve } from "node:path";

type Tier = "readonly" | "confirm" | "full" | "unrestricted";

const WORKSPACE = process.env.PI_DESKTOP_WORKSPACE ?? "";
const GATE_FILE = process.env.PI_DESKTOP_GATE_FILE ?? "";
/** 快照檔：Rust 會指定「每顆會話自己的那份」，避免多顆並行互相蓋掉 */
const RUNTIME_FILE = process.env.PI_DESKTOP_RUNTIME_FILE ?? "";

/** 唯讀模式放行的工具（其他一律拒絕） */
const READ_ONLY_TOOLS = new Set([
  "read",
  "ls",
  "grep",
  "find",
  "glob",
  "search",
  "search_context",
  "acp_status",
  "acp_cache",
  "web_access",
  "resolve-library-id",
  "query-docs",
  "pstack_transcripts",
  "pstack_status",
  "pstack_memory",
]);

const WRITE_TOOLS = new Set(["write", "edit"]);
const PATH_TOOLS = new Set(["read", "write", "edit", "ls", "grep", "find", "glob", "search"]);

const DANGEROUS_BASH: RegExp[] = [
  /\brm\s+(-[a-z]*[rf][a-z]*\s+)+/i,
  /\bdel\s+\/[fqs]/i,
  /\brd\s+\/s/i,
  /\bremove-item\b[^\n]*-recurse/i,
  /\bgit\s+reset\s+--hard\b/i,
  /\bgit\s+clean\s+-[a-z]*f/i,
  /\bgit\s+push\b[^\n]*--force/i,
  /\bmkfs\b|\bdiskpart\b|\bformat\s+[a-z]:/i,
  /\bshutdown\b|\breboot\b/i,
  /\bnpm\s+publish\b/i,
  /\bcurl\b[^\n]*\|\s*(ba)?sh\b/i,
  /\bwget\b[^\n]*\|\s*(ba)?sh\b/i,
  />\s*\/dev\/sd[a-z]/i,
];

let cachedTier: { tier: Tier; mtimeMs: number } | null = null;

function readTier(): Tier {
  if (!GATE_FILE) return "confirm";
  try {
    const stat = statSync(GATE_FILE);
    if (cachedTier && cachedTier.mtimeMs === stat.mtimeMs) return cachedTier.tier;
    const raw = JSON.parse(readFileSync(GATE_FILE, "utf8")) as { tier?: string };
    const tier =
      raw.tier === "readonly" || raw.tier === "full" || raw.tier === "unrestricted"
        ? raw.tier
        : "confirm";
    cachedTier = { tier, mtimeMs: stat.mtimeMs };
    return tier;
  } catch {
    // 讀不到就 fail-closed
    return "confirm";
  }
}

function normalize(path: string): string {
  return path.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

function absolute(path: string): string {
  const abs = isAbsolute(path) ? path : resolve(WORKSPACE || process.cwd(), path);
  try {
    return realpathSync.native(abs);
  } catch {
    // 檔案還不存在（write）時 realpath 會失敗，只能正規化字串
    return resolve(abs);
  }
}

function insideWorkspace(path: string): boolean {
  if (!WORKSPACE) return false;
  const root = normalize(absolute(WORKSPACE));
  const target = normalize(absolute(path));
  return target === root || target.startsWith(`${root}/`);
}

function extractPath(input: unknown): string | null {
  if (!input || typeof input !== "object") return null;
  const record = input as Record<string, unknown>;
  for (const key of ["path", "file_path", "filePath", "dir", "pattern"]) {
    const value = record[key];
    if (typeof value === "string" && value.trim() && key !== "pattern") return value;
  }
  return null;
}

function isDangerousBash(input: unknown): boolean {
  if (!input || typeof input !== "object") return false;
  const command = (input as Record<string, unknown>).command;
  if (typeof command !== "string") return false;
  return DANGEROUS_BASH.some((pattern) => pattern.test(command));
}

/** 單一 tool call 的判定結果 */
type Verdict = { block: true; reason: string } | null;

export default function (pi: ExtensionAPI) {
  // 「本會話都允許某個工具」的白名單，只在記憶體裡
  const allowedThisSession = new Set<string>();

  /**
   * 把「這次 runtime 真的載入了哪些工具」寫成快照給 GUI 讀。
   *
   * 為什麼不讓 GUI 自己掃原始碼就好：掃原始碼只看得出「擴展原始碼裡寫了什麼」，
   * 看不出這支擴展有沒有被 `settings.packages` 的 `-src/index.ts` 關掉，也抓不到
   * 執行期才註冊或 Proxy 包出來的工具（`ctx_*`、`web_search`）。只有 pi 自己知道。
   *
   * 寫在 `gate.json` 隔壁（`runtime-tools.json`），或者 `PI_DESKTOP_RUNTIME_FILE`
   * 指定的位置（多工作區並行時一顆會話一份）。GUI 讀不到就退回去用靜態掃描。
   */
  function writeRuntimeTools(): void {
    if (!GATE_FILE) return;
    try {
      const tools = pi.getAllTools().map((tool) => ({
        name: tool.name,
        exposure: tool.exposure ?? "direct",
        source: tool.sourceInfo?.id ?? tool.sourceInfo?.kind ?? null,
        // GUI 工具頁的「執行期」區塊拿它顯示說明：`ctx_*` 這種靜態掃不到的
        // 只有這裡能拿到人話（沒有的話也不影響功能）
        description: tool.description ?? null,
      }));
      const payload = {
        writtenAt: new Date().toISOString(),
        workspace: WORKSPACE || null,
        active: pi.getActiveTools(),
        tools,
      };
      const target = RUNTIME_FILE || resolve(GATE_FILE, "..", "runtime-tools.json");
      writeFileSync(target, JSON.stringify(payload, null, 1), "utf8");
    } catch {
      // 快照寫失敗不該擋住任何事：GUI 那邊會繼續用靜態清單
    }
  }

  // 每次啟動／重載／換會話都重寫一份（工具集是那時候定案的）
  pi.on("session_start", () => {
    writeRuntimeTools();
  });

  // 每輪開始／結束各寫一次：`active` 會隨 `setActiveTools`、擴展中途註冊、開關切換
  // 而變；只寫 `turn_end` 的話，GUI 在使用者送出後的整輪過程都會看到舊狀態。
  pi.on("agent_start", () => {
    writeRuntimeTools();
  });

  pi.on("agent_settled", () => {
    writeRuntimeTools();
  });

  // 每輪結束再寫一次：工具集雖然只在啟動時定案，但 `active` 會隨 `setActiveTools`／
  // 擴展中途註冊／開關切換而變。不每輪寫，GUI 就會一直看到啟動那一刻的舊狀態。
  pi.on("turn_end", () => {
    writeRuntimeTools();
  });

  pi.on("tool_call", async (event, ctx) => {
    const tool = event.toolName;
    const tier = readTier();
    const input = event.input;

    // 0) 完全權限：跟 pi 自己的預設一樣，連工作區閘門都不套
    if (tier === "unrestricted") return;

    // 1) 路徑閘門：其他三段都套用
    if (PATH_TOOLS.has(tool)) {
      const target = extractPath(input);
      if (target && !insideWorkspace(target)) {
        ctx.ui.notify(`已阻擋 ${tool}：路徑不在工作區`, "warning");
        return {
          block: true,
          reason: `[pi-desktop] 路徑不在工作區，已拒絕：${target}`,
        } satisfies Verdict;
      }
    }

    // 2) 唯讀模式
    if (tier === "readonly") {
      if (!READ_ONLY_TOOLS.has(tool)) {
        ctx.ui.notify(`唯讀模式阻擋 ${tool}`, "warning");
        return {
          block: true,
          reason: `[pi-desktop] 目前是「僅可查看」模式，${tool} 已被拒絕。請改為只讀取檔案，或請使用者切換權限。`,
        } satisfies Verdict;
      }
      return;
    }

    // 3) 不彈窗：只受上面的路徑閘門限制
    if (tier === "full") return;

    // 4) confirm：只有危險動作才問
    const dangerous = WRITE_TOOLS.has(tool) || (tool === "bash" && isDangerousBash(input));
    if (!dangerous) return;
    if (allowedThisSession.has(tool)) return;

    const detail = tool === "bash" ? String((input as Record<string, unknown>)?.command ?? "") : "";
    const title = `允許 ${tool} 嗎？`;
    const message = detail ? `${tool}：${detail.slice(0, 300)}` : summaryOf(input);
    let choice: string | undefined;
    try {
      choice = await ctx.ui.select(
        `${title}\n${message}`,
        ["允許一次", `本會話都允許 ${tool}`, "拒絕"],
        { timeout: 30_000 },
      );
    } catch (error) {
      // 失敗一律當拒絕（ADR-0009 fail-closed）
      return {
        block: true,
        reason: `[pi-desktop] 審批流程失敗，已拒絕：${String(error)}`,
      } satisfies Verdict;
    }

    if (choice === "允許一次") return;
    if (choice && choice.includes("本會話都允許")) {
      allowedThisSession.add(tool);
      return;
    }
    const timedOut = choice === undefined;
    ctx.ui.notify(
      timedOut ? `審批逾時，已自動拒絕 ${tool}` : `使用者拒絕 ${tool}`,
      "warning",
    );
    return {
      block: true,
      reason: timedOut
        ? "[pi-desktop] 審批逾時，已自動拒絕"
        : "[pi-desktop] 使用者拒絕了這個動作",
    } satisfies Verdict;
  });
}

function summaryOf(input: unknown): string {
  if (!input || typeof input !== "object") return "";
  const record = input as Record<string, unknown>;
  const path = extractPath(record);
  const text = JSON.stringify(record);
  return path ? `${path}` : text.slice(0, 300);
}
