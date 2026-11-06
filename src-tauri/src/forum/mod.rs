//! The Forum: a local, GitHub-like page for a project's agents and their work. Thin commands over `store` and `gitops`;
//! every change is broadcast as `tasks-changed` so each window's page stays current without polling.
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager};

use crate::status::{Presence, RunEnd, RunEvent, RunTrack};
use crate::{blocking, err, Res};

pub mod checks;
pub mod gitops;
pub mod store;

/// Shared: a check's thread keeps it to record how the check ended.
pub type Shared = Arc<Forum>;

pub struct Forum {
    db: Mutex<Res<Connection>>, // or why it couldn't be opened: that disables the Forum, not the app
    dir: PathBuf,
    repos: Mutex<HashMap<String, Arc<Mutex<()>>>>, // one change to a repo at a time, whichever window asks
    tracks: Mutex<HashMap<String, (i64, RunTrack)>>, // live runs, by shell id
    running: Mutex<HashMap<i64, i32>>,               // checks going, by id: their process group
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRun {
    pub task_id: Option<i64>,
    pub branch: Option<String>, // with no task: the existing branch to work on
    pub repo: String,
    pub base: String,
    pub agent: String,
    pub shell_id: String,
    pub prompt: String,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub task: Option<store::Task>,
    pub run: store::Run,
    pub prompt_path: String,
}

impl Forum {
    /// A Forum over `db`, keeping its files in `dir`.
    pub fn new(db: Res<Connection>, dir: PathBuf) -> Forum {
        Forum { db: Mutex::new(db), dir, repos: Default::default(), tracks: Default::default(), running: Default::default() }
    }

    pub fn db<T>(&self, f: impl FnOnce(&Connection) -> Res<T>) -> Res<T> {
        let conn = self.db.lock().unwrap();
        f(conn.as_ref().map_err(|e| format!("The Forum's database couldn't be opened: {e}"))?)
    }

    fn repo_lock(&self, repo: &str) -> Arc<Mutex<()>> {
        self.repos.lock().unwrap().entry(repo.to_string()).or_default().clone()
    }

    /// Give a task its branch and worktree if it has none (or a branch a worktree), and record a run in it. Starting the
    /// agent is the caller's: it's typed into the shell `shell_id`, which a window spawns when it shows the terminal.
    pub fn start_run(&self, r: StartRun, now: i64) -> Res<Started> {
        // It names a folder here, and it comes from a window
        if r.shell_id.is_empty() || !r.shell_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!("Bad shell id: {}", r.shell_id));
        }
        let repo = match r.task_id {
            Some(id) => self.db(|c| store::task_get(c, id))?.repo,
            None => r.repo.clone(),
        };
        let lock = self.repo_lock(&repo);
        let _one_at_a_time = lock.lock().unwrap();
        // Read under the lock: it may have changed while waiting
        let task = r.task_id.map(|id| self.db(|c| store::task_get(c, id))).transpose()?;
        let (branch, path) = match &task {
            Some(t) if t.state != "open" => return Err(format!("T-{} is {}: reopen it to run it", t.num, t.state)),
            Some(t) => {
                let (branch, path) = gitops::names(&repo, t.num, &t.title);
                (t.branch.clone().unwrap_or(branch), t.worktree.clone().unwrap_or(path))
            }
            None => {
                let branch = r.branch.clone().ok_or("A run needs a task or a branch")?;
                if branch == r.base {
                    return Err(format!("{branch} is the branch work merges into: an agent needs a branch of its own"));
                }
                if !gitops::branch_exists(&repo, &branch) {
                    return Err(format!("There's no branch {branch}"));
                }
                let path = gitops::worktree_of_branch(&repo, &branch);
                (branch, path)
            }
        };
        if self.db(|c| store::run_open_on_branch(c, &repo, &branch))?.is_some() {
            return Err(format!("{branch} already has a run going"));
        }
        let worktree = gitops::ensure_worktree(&repo, &branch, &path, &r.base)?;
        let prompt_path = self.write_prompt(&r.shell_id, &r.prompt)?;
        let new = store::NewRun { task_id: r.task_id, repo: &repo, branch: &branch, worktree: &worktree, shell_id: &r.shell_id, agent: &r.agent };
        let (task, run) = self.db(|c| {
            let run = store::run_insert(c, &new, now)?;
            let task = task.as_ref().map(|t| store::task_set_work(c, t.id, &branch, &worktree, now)).transpose()?;
            Ok((task, run))
        })?;
        self.tracks.lock().unwrap().insert(r.shell_id, (run.id, RunTrack::new(Instant::now())));
        Ok(Started { task, run, prompt_path: prompt_path.to_string_lossy().into_owned() })
    }

    /// The prompt goes in a file for the shell to read, not on its command line: a line typed before the shell has finished
    /// starting goes through the terminal's line buffer, which cuts long ones short on macOS.
    fn write_prompt(&self, shell_id: &str, prompt: &str) -> Res<PathBuf> {
        let dir = self.dir.join("runs").join(shell_id);
        std::fs::create_dir_all(&dir).map_err(err)?;
        let path = dir.join("prompt.md");
        std::fs::write(&path, prompt).map_err(err)?;
        Ok(path)
    }

    /// Commit what's left uncommitted on `branch`, in its worktree.
    pub fn commit_remaining(&self, repo: &str, branch: &str, message: &str) -> Res<String> {
        let lock = self.repo_lock(repo);
        let _one_at_a_time = lock.lock().unwrap();
        let worktree = gitops::worktree_of(repo, branch)?.ok_or_else(|| format!("{branch} has no worktree"))?;
        gitops::commit_all(&worktree, message)
    }

    /// Advance every live run with how its shell is now; returns what happened, for `record`. Whichever window's poll this
    /// is, it's one step, under one lock.
    pub fn observe(&self, now: Instant, presence: impl Fn(&str) -> Presence) -> Vec<(i64, RunEvent)> {
        let mut tracks = self.tracks.lock().unwrap();
        let mut events = Vec::new();
        tracks.retain(|shell, (run, track)| match track.step(now, presence(shell)) {
            Some(e) => {
                events.push((*run, e));
                !matches!(e, RunEvent::Ended(_))
            }
            None => true,
        });
        events
    }

    pub fn record(&self, events: &[(i64, RunEvent)], now: i64) -> Res<()> {
        self.db(|c| {
            for (run, e) in events {
                match e {
                    RunEvent::AgentSeen => store::run_seen(c, *run, now)?,
                    RunEvent::Ended(why) => store::run_end(c, *run, end_reason(*why), now)?,
                }
            }
            Ok(())
        })
    }
}

