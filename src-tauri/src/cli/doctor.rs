//! `pretorium doctor`: what Pretorium needs to work with agents, checked in plain words, with fixes for what's safe
//! to fix. The app's Settings › Agents card runs the same checks.
use serde::Serialize;
use std::path::Path;

use super::{install, skill};
use crate::forum::github::{gh_default, github_remote, remotes};
use crate::Res;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Info,
    Warn,
    Fail,
}

#[derive(Serialize, Clone, Debug)]
pub struct Check {
    pub id: &'static str,
    pub group: &'static str,
    pub status: Status,
    pub message: String,
    /// What to run or do about it, in words
    #[serde(rename = "fix")]
    pub hint: Option<String>,
    pub fixable: bool,
}

fn check(id: &'static str, group: &'static str, status: Status, message: impl Into<String>) -> Check {
    Check { id, group, status, message: message.into(), hint: None, fixable: false }
}

impl Check {
    fn hint(mut self, h: impl Into<String>) -> Check {
        self.hint = Some(h.into());
        self
    }
    fn fixable(mut self) -> Check {
        self.fixable = true;
        self
    }
}

pub const GROUPS: [(&str, &str); 4] = [("cli", "CLI"), ("skill", "Skill"), ("tools", "Tools"), ("repo", "Repository")];

/// Every check, or those of one group (`cli`, `skill`, `tools`, `repo`). Repository checks need `repo`.
pub fn run(repo: Option<&Path>, only: Option<&str>) -> Vec<Check> {
    let want = |g: &str| only.is_none_or(|o| o == g);
    let mut out = Vec::new();
    if want("cli") {
        out.extend(cli());
    }
    if want("skill") {
        out.extend(skills(repo));
    }
    if want("tools") {
        out.extend(tools(repo));
    }
    if let (true, Some(repo)) = (want("repo"), repo) {
        out.extend(repository(repo));
    }
    out
}

fn cli() -> Vec<Check> {
    let g = "CLI";
    let home = install::home();
    let Some(exe) = install::exe() else { return vec![check("cli.link", g, Status::Fail, "Can't tell where this program is")] };
    if !install::bundled(&exe) {
        return vec![check("cli.link", g, Status::Info, format!("Development build ({}): only Pretorium terminals get it", skill::tilde(&exe)))];
    }
    let link = install::link_path(&home);
    let app = exe.ancestors().find(|a| a.extension().is_some_and(|e| e == "app")).unwrap_or(&exe).to_path_buf();
    let mut out = vec![match install::link_state(&link, &exe) {
        install::Link::Ours => check("cli.link", g, Status::Ok, format!("{} → {}", skill::tilde(&link), skill::tilde(&app))),
        install::Link::Missing => check("cli.link", g, Status::Fail, format!("{} is missing", skill::tilde(&link))).fixable(),
        install::Link::Broken => check("cli.link", g, Status::Fail, format!("{} points at nothing", skill::tilde(&link))).fixable(),
        install::Link::Other(t) => check("cli.link", g, Status::Fail, format!("{} points at another copy of the app ({})", skill::tilde(&link), skill::tilde(&t))).fixable(),
        install::Link::Foreign(t) => check("cli.link", g, Status::Fail, format!("{} isn't Pretorium's ({})", skill::tilde(&link), skill::tilde(&t)))
            .hint("remove it, then run pretorium doctor --fix"),
    }];
    let shell = std::env::var("SHELL").unwrap_or_default();
    let shell = shell.rsplit('/').next().unwrap_or("your shell");
    match install::shell_path() {
        None => out.push(check("cli.path", g, Status::Warn, "Couldn't read your login shell's PATH")),
        Some(path) => {
            let bin = home.join(".local/bin");
            if !path.split(':').any(|d| Path::new(d) == bin) {
                out.push(check("cli.path", g, Status::Warn, format!("~/.local/bin isn't on PATH in {shell}")).hint("pretorium init --path").fixable());
            } else {
                out.push(check("cli.path", g, Status::Ok, format!("~/.local/bin is on PATH in {shell}")));
                let v = env!("CARGO_PKG_VERSION");
                match install::first_on_path(&path).and_then(|p| std::fs::canonicalize(p).ok()) {
                    Some(p) if p == exe => out.push(check("cli.version", g, Status::Ok, format!("pretorium {v} on PATH is this app's"))),
                    Some(p) => out.push(
                        check("cli.version", g, Status::Fail, format!("{shell} runs another pretorium first: {}", skill::tilde(&p)))
                            .hint("remove it or move ~/.local/bin ahead of it on PATH"),
                    ),
                    None => out.push(check("cli.version", g, Status::Warn, format!("{shell} doesn't find pretorium"))),
                }
            }
        }
    }
    out
}

