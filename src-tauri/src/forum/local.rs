//! The local repository: issues and pull requests as files in the main checkout's `.pretorium` folder, shared by the
//! app and the `pretorium` command (which works with the app closed).
//!
//! ```text
//! .pretorium/meta.json            {"schema": 1}
//! .pretorium/numbers/N            claimed with create_new: one number per issue or PR, never reused
//! .pretorium/issues/N.md          front matter (one `key: <JSON>` per line) + body
//! .pretorium/issues/N.thread.jsonl  comments and their changes, append-only
//! .pretorium/pulls/N.md, N.thread.jsonl
//! ```
//! Item files are replaced whole (temp file + rename), and only if nobody changed them since they were read; threads
//! only grow, one JSON line per write. Nothing here is ever run: commands stay in the app's database.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};

use super::store::{Comment, Task};
use crate::{err, Res};

pub const DIR: &str = ".pretorium";
pub const SCHEMA: u64 = 1;

pub fn root(repo: &Path) -> PathBuf {
    repo.join(DIR)
}

/// The newest change under `.pretorium` (ms): the poll compares it to notice what the CLI or an agent wrote.
pub fn stamp(repo: &Path) -> i64 {
    let ms = |m: std::fs::Metadata| m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    [Kind::Issue, Kind::Pull]
        .iter()
        .flat_map(|k| {
            let dir = root(repo).join(k.dir());
            // The folder's own time covers deletions; each file's covers appends and rewrites
            let own = std::fs::metadata(&dir).map(ms).unwrap_or(0);
            let files = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(ms);
            std::iter::once(own).chain(files).collect::<Vec<_>>()
        })
        .max()
        .unwrap_or(0)
}

/// Create the folder (and keep it out of git) on first write.
fn ensure(repo: &Path) -> Res<PathBuf> {
    let dir = root(repo);
    if !dir.join("meta.json").is_file() {
        for d in ["issues", "pulls", "numbers"] {
            std::fs::create_dir_all(dir.join(d)).map_err(err)?;
        }
        std::fs::write(dir.join("meta.json"), format!("{:#}\n", json!({ "schema": SCHEMA }))).map_err(err)?;
        exclude(repo)?;
    }
    check_schema(&dir)?;
    Ok(dir)
}

fn check_schema(dir: &Path) -> Res<()> {
    let meta: Value = std::fs::read_to_string(dir.join("meta.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    match meta["schema"].as_u64() {
        Some(s) if s > SCHEMA => Err(format!(".pretorium is from a newer Pretorium (schema {s}): update the app")),
        _ => Ok(()),
    }
}

// ---- times: stored as ISO 8601 (UTC) so the files read well ----

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

pub fn iso(ms: i64) -> String {
    let (days, secs) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000) / 1000);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

pub fn ms(iso: &str) -> Option<i64> {
    let b = iso.trim().as_bytes();
    let n = |a: usize, z: usize| std::str::from_utf8(b.get(a..z)?).ok()?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    Some(((days_from_civil(y, mo, d) * 86400) + h * 3600 + mi * 60 + s) * 1000)
}

// ---- items ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Issue,
    Pull,
}

impl Kind {
    fn dir(self) -> &'static str {
        match self {
            Kind::Issue => "issues",
            Kind::Pull => "pulls",
        }
    }
}

/// An issue or pull request. JSON field names follow gh's, so `--json` output reads the same.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub number: i64,
    pub title: String,
    pub state: String, // open | closed | merged (pulls)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_reason: Option<String>, // completed | not planned (issues)
    pub labels: Vec<String>,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>, // issues: where it's worked on
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged_sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_ref_name: Option<String>, // pulls
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_ref_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_draft: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<i64>, // pulls: the issue it closes when merged
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<i64>, // published as this number: read-only here from then on
}

/// Front matter keys, in the order they're written.
const KEYS: &[&str] = &["title", "state", "reason", "labels", "head", "base", "draft", "issue", "branch", "worktree", "merged_sha", "created", "updated", "github"];

fn path(repo: &Path, kind: Kind, n: i64) -> PathBuf {
    root(repo).join(kind.dir()).join(format!("{n}.md"))
}
fn thread_path(repo: &Path, kind: Kind, n: i64) -> PathBuf {
    root(repo).join(kind.dir()).join(format!("{n}.thread.jsonl"))
}

pub fn format(it: &Item) -> String {
    let opt = |v: &Option<String>| v.as_ref().map_or(Value::Null, |s| json!(s));
    let mut out = String::from("---\n");
    for k in KEYS {
        let v = match *k {
            "title" => json!(it.title),
            "state" => json!(it.state),
            "reason" => opt(&it.state_reason),
            "labels" => json!(it.labels),
            "head" => opt(&it.head_ref_name),
            "base" => opt(&it.base_ref_name),
            "draft" => it.is_draft.map_or(Value::Null, Value::Bool),
            "issue" => it.issue.map_or(Value::Null, |n| json!(n)),
            "branch" => opt(&it.branch),
            "worktree" => opt(&it.worktree),
            "merged_sha" => opt(&it.merged_sha),
            "created" => json!(it.created_at),
            "updated" => json!(it.updated_at),
            "github" => it.github.map_or(Value::Null, |n| json!(n)),
            _ => Value::Null,
        };
        if !v.is_null() && !(k == &"labels" && it.labels.is_empty()) {
            out.push_str(&format!("{k}: {v}\n"));
        }
    }
    out.push_str("---\n");
    out.push_str(it.body.trim_end());
    out.push('\n');
    out
}

