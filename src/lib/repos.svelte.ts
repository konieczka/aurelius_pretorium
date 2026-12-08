// The git repos inside the workspace's folder (find_repos), each with a summary for the tree and Source Control.
// The one Source Control is on (git.root, which follows the focused pane) is kept fresh by GitPanel every few
// seconds; the others are polled here, more slowly.
import { invoke } from "@tauri-apps/api/core";
import { app, setScope, type Repo } from "./state.svelte";
import { git } from "./GitPanel.svelte";
import { deepestRoot, emptyDeco, parseStatus, treeDecorations, type TreeDeco } from "./gitStatus";
import { navTree, parseLines, parseRefs, parseWorktrees, REF_ARGS, type Ref } from "./gitOps";
import { mainBranch } from "./gitBranch";
import { refreshDiff } from "./agents.svelte";

/** A checkout of a repo, for Source Control's list. The first of a repo's is its main checkout. */
export type WtSum = { path: string; branch: string; ahead: number; behind: number; changes: number; upstream: boolean; done: boolean };
export type RepoSum = {
  root: string;
  name: string;
  color: number;
  head: string;
  ahead: number;
  behind: number;
  changes: number;
  upstream: boolean;
  deco: TreeDeco;
  raw: string;
  worktrees: WtSum[];
  loose: Ref[]; // branches with no worktree, newest first
};
/** `of` is the folder `list` was found in, "" until the scan is done: an empty list then means it has none. */
export const repos = $state({ of: "", list: [] as RepoSum[] });

const COLORS = 6; // --repo-1 … --repo-6 in app.css
const under = (p: string, root: string) => p === root || p.startsWith(root + "/");

/** The repo of the folder that `path` is in: the deepest one containing it. */
export const repoFor = (path: string): RepoSum | undefined => deepestRoot(repos.list, path);

/** Color (1…6, 0 = none) of a checkout: its repo's, or for a worktree outside the folder, its main checkout's. */
export const colorOf = (r: Repo | undefined) => (r?.root ? (repoFor(r.root) ?? (r.main ? repoFor(r.main) : undefined))?.color ?? 0 : 0);

/** What a repo's header shows: live from Source Control's own status for the one it's on, else the last poll. */
export function summary(r: RepoSum) {
  const s = r.root === git.root ? git.status : null;
  if (!s) return r;
  return { ...r, head: s.head === "(detached)" ? s.oid.slice(0, 7) : s.head, ahead: s.ahead, behind: s.behind, changes: s.files.length, upstream: !!s.upstream };
}

/** A worktree's row: live from Source Control for the one it's on; the main checkout's numbers are its repo's. */
export function wtSummary(r: RepoSum, w: WtSum): WtSum {
  const s = w.path === git.root ? git.status : null;
  if (s) return { ...w, ahead: s.ahead, behind: s.behind, changes: s.files.length, upstream: !!s.upstream };
  if (w.path !== r.root) return w;
  const m = summary(r);
  return { ...w, ahead: m.ahead, behind: m.behind, changes: m.changes, upstream: m.upstream };
}

/** The repos to list: a linked worktree that find_repos found inside the folder shows under its repo instead. */
export const navRepos = () => repos.list.filter((r) => !repos.list.some((o) => o !== r && o.worktrees.slice(1).some((w) => w.path === r.root)));

/** Tree marks for `path`: from the repo it is in. Source Control's repo has the richer ones (branch work included). */
export function decoOf(path: string): { root: string; deco: TreeDeco } | null {
  const r = repoFor(path);
  if (git.root && under(path, git.root) && (!r || git.root.length >= r.root.length)) return { root: git.root, deco: git.deco };
  return r ? { root: r.root, deco: r.deco } : null;
}

const runIn = (cwd: string, args: string[]) => invoke<string>("git", { cwd, args });

async function poll(r: RepoSum) {
  await Promise.all([pollStatus(r), pollTree(r)]);
}

async function pollStatus(r: RepoSum) {
  if (r.root === git.root) return;
  const raw = await runIn(r.root, ["status", "--porcelain=v2", "-z", "--branch", "--ignored=matching", "--untracked-files=all"]).catch(() => null);
  if (raw === null || raw === r.raw) return;
  const s = parseStatus(raw);
  Object.assign(r, { raw, head: s.head === "(detached)" ? s.oid.slice(0, 7) : s.head, ahead: s.ahead, behind: s.behind, changes: s.files.length, upstream: !!s.upstream, deco: treeDecorations(s, r.root) });
  app.treeVersion++; // new or deleted files show up in the tree
}

/** The repo's worktrees (each with its own status and diff against main) and its branches that have none. */
async function pollTree(r: RepoSum) {
  const main = await mainBranch(r.root);
  const [wtOut, refOut, mergedOut] = await Promise.all([
    runIn(r.root, ["worktree", "list", "--porcelain"]).catch(() => ""),
    runIn(r.root, REF_ARGS).catch(() => ""),
    main ? runIn(r.root, ["branch", "--merged", main, "--format=%(refname:short)"]).catch(() => "") : "",
  ]);
  const t = navTree(parseWorktrees(wtOut).filter((w) => w.branch !== "bare"), parseRefs(refOut), parseLines(mergedOut));
  r.worktrees = await Promise.all(
    t.worktrees.map(async (w, i): Promise<WtSum> => {
      const had = r.worktrees.find((x) => x.path === w.path);
      const row = { path: w.path, branch: w.branch, done: w.done, ahead: had?.ahead ?? 0, behind: had?.behind ?? 0, changes: had?.changes ?? 0, upstream: had?.upstream ?? false };
      if (i === 0 || w.path === git.root) return row; // the main checkout's numbers are the repo's; Source Control's are live
      refreshDiff(w.path);
      const raw = await runIn(w.path, ["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"]).catch(() => null);
      if (raw === null) return row;
      const s = parseStatus(raw);
      return { ...row, ahead: s.ahead, behind: s.behind, changes: s.files.length, upstream: !!s.upstream };
    }),
  );
  r.loose = t.loose;
}

/** Re-read every repo's list now (after adding or removing a worktree). */
export const refreshRepos = () => Promise.all(repos.list.map(poll));

/** Find the workspace folder's repos and keep their summaries fresh (run as an effect: re-runs per workspace). */
export function watchRepos() {
  const ws = app.workspace;
  if (!ws) return;
  let alive = true;
  const scan = async () => {
    const roots = await invoke<string[]>("find_repos", { root: ws }).catch(() => [] as string[]);
    if (!alive) return;
    repos.list = roots.map((root, i) => {
      const had = repos.list.find((r) => r.root === root);
      const name = root === ws ? ws.slice(ws.lastIndexOf("/") + 1) : root.slice(ws.length + 1);
      return had ? Object.assign(had, { color: (i % COLORS) + 1 }) : { root, name, color: (i % COLORS) + 1, head: "", ahead: 0, behind: 0, changes: 0, upstream: false, deco: emptyDeco(), raw: "", worktrees: [], loose: [] };
    });
    repos.of = ws;
    // A folder that isn't a repo itself: Source Control starts on the first one inside it.
    if (!app.scope && roots.length && !roots.includes(ws)) setScope(roots[0]);
    repos.list.forEach(poll);
  };
  scan();
  const t = setInterval(() => document.hasFocus() && repos.list.forEach(poll), 15000);
  window.addEventListener("focus", scan); // repos cloned or removed meanwhile
  return () => {
    alive = false;
    clearInterval(t);
    window.removeEventListener("focus", scan);
    repos.of = "";
    repos.list = [];
  };
}
