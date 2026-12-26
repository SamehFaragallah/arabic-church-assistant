//! The presentation files on this computer. The user: "It should search the entire computer and show the most recent 5
//! powerpoint slides (show all extension types, including keynotes and other ppt files)"; "it should also check other
//! drives and flash drives too".
//!
//! What the last search found is known at once (a small file), and a search goes over every drive again beside whatever the
//! program is doing: one thread for each drive, so that a slow stick holds up nobody, the folders people keep things in
//! first, and all of it at the lowest priorities there are, because a church service may be running. A stick put in later is
//! gone over by itself, and its files leave the list when it is pulled out. No file is opened: a file in the cloud would be
//! downloaded by that.
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
#[path = "windows.rs"]
mod os;
#[cfg(not(windows))]
#[path = "unix.rs"]
mod os;

/// A presentation on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    /// the file's name without its extension
    pub name: String,
    /// "pptx"
    pub ext: String,
    /// when it was last changed (ms since 1970)
    pub modified: u64,
    pub size: u64,
    /// a file kept in the cloud (OneDrive, Google Drive, iCloud) that is not on this disk: opening it downloads it
    pub online: bool,
    /// the drive it is on, when that is not the computer's own: "E: · SANDISK"
    pub drive: String,
}

/// PowerPoint's own (shows and templates too), LibreOffice's, Keynote's.
pub const KINDS: [&str; 11] = ["pptx", "pptm", "ppsx", "ppsm", "potx", "potm", "ppt", "pps", "pot", "odp", "key"];

/// A drive searched within this time is not searched again by itself.
const ENOUGH: u64 = 60 * 60 * 1000;
/// How often whoever shows the list is told that it grew.
const TELL: Duration = Duration::from_millis(300);
/// How long `list` may take to look whether the files are still there, and for how long it believes what it saw.
const LOOK: Duration = Duration::from_millis(20);
const BELIEVE: Duration = Duration::from_secs(4);
/// Drives gone over at once.
const AT_ONCE: usize = 4;
/// A folder that has not answered in this time is passed over (a disk with bad places tries for long; one that was asleep
/// needs ten seconds to turn), and one that cannot be stopped either is left to itself after this much.
const STUCK: Duration = Duration::from_secs(15);
const LOST: Duration = Duration::from_secs(20);
/// A drive with this many of them is given up.
const HOPELESS: usize = 5;

/// A drive that is there now.
#[derive(Clone, Debug, PartialEq)]
struct Drive {
    /// another stick in the same place has another one
    id: String,
    root: PathBuf,
    /// what people call it; empty: the computer's own
    label: String,
    /// its files are in the cloud, and it does not say which of them are here (Google Drive's disk)
    cloud: bool,
}

struct Entry {
    f: Found,
    /// the drive's id
    on: Arc<str>,
    /// the walk that saw it last
    seen: u64,
    looked: Option<Instant>,
    gone: bool,
}

#[derive(Default)]
struct State {
    files: HashMap<PathBuf, Entry>,
    /// the drives that were there at the last look, by id, and when each was last gone over to its end (ms since 1970)
    drives: Vec<(Arc<str>, u64)>,
    /// to be gone over, and those that are being
    waiting: VecDeque<Drive>,
    walking: Vec<Arc<str>>,
    /// a thread tends the walks; how many searches were asked for that are not with it yet
    tended: bool,
    asked: usize,
    /// which walk this is
    nth: u64,
    /// a drive came or went, files left the list with it, and nobody was told yet
    news: bool,
    less: bool,
}

pub struct Finder {
    cache: PathBuf,
    changed: Arc<dyn Fn() + Send + Sync>,
    state: Mutex<State>,
    /// a look at the drives is on its way
    looking: Arc<(Mutex<bool>, Condvar)>,
    /// folders taken for drives, instead of the computer's
    only: Option<Vec<PathBuf>>,
    /// how many folders and files were gone over since the program started
    count: Arc<[AtomicU64; 2]>,
}

