import { expect, test } from "bun:test";
import { board, familyOf, insertAfter, insertAt, layoutTree, leaves, migrate, minimize, movePath, neighbor, place, readBoard, remove, replace, restore, swap, treeOf, visible, type Rect, type Tab } from "./layout";

const t = (id: string): Tab => ({ id, kind: "term", cwd: "/w" });
const ids = (tabs: Tab[]) => tabs.map((x) => x.id);

test("auto picks side by side for two, main + stack for three, a grid for more", () => {
  expect(place(1, "auto")).toMatchObject({ cols: 1, rows: 1 });
  expect(place(2, "auto")).toMatchObject({ preset: "cols", cols: 2, rows: 1 });
  expect(place(3, "auto")).toMatchObject({ preset: "main", cols: 2, rows: 2 });
  expect(place(4, "auto")).toMatchObject({ preset: "grid", cols: 2, rows: 2 });
  expect(place(7, "auto")).toMatchObject({ preset: "grid", cols: 3, rows: 3 });
});

test("main + stack: the first pane takes the left column, the rest stack on the right", () => {
  const p = place(4, "main");
  expect(p).toMatchObject({ cols: 2, rows: 3 });
  expect(p.at[0]).toEqual({ col: [1, 2], row: [1, 4] });
  expect(p.at.slice(1)).toEqual([1, 2, 3].map((r) => ({ col: [2, 3], row: [r, r + 1] })));
});

test("a grid's last pane widens to fill its row, so there are no holes", () => {
  expect(place(3, "grid").at[2]).toEqual({ col: [1, 3], row: [2, 3] });
  expect(place(5, "grid").at[4]).toEqual({ col: [2, 4], row: [2, 3] });
  expect(place(4, "grid").at[3]).toEqual({ col: [2, 3], row: [2, 3] });
});

test("side by side and focus", () => {
  expect(place(3, "cols").at.map((a) => a.col)).toEqual([[1, 2], [2, 3], [3, 4]]);
  expect(place(3, "focus")).toMatchObject({ cols: 1, rows: 1 });
  expect(place(0, "grid").at).toEqual([]);
});

test("new panes go right after the one named, else at the end", () => {
  const b = board([t("a"), t("b")]);
  insertAfter(b, t("x"), "a");
  insertAfter(b, t("y"));
  insertAfter(b, t("z"), "gone");
  expect(ids(b.items)).toEqual(["a", "x", "b", "y", "z"]);
});

test("removing a pane hands focus to the next one on screen, else the one before", () => {
  const b = board([t("a"), t("b"), t("c"), t("d")]);
  b.hidden = ["c"];
  expect(remove(b, "b")).toBe("d"); // c is minimized
  expect(remove(b, "d")).toBe("a");
  expect(remove(b, "a")).toBe("");
  expect(ids(b.items)).toEqual(["c"]);
  expect(remove(b, "c")).toBe("");
  expect(b.hidden).toEqual([]);
});

test("swap, minimize, restore keep the order", () => {
  const b = board([t("a"), t("b"), t("c")]);
  swap(b, "a", "c");
  expect(ids(b.items)).toEqual(["c", "b", "a"]);
  expect(minimize(b, "b")).toBe("a");
  expect(ids(visible(b, "a"))).toEqual(["c", "a"]);
  restore(b, "b");
  expect(ids(visible(b, "a"))).toEqual(["c", "b", "a"]);
});

test("focus shows only the focused pane, or the first one on screen", () => {
  const b = board([t("a"), t("b"), t("c")]);
  b.preset = "focus";
  expect(ids(visible(b, "b"))).toEqual(["b"]);
  b.hidden = ["b"];
  expect(ids(visible(b, "b"))).toEqual(["a"]);
});

test("movePath re-points file panes at a moved file or folder", () => {
  const b = board([{ id: "f", kind: "file", path: "/w/src/a.ts" }, { id: "g", kind: "file", path: "/w/srcx/b.ts" }]);
  movePath(b, "/w/src", "/w/lib");
  expect(b.items.map((x) => (x.kind === "file" ? x.path : ""))).toEqual(["/w/lib/a.ts", "/w/srcx/b.ts"]);
});

test("a layout from before boards: every tab a pane, each old pane's active one on screen", () => {
  const old = {
    id: "r", type: "split", dir: "row", sizes: [1, 1],
    children: [
      { id: "p1", type: "pane", tabs: [t("a"), t("b"), { id: "w", kind: "war" }], active: 1 },
      { id: "s", type: "split", dir: "col", sizes: [1], children: [{ id: "p2", type: "pane", tabs: [t("c")], active: 0 }] },
      { id: "p3", type: "pane", tabs: [], active: 0 },
    ],
  };
  const m = migrate(old, [{ tab: t("m"), pane: "p1", index: 0 }, { tab: { id: "bad" } }], "p1")!;
  expect(ids(m.board.items)).toEqual(["a", "b", "c", "m"]);
  expect(m.board.hidden).toEqual(["a", "m"]);
  expect(m.focused).toBe("b");
  expect(migrate({ type: "pane", tabs: [] }, [], "")).toBeNull();
});

