//! The git repos inside a workspace's folder: the folder itself if it is one, and any found below it.

use std::path::{Path, PathBuf};

/// Dependency and build folders.
const SKIP_DIRS: &[&str] = &["node_modules", "target", "dist", "build", "out", "vendor", "__pycache__", "venv", ".venv", "Pods", "DerivedData"];

/// How far below the folder to look. Deeper than this, a repo is someone's vendored checkout, not a project.
const DEPTH: usize = 3;

/// Repos at or below `root`, sorted. A folder with `.git` (a directory, or a file in a linked worktree or submodule)
/// is one; nothing below a repo is looked at, and neither are dependency or build folders nor hidden ones.
pub fn find(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut dirs: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = dirs.pop() {
        if dir.join(".git").exists() {
            out.push(dir.to_string_lossy().into_owned());
            continue;
        }
        if depth == DEPTH {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.file_type().is_ok_and(|t| t.is_dir()) && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                dirs.push((e.path(), depth + 1));
            }
        }
    }
    out.sort();
    out
}

#[tauri::command]
pub async fn find_repos(root: String) -> crate::Res<Vec<String>> {
    crate::blocking(move || Ok(find(Path::new(&root)))).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_nested_repos_but_not_inside_one_or_in_dependencies() {
        let root = std::env::temp_dir().join(format!("fc-repos-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["api/.git", "api/inner/.git", "apps/web/.git", "node_modules/pkg/.git", ".hidden/x/.git", "a/b/c/d/.git", "docs"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::create_dir_all(root.join("wt")).unwrap();
        fs::write(root.join("wt/.git"), "gitdir: elsewhere").unwrap(); // a linked worktree
        let s = |p: &str| root.join(p).to_string_lossy().into_owned();
        assert_eq!(find(&root), vec![s("api"), s("apps/web"), s("wt")]);
        fs::create_dir_all(root.join(".git")).unwrap(); // the folder itself is a repo: that's the only one
        assert_eq!(find(&root), vec![root.to_string_lossy().into_owned()]);
        fs::remove_dir_all(&root).unwrap();
    }
}