fn end_reason(why: RunEnd) -> &'static str {
    match why {
        RunEnd::AgentExited => "agent_exited",
        RunEnd::ShellClosed => "shell_closed",
        RunEnd::NeverStarted => "never_started",
    }
}

/// Open the database and close the runs that the last quit cut off.
pub fn init(app: &AppHandle) -> Shared {
    let dir = app.path().app_data_dir().map_err(err);
    let conn = dir.as_ref().map_err(String::clone).and_then(|dir| {
        std::fs::create_dir_all(dir).map_err(err)?;
        let conn = store::open(&Path::new(dir).join("forum.sqlite"))?;
        store::sweep(&conn, now_ms())?;
        Ok(conn)
    });
    if let Err(e) = &conn {
        eprintln!("forum: {e}");
    }
    Arc::new(Forum::new(conn, dir.unwrap_or_default()))
}

/// `pty_status`'s poll: move the live runs along, and write down what happened off the main path.
pub fn on_poll(app: &AppHandle, now: Instant, presence: impl Fn(&str) -> Presence) {
    let Some(forum) = app.try_state::<Shared>() else { return };
    let events = forum.observe(now, presence);
    if events.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = app.state::<Shared>().record(&events, now_ms()) {
            eprintln!("forum: {e}");
        }
        let _ = app.emit("tasks-changed", ());
    });
}

/// Run `f` with the Forum, off the main thread.
async fn with<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&Shared) -> Res<T> + Send + 'static) -> Res<T> {
    blocking(move || f(&app.state::<Shared>())).await
}

/// `with`, for a change: every window hears about it.
async fn change<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&Shared) -> Res<T> + Send + 'static) -> Res<T> {
    let out = with(app.clone(), f).await?;
    let _ = app.emit("tasks-changed", ());
    Ok(out)
}

#[tauri::command]
pub async fn task_list(app: AppHandle, repo: String) -> Res<Vec<store::Task>> {
    with(app, move |f| f.db(|c| store::task_list(c, &repo))).await
}

#[tauri::command]
pub async fn task_create(app: AppHandle, repo: String, title: String, body: String) -> Res<store::Task> {
    change(app, move |f| f.db(|c| store::task_create(c, &repo, &title, &body, now_ms()))).await
}

#[tauri::command]
pub async fn task_update(app: AppHandle, id: i64, title: String, body: String) -> Res<store::Task> {
    change(app, move |f| f.db(|c| store::task_update(c, id, &title, &body, now_ms()))).await
}

#[tauri::command]
pub async fn task_set_state(app: AppHandle, id: i64, state: String) -> Res<store::Task> {
    change(app, move |f| f.db(|c| store::task_set_state(c, id, &state, now_ms()))).await
}

#[tauri::command]
pub async fn run_start(app: AppHandle, req: StartRun) -> Res<Started> {
    change(app, move |f| f.start_run(req, now_ms())).await
}

