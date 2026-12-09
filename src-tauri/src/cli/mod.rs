//! The `pretorium` command. It's the app's own binary: run through a link named `pretorium`, `main` hands it here
//! before Tauri starts. Setup (init, doctor, skill, uninstall) lives here; the Forum's local issues and pull
//! requests are in `commands`.
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

pub mod commands;
pub mod doctor;
pub mod install;
pub mod skill;
pub mod stage;

use doctor::Status;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The app's data folder (Tauri's app_data_dir for the bundle id in tauri.conf.json).
pub fn app_data() -> PathBuf {
    install::home().join("Library/Application Support/com.michalkonieczka.pretorium")
}
/// Left by `pretorium uninstall`, so the app's next launch doesn't link ~/.local/bin again; `init` removes it.
pub fn uninstalled_marker() -> PathBuf {
    app_data().join("cli-uninstalled")
}

/// When this process was started as `pretorium`, run the CLI and return its exit code.
pub fn from_argv() -> Option<i32> {
    let mut args = std::env::args();
    let name = args.next()?;
    if Path::new(&name).file_name()? != "pretorium" {
        return None;
    }
    // git and gh as the user's terminal finds them, not as a login shell would rebuild PATH (slow, and may differ)
    crate::set_login_path(std::env::var("PATH").unwrap_or_default());
    Some(main(args.collect()))
}

/// Exit codes: 0 done, 1 failed, 2 bad usage, 4 not found. Doctor: 0 good, 1 warnings, 2 failures.
pub enum Fail {
    Error(String),
    Usage(String),
    NotFound(String),
    Code(i32),
}
impl From<String> for Fail {
    fn from(s: String) -> Fail {
        Fail::Error(s)
    }
}
impl From<&str> for Fail {
    fn from(s: &str) -> Fail {
        Fail::Error(s.into())
    }
}
pub type Out = Result<(), Fail>;

pub fn main(raw: Vec<String>) -> i32 {
    let r = run(raw);
    match r {
        Ok(()) => 0,
        Err(Fail::Code(c)) => c,
        Err(Fail::Error(m)) => {
            eprintln!("pretorium: {m}");
            1
        }
        Err(Fail::Usage(m)) => {
            eprintln!("pretorium: {m}\nRun pretorium help for the list of commands.");
            2
        }
        Err(Fail::NotFound(m)) => {
            eprintln!("pretorium: {m}");
            4
        }
    }
}

// ---- arguments ----

/// Parsed arguments: positionals and `--flag [value]`. Which flags take a value is the command's to say.
pub struct Args {
    pub pos: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

/// Flags that take a value, for every command (a flag means one thing everywhere).
const VALUED: &[&str] = &[
    "repo", "agents", "only", "agent", "title", "body", "body-file", "label", "add-label", "remove-label", "state", "search", "limit",
    "reason", "comment", "name", "base", "head", "issue", "path", "line", "branch",
];

impl Args {
    pub fn parse(raw: &[String]) -> Result<Args, Fail> {
        let mut a = Args { pos: vec![], flags: vec![] };
        let mut it = raw.iter().peekable();
        let mut rest = false;
        while let Some(s) = it.next() {
            if rest || !s.starts_with('-') || s == "-" {
                a.pos.push(s.clone());
                continue;
            }
            if s == "--" {
                rest = true;
                continue;
            }
            let (name, inline) = match s.strip_prefix("--") {
                Some(n) => n.split_once('=').map_or((n.to_string(), None), |(k, v)| (k.to_string(), Some(v.to_string()))),
                None => (
                    match s.as_str() {
                        "-R" => "repo",
                        "-b" => "body",
                        "-F" => "body-file",
                        "-h" => "help",
                        "-y" => "yes",
                        "-q" => "quiet",
                        _ => return Err(Fail::Usage(format!("unknown flag {s}"))),
                    }
                    .to_string(),
                    None,
                ),
            };
            // --json takes an optional field list: `--json` or `--json number,title`
            if name == "json" {
                let fields = inline.or_else(|| it.next_if(|n| !n.starts_with('-') && n.chars().all(|c| c.is_ascii_alphanumeric() || c == ',')).cloned());
                a.flags.push((name, Some(fields.unwrap_or_default())));
                continue;
            }
            let value = if VALUED.contains(&name.as_str()) {
                Some(match inline {
                    Some(v) => v,
                    None => it.next().cloned().ok_or_else(|| Fail::Usage(format!("--{name} needs a value")))?,
                })
            } else {
                if inline.is_some() {
                    return Err(Fail::Usage(format!("--{name} doesn't take a value")));
                }
                None
            };
            a.flags.push((name, value));
        }
        Ok(a)
    }
    pub fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(k, _)| k == name)
    }
    pub fn get(&self, name: &str) -> Option<&str> {
        self.flags.iter().rev().find(|(k, _)| k == name).and_then(|(_, v)| v.as_deref())
    }
    pub fn all(&self, name: &str) -> Vec<&str> {
        self.flags.iter().filter(|(k, _)| k == name).filter_map(|(_, v)| v.as_deref()).collect()
    }
    /// Refuse flags this command doesn't know, so a typo doesn't silently do the default.
    pub fn only(&self, known: &[&str]) -> Out {
        const EVERYWHERE: &[&str] = &["repo", "json", "yes", "no-color", "help", "quiet"];
        match self.flags.iter().find(|(k, _)| !known.contains(&k.as_str()) && !EVERYWHERE.contains(&k.as_str())) {
            Some((k, _)) => Err(Fail::Usage(format!("unknown flag --{k}"))),
            None => Ok(()),
        }
    }
    pub fn json(&self) -> Option<Vec<String>> {
        self.get("json").map(|f| f.split(',').filter(|s| !s.is_empty()).map(String::from).collect())
    }
}

