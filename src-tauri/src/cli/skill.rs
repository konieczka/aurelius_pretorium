//! The `pretorium` skill: shipped inside the app, installed into the agents' global skills folders, and checked by
//! content. Each installed copy keeps a manifest with the hash of what was written, so an edited copy (never
//! overwritten without --force) can be told from an outdated one (safe to update).
use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::skills::{self, Scope};
use crate::{err, Res};

pub const SKILL: &str = include_str!("SKILL.md");
pub const NAME: &str = "pretorium";
const MANIFEST: &str = ".pretorium-skill.json";

/// FNV-1a: stable across Rust versions (DefaultHasher isn't). Detects edits; not a security check.
pub fn hash(text: &str) -> String {
    let h = text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{h:016x}")
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Current,
    Outdated,
    Modified,
    Missing,
    Broken,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Current => "current",
            State::Outdated => "outdated",
            State::Modified => "modified since install",
            State::Missing => "not installed",
            State::Broken => "broken link",
        }
    }
}

/// One skills folder an agent reads, and the state of the skill in it.
#[derive(Serialize, Clone, Debug)]
pub struct Place {
    pub dir: PathBuf,
    pub agents: Vec<&'static str>,
    pub state: State,
    pub link: bool,                // the entry is a symlink
    pub installed: Option<String>, // the app version that wrote it, from its manifest
}

/// The global folders: the real copy goes to the first, the rest link to it. A folder whose agents aren't on this
/// machine (no ~/.claude, no ~/.gemini) is left out, but the first always counts.
pub fn folders(home: &Path) -> Vec<(PathBuf, Vec<&'static str>)> {
    let (primary, links) = skills::shared(home, home, Scope::Global).expect("global skills folders");
    let mut out = vec![(primary, vec!["codex", "opencode", "muse"])];
    for d in links {
        let (agents, root) = if d.starts_with(home.join(".claude")) { (vec!["claude", "grok"], ".claude") } else { (vec!["antigravity"], ".gemini") };
        if home.join(root).is_dir() {
            out.push((d, agents));
        }
    }
    out
}

pub fn state_at(entry: &Path) -> (State, bool, Option<String>) {
    let Ok(meta) = std::fs::symlink_metadata(entry) else { return (State::Missing, false, None) };
    let link = meta.file_type().is_symlink();
    let Ok(text) = std::fs::read_to_string(entry.join("SKILL.md")) else { return (State::Broken, link, None) };
    let manifest: Option<serde_json::Value> = std::fs::read_to_string(entry.join(MANIFEST)).ok().and_then(|t| serde_json::from_str(&t).ok());
    let installed = manifest.as_ref().and_then(|m| m["app"].as_str()).map(String::from);
    let state = if text == SKILL {
        State::Current
    } else if manifest.as_ref().and_then(|m| m["hash"].as_str()) == Some(hash(&text).as_str()) {
        State::Outdated
    } else {
        State::Modified
    };
    (state, link, installed)
}

pub fn places(home: &Path) -> Vec<Place> {
    folders(home)
        .into_iter()
        .map(|(dir, agents)| {
            let (state, link, installed) = state_at(&dir.join(NAME));
            Place { dir, agents, state, link, installed }
        })
        .collect()
}

/// Copies in a project's own skills folders, which its agents read before the global one: `(path, state)`.
pub fn project_copies(repo: &Path) -> Vec<(PathBuf, State)> {
    [".claude/skills", ".agents/skills"]
        .iter()
        .map(|d| repo.join(d).join(NAME))
        .filter_map(|p| match state_at(&p).0 {
            State::Missing => None,
            s => Some((p, s)),
        })
        .collect()
}

/// Write the shipped skill and its manifest into `entry` (through a symlink, if it is one).
fn write_at(entry: &Path) -> Res<()> {
    std::fs::create_dir_all(entry).map_err(err)?;
    std::fs::write(entry.join("SKILL.md"), SKILL).map_err(err)?;
    let manifest = serde_json::json!({ "app": env!("CARGO_PKG_VERSION"), "hash": hash(SKILL) });
    std::fs::write(entry.join(MANIFEST), format!("{manifest:#}\n")).map_err(err)
}

