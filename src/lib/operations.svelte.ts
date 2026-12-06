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
export type OpFilter = "all" | OpKind;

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
        out.push({
          id: `${item.id}:${index}`,
          kind,
          toolName,
          path,
          size,
          added: stat?.added ?? 0,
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

  /** 篩選 chips 的數字（照參考圖：全部／寫入／編輯／讀取） */
  get counts(): Record<OpFilter, number> {
    const counts: Record<OpFilter, number> = { all: 0, write: 0, edit: 0, read: 0 };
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

  /** 依照 chips 篩選 */
  filter(kind: OpFilter): Operation[] {
    const all = this.all;
    return kind === "all" ? all : all.filter((op) => op.kind === kind);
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
