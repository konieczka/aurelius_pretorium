//! The Forum's GitHub side, read and written through gh: Pretorium keeps no token of its own. A repository is
//! checked with one conditional request (the most recently updated issue or PR, with its ETag: a 304 costs no rate
//! limit), and refetched with one GraphQL query only when that moved. The last answer is kept in the Forum's
//! database, so the page opens at once and still reads while offline.
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

use super::{now_ms, Shared};
use crate::{err, Res};

const FOCUSED: Duration = Duration::from_secs(10);
const BACKGROUND: Duration = Duration::from_secs(60);
const LIMITED: Duration = Duration::from_secs(120);
/// Checks finishing don't bump a PR's updated time: while some are pending, refetch this often anyway.
const PENDING: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Gh {
    repos: Mutex<HashMap<String, Entry>>,
}

/// How fresh the page's GitHub side is. Mirrored by `GhState` in gh.ts.
#[derive(Serialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SyncState {
    #[default]
    Live,
    /// Offline: showing the last answer
    Stale,
    NoAuth,
    NoGh,
    /// No GitHub remote
    None,
    /// The rate limit is low or used up: checking less often
    Limited,
}

#[derive(Clone, Default)]
struct Entry {
    remote: Option<Remote>,
    etag: String,
    data: Option<Value>,
    fetched_at: i64, // ms
    checked: Option<Instant>,
    fetched: Option<Instant>,
    state: SyncState,
    message: String,
    limited: bool,
    limited_until: i64, // ms, from x-ratelimit-reset
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GhView {
    state: SyncState,
    message: String,
    remote: Option<Remote>,
    data: Option<Value>,
    fetched_at: i64,
    limited_until: i64,
}

/// A GitHub remote: its host and `owner/name`.
#[derive(Debug, PartialEq, Clone, Serialize)]
pub struct Remote {
    pub name: String,
    pub host: String,
    pub slug: String,
}

/// `https://host/owner/repo(.git)`, `git@host:owner/repo(.git)` or `ssh://git@host/owner/repo` → (host, owner/repo).
pub fn parse_remote(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    let rest = if let Some(r) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).or_else(|| url.strip_prefix("ssh://")) {
        let r = r.rsplit_once('@').map_or(r, |(_, h)| h);
        r.split_once('/')?
    } else {
        let (user_host, path) = url.split_once(':')?;
        (user_host.rsplit_once('@').map_or(user_host, |(_, h)| h), path)
    };
    let host = rest.0.split(':').next()?.to_string();
    let slug = rest.1.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = slug.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    if owner.is_empty() || name.is_empty() || parts.next().is_some() || !host.contains("github") {
        return None;
    }
    Some((host, format!("{owner}/{name}")))
}

pub fn remotes(repo: &Path) -> Vec<Remote> {
    let Ok(text) = crate::git_sync(&repo.to_string_lossy(), &["remote".into(), "-v".into()]) else { return vec![] };
    let mut out: Vec<Remote> = Vec::new();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        let (Some(name), Some(url)) = (w.next(), w.next()) else { continue };
        if let Some((host, slug)) = parse_remote(url) {
            if !out.iter().any(|r| r.name == name) {
                out.push(Remote { name: name.into(), host, slug });
            }
        }
    }
    out
}

