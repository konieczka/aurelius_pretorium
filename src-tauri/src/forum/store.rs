//! The Forum's records: what git and the terminals can't tell us afterwards. A review's diff, commits and branch state
//! aren't here: they're read from git each time. Times are ms since the epoch, passed in so tests can pick them.
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// One entry per schema version, applied in order; a released entry never changes. `user_version` says how many ran.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE tasks (
        id INTEGER PRIMARY KEY,
        repo TEXT NOT NULL,          -- the main checkout's path
        num INTEGER NOT NULL,        -- T-<num>, per repo
        title TEXT NOT NULL,
        body TEXT NOT NULL,
        state TEXT NOT NULL CHECK (state IN ('open', 'done', 'dropped')),
        branch TEXT,
        worktree TEXT,
        merged_sha TEXT,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        UNIQUE (repo, num)
    );
    CREATE TABLE runs (
        id INTEGER PRIMARY KEY,
        task_id INTEGER REFERENCES tasks (id),
        repo TEXT NOT NULL,
        branch TEXT NOT NULL,
        worktree TEXT NOT NULL,
        shell_id TEXT NOT NULL,
        agent TEXT NOT NULL,
        executor TEXT NOT NULL DEFAULT 'host',
        started_at INTEGER NOT NULL,
        agent_seen_at INTEGER,
        ended_at INTEGER,
        end_reason TEXT
    );
    CREATE INDEX runs_open ON runs (shell_id) WHERE ended_at IS NULL;
    CREATE TABLE comments (
        id INTEGER PRIMARY KEY,
        repo TEXT NOT NULL,
        branch TEXT NOT NULL,        -- not a task: a review may have none
        path TEXT NOT NULL,
        line INTEGER,                -- on the new side; none = about the whole file
        line_text TEXT,              -- to find the line again after the branch moves
        tip_sha TEXT NOT NULL,
        body TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        sent_at INTEGER,
        resolved_at INTEGER
    );
    CREATE INDEX comments_branch ON comments (repo, branch);
    CREATE TABLE checks (
        id INTEGER PRIMARY KEY,
        repo TEXT NOT NULL,
        branch TEXT NOT NULL,
        name TEXT NOT NULL,
        tip_sha TEXT NOT NULL,
        clean INTEGER NOT NULL,      -- nothing was uncommitted: the result is the commit's own
        status TEXT NOT NULL CHECK (status IN ('running', 'passed', 'failed', 'cancelled', 'interrupted')),
        exit_code INTEGER,
        log_path TEXT,
        started_at INTEGER NOT NULL,
        ended_at INTEGER
    );
    CREATE INDEX checks_branch ON checks (repo, branch);
    -- Commands live here and never in the repo's files: a downloaded repo must not get to run anything through them.
    CREATE TABLE repo_settings (
        repo TEXT PRIMARY KEY,
        setup_cmd TEXT NOT NULL DEFAULT '',
        checks_json TEXT NOT NULL DEFAULT '[]',
        merge_strategy TEXT NOT NULL DEFAULT 'merge'
    );
", "
    -- The last answer from GitHub for a repo (see github.rs): the page opens with it, and reads it while offline.
    CREATE TABLE gh_cache (
        repo TEXT PRIMARY KEY,
        slug TEXT NOT NULL,
        etag TEXT NOT NULL,
        data TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );
", "
    -- Tasks and review comments moved to .pretorium (see local.rs): a run's task_id is now the issue's number there,
    -- so it can't reference this table any more. The old tables stay until every repo has been imported.
    CREATE TABLE runs_new (
        id INTEGER PRIMARY KEY,
        task_id INTEGER,
        repo TEXT NOT NULL,
        branch TEXT NOT NULL,
        worktree TEXT NOT NULL,
        shell_id TEXT NOT NULL,
        agent TEXT NOT NULL,
        executor TEXT NOT NULL DEFAULT 'host',
        started_at INTEGER NOT NULL,
        agent_seen_at INTEGER,
        ended_at INTEGER,
        end_reason TEXT
    );
    INSERT INTO runs_new SELECT r.id, (SELECT t.num FROM tasks t WHERE t.id = r.task_id), r.repo, r.branch, r.worktree, r.shell_id,
        r.agent, r.executor, r.started_at, r.agent_seen_at, r.ended_at, r.end_reason FROM runs r;
    DROP TABLE runs;
    ALTER TABLE runs_new RENAME TO runs;
    CREATE INDEX runs_open ON runs (shell_id) WHERE ended_at IS NULL;
