//! The Sounds tab's sounds (23 Dec 2026): kept in `data\sounds`, played at a press on this computer's speakers, each as it
//! is set (volume, fades, a part of it, over and over), and made from files or from a part of a YouTube video. A `Module`
//! of the server: the console calls its routes (only this computer may), and the `sounds` event tells what is there and
//! what plays.
//!
//! `store` keeps them, `read` reads a file from any place in it, `clip` cuts and unpacks without coding again (`mp4`,
//! `webm`), `play` mixes, `out` is the speakers.
pub mod clip;
pub mod mp4;
pub mod out;
pub mod play;
pub mod read;
pub mod store;
pub mod webm;
#[cfg(windows)]
mod windows;

use aca_host::{Host, Module, Request, Response};
pub use out::Where;
use out::{Player, Tell, lk};
use play::{Cmd, Head, Plan, Told, frames};
use read::{COLUMNS, NO_SOUND, RATE, Reader};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use store::{List, Sound, Store, name_of};

/// How long a sound stopped by a press takes to go when it has no fade of its own (s).
const LEAST: f64 = 0.15;
/// Two presses of one sound within this are a double click: one press.
const DOUBLE: Duration = Duration::from_millis(350);
/// What is left of a video's volume while a sound plays over it.
const UNDER: f64 = 0.25;

/// A sound that plays now.
struct Live {
    n: u64,
    id: String,
    told: Arc<Told>,
    repeat: Arc<AtomicBool>,
    from: u64,
    to: u64,
    /// when it was asked for
    since: Instant,
}
struct State {
    list: List,
    live: Vec<Live>,
    heads: HashMap<String, Arc<Head>>,
    /// the sounds that could not be looked through (not tried again and again)
    bad: Vec<String>,
    voices: u64,
    /// the sound that was pressed last, and when
    pressed: Option<(String, Instant)>,
    /// the tab was opened: each sound's beginning is kept at hand
    ready: bool,
    /// the thread that gets the beginnings and the waves ready runs
    busy: bool,
    ducked: bool,
}

pub struct Sounds {
    me: Weak<Sounds>,
    host: Arc<dyn Host>,
    store: Store,
    st: Mutex<State>,
    player: Player,
    /// one file taken in at a time; one writing of the list
    adding: Mutex<()>,
    saving: Mutex<()>,
    quit: AtomicBool,
}

impl Sounds {
    pub fn new(host: Arc<dyn Host>, to: Where) -> Arc<Sounds> {
        let store = Store::new(host.data());
        let (list, write, said) = store.load();
        for s in said {
            host.log_line("sound", &s);
        }
        if write {
            let _ = store.save(&list);
        }
        Arc::new_cyclic(|me: &Weak<Sounds>| {
            let (a, h) = (me.clone(), host.clone());
            let tell = move |t| {
                if let Some(s) = a.upgrade() {
                    s.told(t);
                }
            };
            Sounds {
                me: me.clone(),
                player: Player::new(to, gain(list.volume), tell, move |m| h.log_line("sound", m)),
                host,
                store,
                st: Mutex::new(State { list, live: vec![], heads: HashMap::new(), bad: vec![], voices: 0, pressed: None, ready: false, busy: false, ducked: false }),
                adding: Mutex::new(()),
                saving: Mutex::new(()),
                quit: AtomicBool::new(false),
            }
        })
    }