/// Front matter is `key: <JSON>` per line; a hand-edited value that isn't JSON counts as plain text.
pub fn parse(n: i64, text: &str) -> Res<Item> {
    let rest = text.strip_prefix("---\n").ok_or("no front matter")?;
    let (head, body) = rest.split_once("\n---\n").or_else(|| rest.strip_suffix("\n---").map(|h| (h, ""))).ok_or("front matter isn't closed")?;
    let mut it = Item { number: n, body: body.trim_end().to_string(), ..Default::default() };
    for line in head.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let v = v.trim();
        let val: Value = serde_json::from_str(v).unwrap_or_else(|_| json!(v));
        let s = || val.as_str().map(String::from).filter(|s| !s.is_empty());
        match k.trim() {
            "title" => it.title = s().unwrap_or_default(),
            "state" => it.state = s().unwrap_or_else(|| "open".into()),
            "reason" => it.state_reason = s(),
            "labels" => it.labels = val.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            "head" => it.head_ref_name = s(),
            "base" => it.base_ref_name = s(),
            "draft" => it.is_draft = val.as_bool(),
            "issue" => it.issue = val.as_i64(),
            "branch" => it.branch = s(),
            "worktree" => it.worktree = s(),
            "merged_sha" => it.merged_sha = s(),
            "created" => it.created_at = s().unwrap_or_default(),
            "updated" => it.updated_at = s().unwrap_or_default(),
            "github" => it.github = val.as_i64(),
            _ => {}
        }
    }
    if it.state.is_empty() {
        it.state = "open".into();
    }
    Ok(it)
}

pub fn get(repo: &Path, kind: Kind, n: i64) -> Res<Item> {
    let p = path(repo, kind, n);
    let text = std::fs::read_to_string(&p).map_err(|_| format!("There's no {} L-{n}", if kind == Kind::Issue { "issue" } else { "pull request" }))?;
    parse(n, &text).map_err(|e| format!("{}: {e}", p.display()))
}

/// Every issue or pull request, newest first. Unreadable files are skipped, not fatal: one bad hand edit mustn't hide
/// the rest.
pub fn list(repo: &Path, kind: Kind) -> Vec<Item> {
    let mut out: Vec<Item> = std::fs::read_dir(root(repo).join(kind.dir()))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let n: i64 = name.strip_suffix(".md")?.parse().ok()?;
            parse(n, &std::fs::read_to_string(e.path()).ok()?).ok()
        })
        .collect();
    out.sort_by(|a, b| b.number.cmp(&a.number));
    out
}

/// The next number, claimed so that the app and a CLI racing it can't both get it.
fn claim(repo: &Path) -> Res<i64> {
    let dir = ensure(repo)?;
    let top = |d: &str, suffix: &str| {
        std::fs::read_dir(dir.join(d)).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(suffix)?.parse::<i64>().ok()).max().unwrap_or(0)
    };
    let mut n = top("numbers", "").max(top("issues", ".md")).max(top("pulls", ".md")) + 1;
    loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join("numbers").join(n.to_string())) {
            Ok(_) => return Ok(n),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(err(e)),
        }
    }
}

fn write_new(repo: &Path, kind: Kind, it: &Item) -> Res<()> {
    let p = path(repo, kind, it.number);
    std::fs::create_dir_all(p.parent().ok_or("no folder")?).map_err(err)?;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&p).map_err(err)?;
    f.write_all(format(it).as_bytes()).map_err(err)
}

/// Change an item: read, apply `f`, and replace the file only if nobody changed it meanwhile (else try once more).
pub fn update(repo: &Path, kind: Kind, n: i64, now: i64, f: impl Fn(&mut Item) -> Res<()>) -> Res<Item> {
    update_inner(repo, kind, n, now, false, f)
}

fn update_inner(repo: &Path, kind: Kind, n: i64, now: i64, published_ok: bool, f: impl Fn(&mut Item) -> Res<()>) -> Res<Item> {
    ensure(repo)?;
    let p = path(repo, kind, n);
    for _ in 0..2 {
        let before = std::fs::metadata(&p).and_then(|m| m.modified()).map_err(|_| format!("There's no L-{n}"))?;
        let mut it = get(repo, kind, n)?;
        if let (Some(g), false) = (it.github, published_ok) {
            return Err(format!("L-{n} was published to GitHub as #{g}: change it there"));
        }
        f(&mut it)?;
        it.updated_at = iso(now);
        let tmp = p.with_extension(format!("md.{}.tmp", std::process::id()));
        std::fs::write(&tmp, format(&it)).map_err(err)?;
        if std::fs::metadata(&p).and_then(|m| m.modified()).ok() == Some(before) {
            std::fs::rename(&tmp, &p).map_err(err)?;
            return Ok(it);
        }
        let _ = std::fs::remove_file(&tmp);
    }
    Err(format!("L-{n} changed while it was being saved: try again"))
}

