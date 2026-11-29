//! Putting `pretorium` on PATH. The CLI is the app's own binary, run through a symlink named `pretorium` (see
//! `cli::from_argv`), so an update that replaces the app updates the CLI with it. At launch the app links
//! `~/.local/bin/pretorium` to itself, and Pretorium terminals get a private folder holding the same link.
use std::path::{Path, PathBuf};

use crate::{err, Res};

pub const MARK: &str = "# Added by Pretorium: puts the pretorium command on PATH";

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

pub fn exe() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| std::fs::canonicalize(p).ok())
}

/// Running from an installed app: not a dev build, not a disk image, not a translocated copy that disappears.
pub fn bundled(exe: &Path) -> bool {
    let s = exe.to_string_lossy();
    s.contains(".app/Contents/MacOS/") && !s.contains("/AppTranslocation/") && !s.starts_with("/Volumes/")
}

pub fn link_path(home: &Path) -> PathBuf {
    home.join(".local/bin/pretorium")
}

#[derive(Debug, PartialEq)]
pub enum Link {
    Ours,
    Missing,
    Broken,
    Other(PathBuf),   // another copy of the app (moved, or a dev build)
    Foreign(PathBuf), // something that isn't ours: never touched
}

/// Is the app binary at `p` (an app bundle's main binary, or a dev build)?
fn looks_like_app(p: &Path) -> bool {
    let s = p.to_string_lossy();
    (s.contains(".app/Contents/MacOS/") && p.parent().and_then(|d| d.parent()).is_some_and(|c| c.join("Info.plist").is_file()) && s.contains("Pretorium"))
        || p.file_name().is_some_and(|n| n == "fleet_command")
}

pub fn link_state(link: &Path, exe: &Path) -> Link {
    let Ok(meta) = std::fs::symlink_metadata(link) else { return Link::Missing };
    if !meta.file_type().is_symlink() {
        return Link::Foreign(link.to_path_buf());
    }
    match std::fs::canonicalize(link) {
        Err(_) => Link::Broken,
        Ok(t) if t == exe => Link::Ours,
        Ok(t) if looks_like_app(&t) => Link::Other(t),
        Ok(t) => Link::Foreign(t),
    }
}

/// Point `link` at `exe` unless something foreign holds the name. Returns whether it changed anything.
pub fn ensure_link(link: &Path, exe: &Path) -> Res<bool> {
    match link_state(link, exe) {
        Link::Ours | Link::Foreign(_) => Ok(false),
        state => {
            if state != Link::Missing {
                std::fs::remove_file(link).map_err(err)?;
            }
            std::fs::create_dir_all(link.parent().ok_or("no folder")?).map_err(err)?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(exe, link).map_err(err)?;
            Ok(true)
        }
    }
}

/// At launch: link the app's private bin folder (every build), and ~/.local/bin (installed apps only, so a dev
/// build never takes it from the real app). Returns the private folder, for terminals' PATH.
pub fn on_launch(app_data: &Path) -> Option<PathBuf> {
    let exe = exe()?;
    let bin = app_data.join("bin");
    if let Err(e) = ensure_link(&bin.join("pretorium"), &exe) {
        eprintln!("cli: {e}");
    }
    // Not after `pretorium uninstall` (until `init`)
    if bundled(&exe) && !app_data.join("cli-uninstalled").exists() {
        if let Err(e) = ensure_link(&link_path(&home()), &exe) {
            eprintln!("cli: {e}");
        }
    }
    Some(bin)
}

/// The login shell's own PATH, as a new terminal outside Pretorium gets it.
pub fn shell_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mut cmd = std::process::Command::new(shell);
    cmd.args(["-ilc", r#"printf "__FC__%s__FC__" "$PATH""#])
        .env_clear()
        .envs(crate::clean_env())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    crate::usage::output_within(cmd, std::time::Duration::from_secs(5))
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split("__FC__").nth(1).map(String::from))
        .filter(|p| !p.is_empty())
}

/// The first `pretorium` a shell with `path` would run.
pub fn first_on_path(path: &str) -> Option<PathBuf> {
    path.split(':').map(|d| Path::new(d).join("pretorium")).find(|p| p.exists())
}

