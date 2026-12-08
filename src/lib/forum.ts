// The Forum's pure logic: what it shows, worked out from git's and the backend's answers.
import type { Shell } from "./agents.svelte";
import type { Worktree } from "./gitOps";

export type ForumTab = "pulls" | "issues" | "branches";
/** Which side the Forum shows: the GitHub remote, or the local repository. */
export type ForumSource = "github" | "local";

export type ForumProject = { key: string; name: string };

type RepoLook = { root: string; main: string };

/** A workspace's git project: the first of `folders` (its own, then the repos inside it) that git can read, by its main
 * checkout, whichever worktree is open. `null` when none is one, undefined until that's known. `repos` has what's known so
 * far; `look` is the folders to look up, in order, up to the one that decides. */
export function forumProject(folders: string[], repos: Record<string, RepoLook | undefined>): { project: ForumProject | null | undefined; look: string[] } {
  const i = folders.findIndex((f) => repos[f]?.root !== "");
  if (i < 0) return { project: null, look: folders };
  const look = folders.slice(0, i + 1);
  const r = repos[folders[i]];
  if (!r) return { project: undefined, look };
  const key = r.main || r.root;
  return { project: { key, name: key.slice(key.lastIndexOf("/") + 1) }, look };
}

/** A task, as the backend's store has it. */
export type Task = {
  id: number;
  repo: string;
  num: number;
  title: string;
  body: string;
  state: "open" | "done" | "dropped";
  branch: string | null;
  worktree: string | null;
  mergedSha: string | null;
  createdAt: number;
  updatedAt: number;
};

/** A local pull request, as `.pretorium/pulls` has it (gh's field names). */
export type LocalPull = { number: number; title: string; state: "open" | "closed" | "merged"; headRefName?: string; baseRefName?: string; isDraft?: boolean; issue?: number; github?: number };

/** An agent's stint at some work, as the backend's store has it. */
export type Run = {
  id: number;
  taskId: number | null;
  repo: string;
  branch: string;
  worktree: string;
  shellId: string;
  agent: string;
  executor: string;
  startedAt: number;
  agentSeenAt: number | null;
  endedAt: number | null;
  endReason: string | null;
};

export type RepoSettings = { setupCmd: string; checks: { name: string; command: string }[]; mergeStrategy: string };

/** A task's latest run. `runs` come latest first. */
export const latestRun = (runs: Run[], taskId: number) => runs.find((r) => r.taskId === taskId);

export type TaskStatusId = "draft" | "starting" | "working" | "needs-you" | "your-turn" | "interrupted" | "didnt-start" | "conflicts" | "ready" | "stopped" | "merged" | "done" | "dropped";
const STATUS_LABELS: Record<TaskStatusId, string> = {
  draft: "Draft",
  starting: "Starting",
  working: "Working",
  "needs-you": "Needs you",
  "your-turn": "Your turn",
  interrupted: "Interrupted",
  "didnt-start": "Didn't start",
  conflicts: "Conflicts",
  ready: "Ready",
  stopped: "Stopped",
  merged: "Merged",
  done: "Done",
  dropped: "Dropped",
};

type ShellNow = Pick<Shell, "agent" | "busy" | "attention" | "asking">;

/** What a live run's agent is up to, from its terminal. */
function liveStatus(shell: ShellNow | undefined): TaskStatusId {
  if (!shell?.agent) return "starting";
  if (shell.asking || shell.attention) return "needs-you";
  return shell.busy ? "working" : "your-turn";
}

/** A review's line in the list: what its agent is doing, if one is running, else whether it conflicts. */
export function reviewStatus(live: Run | undefined, shell: ShellNow | undefined, conflicted: boolean) {
  const id = live ? liveStatus(shell) : conflicted ? "conflicts" : null;
  return id && { id, label: STATUS_LABELS[id] };
}

/** The agent working on `branch` now, if one is, and what it's doing; as a line: "claude · working". */
export function agentOn(runs: Run[], branch: string, shellsNow: Record<string, ShellNow | undefined>) {
  const live = runs.find((r) => r.branch === branch && !r.endedAt);
  if (!live) return null;
  const status = reviewStatus(live, shellsNow[live.shellId], false);
  return { agent: live.agent, status, line: `${live.agent}${status ? ` · ${status.label}` : ""}` };
}

/** What to show for a task, worked out fresh each time: only its being open, done or dropped is stored. An agent idle at
 * its prompt hasn't finished, it's waiting for you: "Your turn". `changed`: its branch has work main doesn't. `conflicted`: that
 * work conflicts with main. */
export function taskStatus(task: Task, run: Run | undefined, shell: Pick<Shell, "agent" | "busy" | "attention" | "asking"> | undefined, changed: boolean, conflicted = false) {
  const id = ((): TaskStatusId => {
    if (task.state === "done") return task.mergedSha ? "merged" : "done";
    if (task.state === "dropped") return "dropped";
    if (!run) return "draft";
    if (!run.endedAt) return liveStatus(shell);
    if (run.endReason === "interrupted") return "interrupted";
    if (run.endReason === "never_started") return "didnt-start";
    if (conflicted) return "conflicts";
    return changed ? "ready" : "stopped";
  })();
  return { id, label: STATUS_LABELS[id] };
}

