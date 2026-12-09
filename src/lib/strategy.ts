// Strategy: a board per workspace whose cards are git worktrees, and whose columns each have an agent with a prompt (see
// the backend's forum/strategy.rs). What a card shows is worked out here, fresh each time, from its stages, its run and its
// shell: only what the agents reported is stored.
import type { Shell } from "./agents.svelte";
import type { Run } from "./forum";

export type Column = { id: number; pos: number; name: string; agent: string; prompt: string; ask: string; note: string; backTo: number | null; delivers: boolean };
export type Stage = {
  id: number;
  cardId: number;
  columnId: number | null;
  columnName: string;
  noteFile: string;
  agent: string;
  input: string;
  prompt: string;
  dir: string;
  shellId: string | null;
  runId: number | null;
  state: "queued" | "started" | "done" | "problem";
  summary: string;
  note: string;
  createdAt: number;
  reportedAt: number | null;
  run: Run | null;
};
export type Card = {
  id: number;
  repo: string;
  worktree: string;
  branch: string;
  tip: string;
  title: string;
  brief: string;
  columnId: number | null;
  movedAt: number;
  mergedSha: string | null;
  deliveredAt: number | null;
  createdAt: number;
  stages: Stage[];
  ahead: number;
};
export type Board = { columns: Column[]; cards: Card[]; delivered: Card[]; mains: Record<string, { branch: string; tip: string }> };
export type StageStarted = { card: Card; stage: Stage; promptPath: string | null; prompt: string; setup: boolean; addDir: string | null };
/** What must hold before a card is delivered, each row in words whether it does or not, and what its agent will deal with. */
export type DeliveryCheck = { rows: { ok: boolean; text: string }[]; conflicts: string[]; tip: string; target: string };

/** The stage a card is at: its latest that got going (a queued one is waiting behind it). */
export const currentStage = (c: Card) => c.stages.findLast((s) => s.state !== "queued") ?? null;
export const queuedStage = (c: Card) => (c.stages.at(-1)?.state === "queued" ? c.stages.at(-1)! : null);

export type CardStateId = "queued" | "didnt-start" | "question" | "approval" | "working" | "done" | "problem" | "starting" | "your-turn" | "no-agent" | "placed";
export type CardState = { id: CardStateId; label: string; line: string; tone: "hot" | "busy" | "ready" | "rest" };

type ShellNow = Pick<Shell, "agent" | "busy" | "asking" | "doing" | "about"> | undefined;

/** What a card shows, first match wins. An agent's question beats its report: it's waiting on you now. */
export function cardState(c: Card, shell: ShellNow, name: (agent: string) => string = (a) => a): CardState {
  const s = currentStage(c);
  const q = queuedStage(c);
  const st = (id: CardStateId, label: string, tone: CardState["tone"], line = ""): CardState => ({ id, label, line, tone });
  if (q) {
    // Its start was refused when its turn came: why, from the backend
    if (q.summary) return st("didnt-start", "Didn't start", "hot", `${name(q.agent)} couldn't start: ${q.summary}`);
    // It waits for the agent before it to be done; anything else and it won't start by itself
    const waiting = !s || s.state === "done" || (s.state === "started" && !s.run?.endedAt);
    return waiting
      ? st("queued", "Queued", "rest", `${name(q.agent)} starts when ${s ? name(s.agent) : "the agent before"} is done`)
      : st("didnt-start", "Didn't start", "hot", `${name(q.agent)} was to start after ${s?.columnName ?? "the step before"}, which didn't finish`);
  }
  if (!s) return st("placed", "Not started", "rest");
  if (shell?.asking === "approval") return st("approval", "Wants your approval", "hot", shell.about ?? "");
  if (shell?.asking === "question") return st("question", "Asking you a question", "hot");
  if (shell?.busy) return st("working", "Working", "busy", shell.doing ?? "");
  if (s.state === "done") return st("done", "Done", "ready", s.summary);
  if (s.state === "problem") return st("problem", "Found a problem", "hot", s.summary);
  if (s.run && !s.run.endedAt && !s.run.agentSeenAt) return st("starting", "Starting", "busy");
  if (shell?.agent) return st("your-turn", "Your turn", "hot", "It stopped without reporting");
  return st("no-agent", "No agent running", "rest");
}

