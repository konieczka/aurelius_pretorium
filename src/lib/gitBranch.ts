// A branch's own work, read from its commits: what it changed since it split off the main branch. Nothing here needs the
// branch checked out: `at` is any checkout of the repo, `head` any ref in it.
import { invoke } from "@tauri-apps/api/core";
import { defaultBranch, parseNameStatus, type BranchChanges } from "./gitOps";

const run = (cwd: string, args: string[]) => invoke<string>("git", { cwd, args });

/** The repo's main branch, or null when there's none to compare with. */
export async function mainBranch(at: string) {
  const [originHead, locals] = await Promise.all([
    run(at, ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]).catch(() => ""),
    run(at, ["for-each-ref", "--format=%(refname:short)", "refs/heads"]).catch(() => ""),
  ]);
  return defaultBranch(originHead, locals.split("\n").filter(Boolean));
}

/** What `head` added on top of the main branch; null when it is the main branch, or has nothing of its own. */
export async function branchChanges(at: string, head: string): Promise<BranchChanges | null> {
  try {
    const base = await mainBranch(at);
    if (!base || base === head) return null;
    const [mb, tip] = (await Promise.all([run(at, ["merge-base", base, head]), run(at, ["rev-parse", head])])).map((s) => s.trim());
    if (mb === tip) return null;
    const [files, commits] = await Promise.all([run(at, ["diff", "--name-status", "-M", mb, tip]), run(at, ["rev-list", "--count", `${base}..${head}`])]);
    return { base, mb, tip, commits: +commits.trim() || 0, files: parseNameStatus(files) };
  } catch {
    return null;
  }
}