#[tauri::command]
pub async fn run_list(app: AppHandle, repo: String) -> Res<Vec<store::Run>> {
    with(app, move |f| f.db(|c| store::run_list(c, &repo))).await
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddComment {
    pub repo: String,
    pub branch: String,
    pub path: String,
    pub line: Option<i64>,
    pub line_text: Option<String>,
    pub tip_sha: String,
    pub body: String,
}

impl AddComment {
    pub fn new(&self) -> store::NewComment<'_> {
        store::NewComment { repo: &self.repo, branch: &self.branch, path: &self.path, line: self.line, line_text: self.line_text.as_deref(), tip_sha: &self.tip_sha, body: &self.body }
    }
}

#[tauri::command]
pub async fn comment_list(app: AppHandle, repo: String, branch: String) -> Res<Vec<store::Comment>> {
    with(app, move |f| f.db(|c| store::comment_list(c, &repo, &branch))).await
}

#[tauri::command]
pub async fn comment_add(app: AppHandle, comment: AddComment) -> Res<store::Comment> {
    change(app, move |f| f.db(|c| store::comment_add(c, &comment.new(), now_ms()))).await
}

#[tauri::command]
pub async fn comment_delete(app: AppHandle, id: i64) -> Res<()> {
    change(app, move |f| f.db(|c| store::comment_delete(c, id))).await
}

#[tauri::command]
pub async fn comment_resolve(app: AppHandle, id: i64) -> Res<()> {
    change(app, move |f| f.db(|c| store::comment_resolve(c, id, now_ms()))).await
}

#[tauri::command]
pub async fn comment_mark_sent(app: AppHandle, ids: Vec<i64>) -> Res<()> {
    change(app, move |f| f.db(|c| store::comment_mark_sent(c, &ids, now_ms()))).await
}

#[tauri::command]
pub async fn check_run(app: AppHandle, repo: String, branch: String, name: String) -> Res<store::Check> {
    let done = app.clone();
    change(app, move |f| {
        f.run_check(&repo, &branch, &name, move || {
            let _ = done.emit("tasks-changed", ());
        })
    })
    .await
}

