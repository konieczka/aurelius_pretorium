//! Which session each terminal's agent is in, so a shell started fresh for its tab (the app was quit with the agent
//! running) can go back to that session rather than start an empty one. Kept here, not with the tab: a tab's layout
//! only follows while its workspace is on screen, and an agent in another one is just as much worth resuming.
//!
//! Each agent records this differently, none of it documented, so anything unexpected means "no session known" and the
//! agent starts fresh, as it would without this.

use crate::usage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// `cwd`: where the agent was started. Sessions are filed under it, wherever the agent has moved since.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resume {
    pub agent: String,
    pub id: String,
    pub cwd: String,
}

/// By tab id, in a file: it has to outlive the app. Written only when something changes.
#[derive(Default)]
pub struct Store {
    path: OnceLock<PathBuf>,
    all: Mutex<HashMap<String, Resume>>,
}

impl Store {
    pub fn open(&self, path: PathBuf) {
        *self.all.lock().unwrap() = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let _ = self.path.set(path);
    }

    pub fn get(&self, tab: &str) -> Option<Resume> {
        self.all.lock().unwrap().get(tab).cloned()
    }

    pub fn snapshot(&self) -> HashMap<String, Resume> {
        self.all.lock().unwrap().clone()
    }

    pub fn set(&self, tab: &str, r: Resume) {
        let mut all = self.all.lock().unwrap();
        if valid(&r.id) && all.get(tab) != Some(&r) {
            all.insert(tab.to_string(), r);
            self.save(&all);
        }
    }

    pub fn forget(&self, tab: &str) {
        let mut all = self.all.lock().unwrap();
        if all.remove(tab).is_some() {
            self.save(&all);
        }
    }

    fn save(&self, all: &HashMap<String, Resume>) {
        let Some(path) = self.path.get() else { return };
        let Ok(json) = serde_json::to_vec(all) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Whole or not at all: the app may be quit at any moment.
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// An agent to look up, other than Claude Code (whose session comes with its transcript: see `workdir::Transcript`).
pub struct Look {
    pub tab: String,
    pub agent: &'static str,
    pub pids: Vec<u32>,
    pub since: u64, // ms since the epoch: when it was first seen running
}

/// Where each of `looks` has got to, as what to store. A session a tab already holds stays that tab's.
pub fn survey(looks: &[Look], mut held: HashMap<String, Resume>, cwd_of: fn(u32) -> Option<String>) -> Vec<(String, Resume)> {
    let dirs: Vec<Option<String>> = looks.iter().map(|l| l.pids.iter().find_map(|&p| cwd_of(p))).collect();
    let mut found = Vec::new();
    for (i, l) in looks.iter().enumerate() {
        let Some(dir) = &dirs[i] else { continue };
        let mine = held.get(&l.tab).filter(|r| r.agent == l.agent).map(|r| r.id.clone());
        let crowded = looks.iter().zip(&dirs).filter(|(o, d)| o.agent == l.agent && d.as_ref() == Some(dir)).count() > 1;
        let id = match l.agent {
            "grok" => grok_session(&home().join(".grok"), &l.pids),
            "muse" => muse_session(&usage::muse_sessions(), &l.pids),
            "agy" => antigravity_session(&home().join(".gemini/antigravity-cli"), &l.pids),
            // They don't say which process a session belongs to, only its folder and when it last changed. With several
            // of the same agent in a folder a session could be another tab's, so one found stays (not following /new).
            "codex" | "opencode" if crowded && mine.is_some() => mine.clone(),
            "codex" => unclaimed(&codex_sessions(dir, l.since), l, &held),
            "opencode" => unclaimed(&opencode_sessions(dir, l.since), l, &held),
            _ => None,
        };
        let Some(id) = id else { continue };
        // Started where it started, however long it has held this session.
        let cwd = held.get(&l.tab).filter(|r| r.id == id).map_or_else(|| dir.clone(), |r| r.cwd.clone());
        let r = Resume { agent: l.agent.to_string(), id, cwd };
        held.insert(l.tab.clone(), r.clone());
        found.push((l.tab.clone(), r));
    }
    found
}

/// The newest of `ids` no other tab holds.
fn unclaimed(ids: &[String], l: &Look, held: &HashMap<String, Resume>) -> Option<String> {
    ids.iter().find(|id| !held.iter().any(|(tab, r)| *tab != l.tab && r.agent == l.agent && r.id == **id)).cloned()
}

/// It's typed into a shell, and it came from another program's files.
fn valid(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

/// `active_sessions.json` lists the running ones with their process.
fn grok_session(dir: &Path, pids: &[u32]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("active_sessions.json")).ok()?).ok()?;
    let found = v.as_array()?.iter().find(|s| s["pid"].as_u64().is_some_and(|p| pids.iter().any(|&q| q as u64 == p)))?;
    found["session_id"].as_str().map(String::from)
}

/// Muse keeps a file per running session beside its sockets, naming the process in `process_generation_hint`.
fn muse_session(sessions: &Path, pids: &[u32]) -> Option<String> {
    let running = sessions.parent()?.join("runtime/muse/sessions");
    let mut newest: Option<(std::time::SystemTime, String)> = None;
    for f in std::fs::read_dir(running).ok()?.flatten() {
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&std::fs::read(f.path()).unwrap_or_default()) else { continue };
        let pid = v["process_generation_hint"].as_str().and_then(|h| h.strip_prefix("pid=")).and_then(|p| p.parse::<u32>().ok());
        let (Some(pid), Some(id)) = (pid, v["session_id"].as_str()) else { continue };
        let at = f.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        if pids.contains(&pid) && newest.as_ref().is_none_or(|(t, _)| at > *t) {
            newest = Some((at, id.to_string()));
        }
    }
    newest.map(|(_, id)| id)
}

