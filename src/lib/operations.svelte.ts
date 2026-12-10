/**
 * 操作紀錄 → 「變更」分頁的資料來源（ADR-0012）。
 *
 * 兩層：`all` 是**逐筆**操作（read／write／edit 一筆一列），`documents` 把它壓成
 * **一檔一列**（同檔只留最新狀態與累計 Diff，read 不算），再按路徑分成
 * `docFiles`（交接／規格文檔）與 `codeFiles`（程式碼與設定）。
 *
 * 資料來源就是 `rpc.items` 裡的 tool 呼叫 —— 不另外快取，因為會話重播、重新載入
 * 靠的就是同一份。
 */
import { invoke } from "@tauri-apps/api/core";

import { patchStat } from "$lib/diff.js";
import { activeSession, proxyFor } from "$lib/active.js";
import type { RpcStore } from "$lib/rpcSession.svelte.js";
import { settings } from "$lib/settings.svelte.js";

export type OpKind = "read" | "write" | "edit";

/** 檔案分類：交接／規格文檔（doc） vs 程式碼與設定（code） */
export type FileCategory = "doc" | "code";
/** 會話結束時這個檔的狀態：A＝新增、M＝修改、D＝被這一輪刪掉 */
export type FileStatus = "added" | "modified" | "deleted";

/** 算文檔的副檔名（不分大小寫） */
const DOC_EXTENSIONS = [".md", ".mdx", ".txt", ".rst"];
/** 走路徑／檔名的關鍵字（不分大小寫） */
const DOC_KEYWORDS = ["docs/", "specs/", "plans/", "handover", "spec", "architecture"];

/** 這個檔算文檔還是程式碼：先看副檔名，再看路徑關鍵字，其餘一律程式碼（含設定檔） */
export function categorizePath(path: string): FileCategory {
  const normalized = path.replace(/\\/g, "/").toLowerCase();
  if (DOC_EXTENSIONS.some((ext) => normalized.endsWith(ext))) return "doc";
  if (DOC_KEYWORDS.some((keyword) => normalized.includes(keyword))) return "doc";
  return "code";
}

export type Operation = {
  /** `item.id` ＋ 多路徑時的序號（同一次工具呼叫讀三個檔＝三筆） */
  id: string;
  kind: OpKind;
  toolName: string;
  /** agent 給的原始路徑（完整路徑，不改寫） */
  path: string;
  /** 這次操作涉及多少位元組的內容（讀＝回傳文字、寫＝寫入內容、編輯＝diff 大小） */
  size: number;
  added: number;
  removed: number;
  /** `edit` 的 patch（右欄 diff 直接吃） */
  patch?: string;
  /** `write` 寫入的內容 */
  content?: string;
  /** `read` 回傳的文字（只留前面一段） */
  text?: string;
  /** 開始時間（ms）；舊會話重播沒有時間就是 null */
  at: number | null;
  /** 這次操作的結果狀態 */
  state: "running" | "done" | "error";
};

/** 一輪下來「交付」的檔案（同一檔多次 write／edit 壓成一筆，只留最新狀態＋累計 Diff） */
export type DocEntry = {
  path: string;
  /** doc＝交接／規格文檔，code＝程式碼與設定 */
  category: FileCategory;
  /** added＝這一輪才建檔，modified＝本來的檔被改，deleted＝本來的檔被這一輪刪掉 */
  status: FileStatus;
  /** 累計新增行數 */
  added: number;
  /** 累計刪除行數 */
  removed: number;
  /** 這個檔被寫／改幾次（讀不算） */
  edits: number;
  /** 最近一次的 patch（內文還沒載回來前先用它畫 diff） */
  patch?: string;
  /** 最近一次動它的時間（ms） */
  at: number | null;
};

/** 讀檔類工具 */
const READ_TOOLS = new Set(["read", "read_file", "view", "cat"]);
/** 整份寫入類 */
const WRITE_TOOLS = new Set(["write", "create", "create_file"]);
/** 局部修改類（有 patch 的都算） */
const EDIT_TOOLS = new Set(["edit", "multi_edit", "multiEdit", "apply_patch", "patch", "str_replace"]);

