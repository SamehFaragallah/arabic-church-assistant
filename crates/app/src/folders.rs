//! Where the app's folder and the data folder are (the old server.js 1-30 and electron/main.js 19-33).
//!
//! The app's folder holds `web\`, `web-dev\`, `data\`, `engine\` and `assets\`, beside the program. Run through cargo,
//! `ACA_ROOT` stands in for it, else the workspace folder. The data folder is `VF_DATA_DIR` (a data folder and
//! settings.json of their own, for trying things out without touching the church's), else `data` in the app's folder;
//! a Mac app cannot write inside itself, so its data is in `~/Library/Application Support/Arabic Church Assistant/data`,
//! which gets the Bibles, fonts and song list it comes with.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Folders {
    /// The app's folder (`web\`, `engine\`, `assets\`, the Bibles in `data\`).
    pub root: PathBuf,
    /// What this church keeps (settings.json is beside the app when this is the app's own `data\`).
    pub data: PathBuf,
}

/// The pages are there: it is the app's folder.
fn is_root(d: &Path) -> bool {
    d.join("web").join("remote.html").is_file()
}

fn absolute(p: PathBuf) -> PathBuf {
    std::path::absolute(&p).unwrap_or(p)
}

fn env_path(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

impl Folders {
    /// As the app finds them: `root` / `data` when given (the command line), else `ACA_ROOT` / `VF_DATA_DIR`, else the
    /// program's own folder (or the one above it, for a `bin\` folder), else the workspace's.
    pub fn find(root: Option<PathBuf>, data: Option<PathBuf>) -> Folders {
        let root = absolute(root.or_else(|| env_path("ACA_ROOT")).unwrap_or_else(program_root));
        let data = match data.or_else(|| env_path("VF_DATA_DIR")) {
            Some(d) => absolute(d),
            None => mac_data(&root).unwrap_or_else(|| root.join("data")),
        };
        Folders { root, data }
    }

    /// Whether this program is the app folder's own (`<app>\Arabic Church Assistant.exe`, or in its `bin\`; a Mac: inside
    /// its `.app`): only then may an update put new files in and start it again. Never a program cargo built (it runs
    /// from `target\…`) nor an app folder that is a cargo workspace (the developer's own), as the old app never updated
    /// a git checkout. (A program run from elsewhere with `--root` would put the files in and start itself again, still
    /// old, over and over.)
    pub fn updatable(&self) -> bool {
        if self.root.join("Cargo.toml").exists() {
            return false;
        }
        let Some(exe) = std::env::current_exe().ok().and_then(|e| std::fs::canonicalize(e).ok()) else { return false };
        if cfg!(target_os = "macos") {
            return aca_net::updater::mac_bundle(&exe).is_some();
        }
        let (Some(dir), Ok(root)) = (exe.parent(), std::fs::canonicalize(&self.root)) else { return false };
        dir == root || (dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) && dir.parent() == Some(root.as_path()))
    }
}

fn program_root() -> PathBuf {
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let ws = absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".."));
    root_of(exe_dir.as_deref(), &ws)
}

/// The app's folder for a program in `exe_dir`: that folder, the one above it (a `bin\` folder), a Mac app's
/// `Contents/Resources/app` (the program in `Contents/MacOS`, as tools/build-mac.sh makes it and as the old app was),
/// else the workspace `ws`, else the program's folder.
fn root_of(exe_dir: Option<&Path>, ws: &Path) -> PathBuf {
    if let Some(d) = exe_dir {
        if is_root(d) {
            return d.to_path_buf();
        }
        if let Some(up) = d.parent().filter(|u| is_root(u)) {
            return up.to_path_buf();
        }
        if let Some(app) = d.parent().map(|c| c.join("Resources").join("app")).filter(|r| is_root(r)) {
            return app;
        }
    }
    if is_root(ws) {
        return ws.to_path_buf();
    }
    exe_dir.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

/// A Mac app (inside `….app/Contents`) keeps its data in Application Support, seeded once from what it comes with (not
/// Tasbe7na's songs.db nor the channels every video database gets: those are read where they are, in the app).
fn mac_data(root: &Path) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") || !root.ancestors().any(|a| a.extension().is_some_and(|e| e == "app")) {
        return None;
    }
    let home = env_path("HOME")?;
    let dir = home.join("Library").join("Application Support").join("Arabic Church Assistant").join("data");
    if let Err(e) = seed(&root.join("data"), &dir) {
        eprintln!("Could not set up {}: {e}", dir.display());
    }
    Some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_folder_of_each_layout() {
        let t = std::env::temp_dir().join(format!("aca-app-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let page = |d: &Path| {
            std::fs::create_dir_all(d.join("web")).unwrap();
            std::fs::write(d.join("web").join("remote.html"), "<html>").unwrap();
        };
        let none = t.join("no-workspace");
        // Windows: the program beside web\, or in its bin\
        let win = t.join("Arabic Church Assistant");
        page(&win);
        std::fs::create_dir_all(win.join("bin")).unwrap();
        assert_eq!(root_of(Some(&win), &none), win);
        assert_eq!(root_of(Some(&win.join("bin")), &none), win);
        // a Mac app: Contents/MacOS/<program>, the files in Contents/Resources/app
        let contents = t.join("Arabic Church Assistant.app").join("Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        page(&contents.join("Resources").join("app"));
        assert_eq!(root_of(Some(&contents.join("MacOS")), &none), contents.join("Resources").join("app"));
        // a program cargo built: the workspace; nothing found: the program's folder
        let elsewhere = t.join("target").join("fast");
        std::fs::create_dir_all(&elsewhere).unwrap();
        assert_eq!(root_of(Some(&elsewhere), &win), win);
        assert_eq!(root_of(Some(&elsewhere), &none), elsewhere);
        let _ = std::fs::remove_dir_all(&t);
    }
}

fn seed(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        if name == "songs.db" || name == "songs-given.json" {
            continue;
        }
        let (s, d) = (e.path(), to.join(&name));
        if e.file_type()?.is_dir() {
            seed(&s, &d)?;
        } else if !d.exists() {
            std::fs::copy(&s, &d)?;
        }
    }
    Ok(())
}
