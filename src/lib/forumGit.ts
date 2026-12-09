// What the Forum reads from git. Each look runs git a handful of times, so it's only done while the page is open, and a
// branch's size is kept: it can't change while its tip and main's stay put.
import { invoke } from "@tauri-apps/api/core";
import { COMMIT_FORMAT, dirtyCount, forumLists, HEAD_FORMAT, parseCommits, parseHeads, parseShortstat, type Check, type DiffSize, type Head, type LocalPull, type Mergeable, type RepoSettings, type Review, type Run, type Task } from "./forum";
import { mainBranch } from "./gitBranch";
import { parseWorktrees } from "./gitOps";

const run = (cwd: string, args: string[]) => invoke<string>("git", { cwd, args });

export type ForumData = { repo: string; main: string | null; mainTip: string; reviews: Review[]; branches: Head[]; tasks: Task[]; runs: Run[]; sizes: Record<string, DiffSize>; conflicted: Set<string>; checks: Check[]; configured: RepoSettings["checks"]; mergeStrategy: string; pulls: LocalPull[] };

const sizes = new Map<string, DiffSize>();
const conflicts = new Map<string, boolean>();

/** A review's size against main: the same answer for as long as `mainTip` and `tip` stand. */
async function sizeOf(at: string, mainTip: string, tip: string) {
  const key = `${at}\0${mainTip}\0${tip}`;
  const known = sizes.get(key);
  if (known) return known;
  const mb = (await run(at, ["merge-base", mainTip, tip])).trim();
  const size = parseShortstat(await run(at, ["diff", "--shortstat", mb, tip]));
  if (sizes.size >= 500) sizes.clear();
  sizes.set(key, size);
  return size;
}

/** Whether a review conflicts with main: the same answer for as long as their tips stand. */
export async function conflictsWithMain(at: string, main: string, mainTip: string, tip: string) {
  const key = `${at}\0${mainTip}\0${tip}`;
  const known = conflicts.get(key);
  if (known !== undefined) return known;
  const { conflicts: files } = await invoke<Mergeable>("review_mergeable", { repo: at, target: main, tip });
  if (conflicts.size >= 500) conflicts.clear();
  conflicts.set(key, files.length > 0);
  return files.length > 0;
}

/** Everything the page's lists show for the repo whose main checkout is `at`. Only reviews get a size: a repo can have
 * hundreds of branches, and they'd cost processes for each. */
export async function loadForum(at: string): Promise<ForumData> {
  const main = await mainBranch(at);
  const [headsOut, unmergedOut, worktreesOut, tasks, runs, checks, settings, pulls] = await Promise.all([
    run(at, ["for-each-ref", `--format=${HEAD_FORMAT}`, "refs/heads"]),
    main ? run(at, ["for-each-ref", "--format=%(refname:short)", `--no-merged=${main}`, "refs/heads"]) : Promise.resolve(""),
    run(at, ["worktree", "list", "--porcelain"]),
    invoke<Task[]>("task_list", { repo: at }).catch(() => [] as Task[]),
    invoke<Run[]>("run_list", { repo: at }).catch(() => [] as Run[]),
    invoke<Check[]>("check_latest", { repo: at }).catch(() => [] as Check[]),
    invoke<RepoSettings>("repo_settings_get", { repo: at }).catch(() => null),
    invoke<LocalPull[] | null>("pull_list", { repo: at }).then((p) => p ?? [], () => [] as LocalPull[]),
  ]);
  const heads = parseHeads(headsOut);
  const worktrees = parseWorktrees(worktreesOut);
  const dirty = Object.fromEntries(
    await Promise.all(
      // A worktree can be gone from disk while git still lists it: nothing to count there.
      worktrees.map(async (w) => [w.path, await run(w.path, ["status", "--porcelain"]).then(dirtyCount, () => 0)] as const),
    ),
  );
  const { reviews, branches } = forumLists(heads, new Set(unmergedOut.split("\n").filter(Boolean)), worktrees, main, tasks, dirty);
  const mainTip = heads.find((h) => h.name === main)?.tip ?? "";
  const sized = await Promise.all(reviews.filter((r) => r.ahead && mainTip).map(async (r) => [r.branch, await sizeOf(at, mainTip, r.tip).catch(() => ({ files: 0, added: 0, removed: 0 }))] as const));
  // An old git can't tell: then nothing shows as conflicted here, and the review's merge box says why
  const conflicted = await Promise.all(reviews.filter((r) => r.ahead && mainTip).map((r) => conflictsWithMain(at, main!, mainTip, r.tip).then((c) => (c ? [r.branch] : []), () => [])));
  return { repo: at, main, mainTip, reviews, branches, tasks, runs, sizes: Object.fromEntries(sized), conflicted: new Set(conflicted.flat()), checks, configured: settings?.checks ?? [], mergeStrategy: settings?.mergeStrategy ?? "merge", pulls };
}

/** The commits `branch` has that `main` doesn't, latest first. */
export const commitsOf = (at: string, main: string, branch: string) => run(at, ["log", `--format=${COMMIT_FORMAT}`, "--max-count=200", `${main}..${branch}`]).then(parseCommits);