const NEED = new Set<CardStateId>(["question", "approval", "your-turn", "problem", "didnt-start"]);
/** The header's counts: cards that need you, that are ready to move on, that are working. */
export function tally(states: CardState[]) {
  const n = (f: (s: CardState) => boolean) => states.filter(f).length;
  return { need: n((s) => NEED.has(s.id)), ready: n((s) => s.id === "done"), working: n((s) => s.id === "working" || s.id === "starting") };
}

export type Seg = { t: string; v: boolean }; // v: filled in from a variable
/** A column's prompt with its variables filled in, in pieces so the filled-in ones can be marked. A paragraph left empty
 * (only a variable with nothing in it) goes. */
export function fillPrompt(template: string, vars: Record<string, string>): Seg[] {
  const out: Seg[] = [];
  const paras = template.split(/\n{2,}/).map((p) =>
    p
      .split(/(\{[a-z]+\})/)
      .filter((t) => t !== "")
      .map((t): Seg => (/^\{[a-z]+\}$/.test(t) && t.slice(1, -1) in vars ? { t: vars[t.slice(1, -1)].trim(), v: true } : { t, v: false })),
  );
  for (const p of paras.filter((p) => p.some((s) => s.t.trim()))) {
    if (out.length) out.push({ t: "\n\n", v: false });
    out.push(...p.filter((s) => s.t));
  }
  return out;
}
export const promptText = (segs: Seg[]) => segs.map((s) => s.t).join("");

/** What an agent starting on `c` is told of the steps before: where their notes are, and what the last one found wrong. */
export function handoff(c: Card): string {
  const done = c.stages.filter((s) => (s.state === "done" || s.state === "problem") && s.noteFile);
  const files = [...new Set([...(c.brief ? ["brief.md"] : []), ...done.map((s) => s.noteFile)])];
  if (!files.length) return "";
  const last = currentStage(c);
  const lines = [`What came before is in .pretorium/strategy/: ${files.join(", ")}. Read it first.`];
  if (last?.state === "problem") lines.push(`${last.columnName} found a problem${last.summary ? `: ${last.summary}` : ""}. Its note, ${last.noteFile}, says what's wrong.`);
  return lines.join(" ");
}

export const columnIndex = (cols: Column[], id: number | null) => cols.findIndex((k) => k.id === id);
export const nextColumn = (cols: Column[], id: number | null) => {
  const i = columnIndex(cols, id);
  return i < 0 ? null : (cols[i + 1] ?? null);
};
/** Where a card goes when its agent finds a problem: the column's setting, else the one before. */
export function backColumn(cols: Column[], id: number | null) {
  const i = columnIndex(cols, id);
  if (i < 0) return null;
  return cols.find((k) => k.id === cols[i].backTo) ?? cols[i - 1] ?? null;
}

/** A name for a worktree found on the shelf: its branch's last part, in words. */
export function titleOf(branch: string) {
  const s = branch.slice(branch.lastIndexOf("/") + 1).replace(/[-_]+/g, " ").trim();
  return s ? s[0].toUpperCase() + s.slice(1) : branch;
}
/** The branch a new card's worktree gets, as the backend's `gitops::slug` makes it (it adds a number if taken). */
export function branchFor(name: string) {
  const s = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+/, "")
    .slice(0, 32)
    .replace(/-+$/, "");
  return `feat/${s || "task"}`;
}

/** Worktrees not on the board, or on it with no column: the shelf. The main checkout, detached ones and bare ones never are. */
export function shelf(repoList: { root: string; worktrees: { path: string; branch: string }[] }[], cards: Card[]) {
  const placed = new Map(cards.map((c) => [c.worktree, c]));
  return repoList.flatMap((r) =>
    r.worktrees
      .slice(1)
      .filter((w) => w.branch !== "detached" && w.branch !== "bare" && (placed.get(w.path)?.columnId ?? null) === null)
      .map((w) => ({ repo: r.root, path: w.path, branch: w.branch, card: placed.get(w.path) ?? null })),
  );
}