/// Set the GitHub number of a published item, the one change allowed after publishing.
pub fn mark_published(repo: &Path, kind: Kind, n: i64, github: i64, now: i64) -> Res<Item> {
    update(repo, kind, n, now, |it| {
        it.github = Some(github);
        Ok(())
    })
}

/// Move an item's files to the Trash. Its number stays taken.
pub fn delete(repo: &Path, kind: Kind, n: i64) -> Res<()> {
    get(repo, kind, n)?;
    trash::delete(path(repo, kind, n)).map_err(err)?;
    let t = thread_path(repo, kind, n);
    if t.exists() {
        trash::delete(t).map_err(err)?;
    }
    Ok(())
}

fn need_title(title: &str) -> Res<String> {
    match title.trim() {
        "" => Err("It needs a title".into()),
        t => Ok(t.to_string()),
    }
}

pub fn create_issue(repo: &Path, title: &str, body: &str, labels: &[String], now: i64) -> Res<Item> {
    let title = need_title(title)?;
    let n = claim(repo)?;
    let it = Item { number: n, title, state: "open".into(), labels: labels.to_vec(), body: body.trim_end().into(), created_at: iso(now), updated_at: iso(now), ..Default::default() };
    write_new(repo, Kind::Issue, &it)?;
    Ok(it)
}

pub struct NewPull<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub head: &'a str,
    pub base: &'a str,
    pub draft: bool,
    pub issue: Option<i64>,
}

pub fn create_pull(repo: &Path, p: &NewPull, now: i64) -> Res<Item> {
    let title = need_title(p.title)?;
    if p.head == p.base {
        return Err(format!("{} can't be merged into itself", p.head));
    }
    if let Some(open) = list(repo, Kind::Pull).into_iter().find(|x| x.state == "open" && x.head_ref_name.as_deref() == Some(p.head)) {
        return Err(format!("{} already has an open pull request: L-{}", p.head, open.number));
    }
    if let Some(i) = p.issue {
        get(repo, Kind::Issue, i)?;
    }
    let n = claim(repo)?;
    let it = Item {
        number: n,
        title,
        state: "open".into(),
        body: p.body.trim_end().into(),
        created_at: iso(now),
        updated_at: iso(now),
        head_ref_name: Some(p.head.into()),
        base_ref_name: Some(p.base.into()),
        is_draft: Some(p.draft),
        issue: p.issue,
        ..Default::default()
    };
    write_new(repo, Kind::Pull, &it)?;
    Ok(it)
}

/// The open pull request on `branch`, else its latest one.
pub fn pull_of_branch(repo: &Path, branch: &str) -> Option<Item> {
    let all: Vec<Item> = list(repo, Kind::Pull).into_iter().filter(|p| p.head_ref_name.as_deref() == Some(branch)).collect();
    all.iter().find(|p| p.state == "open").or(all.first()).cloned()
}

// ---- threads ----

static SEQ: AtomicI64 = AtomicI64::new(0);
/// Ids for thread entries: unique within a repo in practice (ms, plus a counter for those in the same ms), and safe as a
/// JS number.
pub fn new_id(now: i64) -> i64 {
    now * 1000 + SEQ.fetch_add(1, Ordering::Relaxed).rem_euclid(1000)
}

/// One line of a thread file. A comment comes once; resolve, unresolve, sent and delete refer to it by id.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Entry {
    pub t: String, // comment | review | resolve | unresolve | sent | delete
    #[serde(default, skip_serializing_if = "is_zero")]
    pub id: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<i64>,
    pub at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>, // reviews: approve | request-changes | comment
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_sha: Option<String>,
}
fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// A comment as the thread folds it: the entry, and what later lines did to it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: i64,
    pub kind: String, // comment | review
    pub author: String,
    pub body: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip_sha: Option<String>,
    pub resolved: bool,
    #[serde(skip)]
    pub resolved_at: Option<i64>,
    #[serde(skip)]
    pub sent_at: Option<i64>,
}

pub fn append(repo: &Path, kind: Kind, n: i64, e: &Entry) -> Res<()> {
    ensure(repo)?;
    if !path(repo, kind, n).is_file() {
        return Err(format!("There's no L-{n}"));
    }
    let line = serde_json::to_string(e).map_err(err)? + "\n";
    // One write with O_APPEND: lines from two writers don't interleave
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(thread_path(repo, kind, n)).map_err(err)?;
    f.write_all(line.as_bytes()).map_err(err)
}