", "
    -- Strategy (see strategy.rs): a board per workspace folder. Its columns' agents and prompts live here, never in a repo.
    CREATE TABLE strategy_columns (
        id INTEGER PRIMARY KEY,
        board TEXT NOT NULL,
        pos INTEGER NOT NULL,
        name TEXT NOT NULL,
        agent TEXT NOT NULL DEFAULT '',  -- its command (claude, codex, ...); '' = no agent
        prompt TEXT NOT NULL DEFAULT '',
        ask TEXT NOT NULL DEFAULT '',    -- the question the move sheet asks
        note TEXT NOT NULL DEFAULT '',   -- the file its agent writes, in .pretorium/strategy
        back_to INTEGER,                 -- where a card goes when its agent finds a problem; none = the column before
        delivers INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX strategy_columns_board ON strategy_columns (board, pos);
    -- A worktree on a board. What git can say (its size, commits, conflicts) isn't kept here.
    CREATE TABLE strategy_cards (
        id INTEGER PRIMARY KEY,
        board TEXT NOT NULL,
        repo TEXT NOT NULL,
        worktree TEXT NOT NULL,
        branch TEXT NOT NULL,
        tip TEXT NOT NULL DEFAULT '',    -- last seen, to tell whether main has it once the branch is gone
        title TEXT NOT NULL,
        brief TEXT NOT NULL DEFAULT '',
        column_id INTEGER,               -- none: on the shelf
        moved_at INTEGER NOT NULL,
        merged_sha TEXT,
        delivered_at INTEGER,
        created_at INTEGER NOT NULL
    );
    CREATE UNIQUE INDEX strategy_cards_live ON strategy_cards (board, worktree) WHERE delivered_at IS NULL;
    -- One visit of a card to a column. The latest is the card's current one.
    CREATE TABLE strategy_stages (
        id INTEGER PRIMARY KEY AUTOINCREMENT, -- never reused: its number is in an agent's prompt
        card_id INTEGER NOT NULL,
        column_id INTEGER,
        column_name TEXT NOT NULL,       -- as it was: columns can be renamed and removed
        note_file TEXT NOT NULL DEFAULT '',
        agent TEXT NOT NULL DEFAULT '',
        input TEXT NOT NULL DEFAULT '',  -- what you wrote in the move sheet
        prompt TEXT NOT NULL DEFAULT '', -- as you saw it, without the text Pretorium adds
        dir TEXT NOT NULL DEFAULT '',    -- the checkout its agent starts in
        shell_id TEXT,
        run_id INTEGER,
        state TEXT NOT NULL CHECK (state IN ('queued', 'started', 'done', 'problem')),
        summary TEXT NOT NULL DEFAULT '',
        note TEXT NOT NULL DEFAULT '',   -- a copy of what its agent wrote: the worktree goes, this stays
        created_at INTEGER NOT NULL,
        reported_at INTEGER
    );
    CREATE INDEX strategy_stages_card ON strategy_stages (card_id);
"];

/// Bring a connection to the current schema, each step whole or not at all.
pub fn migrate(conn: &mut Connection) -> Res<()> {
    let at = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).map_err(err)? as usize;
    if at > MIGRATIONS.len() {
        return Err(format!("The Forum's database is from a newer version of the app (schema {at})"));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(at) {
        let tx = conn.transaction().map_err(err)?;
        tx.execute_batch(sql).map_err(err)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64).map_err(err)?;
        tx.commit().map_err(err)?;
    }
    Ok(())
}

pub fn open(path: &std::path::Path) -> Res<Connection> {
    let mut conn = Connection::open(path).map_err(err)?;
    conn.pragma_update(None, "journal_mode", "WAL").map_err(err)?;
    conn.pragma_update(None, "foreign_keys", true).map_err(err)?;
    conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(err)?;
    migrate(&mut conn)?;
    Ok(conn)
}

