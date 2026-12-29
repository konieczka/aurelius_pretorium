//! A linked HTML/PDF opens in a dedicated WebKit view. A normal browser tab never gains file access.
use crate::{err, Res};
use std::path::{Path, PathBuf};
use tauri::{Url, Webview};

#[derive(Clone)]
pub(super) struct Artifact {
    read: PathBuf,
}

impl Artifact {
    /// The original linked file determines the grant, even when restoring the tab on another page.
    pub fn new(path: &Path) -> Res<Self> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        if !path.is_absolute() || !path.is_file() || !matches!(ext.as_str(), "html" | "htm" | "pdf") {
            return Err("Can't preview this file.".into());
        }
        let file = path.canonicalize().map_err(err)?;
        let dir = path.parent().ok_or("no parent folder")?.canonicalize().map_err(err)?;
        // A report can reference neighboring assets. Never grant the filesystem root or follow a link
        // out of the report's folder to grant a different folder.
        let read = if ext == "pdf" || dir.parent().is_none() || !file.starts_with(&dir) { file } else { dir };
        Ok(Self { read })
    }

    /// WebKit checks the literal URL against the read grant before even asking the navigation delegate.
    /// Use the same spelling for both, including for links through /tmp and /var on macOS.
    pub fn target(&self, url: &Url) -> Option<Url> {
        if url.scheme() != "file" || url.host_str().is_some() {
            return None;
        }
        let file = url.to_file_path().ok()?.canonicalize().ok()?;
        if !file.starts_with(&self.read) || !file.is_file() {
            return None;
        }
        let mut target = Url::from_file_path(file).ok()?;
        target.set_query(url.query());
        target.set_fragment(url.fragment());
        Some(target)
    }

    pub fn allows(&self, url: &Url) -> bool {
        self.target(url).is_some()
    }

    #[cfg(target_os = "macos")]
    pub async fn load(&self, wv: &Webview, url: Url) -> Res<()> {
        use objc2_foundation::{NSString, NSURL};
        use objc2_web_kit::WKWebView;
        let read = self.read.to_str().ok_or("Invalid file path")?.to_owned();
        let (tx, rx) = tokio::sync::oneshot::channel();
        wv.with_webview(move |v| unsafe {
            let view = &*(v.inner() as *const WKWebView);
            // Start blank, then remove Tauri's scripts and native bridge before any local content loads.
            let controller = view.configuration().userContentController();
            controller.removeAllUserScripts();
            controller.removeScriptMessageHandlerForName(&NSString::from_str("ipc"));
            let access = NSURL::fileURLWithPath(&NSString::from_str(&read));
            let started = NSURL::URLWithString(&NSString::from_str(url.as_str()))
                .is_some_and(|file| view.loadFileURL_allowingReadAccessToURL(&file, &access).is_some());
            let _ = tx.send(started);
        }).map_err(err)?;
        if rx.await.unwrap_or(false) { Ok(()) } else { Err("Can't load the local preview.".into()) }
    }

    #[cfg(not(target_os = "macos"))]
    pub async fn load(&self, _: &Webview, _: Url) -> Res<()> {
        Err("Local browser previews require macOS.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn local_navigation_is_scoped_to_the_original_report() {
        let root = std::env::temp_dir().join(format!("pretorium-artifacts-{}", std::process::id()));
        let dir = root.join("report");
        fs::create_dir_all(dir.join("pages")).unwrap();
        let report = dir.join("map #1.HTM");
        let detail = dir.join("pages/detail.html");
        let outside = root.join("private.html");
        let pdf = dir.join("findings.pdf");
        for path in [&report, &detail, &outside, &pdf] {
            fs::write(path, "test").unwrap();
        }
        let url = |p: &Path| Url::from_file_path(p).unwrap();
        let preview = Artifact::new(&report).unwrap();
        assert!(preview.allows(&url(&report)));
        assert!(preview.allows(&url(&detail).join("?view=full#chart").unwrap()));
        assert!(!preview.allows(&url(&dir)));
        assert!(!preview.allows(&url(&outside)));
        assert!(!preview.allows(&url(&report).join("../private.html").unwrap()));
        for u in ["https://example.org/", "file://elsewhere/tmp/map.html", "tauri://localhost/", "asset://localhost/tmp/a", "data:text/html,test", "mailto:a@b"] {
            assert!(!preview.allows(&u.parse().unwrap()), "{u}");
        }
        #[cfg(unix)]
        {
            let alias = root.join("alias");
            std::os::unix::fs::symlink(&dir, &alias).unwrap();
            let path = alias.join("map #1.HTM");
            let link = url(&path).join("?view=full%20size#chart").unwrap();
            let target = Artifact::new(&path).unwrap().target(&link).unwrap();
            assert_eq!(target.to_file_path().unwrap(), report.canonicalize().unwrap());
            assert_eq!(target.query(), link.query());
            assert_eq!(target.fragment(), link.fragment());
            let link = dir.join("linked.html");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(!preview.allows(&url(&link)));
            assert!(!Artifact::new(&link).unwrap().allows(&url(&report)));
        }
        let document = Artifact::new(&pdf).unwrap();
        assert!(document.allows(&url(&pdf).join("#page=3").unwrap()));
        assert!(!document.allows(&url(&report)));
        assert!(Artifact::new(&dir).is_err());
        assert!(Artifact::new(&dir.join("missing.html")).is_err());
        let source = dir.join("source.js");
        fs::write(&source, "test").unwrap();
        assert!(Artifact::new(&source).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
