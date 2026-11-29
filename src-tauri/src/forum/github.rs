//! The Forum's GitHub side, read and written through gh: Pretorium keeps no token of its own. A repository is
//! checked with one conditional request (the most recently updated issue or PR, with its ETag: a 304 costs no rate
//! limit), and refetched with one GraphQL query only when that moved. The last answer is kept in the Forum's
//! database, so the page opens at once and still reads while offline.
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

use super::{now_ms, Shared};
use crate::cli::doctor::{github_remote, Remote};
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

#[derive(Clone, Default)]
struct Entry {
    remote: Option<Remote>,
    etag: String,
    data: Option<Value>,
    fetched_at: i64, // ms
    checked: Option<Instant>,
    fetched: Option<Instant>,
    state: &'static str,
    message: String,
    limited: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GhView {
    /// live, stale (offline: the last answer), noauth, nogh, none (no GitHub remote), limited (rate limit low)
    state: &'static str,
    message: String,
    remote: Option<Remote>,
    data: Option<Value>,
    fetched_at: i64,
}

fn gh_cmd(repo: &Path, host: &str, args: &[&str]) -> std::process::Command {
    let mut cmd = std::process::Command::new("gh");
    cmd.args(args)
        .current_dir(repo)
        .env("PATH", crate::login_path())
        .env("GH_HOST", host)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    cmd
}

fn output(cmd: std::process::Command) -> Res<std::process::Output> {
    crate::usage::output_within(cmd, Duration::from_secs(30)).ok_or_else(|| "gh didn't answer in 30 s".to_string())
}

/// What a failed gh call means for the page.
fn classify(stderr: &str) -> (&'static str, String) {
    let s = stderr.to_lowercase();
    if s.contains("gh auth login") || s.contains("not logged in") || s.contains("401") || s.contains("bad credentials") {
        ("noauth", "gh isn't signed in".into())
    } else if s.contains("rate limit") {
        ("limited", "GitHub's rate limit is used up".into())
    } else {
        ("stale", stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("gh failed").trim().to_string())
    }
}

const QUERY: &str = r#"
query($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    nameWithOwner url viewerPermission
    defaultBranchRef { name }
    open: pullRequests(first: 50, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { ...pr } }
    done: pullRequests(first: 20, states: [CLOSED, MERGED], orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { ...pr } }
    openIssues: issues(first: 50, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { ...issue } }
    doneIssues: issues(first: 20, states: CLOSED, orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { ...issue } }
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

/// The cursor: has anything changed since `etag`? Some(new etag) when it has, None for a 304.
fn probe(repo: &Path, r: &Remote, etag: &str) -> Res<(Option<String>, Option<u64>)> {
    let path = format!("repos/{}/issues?state=all&sort=updated&direction=desc&per_page=1", r.slug);
    let header = format!("If-None-Match: {etag}");
    let mut args = vec!["api", "-i", &path];
    if !etag.is_empty() {
        args.extend(["-H", &header]);
    }
    let out = output(gh_cmd(repo, &r.host, &args))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let head = text.split("\r\n\r\n").next().unwrap_or("");
    let status = head.lines().next().unwrap_or("");
    let header_of = |name: &str| head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
    let remaining = header_of("x-ratelimit-remaining").and_then(|v| v.parse().ok());
    if status.contains(" 304") {
        return Ok((None, remaining));
    }
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok((Some(header_of("etag").unwrap_or_default()), remaining))
}

fn pending(data: &Value) -> bool {
    data["open"]["nodes"].as_array().is_some_and(|prs| {
        prs.iter().any(|p| matches!(p["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"].as_str(), Some("PENDING" | "EXPECTED")))
    })
}

fn installed() -> bool {
    let mut cmd = std::process::Command::new("gh");
    cmd.arg("--version").env("PATH", crate::login_path()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    crate::usage::output_within(cmd, Duration::from_secs(5)).is_some_and(|o| o.status.success())
}

impl Gh {
    fn view(e: &Entry) -> GhView {
        GhView { state: e.state, message: e.message.clone(), remote: e.remote.clone(), data: e.data.clone(), fetched_at: e.fetched_at }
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
            e.state = "none";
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
        let result = probed.and_then(|(etag, remaining)| {
            e.limited = remaining.is_some_and(|r| r < 100);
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
                e.state = if e.limited { "limited" } else { "live" };
                e.message.clear();
            }
            Err(x) if !installed() => {
                e.state = "nogh";
                e.message = "gh isn't installed".into();
                eprintln!("forum: {x}");
            }
            Err(x) => (e.state, e.message) = classify(&x),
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
    use std::io::Write;
    use tauri::{Emitter, Manager};
    let out = crate::blocking(move || {
        let remote = github_remote(Path::new(&repo)).ok_or("This repository has no GitHub remote")?;
        let mut cmd = gh_cmd(Path::new(&repo), &remote.host, &args.iter().map(String::as_str).collect::<Vec<_>>());
        cmd.env("GH_REPO", format!("{}/{}", remote.host, remote.slug)).stdin(std::process::Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Couldn't run gh: {e}"))?;
        let mut stdin = child.stdin.take();
        if let (Some(s), Some(text)) = (stdin.as_mut(), input) {
            s.write_all(text.as_bytes()).map_err(err)?;
        }
        drop(stdin);
        let out = child.wait_with_output().map_err(err)?;
        if !out.status.success() {
            let e = String::from_utf8_lossy(&out.stderr);
            return Err(e.trim().to_string());
        }
        // The next look refetches: whatever this changed shows at once
        if let Some(e) = app.state::<Gh>().repos.lock().unwrap().get_mut(&repo) {
            e.checked = None;
            e.fetched = None;
        }
        app.emit("tasks-changed", ()).ok();
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    })
    .await?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_why_gh_failed() {
        assert_eq!(classify("To get started with GitHub CLI, please run:  gh auth login").0, "noauth");
        assert_eq!(classify("HTTP 403: API rate limit exceeded for user").0, "limited");
        assert_eq!(classify("error connecting to api.github.com\n").1, "error connecting to api.github.com");
    }

    #[test]
    fn sees_pending_checks() {
        let data = serde_json::json!({ "open": { "nodes": [{ "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "PENDING" } } }] } }] } });
        assert!(pending(&data));
        assert!(!pending(&serde_json::json!({ "open": { "nodes": [] } })));
    }
}