fn skills(repo: Option<&Path>) -> Vec<Check> {
    let g = "Skill";
    let mut out: Vec<Check> = skill::places(&install::home())
        .into_iter()
        .map(|p| {
            let who = p.agents.join(", ");
            let at = skill::tilde(&p.dir);
            match p.state {
                skill::State::Current => check("skill", g, Status::Ok, format!("{who}: current ({at})")),
                skill::State::Missing => check("skill.installed", g, Status::Fail, format!("{who}: not installed ({at})")).hint("pretorium init").fixable(),
                skill::State::Outdated => {
                    let from = p.installed.map(|v| format!(", from {v}")).unwrap_or_default();
                    check("skill.current", g, Status::Warn, format!("{who}: outdated{from} ({at})")).fixable()
                }
                skill::State::Broken => check("skill.links", g, Status::Fail, format!("{who}: broken ({at}/{})", skill::NAME)).fixable(),
                skill::State::Modified => check("skill.modified", g, Status::Warn, format!("{who}: edited since install ({at})"))
                    .hint("pretorium skill diff, then skill update --force to replace it"),
            }
        })
        .collect();
    for (p, state) in repo.map(skill::project_copies).unwrap_or_default() {
        if state != skill::State::Current {
            out.push(check("skill.shadowed", g, Status::Warn, format!("This project's own copy is {} and its agents read it first ({})", state.word(), skill::tilde(&p))));
        }
    }
    out
}

fn version(out: &str) -> Option<(u32, u32)> {
    let v = out.split_whitespace().find(|w| w.starts_with(|c: char| c.is_ascii_digit()))?;
    let mut parts = v.split('.').map(|p| p.parse::<u32>().ok());
    Some((parts.next()??, parts.next()??))
}

fn run_cmd(cwd: Option<&Path>, prog: &str, args: &[&str]) -> Option<std::process::Output> {
    let mut cmd = std::process::Command::new(prog);
    cmd.args(args).env("PATH", crate::login_path()).env("GH_PROMPT_DISABLED", "1").env("GIT_TERMINAL_PROMPT", "0");
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    if let Some(c) = cwd {
        cmd.current_dir(c);
    }
    crate::usage::output_within(cmd, std::time::Duration::from_secs(10))
}

fn tools(repo: Option<&Path>) -> Vec<Check> {
    let g = "Tools";
    let mut out = Vec::new();
    match run_cmd(None, "git", &["--version"]).filter(|o| o.status.success()) {
        None => out.push(check("git", g, Status::Fail, "git isn't installed").hint("xcode-select --install")),
        Some(o) => {
            let text = String::from_utf8_lossy(&o.stdout);
            match version(&text) {
                Some(v) if v < (2, 30) => out.push(check("git", g, Status::Fail, format!("git {}.{} is older than 2.30", v.0, v.1)).hint("brew install git")),
                Some(v) => out.push(check("git", g, Status::Ok, format!("git {}.{}", v.0, v.1))),
                None => out.push(check("git", g, Status::Ok, text.trim().to_string())),
            }
        }
    }
    out.push(gh(repo));
    match crate::hooks::installed() {
        None => {}
        Some(true) => out.push(check("hooks.asks", g, Status::Ok, "Claude Code tells Pretorium when it asks something")),
        Some(false) => out.push(check("hooks.asks", g, Status::Warn, "Claude Code's notification hook is missing: Pretorium won't see it ask").fixable()),
    }
    out
}

fn gh(repo: Option<&Path>) -> Check {
    let g = "Tools";
    let Some(o) = run_cmd(None, "gh", &["--version"]).filter(|o| o.status.success()) else {
        return check("gh", g, Status::Warn, "gh isn't installed: GitHub features are off, Local still works").hint("brew install gh");
    };
    let v = version(&String::from_utf8_lossy(&o.stdout)).map(|(a, b)| format!("gh {a}.{b}")).unwrap_or_else(|| "gh".into());
    let host = repo.and_then(github_remote).map(|r| r.host).unwrap_or_else(|| "github.com".into());
    let status = run_cmd(None, "gh", &["auth", "status", "--hostname", &host, "--json", "hosts"]).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let account = status
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|j| j["hosts"][&host].as_array().and_then(|a| a.iter().find(|x| x["active"] == true).cloned()));
    match account {
        Some(a) if a["state"] == "success" => {
            let login = a["login"].as_str().unwrap_or("?");
            let scopes = a["scopes"].as_str().unwrap_or("");
            // Fine-grained tokens and GitHub App tokens report no scopes: nothing to judge by
            if !scopes.is_empty() && !scopes.split(", ").any(|s| s == "repo") {
                check("gh", g, Status::Warn, format!("{v}, signed in as {login} without the repo scope")).hint(format!("gh auth refresh -h {host} -s repo"))
            } else {
                check("gh", g, Status::Ok, format!("{v}, signed in to {host} as {login}"))
            }
        }
        _ => check("gh", g, Status::Warn, format!("{v} isn't signed in to {host}: GitHub features are off")).hint(format!("gh auth login -h {host}")),
    }
}

