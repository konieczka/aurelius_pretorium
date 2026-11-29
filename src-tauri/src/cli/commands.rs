//! The Forum's local side from the terminal: issues, pull requests, branches, runs and a status page. Everything goes
//! through `forum::local` (the same files the app reads) and git; the app's database is only read, for runs, checks
//! and the GitHub cache.
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;

use super::{color, confirm, paint, print_json, repo_of, Args, Fail, Out};
use crate::forum::local::{self, Item, Kind};
use crate::forum::{gitops, now_ms, store};

type R<T> = Result<T, Fail>;

pub fn run(cmd: &str, args: &Args) -> Out {
    let repo = repo_of(args)?;
    let sub = args.pos.first().map(String::as_str).unwrap_or("");
    match (cmd, sub) {
        ("status", _) => status(&repo, args),
        ("branch", "list" | "") => branch_list(&repo, args),
        ("run", "list" | "") => run_list(&repo, args),
        ("issue", s) => issue(&repo, s, args),
        ("pr", s) => pr(&repo, s, args),
        (c, s) => Err(Fail::Usage(format!("unknown command {c} {s}"))),
    }
}

// ---- helpers ----

/// `12`, `L-12` or `#12` → 12.
fn number(args: &Args, at: usize) -> R<i64> {
    let raw = args.pos.get(at).ok_or_else(|| Fail::Usage("which one? Give its number, like 12 or L-12".into()))?;
    raw.trim_start_matches("L-").trim_start_matches("l-").trim_start_matches('#').parse().map_err(|_| Fail::Usage(format!("{raw} isn't a number like 12 or L-12")))
}

fn not_found(e: String) -> Fail {
    if e.starts_with("There's no") {
        Fail::NotFound(e)
    } else {
        Fail::Error(e)
    }
}

/// `--body B`, else `--body-file F` (`-` for stdin), else `default`.
fn body(args: &Args, default: Option<&str>) -> R<Option<String>> {
    if let Some(b) = args.get("body") {
        return Ok(Some(b.to_string()));
    }
    match args.get("body-file") {
        Some("-") => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
            Ok(Some(s))
        }
        Some(f) => std::fs::read_to_string(f).map(Some).map_err(|e| Fail::Error(format!("Couldn't read {f}: {e}"))),
        None => Ok(default.map(String::from)),
    }
}

/// Print `v` as JSON, keeping only the `--json` fields when some were named.
fn emit(args: &Args, v: Value) {
    let fields = args.json().unwrap_or_default();
    let pick = |o: &Value| match o {
        Value::Object(m) if !fields.is_empty() => Value::Object(m.iter().filter(|(k, _)| fields.contains(k)).map(|(k, v)| (k.clone(), v.clone())).collect()),
        _ => o.clone(),
    };
    print_json(&match &v {
        Value::Array(a) => Value::Array(a.iter().map(pick).collect()),
        o => pick(o),
    });
}

fn git(repo: &Path, args: &[&str]) -> R<String> {
    crate::git_sync(&repo.to_string_lossy(), &args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map_err(Fail::Error)
}

/// The app's database, read-only: runs, checks, settings and the GitHub cache. None before the app has ever run.
fn app_db() -> Option<rusqlite::Connection> {
    let path = super::app_data().join("forum.sqlite");
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()
}

fn key(repo: &Path) -> String {
    repo.to_string_lossy().into_owned()
}

fn ago(iso: &str) -> String {
    let Some(t) = local::ms(iso) else { return String::new() };
    let s = (now_ms() - t).max(0) / 1000;
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        _ => format!("{} d ago", s / 86400),
    }
}

fn state_word(it: &Item) -> String {
    match (it.state.as_str(), it.state_reason.as_deref(), it.is_draft) {
        ("open", _, Some(true)) => "draft".into(),
        ("closed", Some("not planned"), _) => "not planned".into(),
        (s, _, _) => s.into(),
    }
}

fn list_line(c: bool, it: &Item) -> String {
    let state = state_word(it);
    let tone = match state.as_str() {
        "open" => "32",
        "merged" => "35",
        _ => "2",
    };
    let mut extra = vec![];
    if let (Some(h), Some(b)) = (&it.head_ref_name, &it.base_ref_name) {
        extra.push(format!("{h} → {b}"));
    }
    if let Some(b) = &it.branch {
        extra.push(b.clone());
    }
    if !it.labels.is_empty() {
        extra.push(it.labels.join(", "));
    }
    if let Some(g) = it.github {
        extra.push(format!("published as #{g}"));
    }
    format!(
        "{}  {}  {}{}",
        paint(c, "1", &format!("L-{:<4}", it.number)),
        paint(c, tone, &format!("{state:<11}")),
        it.title,
        if extra.is_empty() { String::new() } else { paint(c, "2", &format!("  {}", extra.join(" · "))) }
    )
}