pub fn thread(repo: &Path, kind: Kind, n: i64) -> Vec<Note> {
    let text = std::fs::read_to_string(thread_path(repo, kind, n)).unwrap_or_default();
    let mut notes: Vec<Note> = Vec::new();
    for e in text.lines().filter_map(|l| serde_json::from_str::<Entry>(l).ok()) {
        let at = ms(&e.at);
        match e.t.as_str() {
            "comment" | "review" => notes.push(Note {
                id: e.id,
                kind: e.t.clone(),
                author: e.author,
                body: e.body,
                created_at: e.at,
                verdict: e.verdict,
                path: e.path,
                line: e.line,
                line_text: e.line_text,
                tip_sha: e.tip_sha,
                resolved: false,
                resolved_at: None,
                sent_at: None,
            }),
            "resolve" | "unresolve" => {
                for x in notes.iter_mut().filter(|x| x.id == e.id || e.ids.contains(&x.id)) {
                    x.resolved = e.t == "resolve";
                    x.resolved_at = if x.resolved { at } else { None };
                }
            }
            "sent" => {
                for x in notes.iter_mut().filter(|x| e.ids.contains(&x.id)) {
                    x.sent_at = at;
                }
            }
            "delete" => notes.retain(|x| x.id != e.id),
            _ => {}
        }
    }
    notes
}

/// Who wrote it: the agent run a Pretorium terminal says (PRETORIUM_RUN), else the user.
pub fn author() -> String {
    std::env::var("PRETORIUM_RUN").ok().filter(|s| !s.is_empty()).or_else(|| std::env::var("USER").ok()).unwrap_or_else(|| "you".into())
}

pub fn comment(repo: &Path, kind: Kind, n: i64, body: &str, now: i64) -> Res<i64> {
    let body = body.trim();
    if body.is_empty() {
        return Err("A comment needs some text".into());
    }
    if let Some(g) = get(repo, kind, n)?.github {
        return Err(format!("L-{n} was published to GitHub as #{g}: comment there"));
    }
    let id = new_id(now);
    append(repo, kind, n, &Entry { t: "comment".into(), id, at: iso(now), author: author(), body: body.into(), ..Default::default() })?;
    Ok(id)
}

// ---- the Forum's tasks and review comments, kept here now (their old tables are read once, by `import`) ----

fn task_state(it: &Item) -> String {
    match (it.state.as_str(), it.state_reason.as_deref()) {
        ("open", _) => "open".into(),
        (_, Some("not planned")) => "dropped".into(),
        _ => "done".into(),
    }
}

pub fn task_of(repo: &Path, it: &Item) -> Task {
    Task {
        id: it.number,
        repo: repo.to_string_lossy().into_owned(),
        num: it.number,
        title: it.title.clone(),
        body: it.body.clone(),
        state: task_state(it),
        branch: it.branch.clone(),
        worktree: it.worktree.clone(),
        merged_sha: it.merged_sha.clone(),
        created_at: ms(&it.created_at).unwrap_or(0),
        updated_at: ms(&it.updated_at).unwrap_or(0),
    }
}

pub fn task_list(repo: &Path) -> Vec<Task> {
    list(repo, Kind::Issue).iter().map(|i| task_of(repo, i)).collect()
}

pub fn task_get(repo: &Path, n: i64) -> Res<Task> {
    get(repo, Kind::Issue, n).map(|i| task_of(repo, &i))
}

pub fn task_create(repo: &Path, title: &str, body: &str, now: i64) -> Res<Task> {
    create_issue(repo, title, body, &[], now).map(|i| task_of(repo, &i))
}

pub fn task_update(repo: &Path, n: i64, title: &str, body: &str, now: i64) -> Res<Task> {
    let title = need_title(title)?;
    update(repo, Kind::Issue, n, now, |it| {
        it.title = title.clone();
        it.body = body.trim_end().into();
        Ok(())
    })
    .map(|i| task_of(repo, &i))
}

/// open | done | dropped, as the Tasks tab says it: closed as completed or not planned.
pub fn task_set_state(repo: &Path, n: i64, state: &str, now: i64) -> Res<Task> {
    let (s, reason) = match state {
        "open" => ("open", None),
        "done" => ("closed", Some("completed")),
        "dropped" => ("closed", Some("not planned")),
        other => return Err(format!("Not a task state: {other}")),
    };
    update(repo, Kind::Issue, n, now, |it| {
        it.state = s.into();
        it.state_reason = reason.map(String::from);
        Ok(())
    })
    .map(|i| task_of(repo, &i))
}

/// Where an issue is worked on, once an agent starts on it. Allowed on published ones too: it's this machine's fact.
pub fn task_set_work(repo: &Path, n: i64, branch: &str, worktree: &str, now: i64) -> Res<Task> {
    update_inner(repo, Kind::Issue, n, now, true, |it| {
        it.branch = Some(branch.into());
        it.worktree = Some(worktree.into());
        Ok(())
    })
    .map(|i| task_of(repo, &i))
}