/// Quitting ends every shell and check (see `quit`), so one still open when the app starts was cut off. Returns how many.
pub fn sweep(conn: &Connection, now: i64) -> Res<usize> {
    let runs = conn.execute("UPDATE runs SET ended_at = ?1, end_reason = 'interrupted' WHERE ended_at IS NULL", [now]).map_err(err)?;
    let checks = conn.execute("UPDATE checks SET ended_at = ?1, status = 'interrupted' WHERE status = 'running'", [now]).map_err(err)?;
    Ok(runs + checks)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: i64,
    pub repo: String,
    pub num: i64,
    pub title: String,
    pub body: String,
    pub state: String,
    pub branch: Option<String>,
    pub worktree: Option<String>,
    pub merged_sha: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

const TASK: &str = "id, repo, num, title, body, state, branch, worktree, merged_sha, created_at, updated_at";

fn task(r: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        repo: r.get(1)?,
        num: r.get(2)?,
        title: r.get(3)?,
        body: r.get(4)?,
        state: r.get(5)?,
        branch: r.get(6)?,
        worktree: r.get(7)?,
        merged_sha: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
    })
}

/// A repo's tasks, newest first.
pub fn task_list(conn: &Connection, repo: &str) -> Res<Vec<Task>> {
    let mut q = conn.prepare(&format!("SELECT {TASK} FROM tasks WHERE repo = ?1 ORDER BY num DESC")).map_err(err)?;
    let rows = q.query_map([repo], task).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// An agent's stint at some work: its shell, and when it came and went. What it's doing right now isn't here: the
/// terminals say that (`pty_status`), and it would go stale.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: i64,
    pub task_id: Option<i64>,
    pub repo: String,
    pub branch: String,
    pub worktree: String,
    pub shell_id: String,
    pub agent: String,
    pub executor: String,
    pub started_at: i64,
    pub agent_seen_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub end_reason: Option<String>,
}

const RUN: &str = "id, task_id, repo, branch, worktree, shell_id, agent, executor, started_at, agent_seen_at, ended_at, end_reason";

fn run(r: &Row) -> rusqlite::Result<Run> {
    Ok(Run {
        id: r.get(0)?,
        task_id: r.get(1)?,
        repo: r.get(2)?,
        branch: r.get(3)?,
        worktree: r.get(4)?,
        shell_id: r.get(5)?,
        agent: r.get(6)?,
        executor: r.get(7)?,
        started_at: r.get(8)?,
        agent_seen_at: r.get(9)?,
        ended_at: r.get(10)?,
        end_reason: r.get(11)?,
    })
}

pub struct NewRun<'a> {
    pub task_id: Option<i64>,
    pub repo: &'a str,
    pub branch: &'a str,
    pub worktree: &'a str,
    pub shell_id: &'a str,
    pub agent: &'a str,
}

pub fn run_insert(conn: &Connection, r: &NewRun, now: i64) -> Res<Run> {
    conn.query_row(
        &format!("INSERT INTO runs (task_id, repo, branch, worktree, shell_id, agent, started_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) RETURNING {RUN}"),
        params![r.task_id, r.repo, r.branch, r.worktree, r.shell_id, r.agent, now],
        run,
    )
    .map_err(err)
}

pub fn run_get(conn: &Connection, id: i64) -> Res<Option<Run>> {
    conn.query_row(&format!("SELECT {RUN} FROM runs WHERE id = ?1"), [id], run).optional().map_err(err)
}

