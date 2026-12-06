/**
 * 本輪文件（原本的「更變」分頁）：**每一次操作一列**，不做去重。
 *
 * 資料來源就是 `rpc.items` 裡的 tool 呼叫：`read` 一列、`write` 一列、`edit` 一列，
 * 同一個檔案改三次就是三列（舊版用 Map 去重會壓成一列，使用者看不到「改了什麼、
 * 什麼時候改的」）。檔案數另外算，給分頁標籤的 badge 用。
 */
import { patchStat } from "$lib/diff.js";
import { rpc } from "$lib/rpc.svelte.js";

export type OpKind = "read" | "write" | "edit";
/** chips：三种逐筆篩選 ＋ 一種「這一輪交付的檔案」彙總 */
export type OpFilter = "all" | OpKind | "doc";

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

/** 一輪下來「交付」的檔案（同一檔的多次 write／edit 壓成一筆） */
export type DocEntry = {
  path: string;
  /** 這一輪有整份寫入過（視為新交付的檔） */
  created: boolean;
  added: number;
  removed: number;
  /** 這個檔被寫／改幾次（讀不算） */
  edits: number;
  /** 最近一次的 patch（點列直接開 diff 分頁） */
  patch?: string;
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

class OperationsStore {
  /** 每一次操作一列，新的在上面 */
  get all(): Operation[] {
    const out: Operation[] = [];
    for (const item of rpc.items) {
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

  /** 篩選 chips 的數字（全部／寫入／編輯／讀取是筆數，「編輯文件」是檔案數） */
  get counts(): Record<OpKind | "all", number> {
    const counts: Record<OpKind | "all", number> = { all: 0, write: 0, edit: 0, read: 0 };
    for (const op of this.all) {
      counts.all += 1;
      counts[op.kind] += 1;
    }
    return counts;
  }

  /** 動過的**檔案**數（分頁標籤 badge 用；跟操作筆數是兩件事） */
  get fileCount(): number {
    return new Set(this.all.map((op) => op.path)).size;
  }

  /**
   * 「編輯文件」那一欄：這一輪**交付**的檔案（寫入／編輯過的，讀取不算），
   * 同一檔多次操作壓成一筆。
   * 數字規則：有整份寫入過的檔 = 寫入行數（新交付），否則 = 該檔所有 edit 的 ± 總和。
   */
  get documents(): DocEntry[] {
    const all = this.all;
    const map = new Map<string, DocEntry>();
    for (const op of all) {
      if (op.kind === "read") continue;
      const existing = map.get(op.path);
      if (!existing) {
        map.set(op.path, {
          path: op.path,
          created: op.kind === "write",
          added: op.kind === "write" ? op.added : 0,
          removed: 0,
          edits: 1,
          patch: op.patch,
          at: op.at,
        });
        continue;
      }
      existing.edits += 1;
      if (!existing.patch && op.patch) existing.patch = op.patch;
      if (op.kind === "write") {
        // 整份寫入代表這個檔的內容就是它，前面的編輯數字就不用再疊
        existing.created = true;
        existing.added = Math.max(existing.added, op.added);
        existing.removed = 0;
      } else if (!existing.created) {
        existing.added += op.added;
        existing.removed += op.removed;
      }
    }
    return [...map.values()];
  }

  /** 交付檔案的總計（chips 與標題列顯示用） */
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

  /** 依照 chips 篩選（"doc" 走 documents 彙總） */
  filter(kind: OpFilter): Operation[] {
    const all = this.all;
    return kind === "all" || kind === "doc" ? all : all.filter((op) => op.kind === kind);
  }

  byId(id: string): Operation | null {
    return this.all.find((op) => op.id === id) ?? null;
  }
}

export const operations = new OperationsStore();

/** 清單上一列的顏色代號（編輯 amber、讀取 green、寫入 blue） */
export const OP_TONE: Record<OpKind, { label: string; text: string; dot: string }> = {
  edit: { label: "編輯", text: "text-amber-500", dot: "bg-amber-500" },
  read: { label: "讀取", text: "text-emerald-500", dot: "bg-emerald-500" },
  write: { label: "寫入", text: "text-sky-500", dot: "bg-sky-500" },
};
