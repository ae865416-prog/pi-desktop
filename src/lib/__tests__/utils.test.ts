import { describe, expect, it } from "vitest";

import { samePath } from "$lib/utils.js";

describe("samePath（會話清單 vs pi 回報的路徑）", () => {
  const rpc = "C:\\Users\\icyfirer\\.pi\\agent\\sessions\\--D--x--\\a.jsonl";

  it("兩邊都一樣就 true", () => {
    expect(samePath(rpc, rpc)).toBe(true);
  });

  it("磁碟機大小寫不同也當同一個（Windows）", () => {
    expect(samePath(rpc, rpc.replace(/^C:/, "c:"))).toBe(true);
  });

  it("斜線方向不同也當同一個", () => {
    expect(samePath(rpc, rpc.replace(/\\/g, "/"))).toBe(true);
  });

  it("不同檔就是 false", () => {
    expect(samePath(rpc, rpc.replace("a.jsonl", "b.jsonl"))).toBe(false);
  });

  it("空值不會亂配對", () => {
    expect(samePath(null, rpc)).toBe(false);
    expect(samePath(rpc, undefined)).toBe(false);
    expect(samePath("", "")).toBe(false);
  });
});