/// A step `install` would take, said in a line.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Write(PathBuf),
    Link { from: PathBuf, to: PathBuf },
    Relink { from: PathBuf, to: PathBuf },
    Keep(PathBuf, &'static str),
}

impl Step {
    /// Whether it puts the skill where there was none (which needs the user's yes), rather than updating or repairing.
    pub fn installs(&self) -> bool {
        match self {
            Step::Link { .. } => true,
            Step::Write(entry) => state_at(entry).0 == State::Missing,
            _ => false,
        }
    }
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Step::Write(p) => write!(f, "write {}", tilde(p)),
            Step::Link { from, to } => write!(f, "link {} → {}", tilde(from), tilde(to)),
            Step::Relink { from, to } => write!(f, "replace the broken link {} → {}", tilde(from), tilde(to)),
            Step::Keep(p, why) => write!(f, "leave {} ({why})", tilde(p)),
        }
    }
}

pub fn tilde(p: &Path) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let s = p.to_string_lossy();
    match s.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => s.into_owned(),
    }
}

/// What installing (or updating) into `dirs` would do. `force` replaces copies edited since they were installed.
pub fn plan(dirs: &[PathBuf], force: bool) -> Vec<Step> {
    let Some(primary) = dirs.first() else { return vec![] };
    let real = primary.join(NAME);
    let mut steps = Vec::new();
    let content = |entry: &Path, steps: &mut Vec<Step>| match state_at(entry).0 {
        State::Current => {}
        State::Outdated | State::Missing => steps.push(Step::Write(entry.to_path_buf())),
        State::Modified if force => steps.push(Step::Write(entry.to_path_buf())),
        State::Modified => steps.push(Step::Keep(entry.to_path_buf(), "edited since install: --force replaces it")),
        State::Broken => steps.push(Step::Keep(entry.to_path_buf(), "not a skill folder")),
    };
    match state_at(&real).0 {
        // A dangling link in the primary folder: write through it would fail, so it's replaced by the real copy
        State::Broken if std::fs::symlink_metadata(&real).is_ok_and(|m| m.file_type().is_symlink()) => {
            steps.push(Step::Write(real.clone()));
        }
        _ => content(&real, &mut steps),
    }
    for d in &dirs[1..] {
        let entry = d.join(NAME);
        let meta = std::fs::symlink_metadata(&entry);
        let link = meta.as_ref().is_ok_and(|m| m.file_type().is_symlink());
        if meta.is_err() {
            steps.push(Step::Link { from: entry, to: real.clone() });
        } else if link && std::fs::canonicalize(&entry).is_err() {
            steps.push(Step::Relink { from: entry, to: real.clone() });
        } else if !(link && std::fs::canonicalize(&entry).ok() == std::fs::canonicalize(&real).ok()) {
            content(&entry, &mut steps); // its own copy, or a link elsewhere (a dotfiles repo)
        }
    }
    steps
}

pub fn apply(steps: &[Step]) -> Res<()> {
    for s in steps {
        match s {
            Step::Write(entry) => {
                if std::fs::symlink_metadata(entry).is_ok_and(|m| m.file_type().is_symlink()) && std::fs::canonicalize(entry).is_err() {
                    std::fs::remove_file(entry).map_err(err)?;
                }
                write_at(entry)?
            }
            Step::Link { from, to } => skills::symlink_into(from.parent().ok_or("no folder")?, to)?,
            Step::Relink { from, to } => {
                std::fs::remove_file(from).map_err(err)?;
                skills::symlink_into(from.parent().ok_or("no folder")?, to)?
            }
            Step::Keep(..) => {}
        }
    }
    Ok(())
}