/// The profile file the login shell reads.
pub fn profile(home: &Path) -> PathBuf {
    let shell = std::env::var("SHELL").unwrap_or_default();
    home.join(if shell.ends_with("bash") { ".bash_profile" } else { ".zprofile" })
}

/// Add ~/.local/bin to PATH in the shell profile, once.
pub fn add_to_profile(home: &Path) -> Res<PathBuf> {
    let file = profile(home);
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    if !text.contains(MARK) {
        let sep = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
        std::fs::write(&file, format!("{text}{sep}\n{MARK}\nexport PATH=\"$HOME/.local/bin:$PATH\"\n")).map_err(err)?;
    }
    Ok(file)
}

/// Undo `add_to_profile`: the marker line and the line after it.
pub fn remove_from_profile(home: &Path) -> Res<bool> {
    let file = profile(home);
    let Ok(text) = std::fs::read_to_string(&file) else { return Ok(false) };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let Some(i) = lines.iter().position(|l| l.trim_end() == MARK) else { return Ok(false) };
    let end = (i + 2).min(lines.len());
    let start = if i > 0 && lines[i - 1].trim().is_empty() { i - 1 } else { i };
    let out: String = lines[..start].iter().chain(&lines[end..]).copied().collect();
    std::fs::write(&file, out).map_err(err)?;
    Ok(true)
}

/// Remove ~/.local/bin/pretorium if it's a link to a copy of the app.
pub fn unlink(home: &Path, exe: &Path) -> Res<bool> {
    let link = link_path(home);
    match link_state(&link, exe) {
        Link::Ours | Link::Other(_) | Link::Broken => std::fs::remove_file(&link).map(|_| true).map_err(err),
        _ => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("pretorium-install-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(d).unwrap()
    }

    #[test]
    fn links_once_and_never_touches_a_foreign_file() {
        let d = dir();
        let exe = d.join("Pretorium.app/Contents/MacOS/fleet_command");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        std::fs::write(d.join("Pretorium.app/Contents/Info.plist"), "").unwrap();
        let link = d.join("bin/pretorium");
        assert!(ensure_link(&link, &exe).unwrap());
        assert_eq!(link_state(&link, &exe), Link::Ours);
        assert!(!ensure_link(&link, &exe).unwrap());

        // The app moved: the old link now points at nothing, and is replaced
        let moved = d.join("Apps/Pretorium.app/Contents/MacOS/fleet_command");
        std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
        std::fs::write(&moved, "").unwrap();
        std::fs::write(d.join("Apps/Pretorium.app/Contents/Info.plist"), "").unwrap();
        assert!(matches!(link_state(&link, &moved), Link::Other(_)));
        assert!(ensure_link(&link, &moved).unwrap());
        assert_eq!(link_state(&link, &moved), Link::Ours);

        let foreign = d.join("bin2/pretorium");
        std::fs::create_dir_all(foreign.parent().unwrap()).unwrap();
        std::fs::write(&foreign, "#!/bin/sh").unwrap();
        assert!(!ensure_link(&foreign, &exe).unwrap());
        assert_eq!(std::fs::read_to_string(&foreign).unwrap(), "#!/bin/sh");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn profile_line_goes_in_once_and_comes_out_clean() {
        let d = dir();
        std::env::set_var("SHELL", "/bin/zsh");
        std::fs::write(d.join(".zprofile"), "eval \"$(brew shellenv)\"\n").unwrap();
        add_to_profile(&d).unwrap();
        add_to_profile(&d).unwrap();
        let text = std::fs::read_to_string(d.join(".zprofile")).unwrap();
        assert_eq!(text.matches(MARK).count(), 1);
        assert!(remove_from_profile(&d).unwrap());
        assert_eq!(std::fs::read_to_string(d.join(".zprofile")).unwrap(), "eval \"$(brew shellenv)\"\n");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn only_installed_apps_count_as_bundled() {
        assert!(bundled(Path::new("/Applications/Pretorium.app/Contents/MacOS/fleet_command")));
        assert!(!bundled(Path::new("/private/var/folders/x/AppTranslocation/y/d/Pretorium.app/Contents/MacOS/fleet_command")));
        assert!(!bundled(Path::new("/Volumes/Pretorium/Pretorium.app/Contents/MacOS/fleet_command")));
        assert!(!bundled(Path::new("/Users/me/dev/src-tauri/target/debug/fleet_command")));
    }
}
