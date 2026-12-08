/**
 * 權限四段（ADR-0003）與「每個會話記住自己選過哪一段」。
 *
 * 為什麼要記：`rpc_start` 每次都用傳進來的 tier 覆寫 `gate.json`，所以只要前端
 * 一 reload／重開程式，`gate.json` 就被寫回預設值 —— 選了「完全權限」再 reload
 * 會被打回「僅工作區」，這不是使用者的選擇，是預設值蓋掉的。
 *
 * 存在 webview 的 localStorage，跟 `settings.svelte.ts` 的 UI 偏好同一套作法，
 * 但獨立一個 key：這裡是「每個會話」的設定，不是全域偏好，混在一起會被整包覆寫。
 */

export type Tier = "readonly" | "confirm" | "full" | "unrestricted";

export const TIERS: readonly Tier[] = ["readonly", "confirm", "full", "unrestricted"];

/** 新會話的預設：完全權限（跟 pi 自己的預設一致，不彈窗、也不限路徑） */
export const DEFAULT_TIER: Tier = "unrestricted";

const KEY = "pi-desktop:tiers";

type Stored = {
  /** 上次用的（沒有任何記錄時的後備） */
  last?: Tier;
  /** 每個會話記住的：key 是 `get_state.sessionFile`，新會話是 `new:<工作區>` */
  bySession?: Record<string, Tier>;
};

export function isTier(value: unknown): value is Tier {
  return typeof value === "string" && (TIERS as readonly string[]).includes(value);
}

export function readTierStore(): Stored {
  try {
    const raw = globalThis.localStorage?.getItem(KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return {};
    const data = parsed as Record<string, unknown>;
    const bySession: Record<string, Tier> = {};
    const rawMap = data.bySession;
    if (rawMap && typeof rawMap === "object") {
      for (const [key, value] of Object.entries(rawMap as Record<string, unknown>)) {
        if (isTier(value)) bySession[key] = value;
      }
    }
    return { last: isTier(data.last) ? data.last : undefined, bySession };
  } catch {
    return {};
  }
}

function writeTierStore(store: Stored): void {
  try {
    globalThis.localStorage?.setItem(KEY, JSON.stringify(store));
  } catch {
    /* 沒有 localStorage 就只活在這一次 */
  }
}

/**
 * 同一個檔案在 Windows 上可能有多種寫法（`D:\\a\\b`、`D:/a/b`、大小寫不同），
 * 當 localStorage 的 key 一定要先收成同一種，不然「這個會話記住了」永遠對不上。
 */
function normalizeKey(path: string): string {
  const slashed = path.replace(/\\/g, "/").replace(/\/+$/, "");
  // 磁碟機代號大小寫不影響同一個目錄；Linux／macOS 路徑保留原樣（大小寫是有效的）
  if (/^[A-Za-z]:/.test(slashed)) {
    return slashed.slice(0, 1).toUpperCase() + slashed.slice(1).toLowerCase();
  }
  return slashed;
}

/** 新會話的記錄 key：還沒落地成檔案就用工作區認 */
export function tierKey(sessionPath: string | null | undefined, cwd: string | null | undefined): string {
  if (sessionPath) return normalizeKey(sessionPath);
  return `new:${normalizeKey(cwd ?? "")}`;
}

/**
 * 這個會話該用哪一段：
 * 有記錄就用記錄（reload／重開都接得回來），沒記錄的新會話一律 `DEFAULT_TIER`。
 */
export function tierFor(key: string | null): Tier {
  const store = readTierStore();
  if (key) {
    const remembered = store.bySession?.[normalizeKey(key)];
    if (isTier(remembered)) return remembered;
    return DEFAULT_TIER;
  }
  return store.last ?? DEFAULT_TIER;
}

/** 記住這個會話選了哪一段（順便更新「上次用的」） */
export function rememberTier(key: string | null, tier: Tier): void {
  const store = readTierStore();
  const bySession = { ...(store.bySession ?? {}) };
  if (key) bySession[normalizeKey(key)] = tier;
  writeTierStore({ last: tier, bySession });
}
