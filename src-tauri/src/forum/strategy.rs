//! Strategy: a board per workspace whose cards are git worktrees, and whose columns each have an agent with a prompt.
//! Moving a card to a column starts that column's agent in its worktree; the agent reports back with `pretorium stage`.
//! Kept here: the board's columns, which worktrees are on it, and each visit to a column (a stage). What git and the
//! terminals can say (a card's size, whether its agent is working) is read from them each time.
//!
//! An agent's notes and its report are files in `.pretorium/strategy` of the checkout it starts in: inside the worktree,
//! where a sandboxed agent may write. Each note is copied here when its stage ends, because the worktree goes in the end.
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

use super::{change, gitops, local, store, Forum, StartRun};
use crate::{err, Res};

pub const FILE: &str = "stage.json";
const NOTE_MAX: u64 = 256 * 1024;
const SUMMARY_MAX: usize = 300;
/// What an agent can be, by the command that starts it (as `runs.agent` has it).
const AGENTS: [&str; 6] = ["claude", "codex", "agy", "grok", "opencode", "muse"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub pos: i64,
    pub name: String,
    pub agent: String,
    pub prompt: String,
    pub ask: String,
    pub note: String,
    pub back_to: Option<i64>,
    pub delivers: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    pub id: i64,
    pub card_id: i64,
    pub column_id: Option<i64>,
    pub column_name: String,
    pub note_file: String,
    pub agent: String,
    pub input: String,
    pub prompt: String,
    pub dir: String,
    pub shell_id: Option<String>,
    pub run_id: Option<i64>,
    pub state: String,
    pub summary: String,
    pub note: String,
    pub created_at: i64,
    pub reported_at: Option<i64>,
    pub run: Option<store::Run>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: i64,
    pub repo: String,
    pub worktree: String,
    pub branch: String,
    pub tip: String,
    pub title: String,
    pub brief: String,
    pub column_id: Option<i64>,
    pub moved_at: i64,
    pub merged_sha: Option<String>,
    pub delivered_at: Option<i64>,
    pub created_at: i64,
    pub stages: Vec<Stage>, // oldest first
    pub ahead: i64,         // commits main doesn't have, as of this look
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub columns: Vec<Column>,
    pub cards: Vec<Card>,
    pub delivered: Vec<Card>,           // latest first
    pub mains: BTreeMap<String, Main>, // each repo's branch work merges into, by its main checkout
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Main {
    pub branch: String,
    pub tip: String,
}

/// The file an agent's stage is described in, and reported through (`pretorium stage`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageFile {
    pub stage: i64,
    pub column: String,
    pub note: String,
    pub repo: String,
    pub worktree: String,
    pub branch: String,
    pub target: String,
    pub state: String, // started, done or problem
    #[serde(default)]
    pub summary: String,
}

// ---- the files ----

/// `.pretorium/strategy` in checkout `dir`. Refused when either is a symlink: a repo could ship one, to point what the
/// app writes somewhere else.
pub fn folder(dir: &Path) -> Res<PathBuf> {
    let root = dir.join(local::DIR);
    for p in [root.clone(), root.join("strategy")] {
        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("{} is a link: Strategy won't write through it", p.display()));
        }
    }
    Ok(root.join("strategy"))
}