    // ------------------------------------------------------------------ what is there
    /// The list, how the tab plays, and what plays now.
    pub fn list(&self) -> Value {
        let st = lk(&self.st);
        let sounds: Vec<Value> = st
            .list
            .sounds
            .iter()
            .map(|s| {
                let mut v = s.to_json();
                v["wave"] = json!(self.store.wave(&s.id).is_file());
                v
            })
            .collect();
        let at = |f: u64| (f as f64 / RATE as f64 * 1000.0).round() / 1000.0;
        let playing: Vec<Value> = st
            .live
            .iter()
            .map(|l| json!({ "n": l.n, "id": l.id, "at": at(l.told.at.load(Relaxed).max(l.from)), "from": at(l.from), "to": at(l.to), "repeat": l.repeat.load(Relaxed), "going": l.told.going.load(Relaxed) }))
            .collect();
        json!({ "sounds": sounds, "solo": st.list.solo, "duck": st.list.duck, "volume": st.list.volume, "playing": playing })
    }
    fn changed(&self) {
        self.host.broadcast("sounds", &self.list());
    }
    fn save(&self) -> Result<(), String> {
        let _one = lk(&self.saving);
        let l = lk(&self.st).list.clone();
        self.store.save(&l).map_err(why)
    }
    /// A sound's wave: `COLUMNS` bytes, each the loudest of its part of the file (None: not made yet).
    pub fn wave(&self, id: &str) -> Option<Vec<u8>> {
        let there = lk(&self.st).list.sounds.iter().any(|s| s.id == id);
        there.then(|| std::fs::read(self.store.wave(id)).ok()).flatten().filter(|w| w.len() == COLUMNS)
    }
    /// The tab is in view: the speakers wait, and from the first time on the beginnings of its sounds are kept at hand.
    /// (not on: another tab, or the window gone)
    pub fn ready(&self, on: bool) {
        self.player.arm(on);
        if on {
            lk(&self.st).ready = true;
            self.get_ready();
        }
    }

    // ------------------------------------------------------------------ added
    /// A file of this computer: a copy of it, or of a video's sound alone.
    pub fn add_file(&self, path: &Path) -> Result<Sound, String> {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        // ("the_choir_at_Easter")
        let name = if name.contains(' ') { name } else { name.replace('_', " ") };
        self.add(&name, |stem| {
            if !clip::kept_as_is(path) {
                return clip::sound_of(path, stem);
            }
            let to = stem.with_added_extension(store::kind(path));
            std::fs::copy(path, &to).map_err(why)?;
            Ok(to)
        })
    }
    /// A part of what a page's player was fed (`clip::Fed`): a YouTube video's sound.
    pub fn add_part(&self, body: &[u8], from: f64, to: f64, name: &str) -> Result<Sound, String> {
        let fed = clip::Fed::read(body)?;
        self.add(name, |stem| fed.cut(from, to, stem).map(|x| x.0))
    }
    /// `make` makes the file (its place without its ending given) in a folder of its own, and only a whole one, of which
    /// something could be heard, is put among the others: what fails halfway (a full disk) leaves nothing there.
    fn add(&self, name: &str, make: impl FnOnce(&Path) -> Result<PathBuf, String>) -> Result<Sound, String> {
        let _one = lk(&self.adding);
        let work = self.store.work();
        let r = std::fs::create_dir_all(&work).map_err(why).and_then(|_| make(&work.join("sound"))).and_then(|f| self.take_in(&f, name));
        let _ = std::fs::remove_dir_all(&work);
        let s = r?;
        self.host.log_line("sound", &format!("Added: {} ({:.1} s, {}).", s.name, s.length, s.file));
        self.changed();
        self.get_ready();
        Ok(s)
    }
    fn take_in(&self, made: &Path, name: &str) -> Result<Sound, String> {
        let length = Reader::open(made).and_then(|mut r| r.next()?.map(|_| r.len as f64 / r.rate as f64).ok_or(NO_SOUND.into()))?;
        let to = self.store.stem_for(name).with_added_extension(store::kind(made));
        std::fs::rename(made, &to).map_err(why)?;
        let file = to.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let s = {
            let mut st = lk(&self.st);
            // (two of one name are told apart, as their files are)
            let one = name_of(name);
            let name = (1..).map(|k| if k == 1 { one.clone() } else { format!("{one} ({k})") }).find(|n| !st.list.sounds.iter().any(|s| s.name == *n)).unwrap_or_default();
            let s = Sound::new(self.store.new_id(&st.list.sounds), file, name, length);
            st.list.sounds.push(s.clone());
            s
        };
        self.save().inspect_err(|_| {
            lk(&self.st).list.sounds.retain(|x| x.id != s.id);
            let _ = std::fs::remove_file(&to);
        })?;
        Ok(s)
    }

