//! A Mac's disks: its own (what Spotlight knows of it, else a walk of the person's folder) and those put into it, each
//! gone over folder by folder.
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use super::{Drive, KINDS, Walk, is_likely, is_programs, lock, ms};

/// The folders still to be read, the ones nearest to the top first; deeper than this the last found first (all the
/// folders of a disk would be waiting here at once otherwise).
const NEAR: usize = 5;
#[derive(Default)]
pub(super) struct Left {
    near: [VecDeque<PathBuf>; NEAR + 1],
    deep: Vec<PathBuf>,
    /// Spotlight is asked first
    ask: bool,
}
impl Left {
    fn next(&mut self) -> Option<(PathBuf, usize)> {
        self.near.iter_mut().enumerate().find_map(|(far, q)| q.pop_front().map(|d| (d, far))).or_else(|| self.deep.pop().map(|d| (d, NEAR + 1)))
    }
    fn put(&mut self, d: PathBuf, far: usize) {
        match self.near.get_mut(far) {
            Some(q) => q.push_back(d),
            None => self.deep.push(d),
        }
    }
}

pub(super) fn is_there(p: &Path) -> bool {
    p.symlink_metadata().is_ok()
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// The computer's own disk, by the person's folder on it, and every other in /Volumes. (The own one is there too, as a link
/// to `/`; the network's disks and Time Machine's are left out.)
pub(super) fn drives() -> Vec<Drive> {
    let mut out = vec![Drive { id: "own".into(), root: "/".into(), label: String::new(), cloud: false }];
    for v in std::fs::read_dir("/Volumes").into_iter().flatten().flatten() {
        let (p, name) = (v.path(), v.file_name().to_string_lossy().into_owned());
        if name.starts_with(['.']) || name.starts_with("com.apple.TimeMachine") || !v.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Some(number) = local(&p) else { continue };
        if ["Backups.backupdb", ".com.apple.timemachine.donotpresent", "backup_manifest.plist"].iter().any(|b| p.join(b).exists()) {
            continue;
        }
        out.push(Drive { id: format!("{name} {number}"), root: p, label: name, cloud: false });
    }
    out
}
/// The disk's own number, when it is in this computer and not on the network.
#[cfg(target_os = "macos")]
fn local(p: &Path) -> Option<u64> {
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 || s.f_flags & libc::MNT_LOCAL as u32 == 0 {
        return None;
    }
    p.metadata().ok().map(|m| m.dev())
}
#[cfg(not(target_os = "macos"))]
fn local(p: &Path) -> Option<u64> {
    p.metadata().ok().map(|m| m.dev())
}

pub(super) fn start(d: &Drive, made_up: bool) -> Left {
    let mut l = Left::default();
    if made_up || !d.label.is_empty() {
        l.put(d.root.clone(), 0);
        return l;
    }
    l.ask = cfg!(target_os = "macos");
    let h = home();
    for n in ["Desktop", "Documents", "Downloads", "Library/Mobile Documents", "Library/CloudStorage"] {
        l.put(h.join(n), 0);
    }
    l.put(h, 1);
    l
}

pub(super) fn walk(w: &Walk) {
    // (behind everything else that wants the processor or the disk)
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    if std::mem::take(&mut lock(&w.left).ask) && asked(w) {
        *lock(&w.left) = Left::default();
        return;
    }
    let h = home();
    let mut low = false;
    loop {
        let Some((dir, far)) = lock(&w.left).next() else { return };
        if far > NEAR && !low {
            low = true;
            #[cfg(target_os = "macos")]
            unsafe {
                libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_BACKGROUND, 0);
            }
        }
        let began = w.begin(dir.clone());
        let (mut sub, mut files) = (Vec::new(), 0);
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            files += 1;
            let name = e.file_name();
            let Ok(t) = e.file_type() else { continue };
            // (Keynote's files are folders now and then)
            if by_name(&name) && (t.is_file() || t.is_dir()) {
                file(w, &e.path());
            } else if t.is_dir() {
                let s = name.to_string_lossy();
                // (a program is a folder too, and so are the Photos and Music libraries)
                let pack = ["app", "photoslibrary", "musiclibrary", "bundle", "framework", "fcpbundle", "imovielibrary", "backupdb"].iter().any(|x| Path::new(&name).extension().is_some_and(|e| e.eq_ignore_ascii_case(x)));
                let own = dir == h && (s == "Library" || ["Desktop", "Documents", "Downloads"].contains(&s.as_ref()));
                if !is_programs(&s) && !pack && !own {
                    sub.push((e.path(), is_likely(&s)));
                }
            }
        }
        if !w.end(began, files) {
            return;
        }
        let mut l = lock(&w.left);
        if far + 1 > NEAR {
            sub.reverse();
        }
        sub.into_iter().for_each(|(d, likely)| l.put(d, if likely { 1 } else { far + 1 }));
    }
}
/// (only Windows can take a read back; here the search goes on without the thread)
pub(super) fn stop(_: &JoinHandle<()>) {}

fn by_name(n: &OsStr) -> bool {
    Path::new(n).extension().is_some_and(|e| KINDS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}
fn file(w: &Walk, p: &Path) {
    let Ok(m) = p.symlink_metadata() else { return };
    // (a folder that is a Keynote file: as large as what is in it, more or less)
    let size = if m.is_dir() { std::fs::read_dir(p).into_iter().flatten().flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum() } else { m.len() };
    #[cfg(target_os = "macos")]
    // (a file iCloud keeps, that is not here: SF_DATALESS)
    let online = std::os::macos::fs::MetadataExt::st_flags(&m) & 0x4000_0000 != 0;
    #[cfg(not(target_os = "macos"))]
    let online = false;
    let t = m.modified().map_or_else(|_| m.mtime().max(0) as u64 * 1000, ms);
    w.file(p.to_path_buf(), t, size, online);
}

/// What Spotlight knows of the computer's own disk; false when it knows of nothing (it can be off).
fn asked(w: &Walk) -> bool {
    let ask: Vec<String> = KINDS.iter().map(|k| format!("kMDItemFSName == \"*.{k}\"c")).collect();
    let Ok(o) = std::process::Command::new("/usr/bin/mdfind").arg("-0").arg(ask.join(" || ")).output() else { return false };
    let mut any = false;
    for p in o.stdout.split(|&b| b == 0).filter(|p| !p.is_empty()).map(|p| Path::new(OsStr::from_bytes(p))) {
        // (the other disks are gone over by themselves; the system's and the programs' own are nobody's)
        let not = ["/Volumes", "/System", "/Library", "/Applications", "/private", "/usr", "/opt"].iter().any(|x| p.starts_with(x));
        let hid = p.parent().is_some_and(|d| d.components().any(|c| is_programs(&c.as_os_str().to_string_lossy()) || Path::new(c.as_os_str()).extension().is_some_and(|e| e == "app")));
        let lib = p.starts_with(home().join("Library")) && !["Library/Mobile Documents", "Library/CloudStorage"].iter().any(|l| p.starts_with(home().join(l)));
        if !not && !hid && !lib && by_name(p.file_name().unwrap_or_default()) {
            file(w, p);
            any = true;
        }
    }
    any
}