test("a stored board is read back defensively", () => {
  const b = readBoard({ items: [t("a"), { id: "w", kind: "war" }, t("b")], hidden: ["b", "nope", 3], preset: "weird", sizes: { "cols:2": { cols: [2, 1], rows: [1] }, bad: { cols: [-1], rows: [] } } })!;
  expect(ids(b.items)).toEqual(["a", "b"]);
  expect(b.hidden).toEqual(["b"]);
  expect(b.preset).toBe("auto");
  expect(Object.keys(b.sizes)).toEqual(["cols:2"]);
  expect(readBoard({ items: [{ id: "x", kind: "term" }] })).toBeNull();
  expect(readBoard(null)).toBeNull();
});

test("a tree from each preset looks like it", () => {
  const b = board([t("a"), t("b"), t("c")]);
  b.preset = "cols";
  expect(treeOf(b, ["a", "b", "c"])).toEqual({ dir: "row", kids: ["a", "b", "c"], fr: [1, 1, 1] });
  b.preset = "main";
  b.sizes["main:3"] = { cols: [2, 1], rows: [1, 1] };
  expect(treeOf(b, ["a", "b", "c"])).toEqual({ dir: "row", kids: ["a", { dir: "col", kids: ["b", "c"], fr: [1, 1] }], fr: [2, 1] });
  b.preset = "grid"; // 3 in a 2×2 grid: the last one takes the whole second row
  expect(treeOf(b, ["a", "b", "c"])).toEqual({ dir: "col", kids: [{ dir: "row", kids: ["a", "b"], fr: [1, 1] }, "c"], fr: [1, 1] });
  expect(treeOf(b, ["a"])).toBe("a");
  expect(treeOf(b, [])).toBeUndefined();
});

test("the edge + splits the pane it points at, or adds along the whole side at the rim", () => {
  const b = board([t("a"), t("b")]); // auto: side by side
  insertAt(b, t("x"), { id: "b", side: "bottom" }, "a");
  expect(b.preset).toBe("custom");
  expect(b.tree).toEqual({ dir: "row", kids: ["a", { dir: "col", kids: ["b", "x"], fr: [1, 1] }], fr: [1, 1] });
  expect(ids(b.items)).toEqual(["a", "b", "x"]);
  insertAt(b, t("y"), { id: "a", side: "left" }, "a"); // same direction as its split: a sibling, halving a
  expect(b.tree).toEqual({ dir: "row", kids: ["y", "a", { dir: "col", kids: ["b", "x"], fr: [1, 1] }], fr: [0.5, 0.5, 1] });
  insertAt(b, t("z"), { id: "", side: "top" }, "a"); // the rim: a full-width row, a third of the height
  expect(b.tree).toMatchObject({ dir: "col", kids: ["z", { dir: "row" }], fr: [0.5, 1] });
  expect(ids(b.items)[0]).toBe("z");
});

test("from Focus, the others are minimized so what you see is what you split", () => {
  const b = board([t("a"), t("b"), t("c")]);
  b.preset = "focus";
  insertAt(b, t("x"), { id: "b", side: "right" }, "b");
  expect(b.tree).toEqual({ dir: "row", kids: ["b", "x"], fr: [1, 1] });
  expect(b.hidden).toEqual(["a", "c"]);
});

test("the tree follows closing, minimizing, restoring, swapping and replacing", () => {
  const b = board([t("a"), t("b")]);
  insertAt(b, t("c"), { id: "b", side: "bottom" }, "a");
  remove(b, "c"); // b's split collapses back into the row
  expect(b.tree).toEqual({ dir: "row", kids: ["a", "b"], fr: [1, 1] });
  minimize(b, "a");
  expect(b.tree).toBe("b");
  restore(b, "a"); // left of b again: it comes before b in order
  expect(b.tree).toEqual({ dir: "row", kids: ["a", "b"], fr: [1, 1] });
  swap(b, "a", "b");
  expect(leaves(b.tree)).toEqual(["b", "a"]);
  replace(b, "a", t("v"));
  expect(leaves(b.tree)).toEqual(["b", "v"]);
  insertAfter(b, t("n"), "b"); // ⌘T and friends: right of the focused one
  expect(leaves(b.tree)).toEqual(["b", "n", "v"]);
  remove(b, "b"), remove(b, "n"), remove(b, "v");
  expect(b.tree).toBeUndefined();
  insertAfter(b, t("w")); // an emptied Custom board still takes new panes
  expect(b.tree).toBe("w");
});

test("same-direction splits merge when one in between goes", () => {
  const b = board([t("a"), t("b")]);
  insertAt(b, t("c"), { id: "b", side: "bottom" }, "a"); // row[a, col[b, c]]
  insertAt(b, t("d"), { id: "c", side: "right" }, "a"); // row[a, col[b, row[c, d]]]
  remove(b, "b"); // col collapses to row[c, d], which merges into the outer row
  expect(b.tree).toEqual({ dir: "row", kids: ["a", "c", "d"], fr: [1, 0.5, 0.5] });
});