/// A repo's runs, latest first. Enough to show what's going on, not its whole history.
pub fn run_list(conn: &Connection, repo: &str) -> Res<Vec<Run>> {
    let mut q = conn.prepare(&format!("SELECT {RUN} FROM runs WHERE repo = ?1 ORDER BY id DESC LIMIT 500")).map_err(err)?;
    let rows = q.query_map([repo], run).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The run going on a branch, if any: one at a time, or two agents would edit the same files.
pub fn run_open_on_branch(conn: &Connection, repo: &str, branch: &str) -> Res<Option<Run>> {
    conn.query_row(&format!("SELECT {RUN} FROM runs WHERE repo = ?1 AND branch = ?2 AND ended_at IS NULL ORDER BY id DESC LIMIT 1"), [repo, branch], run).optional().map_err(err)
}

pub fn run_seen(conn: &Connection, id: i64, now: i64) -> Res<()> {
    conn.execute("UPDATE runs SET agent_seen_at = COALESCE(agent_seen_at, ?2) WHERE id = ?1", params![id, now]).map(|_| ()).map_err(err)
}

/// A run's end. The first one stands: a run can't end twice.
pub fn run_end(conn: &Connection, id: i64, reason: &str, now: i64) -> Res<()> {
    conn.execute("UPDATE runs SET ended_at = ?2, end_reason = ?3 WHERE id = ?1 AND ended_at IS NULL", params![id, now, reason]).map(|_| ()).map_err(err)
}

/// What a reviewer said about a branch: about a line (on the new side, with its text, to find it again once the branch
/// moves) or, without one, the whole file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: i64,
    pub repo: String,
    pub branch: String,
    pub path: String,
    pub line: Option<i64>,
    pub line_text: Option<String>,
    pub tip_sha: String,
    pub body: String,
    pub created_at: i64,
    pub sent_at: Option<i64>,
    pub resolved_at: Option<i64>,
}

const COMMENT: &str = "id, repo, branch, path, line, line_text, tip_sha, body, created_at, sent_at, resolved_at";

fn comment(r: &Row) -> rusqlite::Result<Comment> {
    Ok(Comment {
        id: r.get(0)?,
        repo: r.get(1)?,
        branch: r.get(2)?,
        path: r.get(3)?,
        line: r.get(4)?,
        line_text: r.get(5)?,
        tip_sha: r.get(6)?,
        body: r.get(7)?,
        created_at: r.get(8)?,
        sent_at: r.get(9)?,
        resolved_at: r.get(10)?,
    })
}

/// A branch's comments, oldest first, as a conversation reads.
pub fn comment_list(conn: &Connection, repo: &str, branch: &str) -> Res<Vec<Comment>> {
    let mut q = conn.prepare(&format!("SELECT {COMMENT} FROM comments WHERE repo = ?1 AND branch = ?2 ORDER BY id")).map_err(err)?;
    let rows = q.query_map([repo, branch], comment).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// One go of one of a repo's checks on a branch.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: i64,
    pub repo: String,
    pub branch: String,
    pub name: String,
    pub tip_sha: String,
    pub clean: bool,
    pub status: String,
    pub exit_code: Option<i32>,
    pub log_path: Option<String>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

const CHECK: &str = "id, repo, branch, name, tip_sha, clean, status, exit_code, log_path, started_at, ended_at";

fn check(r: &Row) -> rusqlite::Result<Check> {
    Ok(Check {
        id: r.get(0)?,
        repo: r.get(1)?,
        branch: r.get(2)?,
        name: r.get(3)?,
        tip_sha: r.get(4)?,
        clean: r.get(5)?,
        status: r.get(6)?,
        exit_code: r.get(7)?,
        log_path: r.get(8)?,
        started_at: r.get(9)?,
        ended_at: r.get(10)?,
    })
}

pub struct NewCheck<'a> {
    pub repo: &'a str,
    pub branch: &'a str,
    pub name: &'a str,
    pub tip_sha: &'a str,
    pub clean: bool,
}

pub fn check_insert(conn: &Connection, n: &NewCheck, now: i64) -> Res<Check> {
    conn.query_row(
        &format!("INSERT INTO checks (repo, branch, name, tip_sha, clean, status, started_at) VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6) RETURNING {CHECK}"),
        params![n.repo, n.branch, n.name, n.tip_sha, n.clean, now],
        check,
    )
    .map_err(err)
}

pub fn check_get(conn: &Connection, id: i64) -> Res<Check> {
    conn.query_row(&format!("SELECT {CHECK} FROM checks WHERE id = ?1"), [id], check).optional().map_err(err)?.ok_or_else(|| format!("No check {id}"))
}

pub fn check_set_log(conn: &Connection, id: i64, path: &str) -> Res<()> {
    conn.execute("UPDATE checks SET log_path = ?2 WHERE id = ?1", params![id, path]).map(|_| ()).map_err(err)
}