fn show(args: &Args, repo: &Path, kind: Kind, it: &Item) {
    let notes = local::thread(repo, kind, it.number);
    if args.json().is_some() {
        let mut v = serde_json::to_value(it).unwrap_or_default();
        if args.has("comments") || args.json().is_some_and(|f| f.iter().any(|x| x == "comments")) {
            let notes: Vec<_> = notes.iter().filter(|n| !args.has("unresolved") || !n.resolved).collect();
            v["comments"] = serde_json::to_value(notes).unwrap_or_default();
        }
        emit(args, v);
        return;
    }
    let c = color(args);
    println!("{}  {}", paint(c, "1", &it.title), paint(c, "2", &format!("L-{}", it.number)));
    let mut meta = vec![state_word(it)];
    if let (Some(h), Some(b)) = (&it.head_ref_name, &it.base_ref_name) {
        meta.push(format!("{h} → {b}"));
    }
    if let Some(i) = it.issue {
        meta.push(format!("closes L-{i}"));
    }
    if let Some(b) = &it.branch {
        meta.push(format!("branch {b}"));
    }
    if !it.labels.is_empty() {
        meta.push(it.labels.join(", "));
    }
    meta.push(format!("opened {}", ago(&it.created_at)));
    if let Some(g) = it.github {
        meta.push(format!("published as #{g}"));
    }
    println!("{}\n", paint(c, "2", &meta.join(" · ")));
    println!("{}", if it.body.trim().is_empty() { "No description." } else { it.body.trim() });
    let open = notes.iter().filter(|n| !n.resolved).count();
    if args.has("comments") {
        for n in notes.iter().filter(|n| !args.has("unresolved") || !n.resolved) {
            let at = match (&n.path, n.line) {
                (Some(p), Some(l)) => format!(" on {p}:{l}"),
                (Some(p), None) if !p.is_empty() => format!(" on {p}"),
                _ => String::new(),
            };
            let verdict = match n.verdict.as_deref() {
                Some("approve") => " approved",
                Some("request-changes") => " requested changes",
                Some(_) => " reviewed",
                None => "",
            };
            let resolved = if n.resolved { paint(c, "2", " (resolved)") } else { String::new() };
            println!("\n{}{verdict}{at} · {}{resolved}  {}", paint(c, "1", &n.author), ago(&n.created_at), paint(c, "2", &format!("id {}", n.id)));
            if !n.body.is_empty() {
                println!("{}", n.body);
            }
        }
    } else if !notes.is_empty() {
        println!("\n{}", paint(c, "2", &format!("{} comment{} ({open} unresolved): --comments shows them", notes.len(), if notes.len() == 1 { "" } else { "s" })));
    }
}