/// How many copies the launch's `refresh` updated, for the app's one-line notice.
pub static UPDATED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Bring every installed, unedited copy up to date: after an app update, as the user agreed at `init`. Returns
/// the copies it updated. Missing copies stay missing: installing needs a yes.
pub fn refresh(home: &Path) -> Res<Vec<PathBuf>> {
    let mut done = Vec::new();
    for p in places(home) {
        let entry = p.dir.join(NAME);
        if p.state == State::Outdated {
            write_at(&entry)?;
            done.push(entry);
        }
    }
    Ok(done)
}

/// Take the skill out of every global folder: our links, and copies that carry our manifest (to the Trash).
pub fn remove(home: &Path) -> Res<Vec<PathBuf>> {
    let mut gone = Vec::new();
    for (dir, _) in folders(home) {
        let entry = dir.join(NAME);
        let Ok(meta) = std::fs::symlink_metadata(&entry) else { continue };
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(&entry).unwrap_or_default();
            if target.file_name().is_some_and(|n| n == NAME) {
                std::fs::remove_file(&entry).map_err(err)?;
                gone.push(entry);
            }
        } else if entry.join(MANIFEST).is_file() {
            trash::delete(&entry).map_err(err)?;
            gone.push(entry);
        }
    }
    Ok(gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        let d = std::env::temp_dir().join(format!("pretorium-skill-{}-{}", std::process::id(), rand()));
        std::fs::create_dir_all(d.join(".claude")).unwrap();
        d
    }
    fn rand() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }
    fn dirs(home: &Path) -> Vec<PathBuf> {
        folders(home).into_iter().map(|(d, _)| d).collect()
    }

    #[test]
    fn installs_links_and_tells_outdated_from_modified() {
        let h = home();
        assert_eq!(folders(&h).len(), 2, "no ~/.gemini: Antigravity's folder is left out");
        assert!(places(&h).iter().all(|p| p.state == State::Missing));

        assert!(plan(&dirs(&h), false).iter().all(Step::installs), "a fresh install only installs");
        apply(&plan(&dirs(&h), false)).unwrap();
        let p = places(&h);
        assert!(p.iter().all(|p| p.state == State::Current), "{p:?}");
        assert!(p[1].link && !p[0].link);
        assert!(plan(&dirs(&h), false).is_empty(), "nothing left to do");

        // An older release wrote this: unedited, so it's outdated and refresh brings it back
        let real = h.join(".agents/skills/pretorium");
        std::fs::write(real.join("SKILL.md"), "old").unwrap();
        std::fs::write(real.join(MANIFEST), format!("{{\"app\":\"0.4.0\",\"hash\":\"{}\"}}", hash("old"))).unwrap();
        assert_eq!(places(&h)[0].state, State::Outdated);
        assert_eq!(places(&h)[1].state, State::Outdated, "the link reads the same copy");
        assert!(!plan(&dirs(&h), false).iter().any(Step::installs), "an update isn't an install");
        assert_eq!(refresh(&h).unwrap().len(), 2);
        assert_eq!(places(&h)[0].state, State::Current);

        // Edited by hand: kept unless forced
        std::fs::write(real.join("SKILL.md"), "mine").unwrap();
        assert_eq!(places(&h)[0].state, State::Modified);
        assert!(refresh(&h).unwrap().is_empty());
        assert!(matches!(plan(&dirs(&h), false)[0], Step::Keep(..)));
        apply(&plan(&dirs(&h), true)).unwrap();
        assert_eq!(places(&h)[0].state, State::Current);

        // A dangling link gets replaced
        let link = h.join(".claude/skills/pretorium");
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(h.join("nowhere/pretorium"), &link).unwrap();
        assert_eq!(places(&h)[1].state, State::Broken);
        apply(&plan(&dirs(&h), false)).unwrap();
        assert_eq!(places(&h)[1].state, State::Current);

        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn hash_is_stable() {
        assert_eq!(hash(""), "cbf29ce484222325");
        assert_eq!(hash("a"), "af63dc4c8601ec8c");
    }
}