/// `gh repo set-default --view`: the repository gh was told to use here, or "" when none was set.
pub fn gh_default(repo: &Path) -> Option<String> {
    let mut cmd = gh_base(repo, &["repo", "set-default", "--view"]);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    crate::usage::output_within(cmd, Duration::from_secs(10)).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The GitHub repository gh works with here: its default when set, else the only GitHub remote, else `origin`.
pub fn github_remote(repo: &Path) -> Option<Remote> {
    let all = remotes(repo);
    if all.len() > 1 {
        let set = gh_default(repo)?;
        if let Some(r) = all.iter().find(|r| r.slug == set || set.ends_with(&format!("/{}", r.slug))) {
            return Some(r.clone());
        }
        return all.iter().find(|r| r.name == "origin").cloned();
    }
    all.into_iter().next()
}

/// gh as Pretorium always runs it: the login shell's PATH, never prompting, no colors or update notices.
fn gh_base(repo: &Path, args: &[&str]) -> std::process::Command {
    let mut cmd = std::process::Command::new("gh");
    cmd.args(args)
        .current_dir(repo)
        .env("PATH", crate::login_path())
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    cmd
}

fn gh_cmd(repo: &Path, host: &str, args: &[&str]) -> std::process::Command {
    let mut cmd = gh_base(repo, args);
    cmd.env("GH_HOST", host).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    cmd
}

/// Run gh in `repo` against its GitHub repository, with an argument list (no shell) and `input` on stdin: its stdout,
/// or gh's error. The app's `gh` command and the CLI's publish both go through here.
pub fn run_gh(repo: &Path, args: &[&str], input: Option<&str>) -> Res<String> {
    use std::io::Write;
    let remote = github_remote(repo).ok_or("This repository has no GitHub remote")?;
    let mut cmd = gh_cmd(repo, &remote.host, args);
    cmd.env("GH_REPO", format!("{}/{}", remote.host, remote.slug)).stdin(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't run gh: {e}"))?;
    let mut stdin = child.stdin.take();
    if let (Some(s), Some(text)) = (stdin.as_mut(), input) {
        s.write_all(text.as_bytes()).map_err(err)?;
    }
    drop(stdin);
    let out = child.wait_with_output().map_err(err)?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether a gh call only reads (`gh pr view …`): those leave the cache alone.
fn reads_only(args: &[String]) -> bool {
    matches!(args.get(1).map(String::as_str), Some("view" | "list" | "diff" | "checks" | "status"))
}

fn output(cmd: std::process::Command) -> Res<std::process::Output> {
    crate::usage::output_within(cmd, Duration::from_secs(30)).ok_or_else(|| "gh didn't answer in 30 s".to_string())
}

/// What a failed gh call means for the page.
fn classify(stderr: &str) -> (SyncState, String) {
    let s = stderr.to_lowercase();
    if s.contains("gh auth login") || s.contains("not logged in") || s.contains("401") || s.contains("bad credentials") {
        (SyncState::NoAuth, "gh isn't signed in".into())
    } else if s.contains("rate limit") {
        (SyncState::Limited, "GitHub's rate limit is used up".into())
    } else {
        (SyncState::Stale, stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("gh failed").trim().to_string())
    }
}

const QUERY: &str = r#"
query($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    nameWithOwner url viewerPermission
    defaultBranchRef { name }
    open: pullRequests(first: 50, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) { totalCount nodes { ...pr } }
    done: pullRequests(first: 20, states: [CLOSED, MERGED], orderBy: {field: UPDATED_AT, direction: DESC}) { totalCount nodes { ...pr } }
    openIssues: issues(first: 50, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) { totalCount nodes { ...issue } }
    doneIssues: issues(first: 20, states: CLOSED, orderBy: {field: UPDATED_AT, direction: DESC}) { totalCount nodes { ...issue } }
  }
}
fragment pr on PullRequest {
  number title state isDraft url createdAt updatedAt mergedAt
  author { login }
  headRefName baseRefName headRefOid mergeable reviewDecision additions deletions changedFiles
  labels(first: 10) { nodes { name color } }
  comments { totalCount }
  commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
}
fragment issue on Issue {
  number title state stateReason url createdAt updatedAt
  author { login }
  labels(first: 10) { nodes { name color } }
  assignees(first: 5) { nodes { login } }
  comments { totalCount }
}
"#;

fn fetch(repo: &Path, r: &Remote) -> Res<Value> {
    let (owner, name) = r.slug.split_once('/').ok_or("bad repository name")?;
    let q = format!("query={QUERY}");
    let (o, n) = (format!("owner={owner}"), format!("name={name}"));
    let out = output(gh_cmd(repo, &r.host, &["api", "graphql", "-f", &q, "-F", &o, "-F", &n]))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let mut v: Value = serde_json::from_slice(&out.stdout).map_err(err)?;
    Ok(v["data"]["repository"].take())
}

/// What the cursor request said: the rate limit it reported (also on a refusal), and whether anything changed.
struct Probe {
    remaining: Option<u64>,
    reset_ms: Option<i64>,
    /// Some(new etag) when something changed, None for a 304
    changed: Res<Option<String>>,
}

/// The cursor: has anything changed since `etag`?
fn probe(repo: &Path, r: &Remote, etag: &str) -> Probe {
    let path = format!("repos/{}/issues?state=all&sort=updated&direction=desc&per_page=1", r.slug);
    let header = format!("If-None-Match: {etag}");
    let mut args = vec!["api", "-i", &path];
    if !etag.is_empty() {
        args.extend(["-H", &header]);
    }
    let out = match output(gh_cmd(repo, &r.host, &args)) {
        Ok(o) => o,
        Err(e) => return Probe { remaining: None, reset_ms: None, changed: Err(e) },
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let head = text.split("\r\n\r\n").next().unwrap_or("");
    let status = head.lines().next().unwrap_or("");
    let header_of = |name: &str| head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
    // Read before judging the status: a 403 for the rate limit carries these too
    let remaining = header_of("x-ratelimit-remaining").and_then(|v| v.parse().ok());
    let reset_ms = header_of("x-ratelimit-reset").and_then(|v| v.parse::<i64>().ok()).map(|s| s * 1000);
    let changed = if status.contains(" 304") {
        Ok(None)
    } else if !out.status.success() {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    } else {
        Ok(Some(header_of("etag").unwrap_or_default()))
    };
    Probe { remaining, reset_ms, changed }
}

/// The one part of the GraphQL answer the backend reads itself (the page reads the rest, typed in gh.ts).
#[derive(Deserialize)]
struct OpenPulls {
    open: Nodes<Pull>,
}
#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}
#[derive(Deserialize)]
struct Pull {
    commits: Nodes<CommitNode>,
}
#[derive(Deserialize)]
struct CommitNode {
    commit: Commit,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Commit {
    status_check_rollup: Option<Rollup>,
}
#[derive(Deserialize)]
struct Rollup {
    state: String,
}

impl Pull {
    fn checks_running(&self) -> bool {
        self.commits.nodes.first().and_then(|c| c.commit.status_check_rollup.as_ref()).is_some_and(|r| matches!(r.state.as_str(), "PENDING" | "EXPECTED"))
    }
}

fn pending(data: &Value) -> bool {
    OpenPulls::deserialize(data).is_ok_and(|d| d.open.nodes.iter().any(Pull::checks_running))
}

fn installed() -> bool {
    let mut cmd = std::process::Command::new("gh");
    cmd.arg("--version").env("PATH", crate::login_path()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    crate::usage::output_within(cmd, Duration::from_secs(5)).is_some_and(|o| o.status.success())
}

impl Gh {
    fn view(e: &Entry) -> GhView {
        GhView { state: e.state, message: e.message.clone(), remote: e.remote.clone(), data: e.data.clone(), fetched_at: e.fetched_at, limited_until: e.limited_until }
    }

    /// The repo's GitHub side, refreshed if it's due (`force`: now).
    pub fn sync(&self, forum: &Shared, repo: &str, force: bool, background: bool) -> GhView {
        let mut e = self.repos.lock().unwrap().get(repo).cloned().unwrap_or_default();
        let every = if e.limited { LIMITED } else if background { BACKGROUND } else { FOCUSED };
        if !force && e.checked.is_some_and(|c| c.elapsed() < every) {
            return Self::view(&e);
        }
        e.checked = Some(Instant::now());
        let path = Path::new(repo);
        e.remote = github_remote(path);
        let Some(remote) = e.remote.clone() else {
            e.state = SyncState::None;
            e.message = "No GitHub remote".into();
            e.data = None;
            return self.keep(repo, e);
        };
        if e.data.is_none() {
            if let Ok(Some((slug, etag, data, at))) = forum.db(|c| load(c, repo)) {
                if slug == remote.slug {
                    (e.etag, e.data, e.fetched_at) = (etag, serde_json::from_str(&data).ok(), at);
                }
            }
        }
        let due = e.fetched.is_none() || e.data.as_ref().is_some_and(pending) && e.fetched.is_some_and(|f| f.elapsed() >= PENDING);
        let probed = probe(path, &remote, if due { "" } else { &e.etag });
        if probed.remaining.is_some() {
            e.limited = probed.remaining.is_some_and(|r| r < 100);
            e.limited_until = if e.limited { probed.reset_ms.unwrap_or(0) } else { 0 };
        }
        let result = probed.changed.and_then(|etag| {
            match etag {
                None => Ok(()),
                Some(etag) => {
                    let data = fetch(path, &remote)?;
                    e.etag = etag;
                    e.fetched_at = now_ms();
                    e.fetched = Some(Instant::now());
                    let text = data.to_string();
                    e.data = Some(data);
                    if let Err(x) = forum.db(|c| save(c, repo, &remote.slug, &e.etag, &text, e.fetched_at)) {
                        eprintln!("forum: {x}");
                    }
                    Ok(())
                }
            }
        });
        match result {
            Ok(()) => {
                e.state = if e.limited { SyncState::Limited } else { SyncState::Live };
                e.message.clear();
            }
            Err(x) if !installed() => {
                e.state = SyncState::NoGh;
                e.message = "gh isn't installed".into();
                eprintln!("forum: {x}");
            }
            Err(x) => {
                (e.state, e.message) = classify(&x);
                // Refused for the rate limit (also when the answer had no headers to say so): back off
                e.limited |= e.state == SyncState::Limited;
            }
        }
        self.keep(repo, e)
    }

    fn keep(&self, repo: &str, e: Entry) -> GhView {
        let v = Self::view(&e);
        self.repos.lock().unwrap().insert(repo.to_string(), e);
        v
    }
}

fn load(c: &rusqlite::Connection, repo: &str) -> Res<Option<(String, String, String, i64)>> {
    c.query_row("SELECT slug, etag, data, fetched_at FROM gh_cache WHERE repo = ?1", [repo], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()
        .map_err(err)
}

fn save(c: &rusqlite::Connection, repo: &str, slug: &str, etag: &str, data: &str, at: i64) -> Res<()> {
    c.execute(
        "INSERT INTO gh_cache (repo, slug, etag, data, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (repo) DO UPDATE SET slug = ?2, etag = ?3, data = ?4, fetched_at = ?5",
        params![repo, slug, etag, data, at],
    )
    .map(|_| ())
    .map_err(err)
}

/// The page's view of the repo's GitHub side; refreshes when due.
#[tauri::command]
pub async fn gh_forum(app: AppHandle, repo: String, force: bool, background: bool) -> Res<GhView> {
    use tauri::Manager;
    crate::blocking(move || Ok(app.state::<Gh>().sync(&app.state::<Shared>(), &repo, force, background))).await
}

/// Run gh in `repo` against its GitHub repository, with an argument list (no shell) and `input` on stdin, as `git`
/// does for git. Bodies go through stdin (`--body-file -`), so nothing typed is parsed by a shell or cut by argv.
#[tauri::command]
pub async fn gh(app: AppHandle, repo: String, args: Vec<String>, input: Option<String>) -> Res<String> {
    use tauri::{Emitter, Manager};
    crate::blocking(move || {
        let out = run_gh(Path::new(&repo), &args.iter().map(String::as_str).collect::<Vec<_>>(), input.as_deref())?;
        if !reads_only(&args) {
            // The next look refetches: whatever this changed shows at once
            if let Some(e) = app.state::<Gh>().repos.lock().unwrap().get_mut(&repo) {
                e.checked = None;
                e.fetched = None;
            }
            app.emit("tasks-changed", ()).ok();
        }
        Ok(out)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_why_gh_failed() {
        assert_eq!(classify("To get started with GitHub CLI, please run:  gh auth login").0, SyncState::NoAuth);
        assert_eq!(classify("HTTP 403: API rate limit exceeded for user").0, SyncState::Limited);
        assert_eq!(classify("error connecting to api.github.com\n").1, "error connecting to api.github.com");
    }

    #[test]
    fn sees_pending_checks() {
        let data = serde_json::json!({ "open": { "nodes": [{ "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "PENDING" } } }] } }] } });
        assert!(pending(&data));
        assert!(!pending(&serde_json::json!({ "open": { "nodes": [] } })));
        let none = serde_json::json!({ "open": { "nodes": [{ "commits": { "nodes": [{ "commit": { "statusCheckRollup": null } }] } }] } });
        assert!(!pending(&none));
    }

    #[test]
    fn only_writes_refetch() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(reads_only(&a(&["pr", "view", "3", "--json", "title"])));
        assert!(!reads_only(&a(&["pr", "merge", "3", "--squash"])));
        assert!(!reads_only(&a(&["api", "repos/o/r/pulls/3/reviews", "--input", "-"])));
    }

    #[test]
    fn reads_github_remotes() {
        let gh = |h: &str, s: &str| Some((h.to_string(), s.to_string()));
        assert_eq!(parse_remote("https://github.com/konieczka/pretorium.git"), gh("github.com", "konieczka/pretorium"));
        assert_eq!(parse_remote("git@github.com:konieczka/pretorium.git"), gh("github.com", "konieczka/pretorium"));
        assert_eq!(parse_remote("ssh://git@github.com/konieczka/pretorium"), gh("github.com", "konieczka/pretorium"));
        assert_eq!(parse_remote("https://user:tok@github.acme.com/team/app/"), gh("github.acme.com", "team/app"));
        assert_eq!(parse_remote("https://gitlab.com/a/b.git"), None);
        assert_eq!(parse_remote("/local/path/repo"), None);
    }
}