fn repository(repo: &Path) -> Vec<Check> {
    let g = "Repository";
    let mut out = Vec::new();
    let all = remotes(repo);
    if all.is_empty() {
        out.push(check("repo.github", g, Status::Info, "No GitHub remote: only Local is available"));
    } else if all.len() > 1 && gh_default(repo).is_some_and(|d| d.is_empty()) {
        let names: Vec<_> = all.iter().map(|r| format!("{} ({})", r.name, r.slug)).collect();
        out.push(check("repo.github", g, Status::Warn, format!("Several GitHub remotes and no gh default: {}", names.join(", "))).hint("gh repo set-default"));
    } else if let Some(r) = github_remote(repo) {
        out.push(check("repo.github", g, Status::Ok, format!("GitHub: {}{}", if r.host == "github.com" { String::new() } else { format!("{}/", r.host) }, r.slug)));
    }
    out.extend(crate::forum::local::doctor(repo).into_iter().map(|(id, ok, fixable, message)| {
        let c = check(id, g, if ok { Status::Ok } else { Status::Warn }, message);
        if fixable { c.fixable() } else { c }
    }));
    out
}

/// Apply the fix for each check id. `force` replaces edited skill copies. Returns what each did.
pub fn fix(ids: &[&str], force: bool, repo: Option<&Path>) -> Vec<(String, Res<String>)> {
    let home = install::home();
    let dirs: Vec<_> = skill::folders(&home).into_iter().map(|(d, _)| d).collect();
    let mut skill_done = false;
    let mut out = Vec::new();
    for &id in ids {
        let r = match id {
            "cli.link" | "cli.version" => install::exe()
                .filter(|e| install::bundled(e))
                .ok_or_else(|| "Only an installed app links ~/.local/bin".to_string())
                .and_then(|e| {
                    let _ = std::fs::remove_file(super::uninstalled_marker());
                    install::ensure_link(&install::link_path(&home), &e).map(|_| "linked ~/.local/bin/pretorium".to_string())
                }),
            "cli.path" => install::add_to_profile(&home).map(|f| format!("added ~/.local/bin to PATH in {} (open a new terminal)", skill::tilde(&f))),
            "skill.installed" | "skill.current" | "skill.links" | "skill.modified" if !skill_done => {
                skill_done = true;
                let force = force && ids.contains(&"skill.modified");
                let mut steps = skill::plan(&dirs, force);
                // Updating and repairing don't need a yes; putting the skill where it isn't does
                if !ids.contains(&"skill.installed") {
                    steps.retain(|s| !s.installs());
                }
                skill::apply(&steps).map(|_| {
                    let n = steps.iter().filter(|s| !matches!(s, skill::Step::Keep(..))).count();
                    format!("skill: {n} change{}", if n == 1 { "" } else { "s" })
                })
            }
            "skill.installed" | "skill.current" | "skill.links" | "skill.modified" => continue,
            "hooks.asks" => {
                crate::hooks::install();
                Ok("installed Claude Code's notification hook".into())
            }
            id if id.starts_with("repo.") => match repo {
                Some(r) => crate::forum::local::fix(r, id),
                None => Err("not in a repository".into()),
            },
            _ => Err(format!("no fix for {id}")),
        };
        out.push((id.to_string(), r));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_versions() {
        assert_eq!(version("git version 2.47.1 (Apple Git-154)"), Some((2, 47)));
        assert_eq!(version("gh version 2.92.0 (2026-04-28)"), Some((2, 92)));
    }
}

// ---- the app's Settings › Agents card ----

#[derive(Serialize)]
pub struct Fixed {
    id: String,
    ok: bool,
    message: String,
}

fn repo_at(dir: Option<String>) -> Option<std::path::PathBuf> {
    dir.filter(|d| !d.is_empty()).and_then(|d| super::main_checkout(Path::new(&d)).ok())
}

#[tauri::command]
pub async fn pretorium_doctor(repo: Option<String>) -> Res<Vec<Check>> {
    crate::blocking(move || Ok(run(repo_at(repo).as_deref(), None))).await
}

/// The skill's version, if this launch updated installed copies to it (else None): the app says so once.
#[tauri::command]
pub fn pretorium_skill_updated() -> Option<&'static str> {
    (skill::UPDATED.load(std::sync::atomic::Ordering::Relaxed) > 0).then_some(env!("CARGO_PKG_VERSION"))
}

/// Fix what the card's buttons name. The card asks first for anything that installs or edits a profile.
#[tauri::command]
pub async fn pretorium_fix(ids: Vec<String>, force: bool, repo: Option<String>) -> Res<Vec<Fixed>> {
    crate::blocking(move || {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        Ok(fix(&ids, force, repo_at(repo).as_deref())
            .into_iter()
            .map(|(id, r)| match r {
                Ok(message) => Fixed { id, ok: true, message },
                Err(message) => Fixed { id, ok: false, message },
            })
            .collect())
    })
    .await
}
