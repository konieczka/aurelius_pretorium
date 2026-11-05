import { expect, test } from "bun:test";
import { dirtyCount, forumLists, forumProjects, parseCommits, parseHeads, parseShortstat, type Head, type Task } from "./forum";

test("a project is a repo's main checkout, however many of its worktrees are open", () => {
  const repos = {
    "/dev/app": { root: "/dev/app", main: "/dev/app" },
    "/dev/app-feature": { root: "/dev/app-feature", main: "/dev/app" },
    "/dev/lib/src": { root: "/dev/lib", main: "" }, // no main known: its own root
  };
  expect(forumProjects(["/dev/app-feature", "/dev/app", "/dev/lib/src"], repos)).toEqual([
    { key: "/dev/app", name: "app" },
    { key: "/dev/lib", name: "lib" },
  ]);
});

test("folders that aren't git checkouts, or not looked at yet, aren't projects", () => {
  expect(forumProjects(["/notes", "/unknown"], { "/notes": { root: "", main: "" } })).toEqual([]);
});

test("heads and commits keep tabs in their subjects", () => {
  expect(parseHeads("agent/x\tabc\t100\tFix\ta tab\n\n")).toEqual([{ name: "agent/x", tip: "abc", time: 100, subject: "Fix\ta tab" }]);
  expect(parseCommits("abc\tSam\t100\tOne\ttwo\n")).toEqual([{ sha: "abc", author: "Sam", time: 100, subject: "One\ttwo" }]);
  expect(parseHeads("")).toEqual([]);
});

test("a diff's size reads singulars, plurals and missing parts", () => {
  expect(parseShortstat(" 2 files changed, 5 insertions(+), 1 deletion(-)\n")).toEqual({ files: 2, added: 5, removed: 1 });
  expect(parseShortstat(" 1 file changed, 1 insertion(+)\n")).toEqual({ files: 1, added: 1, removed: 0 });
  expect(parseShortstat("")).toEqual({ files: 0, added: 0, removed: 0 });
});

test("counting uncommitted files", () => {
  expect(dirtyCount(" M a\n?? b\n")).toBe(2);
  expect(dirtyCount("")).toBe(0);
});

const head = (name: string, time = 1): Head => ({ name, tip: `${name}-tip`, time, subject: "s" });
const task = (branch: string, state: Task["state"] = "open"): Task => ({ id: 1, repo: "/r", num: 1, title: "T", body: "", state, branch, worktree: null, mergedSha: null, createdAt: 0, updatedAt: 0 });
const names = (l: { reviews: { branch: string }[]; branches: { name: string }[] }) => ({ reviews: l.reviews.map((r) => r.branch), branches: l.branches.map((b) => b.name) });

test("work someone is on is a review; other unmerged branches are just branches", () => {
  const heads = [head("main"), head("wt"), head("loose"), head("merged"), head("tasked")];
  const lists = forumLists(heads, new Set(["wt", "loose", "tasked"]), [{ path: "/r", branch: "main" }, { path: "/r-wt", branch: "wt" }], "main", [task("tasked")], {});
  expect(names(lists)).toEqual({ reviews: ["wt", "tasked"], branches: ["loose"] });
  expect(lists.reviews[0].worktree).toBe("/r-wt");
  expect(lists.reviews[1].task?.branch).toBe("tasked");
});

test("a worktree with nothing to see isn't a review, until it has uncommitted changes", () => {
  const wts = [{ path: "/r-new", branch: "fresh" }];
  expect(names(forumLists([head("fresh")], new Set(), wts, "main", [], {}))).toEqual({ reviews: [], branches: [] });
  const dirty = forumLists([head("fresh")], new Set(), wts, "main", [], { "/r-new": 3 });
  expect(names(dirty).reviews).toEqual(["fresh"]);
  expect(dirty.reviews[0]).toMatchObject({ ahead: false, dirty: 3 });
});

test("a task just started is a review even before its first change", () => {
  expect(names(forumLists([head("t")], new Set(), [], "main", [task("t")], {})).reviews).toEqual(["t"]);
});

test("a finished or dropped task doesn't hold its branch up as a review", () => {
  for (const state of ["done", "dropped"] as const) expect(names(forumLists([head("t")], new Set(["t"]), [], "main", [task("t", state)], {}))).toEqual({ reviews: [], branches: ["t"] });
});

test("the main branch is never listed, even in a worktree of its own, and the latest work comes first", () => {
  const lists = forumLists([head("main"), head("old", 1), head("new", 9)], new Set(["old", "new", "main"]), [{ path: "/r", branch: "main" }], "main", [], { "/r": 2 });
  expect(names(lists)).toEqual({ reviews: [], branches: ["new", "old"] });
});