// ---- output ----

pub fn color(args: &Args) -> bool {
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() && !args.has("no-color")
}

pub fn paint(on: bool, code: &str, s: &str) -> String {
    if on {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

/// Ask before doing something; `--yes` answers for the user. With no terminal to ask in, refuse: an agent must not
/// do it silently.
pub fn confirm(args: &Args, question: &str) -> Result<bool, Fail> {
    if args.has("yes") {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        return Err(Fail::Error(format!("{question} There's no terminal to ask in: pass --yes to go ahead.")));
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
    Ok(matches!(line.trim().to_lowercase().as_str(), "y" | "yes"))
}

pub fn print_json(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

/// The main checkout of the repository holding `start`, worktrees included.
pub fn main_checkout(start: &Path) -> Result<PathBuf, String> {
    let dir = start.to_string_lossy().to_string();
    let common = crate::git_sync(&dir, &["rev-parse".into(), "--path-format=absolute".into(), "--git-common-dir".into()])
        .map_err(|_| format!("{} isn't in a git repository (use --repo)", start.display()))?;
    let common = PathBuf::from(common.trim());
    match common.file_name() {
        Some(n) if n == ".git" => Ok(common.parent().unwrap_or(&common).to_path_buf()),
        _ => Err(format!("{} is a bare repository: it has no checkout for .pretorium", common.display())),
    }
}

pub fn repo_of(args: &Args) -> Result<PathBuf, String> {
    let start = match args.get("repo").map(String::from).or_else(|| std::env::var("PRETORIUM_REPO").ok().filter(|s| !s.is_empty())) {
        Some(r) => PathBuf::from(r),
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    main_checkout(&start)
}

// ---- commands ----

fn run(raw: Vec<String>) -> Out {
    let (cmd, rest) = match raw.split_first() {
        Some((c, r)) => (c.as_str(), r.to_vec()),
        None => ("help", vec![]),
    };
    if cmd == "--version" || cmd == "-v" {
        return version();
    }
    let args = Args::parse(&rest)?;
    if args.has("help") && cmd != "help" {
        return help(&[cmd.to_string()], false);
    }
    match cmd {
        "help" | "--help" | "-h" => help(&args.pos, args.has("all")),
        "version" => version(),
        "init" => init(&args),
        "doctor" => doctor_cmd(&args),
        "skill" => skill_cmd(&args),
        "uninstall" => uninstall(&args),
        "status" | "branch" | "run" | "issue" | "pr" => commands::run(cmd, &args),
        "stage" => stage::run(&args),
        _ => Err(Fail::Usage(format!("unknown command {cmd}"))),
    }
}

fn version() -> Out {
    println!("pretorium {VERSION} (skill {})", &skill::hash(skill::SKILL)[..8]);
    if let Some(e) = install::exe() {
        println!("{}", e.display());
    }
    Ok(())
}

const AGENTS: &[&str] = &["claude", "grok", "codex", "opencode", "muse", "antigravity"];

fn init(args: &Args) -> Out {
    args.only(&["agents", "path", "dry-run", "force"])?;
    let home = install::home();
    let mut folders = skill::folders(&home);
    if let Some(list) = args.get("agents") {
        let want: Vec<&str> = list.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        if let Some(bad) = want.iter().find(|a| !AGENTS.contains(a)) {
            return Err(Fail::Usage(format!("unknown agent {bad} (known: {})", AGENTS.join(", "))));
        }
        // The first folder holds the real copy: it stays even when its own agents weren't picked
        let first = folders.remove(0);
        folders.retain(|(_, agents)| agents.iter().any(|a| want.contains(a)));
        folders.insert(0, first);
    }
    let dirs: Vec<PathBuf> = folders.iter().map(|(d, _)| d.clone()).collect();
    let steps = skill::plan(&dirs, args.has("force"));
    let exe = install::exe();
    let link = install::link_path(&home);
    let relink = exe.as_ref().filter(|e| install::bundled(e)).filter(|e| matches!(install::link_state(&link, e), install::Link::Missing | install::Link::Broken | install::Link::Other(_)));
    let on_path = install::shell_path().is_some_and(|p| p.split(':').any(|d| Path::new(d) == home.join(".local/bin")));
    let path = args.has("path") && !on_path;

    let todo: Vec<String> = steps
        .iter()
        .filter(|s| !matches!(s, skill::Step::Keep(..)))
        .map(|s| s.to_string())
        .chain(relink.map(|e| format!("link {} → {}", skill::tilde(&link), skill::tilde(e))))
        .chain(path.then(|| format!("add ~/.local/bin to PATH in {}", skill::tilde(&install::profile(&home)))))
        .collect();
    let kept: Vec<String> = steps.iter().filter(|s| matches!(s, skill::Step::Keep(..))).map(|s| s.to_string()).collect();
    let c = color(args);
    for k in &kept {
        println!("{} {k}", paint(c, "33", "!"));
    }
    if todo.is_empty() {
        println!("Already set up for {}.", folders.iter().flat_map(|(_, a)| a.iter().copied()).collect::<Vec<_>>().join(", "));
        if !on_path && !args.has("path") {
            println!("~/.local/bin isn't on your shell's PATH: pretorium init --path adds it.");
        }
        return Ok(());
    }
    println!("Pretorium will set up its skill for {}:", folders.iter().flat_map(|(_, a)| a.iter().copied()).collect::<Vec<_>>().join(", "));
    for t in &todo {
        println!("  {t}");
    }
    if args.has("dry-run") {
        return Ok(());
    }
    if !confirm(args, "Go ahead?")? {
        println!("Nothing changed.");
        return Ok(());
    }
    skill::apply(&steps)?;
    let _ = std::fs::remove_file(uninstalled_marker());
    if let Some(e) = relink {
        install::ensure_link(&link, e)?;
    }
    if path {
        install::add_to_profile(&home)?;
    }
    println!("{} Done.{}", paint(c, "32", "✓"), if path { " Open a new terminal to use pretorium there." } else { "" });
    if !on_path && !path {
        println!("~/.local/bin isn't on your shell's PATH: pretorium init --path adds it (Pretorium's terminals have it already).");
    }
    Ok(())
}

fn doctor_cmd(args: &Args) -> Out {
    args.only(&["fix", "force", "only"])?;
    if let Some(o) = args.get("only") {
        if !doctor::GROUPS.iter().any(|(k, _)| *k == o) {
            return Err(Fail::Usage(format!("--only takes cli, skill, tools or repo, not {o}")));
        }
    }
    let repo = repo_of(args).ok();
    let mut checks = doctor::run(repo.as_deref(), args.get("only"));
    if args.has("fix") {
        let mut ids: Vec<&str> = checks.iter().filter(|c| c.fixable && c.status >= Status::Warn).map(|c| c.id).collect();
        if args.has("force") && checks.iter().any(|c| c.id == "skill.modified") {
            ids.push("skill.modified");
        }
        ids.dedup();
        // Changing the shell profile and installing the skill where it wasn't both need a yes
        if ids.contains(&"cli.path") && !confirm(args, "Add ~/.local/bin to PATH in your shell profile?")? {
            ids.retain(|i| *i != "cli.path");
        }
        if ids.contains(&"skill.installed") && !confirm(args, "Install the pretorium skill where it's missing?")? {
            ids.retain(|i| *i != "skill.installed");
        }
        for (id, r) in doctor::fix(&ids, args.has("force"), repo.as_deref()) {
            match r {
                Ok(m) => eprintln!("fixed {id}: {m}"),
                Err(e) => eprintln!("couldn't fix {id}: {e}"),
            }
        }
        checks = doctor::run(repo.as_deref(), args.get("only"));
    }
    if args.json().is_some() {
        print_json(&checks);
    } else {
        print_checks(args, repo.as_deref(), &checks);
    }
    let worst = checks.iter().map(|c| c.status).max().unwrap_or(Status::Ok);
    match worst {
        Status::Fail => Err(Fail::Code(2)),
        Status::Warn => Err(Fail::Code(1)),
        _ => Ok(()),
    }
}

fn print_checks(args: &Args, repo: Option<&Path>, checks: &[doctor::Check]) {
    let c = color(args);
    println!("{}", paint(c, "2", &format!("Pretorium {VERSION}{}", repo.map(|r| format!(" · repo {}", skill::tilde(r))).unwrap_or_default())));
    for (_, title) in doctor::GROUPS {
        let rows: Vec<_> = checks.iter().filter(|x| x.group == title).collect();
        if rows.is_empty() {
            continue;
        }
        println!("\n{}", paint(c, "1", title));
        for r in rows {
            let mark = match r.status {
                Status::Ok => paint(c, "32", "✓"),
                Status::Info => paint(c, "2", "·"),
                Status::Warn => paint(c, "33", "!"),
                Status::Fail => paint(c, "31", "✗"),
            };
            let fixable = if r.fixable && r.status >= Status::Warn { paint(c, "2", "  (fixable)") } else { String::new() };
            println!("  {mark} {}{fixable}", r.message);
            if let Some(h) = &r.hint {
                println!("      {}", paint(c, "2", &format!("fix: {h}")));
            }
        }
    }
    let fails = checks.iter().filter(|x| x.status == Status::Fail).count();
    let warns = checks.iter().filter(|x| x.status == Status::Warn).count();
    let fixable = checks.iter().filter(|x| x.fixable && x.status >= Status::Warn).count();
    println!();
    if fails + warns == 0 {
        println!("{} Everything's set up.", paint(c, "32", "✓"));
    } else {
        let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
        let mut parts = vec![];
        if fails > 0 {
            parts.push(plural(fails, "failure"));
        }
        if warns > 0 {
            parts.push(plural(warns, "warning"));
        }
        let tail = if fixable > 0 { format!(" Run pretorium doctor --fix to fix {fixable} of them.") } else { String::new() };
        println!("{}.{tail}", parts.join(", "));
    }
}

fn skill_cmd(args: &Args) -> Out {
    let home = install::home();
    let sub = args.pos.first().map(String::as_str).unwrap_or("status");
    match sub {
        "status" => {
            args.only(&[])?;
            let places = skill::places(&home);
            let project = repo_of(args).ok().map(|r| skill::project_copies(&r)).unwrap_or_default();
            if args.json().is_some() {
                let project: Vec<_> = project.iter().map(|(p, s)| serde_json::json!({ "path": p, "state": s })).collect();
                print_json(&serde_json::json!({ "hash": skill::hash(skill::SKILL), "global": places, "project": project }));
                return Ok(());
            }
            let c = color(args);
            println!("pretorium skill {} (shipped with {VERSION})", &skill::hash(skill::SKILL)[..8]);
            for p in places {
                let mark = match p.state {
                    skill::State::Current => paint(c, "32", "✓"),
                    skill::State::Outdated => paint(c, "33", "!"),
                    _ => paint(c, "31", "✗"),
                };
                let link = if p.link { " (link)" } else { "" };
                println!("  {mark} {:<28} {}{link}  {}", p.agents.join(", "), p.state.word(), paint(c, "2", &skill::tilde(&p.dir)));
            }
            for (p, s) in project {
                println!("  {} project copy {}  {}", paint(c, "33", "!"), s.word(), paint(c, "2", &skill::tilde(&p)));
            }
            Ok(())
        }
        "show" => {
            print!("{}", skill::SKILL);
            Ok(())
        }
        "diff" => {
            args.only(&["agent"])?;
            let places = skill::places(&home);
            let place = match args.get("agent") {
                Some(a) => places.iter().find(|p| p.agents.contains(&a)).ok_or_else(|| Fail::Usage(format!("no skills folder for {a}")))?,
                None => places
                    .iter()
                    .find(|p| matches!(p.state, skill::State::Modified | skill::State::Outdated))
                    .ok_or_else(|| Fail::Error("Every installed copy is current: nothing to compare.".into()))?,
            };
            let installed = place.dir.join(skill::NAME).join("SKILL.md");
            if !installed.is_file() {
                return Err(Fail::NotFound(format!("{} isn't installed", skill::tilde(&installed))));
            }
            let shipped = std::env::temp_dir().join(format!("pretorium-skill-{}.md", std::process::id()));
            std::fs::write(&shipped, skill::SKILL).map_err(|e| e.to_string())?;
            let color = if color(args) { "--color=always" } else { "--color=never" };
            let st = std::process::Command::new("git").args(["diff", "--no-index", color, "--"]).arg(&installed).arg(&shipped).status();
            let _ = std::fs::remove_file(&shipped);
            match st {
                Ok(s) if s.code() == Some(0) => println!("No difference."),
                Ok(_) => {}
                Err(e) => return Err(Fail::Error(format!("couldn't run git diff: {e}"))),
            }
            Ok(())
        }
        "update" => {
            args.only(&["force"])?;
            let places = skill::places(&home);
            if places.first().is_some_and(|p| p.state == skill::State::Missing) {
                return Err(Fail::Error("The skill isn't installed: pretorium init installs it.".into()));
            }
            let dirs: Vec<PathBuf> = places.iter().map(|p| p.dir.clone()).collect();
            // Update only: folders without the skill stay without it (init adds them)
            let steps: Vec<_> = skill::plan(&dirs, args.has("force")).into_iter().filter(|s| !matches!(s, skill::Step::Link { .. })).collect();
            let todo: Vec<_> = steps.iter().filter(|s| !matches!(s, skill::Step::Keep(..))).collect();
            for s in &steps {
                println!("  {s}");
            }
            if todo.is_empty() {
                println!("Nothing to update.");
                return Ok(());
            }
            if args.has("force") && !confirm(args, "Replace the copies edited since install?")? {
                println!("Nothing changed.");
                return Ok(());
            }
            skill::apply(&steps)?;
            println!("Updated.");
            Ok(())
        }
        "remove" => {
            args.only(&[])?;
            if !confirm(args, "Remove the pretorium skill from every agent?")? {
                println!("Nothing changed.");
                return Ok(());
            }
            let gone = skill::remove(&home)?;
            for g in &gone {
                println!("removed {}", skill::tilde(g));
            }
            if gone.is_empty() {
                println!("It wasn't installed.");
            }
            Ok(())
        }
        other => Err(Fail::Usage(format!("unknown skill command {other} (status, show, diff, update, remove)"))),
    }
}

fn uninstall(args: &Args) -> Out {
    args.only(&[])?;
    let home = install::home();
    println!("This removes the pretorium skill from every agent, ~/.local/bin/pretorium, and the PATH line Pretorium added.");
    println!("Every .pretorium folder stays. Pretorium's own terminals keep the command while the app is installed.");
    if !confirm(args, "Uninstall?")? {
        println!("Nothing changed.");
        return Ok(());
    }
    for g in skill::remove(&home)? {
        println!("removed {}", skill::tilde(&g));
    }
    if let Some(e) = install::exe() {
        if install::unlink(&home, &e)? {
            println!("removed ~/.local/bin/pretorium");
        }
    }
    if install::remove_from_profile(&home)? {
        println!("removed the PATH line from {}", skill::tilde(&install::profile(&home)));
    }
    let _ = std::fs::create_dir_all(app_data());
    let _ = std::fs::write(uninstalled_marker(), "");
    println!("Done. pretorium init sets it up again.");
    Ok(())
}

const HELP: &str = "\
pretorium: the project's local issues and pull requests, and Pretorium's setup for agents.

GitHub items (#41) go through gh. Local items (L-12) live in the repository's .pretorium folder and go through
this command. Numbers can be written 12 or L-12.

Setup and health
  init                 Install the skill for your agents (asks first)    --agents a,b  --path  --dry-run  --force
  doctor               Check the CLI, skill, hooks, git, gh and repo     --fix  --force  --only cli|skill|tools|repo
  skill status         The skill's state in each agent's folder
  skill show           Print the skill this version ships
  skill diff           Compare an installed copy with the shipped one    --agent NAME
  skill update         Replace outdated copies                           --force
  skill remove         Remove the skill from every agent
  uninstall            Remove the skill, the PATH link and line
  version              CLI version and the skill's hash
  help [command]       Help; --all for everything

Repository
  status               Open issues and PRs, agents at work, GitHub sync
  branch list          Branches with ahead/behind, PR, worktree, agent   --merged
  run list             Agent runs: agent, branch, worktree, since        --all  --branch B

Issues (local)
  issue list           --state open|closed|all  --label L  --search Q  --limit N
  issue view N         --comments
  issue create         --title T  --body B | --body-file F|-  --label L
  issue edit N         --title T  --body-file F|-  --add-label L  --remove-label L
  issue comment N      --body B | --body-file F|-
  issue close N        --reason completed|\"not planned\"  --comment C
  issue reopen N
  issue develop N      Create a branch for it                            --name BR  --base B  --worktree
  issue delete N       Move it to the Trash
  issue publish N      Create it on GitHub with gh; the local one becomes read-only

Pull requests (local)
  pr list              --state open|closed|merged|all  --head B  --base B
  pr view N            --comments  --unresolved
  pr create            --head B  --base B  --title T  --body-file F|-  --draft  --issue N
  pr edit N            --title T  --body-file F|-  --base B
  pr diff N            --name-only  --stat
  pr comment N         --body-file F|-  [--path P --line L]
  pr review N          --approve | --request-changes | --comment  -b B | --body-file F|-
  pr resolve N ID...   Mark comments resolved                            --unresolve
  pr checks N          Latest local checks on its head (read-only)
  pr ready N           Draft → ready                                     --undo
  pr checkout N        Switch to its branch, or print its worktree
  pr merge N           Merge with the repo's strategy                    --merge | --squash | --rebase  --delete-branch
  pr close N           --comment C  --delete-branch
  pr reopen N
  pr publish N         Push and open it on GitHub with gh                --draft

Strategy (for the agents it starts: their prompt gives the stage's number)
  stage                The stage in this checkout, and its notes
  stage done N [TEXT]  Report stage N finished, once its note is written
  stage problem N TEXT Report that it can't be done as asked, and why
  stage clean N        Delivery: remove the worktree and branch, once main has all their work

Everywhere
  -R, --repo PATH      Another repository (default: the one you're in; also PRETORIUM_REPO)
  --json [fields]      Machine output with gh's field names
  -y, --yes            Don't ask (merge, close, delete, publish, init, uninstall)
  --no-color           Also NO_COLOR

Exit codes: 0 done, 1 failed, 2 bad usage, 4 not found. doctor: 0 good, 1 warnings, 2 failures.
";

fn help(topic: &[String], _all: bool) -> Out {
    let Some(first) = topic.first() else {
        print!("{HELP}");
        return Ok(());
    };
    // One command's lines from the reference, with the section's own heading
    let key = topic.join(" ");
    let is = |l: &str, k: &str| l.starts_with("  ") && l.trim_start().strip_prefix(k).is_some_and(|r| r.is_empty() || r.starts_with(' '));
    let lines: Vec<&str> = HELP.lines().filter(|l| is(l, &key) || (topic.len() == 1 && is(l, first))).collect();
    if lines.is_empty() {
        return Err(Fail::Usage(format!("no help for {key}")));
    }
    println!("pretorium {key}\n");
    for l in lines {
        println!("{l}");
    }
    println!("\nEverywhere: -R/--repo PATH, --json [fields], -y/--yes, --no-color");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &[&str]) -> Args {
        Args::parse(&s.iter().map(|s| s.to_string()).collect::<Vec<_>>()).ok().unwrap()
    }

    #[test]
    fn parses_flags_values_and_json() {
        let a = parse(&["12", "--title", "Fix it", "--label=ui", "--label", "bug", "-y", "--json", "number,title"]);
        assert_eq!(a.pos, vec!["12"]);
        assert_eq!(a.get("title"), Some("Fix it"));
        assert_eq!(a.all("label"), vec!["ui", "bug"]);
        assert!(a.has("yes"));
        assert_eq!(a.json(), Some(vec!["number".into(), "title".into()]));
        let b = parse(&["--json", "--state", "open"]);
        assert_eq!(b.json(), Some(vec![]));
        assert_eq!(b.get("state"), Some("open"));
        let c = parse(&["--body-file", "-", "--", "--not-a-flag"]);
        assert_eq!(c.get("body-file"), Some("-"));
        assert_eq!(c.pos, vec!["--not-a-flag"]);
        assert!(Args::parse(&["--title".to_string()]).is_err());
        assert!(parse(&["--frobnicate"]).only(&["title"]).is_err());
    }
}