/** 只留前面這麼多字元：清單一次可能幾十筆，記憶體跟捲動都要顧 */
const MAX_DETAIL_CHARS = 60_000;

function clampText(text: string): string {
  return text.length > MAX_DETAIL_CHARS ? `${text.slice(0, MAX_DETAIL_CHARS)}\n…（只留前面 ${MAX_DETAIL_CHARS} 字）` : text;
}

function byteSize(text: string | undefined): number {
  return text ? text.length : 0;
}

export class OperationsStore {
  /** 這顆會話自己的 runtime（items／cwd 都從它拿） */
  readonly owner: RpcStore;

  constructor(owner: RpcStore) {
    this.owner = owner;
  }

  /**
   * 磁碟上已經不存在的檔（本輪刪掉或改名），鍵是 agent 給的原始路徑。
   *
   * 為什麼需要這個：`read_workspace_file` 對刪掉的檔只會回「os error 2」，
   * 清單上永遠是「未載入」＋一顆看起來像當掉的錯誤訊息。
   */
  #missing = new Set<string>();
  /** `#missing` 裡「HEAD 本來就有這個檔」的那些 —— 這些才是 D，其餘算零淨變更 */
  #deleted = new Set<string>();
  /** 上面兩個是普通 Set（用起來簡單），靠這顆計數器讓 Svelte 知道要重算 */
  #diskVersion = $state(0);

  /** 每一次操作一列，新的在上面 */
  get all(): Operation[] {
    const out: Operation[] = [];
    for (const item of this.owner.items) {
      if (item.role !== "tool") continue;
      const toolName = item.toolName ?? "";
      const patch = item.toolDetails?.patch;
      const content = typeof item.toolArgs?.content === "string" ? item.toolArgs.content : undefined;
      const kind: OpKind | null =
        READ_TOOLS.has(toolName) && !patch
          ? "read"
          : EDIT_TOOLS.has(toolName) || patch
            ? "edit"
            : WRITE_TOOLS.has(toolName) || content
              ? "write"
              : null;
      if (!kind) continue;

      const rawPaths = [
        item.toolArgs?.path,
        item.toolArgs?.file_path,
        ...(Array.isArray(item.toolArgs?.paths) ? (item.toolArgs.paths as unknown[]) : []),
      ];
      const paths = [
        ...new Set(
          rawPaths.filter((candidate): candidate is string => typeof candidate === "string" && !!candidate.trim()),
        ),
      ];
      if (paths.length === 0) continue;

      const stat = patchStat(patch);
      const state = item.toolState ?? "done";
      paths.forEach((path, index) => {
        const size =
          kind === "read"
            ? byteSize(item.text)
            : kind === "write"
              ? byteSize(content)
              : byteSize(patch ?? content);
        // 整份寫入沒有 patch，行數就是它「新增」了多少行
        const writtenLines = content ? content.split("\n").length : 0;
        out.push({
          id: `${item.id}:${index}`,
          kind,
          toolName,
          path,
          size,
          added: stat?.added ?? (kind === "write" ? writtenLines : 0),
          removed: stat?.removed ?? 0,
          patch,
          content: kind === "write" && content ? clampText(content) : undefined,
          text: kind === "read" && item.text ? clampText(item.text) : undefined,
          at: item.startedAt ?? null,
          state,
        });
      });
    }
    return out.reverse();
  }

  /** 篩選 chips 的數字（全部／寫入／編輯／讀取都是筆數） */
  get counts(): Record<OpKind | "all", number> {
    const counts: Record<OpKind | "all", number> = { all: 0, write: 0, edit: 0, read: 0 };
    for (const op of this.all) {
      counts.all += 1;
      counts[op.kind] += 1;
    }
    return counts;
  }

  /** 動過的**檔案**數（跟操作筆數是兩件事） */
  get fileCount(): number {
    return new Set(this.all.map((op) => op.path)).size;
  }