#[tauri::command]
pub async fn check_cancel(app: AppHandle, id: i64) -> Res<()> {
    with(app, move |f| {
        f.cancel_check(id);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn check_list(app: AppHandle, repo: String, branch: String) -> Res<Vec<store::Check>> {
    with(app, move |f| f.db(|c| store::check_list(c, &repo, &branch))).await
}

#[tauri::command]
pub async fn check_latest(app: AppHandle, repo: String) -> Res<Vec<store::Check>> {
    with(app, move |f| f.db(|c| store::check_latest(c, &repo))).await
}

#[tauri::command]
pub async fn check_log(app: AppHandle, id: i64) -> Res<String> {
    with(app, move |f| f.check_log(id)).await
}

#[tauri::command]
pub async fn commit_remaining(app: AppHandle, repo: String, branch: String, message: String) -> Res<String> {
    change(app, move |f| f.commit_remaining(&repo, &branch, &message)).await
}

#[tauri::command]
pub async fn repo_settings_get(app: AppHandle, repo: String) -> Res<store::RepoSettings> {
    with(app, move |f| f.db(|c| store::settings_get(c, &repo))).await
}

#[tauri::command]
pub async fn repo_settings_set(app: AppHandle, repo: String, settings: store::RepoSettings) -> Res<()> {
    change(app, move |f| f.db(|c| store::settings_set(c, &repo, &settings))).await
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;

    pub(super) struct Fixture {
        pub(super) forum: Shared,
        dir: PathBuf,
        pub(super) repo: String,
    }
    impl Fixture {
        pub(super) fn new(name: &str) -> Fixture {
            let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("forum-run-{}-{name}", std::process::id()));
            let repo = dir.join("repo");
            std::fs::create_dir_all(&repo).unwrap();
            for args in [&["init", "-q", "-b", "main"][..], &["-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "first"]] {
                assert!(Command::new("git").args(args).current_dir(&repo).status().unwrap().success());
            }
            let mut conn = Connection::open_in_memory().unwrap();
            store::migrate(&mut conn).unwrap();
            Fixture { forum: Arc::new(Forum::new(Ok(conn), dir.join("data"))), repo: repo.to_str().unwrap().to_string(), dir }
        }
        pub(super) fn task(&self, title: &str) -> store::Task {
            self.forum.db(|c| store::task_create(c, &self.repo, title, "", 1)).unwrap()
        }
        pub(super) fn start(&self, id: i64, shell: &str) -> Res<Started> {
            self.forum.start_run(StartRun { task_id: Some(id), branch: None, repo: self.repo.clone(), base: "main".into(), agent: "claude".into(), shell_id: shell.into(), prompt: "Do it".into() }, 5)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn starting_a_task_gives_it_a_worktree_a_run_and_a_prompt_file() {
        let f = Fixture::new("start");
        let t = f.task("Add login");
        let s = f.start(t.id, "shell-1").unwrap();
        let task = s.task.unwrap();
        assert_eq!(task.branch.as_deref(), Some("agent/T-1-add-login"));
        assert!(Path::new(task.worktree.as_deref().unwrap()).is_dir());
        assert_eq!(s.run.shell_id, "shell-1");
        assert_eq!(s.run.task_id, Some(t.id));
        assert_eq!(s.run.executor, "host");
        assert_eq!(std::fs::read_to_string(&s.prompt_path).unwrap(), "Do it");
    }

    #[test]
    fn a_task_runs_once_at_a_time_and_again_after_in_the_same_worktree() {
        let f = Fixture::new("again");
        let t = f.task("Twice");
        let first = f.start(t.id, "one").unwrap();
        assert!(f.start(t.id, "two").unwrap_err().contains("already has a run going"));
        let events = f.forum.observe(Instant::now(), |_| Presence::Agent);
        assert_eq!(events, vec![(first.run.id, RunEvent::AgentSeen)]);
        f.forum.record(&events, 7).unwrap();
        f.forum.record(&[(first.run.id, RunEvent::Ended(RunEnd::AgentExited))], 8).unwrap();
        let second = f.start(t.id, "two").unwrap();
        assert_eq!(second.run.worktree, first.run.worktree);
        assert_eq!(second.run.branch, first.run.branch);
    }

    #[test]
    fn a_failed_start_leaves_no_run_behind() {
        let f = Fixture::new("fail");
        let t = f.task("Blocked");
        let (_, path) = gitops::names(&f.repo, t.num, &t.title);
        std::fs::create_dir_all(&path).unwrap();
        assert!(f.start(t.id, "one").is_err());
        assert!(f.forum.db(|c| store::run_list(c, &f.repo)).unwrap().is_empty());
        assert_eq!(f.forum.db(|c| store::task_get(c, t.id)).unwrap().branch, None);
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn only_open_tasks_run_and_shell_ids_cant_name_other_folders() {
        let f = Fixture::new("refuse");
        let t = f.task("Closed");
        f.forum.db(|c| store::task_set_state(c, t.id, "dropped", 2)).unwrap();
        assert!(f.start(t.id, "one").unwrap_err().contains("dropped"));
        let open = f.task("Open");
        assert!(f.start(open.id, "../../evil").unwrap_err().contains("Bad shell id"));
    }

    fn on_branch(f: &Fixture, branch: &str, shell: &str) -> Res<Started> {
        f.forum.start_run(StartRun { task_id: None, branch: Some(branch.into()), repo: f.repo.clone(), base: "main".into(), agent: "claude".into(), shell_id: shell.into(), prompt: "Fix it".into() }, 5)
    }

    #[test]
    fn a_branch_with_no_task_can_get_a_run_in_a_worktree_of_its_own() {
        let f = Fixture::new("branch");
        assert!(Command::new("git").args(["branch", "fix/thing"]).current_dir(&f.repo).status().unwrap().success());
        let s = on_branch(&f, "fix/thing", "one").unwrap();
        assert_eq!(s.task, None);
        assert_eq!(s.run.task_id, None);
        assert_eq!(s.run.worktree, format!("{}-fix-thing", f.repo));
        assert!(Path::new(&s.run.worktree).is_dir());
        assert!(on_branch(&f, "fix/thing", "two").unwrap_err().contains("already has a run going"));
    }

    #[test]
    fn an_agent_isnt_started_on_main_or_on_a_branch_that_isnt_there() {
        let f = Fixture::new("nobranch");
        assert!(on_branch(&f, "main", "one").unwrap_err().contains("branch of its own"));
        assert!(on_branch(&f, "nope", "two").unwrap_err().contains("no branch nope"));
    }

    #[test]
    fn a_run_is_tracked_once_however_many_windows_poll_until_it_ends() {
        let f = Fixture::new("track");
        let t = f.task("Tracked");
        let run = f.start(t.id, "one").unwrap().run;
        let at = Instant::now();
        assert_eq!(f.forum.observe(at, |_| Presence::Agent), vec![(run.id, RunEvent::AgentSeen)]);
        assert!(f.forum.observe(at, |_| Presence::Agent).is_empty(), "a second window's poll changes nothing");
        assert!(f.forum.observe(at + Duration::from_secs(1), |_| Presence::Idle).is_empty());
        let ended = f.forum.observe(at + Duration::from_secs(10), |_| Presence::Idle);
        assert_eq!(ended, vec![(run.id, RunEvent::Ended(RunEnd::AgentExited))]);
        assert!(f.forum.observe(at + Duration::from_secs(20), |_| Presence::Idle).is_empty(), "no longer tracked");
    }
}