/** What an agent is told when it's started on a task. Starts with words, not the title: a title starting with a hyphen would
 * read as an option on the agent's command line. */
export const taskPrompt = (t: Pick<Task, "num" | "title" | "body">) =>
  [
    `Task T-${t.num}: ${t.title}`,
    t.body.trim(),
    "You're on a branch of your own, in a worktree of your own. Commit your work here as you go. Don't merge or push it: it will be reviewed first.",
  ]
    .filter(Boolean)
    .join("\n\n");

/** What a reviewer said about a branch, as the backend's store has it. */
export type Comment = {
  id: number;
  repo: string;
  branch: string;
  path: string;
  line: number | null; // on the new side; none = the whole file
  lineText: string | null;
  tipSha: string;
  body: string;
  createdAt: number;
  sentAt: number | null;
  resolvedAt: number | null;
};

/** Comments the agent hasn't been told yet. */
export const unsentComments = (all: Comment[]) => all.filter((c) => !c.sentAt && !c.resolvedAt);

/** The line a comment belongs on in `doc` (its lines) now that the branch may have moved: where it was if that line is still
 * there, else the nearest with the same text. null: it's about the whole file, or its line is gone. */
export function reanchor(doc: string[], c: Pick<Comment, "line" | "lineText">): number | null {
  if (c.line === null) return null;
  if (doc[c.line - 1] === c.lineText) return c.line;
  let best: number | null = null;
  doc.forEach((text, i) => {
    if (text === c.lineText && (best === null || Math.abs(i + 1 - c.line!) < Math.abs(best - c.line!))) best = i + 1;
  });
  return best;
}

/** What an agent is told about a review's comments. It's quoted line text and not only numbers, as its numbers may have
 * moved on by the time it reads this. */
export function feedbackText(comments: Pick<Comment, "path" | "line" | "lineText" | "body">[]) {
  const items = comments.map((c) => {
    const at = c.line === null ? c.path : `${c.path}:${c.line}`;
    const quoted = c.lineText?.trim() ? ` (\`${c.lineText.trim()}\`)` : "";
    return `- ${at}${quoted}\n  ${c.body.replaceAll("\n", "\n  ")}`;
  });
  return `Review comments on your work. Address each one, then commit:\n\n${items.join("\n\n")}`;
}

/** One go of one of a repo's checks on a branch, as the backend's store has it. */
export type Check = {
  id: number;
  repo: string;
  branch: string;
  name: string;
  tipSha: string;
  clean: boolean; // nothing was uncommitted when it ran
  status: "running" | "passed" | "failed" | "cancelled" | "interrupted";
  exitCode: number | null;
  logPath: string | null;
  startedAt: number;
  endedAt: number | null;
};

export const checkLines = "test: bun test\nlint: bun run lint";

/** The Configure box's text: a check a line, "name: command". */
export function parseCheckLines(text: string) {
  const seen = new Set<string>();
  return text.split("\n").flatMap((line) => {
    const i = line.indexOf(":");
    const name = line.slice(0, Math.max(i, 0)).trim();
    const command = line.slice(i + 1).trim();
    if (i < 1 || !name || !command || seen.has(name)) return [];
    seen.add(name);
    return [{ name, command }];
  });
}
export const formatCheckLines = (checks: { name: string; command: string }[]) => checks.map((c) => `${c.name}: ${c.command}`).join("\n");

export type CheckRowState = "not-run" | "running" | "passed" | "failed" | "stale" | "stopped";

/** How a check stands for the work as it is now. A result counts only for what it tested: it's stale once the branch has
 * moved on, or if the work had (or has) anything uncommitted, which it couldn't vouch for. */
export function checkState(check: Check | undefined, tip: string, dirty: number): CheckRowState {
  if (!check) return "not-run";
  if (check.status === "running") return "running";
  if (check.status === "cancelled" || check.status === "interrupted") return "stopped";
  if (check.tipSha !== tip || !check.clean || dirty > 0) return "stale";
  return check.status;
}

const CHECK_LABELS: Record<CheckRowState, string> = { "not-run": "Not run", running: "Running", passed: "Passed", failed: "Failed", stale: "Out of date", stopped: "Stopped" };

/** The repo's checks, with how each stands on this branch. A check that was since removed from the repo's isn't listed. */
export function checkRows(configured: { name: string; command: string }[], checks: Check[], tip: string, dirty: number) {
  return configured.map((c) => {
    const check = checks.find((k) => k.name === c.name);
    const state = checkState(check, tip, dirty);
    return { ...c, check, state, label: CHECK_LABELS[state] };
  });
}

/** Whether a branch would merge, as the backend's pre-check has it. */
export type Mergeable = { conflicts: string[]; targetAt: string | null; targetDirty: boolean };

