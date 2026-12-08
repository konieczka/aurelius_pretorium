import { expect, test } from "bun:test";
import { agentOn, checkRows, checksSummary, checkState, reviewStatus, dirtyCount, mergeBlock, resolvePrompt, feedbackText, formatCheckLines, parseCheckLines, forumLists, forumProject, latestRun, parseCommits, parseHeads, parseShortstat, reanchor, taskPrompt, taskStatus, unsentComments, type Check, type Comment, type Head, type Run, type Task } from "./forum";

test("the project is the workspace's repo, by its main checkout", () => {
  const repos = {
    "/dev/app": { root: "/dev/app", main: "" },
    "/dev/app-feature": { root: "/dev/app-feature", main: "/dev/app" },
    "/dev/lib/src": { root: "/dev/lib", main: "" },
  };
  const of = (folder: string) => forumProject([folder], repos).project;
  expect(of("/dev/app")).toEqual({ key: "/dev/app", name: "app" });
  expect(of("/dev/app-feature")).toEqual({ key: "/dev/app", name: "app" });
  expect(of("/dev/lib/src")).toEqual({ key: "/dev/lib", name: "lib" });
});

test("a workspace that isn't a repo shows the first one inside it that git can read", () => {
  const none = { root: "", main: "" };
  const web = { root: "/work/web", main: "" };
  const folders = ["/work", "/work/api", "/work/web", "/work/zoo"];
  // Looked up one at a time, and nothing is said until one decides it
  expect(forumProject(folders, {})).toEqual({ project: undefined, look: ["/work"] });
  expect(forumProject(folders, { "/work": none })).toEqual({ project: undefined, look: ["/work", "/work/api"] });
  // api is a worktree whose main checkout is gone, say. A later one known already doesn't jump the queue
  expect(forumProject(folders, { "/work": none, "/work/web": web }).project).toBeUndefined();
  expect(forumProject(folders, { "/work": none, "/work/api": none, "/work/web": web })).toEqual({ project: { key: "/work/web", name: "web" }, look: folders.slice(0, 3) });
});

