import { expect, test } from "bun:test";
import { board, insertAfter, migrate, minimize, movePath, place, readBoard, remove, restore, swap, visible, type Tab } from "./layout";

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
