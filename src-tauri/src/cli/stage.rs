//! `pretorium stage`: how an agent that Strategy started says how its step went. The stage is described in
//! `.pretorium/strategy/stage.json` of the checkout the agent started in (see forum::strategy); this updates it, and the
//! app reads it on its next look. Works with the app closed.
use std::path::{Path, PathBuf};

use super::{main_checkout, print_json, Args, Fail, Out};
use crate::forum::{gitops, local};
use crate::forum::strategy::{self, StageFile};

pub fn run(args: &Args) -> Out {
    args.only(&[])?;
    let start = match args.get("repo") {
        Some(r) => PathBuf::from(r),
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    let dirs = checkouts(&start);
    match args.pos.first().map(String::as_str) {
        None | Some("show") => show(args, &dirs),
        Some(state @ ("done" | "problem")) => {
            let id = args.pos.get(1).and_then(|n| n.parse::<i64>().ok()).ok_or_else(|| Fail::Usage(format!("which stage? pretorium stage {state} <number from your prompt>")))?;
            let summary = args.pos[2..].join(" ");
            if state == "problem" && summary.trim().is_empty() {
                return Err(Fail::Usage("say what's wrong: pretorium stage problem <number> \"what's wrong\"".into()));
            }
            let (_, f) = report(&dirs, id, state, &summary)?;
            println!("Stage {id} ({}) is reported {}. Pretorium shows it on the board; the user decides what's next.", f.column, if state == "done" { "done" } else { "as having a problem" });
            Ok(())
        }
        Some("clean") => {
            let id = args.pos.get(1).and_then(|n| n.parse::<i64>().ok()).ok_or_else(|| Fail::Usage("which stage? pretorium stage clean <number from your prompt>".into()))?;
            let (f, kept) = clean(&dirs, id)?;
            println!("{} has all of {}'s work: removed the worktree {} and the branch.", f.target, f.branch, f.worktree);
            if let Some(k) = kept {
                println!("Its local files that git ignores (such as .env) are kept in {k}.");
            }
            println!("Now write your note, and report: pretorium stage done {id} \"one line on how it went\"");
            Ok(())
        }
        Some(s) => Err(Fail::Usage(format!("unknown command stage {s}"))),
    }
}

/// Where a stage can be described: the checkout `start` is in, then its repo's main one (Delivery's agent starts there).
fn checkouts(start: &Path) -> Vec<PathBuf> {
    let top = crate::git_sync(&start.to_string_lossy(), &["rev-parse".into(), "--show-toplevel".into()]).ok().map(|t| PathBuf::from(t.trim()));
    let main = main_checkout(start).ok();
    let mut out: Vec<PathBuf> = top.into_iter().chain(main).collect();
    out.dedup();
    out
}

fn show(args: &Args, dirs: &[PathBuf]) -> Out {
    let found: Vec<(&PathBuf, StageFile)> = dirs.iter().filter_map(|d| strategy::read_stage(d).map(|f| (d, f))).collect();
    if args.json().is_some() {
        print_json(&found.iter().map(|(d, f)| serde_json::json!({ "dir": d, "stage": f })).collect::<Vec<_>>());
        return Ok(());
    }
    if found.is_empty() {
        return Err(Fail::NotFound("There's no Strategy stage here. Only agents that Strategy starts have one.".into()));
    }
    for (d, f) in found {
        println!("Stage {}: {}, {} ({}).", f.stage, f.column, f.branch, f.state);
        println!("Write your note to {}, then run: pretorium stage done {} \"one line on how it went\"", Path::new(".pretorium/strategy").join(&f.note).display(), f.stage);
        let notes: Vec<String> = std::fs::read_dir(strategy::folder(d).map_err(Fail::Error)?)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md"))
            .collect();
        if !notes.is_empty() {
            println!("Notes in .pretorium/strategy: {}", notes.join(", "));
        }
    }
    Ok(())
}

/// Report stage `id` as `state` with `summary`, in whichever of `dirs` describes it. Refused for another stage's file
/// (an agent from an earlier step, resumed), and until the stage's note is written: the next step reads it.
fn report<'a>(dirs: &'a [PathBuf], id: i64, state: &str, summary: &str) -> Result<(&'a Path, StageFile), Fail> {
    let (dir, mut f) = find(dirs, id)?;
    if strategy::read_note(dir, &f.note).trim().is_empty() {
        return Err(Fail::Error(format!("Write .pretorium/strategy/{} first: the next step reads it. Then report again.", f.note)));
    }
    f.state = state.into();
    f.summary = strategy::cap_summary(summary);
    strategy::write_stage(dir, &f).map_err(Fail::Error)?;
    Ok((dir, f))
}

/// Remove a delivery's worktree and branch, once its target has all their work. Only a delivery's stage, described in
/// the main checkout, can: any other step's agent works in the worktree itself.
fn clean(dirs: &[PathBuf], id: i64) -> Result<(StageFile, Option<String>), Fail> {
    let (dir, f) = find(dirs, id)?;
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    if f.worktree.is_empty() || real(dir).is_none() || real(dir) != real(Path::new(&f.repo)) {
        return Err(Fail::Error(format!("Only a delivery cleans up, from the main checkout: stage {id} ({}) works in the worktree itself.", f.column)));
    }
    let kept = gitops::cleanup(&f.repo, &f.target, &f.branch, None).map_err(Fail::Error)?;
    // As the Forum's cleanup does: the branch's local pull request is merged, its issue done, and neither points at it now
    let repo = Path::new(&f.repo);
    let merged = crate::git_sync(&f.repo, &["rev-parse".into(), format!("refs/heads/{}", f.target)]).map(|s| s.trim().to_string()).map_err(Fail::Error)?;
    let now = crate::forum::now_ms();
    local::mark_merged(repo, &f.branch, &merged, now).map_err(Fail::Error)?;
    local::clear_work(repo, &f.branch, now).map_err(Fail::Error)?;
    Ok((f, kept))
}

