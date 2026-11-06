//! Checks: a repo's commands, run in a branch's worktree. What's recorded is the commit they ran on, and whether anything
//! was uncommitted, so a result counts only for what it actually tested. Output goes to a file, as a test run can be long.
use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use super::{gitops, now_ms, store, Forum};
use crate::{err, Res};

const LOG_TAIL: u64 = 256 * 1024;
/// How long a cancelled check gets to stop before it's killed.
const STOP_GRACE: Duration = Duration::from_secs(3);

fn signal_group(pid: i32, sig: i32) {
    // Its own group (see `process_group`): the command's children go too, and nothing else does.
    unsafe { libc::killpg(pid, sig) };
}

impl Forum {
    fn check_log_path(&self, id: i64) -> Res<PathBuf> {
        let dir = self.dir.join("checks");
        std::fs::create_dir_all(&dir).map_err(err)?;
        Ok(dir.join(format!("{id}.log")))
    }

    /// Start the repo's check `name` in the branch's worktree; `on_done` is called when it's finished. The command comes
    /// from the repo's settings, not the caller, and it runs as a terminal's would: in the login shell.
    pub fn run_check(self: &Arc<Self>, repo: &str, branch: &str, name: &str, on_done: impl FnOnce() + Send + 'static) -> Res<store::Check> {
        let command = self.db(|c| store::settings_get(c, repo))?.checks.into_iter().find(|k| k.name == name).ok_or_else(|| format!("No check named {name}"))?.command;
        let worktree = gitops::worktree_of(repo, branch)?.ok_or_else(|| format!("{branch} has no worktree to run checks in"))?;
        let tip_sha = crate::git_sync(&worktree, &["rev-parse".into(), "HEAD".into()])?.trim().to_string();
        let clean = crate::git_sync(&worktree, &["status".into(), "--porcelain".into()])?.trim().is_empty();
        let check = self.db(|c| {
            if store::check_running(c, repo, branch, name)?.is_some() {
                return Err(format!("{name} is already running on {branch}"));
            }
            store::check_insert(c, &store::NewCheck { repo, branch, name, tip_sha: &tip_sha, clean }, now_ms())
        })?;
        match self.spawn_check(check.id, &command, &worktree) {
            Ok(child) => self.wait_for_check(check.id, child, on_done),
            Err(e) => {
                self.db(|c| store::check_finish(c, check.id, "failed", None, now_ms()))?;
                return Err(e);
            }
        }
        self.db(|c| store::check_get(c, check.id))
    }

    fn spawn_check(&self, id: i64, command: &str, worktree: &str) -> Res<std::process::Child> {
        let path = self.check_log_path(id)?;
        let log = File::create(&path).map_err(err)?;
        let log2 = log.try_clone().map_err(err)?;
        self.db(|c| store::check_set_log(c, id, &path.to_string_lossy()))?;
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        Command::new(shell)
            .args(["-lc", command])
            .current_dir(worktree)
            .env_clear()
            .envs(crate::clean_env())
            .env("PATH", crate::login_path())
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(log2)
            .process_group(0)
            .spawn()
            .map_err(err)
    }

    fn wait_for_check(self: &Arc<Self>, id: i64, mut child: std::process::Child, on_done: impl FnOnce() + Send + 'static) {
        self.running.lock().unwrap().insert(id, child.id() as i32);
        let me = self.clone();
        std::thread::spawn(move || {
            let code = child.wait().ok().and_then(|s| s.code());
            let was_there = me.running.lock().unwrap().remove(&id).is_some();
            let status = match (was_there, code) {
                (false, _) => "cancelled",
                (_, Some(0)) => "passed",
                _ => "failed",
            };
            if let Err(e) = me.db(|c| store::check_finish(c, id, status, code, now_ms())) {
                eprintln!("forum: {e}");
            }
            on_done();
        });
    }

    /// Stop a running check, and whatever it started. No-op if it's already over.
    pub fn cancel_check(&self, id: i64) {
        let Some(pid) = self.running.lock().unwrap().remove(&id) else { return };
        signal_group(pid, libc::SIGTERM);
        std::thread::spawn(move || {
            std::thread::sleep(STOP_GRACE);
            signal_group(pid, libc::SIGKILL);
        });
    }

    /// Quitting: nothing's left running, and the next launch's sweep records them as cut off.
    pub fn stop_all_checks(&self) {
        for (_, pid) in self.running.lock().unwrap().drain() {
            signal_group(pid, libc::SIGTERM);
        }
    }