/// gh, run against the repo's GitHub repository, with `input` on stdin; its stdout.
fn gh(repo: &Path, args: &[&str], input: &str) -> R<String> {
    use std::io::Write;
    let remote = super::doctor::github_remote(repo).ok_or("This repository has no GitHub remote")?;
    let mut child = std::process::Command::new("gh")
        .args(args)
        .current_dir(repo)
        .env("GH_REPO", format!("{}/{}", remote.host, remote.slug))
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| Fail::Error(format!("Couldn't run gh: {e}")))?;
    if let Some(mut s) = child.stdin.take() {
        s.write_all(input.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(Fail::Error(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The number at the end of the URL gh prints for what it created.
fn number_in_url(out: &str) -> Option<i64> {
    out.lines().rev().find_map(|l| l.trim().rsplit('/').next()?.parse().ok())
}

// ---- status, branches, runs ----

fn status(repo: &Path, args: &Args) -> Out {
    args.only(&[])?;
    let issues: Vec<Item> = local::list(repo, Kind::Issue).into_iter().filter(|i| i.state == "open").collect();
    let pulls: Vec<Item> = local::list(repo, Kind::Pull).into_iter().filter(|i| i.state == "open").collect();
    let db = app_db();
    let runs: Vec<store::Run> = db.as_ref().and_then(|c| store::run_list(c, &key(repo)).ok()).unwrap_or_default().into_iter().filter(|r| r.ended_at.is_none()).collect();
    let cache: Option<(String, Value, i64)> = db.as_ref().and_then(|c| {
        c.query_row("SELECT slug, data, fetched_at FROM gh_cache WHERE repo = ?1", [key(repo)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))
            .ok()
            .map(|(s, d, t)| (s, serde_json::from_str(&d).unwrap_or(Value::Null), t))
    });
    if args.json().is_some() {
        emit(args, json!({
            "repo": repo, "issues": issues, "pullRequests": pulls, "runs": runs,
            "github": cache.as_ref().map(|(s, d, t)| json!({ "repo": s, "fetchedAt": local::iso(*t), "pullRequests": d["open"]["nodes"], "issues": d["openIssues"]["nodes"] })),
        }));
        return Ok(());
    }
    let c = color(args);
    println!("{}", paint(c, "2", &super::skill::tilde(repo)));
    println!("\n{}", paint(c, "1", &format!("Local pull requests ({})", pulls.len())));
    pulls.iter().take(10).for_each(|p| println!("  {}", list_line(c, p)));
    println!("\n{}", paint(c, "1", &format!("Local issues ({})", issues.len())));
    issues.iter().take(10).for_each(|i| println!("  {}", list_line(c, i)));
    if issues.len() > 10 {
        println!("  {}", paint(c, "2", &format!("and {} more: pretorium issue list", issues.len() - 10)));
    }
    println!("\n{}", paint(c, "1", &format!("Agents at work ({})", runs.len())));
    for r in &runs {
        println!("  {:<10} {}  {}", r.agent, r.branch, paint(c, "2", &super::skill::tilde(Path::new(&r.worktree))));
    }
    if let Some((slug, d, at)) = cache {
        let prs = d["open"]["nodes"].as_array().map_or(0, |a| a.len());
        let iss = d["openIssues"]["nodes"].as_array().map_or(0, |a| a.len());
        println!("\n{}", paint(c, "1", &format!("GitHub · {slug}")));
        println!("  {prs} open pull request{}, {iss} open issue{} {}", if prs == 1 { "" } else { "s" }, if iss == 1 { "" } else { "s" }, paint(c, "2", &format!("(as of {}; gh pr list for now)", ago(&local::iso(at)))));
        for p in d["open"]["nodes"].as_array().into_iter().flatten().take(5) {
            println!("  {}  {}", paint(c, "1", &format!("#{:<5}", p["number"])), p["title"].as_str().unwrap_or(""));
        }
    }
    Ok(())
}

fn branch_list(repo: &Path, args: &Args) -> Out {
    args.only(&["merged"])?;
    let base = local::default_base(repo);
    let out = git(repo, &["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)%09%(objectname:short)%09%(committerdate:unix)%09%(subject)", "refs/heads"])?;
    let merged: Vec<String> = git(repo, &["branch", "--format=%(refname:short)", "--merged", &base]).unwrap_or_default().lines().map(String::from).collect();
    let mut wt = std::collections::HashMap::new();
    let mut path = String::new();
    for l in git(repo, &["worktree", "list", "--porcelain"]).unwrap_or_default().lines() {
        if let Some(p) = l.strip_prefix("worktree ") {
            path = p.to_string();
        } else if let Some(b) = l.strip_prefix("branch refs/heads/") {
            wt.insert(b.to_string(), path.clone());
        }
    }
    let runs = app_db().and_then(|c| store::run_list(&c, &key(repo)).ok()).unwrap_or_default();
    let mut rows = vec![];
    for l in out.lines() {
        let f: Vec<&str> = l.splitn(4, '\t').collect();
        let [name, tip, time, subject] = f[..] else { continue };
        let is_merged = merged.iter().any(|m| m == name);
        if name != base && args.has("merged") != is_merged {
            continue;
        }
        let (behind, ahead) = if name == base {
            (0, 0)
        } else {
            let lr = git(repo, &["rev-list", "--left-right", "--count", &format!("{base}...{name}")]).unwrap_or_default();
            let mut n = lr.split_whitespace().map(|x| x.parse::<i64>().unwrap_or(0));
            (n.next().unwrap_or(0), n.next().unwrap_or(0))
        };
        let pr = local::pull_of_branch(repo, name);
        let agent = runs.iter().find(|r| r.branch == name && r.ended_at.is_none()).map(|r| r.agent.clone());
        rows.push(json!({
            "name": name, "tip": tip, "updatedAt": local::iso(time.parse::<i64>().unwrap_or(0) * 1000), "subject": subject,
            "ahead": ahead, "behind": behind, "merged": is_merged,
            "pullRequest": pr.as_ref().map(|p| p.number), "worktree": wt.get(name), "agent": agent,
        }));
    }
    if args.json().is_some() {
        emit(args, Value::Array(rows));
        return Ok(());
    }
    let c = color(args);
    for r in rows {
        let name = r["name"].as_str().unwrap_or("");
        let pos = if name == base { "default".to_string() } else { format!("↑{} ↓{}", r["ahead"], r["behind"]) };
        let mut extra = vec![r["subject"].as_str().unwrap_or("").to_string()];
        if let Some(p) = r["pullRequest"].as_i64() {
            extra.push(format!("L-{p}"));
        }
        if let Some(w) = r["worktree"].as_str() {
            extra.push(format!("worktree {}", super::skill::tilde(Path::new(w))));
        }
        if let Some(a) = r["agent"].as_str() {
            extra.push(format!("{a} at work"));
        }
        println!("{}  {:<9}  {}", paint(c, "1", &format!("{name:<32}")), pos, paint(c, "2", &extra.join(" · ")));
    }
    Ok(())
}

fn run_list(repo: &Path, args: &Args) -> Out {
    args.only(&["all", "branch"])?;
    let Some(db) = app_db() else { return Err(Fail::Error("Pretorium hasn't recorded any runs on this Mac yet".into())) };
    let runs: Vec<store::Run> = store::run_list(&db, &key(repo))
        .map_err(Fail::Error)?
        .into_iter()
        .filter(|r| args.has("all") || r.ended_at.is_none())
        .filter(|r| args.get("branch").is_none_or(|b| r.branch == b))
        .collect();
    if args.json().is_some() {
        emit(args, serde_json::to_value(&runs).unwrap_or_default());
        return Ok(());
    }
    if runs.is_empty() {
        println!("{}", if args.has("all") { "No runs yet." } else { "No agents at work. --all shows past runs." });
    }
    let c = color(args);
    for r in runs {
        let since = ago(&local::iso(r.started_at));
        let state = match (&r.ended_at, &r.end_reason) {
            (None, _) => paint(c, "32", "working"),
            (Some(_), Some(why)) => paint(c, "2", why),
            _ => paint(c, "2", "ended"),
        };
        let task = r.task_id.map(|n| format!(" · L-{n}")).unwrap_or_default();
        println!("{:<10} {:<32} {state}  {}", r.agent, r.branch, paint(c, "2", &format!("since {since}{task} · {}", super::skill::tilde(Path::new(&r.worktree)))));
    }
    Ok(())
}

// ---- issues ----

fn filtered(repo: &Path, kind: Kind, args: &Args) -> R<Vec<Item>> {
    let state = args.get("state").unwrap_or("open");
    if !matches!(state, "open" | "closed" | "merged" | "all") {
        return Err(Fail::Usage(format!("--state takes open, closed{} or all", if kind == Kind::Pull { ", merged" } else { "" })));
    }
    let labels = args.all("label");
    let q = args.get("search").map(str::to_lowercase);
    let limit: usize = args.get("limit").map(|l| l.parse().map_err(|_| Fail::Usage("--limit takes a number".into()))).transpose()?.unwrap_or(100);
    Ok(local::list(repo, kind)
        .into_iter()
        .filter(|i| state == "all" || i.state == state)
        .filter(|i| labels.iter().all(|l| i.labels.iter().any(|x| x == l)))
        .filter(|i| q.as_ref().is_none_or(|q| i.title.to_lowercase().contains(q) || i.body.to_lowercase().contains(q)))
        .filter(|i| args.get("head").is_none_or(|h| i.head_ref_name.as_deref() == Some(h)))
        .filter(|i| args.get("base").is_none_or(|b| i.base_ref_name.as_deref() == Some(b)))
        .take(limit)
        .collect())
}

fn print_list(args: &Args, items: Vec<Item>, empty: &str) {
    if args.json().is_some() {
        emit(args, serde_json::to_value(&items).unwrap_or_default());
    } else if items.is_empty() {
        println!("{empty}");
    } else {
        let c = color(args);
        items.iter().for_each(|i| println!("{}", list_line(c, i)));
    }
}

fn created(args: &Args, it: &Item, what: &str) {
    if args.json().is_some() {
        emit(args, serde_json::to_value(it).unwrap_or_default());
    } else {
        println!("Created {what} L-{}: {}", it.number, it.title);
    }
}

fn issue(repo: &Path, sub: &str, args: &Args) -> Out {
    let now = now_ms();
    match sub {
        "list" | "" => {
            args.only(&["state", "label", "search", "limit"])?;
            print_list(args, filtered(repo, Kind::Issue, args)?, "No issues here. pretorium issue create --title … makes one.");
            Ok(())
        }
        "view" => {
            args.only(&["comments", "unresolved"])?;
            let it = local::get(repo, Kind::Issue, number(args, 1)?).map_err(not_found)?;
            show(args, repo, Kind::Issue, &it);
            Ok(())
        }
        "create" => {
            args.only(&["title", "body", "body-file", "label"])?;
            let title = args.get("title").ok_or_else(|| Fail::Usage("--title is needed".into()))?;
            let labels: Vec<String> = args.all("label").iter().map(|s| s.to_string()).collect();
            let it = local::create_issue(repo, title, &body(args, Some(""))?.unwrap_or_default(), &labels, now)?;
            created(args, &it, "issue");
            Ok(())
        }
        "edit" => {
            args.only(&["title", "body", "body-file", "add-label", "remove-label"])?;
            let n = number(args, 1)?;
            let (title, text) = (args.get("title").map(String::from), body(args, None)?);
            let (add, remove) = (args.all("add-label"), args.all("remove-label"));
            local::update(repo, Kind::Issue, n, now, |it| {
                if let Some(t) = &title {
                    it.title = t.trim().to_string();
                }
                if let Some(b) = &text {
                    it.body = b.trim_end().to_string();
                }
                it.labels.retain(|l| !remove.contains(&l.as_str()));
                for a in &add {
                    if !it.labels.iter().any(|l| l == a) {
                        it.labels.push(a.to_string());
                    }
                }
                Ok(())
            })
            .map_err(not_found)?;
            println!("Updated L-{n}.");
            Ok(())
        }
        "comment" => comment_cmd(repo, Kind::Issue, args),
        "close" => {
            args.only(&["reason", "comment"])?;
            let n = number(args, 1)?;
            let reason = match args.get("reason").unwrap_or("completed") {
                r @ ("completed" | "not planned") => r.to_string(),
                r => return Err(Fail::Usage(format!("--reason takes completed or \"not planned\", not {r}"))),
            };
            if let Some(c) = args.get("comment") {
                local::comment(repo, Kind::Issue, n, c, now).map_err(not_found)?;
            }
            local::update(repo, Kind::Issue, n, now, |it| {
                it.state = "closed".into();
                it.state_reason = Some(reason.clone());
                Ok(())
            })
            .map_err(not_found)?;
            println!("Closed L-{n} ({reason}).");
            Ok(())
        }
        "reopen" => {
            args.only(&[])?;
            let n = number(args, 1)?;
            local::update(repo, Kind::Issue, n, now, |it| {
                it.state = "open".into();
                it.state_reason = None;
                Ok(())
            })
            .map_err(not_found)?;
            println!("Reopened L-{n}.");
            Ok(())
        }
        "develop" => {
            args.only(&["name", "base", "worktree"])?;
            let n = number(args, 1)?;
            let it = local::get(repo, Kind::Issue, n).map_err(not_found)?;
            let dir = key(repo);
            let (default_branch, default_path) = gitops::names(&dir, n, &it.title);
            let branch = args.get("name").map(String::from).unwrap_or(default_branch);
            let base = args.get("base").map(String::from).unwrap_or_else(|| local::default_base(repo));
            let worktree = if args.has("worktree") {
                let path = if args.has("name") { gitops::worktree_of_branch(&dir, &branch) } else { default_path };
                gitops::ensure_worktree(&dir, &branch, &path, &base)?
            } else {
                if !gitops::branch_exists(&dir, &branch) {
                    git(repo, &["branch", &branch, &base])?;
                }
                String::new()
            };
            local::update(repo, Kind::Issue, n, now, |it| {
                it.branch = Some(branch.clone());
                it.worktree = Some(worktree.clone()).filter(|w| !w.is_empty());
                Ok(())
            })?;
            println!("L-{n} is worked on in {branch}{}.", if worktree.is_empty() { String::new() } else { format!(", checked out at {worktree}") });
            Ok(())
        }
        "delete" => {
            args.only(&[])?;
            let n = number(args, 1)?;
            let it = local::get(repo, Kind::Issue, n).map_err(not_found)?;
            if !confirm(args, &format!("Move L-{n} ({}) to the Trash?", it.title))? {
                println!("Nothing changed.");
                return Ok(());
            }
            local::delete(repo, Kind::Issue, n)?;
            println!("Moved L-{n} to the Trash. Its number stays taken.");
            Ok(())
        }
        "publish" => {
            args.only(&[])?;
            let n = number(args, 1)?;
            let it = local::get(repo, Kind::Issue, n).map_err(not_found)?;
            if let Some(g) = it.github {
                return Err(Fail::Error(format!("L-{n} is already on GitHub as #{g}")));
            }
            if !confirm(args, &format!("Create L-{n} ({}) as an issue on GitHub?", it.title))? {
                println!("Nothing changed.");
                return Ok(());
            }
            let mut cmd: Vec<String> = ["issue", "create", "--title", &it.title, "--body-file", "-"].iter().map(|s| s.to_string()).collect();
            for l in &it.labels {
                cmd.extend(["--label".to_string(), l.clone()]);
            }
            let out = gh(repo, &cmd.iter().map(String::as_str).collect::<Vec<_>>(), &it.body)?;
            let g = number_in_url(&out).ok_or_else(|| Fail::Error(format!("gh created it but didn't say its number: {}", out.trim())))?;
            local::mark_published(repo, Kind::Issue, n, g, now)?;
            println!("Published L-{n} as #{g}: {}", out.trim());
            Ok(())
        }
        other => Err(Fail::Usage(format!("unknown issue command {other}"))),
    }
}

fn comment_cmd(repo: &Path, kind: Kind, args: &Args) -> Out {
    args.only(&["body", "body-file", "path", "line"])?;
    let n = number(args, 1)?;
    let text = body(args, None)?.ok_or_else(|| Fail::Usage("--body or --body-file is needed".into()))?;
    let now = now_ms();
    let id = match (kind, args.get("path")) {
        (Kind::Pull, Some(path)) => {
            let it = local::get(repo, Kind::Pull, n).map_err(not_found)?;
            let head = it.head_ref_name.clone().unwrap_or_default();
            let line: Option<i64> = args.get("line").map(|l| l.parse().map_err(|_| Fail::Usage("--line takes a number".into()))).transpose()?;
            let tip = git(repo, &["rev-parse", &head])?.trim().to_string();
            // The line's text goes with it, so the comment finds its line again after the branch moves
            let line_text = line.and_then(|l| git(repo, &["show", &format!("{tip}:{path}")]).ok()?.lines().nth((l - 1).max(0) as usize).map(String::from));
            local::comment_add(repo, &local::NewComment { branch: &head, path, line, line_text: line_text.as_deref(), tip_sha: &tip, body: &text }, now)?.id
        }
        (_, Some(_)) => return Err(Fail::Usage("--path is for pull request comments".into())),
        _ => local::comment(repo, kind, n, &text, now).map_err(not_found)?,
    };
    println!("Commented on L-{n} (id {id}).");
    Ok(())
}

// ---- pull requests ----

fn current_branch() -> R<String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let b = git(&cwd, &["rev-parse", "--abbrev-ref", "HEAD"])?.trim().to_string();
    if b == "HEAD" {
        return Err(Fail::Error("You're not on a branch here: pass --head".into()));
    }
    Ok(b)
}

fn pull(repo: &Path, args: &Args) -> R<Item> {
    local::get(repo, Kind::Pull, number(args, 1)?).map_err(not_found)
}

fn set_state(repo: &Path, n: i64, state: &str) -> R<Item> {
    local::update(repo, Kind::Pull, n, now_ms(), |it| {
        if it.state == "merged" {
            return Err(format!("L-{n} is merged already"));
        }
        it.state = state.into();
        Ok(())
    })
    .map_err(not_found)
}

fn pr(repo: &Path, sub: &str, args: &Args) -> Out {
    let now = now_ms();
    match sub {
        "list" | "" => {
            args.only(&["state", "head", "base", "label", "search", "limit"])?;
            print_list(args, filtered(repo, Kind::Pull, args)?, "No pull requests here. pretorium pr create opens one for the current branch.");
            Ok(())
        }
        "view" => {
            args.only(&["comments", "unresolved"])?;
            let it = pull(repo, args)?;
            show(args, repo, Kind::Pull, &it);
            Ok(())
        }
        "create" => {
            args.only(&["head", "base", "title", "body", "body-file", "draft", "issue"])?;
            let head = match args.get("head") {
                Some(h) => h.to_string(),
                None => current_branch()?,
            };
            if !gitops::branch_exists(&key(repo), &head) {
                return Err(Fail::Error(format!("There's no branch {head}")));
            }
            let base = args.get("base").map(String::from).unwrap_or_else(|| local::default_base(repo));
            let issue = args.get("issue").map(|i| i.trim_start_matches("L-").parse::<i64>().map_err(|_| Fail::Usage(format!("--issue takes a number, not {i}")))).transpose()?;
            let title = match args.get("title") {
                Some(t) => t.to_string(),
                None => match issue {
                    Some(i) => local::get(repo, Kind::Issue, i).map_err(not_found)?.title,
                    None => git(repo, &["log", "-1", "--format=%s", &head])?.trim().to_string(),
                },
            };
            let it = local::create_pull(repo, &local::NewPull { title: &title, body: &body(args, Some(""))?.unwrap_or_default(), head: &head, base: &base, draft: args.has("draft"), issue }, now)?;
            created(args, &it, "pull request");
            Ok(())
        }
        "edit" => {
            args.only(&["title", "body", "body-file", "base"])?;
            let n = number(args, 1)?;
            let (title, text, base) = (args.get("title").map(String::from), body(args, None)?, args.get("base").map(String::from));
            local::update(repo, Kind::Pull, n, now, |it| {
                if let Some(t) = &title {
                    it.title = t.trim().into();
                }
                if let Some(b) = &text {
                    it.body = b.trim_end().into();
                }
                if let Some(b) = &base {
                    it.base_ref_name = Some(b.clone());
                }
                Ok(())
            })
            .map_err(not_found)?;
            println!("Updated L-{n}.");
            Ok(())
        }
        "diff" => {
            args.only(&["name-only", "stat"])?;
            let it = pull(repo, args)?;
            let range = format!("{}...{}", it.base_ref_name.unwrap_or_default(), it.head_ref_name.unwrap_or_default());
            let mut cmd = std::process::Command::new("git");
            cmd.arg("-C").arg(repo).args(["diff", if color(args) { "--color=always" } else { "--color=never" }]);
            if args.has("name-only") {
                cmd.arg("--name-only");
            }
            if args.has("stat") {
                cmd.arg("--stat");
            }
            cmd.arg(&range);
            if !cmd.status().map_err(|e| e.to_string())?.success() {
                return Err(Fail::Code(1));
            }
            Ok(())
        }
        "comment" => comment_cmd(repo, Kind::Pull, args),
        "review" => {
            args.only(&["approve", "request-changes", "comment", "body", "body-file"])?;
            let n = pull(repo, args)?.number;
            let verdict = match (args.has("approve"), args.has("request-changes"), args.has("comment")) {
                (true, false, false) => "approve",
                (false, true, false) => "request-changes",
                (false, false, true) => "comment",
                _ => return Err(Fail::Usage("pick one of --approve, --request-changes or --comment".into())),
            };
            let text = body(args, Some(""))?.unwrap_or_default();
            if verdict != "approve" && text.trim().is_empty() {
                return Err(Fail::Usage("say why: --body or --body-file".into()));
            }
            let id = local::new_id(now);
            local::append(repo, Kind::Pull, n, &local::Entry { t: "review".into(), id, at: local::iso(now), author: local::author(), body: text.trim().into(), verdict: Some(verdict.into()), ..Default::default() })?;
            println!("Reviewed L-{n}: {verdict}.");
            Ok(())
        }
        "resolve" => {
            args.only(&["unresolve"])?;
            let n = pull(repo, args)?.number;
            let ids: Vec<i64> = args.pos[2..].iter().map(|s| s.parse().map_err(|_| Fail::Usage(format!("{s} isn't a comment id")))).collect::<R<_>>()?;
            if ids.is_empty() {
                return Err(Fail::Usage("which comments? pretorium pr view N --comments shows their ids".into()));
            }
            let known: Vec<i64> = local::thread(repo, Kind::Pull, n).iter().map(|x| x.id).collect();
            if let Some(bad) = ids.iter().find(|i| !known.contains(i)) {
                return Err(Fail::NotFound(format!("L-{n} has no comment {bad}")));
            }
            local::comment_mark(repo, &ids, if args.has("unresolve") { "unresolve" } else { "resolve" }, now)?;
            println!("{} {} comment{} on L-{n}.", if args.has("unresolve") { "Reopened" } else { "Resolved" }, ids.len(), if ids.len() == 1 { "" } else { "s" });
            Ok(())
        }
        "checks" => {
            args.only(&["watch"])?;
            let it = pull(repo, args)?;
            let head = it.head_ref_name.clone().unwrap_or_default();
            loop {
                let tip = git(repo, &["rev-parse", &head])?.trim().to_string();
                let checks: Vec<store::Check> = app_db().and_then(|c| store::check_list(&c, &key(repo), &head).ok()).unwrap_or_default();
                // The latest of each check
                let mut latest: Vec<store::Check> = vec![];
                for c in checks.into_iter().rev() {
                    if !latest.iter().any(|l| l.name == c.name) {
                        latest.push(c);
                    }
                }
                let running = latest.iter().any(|c| c.status == "running");
                if args.json().is_some() {
                    emit(args, serde_json::to_value(&latest).unwrap_or_default());
                } else if latest.is_empty() {
                    println!("No checks have run on {head}. Pretorium runs them from the pull request's page.");
                } else {
                    let c = color(args);
                    for k in &latest {
                        let tone = match k.status.as_str() {
                            "passed" => "32",
                            "failed" => "31",
                            "running" => "33",
                            _ => "2",
                        };
                        let stale = if k.tip_sha != tip { paint(c, "2", " (on an older commit)") } else { String::new() };
                        println!("{}  {}{stale}", paint(c, tone, &format!("{:<11}", k.status)), k.name);
                    }
                }
                if !(args.has("watch") && running) {
                    let failed = latest.iter().any(|c| c.status == "failed" && c.tip_sha == tip);
                    return if failed { Err(Fail::Code(1)) } else { Ok(()) };
                }
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        }
        "ready" => {
            args.only(&["undo"])?;
            let n = pull(repo, args)?.number;
            let undo = args.has("undo");
            local::update(repo, Kind::Pull, n, now, |it| {
                it.is_draft = Some(undo);
                Ok(())
            })?;
            println!("L-{n} is {}.", if undo { "a draft again" } else { "ready for review" });
            Ok(())
        }
        "checkout" => {
            args.only(&[])?;
            let head = pull(repo, args)?.head_ref_name.unwrap_or_default();
            match gitops::worktree_of(&key(repo), &head)? {
                Some(w) => println!("{head} is checked out at {w}"),
                None => {
                    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
                    git(&cwd, &["switch", &head])?;
                    println!("Switched to {head}.");
                }
            }
            Ok(())
        }
        "merge" => {
            args.only(&["merge", "squash", "rebase", "delete-branch"])?;
            let it = pull(repo, args)?;
            if it.state != "open" {
                return Err(Fail::Error(format!("L-{} is {}", it.number, it.state)));
            }
            if let Some(g) = it.github {
                return Err(Fail::Error(format!("L-{} is on GitHub now: gh pr merge {g}", it.number)));
            }
            let (head, base) = (it.head_ref_name.clone().unwrap_or_default(), it.base_ref_name.clone().unwrap_or_default());
            let db = app_db();
            if db.as_ref().and_then(|c| store::run_open_on_branch(c, &key(repo), &head).ok()).flatten().is_some() {
                return Err(Fail::Error(format!("An agent is still working on {head}: stop it or merge from the app")));
            }
            let strategy = db.as_ref().and_then(|c| store::settings_get(c, &key(repo)).ok()).map(|s| s.merge_strategy).unwrap_or_else(|| "merge".into());
            let squash = match (args.has("merge"), args.has("squash"), args.has("rebase")) {
                (_, _, true) => return Err(Fail::Usage("local merges are --merge or --squash".into())),
                (true, false, _) => false,
                (false, true, _) => true,
                (false, false, _) => strategy == "squash",
                _ => return Err(Fail::Usage("pick --merge or --squash".into())),
            };
            if !confirm(args, &format!("{} L-{} ({head}) into {base}{}?", if squash { "Squash and merge" } else { "Merge" }, it.number, if args.has("delete-branch") { ", then delete the branch" } else { "" }))? {
                println!("Nothing changed.");
                return Ok(());
            }
            let tip = git(repo, &["rev-parse", &head])?.trim().to_string();
            let message = format!("L-{}: {}", it.number, it.title);
            let sha = gitops::merge(&gitops::Merge { repo: &key(repo), target: &base, branch: &head, expected_tip: &tip, squash, message: &message })?;
            local::mark_merged(repo, &head, &sha, now)?;
            println!("Merged L-{} into {base} ({}).", it.number, &sha[..sha.len().min(8)]);
            if args.has("delete-branch") {
                gitops::cleanup(&key(repo), &base, &head, true)?;
                println!("Deleted {head} and its worktree.");
            }
            Ok(())
        }
        "close" => {
            args.only(&["comment", "delete-branch"])?;
            let it = pull(repo, args)?;
            if let Some(c) = args.get("comment") {
                local::comment(repo, Kind::Pull, it.number, c, now)?;
            }
            set_state(repo, it.number, "closed")?;
            println!("Closed L-{}.", it.number);
            if args.has("delete-branch") {
                let head = it.head_ref_name.unwrap_or_default();
                if confirm(args, &format!("Delete {head} and its worktree? Its work isn't merged."))? {
                    if let Some(w) = gitops::worktree_of(&key(repo), &head)? {
                        git(repo, &["worktree", "remove", &w])?;
                    }
                    git(repo, &["branch", "-D", &head])?;
                    println!("Deleted {head}.");
                }
            }
            Ok(())
        }
        "reopen" => {
            args.only(&[])?;
            let n = pull(repo, args)?.number;
            set_state(repo, n, "open")?;
            println!("Reopened L-{n}.");
            Ok(())
        }
        "publish" => {
            args.only(&["draft"])?;
            let it = pull(repo, args)?;
            if let Some(g) = it.github {
                return Err(Fail::Error(format!("L-{} is already on GitHub as #{g}", it.number)));
            }
            let (head, base) = (it.head_ref_name.clone().unwrap_or_default(), it.base_ref_name.clone().unwrap_or_default());
            let remote = super::doctor::github_remote(repo).ok_or("This repository has no GitHub remote")?;
            if !confirm(args, &format!("Push {head} to {} and open L-{} on GitHub?", remote.name, it.number))? {
                println!("Nothing changed.");
                return Ok(());
            }
            git(repo, &["push", "-u", &remote.name, &format!("{head}:{head}")])?;
            let mut cmd = vec!["pr", "create", "--head", &head, "--base", &base, "--title", &it.title, "--body-file", "-"];
            if args.has("draft") || it.is_draft == Some(true) {
                cmd.push("--draft");
            }
            let out = gh(repo, &cmd, &it.body)?;
            let g = number_in_url(&out).ok_or_else(|| Fail::Error(format!("gh opened it but didn't say its number: {}", out.trim())))?;
            local::mark_published(repo, Kind::Pull, it.number, g, now)?;
            println!("Published L-{} as #{g}: {}", it.number, out.trim());
            Ok(())
        }
        other => Err(Fail::Usage(format!("unknown pr command {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_number_gh_prints() {
        assert_eq!(number_in_url("https://github.com/o/r/issues/41\n"), Some(41));
        assert_eq!(number_in_url("Creating pull request\nhttps://github.com/o/r/pull/7"), Some(7));
        assert_eq!(number_in_url("nothing"), None);
    }
}