  /**
   * 整輪會話**交付**的檔案：寫入／編輯過的才算（讀取不算），同一檔多次操作壓成一筆，
   * 只留最新狀態（A／M）與累計 Diff。
   */
  get documents(): DocEntry[] {
    // 磁碟狀態變了也要重算（`#missing` 本身不是 $state）
    void this.#diskVersion;
    const map = new Map<string, DocEntry>();
    // `all` 是新的在上面：第一次遇到就是這個檔最後一次被動
    for (const op of this.all) {
      if (op.kind === "read") continue;
      // 本輪新建又刪掉（HEAD 也沒有）→ 對交付零淨變更，不要留在清單上
      if (this.#missing.has(op.path) && !this.#deleted.has(op.path)) continue;
      const deleted = this.#deleted.has(op.path);
      const existing = map.get(op.path);
      if (!existing) {
        map.set(op.path, {
          path: op.path,
          category: categorizePath(op.path),
          status: deleted ? "deleted" : op.kind === "write" ? "added" : "modified",
          // 被刪掉的檔整份都沒了：操作紀錄的 +N −N 只是它「生前」被改過幾行，
          // 拿去當交付行數會跟 diff 對不起來（點進去是 −整個檔），所以歸零不顯示
          added: deleted ? 0 : op.added,
          removed: deleted ? 0 : op.removed,
          edits: 1,
          patch: op.patch,
          at: op.at,
        });
        continue;
      }
      existing.edits += 1;
      if (!deleted) {
        existing.added += op.added;
        existing.removed += op.removed;
      }
      if (!deleted && op.kind === "write") existing.status = "added";
      if (!existing.patch && op.patch) existing.patch = op.patch;
    }
    return [...map.values()];
  }

  /** 這個檔已經不在磁碟上了 */
  isMissing(path: string): boolean {
    return this.#missing.has(path);
  }

  /** 被這一輪刪掉的既有檔（HEAD 有它、磁碟上沒了） */
  isDeleted(path: string): boolean {
    return this.#deleted.has(path);
  }

  /** 本輪新建又刪掉 → 清單上不該出現 */
  isCancelled(path: string): boolean {
    return this.#missing.has(path) && !this.#deleted.has(path);
  }

  /** 讀檔噴「不存在」時呼叫：先記成 missing，D 與否留給 `refreshDiskState()` 判 */
  markMissing(path: string): void {
    if (this.#missing.has(path)) return;
    this.#missing.add(path);
    this.#diskVersion += 1;
  }

  /** 有 HEAD 證據（git 給了刪除 patch）才升成 D */
  markDeleted(path: string): void {
    this.#missing.add(path);
    if (this.#deleted.has(path)) return;
    this.#deleted.add(path);
    this.#diskVersion += 1;
  }

  /**
   * 重新問一次磁碟：哪些交付檔還在、哪些被刪掉了。
   *
   * 刪掉的那些再問 git：`git_diff` 回得了刪除 patch＝HEAD 本來有它（D），
   * 回空字串＝本輪新建又刪除（`src-tauri/src/git.rs` 的 `on_disk === false` 那條），
   * 兩者分出來才不會把「先建後刪」誤標成 D。
   */
  async refreshDiskState(): Promise<void> {
    const workspace = this.owner.cwd ?? settings.workspace;
    const paths = [...new Set(this.all.filter((op) => op.kind !== "read").map((op) => op.path))];
    if (!workspace || paths.length === 0) {
      this.#diskVersion += 1;
      return;
    }

    let flags: boolean[];
    try {
      flags = await invoke<boolean[]>("workspace_paths_exist", { workspace, paths });
    } catch {
      // 問不到就維持現狀，不要亂把清單刪光
      return;
    }

    const missing = new Set<string>();
    paths.forEach((path, index) => {
      if (!flags[index]) missing.add(path);
    });

    const deleted = new Set<string>();
    await Promise.all(
      [...missing].map(async (path) => {
        try {
          const patch = await invoke<string>("git_diff", { workspace, path });
          if (patch.trim()) deleted.add(path);
        } catch {
          // 不是 repo／檔案本來就沒追蹤 → 當成零淨變更
        }
      }),
    );

    this.#missing = missing;
    this.#deleted = deleted;
    this.#diskVersion += 1;
  }

  /** 只留文檔（交接／規格） */
  get docFiles(): DocEntry[] {
    return this.documents.filter((doc) => doc.category === "doc");
  }

  /** 只留程式碼與設定 */
  get codeFiles(): DocEntry[] {
    return this.documents.filter((doc) => doc.category === "code");
  }

  /** 交付檔案的總計 */
  get docTotals(): { files: number; added: number; removed: number } {
    let added = 0;
    let removed = 0;
    const docs = this.documents;
    for (const doc of docs) {
      added += doc.added;
      removed += doc.removed;
    }
    return { files: docs.length, added, removed };
  }

  byId(id: string): Operation | null {
    return this.all.find((op) => op.id === id) ?? null;
  }

  /** 某個交付檔案的最新一筆（依照路徑對回 A／M 與累計數字） */
  docFor(path: string): DocEntry | null {
    return this.documents.find((doc) => doc.path === path) ?? null;
  }

  /**
   * 某個檔在本次會話留下的 patch（照時間先後，舊的在前）。
   *
   * 為什麼需要這個：`git_diff` 比的是**工作區對 HEAD**，使用者一 commit 完
   * 每個檔都變成「沒有差異」—— 但「這一輪會話改了什麼」不該因為 commit 就消失。
   * 這裡把 `edit` 的 patch 撈回來當備援（`write` 沒有 patch，要自己從內容組）。
   */
  patchesFor(path: string): string[] {
    const patches: string[] = [];
    // `all` 是新的在上面，往回推才是時間順
    for (const op of this.all) {
      if (op.path === path && op.patch && op.kind !== "read") patches.unshift(op.patch);
    }
    return patches;
  }

  /**
   * 工作區對 HEAD 沒差異時的備援 patch（＝用**本會話自己的紀錄**畫 diff）。
   * 1. 有 `edit` 留下的 patch → 依時間串起來（使用者要看的就是「我這一輪改了什麼」）
   * 2. 沒 patch 但有內容 → 整份當成「新增」顯示
   * 兩者都沒有就回 `null`，讓呼叫方自己決定要不要顯示說明。
   */
  sessionPatch(path: string, text: string | null): { patch: string; note: string } | null {
    const patches = this.patchesFor(path);
    if (patches.length > 0) {
      return {
        patch: patches.join("\n"),
        note: `HEAD 已經把這個檔的變更吃掉了（工作區沒有差異），下面是本會話的 ${patches.length} 筆編輯紀錄。`,
      };
    }
    if (text) {
      return {
        patch: fullAddPatch(path, text),
        note: "工作區跟 HEAD 沒有差異（已經 commit 或還沒進版控），這裡把整個檔案當成新增顯示。",
      };
    }
    return null;
  }
}

/** 把整份內容包成一個「全新檔案」的 unified patch（git 對 untracked 檔就是這樣回） */
function fullAddPatch(path: string, text: string): string {
  const lines = text.split("\n");
  if (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
  const body = lines.map((line) => `+${line}`).join("\n");
  return [
    `diff --git a/${path} b/${path}`,
    "new file mode 100644",
    "--- /dev/null",
    `+++ b/${path}`,
    `@@ -0,0 +1,${lines.length} @@`,
    body,
  ].join("\n");
}

/** 目前 active 會話的操作紀錄（切分頁不會互蓋）。 */
export const operations: OperationsStore = proxyFor<OperationsStore>(
  {},
  () => activeSession()?.operations ?? null,
);

/** 清單上一列的顏色代號（編輯 amber、讀取 green、寫入 blue） */
export const OP_TONE: Record<OpKind, { label: string; text: string; dot: string }> = {
  edit: { label: "編輯", text: "text-amber-500", dot: "bg-amber-500" },
  read: { label: "讀取", text: "text-emerald-500", dot: "bg-emerald-500" },
  write: { label: "寫入", text: "text-sky-500", dot: "bg-sky-500" },
};