    /// The end of a check's output: enough to see what went wrong, however long it ran.
    pub fn check_log(&self, id: i64) -> Res<String> {
        use std::io::{Read, Seek, SeekFrom};
        let Some(path) = self.db(|c| store::check_get(c, id))?.log_path else { return Ok(String::new()) };
        let mut f = File::open(path).map_err(err)?;
        let len = f.metadata().map_err(err)?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(LOG_TAIL))).map_err(err)?;
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).map_err(err)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    fn git(dir: &str, args: &[&str]) {
        assert!(Command::new("git").args(args).current_dir(dir).status().unwrap().success());
    }

    fn with_check(f: &Fixture, name: &str, command: &str) -> String {
        let s = store::RepoSettings { checks: vec![store::CheckCommand { name: name.into(), command: command.into() }], ..Default::default() };
        f.forum.db(|c| store::settings_set(c, &f.repo, &s)).unwrap();
        let t = f.task("Checked");
        f.start(t.id, "shell").unwrap().run.branch
    }

    fn run(f: &Fixture, branch: &str, name: &str) -> (store::Check, Receiver<()>) {
        let (tx, rx) = channel();
        let c = f.forum.run_check(&f.repo, branch, name, move || tx.send(()).unwrap()).unwrap();
        (c, rx)
    }

    fn finished(f: &Fixture, id: i64, rx: Receiver<()>) -> store::Check {
        rx.recv_timeout(Duration::from_secs(30)).expect("the check finished");
        f.forum.db(|c| store::check_get(c, id)).unwrap()
    }

    #[test]
    fn a_passing_check_records_its_commit_and_its_output() {
        let f = Fixture::new("check-pass");
        let branch = with_check(&f, "greet", "echo hello-from-check");
        let (c, rx) = run(&f, &branch, "greet");
        assert_eq!(c.status, "running");
        let done = finished(&f, c.id, rx);
        assert_eq!((done.status.as_str(), done.exit_code, done.clean), ("passed", Some(0), true));
        assert_eq!(done.tip_sha.len(), 40);
        assert!(f.forum.check_log(c.id).unwrap().contains("hello-from-check"));
    }

    #[test]
    fn a_failing_check_records_its_exit_code_and_stderr() {
        let f = Fixture::new("check-fail");
        let branch = with_check(&f, "bad", "echo oops >&2; exit 3");
        let (c, rx) = run(&f, &branch, "bad");
        let done = finished(&f, c.id, rx);
        assert_eq!((done.status.as_str(), done.exit_code), ("failed", Some(3)));
        assert!(f.forum.check_log(c.id).unwrap().contains("oops"));
    }

    #[test]
    fn a_check_with_uncommitted_changes_says_so() {
        let f = Fixture::new("check-dirty");
        let branch = with_check(&f, "t", "true");
        let wt = f.forum.db(|c| store::run_list(c, &f.repo)).unwrap()[0].worktree.clone();
        std::fs::write(format!("{wt}/new.txt"), "x").unwrap();
        let (c, rx) = run(&f, &branch, "t");
        assert!(!finished(&f, c.id, rx).clean);
    }

    #[test]
    fn a_cancelled_check_stops_with_whatever_it_started() {
        let f = Fixture::new("check-cancel");
        let branch = with_check(&f, "slow", "sleep 60 & wait");
        let (c, rx) = run(&f, &branch, "slow");
        f.forum.cancel_check(c.id);
        let done = finished(&f, c.id, rx);
        assert_eq!(done.status, "cancelled");
        f.forum.cancel_check(c.id); // and again is nothing
    }

    #[test]
    fn a_check_runs_once_at_a_time_on_a_branch_and_needs_a_worktree() {
        let f = Fixture::new("check-once");
        let branch = with_check(&f, "slow", "sleep 60");
        let (c, rx) = run(&f, &branch, "slow");
        assert!(f.forum.run_check(&f.repo, &branch, "slow", || {}).unwrap_err().contains("already running"));
        f.forum.cancel_check(c.id);
        finished(&f, c.id, rx);

        assert!(f.forum.run_check(&f.repo, &branch, "unknown", || {}).unwrap_err().contains("No check named"));
        git(&f.repo, &["branch", "no-worktree"]);
        assert!(f.forum.run_check(&f.repo, "no-worktree", "slow", || {}).unwrap_err().contains("no worktree"));
    }

    #[test]
    fn the_latest_result_per_check_is_what_counts() {
        let f = Fixture::new("check-latest");
        let branch = with_check(&f, "t", "true");
        let (a, rx) = run(&f, &branch, "t");
        finished(&f, a.id, rx);
        let (b, rx) = run(&f, &branch, "t");
        finished(&f, b.id, rx);
        let latest = f.forum.db(|c| store::check_latest(c, &f.repo)).unwrap();
        assert_eq!(latest.iter().map(|c| c.id).collect::<Vec<_>>(), [b.id]);
    }
}