/// Antigravity holds its conversation's `brain/<id>` folder open (and `presence/<id>.lock`, for part of a turn). No file
/// says which it's in, so ask the system what it has open. Only once there's something to go back to.
fn antigravity_session(dir: &Path, pids: &[u32]) -> Option<String> {
    let list = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let mut cmd = std::process::Command::new("/usr/sbin/lsof");
    cmd.args(["-n", "-P", "-a", "-p", &list, "-Fn"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let out = usage::output_within(cmd, Duration::from_secs(3))?;
    locked_conversation(&String::from_utf8_lossy(&out.stdout)).filter(|id| dir.join("conversations").join(format!("{id}.db")).exists())
}

/// The conversation in `lsof -Fn`'s output: a line per open file, its name after an `n`, oldest first (so the latest
/// `brain` folder is the one it moved on to).
fn locked_conversation(lsof: &str) -> Option<String> {
    let under = |dir: &str| {
        lsof.lines().rev().find_map(|l| {
            let rest = l.strip_prefix('n')?.split_once(dir)?.1;
            Some(rest.split('/').next()?.trim_end_matches(".lock").to_string())
        })
    };
    under("/presence/").or_else(|| under("/brain/"))
}

/// In SQL, as a string.
fn sql_text(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn ids(rows: Option<Vec<serde_json::Value>>) -> Vec<String> {
    rows.unwrap_or_default().iter().filter_map(|r| r["id"].as_str().map(String::from)).collect()
}

/// Sessions started in `dir` from Codex's terminal UI that changed since `since`, newest first. Its database's name has
/// a version in it; the newest is the one in use.
fn codex_sessions(dir: &str, since: u64) -> Vec<String> {
    let mut dbs: Vec<PathBuf> = std::fs::read_dir(home().join(".codex")).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("state_") && n.ends_with(".sqlite"))
    }).collect();
    dbs.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
    let Some(db) = dbs.last() else { return vec![] };
    ids(usage::sqlite(db, &format!(
        "select id from threads where cwd={} and updated_at_ms>={since} and archived=0 and originator='codex-tui' and thread_source='user' order by updated_at_ms desc",
        sql_text(dir),
    )))
}