/// One drive being gone over.
struct Walk {
    drive: Drive,
    on: Arc<str>,
    nth: u64,
    finder: Arc<Finder>,
    /// the folders still to be read
    left: Mutex<os::Left>,
    /// when the folder it is at was begun (ms since `start`; 0: at none), and which one
    at: AtomicU64,
    here: Mutex<PathBuf>,
    start: Instant,
    /// the folders that did not answer
    unread: Mutex<Vec<PathBuf>>,
    grew: Arc<AtomicBool>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
fn now() -> u64 {
    ms(SystemTime::now())
}

impl Finder {
    /// Knows at once what the last search found (`cache`: a small file of its own); searches nothing by itself.
    /// `changed` is called from another thread when the list changes, a few times a second at most, and when a search ends.
    pub fn new(cache: PathBuf, changed: Arc<dyn Fn() + Send + Sync>) -> Arc<Finder> {
        Self::within(None, cache, changed)
    }
    /// The same with these folders for drives: the first is the computer's own, any other may come and go.
    pub fn new_in(folders: Vec<PathBuf>, cache: PathBuf, changed: Arc<dyn Fn() + Send + Sync>) -> Arc<Finder> {
        Self::within(Some(folders), cache, changed)
    }
    fn within(only: Option<Vec<PathBuf>>, cache: PathBuf, changed: Arc<dyn Fn() + Send + Sync>) -> Arc<Finder> {
        let state = std::fs::read(&cache).ok().and_then(|b| remembered(&b)).unwrap_or_default();
        Arc::new(Finder { cache, changed, state: Mutex::new(state), looking: Arc::default(), only, count: Arc::default() })
    }
    fn drives(&self) -> Vec<Drive> {
        let Some(only) = &self.only else { return os::drives() };
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        only.iter().enumerate().filter(|(_, p)| p.is_dir()).map(|(i, p)| Drive { id: p.to_string_lossy().into_owned(), root: p.clone(), label: if i == 0 { String::new() } else { name(p) }, cloud: false }).collect()
    }

    /// Goes over the computer's drives in the background, but for those gone over within the hour, unless `again`.
    pub fn search(self: &Arc<Self>, again: bool) {
        lock(&self.state).asked += 1;
        let me = self.clone();
        // (asking a drive what it is can take a while: not here)
        let went = std::thread::Builder::new().name("decks-search".into()).spawn(move || {
            me.met(me.drives(), again);
            lock(&me.state).asked -= 1;
            me.tend();
        });
        if went.is_err() {
            lock(&self.state).asked -= 1;
        }
    }

    /// For a timer, every few seconds while the list is shown: whether a drive was put in or pulled out since the last call.
    /// A new one is gone over by itself; the files of one that is gone have left the list. (Cheap: the drives are asked
    /// what they are on another thread; one that does not answer at once is told of at the next call.)
    pub fn drives_changed(self: &Arc<Self>) -> bool {
        let (on, done) = &*self.looking;
        let mut busy = lock(on);
        if !*busy {
            let me = self.clone();
            *busy = std::thread::Builder::new()
                .name("decks-drives".into())
                .spawn(move || {
                    me.met(me.drives(), false);
                    *lock(&me.looking.0) = false;
                    me.looking.1.notify_all();
                    me.tend();
                })
                .is_ok();
        }
        let _ = done.wait_timeout_while(busy, Duration::from_millis(40), |b| *b);
        std::mem::take(&mut lock(&self.state).news)
    }

    pub fn searching(&self) -> bool {
        let s = lock(&self.state);
        s.tended || s.asked > 0
    }
    /// How many folders and files were gone over so far.
    pub fn looked(&self) -> (u64, u64) {
        (self.count[0].load(Ordering::Relaxed), self.count[1].load(Ordering::Relaxed))
    }