/// Stage `id`'s file, in whichever of `dirs` describes it; refused when it's another stage's.
fn find(dirs: &[PathBuf], id: i64) -> Result<(&Path, StageFile), Fail> {
    let found: Vec<(&PathBuf, StageFile)> = dirs.iter().filter_map(|d| strategy::read_stage(d).map(|f| (d, f))).collect();
    let Some((dir, f)) = found.iter().find(|(_, f)| f.stage == id).cloned() else {
        let here = found.iter().map(|(_, f)| f.stage.to_string()).collect::<Vec<_>>();
        return Err(Fail::NotFound(match here.as_slice() {
            [] => "There's no Strategy stage here. Only agents that Strategy starts have one.".into(),
            _ => format!("Stage {id} isn't the one here (that's {}): the card has moved on, so this report would go to someone else's step.", here.join(" and ")),
        }));
    };
    Ok((dir.as_path(), f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pretorium-stage-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn stage(id: i64) -> StageFile {
        StageFile { stage: id, column: "Design".into(), note: "design.md".into(), state: "started".into(), ..Default::default() }
    }

    #[test]
    fn a_report_needs_its_note_and_its_own_stage() {
        let (wt, main) = (dir("wt"), dir("main"));
        strategy::write_stage(&wt, &stage(3)).unwrap();
        strategy::write_stage(&main, &stage(9)).unwrap();
        let dirs = vec![wt.clone(), main.clone()];
        assert!(matches!(report(&dirs, 4, "done", ""), Err(Fail::NotFound(m)) if m.contains("3 and 9")));
        assert!(matches!(report(&dirs, 3, "done", ""), Err(Fail::Error(m)) if m.contains("design.md first")));
        std::fs::write(strategy::folder(&wt).unwrap().join("design.md"), "The plan\n").unwrap();
        let (at, f) = report(&dirs, 3, "done", "  Mockups   done ").ok().unwrap();
        assert_eq!((at, f.summary.as_str()), (wt.as_path(), "Mockups done"));
        assert_eq!(strategy::read_stage(&wt).unwrap().state, "done");
        assert_eq!(strategy::read_stage(&main).unwrap().state, "started", "the other stage is untouched");
        // Delivery's, from inside the worktree: found in the main checkout
        std::fs::write(strategy::folder(&main).unwrap().join("design.md"), "x").unwrap();
        assert_eq!(report(&dirs, 9, "problem", "conflicts").ok().unwrap().0, main.as_path());
        // Only a delivery cleans up: a step that works in the worktree itself can't
        let mut f = stage(3);
        (f.worktree, f.repo) = (wt.to_string_lossy().into_owned(), main.to_string_lossy().into_owned());
        strategy::write_stage(&wt, &f).unwrap();
        assert!(matches!(clean(&dirs, 3), Err(Fail::Error(m)) if m.contains("Only a delivery")));
        for d in [wt, main] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn a_delivery_cleaning_up_merges_its_local_pull_request_and_lets_go_of_the_issue() {
        let main = dir("clean-main");
        let wt = main.with_file_name(format!("{}-wt", main.file_name().unwrap().to_string_lossy()));
        let _ = std::fs::remove_dir_all(&wt);
        let (m, w) = (main.to_string_lossy().into_owned(), wt.to_string_lossy().into_owned());
        let git = |d: &str, a: &[&str]| assert!(std::process::Command::new("git").args(["-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]).args(a).current_dir(d).status().unwrap().success());
        git(&m, &["init", "-q", "-b", "main"]);
        git(&m, &["commit", "-q", "--allow-empty", "-m", "start"]);
        git(&m, &["worktree", "add", "-q", "-b", "feat/x", &w]);
        std::fs::write(wt.join("x.txt"), "x").unwrap();
        git(&w, &["add", "x.txt"]);
        git(&w, &["commit", "-q", "-m", "x"]);
        git(&m, &["merge", "-q", "--no-ff", "-m", "merge", "feat/x"]);
        let issue = local::task_create(&main, "Do x", "", 1).unwrap();
        local::task_set_work(&main, issue.num, "feat/x", &w, 2).unwrap();
        let f = StageFile { stage: 7, column: "Delivery".into(), note: "delivery.md".into(), repo: m.clone(), worktree: w.clone(), branch: "feat/x".into(), target: "main".into(), state: "started".into(), summary: String::new() };
        strategy::write_stage(&main, &f).unwrap();
        clean(std::slice::from_ref(&main), 7).ok().unwrap();
        assert!(!wt.exists());
        let t = local::task_get(&main, issue.num).unwrap();
        assert_eq!((t.state.as_str(), t.branch), ("done", None));
        std::fs::remove_dir_all(&main).unwrap();
    }
}
