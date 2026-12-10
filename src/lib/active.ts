/**
 * 「目前 active 的會話」唯一入口（給 facade 用）。
 *
 * 為什麼要有這支：`rpc`／`operations`／`changes`／`composer` 這幾個 facade 被幾十個
 * 元件直接 import，但資料其實是**一顆會話一份**。facade 要轉呼叫「現在那一顆」，
 * 就得先拿到它；而 sessions store 又要 import 各 store 的 class。兩邊互相 import
 * 會變成 ESM 迴圈，所以在這裡留一個純插槽。
 *
 * 這支檔案**零 runtime import**（`RpcStore` 只是 type，編譯後消失），
 * 任何模組引用它都不會踩到匯入順序。
 */
import type { RpcStore } from "$lib/rpcSession.svelte.js";

let resolver: (() => RpcStore | null) | null = null;

/** sessions store 建立時注冊一次；之後所有 facade 都靠它找 active 會話。 */
export function bindActiveSession(fn: () => RpcStore | null): void {
  resolver = fn;
}

export function activeSession(): RpcStore | null {
  return resolver ? resolver() : null;
}

let viewed: ((key: string) => boolean) | null = null;

/** sessions store 注冊：這個 key 的會話現在是不是「使用者正在看它」（且在視窗焦點內）。 */
export function bindViewedCheck(fn: (key: string) => boolean): void {
  viewed = fn;
}

export function isSessionViewed(key: string): boolean {
  return viewed ? viewed(key) : true;
}

type Overrides = Record<string, unknown>;

/**
 * 把 facade 變成「轉呼叫 active 會話」的代理。
 *
 * - 讀：回 active 那顆的同名成員；函式自動綁到那顆（不然 `this` 會是 proxy 自己）。
 * - 寫：寫回 active 那顆（`rpc.sessionsError = …` 這種寫法照樣成立）。
 * - `overrides`：少數必須在 facade 層做的事（例如 `start` 要先切工作區再啟動）。
 */
export function proxyFor<T extends object>(
  overrides: Overrides = {},
  resolve: () => object | null = () => activeSession(),
): T {
  return new Proxy({} as T, {
    get(target, prop) {
      if (typeof prop === "symbol") return Reflect.get(target, prop);
      if (Object.hasOwn(overrides, prop)) return overrides[prop];
      const store = resolve() as Record<string, unknown> | null;
      if (!store) return undefined;
      const value = store[prop];
      return typeof value === "function" ? value.bind(store) : value;
    },
    set(target, prop, value) {
      if (typeof prop === "symbol") return Reflect.set(target, prop, value);
      const store = resolve() as Record<string, unknown> | null;
      if (!store) return Reflect.set(target, prop, value);
      store[prop] = value;
      return true;
    },
    has(_target, prop) {
      const store = resolve() as Record<string, unknown> | null;
      return store ? prop in store : false;
    },
  }) as T;
}