    /// Newest first, files that are gone left out. (The disk is asked about them, for 20 ms at the most: what was not
    /// asked about by then is taken as it was.)
    pub fn list(&self) -> Vec<Found> {
        self.newest(usize::MAX)
    }
    /// The first `n` of the list.
    pub fn newest(&self, n: usize) -> Vec<Found> {
        let mut all: Vec<(u64, PathBuf, bool)> = {
            let s = lock(&self.state);
            let fresh = |e: &Entry| e.looked.is_some_and(|t| t.elapsed() < BELIEVE);
            s.files.values().filter(|e| !(e.gone && fresh(e))).map(|e| (e.f.modified, e.f.path.clone(), fresh(e))).collect()
        };
        all.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let start = Instant::now();
        let mut looked: Vec<(PathBuf, bool)> = Vec::new();
        let mut out: Vec<PathBuf> = Vec::new();
        for (_, p, fresh) in all {
            if out.len() >= n {
                break;
            }
            if !fresh && start.elapsed() < LOOK {
                let there = os::is_there(&p);
                looked.push((p.clone(), there));
                if !there {
                    continue;
                }
            }
            out.push(p);
        }
        let mut s = lock(&self.state);
        for (p, there) in looked {
            if let Some(e) = s.files.get_mut(&p) {
                (e.looked, e.gone) = (Some(Instant::now()), !there);
            }
        }
        out.iter().filter_map(|p| s.files.get(p)).map(|e| e.f.clone()).collect()
    }

    /// These drives are there now: the files of any other leave the list, and those not gone over lately wait for it.
    fn met(&self, drives: Vec<Drive>, again: bool) {
        let mut s = lock(&self.state);
        let s = &mut *s;
        let there = |id: &str| drives.iter().any(|d| d.id == id);
        let (known, files) = (s.drives.len(), s.files.len());
        s.drives.retain(|d| there(&d.0));
        s.waiting.retain(|w| there(&w.id));
        s.files.retain(|_, e| there(&e.on));
        s.news |= s.drives.len() < known;
        for d in &drives {
            let at = match s.drives.iter().find(|x| *x.0 == *d.id) {
                Some(x) => x.1,
                None => {
                    s.news = true;
                    s.drives.push((d.id.as_str().into(), 0));
                    0
                }
            };
            // (none when the clock was set back since)
            let lately = now().checked_sub(at).is_some_and(|a| a < ENOUGH);
            let on = s.walking.iter().any(|w| **w == *d.id) || s.waiting.iter().any(|w| w.id == d.id);
            if !on && (again || !lately) {
                s.waiting.push_back(d.clone());
            }
        }
        s.less |= s.files.len() < files;
    }

    /// Goes over the drives that wait, a few at once, until none is left: starts them, tells of what they find, and passes
    /// over a folder that does not answer. One thread does this at a time: another that comes here leaves its drives to it.
    fn tend(self: Arc<Self>) {
        let less = {
            let mut s = lock(&self.state);
            let less = std::mem::take(&mut s.less);
            if !s.tended && !s.waiting.is_empty() {
                s.tended = true;
                None
            } else {
                Some(less)
            }
        };
        if let Some(less) = less {
            // (nothing to do here: who waits for the search to end is told so)
            if less || !self.searching() {
                (self.changed)();
            }
            return;
        }
        let grew = Arc::new(AtomicBool::new(false));
        type On = (Arc<Walk>, std::thread::JoinHandle<()>);
        let mut on: Vec<On> = Vec::new();
        let begin = |w: &Arc<Walk>| {
            let w = w.clone();
            std::thread::Builder::new().name("decks-walk".into()).spawn(move || os::walk(&w)).ok()
        };
        let mut told = Instant::now();
        loop {
            while on.len() < AT_ONCE {
                let next = {
                    let mut s = lock(&self.state);
                    let Some(d) = s.waiting.pop_front() else { break };
                    s.nth += 1;
                    let id: Arc<str> = d.id.as_str().into();
                    s.walking.push(id.clone());
                    (d, id, s.nth)
                };
                let (drive, id, nth) = next;
                let left = os::start(&drive, self.only.is_some());
                let w = Arc::new(Walk { drive, on: id, nth, finder: self.clone(), left: Mutex::new(left), at: AtomicU64::new(0), here: Mutex::default(), start: Instant::now(), unread: Mutex::default(), grew: grew.clone() });
                match begin(&w) {
                    Some(h) => on.push((w, h)),
                    None => self.over(&w, false),
                }
            }
            if on.is_empty() {
                self.keep();
                let mut s = lock(&self.state);
                if s.waiting.is_empty() {
                    s.tended = false;
                    break;
                }
                continue;
            }
            std::thread::sleep(Duration::from_millis(if told.elapsed() < Duration::from_secs(1) { 5 } else { 40 }));
            let mut i = 0;
            while i < on.len() {
                let (w, h) = &on[i];
                let began = w.at.load(Ordering::SeqCst);
                if h.is_finished() {
                    // (one that broke at a folder did not see the rest)
                    let (w, h) = on.swap_remove(i);
                    self.over(&w, h.join().is_ok());
                    continue;
                }
                let here = Duration::from_millis((w.start.elapsed().as_millis() as u64).saturating_sub(began));
                if began != 0 && here > LOST && w.at.compare_exchange(began, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    // left to itself: another goes on with the folders after it
                    lock(&w.unread).push(lock(&w.here).clone());
                    let next = if lock(&w.unread).len() < HOPELESS { begin(w) } else { None };
                    match next {
                        Some(h) => on[i].1 = h,
                        None => {
                            let (w, _) = on.swap_remove(i);
                            self.over(&w, false);
                            continue;
                        }
                    }
                } else if began != 0 && here > STUCK {
                    os::stop(h);
                }
                i += 1;
            }
            let less = told.elapsed() >= TELL && std::mem::take(&mut lock(&self.state).less);
            if told.elapsed() >= TELL && (grew.swap(false, Ordering::SeqCst) || less) {
                told = Instant::now();
                (self.changed)();
            }
        }
        (self.changed)();
    }