    // ------------------------------------------------------------------ changed
    /// What `v` says of the sound `v.id` is so from now on, also while it plays.
    pub fn change(&self, v: &Value) -> Result<(), String> {
        let id = v.get("id").and_then(Value::as_str).unwrap_or("");
        {
            let mut st = lk(&self.st);
            let s = st.list.sounds.iter_mut().find(|s| s.id == id).ok_or(GONE)?;
            if !s.change(v) {
                return Ok(());
            }
            let s = s.clone();
            for l in st.live.iter().filter(|l| l.id == id) {
                l.repeat.store(s.repeat, Relaxed);
                self.player.tell(Cmd::Volume(l.n, gain(s.volume)));
            }
        }
        self.save()?;
        self.changed();
        self.get_ready();
        Ok(())
    }
    /// How the tab plays: one at a time, a video quieter, the volume of all.
    pub fn options(&self, v: &Value) -> Result<(), String> {
        {
            let l = &mut lk(&self.st).list;
            l.solo = v.get("solo").and_then(Value::as_bool).unwrap_or(l.solo);
            l.duck = v.get("duck").and_then(Value::as_bool).unwrap_or(l.duck);
            if let Some(x) = v.get("volume").and_then(Value::as_f64).filter(|x| x.is_finite()) {
                l.volume = x.clamp(0.0, 100.0);
                self.player.tell(Cmd::Master(gain(l.volume)));
            }
        }
        self.follow_video();
        self.save()?;
        self.changed();
        Ok(())
    }
    /// The sounds in this order (those not named after them, as they were).
    pub fn order(&self, ids: &[&str]) -> Result<(), String> {
        lk(&self.st).list.sounds.sort_by_key(|s| ids.iter().position(|i| *i == s.id).unwrap_or(usize::MAX));
        self.save()?;
        self.changed();
        Ok(())
    }
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let s = {
            let mut st = lk(&self.st);
            let i = st.list.sounds.iter().position(|s| s.id == id).ok_or(GONE)?;
            for l in st.live.iter().filter(|l| l.id == id) {
                self.player.tell(Cmd::Stop(Some(l.n), frames(LEAST)));
            }
            st.heads.remove(id);
            st.list.sounds.remove(i)
        };
        self.save()?;
        let _ = std::fs::remove_file(self.store.wave(id));
        let r = std::fs::remove_file(self.store.path(&s));
        self.host.log_line("sound", &format!("Deleted: {}{}.", s.name, r.map_or_else(|e| format!(" (its file {} stays: {e})", s.file), |_| String::new())));
        self.changed();
        Ok(())
    }

    // ------------------------------------------------------------------ played
    /// A press: it plays from its start; one that plays stops, with its fade.
    pub fn press(&self, id: &str) -> Result<(), String> {
        let plays = {
            let mut st = lk(&self.st);
            if st.pressed.as_ref().is_some_and(|(i, at)| i == id && at.elapsed() < DOUBLE) {
                return Ok(());
            }
            st.pressed = Some((id.into(), Instant::now()));
            st.live.iter().any(|l| l.id == id && !l.told.going.load(Relaxed))
        };
        if plays { self.stop(Some(id), None) } else { self.play(id, None) }
    }
    /// It plays, from `at` (s) if that is given.
    pub fn play(&self, id: &str, at: Option<f64>) -> Result<(), String> {
        let since = Instant::now();
        let name = {
            let mut st = lk(&self.st);
            let s = st.list.sounds.iter().find(|s| s.id == id).cloned().ok_or(GONE)?;
            let path = self.store.path(&s);
            if !path.is_file() {
                return Err("Its file is gone from this PC.".into());
            }
            // (a sound played again begins again)
            let over: Vec<(u64, u64)> = st
                .live
                .iter()
                .filter(|l| (st.list.solo || l.id == id) && !l.told.going.swap(true, Relaxed))
                .map(|l| (l.n, if l.id == id { LEAST } else { st.list.sounds.iter().find(|s| s.id == l.id).map_or(LEAST, |s| s.fade_out.max(LEAST)) }))
                .map(|(n, f)| (n, frames(f)))
                .collect();
            over.into_iter().for_each(|(n, f)| self.player.tell(Cmd::Stop(Some(n), f)));
            // (its length not known yet: to where the file ends)
            let (from, to) = (frames(s.from), if s.length > 0.0 { frames(s.end()) } else { u64::MAX / 4 });
            let begin = at.map_or(from, |a| frames(a).clamp(from, to.saturating_sub(1).max(from)));
            st.voices += 1;
            let (n, told, repeat) = (st.voices, Arc::new(Told::default()), Arc::new(AtomicBool::new(s.repeat)));
            told.at.store(begin, Relaxed);
            let plan = Plan { path, from, to, whole: s.from == 0.0 && s.to == 0.0, repeat: repeat.clone(), at: begin };
            let (me, what) = (self.me.clone(), s.name.clone());
            let fail = move |e: String| {
                if let Some(me) = me.upgrade() {
                    me.host.log_line("sound", &format!("{what}: {e}"));
                    me.host.notice("sounds", &format!("“{what}” could not be played."), 7000);
                }
            };
            let v = play::voice(n, plan, st.heads.get(id).cloned(), gain(s.volume), (frames(s.fade_in), frames(s.fade_out)), told.clone(), fail);
            st.live.push(Live { n, id: id.into(), told, repeat, from, to, since });
            self.player.start(v);
            s.name
        };
        self.host.log_line("sound", &format!("Played: {name}"));
        self.changed();
        self.follow_video();
        Ok(())
    }
    /// One (None: all) stops, over so many seconds (None: with its own fade).
    pub fn stop(&self, id: Option<&str>, over: Option<f64>) -> Result<(), String> {
        {
            let st = lk(&self.st);
            for l in st.live.iter().filter(|l| id.is_none_or(|i| i == l.id)) {
                let own = st.list.sounds.iter().find(|s| s.id == l.id).map_or(LEAST, |s| s.fade_out.max(LEAST));
                l.told.going.store(true, Relaxed);
                self.player.tell(Cmd::Stop(Some(l.n), frames(over.unwrap_or(own).clamp(0.0, 60.0))));
            }
        }
        self.changed();
        self.follow_video();
        Ok(())
    }
    fn told(&self, t: Tell) {
        {
            let mut st = lk(&self.st);
            match &t {
                Tell::Over(n) => {
                    if let Some(i) = st.live.iter().position(|l| l.n == *n) {
                        let l = st.live.remove(i);
                        let name = st.list.sounds.iter().find(|s| s.id == l.id).map_or("(deleted)", |s| s.name.as_str());
                        let heard = l.told.heard.get().map_or("not heard".into(), |h| format!("heard {} ms after it was asked for", (*h - l.since).as_millis()));
                        let missed = l.told.missed.load(Relaxed);
                        let late = if missed > 0 { format!(", {:.2} s of it came late from the disk", missed as f64 / RATE as f64) } else { String::new() };
                        self.host.log_line("sound", &format!("Over: {name} ({heard}{late})."));
                    }
                }
                Tell::Failed(_) => st.live.clear(),
            }
        }
        if let Tell::Failed(m) = t {
            self.host.notice("sounds", &m, 8000);
        }
        self.changed();
        self.follow_video();
    }
    /// The moment a playing sound's first frame was given to the speakers (tests: how long a press takes).
    pub fn heard(&self, id: &str) -> Option<Instant> {
        lk(&self.st).live.iter().rev().find(|l| l.id == id).and_then(|l| l.told.heard.get().copied())
    }

    /// A video on the screen is quieter while a sound plays. The display makes it so (web/display.html, `under`): the
    /// operator's own volume and what every slider shows of it stay, and the next video is quieter too.
    fn follow_video(&self) {
        // (told with the list held: the last word is the one that is so)
        let mut st = lk(&self.st);
        let down = st.list.duck && st.live.iter().any(|l| !l.told.going.load(Relaxed));
        if std::mem::replace(&mut st.ducked, down) != down {
            self.host.broadcast("video-control", &json!({ "action": "under", "to": if down { UNDER } else { 1.0 } }));
        }
    }

    // ------------------------------------------------------------------ made ready, on a thread of its own
    /// The beginnings (once the tab was opened) and the waves that are not made yet, one after another.
    fn get_ready(&self) {
        let mut st = lk(&self.st);
        if st.busy {
            return;
        }
        st.busy = true;
        let me = self.me.clone();
        let spawned = std::thread::Builder::new().name("aca-sounds-ready".into()).spawn(move || {
            calm();
            while me.upgrade().is_some_and(|me| me.one_ready()) {}
        });
        st.busy = spawned.is_ok();
    }
    /// The next thing that is not ready; false: all is.
    fn one_ready(&self) -> bool {
        let mut st = lk(&self.st);
        if self.quit.load(Relaxed) {
            return false;
        }
        let part = |s: &Sound| (frames(s.from), if s.length > 0.0 { frames(s.end()) } else { u64::MAX / 4 });
        let head = st.ready.then(|| st.list.sounds.iter().find(|s| !st.bad.contains(&s.id) && st.heads.get(&s.id).is_none_or(|h| (h.from, h.to) != part(s))).cloned()).flatten();
        if let Some(s) = head {
            drop(st);
            let (from, to) = part(&s);
            let r = play::head(&self.store.path(&s), from, to);
            let mut st = lk(&self.st);
            match r {
                Ok(h) => _ = st.heads.insert(s.id, Arc::new(h)),
                Err(_) => st.bad.push(s.id),
            }
            return true;
        }
        let wave = st.list.sounds.iter().find(|s| !st.bad.contains(&s.id) && !self.store.wave(&s.id).is_file()).cloned();
        let Some(s) = wave else {
            st.busy = false;
            return false;
        };
        drop(st);
        let r = read::look(&self.store.path(&s), &|| self.quit.load(Relaxed));
        match r {
            Ok((length, wave)) => {
                let to = self.store.wave(&s.id);
                let kept = to.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&to, wave)).is_ok();
                let mut st = lk(&self.st);
                if !kept {
                    st.bad.push(s.id.clone());
                }
                if let Some(x) = st.list.sounds.iter_mut().find(|x| x.id == s.id) {
                    // (as it is really heard: an MP3 may say it is longer)
                    x.length = length;
                }
                drop(st);
                let _ = self.save();
                self.changed();
            }
            Err(e) if !self.quit.load(Relaxed) => {
                self.host.log_line("sound", &format!("{}: {e}", s.name));
                lk(&self.st).bad.push(s.id);
            }
            Err(_) => return false,
        }
        true
    }
}

