//! The git the Forum changes things with: run here, not by the windows, so that several windows can't race. Reads stay
//! in the frontend (forumGit.ts).
use crate::{git_sync, Res};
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

/// `git worktree list --porcelain`: (path, branch) of those on a branch.
fn worktrees(repo: &str) -> Res<Vec<(String, String)>> {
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