/// `branch`'s work went in: open issues worked on there are done and remember the commit, and its open pull request
/// is merged (closing the issue it names).
pub fn mark_merged(repo: &Path, branch: &str, sha: &str, now: i64) -> Res<()> {
    let mut issues: Vec<i64> = list(repo, Kind::Issue).into_iter().filter(|i| i.state == "open" && i.branch.as_deref() == Some(branch)).map(|i| i.number).collect();
    for p in list(repo, Kind::Pull).into_iter().filter(|p| p.state == "open" && p.head_ref_name.as_deref() == Some(branch) && p.github.is_none()) {
        update(repo, Kind::Pull, p.number, now, |it| {
            it.state = "merged".into();
            it.merged_sha = Some(sha.into());
            Ok(())
        })?;
        issues.extend(p.issue);
    }
    for n in issues {
        let open = get(repo, Kind::Issue, n).is_ok_and(|i| i.state == "open" && i.github.is_none());
        if open {
            update(repo, Kind::Issue, n, now, |it| {
                it.state = "closed".into();
                it.state_reason = Some("completed".into());
                it.merged_sha = Some(sha.into());
                Ok(())
            })?;
        }
    }
    Ok(())
}

/// The commit `branch`'s work was last merged as here, if it was: after a squash, git can only tell from that commit.
pub fn branch_was_merged(repo: &Path, branch: &str) -> Option<String> {
    let issues = list(repo, Kind::Issue).into_iter().filter(|i| i.branch.as_deref() == Some(branch)).filter_map(|i| i.merged_sha.map(|s| (i.updated_at, s)));
    let pulls = list(repo, Kind::Pull).into_iter().filter(|p| p.head_ref_name.as_deref() == Some(branch)).filter_map(|p| p.merged_sha.map(|s| (p.updated_at, s)));
    issues.chain(pulls).max().map(|(_, sha)| sha)
}

/// The branch and worktree are gone: issues keep their record, and their merged commit.
pub fn clear_work(repo: &Path, branch: &str, now: i64) -> Res<()> {
    for i in list(repo, Kind::Issue).into_iter().filter(|i| i.branch.as_deref() == Some(branch)) {
        update_inner(repo, Kind::Issue, i.number, now, true, |it| {
            it.branch = None;
            it.worktree = None;
            Ok(())
        })?;
    }
    Ok(())
}

/// The branch the repo merges into, as git knows it (for a pull request opened by a review comment).
pub fn default_base(repo: &Path) -> String {
    let dir = repo.to_string_lossy().to_string();
    crate::git_sync(&dir, &["symbolic-ref".into(), "--short".into(), "refs/remotes/origin/HEAD".into()])
        .ok()
        .and_then(|s| s.trim().split_once('/').map(|(_, b)| b.to_string()))
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| if super::gitops::branch_exists(&dir, "main") || !super::gitops::branch_exists(&dir, "master") { "main".into() } else { "master".into() })
}

/// The pull request a review of `branch` writes into, opened if it has none: commenting on a review makes it one.
fn pull_for_review(repo: &Path, branch: &str, now: i64) -> Res<Item> {
    if let Some(p) = pull_of_branch(repo, branch) {
        return Ok(p);
    }
    let issue = list(repo, Kind::Issue).into_iter().find(|i| i.branch.as_deref() == Some(branch));
    let title = issue.as_ref().map(|i| i.title.clone()).unwrap_or_else(|| branch.to_string());
    create_pull(repo, &NewPull { title: &title, body: "", head: branch, base: &default_base(repo), draft: false, issue: issue.map(|i| i.number) }, now)
}

fn comment_of(repo: &Path, branch: &str, n: &Note) -> Comment {
    Comment {
        id: n.id,
        repo: repo.to_string_lossy().into_owned(),
        branch: branch.to_string(),
        path: n.path.clone().unwrap_or_default(),
        line: n.line,
        line_text: n.line_text.clone(),
        tip_sha: n.tip_sha.clone().unwrap_or_default(),
        body: n.body.clone(),
        created_at: ms(&n.created_at).unwrap_or(0),
        sent_at: n.sent_at,
        resolved_at: n.resolved_at,
    }
}

/// A review's comments: the line and file comments in its pull request's thread, oldest first.
pub fn comment_list(repo: &Path, branch: &str) -> Vec<Comment> {
    let Some(p) = pull_of_branch(repo, branch) else { return vec![] };
    thread(repo, Kind::Pull, p.number).iter().filter(|n| n.path.is_some()).map(|n| comment_of(repo, branch, n)).collect()
}

pub struct NewComment<'a> {
    pub branch: &'a str,
    pub path: &'a str,
    pub line: Option<i64>,
    pub line_text: Option<&'a str>,
    pub tip_sha: &'a str,
    pub body: &'a str,
}

