import { describe, expect, it } from "vitest";

import {
  SORT_CROSS_LEFT,
  SORT_CROSS_RIGHT,
  clip,
  insertVisibleAt,
  insertionIndex,
  reorderOpened,
  sortTargetIndex,
  tabLabels,
} from "$lib/tabOrder.js";

/** 三顆等寬 100 的分頁，從 x=0 開始排 */
const RECTS = [
  { left: 0, width: 100 },
  { left: 100, width: 100 },
  { left: 200, width: 100 },
];

describe("insertionIndex（插槽／50% 中線）", () => {
  it("游標在左半邊 → 插到那顆前面", () => {
    expect(insertionIndex(RECTS, -10)).toBe(0);
    expect(insertionIndex(RECTS, 40)).toBe(0);
    expect(insertionIndex(RECTS, 140)).toBe(1);
  });

  it("剛好壓在中線 = 插到下一格（>= 不算前面）", () => {
    expect(insertionIndex(RECTS, 50)).toBe(1);
    expect(insertionIndex(RECTS, 250)).toBe(3);
  });

  it("超出最後一顆 → 最後面", () => {
    expect(insertionIndex(RECTS, 9999)).toBe(3);
    expect(insertionIndex([], 123)).toBe(0);
  });
});

describe("sortTargetIndex（拖曳換位門檻）", () => {
  // 拖曳時 rects 已經排除自己：從最左邊那顆開始拖，others = 原本的第 2、3 顆
  const OTHERS = [
    { left: 100, width: 100 },
    { left: 200, width: 100 },
  ];

  it("往右跨過鄰居 25% 就插到它後面", () => {
    const threshold = 100 + 100 * SORT_CROSS_RIGHT; // 125
    expect(sortTargetIndex(OTHERS, 0, threshold - 1)).toBeNull();
    expect(sortTargetIndex(OTHERS, 0, threshold + 1)).toBe(1);
  });

  it("往右連跨兩顆就直接跳兩格", () => {
    expect(sortTargetIndex(OTHERS, 0, 230)).toBe(2);
  });

  it("中間斷掉就停在斷掉前那格（不會跳過沒跨過的）", () => {
    // 跨過第一顆的 125，但沒跨過第二顆的 225
    expect(sortTargetIndex(OTHERS, 0, 200)).toBe(1);
  });

  it("往左要退進鄰居 75% 才插到它前面", () => {
    const threshold = 100 + 100 * SORT_CROSS_LEFT; // 175
    // 拖第 3 顆（from=2）：others = 原本第 1、2 顆
    const left = [
      { left: 0, width: 100 },
      { left: 100, width: 100 },
    ];
    expect(sortTargetIndex(left, 2, threshold + 1)).toBeNull();
    expect(sortTargetIndex(left, 2, threshold - 1)).toBe(1);
    expect(sortTargetIndex(left, 2, 20)).toBe(0);
  });

  it("沒有鄰居（只有自己一顆）→ null", () => {
    expect(sortTargetIndex([], 0, 123)).toBeNull();
  });

  it("門檻常數是對稱的 25%（往右 25%／往左 75%）", () => {
    expect(SORT_CROSS_RIGHT).toBe(0.25);
    expect(SORT_CROSS_LEFT).toBe(0.75);
    expect(SORT_CROSS_LEFT - SORT_CROSS_RIGHT).toBe(0.5);
  });
});

describe("reorderOpened（只搬有分頁的槽位）", () => {
  const order = ["a", "ghost", "b", "c"];
  const opened = new Set(["a", "b", "c"]);
  const isOpened = (key: string) => opened.has(key);
  const visible = ["a", "b", "c"];

  it("把第一個搬到最後，空殼留在原位", () => {
    expect(reorderOpened(order, isOpened, 0, 2, visible)).toEqual(["b", "ghost", "c", "a"]);
  });

  it("把最後一個搬到最前", () => {
    expect(reorderOpened(order, isOpened, 2, 0, visible)).toEqual(["c", "ghost", "a", "b"]);
  });

  it("同位置或越界 → 原樣（回傳新陣列）", () => {
    expect(reorderOpened(order, isOpened, 1, 1, visible)).toEqual(order);
    expect(reorderOpened(order, isOpened, -1, 2, visible)).toEqual(order);
    expect(reorderOpened(order, isOpened, 0, 9, visible)).toEqual(order);
  });

  it("空殼比分頁多也不會吃掉分頁", () => {
    const sparse = ["x", "y", "a"];
    expect(reorderOpened(sparse, (key) => key === "a", 0, 0, ["a"])).toEqual(sparse);
  });
});

describe("insertVisibleAt（拉回合併的插槽）", () => {
  const order = ["a", "b", "c"];

  it("插到最前面", () => {
    expect(insertVisibleAt(order, ["a", "c"], "b", 0)).toEqual(["b", "a", "c"]);
  });

  it("插到最後面", () => {
    expect(insertVisibleAt(order, ["a", "c"], "b", 2)).toEqual(["a", "c", "b"]);
  });

  it("slot 超出範圍會被夾住", () => {
    expect(insertVisibleAt(order, ["a", "c"], "b", 99)).toEqual(["a", "c", "b"]);
    expect(insertVisibleAt(order, ["a", "c"], "b", -3)).toEqual(["b", "a", "c"]);
  });

  it("不在 order 裡的 key 不會憑空冒出來", () => {
    expect(insertVisibleAt(order, ["a", "b"], "zzz", 1)).toEqual(order);
  });

  it("others 裡沒有錨點 → 擺到最後", () => {
    expect(insertVisibleAt(order, [], "c", 0)).toEqual(["a", "b", "c"]);
  });
});

describe("tabLabels（標題編號）", () => {
  it("沒撞名就不加編號", () => {
    const labels = tabLabels([
      { key: "s1", title: "改分頁" },
      { key: "s2", title: "寫測試" },
    ]);
    expect(labels.get("s1")).toBe("改分頁");
    expect(labels.get("s2")).toBe("寫測試");
  });

  it("撞名依出現順序補 #2 #3（不是總數）", () => {
    const labels = tabLabels([
      { key: "s1", title: "a" },
      { key: "s2", title: "a" },
      { key: "s3", title: "b" },
      { key: "s4", title: "a" },
    ]);
    expect([...labels.values()]).toEqual(["a", "a #2", "b", "a #3"]);
  });

  it("沒有會話標題 → 工作區資料夾名", () => {
    const labels = tabLabels([
      { key: "s1", title: null, workspace: "D:\\Deepseek Projects\\pi desktop" },
      { key: "s2", title: "  ", workspace: "/home/me/project" },
    ]);
    expect(labels.get("s1")).toBe("pi desktop");
    expect(labels.get("s2")).toBe("project");
  });

  it("連工作區都沒有 → 新會話", () => {
    expect(tabLabels([{ key: "s1", title: null }]).get("s1")).toBe("新會話");
  });

  it("標題是 undefined（欄位打錯／還沒讀到）也退回資料夾名", () => {
    const labels = tabLabels([{ key: "s1", title: undefined, workspace: "D:\\a\\b" }]);
    expect(labels.get("s1")).toBe("b");
  });

  it("太長的標題截 12 個字加省略號，換行壓成空白", () => {
    expect(clip("abcdefghijkl")).toBe("abcdefghijkl");
    expect(clip("abcdefghijklm")).toBe("abcdefghijkl…");
    expect(clip("  兩個   字  ")).toBe("兩個 字");
  });
});