test("no project, once every folder is known not to be a repo", () => {
  expect(forumProject(["/notes"], { "/notes": { root: "", main: "" }, "/dev/app": { root: "/dev/app", main: "" } })).toEqual({ project: null, look: ["/notes"] });
  expect(forumProject([], {})).toEqual({ project: null, look: [] });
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

const run = (more: Partial<Run> = {}): Run => ({ id: 1, taskId: 1, repo: "/r", branch: "b", worktree: "/w", shellId: "s", agent: "claude", executor: "host", startedAt: 1, agentSeenAt: null, endedAt: null, endReason: null, ...more });
const shell = (more: Partial<{ agent: string | null; busy: boolean; attention: boolean; asking: "question" | "approval" | null }> = {}) => ({ agent: "claude", busy: false, attention: false, asking: null, ...more });
const statusOf = (...a: Parameters<typeof taskStatus>) => taskStatus(...a).id;

test("a task's state comes from what's happening now", () => {
  const t = task("b");
  expect(statusOf(t, undefined, undefined, false)).toBe("draft");
  expect(statusOf(t, run(), undefined, false)).toBe("starting"); // no terminal yet
  expect(statusOf(t, run(), shell({ agent: null }), false)).toBe("starting"); // its setup command, say
  expect(statusOf(t, run(), shell({ busy: true }), false)).toBe("working");
  expect(statusOf(t, run(), shell(), false)).toBe("your-turn"); // idle at its prompt: not finished, waiting
});

test("an agent asking or trying to get your attention needs you, even while busy", () => {
  expect(statusOf(task("b"), run(), shell({ busy: true, asking: "approval" }), false)).toBe("needs-you");
  expect(statusOf(task("b"), run(), shell({ attention: true }), false)).toBe("needs-you");
});

test("a run that's over says how, and its work decides whether there's something to review", () => {
  const over = (endReason: string) => run({ endedAt: 5, endReason });
  expect(statusOf(task("b"), over("interrupted"), undefined, true)).toBe("interrupted");
  expect(statusOf(task("b"), over("never_started"), undefined, false)).toBe("didnt-start");
  expect(statusOf(task("b"), over("agent_exited"), undefined, true)).toBe("ready");
  expect(statusOf(task("b"), over("agent_exited"), undefined, false)).toBe("stopped");
});

test("a closed task stays closed whatever its last run did", () => {
  expect(statusOf(task("b", "dropped"), run(), shell({ busy: true }), true)).toBe("dropped");
  expect(statusOf(task("b", "done"), undefined, undefined, false)).toBe("done");
  expect(statusOf({ ...task("b", "done"), mergedSha: "abc" }, undefined, undefined, false)).toBe("merged");
});

test("a task's latest run is the first of its own", () => {
  const runs = [run({ id: 3, taskId: 2 }), run({ id: 2, taskId: 1 }), run({ id: 1, taskId: 1 })];
  expect(latestRun(runs, 1)?.id).toBe(2);
  expect(latestRun(runs, 9)).toBeUndefined();
});

test("an agent is told its task and to commit but not merge, whatever the title starts with", () => {
  const p = taskPrompt({ num: 3, title: "--force it", body: "  Details.  " });
  expect(p.startsWith("Task T-3: --force it\n\nDetails.\n\n")).toBe(true);
  expect(p).toContain("Commit your work");
  expect(p).toContain("Don't merge");
  expect(taskPrompt({ num: 3, title: "T", body: " " })).not.toContain("\n\n\n");
});

test("a comment follows its line when the branch moves, to the nearest with that text", () => {
  const at = (line: number | null, lineText: string | null) => ({ line, lineText });
  expect(reanchor(["a", "b", "c"], at(2, "b"))).toBe(2); // still there
  expect(reanchor(["new", "a", "b", "c"], at(2, "b"))).toBe(3); // pushed down
  expect(reanchor(["b", "x", "x", "x", "b", "c"], at(4, "b"))).toBe(5); // the nearer of two
  expect(reanchor(["a", "c"], at(2, "b"))).toBeNull(); // gone
  expect(reanchor(["a"], at(9, "a"))).toBe(1); // past the end, the file got shorter
  expect(reanchor(["a"], at(null, null))).toBeNull(); // about the whole file
});

test("an agent is told where each comment is, quoting the line in case numbers moved", () => {
  const text = feedbackText([
    { path: "src/a.ts", line: 3, lineText: "  const x = 1;  ", body: "Rename x" },
    { path: "b.md", line: null, lineText: null, body: "Line one\nline two" },
  ]);
  expect(text).toContain("- src/a.ts:3 (`const x = 1;`)\n  Rename x");
  expect(text).toContain("- b.md\n  Line one\n  line two");
  expect(text.startsWith("Review comments on your work.")).toBe(true);
});

test("only comments not yet sent or resolved are still to send", () => {
  const c = (id: number, sentAt: number | null, resolvedAt: number | null) => ({ id, sentAt, resolvedAt }) as Comment;
  expect(unsentComments([c(1, null, null), c(2, 5, null), c(3, null, 5)]).map((x) => x.id)).toEqual([1]);
});

const check = (more: Partial<Check> = {}): Check => ({ id: 1, repo: "/r", branch: "b", name: "test", tipSha: "tip", clean: true, status: "passed", exitCode: 0, logPath: null, startedAt: 1, endedAt: 2, ...more });

test("a check's result counts only for what it tested", () => {
  expect(checkState(undefined, "tip", 0)).toBe("not-run");
  expect(checkState(check(), "tip", 0)).toBe("passed");
  expect(checkState(check({ status: "failed" }), "tip", 0)).toBe("failed");
  expect(checkState(check(), "moved", 0)).toBe("stale"); // the branch moved on
  expect(checkState(check({ clean: false }), "tip", 0)).toBe("stale"); // it ran with uncommitted work
  expect(checkState(check(), "tip", 2)).toBe("stale"); // there's uncommitted work now
  expect(checkState(check({ status: "failed" }), "moved", 0)).toBe("stale"); // a failure too: it may be fixed
});

test("a check going or cut off isn't a verdict, whatever else changed", () => {
  expect(checkState(check({ status: "running" }), "moved", 3)).toBe("running");
  expect(checkState(check({ status: "cancelled" }), "tip", 0)).toBe("stopped");
  expect(checkState(check({ status: "interrupted" }), "tip", 0)).toBe("stopped");
});

test("the rows are the repo's checks, with each one's latest result", () => {
  const rows = checkRows([{ name: "test", command: "bun test" }, { name: "lint", command: "eslint" }], [check({ name: "test" }), check({ name: "removed" })], "tip", 0);
  expect(rows.map((r) => [r.name, r.state, r.label])).toEqual([["test", "passed", "Passed"], ["lint", "not-run", "Not run"]]);
});

test("checks are configured a line each, keeping colons in commands", () => {
  expect(parseCheckLines("test: bun test\n\n  e2e : FOO=a:b run  \nnocolon\n: nameless\nempty:\ntest: duplicate")).toEqual([
    { name: "test", command: "bun test" },
    { name: "e2e", command: "FOO=a:b run" },
  ]);
  const list = [{ name: "a", command: "x:y" }, { name: "b", command: "z" }];
  expect(parseCheckLines(formatCheckLines(list))).toEqual(list);
});

test("a merge says why it can't go ahead", () => {
  const ok = { conflicts: [], targetAt: "/r", targetDirty: false };
  expect(mergeBlock(ok, 0, true)).toBeNull();
  expect(mergeBlock(ok, 2, true)).toContain("2 uncommitted files");
  expect(mergeBlock(ok, 1, true)).toContain("1 uncommitted file,");
  expect(mergeBlock({ ...ok, targetDirty: true }, 0, true)).toContain("/r has uncommitted changes");
  expect(mergeBlock(ok, 0, false)).toContain("gone");
  expect(mergeBlock(ok, 0, true, false)).toContain("Nothing to merge yet");
  expect(mergeBlock(ok, 1, true, false)).toContain("uncommitted file"); // that's what to do first
});

test("work that conflicts with main says so once its agent has stopped", () => {
  const ended = run({ endedAt: 5, endReason: "agent_exited" });
  expect(taskStatus(task("b"), ended, undefined, true, true).id).toBe("conflicts");
  expect(taskStatus(task("b"), run(), shell({ busy: true }), true, true).id).toBe("working"); // still at it
});

test("a task merged here doesn't come back, though squashed work still looks unmerged to git", () => {
  const merged = { ...task("t", "done"), mergedSha: "abc" };
  expect(names(forumLists([head("t")], new Set(["t"]), [{ path: "/w", branch: "t" }], "main", [merged], {}))).toEqual({ reviews: [], branches: [] });
});

test("an agent resolving conflicts is told to finish the merge on its own branch only", () => {
  const p = resolvePrompt("main", ["a.ts", "b.ts"]);
  expect(p).toContain("a.ts, b.ts");
  expect(p).toContain("Merge main into this branch");
  expect(p).toContain("commit the merge");
  expect(p).toContain("don't merge into main");
});

test("a review's line says what its agent is doing, else if it conflicts, else nothing", () => {
  expect(reviewStatus(run(), shell({ busy: true }), true)?.label).toBe("Working"); // still at it
  expect(reviewStatus(run(), shell({ asking: "question" }), false)?.label).toBe("Needs you");
  expect(reviewStatus(run(), undefined, false)?.label).toBe("Starting");
  expect(reviewStatus(undefined, undefined, true)?.label).toBe("Conflicts");
  expect(reviewStatus(undefined, undefined, false)).toBeNull();
});

test("a branch's checks come down to the worst of them", () => {
  const of = (...states: Parameters<typeof checksSummary>[0][number]["state"][]) => checksSummary(states.map((state) => ({ state })));
  expect(of()).toBeNull();
  expect(of("passed")?.label).toBe("Check passed");
  expect(of("passed", "passed")?.label).toBe("Checks passed");
  expect(of("passed", "failed", "failed", "running")?.label).toBe("2 checks failed");
  expect(of("passed", "running")?.label).toBe("1 check running");
  expect(of("passed", "stale", "not-run")).toEqual({ state: "pending", label: "2 checks to run" });
  expect(of("stopped")?.state).toBe("pending");
});

test("the agent on a branch is its live run's, with what it's doing", () => {
  const run = (branch: string, endedAt: number | null): Run => ({ id: 1, taskId: null, repo: "/r", branch, worktree: "/w", shellId: "s1", agent: "claude", executor: "", startedAt: 0, agentSeenAt: null, endedAt, endReason: null });
  expect(agentOn([run("a", 5)], "a", {})).toBeNull();
  expect(agentOn([run("a", null)], "b", {})).toBeNull();
  const on = agentOn([run("a", null)], "a", { s1: { agent: "claude", busy: true, attention: false, asking: null } as never });
  expect(on?.line).toBe("claude · " + on?.status?.label);
  expect(on?.status?.id).toBe("working");
});