pub fn comment_add(repo: &Path, c: &NewComment, now: i64) -> Res<Comment> {
    let body = c.body.trim();
    if body.is_empty() {
        return Err("A comment needs some text".into());
    }
    let p = pull_for_review(repo, c.branch, now)?;
    let id = new_id(now);
    let e = Entry {
        t: "comment".into(),
        id,
        at: iso(now),
        author: author(),
        body: body.into(),
        path: Some(c.path.into()),
        line: c.line,
        line_text: c.line_text.map(String::from),
        tip_sha: Some(c.tip_sha.into()),
        ..Default::default()
    };
    append(repo, Kind::Pull, p.number, &e)?;
    let n = thread(repo, Kind::Pull, p.number).into_iter().find(|n| n.id == id).ok_or("the comment didn't save")?;
    Ok(comment_of(repo, c.branch, &n))
}

/// The thread holding comment `id`: which kind and number.
fn thread_of(repo: &Path, id: i64) -> Res<(Kind, i64)> {
    for kind in [Kind::Pull, Kind::Issue] {
        if let Some(p) = list(repo, kind).into_iter().find(|p| thread(repo, kind, p.number).iter().any(|n| n.id == id)) {
            return Ok((kind, p.number));
        }
    }
    Err(format!("No comment {id}"))
}

/// What can be marked on a comment, after it was written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Resolve,
    Unresolve,
    Sent,
    Delete,
}

impl Mark {
    /// Its `t` in the thread file
    fn word(self) -> &'static str {
        match self {
            Mark::Resolve => "resolve",
            Mark::Unresolve => "unresolve",
            Mark::Sent => "sent",
            Mark::Delete => "delete",
        }
    }
}

/// Mark comments, wherever they are.
pub fn comment_mark(repo: &Path, ids: &[i64], mark: Mark, now: i64) -> Res<()> {
    let mut by_thread: Vec<((Kind, i64), Vec<i64>)> = Vec::new();
    for &id in ids {
        let at = thread_of(repo, id)?;
        match by_thread.iter_mut().find(|(k, _)| *k == at) {
            Some((_, v)) => v.push(id),
            None => by_thread.push((at, vec![id])),
        }
    }
    for ((kind, n), ids) in by_thread {
        if mark == Mark::Delete {
            for id in ids {
                append(repo, kind, n, &Entry { t: mark.word().into(), id, at: iso(now), author: author(), ..Default::default() })?;
            }
        } else {
            append(repo, kind, n, &Entry { t: mark.word().into(), ids, at: iso(now), author: author(), ..Default::default() })?;
        }
    }
    Ok(())
}

