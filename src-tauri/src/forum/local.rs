//! The local repository: issues and pull requests as files in the main checkout's `.pretorium` folder.
use std::path::Path;

use crate::{err, Res};

pub const DIR: &str = ".pretorium";
pub const SCHEMA: u64 = 1;

/// Doctor's repository checks: `(id, ok, fixable, message)`. Nothing to check before the folder exists.
pub fn doctor(repo: &Path) -> Vec<(&'static str, bool, bool, String)> {
    let dir = repo.join(DIR);
    if !dir.is_dir() {
        return vec![];
    }
    let mut out = vec![];
    match std::fs::read_to_string(dir.join("meta.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
        Some(m) if m["schema"].as_u64().unwrap_or(0) > SCHEMA => {
            out.push(("repo.store", false, false, format!(".pretorium is from a newer Pretorium (schema {})", m["schema"])))
        }
        Some(_) => out.push(("repo.store", true, false, format!(".pretorium schema {SCHEMA}"))),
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
        "repo.store" => Err("not yet".into()),
        _ => Err(format!("no fix for {id}")),
    }
}

fn exclude_file(repo: &Path) -> std::path::PathBuf {
    repo.join(".git/info/exclude")
}

pub fn excluded(repo: &Path) -> bool {
    std::fs::read_to_string(exclude_file(repo)).is_ok_and(|t| t.lines().any(|l| matches!(l.trim(), ".pretorium" | ".pretorium/" | "/.pretorium" | "/.pretorium/")))
}

/// Keep `.pretorium` out of git without touching the project's .gitignore.
pub fn exclude(repo: &Path) -> Res<()> {
    if excluded(repo) {
        return Ok(());
    }
    let file = exclude_file(repo);
    std::fs::create_dir_all(file.parent().ok_or("no folder")?).map_err(err)?;
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let sep = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    std::fs::write(&file, format!("{text}{sep}# Pretorium's local issues and pull requests\n/.pretorium/\n")).map_err(err)
}
