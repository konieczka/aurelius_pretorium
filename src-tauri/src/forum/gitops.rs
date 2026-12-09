//! The git the Forum changes things with: run here, not by the windows, so that several windows can't race. Reads stay
//! in the frontend (forumGit.ts).
use crate::{git_output, git_sync, Res};
use std::path::Path;

/// A task's title as part of a branch and folder name: letters, digits and single hyphens, not too long.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 32 {
            break;
        }
    }
    match out.trim_end_matches('-') {
        "" => "task".into(),
        s => s.to_string(),
    }
}

/// Where task `num` works: its branch, and a worktree beside the main checkout, named as the Git panel names them
/// (<main>-<branch>, its slash a hyphen), so that it groups with its project everywhere else.
pub fn names(repo: &str, num: i64, title: &str) -> (String, String) {
    let name = format!("T-{num}-{}", slug(title));
    (format!("agent/{name}"), format!("{repo}-agent-{name}"))
}

/// Where a branch with no task would get a worktree: the Git panel's rule again.
pub fn worktree_of_branch(repo: &str, branch: &str) -> String {
    let name: String = branch.chars().map(|c| if c.is_alphanumeric() || "_.-".contains(c) { c } else { '-' }).collect();
    format!("{repo}-{name}")
}

/// `git worktree list --porcelain`: (path, branch) of those on a branch, the main checkout first.
pub fn worktrees(repo: &str) -> Res<Vec<(String, String)>> {
    let out = git_sync(repo, &strs(&["worktree", "list", "--porcelain"]))?;
    Ok(out
        .split("\n\n")
        .filter_map(|block| {
            let path = block.lines().find_map(|l| l.strip_prefix("worktree "))?;
            let branch = block.lines().find_map(|l| l.strip_prefix("branch refs/heads/"))?;
            Some((path.to_string(), branch.to_string()))
        })
        .collect())
}

fn strs(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

pub fn branch_exists(repo: &str, branch: &str) -> bool {
    git_sync(repo, &strs(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")])).is_ok()
}

/// Where `branch` is checked out, if it is, and that folder is still there.
pub fn worktree_of(repo: &str, branch: &str) -> Res<Option<String>> {
    Ok(worktrees(repo)?.into_iter().find(|(p, b)| b == branch && Path::new(p).is_dir()).map(|(p, _)| p))
}

/// Commit everything uncommitted in `worktree` (what .gitignore lets through), and say the new commit. Hooks run, as they
/// would for a commit by hand.
pub fn commit_all(worktree: &str, message: &str) -> Res<String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("A commit needs a message".into());
    }
    git_sync(worktree, &strs(&["add", "-A"]))?;
    if git_sync(worktree, &strs(&["status", "--porcelain"]))?.trim().is_empty() {
        return Err("There's nothing to commit".into());
    }
    git_sync(worktree, &strs(&["commit", "-m", message]))?;
    Ok(git_sync(worktree, &strs(&["rev-parse", "HEAD"]))?.trim().to_string())
}

/// What the merge box needs to know: a conflict, and where a merge would happen.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mergeable {
    pub conflicts: Vec<String>,
    pub target_at: Option<String>, // where the target is checked out; none: it's merged by making the commit directly
    pub target_dirty: bool,
}

/// `git --version`'s answer, for `merge-tree --write-tree`, which needs 2.38.
fn can_merge_tree(version: &str) -> bool {
    let mut nums = version.trim().trim_start_matches("git version ").split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    (nums.next().unwrap_or(0), nums.next().unwrap_or(0)) >= (2, 38)
}

fn sha_of(repo: &str, branch: &str) -> Res<String> {
    git_sync(repo, &strs(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]))
        .map(|s| s.trim().to_string())
        .map_err(|_| format!("There's no branch {branch}"))
}