/// Move a repo's tasks and review comments from the Forum's old tables into `.pretorium`, once: numbers stay, and each
/// branch with comments gets a pull request holding them.
pub fn import(conn: &rusqlite::Connection, repo: &Path, now: i64) -> Res<usize> {
    let dir = root(repo);
    let meta_path = dir.join("meta.json");
    let meta: Value = std::fs::read_to_string(&meta_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    if meta["imported"] == true || !repo.is_dir() {
        return Ok(0);
    }
    let key = repo.to_string_lossy().to_string();
    let mut moved = 0;
    let tasks = super::store::task_list(conn, &key)?;
    let comments: Vec<Comment> = {
        let mut q = conn.prepare("SELECT DISTINCT branch FROM comments WHERE repo = ?1").map_err(err)?;
        let branches: Vec<String> = q.query_map([&key], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        branches.iter().map(|b| super::store::comment_list(conn, &key, b)).collect::<Res<Vec<_>>>()?.into_iter().flatten().collect()
    };
    if !tasks.is_empty() || !comments.is_empty() {
        ensure(repo)?;
    }
    for t in &tasks {
        if path(repo, Kind::Issue, t.num).exists() {
            continue;
        }
        let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join("numbers").join(t.num.to_string()));
        let (state, reason) = match t.state.as_str() {
            "open" => ("open", None),
            "dropped" => ("closed", Some("not planned")),
            _ => ("closed", Some("completed")),
        };
        let it = Item {
            number: t.num,
            title: t.title.clone(),
            state: state.into(),
            state_reason: reason.map(String::from),
            body: t.body.clone(),
            created_at: iso(t.created_at),
            updated_at: iso(t.updated_at),
            branch: t.branch.clone(),
            worktree: t.worktree.clone(),
            merged_sha: t.merged_sha.clone(),
            ..Default::default()
        };
        write_new(repo, Kind::Issue, &it)?;
        moved += 1;
    }
    let mut branches: Vec<&str> = comments.iter().map(|c| c.branch.as_str()).collect();
    branches.dedup();
    for b in branches {
        let p = pull_for_review(repo, b, now)?;
        for c in comments.iter().filter(|c| c.branch == b) {
            let id = new_id(c.created_at);
            let base = Entry { at: iso(c.created_at), author: author(), ..Default::default() };
            append(repo, Kind::Pull, p.number, &Entry { t: "comment".into(), id, body: c.body.clone(), path: Some(c.path.clone()), line: c.line, line_text: c.line_text.clone(), tip_sha: Some(c.tip_sha.clone()), ..base.clone() })?;
            if let Some(at) = c.sent_at {
                append(repo, Kind::Pull, p.number, &Entry { t: "sent".into(), ids: vec![id], at: iso(at), ..base.clone() })?;
            }
            if let Some(at) = c.resolved_at {
                append(repo, Kind::Pull, p.number, &Entry { t: "resolve".into(), id, at: iso(at), ..base.clone() })?;
            }
            moved += 1;
        }
    }
    if dir.join("meta.json").is_file() {
        let mut meta = meta;
        meta["schema"] = json!(SCHEMA);
        meta["imported"] = json!(true);
        std::fs::write(&meta_path, format!("{meta:#}\n")).map_err(err)?;
    }
    Ok(moved)
}

// ---- doctor ----

/// Doctor's repository checks: `(id, ok, fixable, message)`. Nothing to check before the folder exists.
pub fn doctor(repo: &Path) -> Vec<(&'static str, bool, bool, String)> {
    let dir = root(repo);
    if !dir.is_dir() {
        return vec![];
    }
    let mut out = vec![];
    match std::fs::read_to_string(dir.join("meta.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(m) if m["schema"].as_u64().unwrap_or(0) > SCHEMA => {
            out.push(("repo.store", false, false, format!(".pretorium is from a newer Pretorium (schema {})", m["schema"])))
        }
        Some(_) => {
            let (issues, pulls) = (list(repo, Kind::Issue).len(), list(repo, Kind::Pull).len());
            out.push(("repo.store", true, false, format!(".pretorium: {issues} issue{}, {pulls} pull request{}", if issues == 1 { "" } else { "s" }, if pulls == 1 { "" } else { "s" })))
        }
        None => out.push(("repo.store", false, true, ".pretorium/meta.json is missing or unreadable".into())),
    }
    if excluded(repo) {
        out.push(("repo.exclude", true, false, ".pretorium is kept out of git".into()));
    } else {
        out.push(("repo.exclude", false, true, ".pretorium isn't in .git/info/exclude: git status shows it".into()));
    }
    out
}

pub fn fix(repo: &Path, id: &str) -> Res<String> {
    match id {
        "repo.exclude" => exclude(repo).map(|_| "added .pretorium/ to .git/info/exclude".into()),
        "repo.store" => {
            let dir = root(repo);
            for d in ["issues", "pulls", "numbers"] {
                std::fs::create_dir_all(dir.join(d)).map_err(err)?;
            }
            std::fs::write(dir.join("meta.json"), format!("{:#}\n", json!({ "schema": SCHEMA, "imported": true }))).map_err(err)?;
            Ok("rewrote .pretorium/meta.json".into())
        }
        _ => Err(format!("no fix for {id}")),
    }
}

fn exclude_file(repo: &Path) -> PathBuf {
    repo.join(".git/info/exclude")
}

pub fn excluded(repo: &Path) -> bool {
    std::fs::read_to_string(exclude_file(repo)).is_ok_and(|t| t.lines().any(|l| matches!(l.trim(), ".pretorium" | ".pretorium/" | "/.pretorium" | "/.pretorium/")))
}

/// Keep `.pretorium` out of git without touching the project's .gitignore.
pub fn exclude(repo: &Path) -> Res<()> {
    if excluded(repo) || !repo.join(".git").is_dir() {
        return Ok(());
    }
    let file = exclude_file(repo);
    std::fs::create_dir_all(file.parent().ok_or("no folder")?).map_err(err)?;
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let sep = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    std::fs::write(&file, format!("{text}{sep}# Pretorium's local issues and pull requests\n/.pretorium/\n")).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> PathBuf {
        let d = std::env::temp_dir().join(format!("pretorium-local-{}-{}", std::process::id(), new_id(super::super::now_ms())));
        std::fs::create_dir_all(d.join(".git/info")).unwrap();
        d
    }

    #[test]
    fn times_round_trip() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_795_946_009_000), "2026-11-29T09:53:29Z");
        assert_eq!(ms("2026-11-29T09:53:29Z"), Some(1_795_946_009_000));
        assert_eq!(ms("2024-02-29T23:59:59Z").map(iso).as_deref(), Some("2024-02-29T23:59:59Z"));
    }

    #[test]
    fn items_read_back_and_survive_hand_edits() {
        let it = Item { number: 3, title: "Sync line: \"overflows\"".into(), state: "open".into(), labels: vec!["ui".into()], body: "Body\n---\nmore".into(), created_at: iso(0), updated_at: iso(0), branch: Some("fix/x".into()), ..Default::default() };
        assert_eq!(parse(3, &format(&it)).unwrap(), it);
        let hand = "---\ntitle: Written by hand\nstate: open\nlabels: [\"a\"]\n---\nHi\n";
        let p = parse(9, hand).unwrap();
        assert_eq!((p.title.as_str(), p.labels.len(), p.body.as_str()), ("Written by hand", 1, "Hi"));
    }

    #[test]
    fn numbers_are_shared_and_never_reused() {
        let r = repo();
        let a = create_issue(&r, "One", "", &[], 1).unwrap();
        let b = create_pull(&r, &NewPull { title: "Two", body: "", head: "x", base: "main", draft: false, issue: Some(a.number) }, 2).unwrap();
        assert_eq!((a.number, b.number), (1, 2));
        std::fs::remove_file(path(&r, Kind::Issue, 1)).unwrap();
        assert_eq!(create_issue(&r, "Three", "", &[], 3).unwrap().number, 3, "a deleted issue's number stays taken");
        assert!(excluded(&r), "kept out of git on first write");
        assert!(create_pull(&r, &NewPull { title: "Again", body: "", head: "x", base: "main", draft: false, issue: None }, 4).is_err(), "one open PR per branch");
        std::fs::remove_dir_all(&r).unwrap();
    }

    #[test]
    fn tasks_and_review_comments_live_in_files() {
        let r = repo();
        let t = task_create(&r, "Fix it", "Now", 1).unwrap();
        assert_eq!((t.num, t.state.as_str()), (1, "open"));
        task_set_work(&r, 1, "agent/T-1-fix-it", "/wt", 2).unwrap();
        task_set_state(&r, 1, "dropped", 3).unwrap();
        assert_eq!(task_get(&r, 1).unwrap().state, "dropped");
        task_set_state(&r, 1, "open", 4).unwrap();

        // A review comment opens the branch's pull request, linked to its issue
        let c = comment_add(&r, &NewComment { branch: "agent/T-1-fix-it", path: "a.rs", line: Some(3), line_text: Some("x"), tip_sha: "abc", body: "Rename this" }, 5).unwrap();
        let pr = pull_of_branch(&r, "agent/T-1-fix-it").unwrap();
        assert_eq!((pr.title.as_str(), pr.issue), ("Fix it", Some(1)));
        let before = stamp(&r);
        std::thread::sleep(std::time::Duration::from_millis(5));
        comment_mark(&r, &[c.id], Mark::Sent, 6).unwrap();
        assert!(stamp(&r) > before, "an append moves the stamp");
        comment_mark(&r, &[c.id], Mark::Resolve, 7).unwrap();
        let l = comment_list(&r, "agent/T-1-fix-it");
        assert_eq!((l.len(), l[0].sent_at.is_some(), l[0].resolved_at.is_some()), (1, true, true));
        comment_mark(&r, &[c.id], Mark::Delete, 8).unwrap();
        assert!(comment_list(&r, "agent/T-1-fix-it").is_empty());

        // Merging the branch merges its PR and closes the issue
        mark_merged(&r, "agent/T-1-fix-it", "sha1", 9).unwrap();
        assert_eq!(get(&r, Kind::Pull, pr.number).unwrap().state, "merged");
        assert_eq!(task_get(&r, 1).unwrap().state, "done");
        assert!(branch_was_merged(&r, "agent/T-1-fix-it").is_some());
        clear_work(&r, "agent/T-1-fix-it", 10).unwrap();
        assert_eq!(task_get(&r, 1).unwrap().branch, None);
        std::fs::remove_dir_all(&r).unwrap();
    }

    #[test]
    fn published_items_are_read_only() {
        let r = repo();
        create_issue(&r, "Ship", "", &[], 1).unwrap();
        mark_published(&r, Kind::Issue, 1, 41, 2).unwrap();
        assert!(task_set_state(&r, 1, "done", 3).unwrap_err().contains("#41"));
        std::fs::remove_dir_all(&r).unwrap();
    }

    #[test]
    fn imports_the_old_tables_once() {
        let r = repo();
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        super::super::store::migrate(&mut conn).unwrap();
        let key = r.to_string_lossy().to_string();
        let t = super::super::store::task_create(&conn, &key, "Old task", "body", 1).unwrap();
        let d = super::super::store::task_create(&conn, &key, "Dropped", "", 2).unwrap();
        super::super::store::task_set_state(&conn, d.id, "dropped", 3).unwrap();
        super::super::store::comment_add(&conn, &super::super::store::NewComment { repo: &key, branch: "b", path: "f", line: None, line_text: None, tip_sha: "s", body: "Hmm" }, 4).unwrap();
        assert_eq!(import(&conn, &r, 5).unwrap(), 3);
        assert_eq!(import(&conn, &r, 6).unwrap(), 0, "once");
        assert_eq!(task_get(&r, t.num).unwrap().title, "Old task");
        assert_eq!(task_get(&r, d.num).unwrap().state, "dropped");
        assert_eq!(comment_list(&r, "b").len(), 1);
        assert_eq!(pull_of_branch(&r, "b").unwrap().number, 3, "after the tasks' numbers");
        std::fs::remove_dir_all(&r).unwrap();
    }
}