/// Likewise OpenCode's, leaving out its subagents' (those have a parent).
fn opencode_sessions(dir: &str, since: u64) -> Vec<String> {
    ids(usage::sqlite(&home().join(".local/share/opencode/opencode.db"), &format!(
        "select id from session where directory={} and parent_id is null and time_archived is null and time_updated>={since} order by time_updated desc",
        sql_text(dir),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;



    fn look(tab: &str, agent: &'static str) -> Look {
        Look { tab: tab.into(), agent, pids: vec![1], since: 0 }
    }

    #[test]
    fn a_session_goes_to_one_tab() {
        let held = HashMap::from([("other".to_string(), Resume { agent: "codex".into(), id: "new".into(), cwd: "/w".into() })]);
        let ids = ["new".to_string(), "old".to_string()];
        assert_eq!(unclaimed(&ids, &look("me", "codex"), &held), Some("old".into()));
        assert_eq!(unclaimed(&ids, &look("other", "codex"), &held), Some("new".into())); // its own
        assert_eq!(unclaimed(&ids, &look("me", "opencode"), &held), Some("new".into())); // another agent's isn't the same one
    }

    #[test]
    fn crowded_tabs_keep_the_session_they_have() {
        let held = HashMap::from([("a".to_string(), Resume { agent: "codex".into(), id: "held".into(), cwd: "/start".into() })]);
        let found = survey(&[look("a", "codex"), look("b", "codex")], held, |_| Some("/nowhere-with-sessions".into()));
        let a = found.iter().find(|(t, _)| t == "a").map(|(_, r)| r).unwrap();
        assert_eq!((a.id.as_str(), a.cwd.as_str()), ("held", "/start"));
    }

    #[test]
    fn only_a_plain_id_is_typed_into_a_shell() {
        assert!(valid("01a1b195-1fcf-7c91-912b-aff44e9bfece"));
        assert!(valid("ses_e4e6ae056ffe9fOa4syf3j4e4E"));
        assert!(!valid(""));
        assert!(!valid("x; rm -rf ~"));
        assert!(!valid("$(whoami)"));
    }

    #[test]
    fn reads_antigravitys_open_lock() {
        let out = "p123\nfcwd\nn/Users/me/w\nf42\nn/Users/me/.gemini/antigravity-cli/presence\nf108\nn/Users/me/.gemini/antigravity-cli/presence/1a604fa0-9bbd.lock\n";
        assert_eq!(locked_conversation(out), Some("1a604fa0-9bbd".into()));
        let idle = "n/Users/me/.gemini/antigravity-cli/presence\nn/x/.gemini/antigravity-cli/brain/old\nn/x/.gemini/antigravity-cli/brain/new/.system_generated\n";
        assert_eq!(locked_conversation(idle), Some("new".into()));
        assert_eq!(locked_conversation("p1\nn/Users/me/w\n"), None);
    }

    #[test]
    fn reads_grok_and_muse_by_process() {
        let d = std::env::temp_dir().join(format!("pretorium-resume-{}", std::process::id()));
        let running = d.join("muse/runtime/muse/sessions");
        std::fs::create_dir_all(&running).unwrap();
        std::fs::write(d.join("active_sessions.json"), r#"[{"session_id":"g1","pid":7},{"session_id":"g2","pid":8}]"#).unwrap();
        std::fs::write(running.join("m1.json"), r#"{"session_id":"m1","process_generation_hint":"pid=7"}"#).unwrap();
        std::fs::write(running.join("m2.json"), r#"{"session_id":"m2","process_generation_hint":"pid=8"}"#).unwrap();
        assert_eq!(grok_session(&d, &[3, 8]), Some("g2".into()));
        assert_eq!(grok_session(&d, &[3]), None);
        assert_eq!(muse_session(&d.join("muse/sessions"), &[7]), Some("m1".into()));
        assert_eq!(muse_session(&d.join("muse/sessions"), &[3]), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_store_survives_a_restart() {
        let d = std::env::temp_dir().join(format!("pretorium-resume-store-{}", std::process::id()));
        let path = d.join("agent-sessions.json");
        let r = Resume { agent: "claude".into(), id: "abc".into(), cwd: "/w".into() };
        let first = Store::default();
        first.open(path.clone());
        first.set("tab", r.clone());
        first.set("gone", r.clone());
        first.forget("gone");
        let second = Store::default();
        second.open(path);
        assert_eq!(second.get("tab"), Some(r));
        assert_eq!(second.get("gone"), None);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