/// Merge two commits in the object store, touching no checkout: the tree it makes, or the files that conflict.
fn merge_tree(repo: &str, ours: &str, theirs: &str) -> Res<Result<String, Vec<String>>> {
    let version = git_sync(repo, &strs(&["--version"]))?;
    if !can_merge_tree(&version) {
        return Err(format!("Merging from here needs git 2.38 or newer. This is {}.", version.trim()));
    }
    let out = git_output(repo, &strs(&["merge-tree", "--write-tree", "--name-only", ours, theirs]))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    let tree = lines.next().unwrap_or("").to_string();
    match out.status.code() {
        Some(0) => Ok(Ok(tree)),
        // 1 is a conflict: the tree, then the files, then a blank line and git's messages
        Some(1) => Ok(Err(lines.take_while(|l| !l.is_empty()).map(String::from).collect())),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

/// Whether anything tracked is changed: untracked files can't be lost to a merge, which stops if it would overwrite one.
fn tracked_changes(dir: &str) -> Res<bool> {
    Ok(!git_sync(dir, &strs(&["status", "--porcelain", "--untracked-files=no"]))?.trim().is_empty())
}

/// Whether `tip` would merge into `target`, and how.
pub fn mergeable(repo: &str, target: &str, tip: &str) -> Res<Mergeable> {
    let conflicts = merge_tree(repo, &sha_of(repo, target)?, tip)?.err().unwrap_or_default();
    let target_at = worktree_of(repo, target)?;
    let target_dirty = target_at.as_deref().map(tracked_changes).transpose()?.unwrap_or(false);
    Ok(Mergeable { conflicts, target_at, target_dirty })
}

pub struct Merge<'a> {
    pub repo: &'a str,
    pub target: &'a str,
    pub branch: &'a str,
    pub expected_tip: &'a str,
    pub squash: bool,
    pub message: &'a str,
}

/// Put `branch`'s work into `target`, and say the commit it made. Where the target is checked out, the merge happens there, as
/// long as that checkout has no changes to lose: it's refused otherwise, and nothing there is touched. If it fails partway
/// that checkout is put back. Where it isn't checked out, the commit is made directly, and no checkout is switched.
pub fn merge(m: &Merge) -> Res<String> {
    let message = m.message.trim();
    if message.is_empty() {
        return Err("A merge needs a message".into());
    }
    let tip = sha_of(m.repo, m.branch)?;
    if tip != m.expected_tip {
        return Err(format!("{} has moved on since you looked at it. Have a look at what's new, then merge.", m.branch));
    }
    if let Some(wt) = worktree_of(m.repo, m.branch)? {
        if !git_sync(&wt, &strs(&["status", "--porcelain"]))?.trim().is_empty() {
            return Err(format!("{} has uncommitted changes, which wouldn't be part of this merge. Commit them first.", m.branch));
        }
    }
    let ours = sha_of(m.repo, m.target)?;
    if git_sync(m.repo, &strs(&["rev-list", "--count", &format!("{ours}..{tip}")]))?.trim() == "0" {
        return Err(format!("{} has nothing {} doesn't", m.branch, m.target));
    }
    let tree = match merge_tree(m.repo, &ours, &tip)? {
        Ok(tree) => tree,
        Err(files) => return Err(format!("{} conflicts with {} in {}", m.branch, m.target, files.join(", "))),
    };
    let Some(dir) = worktree_of(m.repo, m.target)? else {
        let mut args = strs(&["commit-tree", &tree, "-p", &ours]);
        if !m.squash {
            args.extend(strs(&["-p", &tip]));
        }
        args.extend(strs(&["-m", message]));
        let commit = git_sync(m.repo, &args)?.trim().to_string();
        // Only from the commit this was worked out on: if the branch has moved since, this fails and nothing's lost
        git_sync(m.repo, &strs(&["update-ref", &format!("refs/heads/{}", m.target), &commit, &ours]))?;
        return Ok(commit);
    };
    if tracked_changes(&dir)? {
        return Err(format!("{dir}, where {} is checked out, has uncommitted changes. Commit or stash them there, then merge.", m.target));
    }
    let done = if m.squash {
        git_sync(&dir, &strs(&["merge", "--squash", &tip])).and_then(|_| git_sync(&dir, &strs(&["commit", "-m", message])))
    } else {
        git_sync(&dir, &strs(&["merge", "--no-ff", "--no-edit", "-m", message, &tip]))
    };
    if let Err(e) = done {
        // Checked clean above, so putting it back loses nothing
        let _ = git_sync(&dir, &strs(&["reset", "--merge"]));
        return Err(e);
    }
    sha_of(m.repo, m.target)
}

/// Whether every change `tip` makes is in `into`: `tip` is in its history, or merging it there would change nothing (it
/// was squashed in). A conflict means it isn't. Needs git 2.38 for the second.
pub fn is_in(repo: &str, into: &str, tip: &str) -> Res<bool> {
    if git_output(repo, &strs(&["merge-base", "--is-ancestor", tip, into]))?.status.success() {
        return Ok(true);
    }
    let tree = git_sync(repo, &strs(&["rev-parse", &format!("{into}^{{tree}}")]))?;
    Ok(merge_tree(repo, into, tip)?.is_ok_and(|t| t == tree.trim()))
}

/// Remove a branch and its worktree, now its work is in `target`, or in `merged_as`: the commit it was squashed into, as
/// recorded when it merged (only if that's in `target`). Refused, with nothing removed, if any of its work isn't in, or
/// the worktree has anything uncommitted, or it's the repo's main checkout. Ignored files that would go with the worktree
/// are kept first (see `keep_local`): returns where, if there were any.
pub fn cleanup(repo: &str, target: &str, branch: &str, merged_as: Option<&str>) -> Res<Option<String>> {
    // A worktree whose folder is gone (a cleanup cut off halfway) still holds its branch until pruned
    git_sync(repo, &strs(&["worktree", "prune"]))?;
    let tip = sha_of(repo, branch)?;
    let into = sha_of(repo, target)?;
    let squashed = |m: &str| -> Res<bool> { Ok(git_output(repo, &strs(&["merge-base", "--is-ancestor", m, &into]))?.status.success() && is_in(repo, m, &tip)?) };
    if !is_in(repo, &into, &tip)? && !merged_as.map(squashed).transpose()?.unwrap_or(false) {
        return Err(format!("{branch} has work {target} doesn't have, so it's staying"));
    }
    let mut kept = None;
    if let Some(wt) = worktree_of(repo, branch)? {
        if wt == repo {
            return Err(format!("{branch} is checked out in the main checkout. Switch it to another branch first."));
        }
        // Refused before anything is kept: `git worktree remove` would refuse it, and leave the copies behind
        if !git_sync(&wt, &strs(&["status", "--porcelain"]))?.trim().is_empty() {
            return Err(format!("{wt} has changes that aren't committed, so it's staying. Commit them, or throw them away, first."));
        }
        kept = keep_local(repo, &wt, branch)?;
        git_sync(repo, &strs(&["worktree", "remove", &wt]))?;
    }
    // Only the commit checked above: if the branch moved meanwhile it stays
    git_sync(repo, &strs(&["update-ref", "-d", &format!("refs/heads/{branch}"), &tip]))?;
    let _ = git_sync(repo, &strs(&["config", "--remove-section", &format!("branch.{branch}")]));
    Ok(kept)
}

/// Folders a project makes again by itself (installs, builds, caches): not kept when a worktree goes.
const REBUILT: &[&str] = &[
    "node_modules", "target", "dist", "build", "out", ".svelte-kit", ".next", ".nuxt", ".turbo", ".cache", ".parcel-cache", ".venv",
    "venv", "__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache", ".gradle", "Pods", "DerivedData", "coverage", ".pretorium",
];

/// Copy the files git ignores in worktree `wt` (`.env`, a local database) that the main checkout doesn't have, or has
/// differently, into a new folder `.pretorium/kept/<branch>` there: `git worktree remove` deletes them without a word.
/// Main's own files are never touched. Returns the folder, or None when there was nothing to keep.
pub fn keep_local(repo: &str, wt: &str, branch: &str) -> Res<Option<String>> {
    let out = git_output(wt, &strs(&["ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z"]))?;
    if !out.status.success() {
        return Err(format!("Couldn't list {wt}'s ignored files: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let (wt, main) = (Path::new(wt), Path::new(repo));
    let mut files = Vec::new();
    for entry in String::from_utf8_lossy(&out.stdout).split('\0').filter(|e| !e.is_empty()) {
        collect_kept(wt, Path::new(entry.trim_end_matches('/')), &mut files).map_err(crate::err)?;
    }
    files.retain(|rel| !same_file(&wt.join(rel), &main.join(rel)));
    if files.is_empty() {
        return Ok(None);
    }
    super::local::exclude(main)?;
    let kept = main.join(super::local::DIR).join("kept");
    let name: String = branch.chars().map(|c| if c.is_alphanumeric() || "_.-".contains(c) { c } else { '-' }).collect();
    let dest = (1..).map(|n| kept.join(if n == 1 { name.clone() } else { format!("{name}-{n}") })).find(|d| !d.exists()).unwrap();
    for rel in &files {
        let (from, to) = (wt.join(rel), dest.join(rel));
        std::fs::create_dir_all(to.parent().unwrap_or(&dest)).map_err(crate::err)?;
        match std::fs::read_link(&from) {
            Ok(link) => std::os::unix::fs::symlink(link, &to),
            Err(_) => std::fs::copy(&from, &to).map(|_| ()),
        }
        .map_err(|e| format!("Couldn't keep {}: {e}", rel.display()))?;
    }
    Ok(Some(dest.to_string_lossy().into_owned()))
}

/// The files at `rel` in `wt` worth keeping: `rel` itself, or what's in it when it's a folder, but not rebuilt folders.
fn collect_kept(wt: &Path, rel: &Path, out: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
    let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let meta = std::fs::symlink_metadata(wt.join(rel))?;
    if meta.is_dir() {
        if REBUILT.contains(&name.as_str()) || wt.join(rel).join(".git").exists() {
            return Ok(());
        }
        for e in std::fs::read_dir(wt.join(rel))? {
            collect_kept(wt, &rel.join(e?.file_name()), out)?;
        }
    } else if name != ".DS_Store" && !name.ends_with(".log") {
        out.push(rel.to_path_buf());
    }
    Ok(())
}

/// Whether `b` is there with exactly `a`'s bytes (or the same link).
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::read_link(a), std::fs::read_link(b)) {
        (Ok(x), Ok(y)) => return x == y,
        (Ok(_), _) | (_, Ok(_)) => return false,
        _ => {}
    }
    let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) else { return false };
    mb.is_file() && ma.len() == mb.len() && std::fs::read(a).ok() == std::fs::read(b).ok()
}

/// Make sure `branch` is checked out in a worktree, and say where: wherever it already is, else a new one at `path`, on
/// the branch if it exists, else a new branch from `base`. Never touches a folder that's already there.
pub fn ensure_worktree(repo: &str, branch: &str, path: &str, base: &str) -> Res<String> {
    if let Some((at, _)) = worktrees(repo)?.into_iter().find(|(_, b)| b == branch) {
        if Path::new(&at).is_dir() {
            return Ok(at);
        }
        // Its folder was deleted by hand: git still lists it, and would refuse to check the branch out again.
        git_sync(repo, &strs(&["worktree", "prune"]))?;
    }
    if Path::new(path).exists() {
        return Err(format!("{path} is already there, and isn't this task's worktree. Move it, then try again."));
    }
    if branch_exists(repo, branch) {
        git_sync(repo, &strs(&["worktree", "add", path, branch]))?;
    } else {
        if !branch_exists(repo, base) {
            return Err(format!("There's no branch {base} to start from"));
        }
        git_sync(repo, &strs(&["worktree", "add", "-b", branch, path, base]))?;
    }
    Ok(path.to_string())
}

/// A fresh worktree for an agent started from the + button with "its own worktree": branch agent/<name> off what `repo`
/// has checked out now, in a folder beside the main checkout like the Forum's. A name already taken gets a number.
/// Returns (path, branch).
pub fn agent_worktree(repo: &str, name: &str) -> Res<(String, String)> {
    let base = slug(name);
    for n in 1..100 {
        let name = if n == 1 { base.clone() } else { format!("{base}-{n}") };
        let (branch, path) = (format!("agent/{name}"), format!("{repo}-agent-{name}"));
        if branch_exists(repo, &branch) || Path::new(&path).exists() {
            continue;
        }
        git_sync(repo, &strs(&["worktree", "add", "-b", &branch, &path, "HEAD"]))?;
        return Ok((path, branch));
    }
    Err(format!("Every agent/{base}… name is taken in {repo}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A repo with one commit on main, in a folder of its own, gone when the test ends.
    struct Repo {
        dir: PathBuf,
        main: String,
    }
    impl Repo {
        fn new() -> Repo {
            static N: AtomicU32 = AtomicU32::new(0);
            // Canonical: git reports worktree paths with symlinks resolved, and macOS's temp folder is behind one.
            let tmp = std::env::temp_dir().canonicalize().unwrap();
            let dir = tmp.join(format!("forum-git-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            let main = dir.join("repo");
            std::fs::create_dir_all(&main).unwrap();
            let r = Repo { main: main.to_str().unwrap().to_string(), dir };
            r.run(&["init", "-q", "-b", "main"]);
            // What `commit_all` commits as: it goes by the repo's config, not the flags these tests' own commits use
            r.run(&["config", "user.name", "T"]);
            r.run(&["config", "user.email", "t@example.invalid"]);
            r.run(&["config", "commit.gpgsign", "false"]);
            std::fs::write(main.join("a.txt"), "a\n").unwrap();
            r.run(&["add", "a.txt"]);
            r.run(&["commit", "-q", "-m", "first"]);
            r
        }
        fn run(&self, args: &[&str]) -> String {
            run_in(&self.main, args)
        }
        fn path(&self, name: &str) -> String {
            self.dir.join(name).to_str().unwrap().to_string()
        }
    }
    fn run_in(dir: &str, args: &[&str]) -> String {
        let o = Command::new("git").args(["-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]).args(args).current_dir(dir).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn an_agent_gets_a_worktree_of_its_own_and_a_taken_name_gets_a_number() {
        let r = Repo::new();
        let (path, branch) = agent_worktree(&r.main, "Claude 3fa2").unwrap();
        assert_eq!((path.as_str(), branch.as_str()), (format!("{}-agent-claude-3fa2", r.main).as_str(), "agent/claude-3fa2"));
        assert_eq!(run_in(&path, &["branch", "--show-current"]), "agent/claude-3fa2");
        let (path2, branch2) = agent_worktree(&r.main, "Claude 3fa2").unwrap();
        assert_eq!(branch2, "agent/claude-3fa2-2");
        assert!(Path::new(&path2).is_dir());
        let _ = std::fs::remove_dir_all(&path);
        let _ = std::fs::remove_dir_all(&path2);
    }

    #[test]
    fn slugs_stay_safe_for_branches_and_folders() {
        assert_eq!(slug("Add OAuth login!"), "add-oauth-login");
        assert_eq!(slug("  --weird//..name.. "), "weird-name");
        assert_eq!(slug("日本語"), "task");
        assert_eq!(slug("; rm -rf ~"), "rm-rf");
        assert!(slug(&"long ".repeat(40)).len() <= 32);
        assert!(!slug(&"long ".repeat(40)).ends_with('-'));
    }

    #[test]
    fn names_follow_the_git_panels_rule() {
        assert_eq!(names("/dev/app", 7, "Fix it"), ("agent/T-7-fix-it".to_string(), "/dev/app-agent-T-7-fix-it".to_string()));
    }

    /// A branch with one commit changing `file`, in its own worktree or none. Returns its tip.
    fn work(r: &Repo, branch: &str, file: &str, text: &str, in_worktree: bool) -> String {
        let dir = if in_worktree {
            let path = r.path(&format!("wt-{branch}"));
            ensure_worktree(&r.main, branch, &path, "main").unwrap();
            path
        } else {
            let start = r.run(&["rev-parse", "--abbrev-ref", "HEAD"]);
            r.run(&["switch", "-q", "-c", branch]);
            std::fs::write(Path::new(&r.main).join(file), text).unwrap();
            r.run(&["add", file]);
            r.run(&["commit", "-q", "-m", "work"]);
            let tip = r.run(&["rev-parse", "HEAD"]);
            r.run(&["switch", "-q", &start]);
            return tip;
        };
        std::fs::write(Path::new(&dir).join(file), text).unwrap();
        run_in(&dir, &["add", file]);
        run_in(&dir, &["commit", "-q", "-m", "work"]);
        run_in(&dir, &["rev-parse", "HEAD"])
    }
    fn on_main(r: &Repo, file: &str, text: &str) {
        std::fs::write(Path::new(&r.main).join(file), text).unwrap();
        r.run(&["add", file]);
        r.run(&["commit", "-q", "-m", "on main"]);
    }
    fn merging<'a>(r: &'a Repo, branch: &'a str, tip: &'a str) -> Merge<'a> {
        Merge { repo: &r.main, target: "main", branch, expected_tip: tip, squash: false, message: "Merge it" }
    }
    /// Every file in a checkout with its bytes, and its HEAD and index: what must not change.
    fn snapshot(dir: &str) -> Vec<(String, Vec<u8>)> {
        let mut out = vec![("HEAD".into(), run_in(dir, &["rev-parse", "HEAD"]).into_bytes()), ("status".into(), run_in(dir, &["status", "--porcelain"]).into_bytes())];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_file() {
                out.push((e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn only_git_new_enough_can_merge_from_here() {
        assert!(can_merge_tree("git version 2.40.0"));
        assert!(can_merge_tree("git version 2.38.1 (Apple Git-1)"));
        assert!(can_merge_tree("git version 3.0.0"));
        assert!(!can_merge_tree("git version 2.37.9"));
        assert!(!can_merge_tree("nonsense"));
    }

    #[test]
    fn a_merge_goes_in_where_the_target_is_checked_out() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        let sha = merge(&merging(&r, "b", &tip)).unwrap();
        assert_eq!(r.run(&["rev-parse", "main"]), sha);
        assert!(Path::new(&r.main).join("new.txt").exists(), "the checkout has the work");
        assert_eq!(r.run(&["log", "-1", "--format=%s"]), "Merge it");
        assert_eq!(r.run(&["rev-list", "--parents", "-1", "HEAD"]).split(' ').count(), 3, "a merge commit");
        assert_eq!(r.run(&["status", "--porcelain"]), "");
    }

    #[test]
    fn squashing_makes_one_commit_with_one_parent() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        merge(&Merge { squash: true, ..merging(&r, "b", &tip) }).unwrap();
        assert_eq!(r.run(&["rev-list", "--parents", "-1", "HEAD"]).split(' ').count(), 2);
        assert_eq!(r.run(&["log", "-1", "--format=%s"]), "Merge it");
        assert!(Path::new(&r.main).join("new.txt").exists());
    }

    #[test]
    fn a_dirty_target_checkout_is_refused_and_left_exactly_as_it_was() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        std::fs::write(Path::new(&r.main).join("a.txt"), "my unsaved work\n").unwrap();
        std::fs::write(Path::new(&r.main).join("scratch.txt"), "untracked\n").unwrap();
        r.run(&["add", "scratch.txt"]);
        std::fs::write(Path::new(&r.main).join("scratch.txt"), "staged, then changed\n").unwrap();
        let before = snapshot(&r.main);
        assert!(merge(&merging(&r, "b", &tip)).unwrap_err().contains("uncommitted changes"));
        assert_eq!(snapshot(&r.main), before);
    }

    #[test]
    fn untracked_files_in_the_target_checkout_dont_stop_a_merge_or_get_lost() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        std::fs::write(Path::new(&r.main).join("mine.txt"), "keep\n").unwrap();
        merge(&merging(&r, "b", &tip)).unwrap();
        assert_eq!(std::fs::read_to_string(Path::new(&r.main).join("mine.txt")).unwrap(), "keep\n");
    }

    #[test]
    fn a_merge_that_would_overwrite_an_untracked_file_is_put_back() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "theirs\n", true);
        std::fs::write(Path::new(&r.main).join("new.txt"), "mine\n").unwrap();
        let before = snapshot(&r.main);
        assert!(merge(&merging(&r, "b", &tip)).is_err());
        assert_eq!(snapshot(&r.main), before);
        assert!(!Path::new(&r.main).join(".git/MERGE_HEAD").exists(), "no merge left in progress");
    }

    #[test]
    fn a_merge_stopped_by_a_hook_is_put_back() {
        use std::os::unix::fs::PermissionsExt;
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        let hook = Path::new(&r.main).join(".git/hooks/pre-merge-commit");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let before = snapshot(&r.main);
        assert!(merge(&merging(&r, "b", &tip)).is_err());
        assert_eq!(snapshot(&r.main), before);
        assert!(!Path::new(&r.main).join(".git/MERGE_HEAD").exists());
    }

    #[test]
    fn a_conflict_is_refused_and_touches_nothing() {
        let r = Repo::new();
        let tip = work(&r, "b", "a.txt", "theirs\n", true);
        on_main(&r, "a.txt", "ours\n");
        let before = snapshot(&r.main);
        assert_eq!(mergeable(&r.main, "main", &tip).unwrap().conflicts, ["a.txt"]);
        assert!(merge(&merging(&r, "b", &tip)).unwrap_err().contains("conflicts with main in a.txt"));
        assert_eq!(snapshot(&r.main), before);
    }

    #[test]
    fn a_branch_that_moved_since_it_was_looked_at_is_refused() {
        let r = Repo::new();
        let reviewed = work(&r, "b", "new.txt", "new\n", true);
        let wt = r.path("wt-b");
        std::fs::write(Path::new(&wt).join("later.txt"), "unseen\n").unwrap();
        run_in(&wt, &["add", "later.txt"]);
        run_in(&wt, &["commit", "-q", "-m", "after the review"]);
        let main_before = r.run(&["rev-parse", "main"]);
        assert!(merge(&merging(&r, "b", &reviewed)).unwrap_err().contains("moved on"));
        assert_eq!(r.run(&["rev-parse", "main"]), main_before);
    }

    #[test]
    fn a_branch_with_uncommitted_work_is_refused() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        std::fs::write(Path::new(&r.path("wt-b")).join("more.txt"), "not committed\n").unwrap();
        assert!(merge(&merging(&r, "b", &tip)).unwrap_err().contains("uncommitted"));
    }

    #[test]
    fn a_target_not_checked_out_gets_the_commit_and_no_checkout_is_switched() {
        let r = Repo::new();
        r.run(&["branch", "release"]);
        let tip = work(&r, "b", "new.txt", "new\n", true);
        let before = snapshot(&r.main);
        let m = Merge { target: "release", ..merging(&r, "b", &tip) };
        assert_eq!(mergeable(&r.main, "release", &tip).unwrap().target_at, None);
        let sha = merge(&m).unwrap();
        assert_eq!(r.run(&["rev-parse", "release"]), sha);
        assert_eq!(r.run(&["rev-list", "--parents", "-1", "release"]).split(' ').count(), 3);
        assert_eq!(r.run(&["show", "release:new.txt"]), "new");
        assert_eq!(r.run(&["branch", "--show-current"]), "main");
        assert_eq!(snapshot(&r.main), before);
    }

    #[test]
    fn nothing_to_merge_and_no_message_are_said_so() {
        let r = Repo::new();
        r.run(&["branch", "same"]);
        let tip = r.run(&["rev-parse", "same"]);
        assert!(merge(&merging(&r, "same", &tip)).unwrap_err().contains("nothing"));
        let tip = work(&r, "b", "new.txt", "new\n", true);
        assert!(merge(&Merge { message: " ", ..merging(&r, "b", &tip) }).unwrap_err().contains("message"));
    }

    #[test]
    fn mergeable_says_where_it_would_happen_and_if_that_checkout_is_dirty() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        let clean = mergeable(&r.main, "main", &tip).unwrap();
        assert_eq!((clean.conflicts.len(), clean.target_at.as_deref(), clean.target_dirty), (0, Some(r.main.as_str()), false));
        std::fs::write(Path::new(&r.main).join("a.txt"), "changed\n").unwrap();
        assert!(mergeable(&r.main, "main", &tip).unwrap().target_dirty);
    }

    #[test]
    fn cleaning_up_removes_the_worktree_and_branch_once_the_work_is_in() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        merge(&merging(&r, "b", &tip)).unwrap();
        assert_eq!(cleanup(&r.main, "main", "b", None).unwrap(), None, "nothing ignored to keep");
        assert!(!Path::new(&r.path("wt-b")).exists());
        assert!(!branch_exists(&r.main, "b"));
        assert!(!r.run(&["worktree", "list"]).contains("wt-b"));
    }

    #[test]
    fn work_that_isnt_in_stays_and_squashed_work_goes() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        assert!(cleanup(&r.main, "main", "b", None).unwrap_err().contains("staying"));
        assert!(branch_exists(&r.main, "b"));
        merge(&Merge { squash: true, ..merging(&r, "b", &tip) }).unwrap();
        cleanup(&r.main, "main", "b", None).unwrap();
        assert!(!branch_exists(&r.main, "b"));
    }

    #[test]
    fn squashed_work_goes_after_main_changes_the_same_lines_but_a_later_commit_stays() {
        let r = Repo::new();
        let tip = work(&r, "b", "a.txt", "theirs\n", true);
        let squash = merge(&Merge { squash: true, ..merging(&r, "b", &tip) }).unwrap();
        on_main(&r, "a.txt", "main moved on\n");
        assert!(cleanup(&r.main, "main", "b", None).is_err(), "main alone can't show it any more");
        // A commit on the branch after the squash: its work is nowhere else
        let wt = r.path("wt-b");
        std::fs::write(Path::new(&wt).join("later.txt"), "later\n").unwrap();
        run_in(&wt, &["add", "later.txt"]);
        run_in(&wt, &["commit", "-q", "-m", "after the squash"]);
        assert!(cleanup(&r.main, "main", "b", Some(&squash)).unwrap_err().contains("staying"));
        assert!(Path::new(&wt).join("later.txt").exists());
        run_in(&wt, &["reset", "-q", "--hard", "HEAD~1"]);
        cleanup(&r.main, "main", "b", Some(&squash)).unwrap();
        assert!(!branch_exists(&r.main, "b"));
    }

    #[test]
    fn a_merged_commit_that_isnt_in_the_target_counts_for_nothing() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        r.run(&["branch", "elsewhere"]);
        let m = Merge { target: "elsewhere", squash: true, ..merging(&r, "b", &tip) };
        let squash = merge(&m).unwrap();
        assert!(cleanup(&r.main, "main", "b", Some(&squash)).is_err());
    }

    #[test]
    fn cleaning_up_leaves_a_worktree_with_uncommitted_work() {
        let r = Repo::new();
        std::fs::write(Path::new(&r.main).join(".gitignore"), ".env\n").unwrap();
        r.run(&["add", ".gitignore"]);
        r.run(&["commit", "-q", "-m", "ignore"]);
        let tip = work(&r, "b", "new.txt", "new\n", true);
        merge(&merging(&r, "b", &tip)).unwrap();
        let note = Path::new(&r.path("wt-b")).join("note.txt");
        std::fs::write(&note, "keep\n").unwrap();
        std::fs::write(Path::new(&r.path("wt-b")).join(".env"), "SECRET=1\n").unwrap();
        for _ in 0..2 {
            assert!(cleanup(&r.main, "main", "b", None).unwrap_err().contains("aren't committed"));
        }
        assert!(note.exists());
        assert!(branch_exists(&r.main, "b"), "nothing half done");
        assert!(!Path::new(&r.main).join(".pretorium/kept").exists(), "nothing kept for a worktree that stays");
    }

    #[test]
    fn cleaning_up_never_removes_the_main_checkout() {
        let r = Repo::new();
        let main_tip = r.run(&["rev-parse", "HEAD"]);
        r.run(&["switch", "-q", "-c", "here"]);
        r.run(&["branch", "base", &main_tip]);
        assert!(cleanup(&r.main, "base", "here", None).unwrap_err().contains("main checkout"));
        assert!(Path::new(&r.main).join("a.txt").exists());
    }

    #[test]
    fn a_cleanup_cut_off_after_the_folder_went_can_be_finished() {
        let r = Repo::new();
        let tip = work(&r, "b", "new.txt", "new\n", true);
        merge(&merging(&r, "b", &tip)).unwrap();
        std::fs::remove_dir_all(r.path("wt-b")).unwrap();
        cleanup(&r.main, "main", "b", None).unwrap();
        assert!(!branch_exists(&r.main, "b"));
    }

    #[test]
    fn ignored_files_are_kept_and_mains_own_are_left_alone() {
        let r = Repo::new();
        std::fs::write(Path::new(&r.main).join(".gitignore"), ".env\nsame.txt\ndata/\nnode_modules/\n*.log\n").unwrap();
        r.run(&["add", ".gitignore"]);
        r.run(&["commit", "-q", "-m", "ignore"]);
        std::fs::write(Path::new(&r.main).join(".env"), "MAIN=1\n").unwrap();
        std::fs::write(Path::new(&r.main).join("same.txt"), "same\n").unwrap();
        let keep = |content: &str, work_text: &str| {
            let tip = work(&r, "b", "new.txt", work_text, true);
            let wt = Path::new(&r.path("wt-b")).to_path_buf();
            std::fs::write(wt.join(".env"), content).unwrap();
            std::fs::write(wt.join("same.txt"), "same\n").unwrap();
            std::fs::create_dir_all(wt.join("data/deep")).unwrap();
            std::fs::write(wt.join("data/deep/local.db"), "rows").unwrap();
            std::fs::create_dir_all(wt.join("node_modules/x")).unwrap();
            std::fs::write(wt.join("node_modules/x/i.js"), "x").unwrap();
            std::fs::write(wt.join("debug.log"), "noise").unwrap();
            merge(&merging(&r, "b", &tip)).unwrap();
            cleanup(&r.main, "main", "b", None).unwrap().unwrap()
        };
        let first = keep("SECRET=1\n", "one\n");
        assert!(first.ends_with(".pretorium/kept/b"));
        let at = Path::new(&first);
        assert_eq!(std::fs::read_to_string(at.join(".env")).unwrap(), "SECRET=1\n");
        assert_eq!(std::fs::read_to_string(at.join("data/deep/local.db")).unwrap(), "rows");
        assert!(!at.join("same.txt").exists(), "main has it already");
        assert!(!at.join("node_modules").exists() && !at.join("debug.log").exists());
        assert_eq!(std::fs::read_to_string(Path::new(&r.main).join(".env")).unwrap(), "MAIN=1\n");
        assert!(crate::forum::local::excluded(Path::new(&r.main)));
        // The same branch name again: a folder of its own
        let second = keep("SECRET=2\n", "two\n");
        assert!(second.ends_with(".pretorium/kept/b-2"));
        assert_eq!(std::fs::read_to_string(at.join(".env")).unwrap(), "SECRET=1\n");
    }

    #[test]
    fn committing_what_remains_takes_everything_but_ignored_files() {
        let r = Repo::new();
        let path = r.path("wt");
        ensure_worktree(&r.main, "b", &path, "main").unwrap();
        let dir = Path::new(&path);
        std::fs::write(dir.join(".gitignore"), "ignored.txt\n").unwrap();
        std::fs::write(dir.join("ignored.txt"), "no\n").unwrap();
        std::fs::write(dir.join("new.txt"), "yes\n").unwrap();
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        let sha = commit_all(&path, "  Finish it  ").unwrap();
        assert_eq!(run_in(&path, &["rev-parse", "HEAD"]), sha);
        assert_eq!(run_in(&path, &["log", "-1", "--format=%s"]), "Finish it");
        assert_eq!(run_in(&path, &["status", "--porcelain"]), "");
        assert_eq!(run_in(&path, &["show", "--name-only", "--format=", "HEAD"]).lines().collect::<Vec<_>>(), [".gitignore", "a.txt", "new.txt"]);
        assert!(dir.join("ignored.txt").exists());
    }

    #[test]
    fn a_commit_needs_a_message_and_something_to_commit() {
        let r = Repo::new();
        std::fs::write(Path::new(&r.main).join("x.txt"), "x\n").unwrap();
        assert!(commit_all(&r.main, "  ").unwrap_err().contains("message"));
        commit_all(&r.main, "Add x").unwrap();
        assert!(commit_all(&r.main, "Again").unwrap_err().contains("nothing to commit"));
    }

    #[test]
    fn a_branch_with_no_worktree_has_none_to_find() {
        let r = Repo::new();
        r.run(&["branch", "loose"]);
        assert_eq!(worktree_of(&r.main, "loose").unwrap(), None);
        assert_eq!(worktree_of(&r.main, "main").unwrap().as_deref(), Some(r.main.as_str()));
    }

    #[test]
    fn a_branchs_worktree_is_named_beside_the_main_checkout() {
        assert_eq!(worktree_of_branch("/dev/app", "fix/the bug"), "/dev/app-fix-the-bug");
    }

    #[test]
    fn a_new_task_gets_a_branch_from_base_in_a_new_worktree() {
        let r = Repo::new();
        let path = r.path("wt");
        assert_eq!(ensure_worktree(&r.main, "agent/T-1-x", &path, "main").unwrap(), path);
        assert_eq!(run_in(&path, &["branch", "--show-current"]), "agent/T-1-x");
        assert!(Path::new(&path).join("a.txt").exists());
        assert_eq!(r.run(&["branch", "--show-current"]), "main"); // the main checkout stays where it was
    }

    #[test]
    fn asking_again_finds_the_worktree_it_has_even_if_it_moved() {
        let r = Repo::new();
        let first = r.path("wt");
        ensure_worktree(&r.main, "b", &first, "main").unwrap();
        assert_eq!(ensure_worktree(&r.main, "b", &first, "main").unwrap(), first);
        assert_eq!(ensure_worktree(&r.main, "b", &r.path("elsewhere"), "main").unwrap(), first);
        assert!(!Path::new(&r.path("elsewhere")).exists());
    }

    #[test]
    fn an_existing_branch_is_checked_out_not_recreated() {
        let r = Repo::new();
        r.run(&["branch", "had-it"]);
        let tip = r.run(&["rev-parse", "had-it"]);
        std::fs::write(Path::new(&r.main).join("b.txt"), "b\n").unwrap();
        r.run(&["add", "b.txt"]);
        r.run(&["commit", "-q", "-m", "second"]);
        let path = r.path("wt");
        ensure_worktree(&r.main, "had-it", &path, "main").unwrap();
        assert_eq!(run_in(&path, &["rev-parse", "HEAD"]), tip);
    }

    #[test]
    fn a_worktree_deleted_by_hand_is_made_again_on_its_branch() {
        let r = Repo::new();
        let path = r.path("wt");
        ensure_worktree(&r.main, "b", &path, "main").unwrap();
        std::fs::write(Path::new(&path).join("c.txt"), "c\n").unwrap();
        run_in(&path, &["add", "c.txt"]);
        run_in(&path, &["commit", "-q", "-m", "work"]);
        std::fs::remove_dir_all(&path).unwrap();
        assert_eq!(ensure_worktree(&r.main, "b", &path, "main").unwrap(), path);
        assert!(Path::new(&path).join("c.txt").exists(), "the branch's work is back");
    }

    #[test]
    fn a_folder_in_the_way_is_left_alone() {
        let r = Repo::new();
        let path = r.path("wt");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(Path::new(&path).join("mine.txt"), "keep\n").unwrap();
        assert!(ensure_worktree(&r.main, "b", &path, "main").unwrap_err().contains("already there"));
        assert_eq!(std::fs::read_to_string(Path::new(&path).join("mine.txt")).unwrap(), "keep\n");
        assert!(!branch_exists(&r.main, "b"));
    }

    #[test]
    fn a_missing_base_is_said_so() {
        let r = Repo::new();
        assert!(ensure_worktree(&r.main, "b", &r.path("wt"), "nope").unwrap_err().contains("no branch nope"));
        assert!(!branch_exists(&r.main, "b"));
    }
}
