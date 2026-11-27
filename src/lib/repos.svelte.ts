// The git repos inside the workspace's folder (find_repos), each with a summary for the tree and Source Control.
// The one Source Control is on (git.root, which follows the focused pane) is kept fresh by GitPanel every few
// seconds; the others are polled here, more slowly.
import { invoke } from "@tauri-apps/api/core";
import { app, setScope, type Repo } from "./state.svelte";
import { git } from "./GitPanel.svelte";
import { deepestRoot, emptyDeco, parseStatus, treeDecorations, type TreeDeco } from "./gitStatus";

export type RepoSum = { root: string; name: string; color: number; head: string; ahead: number; behind: number; changes: number; deco: TreeDeco; raw: string };
export const repos = $state({ list: [] as RepoSum[] });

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
  return { ...r, head: s.head === "(detached)" ? s.oid.slice(0, 7) : s.head, ahead: s.ahead, behind: s.behind, changes: s.files.length };
}

/** Tree marks for `path`: from the repo it is in. Source Control's repo has the richer ones (branch work included). */
export function decoOf(path: string): { root: string; deco: TreeDeco } | null {
  const r = repoFor(path);
  if (git.root && under(path, git.root) && (!r || git.root.length >= r.root.length)) return { root: git.root, deco: git.deco };
  return r ? { root: r.root, deco: r.deco } : null;
}

async function poll(r: RepoSum) {
  if (r.root === git.root) return;
  const raw = await invoke<string>("git", { cwd: r.root, args: ["status", "--porcelain=v2", "-z", "--branch", "--ignored=matching", "--untracked-files=all"] }).catch(() => null);
  if (raw === null || raw === r.raw) return;
  const s = parseStatus(raw);
  Object.assign(r, { raw, head: s.head === "(detached)" ? s.oid.slice(0, 7) : s.head, ahead: s.ahead, behind: s.behind, changes: s.files.length, deco: treeDecorations(s, r.root) });
  app.treeVersion++; // new or deleted files show up in the tree
}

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
      return had ? Object.assign(had, { color: (i % COLORS) + 1 }) : { root, name, color: (i % COLORS) + 1, head: "", ahead: 0, behind: 0, changes: 0, deco: emptyDeco(), raw: "" };
    });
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
    repos.list = [];
  };
}
