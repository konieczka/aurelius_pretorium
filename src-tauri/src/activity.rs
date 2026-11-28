//! Workspace activity, kept on this Mac only and only while it's turned on (Settings): when you're active, which folder
//! is in front, each agent's working and waiting time, and how many agents work at once. Counts and times, never text.
//! Recorded here, once per shell, because every window polls `pty_status`: counting in the windows would count each
//! thing once per window.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::forum::now_ms;
use crate::{blocking, err, Res};

const IDLE: i64 = 5 * 60_000; // no input for this long: you're away
const GAP: i64 = 2 * 60_000; // no poll for this long: the Mac slept, or no window was open
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;

// shortcut: one schema, created if missing; switch to `user_version` migrations (see forum/store.rs) when it changes.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS spans (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,  -- agent (working) | asking (waiting on you) | present (you're active) | focus (folder in front)
  tab TEXT NOT NULL,   -- the agent's terminal tab (empty for present and focus)
  key TEXT NOT NULL,   -- the agent, or the folder in front
  dir TEXT NOT NULL,   -- where the agent works
  start INTEGER NOT NULL,
  end INTEGER NOT NULL -- moved along each minute while open, so a crash loses at most a minute
);
CREATE INDEX IF NOT EXISTS spans_start ON spans(start);
CREATE TABLE IF NOT EXISTS minutes (
  minute INTEGER PRIMARY KEY,
  keys INTEGER NOT NULL,   -- keystrokes into terminals
  active INTEGER NOT NULL, -- you were active in it
  peak INTEGER NOT NULL    -- most agents working at once in it
);";

#[derive(Default)]
pub struct Activity {
    on: AtomicBool,
    input: Mutex<Input>, // apart from the rest: typing must never wait on the database
    rec: Mutex<Rec>,
}

#[derive(Default, Clone, Copy)]
struct Input {
    last: i64,  // last input, ms
    since: i64, // first input after you were away
    keys: i64,  // since the last poll took them
}

#[derive(Default)]
struct Rec {
    db: Option<Connection>,
    open: HashMap<(&'static str, String), Open>, // (kind, shell id or "") -> its span
    record: i64,
    last_poll: i64,
    focus: Option<String>, // the folder in front, as the windows last said: reopened after a sleep or a clear
    not_before: i64,       // a present span can't start earlier: you can't be here before a sleep, a clear or turning on
    keep_days: u32,        // 0 keeps all
    pruned: i64,
    minute: i64,
    keys: i64,
    active: bool,
    peak: i64,
}

struct Open {
    id: i64,
    key: String,
    dir: String,
}

/// What a poll saw of one shell.
pub struct Seen<'a> {
    pub id: &'a str,
    pub agent: Option<&'a str>,
    pub busy: bool,
    pub asking: bool,
    pub cwd: &'a str,
}

impl Rec {
    /// Make the open span of `kind` in `slot` be `want` (key, dir), or none: ends the one there at `now` if it differs.
    fn set(&mut self, kind: &'static str, slot: &str, want: Option<(&str, &str)>, now: i64) -> Res<()> {
        let k = (kind, slot.to_string());
        if let (Some(o), Some((key, dir))) = (self.open.get(&k), want) {
            if o.key == key && o.dir == dir {
                return Ok(());
            }
        }
        self.close(&k, now)?;
        if let (Some((key, dir)), Some(db)) = (want, &self.db) {
            db.execute("INSERT INTO spans (kind, tab, key, dir, start, end) VALUES (?1, ?2, ?3, ?4, ?5, ?5)", params![kind, slot, key, dir, now]).map_err(err)?;
            self.open.insert(k, Open { id: db.last_insert_rowid(), key: key.into(), dir: dir.into() });
        }
        Ok(())
    }