/** Why a merge can't go ahead now, in words, or null if it can. Conflicts have their own part of the box. */
export function mergeBlock(m: Mergeable, uncommitted: number, hasCommits: boolean, hasWork = true) {
  if (!hasCommits) return "This branch is gone.";
  if (!hasWork && !uncommitted) return "Nothing to merge yet: this branch has no commits main doesn't.";
  if (uncommitted) return `This branch has ${uncommitted} uncommitted file${uncommitted === 1 ? "" : "s"}, which wouldn't be part of the merge. Commit them first.`;
  if (m.targetDirty) return `${m.targetAt} has uncommitted changes, and the merge would happen there. Commit or stash them, then merge.`;
  return null;
}

/** What an agent is told to do about conflicts. On its own branch, so unlike conflictPrompt's mid-merge handoff this one finishes. */
export const resolvePrompt = (main: string, files: string[]) =>
  `This branch conflicts with ${main} in: ${files.join(", ")}. Merge ${main} into this branch, resolve every conflict by working out what each side intended and keeping both, check that the project still builds and its tests pass, and commit the merge here. Don't push, and don't merge into ${main}.`;

/** A branch's checks in a few words for the list, or null if the repo has none. The worst of them is what's said. */
export function checksSummary(rows: { state: CheckRowState }[]) {
  if (!rows.length) return null;
  const count = (s: CheckRowState) => rows.filter((r) => r.state === s).length;
  const of = (n: number, what: string) => `${n} check${n === 1 ? "" : "s"} ${what}`;
  if (count("failed")) return { state: "failed" as const, label: of(count("failed"), "failed") };
  if (count("running")) return { state: "running" as const, label: of(count("running"), "running") };
  if (count("passed") === rows.length) return { state: "passed" as const, label: rows.length === 1 ? "Check passed" : "Checks passed" };
  return { state: "pending" as const, label: of(rows.length - count("passed"), "to run") };
}

export type Head = { name: string; tip: string; time: number; subject: string };
export const HEAD_FORMAT = "%(refname:short)%09%(objectname)%09%(committerdate:unix)%09%(subject)";

/** `git for-each-ref --format=HEAD_FORMAT refs/heads`. */
export function parseHeads(out: string): Head[] {
  return out
    .split("\n")
    .filter(Boolean)
    .map((l) => {
      const [name, tip, time, ...subject] = l.split("\t");
      return { name, tip, time: +time, subject: subject.join("\t") };
    });
}

export type Commit = { sha: string; author: string; time: number; subject: string };
export const COMMIT_FORMAT = "%h%x09%an%x09%ct%x09%s";

/** `git log --format=COMMIT_FORMAT`. */
export function parseCommits(out: string): Commit[] {
  return out
    .split("\n")
    .filter(Boolean)
    .map((l) => {
      const [sha, author, time, ...subject] = l.split("\t");
      return { sha, author, time: +time, subject: subject.join("\t") };
    });
}

export type DiffSize = { files: number; added: number; removed: number };

/** `git diff --shortstat`: " 2 files changed, 5 insertions(+), 1 deletion(-)"; empty when nothing changed. */
export function parseShortstat(out: string): DiffSize {
  const n = (word: string) => +(out.match(new RegExp(`(\\d+) ${word}`))?.[1] ?? 0);
  return { files: n("files? changed"), added: n("insertions?"), removed: n("deletions?") };
}

/** A branch with work to look at. */
export type Review = {
  branch: string;
  tip: string;
  time: number;
  subject: string;
  worktree: string | null;
  task: Task | null;
  ahead: boolean; // it has commits the main branch doesn't
  dirty: number; // uncommitted files in its worktree
};

/** What the Reviews and Branches tabs list, latest first. Reviews: a branch's work that someone is on, so it has a task or
 * a worktree, and there's something to see. Branches: the rest that main doesn't have. Finished and dropped tasks don't
 * hold a branch up as a review. */
export function forumLists(heads: Head[], unmerged: Set<string>, worktrees: Worktree[], main: string | null, tasks: Task[], dirty: Record<string, number>) {
  const reviews: Review[] = [];
  const branches: Head[] = [];
  for (const h of heads) {
    if (h.name === main) continue;
    // Merged here: squashed work still looks unmerged to git, and isn't anything to do
    if (tasks.some((t) => t.branch === h.name && t.mergedSha)) continue;
    const task = tasks.find((t) => t.branch === h.name && t.state === "open") ?? null;
    const worktree = worktrees.find((w) => w.branch === h.name)?.path ?? task?.worktree ?? null;
    const ahead = unmerged.has(h.name);
    const changed = (worktree && dirty[worktree]) || 0;
    if ((task || worktree) && (task || ahead || changed)) reviews.push({ branch: h.name, tip: h.tip, time: h.time, subject: h.subject, worktree, task, ahead, dirty: changed });
    else if (ahead) branches.push(h);
  }
  const latest = (a: { time: number }, b: { time: number }) => b.time - a.time;
  return { reviews: reviews.sort(latest), branches: branches.sort(latest) };
}

/** Lines of `git status --porcelain`, which is how many files aren't committed. */
export const dirtyCount = (porcelain: string) => porcelain.split("\n").filter(Boolean).length;