const GONE: &str = "That sound is not there any more.";

/// What went wrong with a file, in a few words.
pub(crate) fn why(e: std::io::Error) -> String {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::StorageFull | K::QuotaExceeded => "This PC's disk is full.".into(),
        K::NotFound => "That file is not there any more.".into(),
        // (32: a program that lets nobody else read it)
        _ if e.raw_os_error() == Some(32) => "Another program is using that file.".into(),
        _ => e.to_string(),
    }
}

/// a volume in % as the mixer takes it: half way up sounds about half as loud
fn gain(v: f64) -> f32 {
    let v = v / 100.0;
    (if v > 1.0 { v } else { v.powf(1.7) }) as f32
}
/// This thread after everything else (a long file looked through while the speech model listens).
fn calm() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
}

// ------------------------------------------------------------------ the routes
impl Module for Sounds {
    fn name(&self) -> &'static str {
        "sounds"
    }
    fn handle(&self, req: &Request) -> Option<Response> {
        let get = req.method == "GET";
        let (font, api) = (req.path.strip_prefix("/sound/fonts/"), req.path.strip_prefix("/api/sounds"));
        // the sounds are this computer's: no phone and no other computer has a use for them, nor for web/sound.html
        let here = !req.outside && matches!(req.remote.as_str(), "127.0.0.1" | "::1" | "::ffff:127.0.0.1");
        if !here && (font.is_some() || api.is_some() || req.path == "/sound.html") {
            return Some(Response::error(403, "Only on this PC."));
        }
        // (web/sound.html's letters: the program's own fonts)
        if let Some(f) = font.filter(|_| get) {
            let plain = f.ends_with(".ttf") && f.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
            let file = self.host.root().join("assets").join("fonts").join(f);
            return Some(if plain && file.is_file() { Response::file(file, "font/ttf").header("Cache-Control", "max-age=31536000") } else { Response::text(404, "Not found") });
        }
        let p = api?;
        if !get && req.method != "POST" {
            return None;
        }
        // (another web site's page in this computer's browser may not press these)
        if !get && !same_origin(req) {
            return Some(Response::error(403, "Only this app's own pages may do that."));
        }
        let b = || req.json();
        let done = |r: Result<(), String>| match r {
            Ok(()) => Response::ok(&json!({ "ok": true })),
            Err(e) => Response::error(400, &e),
        };
        Some(match (get, p) {
            (true, "") => Response::ok(&self.list()),
            (false, "/ready") => {
                self.ready(b().get("on").and_then(Value::as_bool) != Some(false));
                Response::ok(&json!({ "ok": true }))
            }
            (true, "/wave") => match self.wave(req.query("id").unwrap_or("")) {
                Some(w) => Response::new(200, "application/octet-stream", w).header("Cache-Control", "no-store"),
                None => Response::error(404, "Its wave is not ready yet."),
            },
            // files, by their places on this computer
            (false, "/add") => {
                let (mut ok, mut bad) = (vec![], vec![]);
                for p in b().get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    match self.add_file(Path::new(p)) {
                        Ok(s) => ok.push(s.to_json()),
                        Err(e) => bad.push(json!({ "name": Path::new(p).file_name().map(|n| n.to_string_lossy()), "error": e })),
                    }
                }
                Response::ok(&json!({ "added": ok, "failed": bad }))
            }
            (false, "/part") => {
                let n = |k: &str| req.query(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
                match self.add_part(&req.body, n("from").unwrap_or(0.0).max(0.0), n("to").unwrap_or(f64::INFINITY), req.query("name").unwrap_or("")) {
                    Ok(s) => Response::ok(&s.to_json()),
                    Err(e) => Response::error(400, &e),
                }
            }
            (false, "/change") => done(self.change(&b())),
            (false, "/options") => done(self.options(&b())),
            (false, "/order") => {
                let v = b();
                let ids: Vec<&str> = v.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
                done(self.order(&ids))
            }
            (false, "/remove") => done(self.remove(b().get("id").and_then(Value::as_str).unwrap_or(""))),
            (false, "/press") => done(self.press(b().get("id").and_then(Value::as_str).unwrap_or(""))),
            (false, "/play") => {
                let v = b();
                done(self.play(v.get("id").and_then(Value::as_str).unwrap_or(""), v.get("at").and_then(Value::as_f64)))
            }
            // over: seconds (0: at once); left out: each with its own fade
            (false, "/stop") => {
                let v = b();
                done(self.stop(v.get("id").and_then(Value::as_str), v.get("over").and_then(Value::as_f64)))
            }
            _ => return None,
        })
    }
    fn stop(&self) {
        self.quit.store(true, Relaxed);
        self.player.quit();
    }
}
fn same_origin(req: &Request) -> bool {
    let Some(o) = req.header("origin") else { return true };
    let o = o.split_once("://").map_or(o, |x| x.1);
    req.header("host").is_some_and(|h| h.eq_ignore_ascii_case(o))
}

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_full_disk_leaves_no_half_file() {
        let d = common::folder("full");
        let s = Sounds::new(common::App::new(d.clone()), Where::Nowhere);
        // (half of it is written when the disk is full)
        let r = s.add("Bell", |stem| {
            let b = std::fs::read(common::data("tone.mp3")).map_err(why)?;
            std::fs::write(stem.with_added_extension("mp3"), &b[..b.len() / 2]).map_err(why)?;
            Err(why(std::io::ErrorKind::StorageFull.into()))
        });
        assert_eq!(r, Err("This PC's disk is full.".into()));
        assert!(s.list()["sounds"].as_array().is_some_and(Vec::is_empty));
        assert_eq!(std::fs::read_dir(d.join("sounds")).map(Iterator::count).unwrap_or(9), 0);
    }
}