    fn close(&mut self, k: &(&'static str, String), end: i64) -> Res<()> {
        if let (Some(o), Some(db)) = (self.open.remove(k), &self.db) {
            db.execute("UPDATE spans SET end = MAX(start, ?1) WHERE id = ?2", params![end, o.id]).map_err(err)?;
        }
        Ok(())
    }

    fn close_all(&mut self, end: i64) -> Res<()> {
        for k in self.open.keys().cloned().collect::<Vec<_>>() {
            self.close(&k, end)?;
        }
        Ok(())
    }

    /// Write the minute that's ending, and move the open spans' ends up to `now`.
    fn flush(&mut self, now: i64) -> Res<()> {
        let Some(db) = &self.db else { return Ok(()) };
        if self.minute > 0 && (self.keys > 0 || self.active || self.peak > 0) {
            db.execute(
                "INSERT INTO minutes (minute, keys, active, peak) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(minute) DO UPDATE SET keys = keys + ?2, active = MAX(active, ?3), peak = MAX(peak, ?4)",
                params![self.minute, self.keys, self.active, self.peak],
            )
            .map_err(err)?;
        }
        for o in self.open.values() {
            db.execute("UPDATE spans SET end = ?1 WHERE id = ?2", params![now, o.id]).map_err(err)?;
        }
        (self.keys, self.active, self.peak) = (0, false, 0);
        Ok(())
    }

    /// Returns the number of agents working at once when that beats the record.
    fn poll(&mut self, now: i64, shells: &[Seen], input: Input) -> Res<Option<i64>> {
        if self.db.is_none() {
            return Ok(None);
        }
        if self.last_poll > 0 && now - self.last_poll > GAP {
            self.close_all(self.last_poll)?;
            self.not_before = now;
        }
        self.last_poll = now;
        let minute = now - now.rem_euclid(MINUTE);
        if minute != self.minute {
            self.flush(now)?;
            self.minute = minute;
        }
        if now - self.pruned >= HOUR {
            self.prune(now)?;
        }
        let focus = self.focus.clone();
        self.set("focus", "", focus.as_deref().map(|f| (f, "")), now)?;
        for s in shells {
            let at = s.agent.map(|a| (a, s.cwd));
            self.set("agent", s.id, at.filter(|_| s.busy), now)?;
            self.set("asking", s.id, at.filter(|_| s.asking), now)?;
        }
        let gone: Vec<_> = self.open.keys().filter(|(kind, slot)| matches!(*kind, "agent" | "asking") && !shells.iter().any(|s| s.id == slot)).cloned().collect();
        for k in gone {
            self.close(&k, now)?;
        }
        let active = input.last > 0 && now - input.last < IDLE;
        if active {
            if !self.open.contains_key(&("present", String::new())) {
                self.set("present", "", Some(("", "")), input.since.max(self.not_before))?;
            }
        } else {
            self.close(&("present", String::new()), input.last)?;
        }
        self.active |= active;
        self.keys += input.keys;
        let working = shells.iter().filter(|s| s.busy && s.agent.is_some()).count() as i64;
        self.peak = self.peak.max(working);
        if working > self.record {
            self.record = working;
            return Ok((working >= 2).then_some(working)); // one agent is no fleet
        }
        Ok(None)
    }

    fn prune(&mut self, now: i64) -> Res<()> {
        if let Some(db) = &self.db {
            prune(db, self.keep_days, now)?;
            self.pruned = now;
        }
        Ok(())
    }

    fn stop(&mut self, now: i64) -> Res<()> {
        self.close_all(now)?;
        self.flush(now)?;
        self.db = None;
        self.focus = None;
        self.minute = 0;
        self.last_poll = 0;
        Ok(())
    }
}

impl Activity {
    /// Typing into a terminal (`pty_write`). Only counts it: what's typed is never kept.
    pub fn typed(&self) {
        if self.on.load(Ordering::Relaxed) {
            self.ping(now_ms(), 1);
        }
    }

    fn ping(&self, now: i64, keys: i64) {
        let mut i = self.input.lock().unwrap();
        if now - i.last >= IDLE {
            i.since = now;
        }
        i.last = now;
        i.keys += keys;
    }