    /// A drive's walk is over. `whole`: it came to its end: what it did not see is gone, or somewhere it could not look.
    fn over(&self, w: &Walk, whole: bool) {
        let mut s = lock(&self.state);
        s.walking.retain(|x| *x != w.on);
        if let Some(d) = s.drives.iter_mut().find(|d| d.0 == w.on) {
            d.1 = now();
        }
        if whole {
            let unread = lock(&w.unread);
            s.files.retain(|p, e| e.on != w.on || e.seen == w.nth || (unread.iter().any(|u| p.starts_with(u)) && !e.gone));
        }
    }

    /// The list written down for the next start.
    fn keep(&self) {
        let kept = {
            let s = lock(&self.state);
            let drives: Vec<_> = s.drives.iter().map(|d| serde_json::json!({ "id": &*d.0, "searched": d.1 })).collect();
            let mut files: Vec<&Entry> = s.files.values().collect();
            files.sort_by_key(|e| std::cmp::Reverse(e.f.modified));
            let files: Vec<_> = files
                .iter()
                .map(|e| {
                    let on = s.drives.iter().position(|d| d.0 == e.on);
                    serde_json::json!({ "path": e.f.path.to_string_lossy(), "modified": e.f.modified, "size": e.f.size, "online": e.f.online, "drive": e.f.drive, "on": on })
                })
                .collect();
            serde_json::json!({ "drives": drives, "files": files }).to_string()
        };
        // (written beside it and put in its place: never half a file)
        let beside = self.cache.with_extension("new");
        if let Some(d) = self.cache.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if std::fs::write(&beside, kept).is_ok() && std::fs::rename(&beside, &self.cache).is_err() {
            let _ = std::fs::remove_file(&beside);
        }
    }
}

impl Walk {
    /// A folder is begun; the number to end it with.
    fn begin(&self, dir: PathBuf) -> u64 {
        *lock(&self.here) = dir;
        let began = (self.start.elapsed().as_millis() as u64).max(1);
        self.at.store(began, Ordering::SeqCst);
        began
    }
    /// It is read (`files` of them). False: nobody waited for that, another thread went on.
    fn end(&self, began: u64, files: u64) -> bool {
        self.finder.count[0].fetch_add(1, Ordering::Relaxed);
        self.finder.count[1].fetch_add(files, Ordering::Relaxed);
        self.at.compare_exchange(began, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok()
    }
    /// A file, by what the disk says of it: into the list when it is a presentation.
    fn file(&self, path: PathBuf, modified: u64, size: u64, online: bool) {
        let Some(f) = presentation(path, modified, size, online || self.drive.cloud, &self.drive.label) else { return };
        let mut s = lock(&self.finder.state);
        // (its drive was pulled out meanwhile)
        if !s.drives.iter().any(|d| d.0 == self.on) {
            return;
        }
        if !s.files.get(&f.path).is_some_and(|o| o.f == f && !o.gone) {
            self.grew.store(true, Ordering::SeqCst);
        }
        s.files.insert(f.path.clone(), Entry { f, on: self.on.clone(), seen: self.nth, looked: Some(Instant::now()), gone: false });
    }
}

/// The list as it was kept.
fn remembered(b: &[u8]) -> Option<State> {
    let v: serde_json::Value = serde_json::from_slice(b).ok()?;
    let drives: Vec<(Arc<str>, u64)> = v["drives"].as_array()?.iter().filter_map(|d| Some((d["id"].as_str()?.into(), d["searched"].as_u64()?))).collect();
    let files = v["files"].as_array()?.iter().filter_map(|f| {
        let on = drives.get(f["on"].as_u64()? as usize)?.0.clone();
        let f = presentation(PathBuf::from(f["path"].as_str()?), f["modified"].as_u64()?, f["size"].as_u64()?, f["online"].as_bool()?, f["drive"].as_str()?)?;
        Some((f.path.clone(), Entry { f, on, seen: 0, looked: None, gone: false }))
    });
    Some(State { files: files.collect(), drives, ..State::default() })
}

/// The file as one of the list, when it is a presentation by its name and size.
fn presentation(path: PathBuf, modified: u64, size: u64, online: bool, drive: &str) -> Option<Found> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !KINDS.contains(&ext.as_str()) || !is_one(&path, &ext, size) {
        return None;
    }
    let name = path.file_stem()?.to_string_lossy().into_owned();
    Some(Found { path, name, ext, modified, size, online, drive: drive.into() })
}
/// Two of the extensions mean other things too: a .key is also the secret key of a web server (a few KB; a Keynote file
/// has pictures in it), and a .pot also the texts of a program for its translators.
fn is_one(path: &Path, ext: &str, size: u64) -> bool {
    let file = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    // (what PowerPoint puts beside an open file, and a Mac beside every file on a stick; an empty file)
    if size == 0 || file.starts_with("~$") || file.starts_with("._") {
        return false;
    }
    match ext {
        "key" => size >= 30_000,
        "pot" => size >= 9_000 && !path.ancestors().skip(1).filter_map(|d| d.file_name()).any(|d| TEXTS.iter().any(|t| d.eq_ignore_ascii_case(t))),
        _ => true,
    }
}
/// The folders a program keeps the texts for its translators in.
const TEXTS: [&str; 12] = ["locale", "locales", "po", "pot", "i18n", "l10n", "lang", "langs", "language", "languages", "translations", "lc_messages"];

/// A folder whose name says that there may be some in it is looked at sooner than its neighbours.
fn is_likely(name: &str) -> bool {
    const LIKELY: [&str; 29] = [
        "document", "desktop", "download", "powerpoint", "power point", "ppt", "slide", "present", "keynote", "song", "hymn", "lyric", "worship", "praise", "sermon", "church", "service", "taranim", "tarneem", "بوربوينت", "بور بوينت", "باور", "عروض", "ترانيم", "ترنيم", "كنيس", "عظ", "اجتماع", "خدم",
    ];
    let n = name.to_lowercase();
    LIKELY.iter().any(|l| n.contains(l))
}
/// Folders nobody saves a presentation in, wherever they are: programs' own.
fn is_programs(name: &str) -> bool {
    const PROGRAMS: [&str; 6] = ["node_modules", "site-packages", "dist-packages", "__pycache__", "windowsapps", "winsxs"];
    name.starts_with(['.', '$']) || PROGRAMS.iter().any(|p| name.eq_ignore_ascii_case(p))
}