pub fn check_finish(conn: &Connection, id: i64, status: &str, code: Option<i32>, now: i64) -> Res<()> {
    conn.execute("UPDATE checks SET status = ?2, exit_code = ?3, ended_at = ?4 WHERE id = ?1", params![id, status, code, now]).map(|_| ()).map_err(err)
}

pub fn check_running(conn: &Connection, repo: &str, branch: &str, name: &str) -> Res<Option<Check>> {
    conn.query_row(&format!("SELECT {CHECK} FROM checks WHERE repo = ?1 AND branch = ?2 AND name = ?3 AND status = 'running'"), [repo, branch, name], check).optional().map_err(err)
}

fn checks_where(conn: &Connection, filter: &str, args: &[&str]) -> Res<Vec<Check>> {
    let mut q = conn.prepare(&format!("SELECT {CHECK} FROM checks WHERE id IN (SELECT MAX(id) FROM checks WHERE {filter} GROUP BY repo, branch, name) ORDER BY id")).map_err(err)?;
    let rows = q.query_map(rusqlite::params_from_iter(args), check).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// A repo's latest result of each check on each branch.
pub fn check_latest(conn: &Connection, repo: &str) -> Res<Vec<Check>> {
    checks_where(conn, "repo = ?1", &[repo])
}

/// A branch's latest result of each check.
pub fn check_list(conn: &Connection, repo: &str, branch: &str) -> Res<Vec<Check>> {
    checks_where(conn, "repo = ?1 AND branch = ?2", &[repo, branch])
}

/// Runs on a branch end because it's being cleaned away.
pub fn run_end_on_branch(conn: &Connection, repo: &str, branch: &str, reason: &str, now: i64) -> Res<()> {
    conn.execute("UPDATE runs SET ended_at = ?3, end_reason = ?4 WHERE repo = ?1 AND branch = ?2 AND ended_at IS NULL", params![repo, branch, now, reason]).map(|_| ()).map_err(err)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckCommand {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSettings {
    pub setup_cmd: String,
    pub checks: Vec<CheckCommand>,
    pub merge_strategy: String,
}

impl Default for RepoSettings {
    fn default() -> Self {
        RepoSettings { setup_cmd: String::new(), checks: Vec::new(), merge_strategy: "merge".into() }
    }
}

pub fn settings_get(conn: &Connection, repo: &str) -> Res<RepoSettings> {
    let found: Option<(String, String, String)> = conn
        .query_row("SELECT setup_cmd, checks_json, merge_strategy FROM repo_settings WHERE repo = ?1", [repo], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()
        .map_err(err)?;
    let Some((setup_cmd, checks, merge_strategy)) = found else {
        return Ok(RepoSettings::default());
    };
    Ok(RepoSettings { setup_cmd, checks: serde_json::from_str(&checks).map_err(err)?, merge_strategy })
}

pub fn settings_set(conn: &Connection, repo: &str, s: &RepoSettings) -> Res<()> {
    if !matches!(s.merge_strategy.as_str(), "merge" | "squash") {
        return Err(format!("Unknown merge strategy: {}", s.merge_strategy));
    }
    conn.execute(
        "INSERT INTO repo_settings (repo, setup_cmd, checks_json, merge_strategy) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (repo) DO UPDATE SET setup_cmd = ?2, checks_json = ?3, merge_strategy = ?4",
        params![repo, s.setup_cmd, serde_json::to_string(&s.checks).map_err(err)?, s.merge_strategy],
    )
    .map_err(err)?;
    Ok(())
}

/// The old tables: only their import (local.rs) reads them now. Tests still seed them through these.
#[cfg(test)]
mod legacy {
    use super::*;

    pub fn task_get(conn: &Connection, id: i64) -> Res<Task> {
        conn.query_row(&format!("SELECT {TASK} FROM tasks WHERE id = ?1"), [id], task).optional().map_err(err)?.ok_or_else(|| format!("No task {id}"))
    }

    fn title_of(title: &str) -> Res<&str> {
        match title.trim() {
            "" => Err("A task needs a title".into()),
            t => Ok(t),
        }
    }

    /// A new open task, numbered after the repo's last one. Tasks are never deleted, so a number is never used twice.
    pub fn task_create(conn: &Connection, repo: &str, title: &str, body: &str, now: i64) -> Res<Task> {
        let id: i64 = conn
            .query_row(
                "INSERT INTO tasks (repo, num, title, body, state, created_at, updated_at)
                 VALUES (?1, (SELECT COALESCE(MAX(num), 0) + 1 FROM tasks WHERE repo = ?1), ?2, ?3, 'open', ?4, ?4)
                 RETURNING id",
                params![repo, title_of(title)?, body, now],
                |r| r.get(0),
            )
            .map_err(err)?;
        task_get(conn, id)
    }

    pub fn task_update(conn: &Connection, id: i64, title: &str, body: &str, now: i64) -> Res<Task> {
        conn.execute("UPDATE tasks SET title = ?2, body = ?3, updated_at = ?4 WHERE id = ?1", params![id, title_of(title)?, body, now]).map_err(err)?;
        task_get(conn, id)
    }

    pub fn task_set_state(conn: &Connection, id: i64, state: &str, now: i64) -> Res<Task> {
        conn.execute("UPDATE tasks SET state = ?2, updated_at = ?3 WHERE id = ?1", params![id, state, now]).map_err(err)?;
        task_get(conn, id)
    }

    pub struct NewComment<'a> {
        pub repo: &'a str,
        pub branch: &'a str,
        pub path: &'a str,
        pub line: Option<i64>,
        pub line_text: Option<&'a str>,
        pub tip_sha: &'a str,
        pub body: &'a str,
    }

    pub fn comment_add(conn: &Connection, c: &NewComment, now: i64) -> Res<Comment> {
        let body = c.body.trim();
        if body.is_empty() {
            return Err("A comment needs some text".into());
        }
        conn.query_row(
            &format!("INSERT INTO comments (repo, branch, path, line, line_text, tip_sha, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) RETURNING {COMMENT}"),
            params![c.repo, c.branch, c.path, c.line, c.line_text, c.tip_sha, body, now],
            comment,
        )
        .map_err(err)
    }

    pub fn comment_delete(conn: &Connection, id: i64) -> Res<()> {
        conn.execute("DELETE FROM comments WHERE id = ?1", [id]).map(|_| ()).map_err(err)
    }

    pub fn comment_resolve(conn: &Connection, id: i64, now: i64) -> Res<()> {
        conn.execute("UPDATE comments SET resolved_at = ?2 WHERE id = ?1", [id, now]).map(|_| ()).map_err(err)
    }

    pub fn comment_mark_sent(conn: &Connection, ids: &[i64], now: i64) -> Res<()> {
        for id in ids {
            conn.execute("UPDATE comments SET sent_at = ?2 WHERE id = ?1", [*id, now]).map_err(err)?;
        }
        Ok(())
    }
}
#[cfg(test)]
pub use legacy::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        migrate(&mut c).unwrap();
        c
    }
    fn version(c: &Connection) -> usize {
        c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap() as usize
    }

    #[test]
    fn migrating_reaches_the_latest_schema_and_again_changes_nothing() {
        let mut c = db();
        assert_eq!(version(&c), MIGRATIONS.len());
        task_create(&c, "/r", "Keep me", "", 1).unwrap();
        migrate(&mut c).unwrap();
        assert_eq!(task_list(&c, "/r").unwrap().len(), 1);
    }

    #[test]
    fn a_database_of_the_last_release_keeps_its_runs_and_gains_strategy() {
        let mut c = Connection::open_in_memory().unwrap();
        for (i, sql) in MIGRATIONS[..3].iter().enumerate() {
            c.execute_batch(sql).unwrap();
            c.pragma_update(None, "user_version", (i + 1) as i64).unwrap();
        }
        let r = NewRun { task_id: Some(4), repo: "/r", branch: "b", worktree: "/r-b", shell_id: "s", agent: "claude" };
        run_insert(&c, &r, 1).unwrap();
        migrate(&mut c).unwrap();
        assert_eq!(version(&c), 4);
        assert_eq!(run_list(&c, "/r").unwrap()[0].task_id, Some(4));
        c.execute("INSERT INTO strategy_cards (board, repo, worktree, branch, title, moved_at, created_at) VALUES ('/w', '/r', '/r-b', 'b', 'B', 1, 1)", []).unwrap();
        let twice = c.execute("INSERT INTO strategy_cards (board, repo, worktree, branch, title, moved_at, created_at) VALUES ('/w', '/r', '/r-b', 'b', 'B', 1, 1)", []);
        assert!(twice.is_err(), "a worktree is on a board once");
    }

    #[test]
    fn a_database_from_a_newer_app_is_refused_untouched() {
        let mut c = db();
        c.pragma_update(None, "user_version", (MIGRATIONS.len() + 1) as i64).unwrap();
        assert!(migrate(&mut c).unwrap_err().contains("newer version"));
        assert_eq!(version(&c), MIGRATIONS.len() + 1);
    }

    #[test]
    fn opening_a_file_keeps_its_records_and_uses_wal() {
        let dir = std::env::temp_dir().join(format!("forum-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("forum.sqlite");
        task_create(&open(&path).unwrap(), "/r", "Stays", "", 1).unwrap();
        let again = open(&path).unwrap();
        assert_eq!(task_list(&again, "/r").unwrap()[0].title, "Stays");
        let mode: String = again.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        drop(again);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tasks_number_per_repo_and_list_newest_first() {
        let c = db();
        task_create(&c, "/a", "First", "", 1).unwrap();
        task_create(&c, "/a", "Second", "body", 2).unwrap();
        let other = task_create(&c, "/b", "Other", "", 3).unwrap();
        assert_eq!(other.num, 1);
        let list = task_list(&c, "/a").unwrap();
        assert_eq!(list.iter().map(|t| (t.num, t.title.as_str())).collect::<Vec<_>>(), [(2, "Second"), (1, "First")]);
        assert_eq!(list[0].state, "open");
    }

    #[test]
    fn a_task_needs_a_title_and_a_known_state() {
        let c = db();
        assert!(task_create(&c, "/a", "   ", "", 1).is_err());
        let t = task_create(&c, "/a", "  Trimmed ", "", 1).unwrap();
        assert_eq!(t.title, "Trimmed");
        assert!(task_update(&c, t.id, "", "", 2).is_err());
        assert!(task_set_state(&c, t.id, "merged", 2).is_err());
        assert_eq!(task_set_state(&c, t.id, "done", 2).unwrap().state, "done");
    }

    #[test]
    fn updating_a_task_changes_its_text_and_time_only() {
        let c = db();
        let t = task_create(&c, "/a", "Old", "old", 1).unwrap();
        let u = task_update(&c, t.id, "New", "new", 5).unwrap();
        assert_eq!((u.title.as_str(), u.body.as_str(), u.num, u.created_at, u.updated_at), ("New", "new", t.num, 1, 5));
        assert!(task_update(&c, 999, "x", "", 5).is_err());
    }

    #[test]
    fn the_sweep_ends_only_runs_still_open() {
        let c = db();
        let run = |shell: &str, ended: Option<i64>| {
            c.execute(
                "INSERT INTO runs (repo, branch, worktree, shell_id, agent, started_at, ended_at, end_reason) VALUES ('/r', 'b', '/w', ?1, 'claude', 1, ?2, ?3)",
                params![shell, ended, ended.map(|_| "gone")],
            )
            .unwrap();
        };
        run("live", None);
        run("over", Some(5));
        let running = check_insert(&c, &NewCheck { repo: "/r", branch: "b", name: "t", tip_sha: "a", clean: true }, 1).unwrap();
        let over = check_insert(&c, &NewCheck { repo: "/r", branch: "b", name: "u", tip_sha: "a", clean: true }, 1).unwrap();
        check_finish(&c, over.id, "passed", Some(0), 2).unwrap();
        assert_eq!(sweep(&c, 9).unwrap(), 2);
        assert_eq!(check_get(&c, running.id).unwrap().status, "interrupted");
        assert_eq!(check_get(&c, over.id).unwrap().status, "passed");
        let ends = |s: &str| c.query_row("SELECT ended_at, end_reason FROM runs WHERE shell_id = ?1", [s], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).unwrap();
        assert_eq!(ends("live"), (9, "interrupted".to_string()));
        assert_eq!(ends("over"), (5, "gone".to_string()));
        assert_eq!(sweep(&c, 10).unwrap(), 0);
    }

    #[test]
    fn a_run_records_when_its_agent_came_and_only_its_first_end() {
        let c = db();
        let new = NewRun { task_id: None, repo: "/r", branch: "b", worktree: "/w", shell_id: "s", agent: "claude" };
        let r = run_insert(&c, &new, 1).unwrap();
        assert_eq!((r.executor.as_str(), r.agent_seen_at, r.ended_at), ("host", None, None));
        run_seen(&c, r.id, 2).unwrap();
        run_seen(&c, r.id, 3).unwrap();
        run_end(&c, r.id, "agent_exited", 4).unwrap();
        run_end(&c, r.id, "shell_closed", 5).unwrap();
        let got = &run_list(&c, "/r").unwrap()[0];
        assert_eq!((got.agent_seen_at, got.ended_at, got.end_reason.as_deref()), (Some(2), Some(4), Some("agent_exited")));
    }

    #[test]
    fn only_a_run_still_going_counts_as_a_branchs_open_run() {
        let c = db();
        assert_eq!(run_open_on_branch(&c, "/r", "b").unwrap(), None);
        let new = NewRun { task_id: None, repo: "/r", branch: "b", worktree: "/w", shell_id: "s", agent: "claude" };
        let r = run_insert(&c, &new, 1).unwrap();
        assert_eq!(run_open_on_branch(&c, "/r", "b").unwrap().map(|o| o.id), Some(r.id));
        assert_eq!(run_open_on_branch(&c, "/r", "other").unwrap(), None);
        assert_eq!(run_open_on_branch(&c, "/elsewhere", "b").unwrap(), None);
        run_end(&c, r.id, "agent_exited", 2).unwrap();
        assert_eq!(run_open_on_branch(&c, "/r", "b").unwrap(), None);
    }

    fn a_comment(line: Option<i64>, body: &'static str) -> NewComment<'static> {
        NewComment { repo: "/r", branch: "b", path: "a.ts", line, line_text: line.map(|_| "x"), tip_sha: "abc", body }
    }

    #[test]
    fn comments_stay_with_their_branch_in_order_and_need_text() {
        let c = db();
        comment_add(&c, &a_comment(Some(3), " First "), 1).unwrap();
        comment_add(&c, &a_comment(None, "Second"), 2).unwrap();
        comment_add(&c, &NewComment { branch: "other", ..a_comment(None, "Elsewhere") }, 3).unwrap();
        let got = comment_list(&c, "/r", "b").unwrap();
        assert_eq!(got.iter().map(|x| (x.line, x.body.as_str())).collect::<Vec<_>>(), [(Some(3), "First"), (None, "Second")]);
        assert_eq!(got[0].line_text.as_deref(), Some("x"));
        assert!(comment_add(&c, &a_comment(None, "   "), 4).is_err());
    }

    #[test]
    fn a_comment_can_be_sent_resolved_and_deleted() {
        let c = db();
        let a = comment_add(&c, &a_comment(None, "One"), 1).unwrap();
        let b = comment_add(&c, &a_comment(None, "Two"), 1).unwrap();
        comment_mark_sent(&c, &[a.id, b.id], 5).unwrap();
        comment_resolve(&c, a.id, 6).unwrap();
        comment_delete(&c, b.id).unwrap();
        let got = comment_list(&c, "/r", "b").unwrap();
        assert_eq!(got.iter().map(|x| (x.id, x.sent_at, x.resolved_at)).collect::<Vec<_>>(), [(a.id, Some(5), Some(6))]);
    }

    #[test]
    fn settings_default_until_set_and_stay_per_repo() {
        let c = db();
        assert_eq!(settings_get(&c, "/a").unwrap(), RepoSettings::default());
        let s = RepoSettings { setup_cmd: "bun install".into(), checks: vec![CheckCommand { name: "test".into(), command: "bun test".into() }], merge_strategy: "squash".into() };
        settings_set(&c, "/a", &s).unwrap();
        settings_set(&c, "/a", &s).unwrap(); // over itself
        assert_eq!(settings_get(&c, "/a").unwrap(), s);
        assert_eq!(settings_get(&c, "/b").unwrap(), RepoSettings::default());
        assert!(settings_set(&c, "/a", &RepoSettings { merge_strategy: "rebase".into(), ..s }).is_err());
    }
}