test("tree layout: px rects with gaps, and the dividers between", () => {
  const { rects, dividers } = layoutTree({ dir: "row", kids: ["a", { dir: "col", kids: ["b", "c"], fr: [1, 3] }], fr: [3, 1] }, 408, 208, 8);
  expect(rects.a).toEqual({ x: 0, y: 0, w: 300, h: 208 });
  expect(rects.b).toEqual({ x: 308, y: 0, w: 100, h: 50 });
  expect(rects.c).toEqual({ x: 308, y: 58, w: 100, h: 150 });
  expect(dividers.map(({ k, dir, x, y, len, px }) => ({ k, dir, x, y, len, px }))).toEqual([
    { k: 1, dir: "row", x: 300, y: 0, len: 208, px: 100 },
    { k: 1, dir: "col", x: 308, y: 50, len: 100, px: 50 },
  ]);
});

test("a stored tree is checked and fitted to the tabs", () => {
  const tabs = [t("a"), t("b"), t("c")];
  const ok = readBoard({ items: tabs, hidden: ["c"], preset: "custom", sizes: {}, tree: { dir: "row", kids: ["a", "gone"], fr: [1, 1] } })!;
  expect(ok.preset).toBe("custom");
  expect(ok.tree).toEqual({ dir: "row", kids: ["a", "b"], fr: [1, 1] }); // gone dropped, b attached, c minimized
  const bad = readBoard({ items: tabs, hidden: [], preset: "custom", sizes: {}, tree: { dir: "row", kids: ["a"], fr: [-1] } })!;
  expect(bad.preset).toBe("auto");
  expect(bad.tree).toBeUndefined();
  const dup = readBoard({ items: tabs, hidden: [], preset: "custom", sizes: {}, tree: { dir: "row", kids: ["a", "a"], fr: [1, 1] } })!;
  expect(dup.preset).toBe("auto");
  expect(readBoard({ items: tabs, hidden: [], preset: "grid", sizes: {} })!.tree).toBeUndefined(); // boards from before
});

test("a pane's family: agent, process, document, canvas or window", () => {
  expect(familyOf({ id: "a", kind: "term", cwd: "/w", agent: "claude" })).toBe("agent");
  expect(familyOf({ id: "a", kind: "term", cwd: "/w", agent: "claude" }, null)).toBe("process");
  expect(familyOf({ id: "s", kind: "term", cwd: "/w" })).toBe("process");
  expect(familyOf({ id: "n", kind: "file", path: "/w/.pretorium/notes/a.md" })).toBe("document");
  expect(familyOf({ id: "c", kind: "file", path: "/w/.pretorium/canvases/a.excalidraw" })).toBe("canvas");
  expect(familyOf({ id: "d", kind: "diff", path: "/w/a.ts", staged: false })).toBe("document");
  expect(familyOf({ id: "b", kind: "web", url: "" })).toBe("window");
});

// A tall pane on the left, two stacked in the middle, a tall one on the right (8px gutters).
const R = (id: string, x: number, y: number, w: number, h: number): Rect => ({ id, x, y, w, h });
const board3 = [R("a", 0, 0, 300, 600), R("b", 308, 0, 300, 296), R("c", 308, 304, 300, 296), R("d", 616, 0, 300, 600)];

test("⇧⌘ + arrows move to the pane that way", () => {
  expect(neighbor(board3, "c", "left")).toBe("a");
  expect(neighbor(board3, "c", "right")).toBe("d");
  expect(neighbor(board3, "c", "up")).toBe("b");
  expect(neighbor(board3, "b", "down")).toBe("c");
  expect(neighbor(board3, "c", "down")).toBeUndefined();
  expect(neighbor(board3, "a", "left")).toBeUndefined();
});

test("between equally close panes, back to the one focused last; else the one sharing most of the edge", () => {
  expect(neighbor(board3, "a", "right", ["c", "b"])).toBe("c");
  expect(neighbor(board3, "a", "right", ["b"])).toBe("b");
  const uneven = [R("a", 0, 0, 300, 600), R("b", 308, 0, 300, 196), R("c", 308, 204, 300, 396)];
  expect(neighbor(uneven, "a", "right")).toBe("c");
});

test("the next column over, not a further one focused more recently", () => {
  const cols = [R("a", 0, 0, 200, 600), R("b", 208, 0, 200, 600), R("c", 416, 0, 200, 600)];
  expect(neighbor(cols, "a", "right", ["c"])).toBe("b");
});

test("with nothing lined up, the nearest pane diagonally", () => {
  const stair = [R("a", 0, 0, 300, 290), R("b", 308, 300, 300, 290), R("c", 616, 600, 300, 290)];
  expect(neighbor(stair, "a", "right")).toBe("b");
  expect(neighbor(stair, "a", "down")).toBe("b");
});