    fn take_input(&self) -> Input {
        let mut i = self.input.lock().unwrap();
        let out = *i;
        i.keys = 0;
        out
    }
}

/// `pty_status`'s poll: note what changed, and tell every window when the agents working at once beat the record.
pub fn on_poll(app: &AppHandle, shells: &[Seen]) {
    let Some(a) = app.try_state::<Activity>() else { return };
    if !a.on.load(Ordering::Relaxed) {
        return;
    }
    let input = a.take_input();
    let polled = a.rec.lock().unwrap().poll(now_ms(), shells, input);
    match polled {
        Ok(Some(n)) => { let _ = app.emit("activity-record", n); }
        Ok(None) => {}
        Err(e) => eprintln!("activity: {e}"),
    }
}

fn open_db(path: &std::path::Path) -> Res<Connection> {
    let conn = Connection::open(path).map_err(err)?;
    conn.pragma_update(None, "journal_mode", "WAL").map_err(err)?;
    conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(err)?;
    conn.execute_batch(SCHEMA).map_err(err)?;
    Ok(conn)
}

fn db_path(app: &AppHandle) -> Res<PathBuf> {
    let dir = app.path().app_data_dir().map_err(err)?;
    std::fs::create_dir_all(&dir).map_err(err)?;
    Ok(dir.join("activity.sqlite"))
}

fn prune(db: &Connection, keep_days: u32, now: i64) -> Res<()> {
    if keep_days > 0 {
        let before = now - keep_days as i64 * 86_400_000;
        db.execute("DELETE FROM spans WHERE end < ?1", [before]).map_err(err)?;
        db.execute("DELETE FROM minutes WHERE minute < ?1", [before]).map_err(err)?;
    }
    Ok(())
}

/// Turn recording on or off (`None` just reads it). `keep_days`: data older than that is deleted now, and hourly while
/// recording (0 keeps all). Every window hears the change.
#[tauri::command]
pub async fn activity_record(on: Option<bool>, keep_days: Option<u32>, app: AppHandle) -> Res<bool> {
    let h = app.clone();
    let now_on = blocking(move || {
        let a = h.state::<Activity>();
        let mut r = a.rec.lock().unwrap();
        match on {
            Some(true) => {
                if r.db.is_none() {
                    let db = open_db(&db_path(&h)?)?;
                    r.record = db.query_row("SELECT COALESCE(MAX(peak), 0) FROM minutes", [], |x| x.get(0)).map_err(err)?;
                    r.db = Some(db);
                    r.not_before = now_ms();
                }
                a.on.store(true, Ordering::Relaxed);
            }
            Some(false) => {
                a.on.store(false, Ordering::Relaxed);
                r.stop(now_ms())?;
            }
            None => {}
        }
        if let Some(days) = keep_days {
            r.keep_days = days;
            match &r.db {
                Some(_) => r.prune(now_ms())?,
                None => {
                    let path = db_path(&h)?;
                    if path.exists() {
                        prune(&open_db(&path)?, days, now_ms())?; // turned off still keeps no more than asked
                    }
                }
            }
        }
        Ok(a.on.load(Ordering::Relaxed))
    })
    .await?;
    if on.is_some() {
        let _ = app.emit("activity-on", now_on);
    }
    Ok(now_on)
}

/// You did something in a window (pointer, keys): you're here, though not typing into a terminal.
#[tauri::command]
pub fn activity_ping(a: State<Activity>) {
    if a.on.load(Ordering::Relaxed) {
        a.ping(now_ms(), 0);
    }
}

/// The folder in front: the focused pane's, while a window of the app has focus; `None` when none has.
#[tauri::command]
pub async fn activity_focus(folder: Option<String>, app: AppHandle) -> Res<()> {
    blocking(move || {
        let a = app.state::<Activity>();
        if !a.on.load(Ordering::Relaxed) {
            return Ok(());
        }
        let mut r = a.rec.lock().unwrap();
        r.focus = folder.filter(|f| !f.is_empty());
        let focus = r.focus.clone();
        r.set("focus", "", focus.as_deref().map(|f| (f, "")), now_ms())
    })
    .await
}

#[derive(Serialize)]
pub struct Span {
    kind: String,
    tab: String,
    key: String,
    dir: String,
    start: i64,
    end: i64,
}

#[derive(Serialize)]
pub struct Minute {
    minute: i64,
    keys: i64,
    active: bool,
    peak: i64,
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Day {
    day: String, // YYYY-MM-DD, local
    active: i64,
    peak: i64,
    agent: i64,
}

#[derive(Serialize)]
pub struct Stats {
    spans: Vec<Span>,     // that end at or after `from`
    minutes: Vec<Minute>, // from `from`
    // All time, for records and streaks: each local day's active minutes, peak and agents' working ms; the record and
    // when; and the longest stretch you were active.
    days: Vec<Day>,
    record: Option<(i64, i64)>,
    longest: Option<(i64, i64)>,
}

/// What's recorded since `from` (ms), plus the all-time figures. Empty when nothing was ever recorded.
#[tauri::command]
pub async fn activity_stats(from: i64, app: AppHandle) -> Res<Stats> {
    blocking(move || {
        let a = app.state::<Activity>();
        {
            let mut r = a.rec.lock().unwrap();
            if r.db.is_some() {
                let now = now_ms();
                r.flush(now)?; // the minute so far, and open spans up to now
            }
        }
        let path = db_path(&app)?;
        if !path.exists() {
            return Ok(Stats { spans: vec![], minutes: vec![], days: vec![], record: None, longest: None });
        }
        let db = open_db(&path)?;
        stats(&db, from)
    })
    .await
}

fn stats(db: &Connection, from: i64) -> Res<Stats> {
    let mut q = db.prepare("SELECT kind, tab, key, dir, start, end FROM spans WHERE end >= ?1 ORDER BY start").map_err(err)?;
    let spans = q
        .query_map([from], |r| Ok(Span { kind: r.get(0)?, tab: r.get(1)?, key: r.get(2)?, dir: r.get(3)?, start: r.get(4)?, end: r.get(5)? }))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    let mut q = db.prepare("SELECT minute, keys, active, peak FROM minutes WHERE minute >= ?1 ORDER BY minute").map_err(err)?;
    let minutes = q
        .query_map([from], |r| Ok(Minute { minute: r.get(0)?, keys: r.get(1)?, active: r.get(2)?, peak: r.get(3)? }))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    let mut days = std::collections::BTreeMap::<String, Day>::new();
    let mut q = db.prepare("SELECT date(minute / 1000, 'unixepoch', 'localtime') AS d, SUM(active), MAX(peak) FROM minutes GROUP BY d").map_err(err)?;
    for r in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))).map_err(err)? {
        let (day, active, peak) = r.map_err(err)?;
        days.insert(day.clone(), Day { day, active, peak, agent: 0 });
    }
    // An agent's stretch counts on the day it started.
    let mut q = db
        .prepare("SELECT date(start / 1000, 'unixepoch', 'localtime') AS d, SUM(end - start) FROM spans WHERE kind = 'agent' GROUP BY d")
        .map_err(err)?;
    for r in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?))).map_err(err)? {
        let (day, ms) = r.map_err(err)?;
        days.entry(day.clone()).or_insert_with(|| Day { day, ..Default::default() }).agent = ms;
    }
    let days = days.into_values().collect();
    let record = db
        .query_row("SELECT peak, minute FROM minutes WHERE peak > 0 ORDER BY peak DESC, minute LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(err)?;
    let longest = db
        .query_row("SELECT start, end FROM spans WHERE kind = 'present' ORDER BY end - start DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(err)?;
    Ok(Stats { spans, minutes, days, record, longest })
}

/// Delete everything recorded. Recording goes on if it's on.
#[tauri::command]
pub async fn activity_clear(app: AppHandle) -> Res<()> {
    blocking(move || {
        let a = app.state::<Activity>();
        let mut r = a.rec.lock().unwrap();
        r.open.clear(); // the next poll reopens what's still going (focus included) from now
        (r.record, r.keys, r.active, r.peak) = (0, 0, false, 0);
        r.not_before = now_ms();
        let path = db_path(&app)?;
        match &r.db {
            Some(db) => db.execute_batch("DELETE FROM spans; DELETE FROM minutes;").map_err(err),
            None if path.exists() => open_db(&path)?.execute_batch("DELETE FROM spans; DELETE FROM minutes;").map_err(err),
            None => Ok(()),
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec() -> Rec {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        Rec { db: Some(db), ..Default::default() }
    }
    fn shell<'a>(id: &'a str, busy: bool, asking: bool) -> Seen<'a> {
        Seen { id, agent: Some("claude"), busy, asking, cwd: "/repo" }
    }
    fn spans(r: &Rec) -> Vec<(String, i64, i64)> {
        let db = r.db.as_ref().unwrap();
        let mut q = db.prepare("SELECT kind, start, end FROM spans ORDER BY id").unwrap();
        q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?))).unwrap().map(Result::unwrap).collect()
    }
    const T: i64 = 1_800_000_000_000; // on a minute boundary

    #[test]
    fn agents_working_and_waiting_become_spans_and_the_record_counts_them_at_once() {
        let mut r = rec();
        let none = Input::default();
        assert_eq!(r.poll(T, &[shell("a", true, false)], none).unwrap(), None); // one agent: no record toast
        assert_eq!(r.poll(T + 1000, &[shell("a", true, false), shell("b", true, false)], none).unwrap(), Some(2));
        assert_eq!(r.poll(T + 2000, &[shell("a", false, true), shell("b", true, false)], none).unwrap(), None);
        r.poll(T + 3000, &[shell("b", false, false)], none).unwrap(); // a's shell is gone, b stopped
        assert_eq!(
            spans(&r),
            vec![("agent".into(), T, T + 2000), ("agent".into(), T + 1000, T + 3000), ("asking".into(), T + 2000, T + 3000)]
        );
        r.flush(T + MINUTE).unwrap();
        let peak: i64 = r.db.as_ref().unwrap().query_row("SELECT peak FROM minutes WHERE minute = ?1", [T], |x| x.get(0)).unwrap();
        assert_eq!(peak, 2);
    }

    #[test]
    fn you_are_present_from_your_first_input_until_five_quiet_minutes_and_a_sleep_ends_every_span() {
        let mut r = rec();
        let typed = Input { last: T + 500, since: T + 100, keys: 3 };
        r.poll(T + 1000, &[shell("a", true, false)], typed).unwrap();
        for m in 1..=5 {
            r.poll(T + 1000 + m * MINUTE, &[shell("a", true, false)], Input { keys: 0, ..typed }).unwrap(); // the last one is IDLE on
        }
        r.poll(T + 1000 + IDLE + GAP + 1, &[shell("a", true, false)], Input { keys: 0, ..typed }).unwrap(); // woke up
        assert_eq!(
            spans(&r),
            vec![("agent".into(), T + 1000, T + 1000 + IDLE), ("present".into(), T + 100, T + 500), ("agent".into(), T + 1000 + IDLE + GAP + 1, T + 1000 + IDLE + GAP + 1)]
        );
        let s = stats(r.db.as_ref().unwrap(), 0).unwrap();
        assert_eq!(s.longest, Some((T + 100, T + 500)));
        assert_eq!(s.minutes[0].keys, 3);
        assert_eq!(s.days.iter().map(|d| d.agent).sum::<i64>(), IDLE);
    }

    #[test]
    fn a_sleep_soon_after_typing_is_not_presence_and_the_folder_in_front_comes_back_after_it() {
        let mut r = rec();
        r.focus = Some("/repo".into());
        r.poll(T + 30_000, &[], Input { last: T, since: T, keys: 1 }).unwrap(); // typed at T, lid shut after this poll
        let woke = T + 180_000;
        r.poll(woke, &[], Input { last: woke, since: T, keys: 1 }).unwrap(); // under IDLE since T, so `since` stayed T
        assert_eq!(
            spans(&r),
            vec![("focus".into(), T + 30_000, T + 30_000), ("present".into(), T, T + 30_000), ("focus".into(), woke, woke), ("present".into(), woke, woke)]
        );
    }

    #[test]
    fn old_data_is_pruned_hourly_while_recording() {
        let mut r = rec();
        r.keep_days = 30;
        let day = 86_400_000;
        let db = r.db.as_ref().unwrap();
        db.execute("INSERT INTO minutes (minute, keys, active, peak) VALUES (?1, 1, 1, 0)", [T - 31 * day]).unwrap();
        r.pruned = T;
        r.poll(T + HOUR - 1, &[], Input::default()).unwrap();
        let count = |r: &Rec| r.db.as_ref().unwrap().query_row("SELECT COUNT(*) FROM minutes", [], |x| x.get::<_, i64>(0)).unwrap();
        assert_eq!(count(&r), 1);
        r.poll(T + HOUR, &[], Input::default()).unwrap();
        assert_eq!(count(&r), 0);
    }
}