/// The stage described in checkout `dir`, if there's a readable one.
pub fn read_stage(dir: &Path) -> Option<StageFile> {
    let path = folder(dir).ok()?.join(FILE);
    if std::fs::metadata(&path).ok()?.len() > 64 * 1024 {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Whole or not at all: an agent may read it at any moment.
fn write_atomic(path: &Path, text: &str) -> Res<()> {
    std::fs::create_dir_all(path.parent().ok_or("no folder")?).map_err(err)?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

pub fn write_stage(dir: &Path, s: &StageFile) -> Res<()> {
    write_atomic(&folder(dir)?.join(FILE), &format!("{:#}\n", serde_json::to_value(s).map_err(err)?))
}

/// What an agent wrote in `note` in checkout `dir`, cut at NOTE_MAX; "" if there's none.
pub fn read_note(dir: &Path, note: &str) -> String {
    let Ok(dir) = folder(dir) else { return String::new() };
    if !valid_note(note) || std::fs::symlink_metadata(dir.join(note)).is_ok_and(|m| !m.is_file()) {
        return String::new();
    }
    let Ok(f) = std::fs::File::open(dir.join(note)) else { return String::new() };
    let mut text = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::Read::take(f, NOTE_MAX), &mut text);
    text
}

/// A note's file name: plain, in the strategy folder, and not the brief.
pub fn valid_note(name: &str) -> bool {
    name.len() <= 64 && name != "brief.md" && name.strip_suffix(".md").is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
}

pub fn cap_summary(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(SUMMARY_MAX).collect()
}

/// The command an agent reports with. A dev build names itself: the `pretorium` first on PATH is the installed app's.
fn cli() -> String {
    match crate::CLI_BIN.get() {
        Some(bin) if cfg!(debug_assertions) => format!("\"{}\"", bin.join("pretorium").display()),
        _ => "pretorium".into(),
    }
}

/// What every prompt ends with, whatever its column says: how to hand the work on.
fn fixed_text(stage: i64, note: &str) -> String {
    let pretorium = cli();
    format!(
        "---\nWhen you're done, write what you did, and what the next step needs to know, to `.pretorium/strategy/{note}`. Then run:\n\n    \
         {pretorium} stage done {stage} \"one line on how it went\"\n\nIf it can't be done as asked, write why in the same file and run \
         `{pretorium} stage problem {stage} \"what's wrong\"` instead. Notes from earlier steps are in `.pretorium/strategy/`."
    )
}

/// What a delivery's prompt adds, before the usual end: the steps its agent takes, and what it must never do. It works
/// from the main checkout, where the merge happens; the work is in the worktree.
fn delivery_text(f: &StageFile, how: &str) -> String {
    let (wt, branch, main) = (&f.worktree, &f.branch, &f.target);
    let merge = if how == "squash" {
        format!("`git merge --squash {branch}`, then commit it with a message that sums up the work")
    } else {
        format!("`git merge --no-ff {branch}`")
    };
    format!(
        "---\nYou're delivering {branch} into {main}. You're in the main checkout, on {main}; the work is in the worktree `{wt}`.\n\n\
         1. In the worktree, merge {main} into {branch}. Resolve any conflicts, keeping what both sides meant, run the project's \
         checks there, and commit.\n\
         2. Tell me what will be merged, and ask me before you merge. Wait for my yes.\n\
         3. Here in the main checkout, merge it: {merge}.\n\
         4. Run `{} stage clean {}`: it checks {main} has all the work, keeps the worktree's local files (such as `.env`), and \
         removes the worktree and {branch}.\n\n\
         Never push, stash, force, `reset --hard`, `checkout --` or `git clean`: the main checkout may have my own work in it. If \
         {main} has changes you didn't make, stop and ask me.",
        cli(),
        f.stage
    )
}

// ---- the defaults ----

fn defaults() -> Vec<Column> {
    let col = |name: &str, agent: &str, note: &str, ask: &str, prompt: &str| Column {
        id: 0,
        pos: 0,
        name: name.into(),
        agent: agent.into(),
        prompt: prompt.into(),
        ask: ask.into(),
        note: note.into(),
        back_to: None,
        delivers: false,
    };
    vec![
        col("Design", "claude", "design.md", "What do you want to build?",
            "You are the designer for {branch}.\n\n{handoff}\n\n{input}\n\nRead the screens and styles it touches first. Make UI mockups or a short design doc, and list acceptance criteria someone can test. Don't write feature code. Ask me when a choice is mine to make."),
        col("Implementation", "codex", "implementation.md", "Anything to add to the design?",
            "Build what was designed for {branch}.\n\n{handoff}\n\nWrite a plan first, then carry it out. Commit as you go. Don't merge or push.\n\n{input}"),
        col("Review", "claude", "review.md", "Anything the reviewer should look at first?",
            "Review everything {branch} changes against {main}.\n\n{handoff}\n\nRate each problem, from the most severe and relevant to the least. Then fix the most severe ones and commit. List what you left alone, and why.\n\n{input}"),
        col("QA", "claude", "qa.md", "Anything to test beyond the acceptance criteria?",
            "Test {branch} end to end in the running app.\n\n{handoff}\n\nGo through every acceptance criterion and record pass or fail, with evidence. Don't fix anything yourself.\n\n{input}"),
        Column { delivers: true, ..col("Delivery", "claude", "delivery.md", "Anything to know before it merges?", "Deliver {branch} into {main}.\n\n{handoff}\n\n{input}") },
    ]
}

// ---- the records ----

const COLUMN: &str = "id, pos, name, agent, prompt, ask, note, back_to, delivers";
fn column(r: &Row) -> rusqlite::Result<Column> {
    Ok(Column { id: r.get(0)?, pos: r.get(1)?, name: r.get(2)?, agent: r.get(3)?, prompt: r.get(4)?, ask: r.get(5)?, note: r.get(6)?, back_to: r.get(7)?, delivers: r.get(8)? })
}

const CARD: &str = "id, repo, worktree, branch, tip, title, brief, column_id, moved_at, merged_sha, delivered_at, created_at";
fn card(r: &Row) -> rusqlite::Result<Card> {
    Ok(Card {
        id: r.get(0)?,
        repo: r.get(1)?,
        worktree: r.get(2)?,
        branch: r.get(3)?,
        tip: r.get(4)?,
        title: r.get(5)?,
        brief: r.get(6)?,
        column_id: r.get(7)?,
        moved_at: r.get(8)?,
        merged_sha: r.get(9)?,
        delivered_at: r.get(10)?,
        created_at: r.get(11)?,
        stages: vec![],
        ahead: 0,
    })
}

const STAGE: &str = "id, card_id, column_id, column_name, note_file, agent, input, prompt, dir, shell_id, run_id, state, summary, note, created_at, reported_at";
fn stage(r: &Row) -> rusqlite::Result<Stage> {
    Ok(Stage {
        id: r.get(0)?,
        card_id: r.get(1)?,
        column_id: r.get(2)?,
        column_name: r.get(3)?,
        note_file: r.get(4)?,
        agent: r.get(5)?,
        input: r.get(6)?,
        prompt: r.get(7)?,
        dir: r.get(8)?,
        shell_id: r.get(9)?,
        run_id: r.get(10)?,
        state: r.get(11)?,
        summary: r.get(12)?,
        note: r.get(13)?,
        created_at: r.get(14)?,
        reported_at: r.get(15)?,
        run: None,
    })
}

fn all<T>(c: &Connection, sql: &str, args: impl rusqlite::Params, f: fn(&Row) -> rusqlite::Result<T>) -> Res<Vec<T>> {
    let mut q = c.prepare(sql).map_err(err)?;
    let rows = q.query_map(args, f).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

fn columns(c: &Connection, board: &str) -> Res<Vec<Column>> {
    all(c, &format!("SELECT {COLUMN} FROM strategy_columns WHERE board = ?1 ORDER BY pos, id"), [board], column)
}

fn column_get(c: &Connection, board: &str, id: i64) -> Res<Column> {
    c.query_row(&format!("SELECT {COLUMN} FROM strategy_columns WHERE board = ?1 AND id = ?2"), params![board, id], column)
        .optional()
        .map_err(err)?
        .ok_or_else(|| "That column isn't on this board any more".into())
}

fn with_stages(c: &Connection, mut card: Card) -> Res<Card> {
    card.stages = all(c, &format!("SELECT {STAGE} FROM strategy_stages WHERE card_id = ?1 ORDER BY id"), [card.id], stage)?;
    for s in &mut card.stages {
        s.run = s.run_id.map(|id| store::run_get(c, id)).transpose()?.flatten();
    }
    Ok(card)
}

fn card_get(c: &Connection, board: &str, id: i64) -> Res<Card> {
    let found = c.query_row(&format!("SELECT {CARD} FROM strategy_cards WHERE board = ?1 AND id = ?2 AND delivered_at IS NULL"), params![board, id], card).optional().map_err(err)?;
    with_stages(c, found.ok_or("That card isn't on this board any more")?)
}

/// Give a board its first columns, the first time it's asked for. Removing the last column is refused, so a board with
/// none has never had any.
fn seed(c: &Connection, board: &str) -> Res<()> {
    if c.query_row("SELECT 1 FROM strategy_columns WHERE board = ?1 LIMIT 1", [board], |_| Ok(())).optional().map_err(err)?.is_some() {
        return Ok(());
    }
    let ids = defaults()
        .iter()
        .enumerate()
        .map(|(i, k)| {
            c.query_row(
                "INSERT INTO strategy_columns (board, pos, name, agent, prompt, ask, note, delivers) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) RETURNING id",
                params![board, i as i64, k.name, k.agent, k.prompt, k.ask, k.note, k.delivers],
                |r| r.get::<_, i64>(0),
            )
            .map_err(err)
        })
        .collect::<Res<Vec<i64>>>()?;
    // What Review, QA and Delivery find goes back to Implementation
    c.execute("UPDATE strategy_columns SET back_to = ?1 WHERE id IN (?2, ?3, ?4)", params![ids[1], ids[2], ids[3], ids[4]]).map_err(err)?;
    Ok(())
}

fn load(c: &Connection, board: &str) -> Res<Board> {
    let live = all(c, &format!("SELECT {CARD} FROM strategy_cards WHERE board = ?1 AND delivered_at IS NULL ORDER BY moved_at DESC, id DESC"), [board], card)?;
    // A card whose worktree went without its work reaching main left the board: its record stays, out of sight
    let done = all(c, &format!("SELECT {CARD} FROM strategy_cards WHERE board = ?1 AND delivered_at IS NOT NULL AND merged_sha IS NOT NULL ORDER BY delivered_at DESC LIMIT 30"), [board], card)?;
    Ok(Board {
        columns: columns(c, board)?,
        cards: live.into_iter().map(|k| with_stages(c, k)).collect::<Res<_>>()?,
        delivered: done.into_iter().map(|k| with_stages(c, k)).collect::<Res<_>>()?,
        mains: BTreeMap::new(),
    })
}

// ---- what a window asks ----

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub board: String,
    pub repo: String,
    pub worktree: String,
    pub title: String,
    pub column: Option<i64>, // none: back to the shelf
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewWorktree {
    pub repo: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartStage {
    pub board: String,
    pub card: Option<i64>,
    pub new: Option<NewWorktree>, // instead of a card: a worktree made for it
    pub column: i64,
    pub agent: String,
    pub shell_id: String,
    #[serde(default)]
    pub input: String,
    pub prompt: String,
    #[serde(default)]
    pub queue: bool, // start once the agent there now is done
}

/// The card a shell's agent works on, for a notice that opens it.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShellCard {
    pub board: String,
    pub card: i64,
    pub title: String,
    pub column: String,
    pub agent: String,
    pub dir: String,
}

/// A start waiting for the agent before it, on any board, and how that one's step stands.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queued {
    pub board: String,
    pub stage: i64,
    pub agent: String,
    pub before_state: Option<String>,
    pub before_shell: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StageStarted {
    pub card: Card,
    pub stage: Stage,
    pub prompt_path: Option<String>, // none when it was only queued
    pub prompt: String,              // all of it, the text Pretorium adds included: OpenCode's is pasted in
    pub setup: bool,                 // the repo's setup command should run first: no agent has got going on this card yet
    pub add_dir: Option<String>,     // a folder beyond the one it starts in that the agent works in: a delivery's worktree
}

/// What must hold before a card is delivered, each in words whether it does or not; and what the agent will deal with.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryCheck {
    pub rows: Vec<CheckRow>,
    pub conflicts: Vec<String>, // files the merge from main will conflict in: the agent resolves them
    pub tip: String,
    pub target: String,
}

#[derive(Debug, Serialize)]
pub struct CheckRow {
    pub ok: bool,
    pub text: String,
}

/// The current branch of checkout `dir`; refused when it's on none.
/// `wt`'s tip, and how many commits it has that `main` doesn't; None when git can't say (the worktree went).
fn ahead_of(repo: &str, wt: &str, main: &str) -> Option<(String, i64)> {
    let git = |dir: &str, args: &[&str]| crate::git_sync(dir, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>()).map(|o| o.trim().to_string());
    let tip = git(wt, &["rev-parse", "HEAD"]).ok()?;
    let n = git(repo, &["rev-list", "--count", &format!("{main}..{tip}")]).ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    Some((tip, n))
}

fn branch_at(dir: &str) -> Res<String> {
    let b = crate::git_sync(dir, &["branch".into(), "--show-current".into()])?.trim().to_string();
    if b.is_empty() {
        return Err(format!("{dir} isn't on a branch"));
    }
    Ok(b)
}

impl Forum {
    /// A board, with its first columns if it never had any, and whatever its agents have reported since the last look.
    pub fn strategy_board(&self, board: &str, now: i64) -> Res<Board> {
        self.collect(now)?;
        let (mains, ahead) = self.sweep(board, now)?;
        let mut b = self.db(|c| {
            seed(c, board)?;
            load(c, board)
        })?;
        for k in &mut b.cards {
            k.ahead = ahead.get(&k.id).copied().unwrap_or(0);
        }
        b.mains = mains;
        Ok(b)
    }

    /// What git says of a board's cards now: each repo's main tip, and each card's commits ahead of it. A card whose
    /// worktree is gone is settled: delivered if main has its work, else off the board. Nothing is decided for a repo git
    /// can't list, and a worktree mid-rebase (no branch) is still there.
    fn sweep(&self, board: &str, now: i64) -> Res<(BTreeMap<String, Main>, BTreeMap<i64, i64>)> {
        let cards = self.db(|c| all(c, &format!("SELECT {CARD} FROM strategy_cards WHERE board = ?1 AND delivered_at IS NULL"), [board], card))?;
        let git = |dir: &str, args: &[&str]| crate::git_sync(dir, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>()).map(|o| o.trim().to_string());
        let (mut mains, mut ahead) = (BTreeMap::new(), BTreeMap::new());
        for repo in cards.iter().map(|k| k.repo.as_str()).collect::<BTreeSet<_>>() {
            let Ok(listed) = git(repo, &["worktree", "list", "--porcelain"]) else { continue };
            let base = local::default_base(Path::new(repo));
            let main_tip = git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{base}")]).unwrap_or_default();
            mains.insert(repo.to_string(), Main { branch: base.clone(), tip: main_tip.clone() });
            for k in cards.iter().filter(|k| k.repo == repo) {
                // git prints paths resolved: a folder opened through a link must still match
                let real = std::fs::canonicalize(&k.worktree).ok();
                let here = |p: &str| p == k.worktree || real.as_deref().is_some_and(|r| std::fs::canonicalize(p).ok().as_deref() == Some(r));
                if listed.lines().filter_map(|l| l.strip_prefix("worktree ")).any(here) {
                    let Some((tip, n)) = ahead_of(repo, &k.worktree, &main_tip) else { continue };
                    ahead.insert(k.id, n);
                    let branch = git(&k.worktree, &["branch", "--show-current"]).unwrap_or_default();
                    // The last tip with work main didn't have: a worktree that goes with none wasn't delivered, and one whose
                    // work was merged meanwhile was, by that tip
                    let tip = if n > 0 { tip } else { k.tip.clone() };
                    if tip != k.tip || (!branch.is_empty() && branch != k.branch) {
                        let branch = if branch.is_empty() { k.branch.clone() } else { branch };
                        self.db(|c| c.execute("UPDATE strategy_cards SET tip = ?2, branch = ?3 WHERE id = ?1", params![k.id, tip, branch]).map_err(err))?;
                    }
                } else {
                    let delivered = !k.tip.is_empty() && !main_tip.is_empty() && gitops::is_in(repo, &base, &k.tip).unwrap_or(false);
                    self.db(|c| {
                        c.execute("UPDATE strategy_cards SET delivered_at = ?2, merged_sha = ?3 WHERE id = ?1", params![k.id, now, delivered.then_some(&main_tip)]).map_err(err)?;
                        c.execute("DELETE FROM strategy_stages WHERE card_id = ?1 AND state = 'queued'", [k.id]).map_err(err)
                    })?;
                }
            }
        }
        Ok((mains, ahead))
    }

    /// Put a worktree in a column (or back on the shelf) without starting anything. A card waiting to start there stops waiting.
    pub fn strategy_place(&self, p: &Place, now: i64) -> Res<Card> {
        let (wt, main) = (p.worktree.trim_end_matches('/'), p.repo.trim_end_matches('/'));
        let list = gitops::worktrees(main)?;
        if list.first().is_some_and(|(path, _)| path == wt) || wt == main {
            return Err("The main checkout can't go on the board: only worktrees can".into());
        }
        let branch = list.into_iter().find(|(path, _)| path == wt).map(|(_, b)| b).ok_or_else(|| format!("{wt} isn't a worktree of {main} on a branch"))?;
        self.db(|c| {
            if let Some(col) = p.column {
                column_get(c, &p.board, col)?;
            }
            let id: i64 = c
                .query_row(
                    "INSERT INTO strategy_cards (board, repo, worktree, branch, title, column_id, moved_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
                     ON CONFLICT (board, worktree) WHERE delivered_at IS NULL DO UPDATE SET column_id = ?6, moved_at = ?7, branch = ?4 RETURNING id",
                    params![p.board, main, wt, branch, p.title.trim(), p.column, now],
                    |r| r.get(0),
                )
                .map_err(err)?;
            c.execute("DELETE FROM strategy_stages WHERE card_id = ?1 AND state = 'queued'", [id]).map_err(err)?;
            card_get(c, &p.board, id)
        })
    }

    /// A worktree made for a new card, from the repo's main branch, put in `column` without starting anything.
    pub fn strategy_create(&self, board: &str, n: &NewWorktree, column: Option<i64>, now: i64) -> Res<Card> {
        if let Some(col) = column {
            self.db(|c| column_get(c, board, col))?;
        }
        let lock = self.repo_lock(&n.repo);
        let _one_at_a_time = lock.lock().unwrap();
        self.new_card(board, n, column, now)
    }

    fn new_card(&self, board: &str, n: &NewWorktree, column: Option<i64>, now: i64) -> Res<Card> {
        if n.name.trim().is_empty() {
            return Err("Name the worktree first".into());
        }
        let base = local::default_base(Path::new(&n.repo));
        let (branch, path) = new_worktree_name(&n.repo, &n.name);
        gitops::ensure_worktree(&n.repo, &branch, &path, &base)?;
        self.db(|c| {
            let id: i64 = c
                .query_row(
                    "INSERT INTO strategy_cards (board, repo, worktree, branch, title, column_id, moved_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7) RETURNING id",
                    params![board, n.repo, path, branch, n.name.trim(), column, now],
                    |r| r.get(0),
                )
                .map_err(err)?;
            card_get(c, board, id)
        })
    }

    /// Start a column's agent on a card: see `start_locked`.
    pub fn strategy_start(&self, req: &StartStage, end_shell: &dyn Fn(&str), now: i64) -> Res<StageStarted> {
        let repo = match (&req.new, req.card) {
            (Some(n), _) => n.repo.clone(),
            (None, Some(id)) => self.db(|c| card_get(c, &req.board, id))?.repo,
            (None, None) => return Err("Start on which card?".into()),
        };
        let lock = self.repo_lock(&repo);
        let _one_at_a_time = lock.lock().unwrap();
        self.start_locked(req, &repo, end_shell, now)
    }

    /// The card whose current step's agent is in `shell`, if any (an earlier step's shell is its no more).
    pub fn strategy_card_of_shell(&self, shell: &str) -> Res<Option<ShellCard>> {
        self.db(|c| {
            c.query_row(
                "SELECT k.board, k.id, k.title, s.column_name, s.agent, s.dir FROM strategy_stages s JOIN strategy_cards k ON k.id = s.card_id
                 WHERE s.shell_id = ?1 AND s.id = (SELECT MAX(p.id) FROM strategy_stages p WHERE p.card_id = k.id AND p.state != 'queued')",
                [shell],
                |r| Ok(ShellCard { board: r.get(0)?, card: r.get(1)?, title: r.get(2)?, column: r.get(3)?, agent: r.get(4)?, dir: r.get(5)? }),
            )
            .optional()
            .map_err(err)
        })
    }

    /// Every board's starts waiting for their turn: each window looks, so whichever is open starts one when it's due.
    pub fn strategy_queued(&self) -> Res<Vec<Queued>> {
        self.db(|c| {
            let mut q = c
                .prepare(
                    "SELECT k.board, q.id, q.agent,
                        (SELECT p.state FROM strategy_stages p WHERE p.card_id = k.id AND p.state != 'queued' ORDER BY p.id DESC LIMIT 1),
                        (SELECT p.shell_id FROM strategy_stages p WHERE p.card_id = k.id AND p.state != 'queued' ORDER BY p.id DESC LIMIT 1)
                     FROM strategy_stages q JOIN strategy_cards k ON k.id = q.card_id WHERE q.state = 'queued' AND q.summary = '' AND k.delivered_at IS NULL",
                )
                .map_err(err)?;
            let rows = q.query_map([], |r| Ok(Queued { board: r.get(0)?, stage: r.get(1)?, agent: r.get(2)?, before_state: r.get(3)?, before_shell: r.get(4)? })).map_err(err)?;
            rows.collect::<Result<_, _>>().map_err(err)
        })
    }

    /// Start the stage that was queued as `stage`, if it still is: whichever window asks first gets it; None for the rest.
    pub fn strategy_start_queued(&self, board: &str, stage_id: i64, end_shell: &dyn Fn(&str), now: i64) -> Res<Option<StageStarted>> {
        let Some(q) = self.db(|c| c.query_row(&format!("SELECT {STAGE} FROM strategy_stages WHERE id = ?1 AND state = 'queued'"), [stage_id], stage).optional().map_err(err))? else {
            return Ok(None);
        };
        let card = self.db(|c| card_get(c, board, q.card_id))?;
        let lock = self.repo_lock(&card.repo);
        let _one_at_a_time = lock.lock().unwrap();
        // Read again under the lock: another window may have got here first
        let still = self.db(|c| c.query_row("SELECT 1 FROM strategy_stages WHERE id = ?1 AND state = 'queued'", [stage_id], |_| Ok(())).optional().map_err(err))?;
        if still.is_none() {
            return Ok(None);
        }
        let started = q.column_id.ok_or_else(|| "Its column was removed".to_string()).and_then(|column| {
            let req = StartStage {
                board: board.into(),
                card: Some(card.id),
                new: None,
                column,
                agent: q.agent.clone(),
                shell_id: q.shell_id.clone().unwrap_or_default(),
                input: q.input.clone(),
                prompt: q.prompt.clone(),
                queue: false,
            };
            // It replaces the queued stage (see start_locked)
            self.start_locked(&req, &card.repo, end_shell, now)
        });
        // Refused (a delivery's checks, say): the card says why, and it waits for you, not for another try
        if let Err(e) = &started {
            self.db(|c| c.execute("UPDATE strategy_stages SET summary = ?2 WHERE id = ?1 AND state = 'queued'", params![stage_id, e]).map_err(err))?;
        }
        started.map(Some)
    }

    /// Whether `card` can be delivered now. Its agent merges in the main checkout, so that must be on the branch work merges
    /// into with nothing of yours uncommitted, and be no other delivery's; and the worktree must have commits, all committed.
    pub fn strategy_delivery_check(&self, board: &str, card: i64) -> Res<DeliveryCheck> {
        self.delivery_check(&self.db(|c| card_get(c, board, card))?)
    }

    fn delivery_check(&self, card: &Card) -> Res<DeliveryCheck> {
        let (repo, wt) = (card.repo.as_str(), card.worktree.as_str());
        let base = local::default_base(Path::new(repo));
        let git = |dir: &str, args: &[&str]| crate::git_sync(dir, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>()).map(|o| o.trim().to_string());
        let mut rows = Vec::new();
        let row = |ok: bool, yes: String, no: String| CheckRow { ok, text: if ok { yes } else { no } };

        let on = branch_at(repo).unwrap_or_default();
        let changed = git(repo, &["status", "--porcelain", "--untracked-files=no"])?;
        rows.push(if on != base {
            row(false, String::new(), format!("The main checkout is on {}, not {base}. Switch it back first: the merge happens there.", if on.is_empty() { "no branch" } else { &on }))
        } else {
            row(changed.is_empty(), format!("The main checkout is on {base}, with nothing uncommitted"), "The main checkout has uncommitted changes. Commit or stash them first: the merge happens there.".into())
        });

        let tip = git(wt, &["rev-parse", "HEAD"])?;
        let ahead: i64 = git(repo, &["rev-list", "--count", &format!("{base}..{tip}")])?.parse().unwrap_or(0);
        let loose = git(wt, &["status", "--porcelain"])?.lines().count();
        rows.push(match (ahead, loose) {
            (_, n) if n > 0 => row(false, String::new(), format!("{} has {n} uncommitted file{}. Commit {} first, or {} be left behind.", card.branch, if n == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" }, if n == 1 { "it would" } else { "they would" })),
            (0, _) => row(false, String::new(), format!("Nothing to deliver: {} has no commits {base} doesn't.", card.branch)),
            (n, _) => row(true, format!("{} has {n} commit{} for {base}, all committed", card.branch, if n == 1 { "" } else { "s" }), String::new()),
        });

        let other: Option<String> = self.db(|c| {
            c.query_row(
                "SELECT k.title FROM strategy_stages s JOIN strategy_cards k ON k.id = s.card_id JOIN runs r ON r.id = s.run_id
                 WHERE s.dir = ?1 AND s.card_id != ?2 AND k.delivered_at IS NULL AND r.ended_at IS NULL LIMIT 1",
                params![repo, card.id],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)
        })?;
        let name = Path::new(repo).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        rows.push(match other {
            Some(t) => row(false, String::new(), format!("{t} is being delivered in {name}. One at a time: both merge in the main checkout.")),
            None => row(true, format!("No other delivery going in {name}"), String::new()),
        });

        let conflicts = gitops::mergeable(repo, &base, &tip).map(|m| m.conflicts).unwrap_or_default();
        Ok(DeliveryCheck { rows, conflicts, tip, target: base })
    }

    /// Everything that can refuse is checked first, so that a refusal leaves the agent already there alone. Then the card's
    /// last agent is ended (two must not edit the same files) and what it reported is kept, the files are written, and a
    /// run is recorded. Typing the agent's command into the shell is the window's.
    fn start_locked(&self, req: &StartStage, repo: &str, end_shell: &dyn Fn(&str), now: i64) -> Res<StageStarted> {
        let col = self.db(|c| column_get(c, &req.board, req.column))?;
        if !AGENTS.contains(&req.agent.as_str()) {
            return Err(format!("Pretorium doesn't know how to start {}", req.agent));
        }
        if !valid_note(&col.note) {
            return Err(format!("{} has no note file for its agent to write: set one in its settings", col.name));
        }
        let base = local::default_base(Path::new(repo));
        // The card, or a worktree made for a new one
        let mut card = match (&req.new, req.card) {
            (Some(n), _) => self.new_card(&req.board, n, Some(req.column), now)?,
            (None, Some(id)) => self.db(|c| card_get(c, &req.board, id))?,
            (None, None) => return Err("Start on which card?".into()),
        };
        if !Path::new(&card.worktree).is_dir() {
            return Err(format!("{} isn't there any more", card.worktree));
        }
        let branch = branch_at(&card.worktree)?;
        if branch == base {
            return Err(format!("{} is on {base}, the branch work merges into: an agent needs a branch of its own", card.worktree));
        }
        local::exclude(Path::new(repo))?;
        if !local::excluded(Path::new(repo)) {
            return Err(format!("Couldn't keep .pretorium out of git in {repo}: its notes would be committed"));
        }
        // A delivery's agent starts in the main checkout, where it merges; the rest in the worktree
        if col.delivers && !req.queue {
            let chk = self.delivery_check(&card)?;
            if let Some(no) = chk.rows.into_iter().find(|r| !r.ok) {
                return Err(no.text);
            }
            // The work as it goes in: whatever happens to the worktree, main having this says it was delivered
            self.db(|c| c.execute("UPDATE strategy_cards SET tip = ?2 WHERE id = ?1", params![card.id, chk.tip]).map_err(err))?;
        }
        let at = if col.delivers { repo.to_string() } else { card.worktree.clone() };
        let dir = folder(Path::new(&at))?;
        let last = card.stages.iter().rev().find(|s| s.state != "queued").cloned();
        let mine = |shell: &str| last.as_ref().and_then(|s| s.shell_id.as_deref()) == Some(shell);
        if let Some(run) = self.db(|c| store::run_open_on_branch(c, repo, &branch))?.filter(|r| !mine(&r.shell_id)) {
            return Err(format!("{branch} has an agent at work already ({}, started from the Forum): stop it first", run.agent));
        }

        if req.queue {
            return self.db(|c| {
                c.execute("DELETE FROM strategy_stages WHERE card_id = ?1 AND state = 'queued'", [card.id]).map_err(err)?;
                let s = c
                    .query_row(
                        &format!(
                            "INSERT INTO strategy_stages (card_id, column_id, column_name, note_file, agent, input, prompt, shell_id, state, created_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'queued', ?9) RETURNING {STAGE}"
                        ),
                        params![card.id, col.id, col.name, col.note, req.agent, req.input, req.prompt, req.shell_id, now],
                        stage,
                    )
                    .map_err(err)?;
                c.execute("UPDATE strategy_cards SET column_id = ?2, moved_at = ?3 WHERE id = ?1", params![card.id, col.id, now]).map_err(err)?;
                Ok(StageStarted { card: card_get(c, &req.board, card.id)?, stage: s, prompt_path: None, prompt: String::new(), setup: false, add_dir: None })
            });
        }

        // The last agent goes, and what it said stays
        if let Some(s) = &last {
            if let Some(shell) = &s.shell_id {
                if let Some(run) = s.run_id {
                    self.db(|c| store::run_end(c, run, "moved_on", now))?;
                }
                self.tracks.lock().unwrap().remove(shell);
                end_shell(shell);
            }
            self.collect_stage(s, now)?;
        }
        card = self.db(|c| card_get(c, &req.board, card.id))?;

        // The notes an agent here should find: the brief, and earlier stages' if the files went. The main checkout's are a
        // delivery's copies, maybe of another card's: those go first
        if col.delivers {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if (name == "brief.md" || valid_note(&name)) && e.file_type().is_ok_and(|t| t.is_file()) {
                    std::fs::remove_file(e.path()).map_err(err)?;
                }
            }
        }
        let brief = if card.brief.is_empty() { req.input.trim().to_string() } else { card.brief.clone() };
        if !brief.is_empty() && !dir.join("brief.md").exists() {
            write_atomic(&dir.join("brief.md"), &format!("{brief}\n"))?;
        }
        for s in card.stages.iter().filter(|s| !s.note.is_empty() && valid_note(&s.note_file)) {
            if !dir.join(&s.note_file).exists() {
                write_atomic(&dir.join(&s.note_file), &s.note)?;
            }
        }
        let setup = !col.delivers && !card.stages.iter().any(|s| s.run.as_ref().is_some_and(|r| r.agent_seen_at.is_some()));
        let s = self.db(|c| {
            // Started now, a start that was waiting for its turn is off
            c.execute("DELETE FROM strategy_stages WHERE card_id = ?1 AND state = 'queued'", [card.id]).map_err(err)?;
            c.execute("UPDATE strategy_cards SET brief = ?2, branch = ?3 WHERE id = ?1", params![card.id, brief, branch]).map_err(err)?;
            c.query_row(
                &format!(
                    "INSERT INTO strategy_stages (card_id, column_id, column_name, note_file, agent, input, prompt, dir, shell_id, state, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'started', ?10) RETURNING {STAGE}"
                ),
                params![card.id, col.id, col.name, col.note, req.agent, req.input, req.prompt, at, req.shell_id, now],
                stage,
            )
            .map_err(err)
        })?;
        let file = StageFile {
            stage: s.id,
            column: col.name.clone(),
            note: col.note.clone(),
            repo: repo.into(),
            worktree: card.worktree.clone(),
            branch: branch.clone(),
            target: base.clone(),
            state: "started".into(),
            summary: String::new(),
        };
        let how = if col.delivers { self.db(|c| store::settings_get(c, repo))?.merge_strategy } else { String::new() };
        let delivery = if col.delivers { format!("{}\n\n", delivery_text(&file, &how)) } else { String::new() };
        let prompt = format!("{}\n\n{delivery}{}", req.prompt.trim_end(), fixed_text(s.id, &col.note));
        let run = write_stage(Path::new(&at), &file).and_then(|_| {
            self.start_run_locked(StartRun { task_id: None, branch: Some(branch.clone()), repo: repo.into(), base: base.clone(), agent: req.agent.clone(), shell_id: req.shell_id.clone(), prompt: prompt.clone() }, now)
        });
        let started = match run {
            Ok(r) => r,
            Err(e) => {
                self.db(|c| c.execute("DELETE FROM strategy_stages WHERE id = ?1", [s.id]).map_err(err))?;
                return Err(e);
            }
        };
        self.db(|c| {
            c.execute("UPDATE strategy_stages SET run_id = ?2 WHERE id = ?1", params![s.id, started.run.id]).map_err(err)?;
            c.execute("UPDATE strategy_cards SET column_id = ?2, moved_at = ?3 WHERE id = ?1", params![card.id, col.id, now]).map_err(err)?;
            let card = card_get(c, &req.board, card.id)?;
            let stage = card.stages.iter().find(|x| x.id == s.id).cloned().ok_or("stage gone")?;
            let add_dir = col.delivers.then(|| card.worktree.clone());
            Ok(StageStarted { card, stage, prompt_path: Some(started.prompt_path), prompt, setup, add_dir })
        })
    }

    /// Start a card's current stage's agent again, in the same shell, back in its session (the window types that). Refused
    /// while an agent is there, or another run is going on the branch.
    pub fn strategy_resume(&self, board: &str, stage_id: i64, has_agent: &dyn Fn(&str) -> bool, now: i64) -> Res<StageStarted> {
        let card = self.db(|c| {
            let id: i64 = c.query_row("SELECT card_id FROM strategy_stages WHERE id = ?1", [stage_id], |r| r.get(0)).optional().map_err(err)?.ok_or("That stage is gone")?;
            card_get(c, board, id)
        })?;
        let s = card.stages.iter().rev().find(|s| s.state != "queued").filter(|s| s.id == stage_id).cloned().ok_or("The card has moved on since")?;
        let shell = s.shell_id.clone().ok_or("That stage never had an agent")?;
        if has_agent(&shell) {
            return Err("Its agent is still there".into());
        }
        let lock = self.repo_lock(&card.repo);
        let _one_at_a_time = lock.lock().unwrap();
        let branch = branch_at(&card.worktree)?;
        let base = local::default_base(Path::new(&card.repo));
        let started = self.start_run_locked(StartRun { task_id: None, branch: Some(branch), repo: card.repo.clone(), base, agent: s.agent.clone(), shell_id: shell, prompt: String::new() }, now)?;
        self.db(|c| {
            c.execute("UPDATE strategy_stages SET run_id = ?2 WHERE id = ?1", params![s.id, started.run.id]).map_err(err)?;
            let card = card_get(c, board, card.id)?;
            let stage = card.stages.iter().find(|x| x.id == s.id).cloned().ok_or("stage gone")?;
            Ok(StageStarted { card, stage, prompt_path: None, prompt: String::new(), setup: false, add_dir: None })
        })
    }

    /// Read what the agents of every board's cards have reported since: each card's current stage, whatever its state, so
    /// that "done" after "problem" counts. Returns whether anything changed.
    pub fn collect(&self, now: i64) -> Res<bool> {
        let current = self.db(|c| {
            all(
                c,
                // A delivery's agent reports once the worktree is gone and the card delivered: for an hour after, it's still heard
                &format!("SELECT {STAGE} FROM strategy_stages WHERE id IN (SELECT MAX(s.id) FROM strategy_stages s JOIN strategy_cards k ON k.id = s.card_id WHERE (k.delivered_at IS NULL OR k.delivered_at > ?1) AND s.state != 'queued' GROUP BY s.card_id)"),
                [now - 3_600_000],
                stage,
            )
        })?;
        let mut changed = false;
        for s in &current {
            changed |= self.collect_stage(s, now)?;
        }
        Ok(changed)
    }

    /// Stage `s`'s report and note, if its file says something new. Another stage's file, or a malformed one, says nothing.
    fn collect_stage(&self, s: &Stage, now: i64) -> Res<bool> {
        if s.dir.is_empty() {
            return Ok(false);
        }
        let Some(f) = read_stage(Path::new(&s.dir)).filter(|f| f.stage == s.id && matches!(f.state.as_str(), "done" | "problem")) else { return Ok(false) };
        let summary = cap_summary(&f.summary);
        let note = read_note(Path::new(&s.dir), &s.note_file);
        if f.state == s.state && summary == s.summary && note == s.note {
            return Ok(false);
        }
        self.db(|c| {
            c.execute("UPDATE strategy_stages SET state = ?2, summary = ?3, note = ?4, reported_at = ?5 WHERE id = ?1", params![s.id, f.state, summary, note, now]).map_err(err)
        })?;
        self.keep_tip(s.card_id)?;
        Ok(true)
    }

    /// Note the card's tip if its worktree has work main doesn't: should the worktree go before a board looks again (merged
    /// and removed from the Forum, say), main having that tip still says it was delivered.
    fn keep_tip(&self, card_id: i64) -> Res<()> {
        let Some(k) = self.db(|c| c.query_row(&format!("SELECT {CARD} FROM strategy_cards WHERE id = ?1 AND delivered_at IS NULL"), [card_id], card).optional().map_err(err))? else {
            return Ok(());
        };
        let main = format!("refs/heads/{}", local::default_base(Path::new(&k.repo)));
        match ahead_of(&k.repo, &k.worktree, &main) {
            Some((tip, n)) if n > 0 && tip != k.tip => self.db(|c| c.execute("UPDATE strategy_cards SET tip = ?2 WHERE id = ?1", params![k.id, tip]).map_err(err).map(|_| ())),
            _ => Ok(()),
        }
    }

    pub fn strategy_column_save(&self, board: &str, k: &Column) -> Res<Column> {
        let name = k.name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err("A column needs a name, of 40 characters at most".into());
        }
        if !k.agent.is_empty() && !AGENTS.contains(&k.agent.as_str()) {
            return Err(format!("Pretorium doesn't know how to start {}", k.agent));
        }
        if !k.note.is_empty() && !valid_note(&k.note) {
            return Err(format!("{} can't be a note's name: lowercase letters, digits and hyphens, then .md (and not brief.md)", k.note));
        }
        if !k.agent.is_empty() && k.note.is_empty() {
            return Err("A column with an agent needs a note file for it to write".into());
        }
        self.db(|c| {
            let others: Vec<Column> = columns(c, board)?.into_iter().filter(|o| o.id != k.id).collect();
            if !k.note.is_empty() && others.iter().any(|o| o.note == k.note) {
                return Err(format!("Another column's agent writes {} already", k.note));
            }
            if let Some(b) = k.back_to {
                if b == k.id || !others.iter().any(|o| o.id == b) {
                    return Err("Send back to another column of this board".into());
                }
            }
            if k.id == 0 {
                let pos = others.iter().map(|o| o.pos + 1).max().unwrap_or(0);
                c.query_row(
                    &format!("INSERT INTO strategy_columns (board, pos, name, agent, prompt, ask, note, back_to, delivers) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) RETURNING {COLUMN}"),
                    params![board, pos, name, k.agent, k.prompt, k.ask, k.note, k.back_to, k.delivers],
                    column,
                )
                .map_err(err)
            } else {
                column_get(c, board, k.id)?;
                c.query_row(
                    &format!("UPDATE strategy_columns SET name = ?3, agent = ?4, prompt = ?5, ask = ?6, note = ?7, back_to = ?8, delivers = ?9 WHERE board = ?1 AND id = ?2 RETURNING {COLUMN}"),
                    params![board, k.id, name, k.agent, k.prompt, k.ask, k.note, k.back_to, k.delivers],
                    column,
                )
                .map_err(err)
            }
        })
    }

    /// Swap a column with its neighbour on the left (-1) or right (1).
    pub fn strategy_column_move(&self, board: &str, id: i64, delta: i64) -> Res<()> {
        self.db(|c| {
            let mut cols = columns(c, board)?;
            let i = cols.iter().position(|k| k.id == id).ok_or("That column isn't on this board any more")?;
            let j = i as i64 + delta.signum();
            if j < 0 || j as usize >= cols.len() {
                return Ok(());
            }
            cols.swap(i, j as usize);
            for (pos, k) in cols.iter().enumerate() {
                c.execute("UPDATE strategy_columns SET pos = ?2 WHERE id = ?1", params![k.id, pos as i64]).map_err(err)?;
            }
            Ok(())
        })
    }

    /// Remove a column: its cards go to the shelf (their agents carry on), and columns that sent cards back to it send them
    /// to the column before themselves instead, as a new column does. The last one stays.
    pub fn strategy_column_remove(&self, board: &str, id: i64) -> Res<()> {
        self.db(|c| {
            let cols = columns(c, board)?;
            if !cols.iter().any(|k| k.id == id) {
                return Ok(());
            }
            if cols.len() == 1 {
                return Err("A board needs one column at least".into());
            }
            c.execute("UPDATE strategy_cards SET column_id = NULL WHERE board = ?1 AND column_id = ?2", params![board, id]).map_err(err)?;
            c.execute("UPDATE strategy_columns SET back_to = NULL WHERE board = ?1 AND back_to = ?2", params![board, id]).map_err(err)?;
            c.execute("DELETE FROM strategy_stages WHERE column_id = ?1 AND state = 'queued'", [id]).map_err(err)?;
            c.execute("DELETE FROM strategy_columns WHERE id = ?1", [id]).map_err(err)?;
            Ok(())
        })
    }
}

/// A new card's branch, `feat/<name>`, and its worktree's folder beside the main checkout, with a number if either is taken.
fn new_worktree_name(repo: &str, name: &str) -> (String, String) {
    let base = format!("feat/{}", gitops::slug(name));
    (1..)
        .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .map(|b| {
            let path = gitops::worktree_of_branch(repo, &b);
            (b, path)
        })
        .find(|(b, path)| !gitops::branch_exists(repo, b) && !Path::new(path).exists())
        .unwrap()
}

// ---- commands ----

#[tauri::command]
pub async fn strategy_get(app: AppHandle, board: String) -> Res<Board> {
    super::with(app, move |f| f.strategy_board(&board, super::now_ms())).await
}

#[tauri::command]
pub async fn strategy_place(app: AppHandle, req: Place) -> Res<Card> {
    change(app, move |f| f.strategy_place(&req, super::now_ms())).await
}

#[tauri::command]
pub async fn strategy_create(app: AppHandle, board: String, new: NewWorktree, column: Option<i64>) -> Res<Card> {
    change(app, move |f| f.strategy_create(&board, &new, column, super::now_ms())).await
}

#[tauri::command]
pub async fn strategy_start(app: AppHandle, req: StartStage) -> Res<StageStarted> {
    let a = app.clone();
    change(app, move |f| f.strategy_start(&req, &|id| crate::end_shell(&a, id), super::now_ms())).await
}

#[tauri::command]
pub async fn strategy_delivery_check(app: AppHandle, board: String, card: i64) -> Res<DeliveryCheck> {
    super::with(app, move |f| f.strategy_delivery_check(&board, card)).await
}

#[tauri::command]
pub async fn strategy_card_of_shell(app: AppHandle, shell: String) -> Res<Option<ShellCard>> {
    super::with(app, move |f| f.strategy_card_of_shell(&shell)).await
}

#[tauri::command]
pub async fn strategy_queued(app: AppHandle) -> Res<Vec<Queued>> {
    super::with(app, move |f| f.strategy_queued()).await
}

#[tauri::command]
pub async fn strategy_start_queued(app: AppHandle, board: String, stage: i64) -> Res<Option<StageStarted>> {
    let a = app.clone();
    change(app, move |f| f.strategy_start_queued(&board, stage, &|id| crate::end_shell(&a, id), super::now_ms())).await
}

#[tauri::command]
pub async fn strategy_resume(app: AppHandle, board: String, stage: i64) -> Res<StageStarted> {
    let a = app.clone();
    change(app, move |f| f.strategy_resume(&board, stage, &|id| crate::shell_has_agent(&a, id), super::now_ms())).await
}

#[tauri::command]
pub async fn strategy_column_save(app: AppHandle, board: String, column: Column) -> Res<Column> {
    change(app, move |f| f.strategy_column_save(&board, &column)).await
}

#[tauri::command]
pub async fn strategy_column_move(app: AppHandle, board: String, id: i64, delta: i64) -> Res<()> {
    change(app, move |f| f.strategy_column_move(&board, id, delta)).await
}

#[tauri::command]
pub async fn strategy_column_remove(app: AppHandle, board: String, id: i64) -> Res<()> {
    change(app, move |f| f.strategy_column_remove(&board, id)).await
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;
    use std::cell::RefCell;

    const BOARD: &str = "/work";

    fn git(dir: &str, args: &[&str]) -> String {
        let o = std::process::Command::new("git").args(["-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]).args(args).current_dir(dir).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    fn cols(f: &Fixture) -> Vec<Column> {
        f.forum.strategy_board(BOARD, 1).unwrap().columns
    }
    fn req(f: &Fixture, card: Option<i64>, column: i64, shell: &str) -> StartStage {
        StartStage {
            board: BOARD.into(),
            card,
            new: card.is_none().then(|| NewWorktree { repo: f.repo.clone(), name: "Drop files".into() }),
            column,
            agent: "claude".into(),
            shell_id: shell.into(),
            input: "Drop a file to type its path".into(),
            prompt: "Do the design".into(),
            queue: false,
        }
    }
    /// What the agent in `s` does at the end: its note, then `pretorium stage done`.
    fn report(s: &Stage, state: &str, note: &str) {
        let dir = Path::new(&s.dir);
        std::fs::write(folder(dir).unwrap().join(&s.note_file), note).unwrap();
        let mut f = read_stage(dir).unwrap();
        f.state = state.into();
        f.summary = format!("{state}: summary");
        write_stage(dir, &f).unwrap();
    }

    #[test]
    fn a_board_gets_its_five_columns_once() {
        let f = Fixture::new("strategy-seed");
        let c = cols(&f);
        assert_eq!(c.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["Design", "Implementation", "Review", "QA", "Delivery"]);
        assert_eq!((c[1].agent.as_str(), c[4].delivers), ("codex", true));
        assert_eq!(c[2].back_to, Some(c[1].id));
        assert_eq!(cols(&f).len(), 5, "not seeded again");
        assert_eq!(f.forum.strategy_board("/elsewhere", 1).unwrap().columns.len(), 5, "each board its own");
    }

    #[test]
    fn a_new_worktree_starts_with_its_brief_its_stage_and_a_run() {
        let f = Fixture::new("strategy-start");
        let design = cols(&f)[0].id;
        let ended = RefCell::new(vec![]);
        let s = f.forum.strategy_start(&req(&f, None, design, "shell-1"), &|id| ended.borrow_mut().push(id.to_string()), 5).unwrap();
        assert_eq!((s.card.branch.as_str(), s.card.title.as_str()), ("feat/drop-files", "Drop files"));
        assert_eq!(s.card.worktree, format!("{}-feat-drop-files", f.repo));
        assert_eq!(s.card.column_id, Some(design));
        assert!(s.setup && ended.borrow().is_empty());
        let dir = folder(Path::new(&s.card.worktree)).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("brief.md")).unwrap(), "Drop a file to type its path\n");
        let file = read_stage(Path::new(&s.card.worktree)).unwrap();
        assert_eq!((file.stage, file.state.as_str(), file.note.as_str(), file.target.as_str()), (s.stage.id, "started", "design.md", "main"));
        let prompt = std::fs::read_to_string(s.prompt_path.unwrap()).unwrap();
        assert!(prompt.starts_with("Do the design\n\n---"));
        assert!(prompt.contains(&format!("pretorium stage done {}", s.stage.id)));
        assert_eq!(s.stage.prompt, "Do the design", "kept as you saw it");
        assert!(s.stage.run.as_ref().is_some_and(|r| r.shell_id == "shell-1" && r.branch == "feat/drop-files"));
        assert!(local::excluded(Path::new(&f.repo)), ".pretorium is kept out of git");
        assert_eq!(git(&s.card.worktree, &["status", "--porcelain"]), "", "nothing for the agent to commit by mistake");
        // The same name again gets a branch of its own
        let again = f.forum.strategy_start(&req(&f, None, design, "shell-2"), &|_| {}, 6).unwrap();
        assert_eq!(again.card.branch, "feat/drop-files-2");
    }

    #[test]
    fn moving_on_ends_the_last_agent_and_keeps_what_it_reported() {
        let f = Fixture::new("strategy-next");
        let c = cols(&f);
        let first = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        // It reports, and the card moves on before the app had a look
        report(&first.stage, "done", "Mockups in docs/\n");
        let ended = RefCell::new(vec![]);
        let next = StartStage { prompt: "Build it".into(), input: String::new(), ..req(&f, Some(first.card.id), c[1].id, "shell-2") };
        let s = f.forum.strategy_start(&next, &|id| ended.borrow_mut().push(id.to_string()), 7).unwrap();
        assert_eq!(*ended.borrow(), ["shell-1"]);
        let old = &s.card.stages[0];
        assert_eq!((old.state.as_str(), old.note.as_str(), old.summary.as_str()), ("done", "Mockups in docs/\n", "done: summary"));
        assert_eq!(old.run.as_ref().unwrap().end_reason.as_deref(), Some("moved_on"));
        assert_eq!(s.card.brief, "Drop a file to type its path", "the brief stays the first one");
        assert_eq!(s.card.column_id, Some(c[1].id));
        // Its note went with someone's cleanup: it's written back from the copy
        let dir = folder(Path::new(&s.card.worktree)).unwrap();
        std::fs::remove_file(dir.join("design.md")).unwrap();
        let third = StartStage { prompt: "Review".into(), ..req(&f, Some(s.card.id), c[2].id, "shell-3") };
        f.forum.strategy_start(&third, &|_| {}, 9).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("design.md")).unwrap(), "Mockups in docs/\n");
    }

    #[test]
    fn an_agent_from_the_forum_on_the_branch_is_left_alone() {
        let f = Fixture::new("strategy-forum");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        // That run ends, and the Forum starts another on the branch
        f.forum.db(|db| store::run_end(db, s.stage.run_id.unwrap(), "agent_exited", 6)).unwrap();
        f.forum.start_run(StartRun { task_id: None, branch: Some(s.card.branch.clone()), repo: f.repo.clone(), base: "main".into(), agent: "codex".into(), shell_id: "forum-shell".into(), prompt: "x".into() }, 7).unwrap();
        let ended = RefCell::new(vec![]);
        let err = f.forum.strategy_start(&req(&f, Some(s.card.id), c[1].id, "shell-2"), &|id| ended.borrow_mut().push(id.to_string()), 8).unwrap_err();
        assert!(err.contains("from the Forum"), "{err}");
        assert!(ended.borrow().is_empty(), "nothing was ended");
    }

    #[test]
    fn a_queued_stage_starts_once_for_whoever_asks_first() {
        let f = Fixture::new("strategy-queue");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        let q = f.forum.strategy_start(&StartStage { queue: true, ..req(&f, Some(s.card.id), c[1].id, "shell-2") }, &|_| panic!("a queue ends nothing"), 6).unwrap();
        assert_eq!((q.stage.state.as_str(), q.prompt_path.is_none()), ("queued", true));
        assert_eq!(q.card.column_id, Some(c[1].id));
        assert_eq!(f.forum.strategy_card_of_shell("shell-1").unwrap().map(|k| (k.card, k.column)), Some((s.card.id, "Design".to_string())));
        assert_eq!(f.forum.strategy_card_of_shell("shell-2").unwrap(), None, "queued: not started in it yet");
        let listed = f.forum.strategy_queued().unwrap();
        assert_eq!(listed.iter().map(|x| (x.stage, x.before_state.as_deref(), x.before_shell.as_deref())).collect::<Vec<_>>(), [(q.stage.id, Some("started"), Some("shell-1"))]);
        let first = f.forum.strategy_start_queued(BOARD, q.stage.id, &|_| {}, 7).unwrap();
        assert!(first.is_some_and(|x| x.stage.state == "started" && x.stage.shell_id.as_deref() == Some("shell-2")));
        assert!(f.forum.strategy_start_queued(BOARD, q.stage.id, &|_| {}, 8).unwrap().is_none(), "the second window gets nothing");
        let card = &f.forum.strategy_board(BOARD, 9).unwrap().cards[0];
        assert_eq!(card.stages.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(), ["started", "started"]);
        assert!(f.forum.strategy_queued().unwrap().is_empty());
        // Starting now drops a queued start
        let q = f.forum.strategy_start(&StartStage { queue: true, ..req(&f, Some(card.id), c[2].id, "shell-4") }, &|_| {}, 10).unwrap();
        f.forum.strategy_start(&req(&f, Some(card.id), c[2].id, "shell-5"), &|_| {}, 10).unwrap();
        assert!(f.forum.strategy_start_queued(BOARD, q.stage.id, &|_| {}, 10).unwrap().is_none());
        // Placing the card elsewhere drops a queued start
        let q = f.forum.strategy_start(&StartStage { queue: true, ..req(&f, Some(card.id), c[2].id, "shell-3") }, &|_| {}, 10).unwrap();
        f.forum.strategy_place(&Place { board: BOARD.into(), repo: f.repo.clone(), worktree: card.worktree.clone(), title: "x".into(), column: Some(c[0].id) }, 11).unwrap();
        assert!(f.forum.strategy_start_queued(BOARD, q.stage.id, &|_| {}, 12).unwrap().is_none());
    }

    #[test]
    fn reports_count_for_their_own_stage_only_and_a_later_one_wins() {
        let f = Fixture::new("strategy-collect");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        let dir = Path::new(&s.card.worktree);
        let current = || f.forum.strategy_board(BOARD, 20).unwrap().cards[0].stages.last().unwrap().clone();
        // Another stage's report, and a broken file, say nothing
        write_stage(dir, &StageFile { stage: s.stage.id + 100, state: "done".into(), ..read_stage(dir).unwrap() }).unwrap();
        assert_eq!(current().state, "started");
        std::fs::write(folder(dir).unwrap().join(FILE), "{ not json").unwrap();
        assert!(!f.forum.collect(10).unwrap());
        write_stage(dir, &StageFile { state: "started".into(), ..StageFile { stage: s.stage.id, note: "design.md".into(), ..Default::default() } }).unwrap();
        report(&s.stage, "problem", "Can't: no screens yet\n");
        assert!(f.forum.collect(11).unwrap());
        assert!(!f.forum.collect(12).unwrap(), "nothing new");
        assert_eq!((current().state.as_str(), current().note.as_str()), ("problem", "Can't: no screens yet\n"));
        report(&s.stage, "done", "Did it after all\n");
        assert_eq!((current().state.as_str(), current().summary.as_str()), ("done", "done: summary"));
    }

    #[test]
    fn a_strategy_folder_that_is_a_link_is_refused() {
        let f = Fixture::new("strategy-link");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        let elsewhere = f.dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let strategy = Path::new(&s.card.worktree).join(".pretorium/strategy");
        std::fs::remove_dir_all(&strategy).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &strategy).unwrap();
        assert!(read_stage(Path::new(&s.card.worktree)).is_none());
        let err = f.forum.strategy_start(&req(&f, Some(s.card.id), c[1].id, "shell-2"), &|_| {}, 6).unwrap_err();
        assert!(err.contains("is a link"), "{err}");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    #[test]
    fn unknown_agents_dont_start_and_end_nothing() {
        let f = Fixture::new("strategy-refuse");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        let never = |_: &str| panic!("nothing should be ended");
        assert!(f.forum.strategy_start(&req(&f, Some(s.card.id), c[4].id, "shell-2"), &never, 6).unwrap_err().contains("Nothing to deliver"));
        assert!(f.forum.strategy_start(&StartStage { agent: "rm".into(), ..req(&f, Some(s.card.id), c[1].id, "shell-2") }, &never, 6).is_err());
        assert!(f.forum.strategy_start(&req(&f, Some(s.card.id), c[1].id, "../x"), &|_| {}, 6).unwrap_err().contains("Bad shell id"));
        assert_eq!(f.forum.strategy_board(BOARD, 7).unwrap().cards[0].stages.len(), 1, "no stage left behind");
    }

    #[test]
    fn a_delivery_starts_in_the_main_checkout_once_it_can_and_its_card_is_delivered() {
        let f = Fixture::new("strategy-deliver");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        let wt = s.card.worktree.clone();
        report(&s.stage, "done", "The design\n");
        let deliver = |shell: &str, now| f.forum.strategy_start(&req(&f, Some(s.card.id), c[4].id, shell), &|_| {}, now);
        std::fs::write(Path::new(&wt).join("feature.txt"), "x").unwrap();
        assert!(deliver("shell-2", 6).unwrap_err().contains("has 1 uncommitted file"));
        git(&wt, &["add", "feature.txt"]);
        git(&wt, &["commit", "-qm", "feature"]);
        // Your own work in the main checkout, or the main checkout on another branch
        std::fs::write(Path::new(&f.repo).join("mine.txt"), "x").unwrap();
        git(&f.repo, &["add", "mine.txt"]);
        assert!(deliver("shell-2", 6).unwrap_err().contains("main checkout has uncommitted changes"));
        git(&f.repo, &["reset", "-q"]); // untracked, it doesn't count: a merge stops before overwriting it
        git(&f.repo, &["checkout", "-qb", "other"]);
        assert!(deliver("shell-2", 6).unwrap_err().contains("is on other, not main"));
        git(&f.repo, &["checkout", "-q", "main"]);
        // Started in the main checkout, with this card's notes only
        let notes = folder(Path::new(&f.repo)).unwrap();
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("review.md"), "another card's").unwrap();
        let d = deliver("shell-2", 7).unwrap();
        assert_eq!((d.stage.dir.as_str(), d.add_dir.as_deref(), d.setup), (f.repo.as_str(), Some(wt.as_str()), false));
        assert_eq!(read_stage(Path::new(&f.repo)).unwrap().stage, d.stage.id);
        assert_eq!(std::fs::read_to_string(notes.join("design.md")).unwrap(), "The design\n");
        assert!(!notes.join("review.md").exists());
        let prompt = std::fs::read_to_string(d.prompt_path.unwrap()).unwrap();
        assert!(prompt.contains(&format!("stage clean {}", d.stage.id)) && prompt.contains("git merge --no-ff feat/drop-files"));
        // One delivery at a time in a repo
        let o = f.forum.strategy_start(&StartStage { new: Some(NewWorktree { repo: f.repo.clone(), name: "Other".into() }), ..req(&f, None, c[0].id, "shell-3") }, &|_| {}, 8).unwrap();
        std::fs::write(Path::new(&o.card.worktree).join("other.txt"), "x").unwrap();
        git(&o.card.worktree, &["add", "other.txt"]);
        git(&o.card.worktree, &["commit", "-qm", "other"]);
        let rows = f.forum.strategy_delivery_check(BOARD, o.card.id).unwrap().rows;
        assert!(rows.iter().any(|r| !r.ok && r.text.starts_with("Drop files is being delivered")), "{rows:?}");
        // The agent merges (and the board looks meanwhile), cleans up, then reports: the card is delivered, its note kept
        git(&f.repo, &["merge", "-q", "--no-ff", "-m", "merge", "feat/drop-files"]);
        assert_eq!(f.forum.strategy_board(BOARD, 9).unwrap().cards.iter().find(|k| k.id == s.card.id).unwrap().ahead, 0);
        gitops::cleanup(&f.repo, "main", "feat/drop-files", None).unwrap();
        assert!(f.forum.strategy_board(BOARD, 10).unwrap().delivered.iter().any(|k| k.id == s.card.id));
        report(&d.stage, "done", "Merged\n");
        let b = f.forum.strategy_board(BOARD, 11).unwrap();
        assert_eq!(b.delivered.iter().find(|k| k.id == s.card.id).unwrap().stages.last().unwrap().note, "Merged\n");
    }

    #[test]
    fn a_worktree_goes_on_the_board_and_back_on_the_shelf_but_main_doesnt() {
        let f = Fixture::new("strategy-place");
        let c = cols(&f);
        let wt = format!("{}-loose", f.repo);
        git(&f.repo, &["worktree", "add", "-q", "-b", "loose", &wt]);
        let p = |worktree: &str, column| Place { board: BOARD.into(), repo: f.repo.clone(), worktree: worktree.into(), title: "Loose".into(), column };
        assert!(f.forum.strategy_place(&p(&f.repo, Some(c[0].id)), 1).unwrap_err().contains("main checkout"));
        let card = f.forum.strategy_place(&p(&wt, Some(c[2].id)), 2).unwrap();
        assert_eq!((card.branch.as_str(), card.column_id), ("loose", Some(c[2].id)));
        let back = f.forum.strategy_place(&p(&wt, None), 3).unwrap();
        assert_eq!((back.id, back.column_id), (card.id, None));
        assert!(f.forum.strategy_place(&p("/nowhere", None), 4).is_err());
    }

    #[test]
    fn a_worktree_gone_with_its_work_in_main_is_delivered_and_an_empty_one_just_goes() {
        let f = Fixture::new("strategy-gone");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        let wt = s.card.worktree.clone();
        std::fs::write(Path::new(&wt).join("feature.txt"), "x").unwrap();
        git(&wt, &["add", "feature.txt"]);
        git(&wt, &["commit", "-qm", "feature"]);
        let b = f.forum.strategy_board(BOARD, 6).unwrap();
        assert_eq!((b.cards[0].ahead, b.mains[&f.repo].branch.as_str()), (1, "main"));
        // Mid-rebase there's no branch: still on the board
        git(&wt, &["checkout", "-q", "--detach"]);
        assert_eq!(f.forum.strategy_board(BOARD, 7).unwrap().cards.len(), 1);
        git(&wt, &["checkout", "-q", "feat/drop-files"]);
        // Merged and removed by hand
        git(&f.repo, &["merge", "-q", "--no-ff", "-m", "merge", "feat/drop-files"]);
        git(&f.repo, &["worktree", "remove", "--force", &wt]);
        let b = f.forum.strategy_board(BOARD, 8).unwrap();
        assert!(b.cards.is_empty());
        assert_eq!(b.delivered.iter().map(|k| k.id).collect::<Vec<_>>(), [s.card.id]);
        // An empty one, removed: gone, not delivered
        let e = f.forum.strategy_start(&StartStage { new: Some(NewWorktree { repo: f.repo.clone(), name: "Empty".into() }), ..req(&f, None, c[0].id, "shell-2") }, &|_| {}, 9).unwrap();
        git(&f.repo, &["worktree", "remove", "--force", &e.card.worktree]);
        let b = f.forum.strategy_board(BOARD, 10).unwrap();
        assert!(b.cards.is_empty() && b.delivered.len() == 1);
    }

    #[test]
    fn resuming_needs_the_agent_gone_and_no_other_run() {
        let f = Fixture::new("strategy-resume");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        assert!(f.forum.strategy_resume(BOARD, s.stage.id, &|_| true, 6).unwrap_err().contains("still there"));
        assert!(f.forum.strategy_resume(BOARD, s.stage.id, &|_| false, 6).unwrap_err().contains("already has a run"));
        f.forum.db(|db| store::run_end(db, s.stage.run_id.unwrap(), "interrupted", 7)).unwrap();
        let r = f.forum.strategy_resume(BOARD, s.stage.id, &|_| false, 8).unwrap();
        assert_eq!(r.stage.run.as_ref().map(|r| r.shell_id.as_str()), Some("shell-1"));
        assert_ne!(r.stage.run_id, s.stage.run_id);
    }

    #[test]
    fn columns_are_checked_and_removing_one_shelves_its_cards() {
        let f = Fixture::new("strategy-columns");
        let c = cols(&f);
        let save = |k: &Column| f.forum.strategy_column_save(BOARD, k);
        assert!(save(&Column { name: " ".into(), ..c[0].clone() }).is_err());
        assert!(save(&Column { note: "../x.md".into(), ..c[0].clone() }).is_err());
        assert!(save(&Column { note: "brief.md".into(), ..c[0].clone() }).is_err());
        assert!(save(&Column { note: "review.md".into(), ..c[0].clone() }).unwrap_err().contains("writes review.md"));
        assert!(save(&Column { back_to: Some(c[0].id), ..c[0].clone() }).is_err());
        let added = save(&Column { id: 0, name: "Docs".into(), note: "docs.md".into(), ..c[0].clone() }).unwrap();
        assert_eq!(added.pos, 5);
        f.forum.strategy_column_move(BOARD, added.id, -1).unwrap();
        assert_eq!(cols(&f)[4].name, "Docs");
        let s = f.forum.strategy_start(&req(&f, None, c[2].id, "shell-1"), &|_| {}, 5).unwrap();
        f.forum.strategy_column_remove(BOARD, c[1].id).unwrap();
        let after = f.forum.strategy_board(BOARD, 6).unwrap();
        assert_eq!(after.columns.iter().find(|k| k.name == "Review").unwrap().back_to, None, "sends to the column before itself");
        f.forum.strategy_column_remove(BOARD, c[2].id).unwrap();
        assert_eq!(f.forum.strategy_board(BOARD, 7).unwrap().cards[0].column_id, None);
        assert_eq!(f.forum.strategy_board(BOARD, 7).unwrap().cards[0].id, s.card.id);
        for k in cols(&f).iter().skip(1) {
            f.forum.strategy_column_remove(BOARD, k.id).unwrap();
        }
        assert!(f.forum.strategy_column_remove(BOARD, cols(&f)[0].id).unwrap_err().contains("one column"));
    }

    #[test]
    fn a_queued_start_that_is_refused_says_why_and_waits_for_you() {
        let f = Fixture::new("strategy-queue-refused");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        // Queued behind Design; nothing will be committed by then, so Delivery can't start
        f.forum.strategy_start(&StartStage { queue: true, ..req(&f, Some(s.card.id), c[4].id, "shell-2") }, &|_| {}, 6).unwrap();
        report(&s.stage, "done", "The design\n");
        f.forum.collect(7).unwrap();
        let q = f.forum.strategy_queued().unwrap()[0].stage;
        assert!(f.forum.strategy_start_queued(BOARD, q, &|_| {}, 8).unwrap_err().contains("Nothing to deliver"));
        assert!(f.forum.strategy_queued().unwrap().is_empty(), "not tried again");
        let card = f.forum.strategy_board(BOARD, 9).unwrap().cards.into_iter().next().unwrap();
        let queued = card.stages.last().unwrap();
        assert_eq!(queued.state, "queued");
        assert!(queued.summary.contains("Nothing to deliver"), "{}", queued.summary);
    }

    #[test]
    fn a_card_merged_and_removed_before_a_board_looked_is_delivered_by_its_last_report() {
        let f = Fixture::new("strategy-unseen");
        let c = cols(&f);
        let s = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        let wt = s.card.worktree.clone();
        std::fs::write(Path::new(&wt).join("feature.txt"), "x").unwrap();
        git(&wt, &["add", "feature.txt"]);
        git(&wt, &["commit", "-qm", "feature"]);
        report(&s.stage, "done", "Built\n");
        f.forum.collect(6).unwrap(); // the poll, with no board in sight
        git(&f.repo, &["merge", "-q", "--no-ff", "-m", "merge", "feat/drop-files"]);
        gitops::cleanup(&f.repo, "main", "feat/drop-files", None).unwrap();
        let b = f.forum.strategy_board(BOARD, 8).unwrap();
        assert_eq!(b.delivered.iter().map(|k| k.id).collect::<Vec<_>>(), [s.card.id]);
    }

    #[test]
    fn a_delivered_cards_agent_left_open_doesnt_hold_up_the_next_delivery() {
        let f = Fixture::new("strategy-next-delivery");
        let c = cols(&f);
        let commit = |wt: &str, name: &str| {
            std::fs::write(Path::new(wt).join(name), "x").unwrap();
            git(wt, &["add", name]);
            git(wt, &["commit", "-qm", name]);
        };
        let a = f.forum.strategy_start(&req(&f, None, c[0].id, "shell-1"), &|_| {}, 5).unwrap();
        commit(&a.card.worktree, "a.txt");
        let d = f.forum.strategy_start(&req(&f, Some(a.card.id), c[4].id, "shell-2"), &|_| {}, 6).unwrap();
        git(&f.repo, &["merge", "-q", "--no-ff", "-m", "merge", "feat/drop-files"]);
        gitops::cleanup(&f.repo, "main", "feat/drop-files", None).unwrap();
        report(&d.stage, "done", "Merged\n");
        assert!(f.forum.strategy_board(BOARD, 7).unwrap().delivered.iter().any(|k| k.id == a.card.id));
        // shell-2's agent is still open, idle: its run hasn't ended
        let b = f.forum.strategy_start(&StartStage { new: Some(NewWorktree { repo: f.repo.clone(), name: "Other".into() }), ..req(&f, None, c[0].id, "shell-3") }, &|_| {}, 8).unwrap();
        commit(&b.card.worktree, "b.txt");
        let rows = f.forum.strategy_delivery_check(BOARD, b.card.id).unwrap().rows;
        assert!(rows.iter().all(|r| r.ok), "{rows:?}");
    }
}
