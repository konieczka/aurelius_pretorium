// The Forum's pure logic: what it shows, worked out from git's and the backend's answers.

export type ForumTab = "tasks" | "reviews" | "branches";

export type ForumProject = { key: string; name: string };

type RepoLook = { root: string; main: string };

/** The git projects among `folders`, one each however many worktrees are open, by name. `repos` has what's known so far:
 * a folder not looked at yet, or not a git checkout, isn't a project. */
export function forumProjects(folders: string[], repos: Record<string, RepoLook | undefined>): ForumProject[] {
  const keys = new Set(folders.flatMap((f) => {
    const r = repos[f];
    return r?.root ? [r.main || r.root] : [];
  }));
  return [...keys].map((key) => ({ key, name: key.slice(key.lastIndexOf("/") + 1) })).sort((a, b) => a.name.localeCompare(b.name) || a.key.localeCompare(b.key));
}
