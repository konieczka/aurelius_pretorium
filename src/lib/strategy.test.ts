import { expect, test } from "bun:test";
import { backColumn, branchFor, cardState, fillPrompt, handoff, nextColumn, promptText, shelf, tally, titleOf, type Card, type Column, type Stage } from "./strategy";
import type { Run } from "./forum";

const run = (o: Partial<Run> = {}): Run => ({ id: 1, taskId: null, repo: "/r", branch: "feat/x", worktree: "/r-x", shellId: "s1", agent: "claude", executor: "", startedAt: 1, agentSeenAt: 2, endedAt: null, endReason: null, ...o });
const stage = (o: Partial<Stage> = {}): Stage => ({ id: 1, cardId: 1, columnId: 1, columnName: "Design", noteFile: "design.md", agent: "claude", input: "", prompt: "", dir: "/r-x", shellId: "s1", runId: 1, state: "started", summary: "", note: "", createdAt: 1, reportedAt: null, run: run(), ...o });
const card = (stages: Stage[], o: Partial<Card> = {}): Card => ({ id: 1, repo: "/r", worktree: "/r-x", branch: "feat/x", tip: "", title: "X", brief: "", columnId: 1, movedAt: 1, mergedSha: null, deliveredAt: null, createdAt: 1, stages, ahead: 0, ...o });
const sh = (o = {}) => ({ agent: "claude", busy: false, asking: null, doing: null, about: null, ...o });
const col = (id: number, name: string, o: Partial<Column> = {}): Column => ({ id, pos: id, name, agent: "claude", prompt: "", ask: "", note: "", backTo: null, delivers: false, ...o });

test("a card's state: asking beats its report, a report beats an idle agent", () => {
  const id = (c: Card, s?: ReturnType<typeof sh>) => cardState(c, s).id;
  expect(id(card([]))).toBe("placed");
  expect(id(card([stage()]), sh({ asking: "approval", about: "cargo test" }))).toBe("approval");
  expect(cardState(card([stage({ state: "done" })]), sh({ asking: "approval", about: "cargo test" })).line).toBe("cargo test");
  expect(id(card([stage()]), sh({ asking: "question" }))).toBe("question");
  expect(id(card([stage()]), sh({ busy: true }))).toBe("working");
  expect(id(card([stage({ state: "done", summary: "ok" })]), sh())).toBe("done");
  expect(id(card([stage({ state: "problem" })]), sh())).toBe("problem");
  expect(id(card([stage({ run: run({ agentSeenAt: null }) })]), undefined)).toBe("starting");
  expect(id(card([stage()]), sh())).toBe("your-turn");
  expect(id(card([stage({ run: run({ endedAt: 3, endReason: "agent_exited" }) })]), undefined)).toBe("no-agent");
});

test("a queued start waits for the agent before it, and says so when that one won't finish", () => {
  const q = stage({ id: 2, state: "queued", agent: "codex", columnName: "Implementation" });
  expect(cardState(card([stage(), q]), sh({ busy: true })).id).toBe("queued");
  expect(cardState(card([stage({ state: "done" }), q]), sh()).id).toBe("queued");
  expect(cardState(card([stage({ state: "problem" }), q]), sh()).id).toBe("didnt-start");
  expect(cardState(card([stage({ run: run({ endedAt: 5 }) }), q]), undefined).id).toBe("didnt-start");
  const refused = cardState(card([stage({ state: "done" }), { ...q, summary: "Nothing to deliver" }]), sh());
  expect([refused.id, refused.line]).toEqual(["didnt-start", "codex couldn't start: Nothing to deliver"]);
});

test("the tally counts what needs you, what's ready and what's working", () => {
  const s = [card([stage()]), card([stage({ state: "done" })]), card([stage()])].map((c, i) => cardState(c, [sh(), sh(), sh({ busy: true })][i]));
  expect(tally(s)).toEqual({ need: 1, ready: 1, working: 1 });
});

test("a prompt's variables are filled in, and a paragraph left empty goes", () => {
  const segs = fillPrompt("Build {branch}.\n\n{handoff}\n\n{input}", { branch: "feat/x", handoff: "", input: "Be quick" });
  expect(promptText(segs)).toBe("Build feat/x.\n\nBe quick");
  expect(segs.filter((s) => s.v).map((s) => s.t)).toEqual(["feat/x", "Be quick"]);
  expect(promptText(fillPrompt("Keep {unknown}", {}))).toBe("Keep {unknown}");
});

test("the handoff names the notes so far, and what the last step found wrong", () => {
  expect(handoff(card([]))).toBe("");
  const c = card([stage({ state: "done" }), stage({ id: 2, columnName: "Review", noteFile: "review.md", state: "problem", summary: "tests fail" })], { brief: "Do it" });
  expect(handoff(c)).toBe("What came before is in .pretorium/strategy/: brief.md, design.md, review.md. Read it first. Review found a problem: tests fail. Its note, review.md, says what's wrong.");
});

test("next and back columns: back is the setting, else the column before", () => {
  const cols = [col(1, "Design"), col(2, "Implementation"), col(3, "Review", { backTo: 2 }), col(4, "QA", { backTo: null })];
  expect(nextColumn(cols, 1)?.name).toBe("Implementation");
  expect(nextColumn(cols, 4)).toBeNull();
  expect(backColumn(cols, 3)?.name).toBe("Implementation");
  expect(backColumn(cols, 4)?.name).toBe("Review");
  expect(backColumn(cols, 1)).toBeNull();
});

test("names: a shelf worktree's title, and a new card's branch as the backend makes it", () => {
  expect(titleOf("feat/drop-files")).toBe("Drop files");
  expect(branchFor("  Drop files, then paths!")).toBe("feat/drop-files-then-paths");
  expect(branchFor("ąę")).toBe("feat/task");
  expect(branchFor("a".repeat(40))).toBe(`feat/${"a".repeat(32)}`);
});

test("the shelf: worktrees with no card or no column, never main, detached or bare", () => {
  const repos = [{ root: "/r", worktrees: [{ path: "/r", branch: "main" }, { path: "/r-a", branch: "a" }, { path: "/r-b", branch: "b" }, { path: "/r-c", branch: "detached" }, { path: "/r-d", branch: "d" }] }];
  const cards = [card([], { worktree: "/r-a", columnId: 1 }), card([], { id: 2, worktree: "/r-d", columnId: null })];
  expect(shelf(repos, cards).map((w) => [w.branch, w.card?.id ?? null])).toEqual([["b", null], ["d", 2]]);
});
