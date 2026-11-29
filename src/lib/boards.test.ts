import { expect, test } from "bun:test";
import { cloneBoard, migrate, nextName, ownerOf, pickBoard, readLayout, readMeta, readWin, type Meta, type Win } from "./boards";
import type { Board } from "./layout";

const meta = (boards: string[], last = boards[0]): Meta => ({ id: "w", name: "W", folder: "/f", boards: boards.map((id) => ({ id, name: id })), last });

test("workspaces from before boards read back with no boards, so they get migrated", () => {
  const [m] = readMeta([{ id: "w1", name: "One", palette: "mare" }]);
  expect(m).toEqual({ id: "w1", name: "One", palette: "mare", folder: "", boards: [], last: "" });
});

test("a malformed workspace list keeps what it can", () => {
  const all = readMeta([null, { id: 1 }, { id: "w", name: "W", palette: "nope", folder: "/f", boards: [{ id: "b" }, { id: "b1", name: "Main" }], last: "gone" }]);
  expect(all).toEqual([{ id: "w", name: "W", folder: "/f", boards: [{ id: "b1", name: "Main" }], last: "b1" }]);
  expect(readMeta("x")).toEqual([]);
});

test("migration turns a workspace's layout into its one board, Main", () => {
  const board: Board = { items: [{ id: "t1", kind: "term", cwd: "/f" }], hidden: [], preset: "auto", sizes: {} };
  const [m] = readMeta([{ id: "w1", name: "One" }]);
  const { meta, layout } = migrate(m, { folder: "/f", board, focused: "t1", drafts: { t1: "x" } }, "b1");
  expect(meta).toEqual({ id: "w1", name: "One", folder: "/f", boards: [{ id: "b1", name: "Main" }], last: "b1" });
  expect(layout).toEqual({ board, focused: "t1", drafts: { t1: "x" } });
  // No readable layout: the board starts empty
  expect(migrate(m, null, "b2").layout).toEqual({ board: { items: [], hidden: [], preset: "auto", sizes: {} }, focused: "" });
});

test("a stored board is checked like a workspace's was", () => {
  expect(readLayout({ board: { items: [{ id: "t", kind: "term", cwd: "/" }] }, focused: "t" })?.focused).toBe("t");
  expect(readLayout({ board: { items: [{ id: "t", kind: "nope" }] } })).toBeNull();
  expect(readLayout(null)).toBeNull();
});

test("a window without a board map reads as one", () => {
  expect(readWin({ open: ["a", 3], active: "a" })).toEqual({ open: ["a"], active: "a", board: {} });
  expect(readWin({ open: ["a"], active: "a", board: { a: "b1", x: 2 } })?.board).toEqual({ a: "b1" });
  expect(readWin({})).toBeNull();
});

test("the window showing a board is found by its board map", () => {
  const wins: [string, Win][] = [["main", { open: ["w"], active: "w", board: { w: "b1" } }], ["w-2", { open: ["w", "v"], active: "v", board: { w: "b2", v: "c1" } }]];
  expect(ownerOf(wins, "b2")).toBe("w-2");
  expect(ownerOf(wins, "c1")).toBe("w-2"); // a background tab still owns its board
  expect(ownerOf(wins, "b3")).toBe("");
});

test("a workspace opens on its last board if free, else the first free one", () => {
  expect(pickBoard(meta(["b1", "b2", "b3"], "b2"), () => false)).toBe("b2");
  expect(pickBoard(meta(["b1", "b2", "b3"], "b2"), (id) => id !== "b3")).toBe("b3");
  expect(pickBoard(meta(["b1"]), () => true)).toBeUndefined();
});

test("new boards are numbered from 2", () => {
  expect(nextName(["Main"])).toBe("Board 2");
  expect(nextName(["Main", "Board 2", "Board 4"])).toBe("Board 3");
});

test("same layout: new tab ids everywhere, fresh terminals without their agent", () => {
  const b: Board = {
    items: [{ id: "a", kind: "term", cwd: "/f", agent: "claude", name: "Fixer" }, { id: "b", kind: "file", path: "/f/x.md" }, { id: "c", kind: "web", url: "http://localhost:3000" }],
    hidden: ["c"], preset: "custom", sizes: { "grid:2": { cols: [2, 1], rows: [1] } },
    tree: { dir: "row", kids: ["a", "b"], fr: [2, 1] },
  };
  let n = 0;
  const { board, focused } = cloneBoard(b, "b", () => `n${++n}`);
  expect(board.items).toEqual([{ id: "n1", kind: "term", cwd: "/f" }, { id: "n2", kind: "file", path: "/f/x.md" }, { id: "n3", kind: "web", url: "http://localhost:3000" }]);
  expect(board.hidden).toEqual(["n3"]);
  expect(board.tree).toEqual({ dir: "row", kids: ["n1", "n2"], fr: [2, 1] });
  expect(board.preset).toBe("custom");
  expect(board.sizes).toEqual(b.sizes);
  expect(focused).toBe("n2");
  expect(b.items[0].id).toBe("a"); // the original is untouched
});
