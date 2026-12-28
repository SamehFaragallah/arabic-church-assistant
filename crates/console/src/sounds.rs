//! Sounds (23 Dec 2026): sounds kept on this computer (data\sounds), each a tile that plays at a press and stops at the
//! next, put in order by hand (`tiles`) and named on itself; how each is played beside them (its volume, fades, the part
//! that is played, over and over); added from files, by dropping them, or from a YouTube video (a window of its own:
//! `Shell::youtube_sound`); all of them put into one file and taken from one. What plays is the server's to say
//! (aca-sounds; the `sounds` event): the time that passes meanwhile is counted here.
//!
//! What a hand does to a sound that plays is heard at once (28 Dec 2026): over its wave it plays where the hand is, its
//! start bar plays from the bar, its volume and the volume of all follow their sliders.
use crate::model::{fnum, s, truthy};
use crate::tiles::{NameBox, Tiles};
use crate::ui::*;
use crate::seams::SoundAsk;
use crate::{Console, Message, Timer, View};
use aca_ui::i18n::t;
use aca_ui::theme::{self as th, Btn, Tone};
use aca_ui::{Align, Dir};
use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell};
use iced::keyboard::{Key, key::Named};
use iced::widget::{button, column, container, row, stack};
use iced::{Alignment, Color, Event, Length, Padding, Rectangle, Renderer, Size, Task, Theme, Vector, mouse};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// the two ends of the part that is played
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    From,
    To,
}

#[derive(Default)]
pub(crate) struct SndUi {
    /// /api/sounds as it was last told, and when
    pub list: Vec<Value>,
    pub playing: Vec<Value>,
    told: Option<Instant>,
    pub solo: bool,
    pub duck: bool,
    pub volume: f32,
    /// the one whose options are open, its name as it is typed, a time as it is typed
    pub sel: Option<String>,
    name: String,
    typed: Option<(End, String)>,
    /// where "Play from here" begins (s)
    mark: f64,
    /// a hand holds the white line: whether the sound played as it came down (it goes with the hand then)
    hand: Option<bool>,
    /// where the chosen one was sent to (s), and when: it is there, until the server has said so itself
    sent_to: Option<(f64, Instant)>,
    /// what was changed here of which sound, and the order a hand put them in: shown at once, and kept over what the server
    /// says until a moment after the last change
    held: HashMap<String, (Map<String, Value>, Instant)>,
    order: Option<(Vec<String>, Instant)>,
    /// (what a slider of the chosen one came to is kept when it rests or is let go)
    unsent: Map<String, Value>,
    /// what is asked of the server in its order, one at a time: the last place of a slider is then the last it hears of
    queue: VecDeque<(&'static str, Value)>,
    asking: bool,
    /// all of them are on their way into a file (true), or some out of one
    moving: Option<bool>,
    waves: HashMap<String, Arc<Vec<u8>>>,
    asked: Vec<String>,
    /// what is typed in YouTube's box over the sounds: words to search for, or a link
    find: String,
    /// how many files are being taken in, the ones just added
    pub adding: usize,
    fresh: Vec<String>,
    /// the tile that is held and moved; the one whose name is being typed on it, and what is typed
    pub(crate) lifted: Option<String>,
    pub(crate) naming: Option<(String, String)>,
}
/// the list that scrolls, the tile and the box a name is typed in
const LIST: &str = "sounds";
const NAMED: &str = "sound-named";
const NAME: &str = "sound-name";
/// how long what was changed here is kept over what the server says
const KEPT: Duration = Duration::from_millis(700);
/// a hand that goes over the wave: each place is heard at least so long
const PIECE: Duration = Duration::from_millis(80);
/// asked again before the last one was sent: only the last one matters
const NEWEST: [&str; 2] = ["seek", "live"];
/// how much of a sound is heard when the end of its part is moved (s; with a long fade there, a second before that)
const LAST: f64 = 2.0;

#[derive(Debug, Clone)]
pub enum SndMsg {
    List(Option<Value>),
    /// time passes for what plays
    Tick,
    Press(String),
    /// all of them: with a slow fade, or at once
    FadeAll,
    StopAll,
    Volume(f32),
    VolumeDone,
    Solo(bool),
    Duck(bool),
    // added
    AddFiles,
    Files(Vec<PathBuf>),
    Added(usize, Result<Value, String>),
    /// YouTube's box: what is typed, gone for; the video on the screen
    Find(String),
    FindGo,
    FindOnScreen(String),
    // one's own options
    Options(String),
    Wave(String, Option<Vec<u8>>),
    Name(String),
    NameDone,
    Set(&'static str, f32),
    SetDone,
    Repeat(bool),
    /// a handle dragged there (s), let go
    Drag(End, f64),
    DragDone(End),
    Typed(End, String),
    TypedDone(End),
    Nudge(End, f64),
    /// the white line put there, or moved on (s); let go
    Mark(f64),
    MarkDone,
    PlayHere,
    // all of them in one file: written (its name; none: not now), one chosen, taken in (with its settings, too)
    Export,
    Exported(Option<(String, Result<Value, String>)>),
    Import,
    Take(Option<PathBuf>, bool),
    Taken(PathBuf, bool, Result<Value, String>),
    // put in order: one lifted (or let go), the list to scroll under it (px), one put before another (none: last)
    Lift(Option<String>),
    Scroll(f32),
    Put(String, Option<String>),
    // named on its tile: begun, typed, kept, left as it was
    NameOn(String),
    NameTyped(String),
    NameKeep,
    NameLeave,
    Delete,
    DeleteYes(String),
    /// one of the queue is done: what the server said, and when
    Asked(&'static str, Result<(Value, Instant), String>),
    Failed(String),
}

/// 1:02.5
fn clock(x: f64) -> String {
    let d = (x.max(0.0) * 10.0).round() as i64;
    let (h, m) = (d / 36000, d / 600 % 60);
    let r = (d % 600) as f64 / 10.0;
    if h > 0 { format!("{h}:{m:02}:{r:04.1}") } else { format!("{m}:{r:04.1}") }
}
/// 1:02 (a length, on a tile: what is left counts down to 0:00)
fn short(x: f64) -> String {
    let d = x.max(0.0).ceil() as i64;
    if d >= 3600 { format!("{}:{:02}:{:02}", d / 3600, d / 60 % 60, d % 60) } else { format!("{}:{:02}", d / 60, d % 60) }
}
/// a time as a person types it: 62.5, 1:02.5, 1:02:03 (Arabic digits too)
fn read_clock(x: &str) -> Option<f64> {
    let x: String = x.trim().chars().map(|c| if ('٠'..='٩').contains(&c) { char::from(b'0' + (c as u32 - '٠' as u32) as u8) } else if c == '٫' || c == ',' { '.' } else { c }).collect();
    let p: Vec<f64> = x.split(':').map(|p| p.trim().parse::<f64>().ok().filter(|n| *n >= 0.0)).collect::<Option<_>>()?;
    (p.len() <= 3).then(|| p.iter().fold(0.0, |a, x| a * 60.0 + x))
}
/// A YouTube video's id in a link (watch, youtu.be, shorts, embed, live), or the id itself.
pub fn video_id(link: &str) -> Option<String> {
    let l = link.trim();
    let id = |x: &str| -> Option<String> {
        let i: String = x.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
        (i.len() == 11).then_some(i)
    };
    if !l.contains(['/', '.', '?']) {
        // (an id by itself is letters as they fall, small and large; "celebration" is a word to search for)
        let large = l.chars().skip(1).any(|c| c.is_ascii_uppercase()) && l.chars().any(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
        return id(l).filter(|i| i.len() == l.len() && large);
    }
    if !l.contains("youtu") {
        return None;
    }
    ["?v=", "&v=", "youtu.be/", "/shorts/", "/embed/", "/live/", "/v/"].iter().find_map(|k| l.find(k).and_then(|i| id(&l[i + k.len()..])))
}
fn n(v: &Value, k: &str) -> f64 {
    fnum(v.get(k)).unwrap_or(0.0)
}
/// to a thousandth of a second
fn ms(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
/// All the sounds of a computer in one file (Export), or what that was unpacked into: a folder, the list in it.
fn is_set(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) || p.file_name().is_some_and(|f| f == "sounds.json") || p.join("sounds.json").is_file()
}

impl Console {
    fn snd(&self, id: &str) -> Option<&Value> {
        self.snd.list.iter().find(|x| s(x, "id") == id)
    }
    fn snd_chosen(&self) -> Option<&Value> {
        self.snd.sel.as_deref().and_then(|id| self.snd(id))
    }
    /// How one plays now: where it is (s), and whether it is on its way out.
    fn snd_now(&self, id: &str) -> Option<(f64, bool)> {
        if let (Some((x, at)), true) = (self.snd.sent_to, self.snd.sel.as_deref() == Some(id)) {
            return Some((x + at.elapsed().as_secs_f64(), false));
        }
        let p = self.snd.playing.iter().rev().find(|p| s(p, "id") == id)?;
        let (from, to) = (n(p, "from"), n(p, "to"));
        let mut at = n(p, "at") + self.snd.told.map_or(0.0, |t| t.elapsed().as_secs_f64());
        if truthy(p.get("repeat")) && to > from && at > to {
            at = from + (at - from) % (to - from);
        }
        Some((at.min(to), truthy(p.get("going"))))
    }
    /// what plays (what is on its way out is not counted)
    pub(crate) fn snd_playing(&self) -> usize {
        self.snd.playing.iter().filter(|p| !truthy(p.get("going"))).count()
    }
    /// the one whose options are open plays (not on its way out)
    fn snd_chosen_plays(&self) -> bool {
        self.snd.sel.as_deref().and_then(|id| self.snd_now(id)).is_some_and(|x| !x.1)
    }
    /// How often the time is drawn anew (ms): only with the tab in view and something playing; a long sound's hardly moves,
    /// but the white line on an open wave shows where what is heard is.
    pub(crate) fn snd_moves(&self) -> Option<u64> {
        let long = self.snd.playing.iter().map(|p| n(p, "to") - n(p, "from")).reduce(f64::min).filter(|_| self.view == View::Sounds)?;
        Some(if self.snd_chosen_plays() { 100 } else if long < 60.0 { 250 } else { 500 })
    }

    // ------------------------------------------------------------------ what the server says
    pub(crate) fn load_sounds(&self) -> Task<Message> {
        self.get("/api/sounds", |r| Message::Sounds(SndMsg::List(r.ok())))
    }
    /// The tab comes into view, or goes out of it: the speakers wait only while it is there.
    pub(crate) fn sounds_in_view(&mut self, on: bool) -> Task<Message> {
        self.snd.hand = None;
        self.quiet("/api/sounds/ready", json!({ "on": on }))
    }
    pub(crate) fn set_sounds(&mut self, d: &Value) -> Task<Message> {
        let arr = |k: &str| d.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let list = arr("sounds");
        // (added since the list was last told, from a file or from YouTube's window: marked for a moment)
        if self.snd.told.is_some() {
            let new: Vec<String> = list.iter().map(|x| s(x, "id").to_string()).filter(|id| self.snd(id).is_none()).collect();
            if !new.is_empty() {
                self.snd.fresh.extend(new);
                self.after(4000, Timer::SndFresh);
            }
        }
        (self.snd.list, self.snd.playing, self.snd.told) = (list, arr("playing"), Some(Instant::now()));
        (self.snd.solo, self.snd.duck) = (truthy(d.get("solo")), truthy(d.get("duck")));
        if !self.timers.iter().any(|(_, t)| *t == Timer::SndVolume) {
            self.snd.volume = n(d, "volume") as f32;
        }
        // (a slider being moved, a tile just put elsewhere: not taken back to where it was a moment ago)
        let now = Instant::now();
        self.snd.held.retain(|_, h| h.1 > now);
        for (id, (m, _)) in self.snd.held.clone() {
            self.snd_show(&id, m);
        }
        self.snd.order.take_if(|o| o.1 <= now);
        if let Some((ids, _)) = &self.snd.order {
            self.snd.list.sort_by_key(|x| ids.iter().position(|i| i == s(x, "id")).unwrap_or(usize::MAX));
        }
        if self.snd_chosen().is_none() {
            (self.snd.sel, self.snd.hand, self.snd.sent_to) = (None, None, None);
        }
        if self.snd.naming.as_ref().is_some_and(|n| self.snd(&n.0).is_none()) {
            self.snd.naming = None;
        }
        self.snd_wave()
    }
    /// the chosen one's wave, once it is made
    fn snd_wave(&mut self) -> Task<Message> {
        let Some(id) = self.snd_chosen().filter(|x| truthy(x.get("wave"))).map(|x| s(x, "id").to_string()) else { return Task::none() };
        if self.snd.waves.contains_key(&id) || self.snd.asked.contains(&id) {
            return Task::none();
        }
        self.snd.asked.push(id.clone());
        let c = self.client.clone();
        crate::net::bg(move || {
            let w = c.get_bytes(&format!("/api/sounds/wave?id={id}")).ok().filter(|w| !w.is_empty());
            Message::Sounds(SndMsg::Wave(id, w))
        })
    }
    /// at once, whatever else is being asked: a press, a stop
    fn snd_post(&self, path: &str, body: Value) -> Task<Message> {
        self.post(&format!("/api/sounds/{path}"), body, |r| match r {
            Ok(_) => Message::Noop,
            Err(e) => Message::Sounds(SndMsg::Failed(e)),
        })
    }
    /// in its turn
    fn snd_ask(&mut self, path: &'static str, body: Value) -> Task<Message> {
        if NEWEST.contains(&path) {
            self.snd.queue.retain(|x| x.0 != path);
        }
        self.snd.queue.push_back((path, body));
        if self.snd.asking { Task::none() } else { self.snd_next() }
    }
    fn snd_next(&mut self) -> Task<Message> {
        let next = self.snd.queue.pop_front();
        self.snd.asking = next.is_some();
        let Some((path, body)) = next else { return Task::none() };
        let c = self.client.clone();
        crate::net::bg(move || {
            let t = Instant::now();
            let r = c.post(&format!("/api/sounds/{path}"), &body).map(|v| (v, Instant::now()));
            if path == "seek" {
                std::thread::sleep(PIECE.saturating_sub(t.elapsed()));
            }
            Message::Sounds(SndMsg::Asked(path, r))
        })
    }

    // ------------------------------------------------------------------ heard while a hand is on it
    /// The chosen one plays from `at` (s) on, its part as it is shown: at once, or as soon as the place before it was heard.
    fn snd_hear(&mut self, at: f64) -> Task<Message> {
        let Some(v) = self.snd_chosen() else { return Task::none() };
        let b = json!({ "id": s(v, "id"), "at": ms(at), "from": n(v, "from"), "to": n(v, "to") });
        self.snd.sent_to = Some((at, Instant::now()));
        self.snd_ask("seek", b)
    }
    /// An end of its part was moved: the sound from its start on, or the last of it. Not over another one that plays, which
    /// may be what the church hears.
    fn snd_hear_end(&mut self, end: End) -> Task<Message> {
        let Some(v) = self.snd_chosen() else { return Task::none() };
        let (from, to, fade) = (n(v, "from"), n(v, "to"), n(v, "fadeOut"));
        if self.snd_playing() > 0 && !self.snd_chosen_plays() {
            return Task::none();
        }
        self.snd_hear(if end == End::From { from } else { (to - LAST.max(fade + 1.0)).max(from) })
    }
    /// It is stopped, or another one is chosen: no place that still waits to be heard starts it again.
    fn snd_let_go(&mut self) {
        self.snd.queue.retain(|x| x.0 != "seek");
        (self.snd.hand, self.snd.sent_to) = (None, None);
    }

    // ------------------------------------------------------------------ changed here
    /// what was changed of one put over what the server said
    fn snd_show(&mut self, id: &str, m: Map<String, Value>) {
        if let Some(Value::Object(o)) = self.snd.list.iter_mut().find(|x| s(x, "id") == id) {
            o.extend(m);
        }
    }
    fn snd_hold(&mut self, id: &str, k: &str, v: Value) {
        let h = self.snd.held.entry(id.into()).or_insert_with(|| (Map::new(), Instant::now()));
        h.0.insert(k.into(), v);
        h.1 = Instant::now() + KEPT;
        let m = h.0.clone();
        self.snd_show(id, m);
    }
    /// One thing of the chosen sound: shown at once, kept now or when it is not changed any more for a moment.
    fn snd_change(&mut self, k: &str, v: Value, now: bool) -> Task<Message> {
        let Some(id) = self.snd.sel.clone() else { return Task::none() };
        self.snd_hold(&id, k, v.clone());
        self.snd.unsent.insert(k.into(), v);
        if now {
            return self.snd_send();
        }
        self.after(150, Timer::SndSend);
        Task::none()
    }
    pub(crate) fn snd_send(&mut self) -> Task<Message> {
        self.cancel(Timer::SndSend);
        let (Some(id), false) = (self.snd.sel.clone(), self.snd.unsent.is_empty()) else { return Task::none() };
        let mut b = std::mem::take(&mut self.snd.unsent);
        b.insert("id".into(), json!(id));
        self.snd_ask("change", Value::Object(b))
    }
    pub(crate) fn snd_send_volume(&mut self) -> Task<Message> {
        self.snd_ask("options", json!({ "volume": self.snd.volume }))
    }
    /// An end of the part put to `x` (s), never past the other one.
    fn snd_end(&mut self, end: End, x: f64, now: bool) -> Task<Message> {
        let Some((length, from, to)) = self.snd_chosen().map(|v| (n(v, "length"), n(v, "from"), n(v, "to"))) else { return Task::none() };
        let x = ms(x);
        match end {
            End::From => {
                let x = x.clamp(0.0, (to - 0.1).max(0.0));
                self.snd.mark = x;
                self.snd_change("from", json!(x), now)
            }
            End::To => self.snd_change("to", json!(x.clamp((from + 0.1).min(length), length)), now),
        }
    }
    fn snd_options(&mut self, id: Option<String>) -> Task<Message> {
        let t = self.snd_send();
        self.snd_let_go();
        self.snd.typed = None;
        self.snd.sel = id;
        if let Some((name, from)) = self.snd_chosen().map(|v| (s(v, "name").to_string(), n(v, "from"))) {
            (self.snd.name, self.snd.mark) = (name, from);
        }
        Task::batch([t, self.snd_wave()])
    }

    // ------------------------------------------------------------------ added
    pub(crate) fn sounds_dropped(&mut self, files: Vec<PathBuf>) -> Task<Message> {
        // (many at once in what Export made)
        let (sets, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|p| is_set(p));
        let sets = Task::batch(sets.into_iter().map(|p| self.snd_take(p, false)));
        if files.is_empty() {
            return sets;
        }
        let count = files.len();
        self.snd.adding += count;
        let paths: Vec<String> = files.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        Task::batch([sets, self.post("/api/sounds/add", json!({ "paths": paths }), move |r| Message::Sounds(SndMsg::Added(count, r)))])
    }
    /// The sounds of such a file, with how each is played (`settle`: also of those that are here already).
    fn snd_take(&mut self, p: PathBuf, settle: bool) -> Task<Message> {
        self.snd.moving = Some(false);
        let b = json!({ "path": p.to_string_lossy(), "settle": settle });
        self.post("/api/sounds/import", b, move |r| Message::Sounds(SndMsg::Taken(p, settle, r)))
    }
    /// What came of it: how many are new; what could not be taken; and whether those that are here already and are played
    /// another way are to be played as in the file.
    fn snd_taken(&mut self, p: PathBuf, settle: bool, v: &Value) {
        let (added, there, set) = (n(v, "added") as usize, n(v, "there") as usize, n(v, "set") as usize);
        let other: Vec<&str> = v.get("other").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        let and = |more: usize| if more > 0 { (format!(" and {more} more"), format!(" و{more} غيره")) } else { Default::default() };
        if let Some([f, more @ ..]) = v.get("failed").and_then(Value::as_array).map(Vec::as_slice) {
            let (name, e, (en, ar)) = (s(f, "name"), t(s(f, "error")), and(more.len()));
            self.error(either(format!("Could not import “{name}”{en}: {e}"), format!("تعذّر استيراد «{name}»{ar}: {e}")), "sounds", Some(8000));
        } else if settle {
            self.info(either(format!("Played as in the file now: {set}."), format!("ضُبطت إعداداتها كما في الملف: {set}.")), "sounds", Some(5000));
        } else if added > 0 {
            let (en, ar) = if there > 0 { (format!(" Here already: {there}."), format!(" وكان موجودًا من قبل: {there}.")) } else { Default::default() };
            self.info(either(format!("Sounds imported: {added}.{en}"), format!("تم استيراد الأصوات: {added}.{ar}")), "sounds", Some(6000));
        } else if other.is_empty() {
            self.info(either(format!("All the sounds of that file are here already ({there})."), format!("كل أصوات هذا الملف موجودة هنا من قبل ({there}).")), "sounds", Some(6000));
        }
        if let [first, more @ ..] = &other[..] {
            let (en, ar) = and(more.len());
            let q = if more.is_empty() {
                either(format!("“{first}” is here already, with other settings.\n\nUse the settings of the file for it?"), format!("«{first}» موجود هنا من قبل بإعدادات أخرى.\n\nهل تريد استخدام إعدادات الملف له؟"))
            } else {
                either(format!("“{first}”{en} are here already, with other settings.\n\nUse the settings of the file for them?"), format!("«{first}»{ar} موجودة هنا من قبل بإعدادات أخرى.\n\nهل تريد استخدام إعدادات الملف لها؟"))
            };
            self.frame.confirm = Some((q, Box::new(Message::Sounds(SndMsg::Take(Some(p), true)))));
        }
    }
    /// YouTube's window (`Shell::youtube_sound`): with the video of a link, or with what YouTube has for the words.
    fn snd_find(&mut self, what: &str) -> Task<Message> {
        let what = what.split_whitespace().collect::<Vec<_>>().join(" ");
        let ask = match video_id(&what) {
            Some(id) => SoundAsk::Video(id),
            None if what.is_empty() => return Task::none(),
            None if ["://", "youtu.be/", "youtube.com/"].iter().any(|k| what.contains(k)) => {
                self.info("That is not the link of a YouTube video.", "sounds", Some(5000));
                return Task::none();
            }
            None => SoundAsk::Words(what),
        };
        let sh = self.shell.clone();
        crate::net::bg(move || {
            sh.youtube_sound(ask);
            Message::Noop
        })
    }
    /// The keys of the tab while it is in view: 1 to 9 the first nine sounds, F2 the name of the one whose options are open.
    pub(crate) fn snd_key(&self, key: &Key) -> Option<SndMsg> {
        match key {
            _ if self.view != View::Sounds => None,
            Key::Named(Named::F2) => self.snd.sel.clone().map(SndMsg::NameOn),
            Key::Character(c) if c.chars().count() == 1 => {
                let d = c.chars().next()?;
                let k = d.to_digit(10).or_else(|| ('١'..='٩').contains(&d).then(|| d as u32 - '٠' as u32)).filter(|k| *k > 0)?;
                self.snd.list.get(k as usize - 1).map(|x| SndMsg::Press(s(x, "id").to_string()))
            }
            _ => None,
        }
    }

    pub(crate) fn snd_update(&mut self, m: SndMsg) -> Task<Message> {
        match m {
            SndMsg::List(v) => v.map_or(Task::none(), |v| self.set_sounds(&v)),
            SndMsg::Tick => Task::none(),
            SndMsg::Press(id) => {
                self.snd_let_go();
                self.snd_post("press", json!({ "id": id }))
            }
            SndMsg::FadeAll | SndMsg::StopAll => {
                self.snd_let_go();
                self.snd_post("stop", json!({ "over": if matches!(m, SndMsg::FadeAll) { 4 } else { 0 } }))
            }
            // (heard at once, kept when it rests or is let go)
            SndMsg::Volume(v) => {
                self.snd.volume = v;
                self.after(150, Timer::SndVolume);
                if self.snd.playing.is_empty() { Task::none() } else { self.snd_ask("live", json!({ "volume": v })) }
            }
            SndMsg::VolumeDone => {
                self.cancel(Timer::SndVolume);
                self.snd_send_volume()
            }
            SndMsg::Solo(on) => {
                self.snd.solo = on;
                self.snd_ask("options", json!({ "solo": on }))
            }
            SndMsg::Duck(on) => {
                self.snd.duck = on;
                self.snd_ask("options", json!({ "duck": on }))
            }
            SndMsg::AddFiles => {
                let sh = self.shell.clone();
                crate::net::bg(move || Message::Sounds(SndMsg::Files(sh.pick_sounds())))
            }
            SndMsg::Files(f) => self.sounds_dropped(f),
            SndMsg::Export => {
                self.snd.moving = Some(true);
                let (c, sh) = (self.client.clone(), self.shell.clone());
                crate::net::bg(move || {
                    let name = format!("Arabic Church Assistant sounds {}.zip", chrono::Local::now().format("%Y-%m-%d"));
                    Message::Sounds(SndMsg::Exported(sh.place_for_sounds(&name).map(|p| {
                        let file = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                        (file, c.post("/api/sounds/export", &json!({ "path": p.to_string_lossy() })))
                    })))
                })
            }
            SndMsg::Exported(r) => {
                self.snd.moving = None;
                match r {
                    None => {}
                    Some((file, Ok(v))) => {
                        let count = n(&v, "count") as usize;
                        self.info(either(format!("Sounds exported to “{file}”: {count}."), format!("تم تصدير الأصوات إلى «{file}»: {count}.")), "sounds", Some(6000));
                    }
                    Some((_, Err(e))) => self.error(either(format!("The sounds could not be exported: {e}"), format!("تعذّر تصدير الأصوات: {}", t(&e))), "sounds", Some(8000)),
                }
                Task::none()
            }
            SndMsg::Import => {
                self.snd.moving = Some(false);
                let sh = self.shell.clone();
                crate::net::bg(move || Message::Sounds(SndMsg::Take(sh.pick_sound_set(), false)))
            }
            SndMsg::Take(Some(p), settle) => self.snd_take(p, settle),
            SndMsg::Take(None, _) => {
                self.snd.moving = None;
                Task::none()
            }
            SndMsg::Taken(p, settle, r) => {
                self.snd.moving = None;
                match r {
                    Ok(v) => self.snd_taken(p, settle, &v),
                    Err(e) => self.error(e, "sounds", Some(8000)),
                }
                Task::none()
            }
            SndMsg::Added(count, r) => {
                self.snd.adding = self.snd.adding.saturating_sub(count);
                match r {
                    Ok(v) => {
                        if let Some([f, more @ ..]) = v.get("failed").and_then(Value::as_array).map(Vec::as_slice) {
                            let (name, e, n) = (s(f, "name"), t(s(f, "error")), more.len());
                            let (en, ar) = if n > 0 { (format!(" and {n} more"), format!(" و{n} غيره")) } else { Default::default() };
                            self.error(either(format!("Could not add “{name}”{en}: {e}"), format!("تعذّرت إضافة «{name}»{ar}: {e}")), "sounds", Some(8000));
                        }
                    }
                    Err(e) => self.error(e, "sounds", Some(7000)),
                }
                Task::none()
            }
            SndMsg::Find(v) => {
                self.snd.find = v;
                Task::none()
            }
            SndMsg::FindGo => {
                let what = self.snd.find.clone();
                self.snd_find(&what)
            }
            SndMsg::FindOnScreen(id) => self.snd_find(&format!("https://youtu.be/{id}")),
            SndMsg::Options(id) => {
                let open = self.snd.sel.as_deref() != Some(id.as_str());
                self.snd_options(open.then_some(id))
            }
            SndMsg::Wave(id, w) => {
                self.snd.asked.retain(|a| *a != id);
                if let Some(w) = w {
                    self.snd.waves.insert(id, Arc::new(w));
                }
                Task::none()
            }
            SndMsg::Name(v) => {
                self.snd.name = v.clone();
                // (an empty box is one being typed in: the name stays what it was)
                if v.trim().is_empty() { Task::none() } else { self.snd_change("name", json!(v), false) }
            }
            SndMsg::NameDone => self.snd_send(),
            SndMsg::Set(k, v) => {
                let kept = self.snd_change(k, json!(v), false);
                if k != "volume" || !self.snd_chosen_plays() {
                    return kept;
                }
                let heard = self.snd_ask("live", json!({ "id": self.snd.sel, "volume": v }));
                Task::batch([kept, heard])
            }
            SndMsg::SetDone => self.snd_send(),
            SndMsg::Repeat(on) => self.snd_change("repeat", json!(on), true),
            SndMsg::Drag(end, x) => {
                self.snd.typed = None;
                let kept = self.snd_end(end, x, false);
                if end == End::To { kept } else { Task::batch([kept, self.snd_hear_end(end)]) }
            }
            SndMsg::DragDone(end) => {
                let kept = self.snd_send();
                if end == End::From { kept } else { Task::batch([kept, self.snd_hear_end(end)]) }
            }
            SndMsg::Typed(end, v) => {
                let x = read_clock(&v);
                self.snd.typed = Some((end, v));
                x.map_or(Task::none(), |x| self.snd_end(end, x, false))
            }
            SndMsg::TypedDone(end) => {
                let typed = self.snd.typed.take_if(|x| x.0 == end).is_some();
                let kept = self.snd_send();
                if typed { Task::batch([kept, self.snd_hear_end(end)]) } else { kept }
            }
            SndMsg::Nudge(end, by) => {
                self.snd.typed = None;
                let Some(at) = self.snd_chosen().map(|v| n(v, if end == End::From { "from" } else { "to" })) else { return Task::none() };
                let kept = self.snd_end(end, ((at + by) * 10.0).round() / 10.0, false);
                Task::batch([kept, self.snd_hear_end(end)])
            }
            SndMsg::Mark(x) => {
                self.snd.mark = ms(x);
                // (it goes on with the hand also when it comes to its end under it)
                let plays = self.snd_chosen_plays();
                if *self.snd.hand.get_or_insert(plays) { self.snd_hear(x) } else { Task::none() }
            }
            SndMsg::MarkDone => {
                self.snd.hand = None;
                Task::none()
            }
            SndMsg::PlayHere => {
                let Some(id) = self.snd.sel.clone() else { return Task::none() };
                if self.snd_chosen_plays() {
                    self.snd_let_go();
                    return self.snd_post("stop", json!({ "id": id, "over": 0.1 }));
                }
                // (after what was changed of it a moment ago)
                let changed = self.snd_send();
                let play = self.snd_ask("play", json!({ "id": id, "at": self.snd.mark }));
                Task::batch([changed, play])
            }
            SndMsg::Lift(id) => {
                self.snd.lifted = id;
                Task::none()
            }
            SndMsg::Scroll(y) => iced::widget::operation::scroll_by(LIST, iced::widget::operation::AbsoluteOffset { x: 0.0, y }),
            SndMsg::Put(id, before) => {
                let ids = |l: &[Value]| -> Vec<String> { l.iter().map(|x| s(x, "id").to_string()).collect() };
                let was = ids(&self.snd.list);
                let Some(i) = was.iter().position(|x| *x == id) else { return Task::none() };
                let x = self.snd.list.remove(i);
                let to = before.and_then(|b| self.snd.list.iter().position(|x| s(x, "id") == b)).unwrap_or(self.snd.list.len());
                self.snd.list.insert(to, x);
                let now = ids(&self.snd.list);
                if now == was {
                    return Task::none();
                }
                self.snd.order = Some((now.clone(), Instant::now() + KEPT));
                self.snd_ask("order", json!({ "ids": now }))
            }
            SndMsg::NameOn(id) => {
                let Some(name) = self.snd(&id).map(|x| s(x, "name").to_string()) else { return Task::none() };
                self.snd.naming = Some((id, name));
                Task::batch([in_sight(), iced::widget::operation::focus(NAME), iced::widget::operation::select_all(NAME)])
            }
            SndMsg::NameTyped(v) => {
                if let Some(n) = &mut self.snd.naming {
                    n.1 = v;
                }
                Task::none()
            }
            SndMsg::NameLeave => {
                self.snd.naming = None;
                Task::none()
            }
            SndMsg::NameKeep => {
                let Some((id, name)) = self.snd.naming.take() else { return Task::none() };
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                if name.is_empty() || self.snd(&id).is_none_or(|x| s(x, "name") == name) {
                    return Task::none();
                }
                if self.snd.sel.as_deref() == Some(&id) {
                    self.snd.name = name.clone();
                }
                self.snd_hold(&id, "name", json!(name));
                self.snd_ask("change", json!({ "id": id, "name": name }))
            }
            SndMsg::Delete => {
                let Some((id, name)) = self.snd_chosen().map(|v| (s(v, "id").to_string(), s(v, "name").to_string())) else { return Task::none() };
                let q = either(format!("Delete “{name}” from the sounds on this PC?\n\nThis cannot be undone."), format!("هل تريد حذف «{name}» من الأصوات على هذا الكمبيوتر؟\n\nلا يمكن التراجع عن ذلك."));
                self.frame.confirm = Some((q, Box::new(Message::Sounds(SndMsg::DeleteYes(id)))));
                Task::none()
            }
            SndMsg::DeleteYes(id) => {
                self.snd_let_go();
                (self.snd.sel, self.snd.unsent) = (None, Map::new());
                self.snd.held.remove(&id);
                self.snd.waves.remove(&id);
                self.snd_ask("remove", json!({ "id": id }))
            }
            SndMsg::Asked(path, r) => {
                // (where a hand has gone on to meanwhile is still to be heard)
                let last = path == "seek" && !self.snd.queue.iter().any(|x| x.0 == path);
                if last {
                    self.snd.sent_to = None;
                }
                match r {
                    Ok((Value::Array(playing), at)) if last => (self.snd.playing, self.snd.told) = (playing, Some(at)),
                    Ok(_) => {}
                    Err(e) => self.error(e, "sounds", Some(6000)),
                }
                self.snd_next()
            }
            SndMsg::Failed(e) => {
                self.error(e, "sounds", Some(6000));
                Task::none()
            }
        }
    }
    /// what was just added is no longer marked
    pub(crate) fn snd_settled(&mut self) {
        self.snd.fresh.clear();
    }

    /// the tab's state in short (Console::probe)
    pub(crate) fn snd_probe(&self) -> Value {
        json!({ "names": self.snd.list.iter().map(|x| s(x, "name")).collect::<Vec<_>>(), "sel": self.snd.sel, "playing": self.snd.playing.len(), "find": self.snd.find, "adding": self.snd.adding,
            "waves": self.snd.waves.len(), "mark": self.snd.mark, "at": self.snd.sel.as_deref().and_then(|id| self.snd_now(id)).map(|x| x.0), "moving": self.snd.moving, "moves": self.snd_moves(), "chosen": self.snd_chosen(), "lifted": self.snd.lifted, "naming": self.snd.naming.as_ref().map(|n| n.1.as_str()) })
    }

    // ================================================================== the view
    pub(crate) fn sounds_view(&self) -> El<'_> {
        let list = container(self.snd_list()).width(Length::FillPortion(1)).height(Length::Fill);
        match self.snd_chosen() {
            None => list.into(),
            Some(x) => row![list, container(self.snd_panel(x)).width(Length::FillPortion(1)).height(Length::Fill)].spacing(12).height(Length::Fill).into(),
        }
    }
    fn snd_list(&self) -> El<'_> {
        let m = |m: SndMsg| Some(Message::Sounds(m));
        let count = if self.snd.list.is_empty() { String::new() } else { self.snd.list.len().to_string() };
        let busy = self.snd.adding > 0;
        // (the first two: all of them from another computer and to one; in a narrow list only their icons)
        let buttons = |plain: bool| -> El<'_> {
            let one = |ic: &'static str, (label, now): (&str, &str), at: bool, on: bool, x: SndMsg, about: &str| -> El<'_> {
                let word = Bit::T(if self.snd.moving == Some(at) { now } else { label });
                let bits = [Bit::Ic(ic), word];
                tip(small(Btn::Normal).of(if plain { &bits[..1] } else { &bits }, if on && self.snd.moving.is_none() { m(x) } else { None }), about)
            };
            row![
                one("download", ("Import", "Importing…"), false, true, SndMsg::Import, "Import: the sounds of a file that was made with Export, with their settings"),
                one("upload", ("Export", "Exporting…"), true, !self.snd.list.is_empty(), SndMsg::Export, "Export: all the sounds with their settings, in one file"),
                ibtn("plus", if busy { "Adding…" } else { "Add files" }, Btn::Normal, true, if busy { None } else { m(SndMsg::AddFiles) }),
            ]
            .spacing(10)
            .into()
        };
        let top: Vec<El> = vec![h2("Sounds").into(), dim(count), sp(), first_that_fits(vec![buttons(false), buttons(true)])];
        let mut body = column![self.snd_find_box()];
        let tiles: El = if self.snd.told.is_none() {
            // (not told yet: not "no sounds" for a moment)
            sp()
        } else if self.snd.list.is_empty() {
            let mut said = each_word("Drop sounds here, or", 13.0, 400, th::SOFT);
            said.push(gap(4.0));
            said.push(link("choose files", 13.0, Message::Sounds(SndMsg::AddFiles)));
            let said = flow_mid(said, aca_ui::i18n::is_rtl(), [0.0, 0.0]);
            let kinds = muted(t("MP3, M4A, WAV, FLAC or OGG, or a video for its sound. Kept on this PC.")).align(Align::Center).width(Length::Fill);
            let words_ = column![icon("volume", 20.0, th::SOFT), said, kinds].spacing(6).align_x(Alignment::Center);
            let zone = Dashed { fill: th::BAR, line: th::STRONG_LINE, radius: th::R };
            let zone = button(stack![tall_at_least(132.0, container(words_).width(Length::Fill).padding(13))].push_under(zone)).width(Length::Fill).padding(0).style(|_, _| button::Style::default());
            container(zone.on_press(Message::Sounds(SndMsg::AddFiles))).padding(12).height(Length::Fill).into()
        } else {
            let ids: Vec<String> = self.snd.list.iter().map(|x| s(x, "id").to_string()).collect();
            let naming = self.snd.naming.as_ref().and_then(|n| ids.iter().position(|i| *i == n.0));
            let parts = self.snd.list.iter().enumerate().map(|(i, x)| self.snd_tile(i, x)).collect();
            scroll(Tiles { parts, ids, naming }).id(LIST).height(Length::Fill).into()
        };
        // (files dragged over the window: where they go)
        let tiles: El = if self.img.over {
            let words_ = column![icon("upload", 20.0, th::GOLD), words(t("Drop them here"), 14.0, 600, th::TEXT)].spacing(8).align_x(Alignment::Center);
            let lit = container(words_).center(Length::Fill).style(|_| container::background(Color { a: 0.92, ..th::PANEL }));
            stack![tiles, container(stack![lit, El::from(Dashed { fill: Color::TRANSPARENT, line: th::GOLD, radius: th::R })]).padding(12)].into()
        } else {
            tiles
        };
        body = body.push(container(tiles).height(Length::Fill));
        if !self.snd.list.is_empty() {
            body = body.push(rule()).push(self.snd_bar());
        }
        panel(top, body.into())
    }
    /// YouTube's box over the sounds (24 Dec 2026, the user: "I want the youtube search to be more prominent and I want it to
    /// be able to search all of youtube, not just a link"): as large as the Videos tab's
    fn snd_find_box(&self) -> El<'_> {
        let go = Message::Sounds(SndMsg::FindGo);
        let typed = bare("Search YouTube for a sound, or paste a link", &self.snd.find, |v| Message::Sounds(SndMsg::Find(v))).on_submit(go.clone()).font(plex_ar(400)).size(16.0);
        let find = search_box(vec![icon("video", 18.0, th::GOLD), typed.into()], 44.0);
        let mut parts: Vec<(El, Option<f32>)> = vec![(find, Some(200.0)), (big(Btn::Primary).h(44.0).px(20.0).of(&[Bit::T("Search")], Some(go)), None)];
        if let Some(id) = self.scr.playing.clone() {
            parts.push((big(Btn::Normal).h(44.0).of(&[Bit::T("The video on screen")], Some(Message::Sounds(SndMsg::FindOnScreen(id)))), None));
        }
        column![container(wrap(parts, [8.0, 8.0])).padding(12).width(Length::Fill).style(|_| container::background(Color::from_rgb8(0x12, 0x13, 0x16))), rule_in(th::LINE)].into()
    }
    /// One sound: anywhere on it plays it, or stops it; its options in the corner.
    fn snd_tile<'a>(&'a self, i: usize, x: &'a Value) -> El<'a> {
        let id = s(x, "id").to_string();
        let now = self.snd_now(&id);
        let fresh = self.snd.fresh.contains(&id);
        let (from, to) = (n(x, "from"), n(x, "to"));
        let long = (to - from).max(0.0);
        let repeat = truthy(x.get("repeat"));
        let open = self.snd.sel.as_deref() == Some(id.as_str());
        let (line, bg) = match now {
            Some((_, false)) => (th::GOLD, th::over(th::GOLD_SOFT, th::RAISED)),
            Some((_, true)) => (th::GOLD_LINE, th::RAISED),
            None if fresh => (th::GOLD_LINE, th::over(th::GOLD_SOFT, th::RAISED)),
            None if open => (th::MUTED, th::RAISED),
            None => (th::LINE_2, th::RAISED),
        };
        let ink = if now.is_some_and(|x| !x.1) { th::GOLD } else { th::SOFT };
        let sign = container(icon(if now.is_some() { "stop" } else { "playing" }, 15.0, ink)).center_x(30).center_y(30).style(move |_| th::boxed(if now.is_some() { Color::TRANSPARENT } else { th::STRONG }, Color::TRANSPARENT, 15.0));
        // (its time: how long it is; playing, what is left, or that it goes on)
        let time = match now {
            Some((_, true)) => t("Fading out…"),
            Some((at, _)) if repeat => clock(at - from).split('.').next().unwrap_or("").to_string(),
            Some((at, _)) => format!("−{}", short(to - at)),
            None if fresh => t("Just added"),
            None if long > 0.0 => short(long.round().max(1.0)),
            None => String::new(),
        };
        let mut under = row![words(time, th::SMALL, 400, if now.is_some() { th::TEXT } else { th::MUTED })].spacing(5).align_y(Alignment::Center);
        if repeat {
            under = under.push(icon("repeat", 11.0, if now.is_some() { th::GOLD } else { th::MUTED }));
        }
        under = under.push(sp());
        if i < 9 {
            under = under.push(kbd(&(i + 1).to_string()));
        }
        let naming = self.snd.naming.as_ref().filter(|n| n.0 == id);
        let name: El = match naming {
            Some((_, typed)) => NameBox(field_h("Name", typed, |v| Message::Sounds(SndMsg::NameTyped(v)), 30.0).id(NAME).on_submit(Message::Sounds(SndMsg::NameKeep)).into()).into(),
            // (24 px at its end: the options' button is over it)
            None => {
                let name = clamp(s(x, "name"), 2, |x| words(x, th::FONT_SIZE, 500, th::TEXT).font(plex_ar(500)).dir(Dir::Auto).align(Align::Left).width(Length::Fill));
                container(name).padding(Padding { right: 24.0, ..Padding::ZERO }).into()
            }
        };
        let head = row![sign, container(name).width(Length::Fill).height(38).align_y(Alignment::Center)].spacing(10).align_y(Alignment::Center);
        let part = now.map_or(0.0, |(at, _)| if long > 0.0 { ((at - from) / long).clamp(0.0, 1.0) } else { 0.0 });
        let done = Bar { part: part as f32, on: now.is_some() };
        let all = column![head, container(under).padding(Padding { left: 40.0, ..Padding::ZERO }).height(20).align_y(Alignment::Center), done].spacing(5);
        let pad = Padding { top: 8.0, right: 9.0, bottom: 8.0, left: 9.0 };
        let tile = move |inside: El<'a>, bg: Color| container(inside).width(Length::Fill).padding(1).style(move |_| th::boxed(bg, line, th::RADIUS));
        if naming.is_some() {
            // (no press plays it while its name is typed)
            return tile(container(all).width(Length::Fill).padding(pad).into(), bg).id(NAMED).into();
        }
        let press = button(all).width(Length::Fill).padding(pad).style(|_, _| button::Style::default()).on_press(Message::Sounds(SndMsg::Press(id.clone())));
        // its options; the mouse over it: its name too
        let over = if now.is_none() { th::HOVER } else { bg };
        let two = |name: bool| -> El<'a> {
            let mut r = row![];
            if name {
                r = r.push(tip(icon_btn("pencil", 28.0, th::MUTED, Tone::FULL, Some(Message::Sounds(SndMsg::NameOn(id.clone())))), "Rename"));
            }
            r = r.push(tip(icon_btn("sliders", 28.0, if open { th::GOLD } else { th::MUTED }, Tone::FULL, Some(Message::Sounds(SndMsg::Options(id.clone())))), "How it is played"));
            let r = container(r).style(move |_| container::background(if name { over } else { Color::TRANSPARENT }));
            container(r).width(Length::Fill).height(Length::Fill).align_x(Alignment::End).padding(4).into()
        };
        let all = stack![press, hover(two(false), two(true))];
        // (held in the hand: a little see-through)
        let bg = if self.snd.lifted.as_deref() == Some(s(x, "id")) { Color { a: 0.8, ..bg } } else { bg };
        tile(under_mouse(all, if now.is_none() { over } else { Color::TRANSPARENT }, th::RADIUS - 1.0), bg).into()
    }
    /// the foot: all of them at once
    fn snd_bar(&self) -> El<'_> {
        let any = !self.snd.playing.is_empty();
        let m = |on: bool, m: SndMsg| on.then_some(Message::Sounds(m));
        let slider = range(0.0, 100.0, 1.0, self.snd.volume, |v| Message::Sounds(SndMsg::Volume(v)), Message::Sounds(SndMsg::VolumeDone), th::GOLD, Tone::FULL);
        // (as long as there is room: a small move of it is a small change)
        let volume = row![icon("volume", 15.0, th::SOFT), slider, words(format!("{}%", self.snd.volume.round()), th::SMALL, 400, th::SOFT).align(Align::Right).width(36)].spacing(10).align_y(Alignment::Center);
        let parts: Vec<(El, Option<f32>)> = vec![
            (tbtn("Fade out", Btn::Strong, false, m(self.snd_playing() > 0, SndMsg::FadeAll)), None),
            (big(Btn::Danger).of(&[Bit::Ic("stop"), Bit::T("Stop")], m(any, SndMsg::StopAll)), None),
            // (beside one's options in the smallest windows the tiles need the room more)
            (from_width(340.0, check_inline(self.snd.solo, "Stop the others when one starts", |on| Message::Sounds(SndMsg::Solo(on)))), None),
            (from_width(340.0, check_inline(self.snd.duck, "Lower the video while one plays", |on| Message::Sounds(SndMsg::Duck(on)))), None),
        ];
        container(column![tip(volume, "Volume of all the sounds"), wrap(parts, [10.0, 6.0])].spacing(10)).padding(Padding { top: 12.0, right: 14.0, bottom: 10.0, left: 14.0 }).into()
    }

    /// How the chosen one is played.
    fn snd_panel<'a>(&'a self, x: &'a Value) -> El<'a> {
        let m = |m: SndMsg| Message::Sounds(m);
        let id = s(x, "id").to_string();
        let now = self.snd_now(&id);
        let (length, from, to) = (n(x, "length"), n(x, "from"), n(x, "to"));
        let name = field_h("Name", &self.snd.name, |v| Message::Sounds(SndMsg::Name(v)), 30.0).on_submit(m(SndMsg::NameDone));
        let top: Vec<El> = vec![name.into(), x_btn(Tone::FULL, m(SndMsg::Options(id.clone())))];
        // the wave, its two ends, and the times
        let wave = Wave { bars: self.snd.waves.get(&id).cloned(), length: length.max(0.001), from, to, mark: self.snd.mark, at: now.map(|x| x.0) };
        let wave = container(wave).height(104).width(Length::Fill).style(|_| th::boxed(th::FIELD, th::LINE_2, th::R)).padding(1).clip(true);
        let time = |end: End, label: &str, v: f64| -> El<'a> {
            let shown = self.snd.typed.as_ref().filter(|x| x.0 == end).map_or_else(|| clock(v), |x| x.1.clone());
            let on: fn(String) -> Message = if end == End::From { |v| Message::Sounds(SndMsg::Typed(End::From, v)) } else { |v| Message::Sounds(SndMsg::Typed(End::To, v)) };
            let step = |label: &str, by: f64| small(Btn::Normal).px(8.0).of(&[Bit::T(label)], Some(m(SndMsg::Nudge(end, by))));
            row![muted(t(label)).width(38), step("−", -0.1), field_h("", &shown, on, 28.0).on_submit(m(SndMsg::TypedDone(end))).width(if length < 3600.0 { 74 } else { 88 }), step("+", 0.1)].spacing(5).align_y(Alignment::Center).into()
        };
        let here = self.snd_chosen_plays();
        let times = wrap(
            vec![(time(End::From, "Start", from), None), (time(End::To, "End", to), None), (sp(), Some(0.0)), (tip(ibtn(if here { "stop" } else { "playing" }, if here { "Stop" } else { "Play from here" }, Btn::Normal, true, Some(m(SndMsg::PlayHere))), "From the white line"), None)],
            [14.0, 8.0],
        );
        let slider = |label: &str, k: &'static str, most: f32, step: f32, v: f64, shown: String| -> El<'a> {
            let on: fn(f32) -> Message = match k {
                "volume" => |v| Message::Sounds(SndMsg::Set("volume", v)),
                "fadeIn" => |v| Message::Sounds(SndMsg::Set("fadeIn", v)),
                _ => |v| Message::Sounds(SndMsg::Set("fadeOut", v)),
            };
            row![words(t(label), th::FONT_SIZE, 400, th::TEXT).width(104), range(0.0, most, step, v as f32, on, m(SndMsg::SetDone), th::GOLD, Tone::FULL), words(shown, th::SMALL, 600, th::TEXT).align(Align::Right).width(46)]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
        };
        let secs = |v: f64| if v <= 0.0 { "–".to_string() } else { either(format!("{v} s"), format!("{v} ث")) };
        let (fade_in, fade_out) = (n(x, "fadeIn"), n(x, "fadeOut"));
        let sliders = column![
            slider("Volume", "volume", 200.0, 5.0, n(x, "volume"), format!("{}%", n(x, "volume").round())),
            slider("Fade in", "fadeIn", 10.0, 0.5, fade_in, secs(fade_in)),
            slider("Fade out", "fadeOut", 10.0, 0.5, fade_out, secs(fade_out)),
        ]
        .spacing(14);
        let foot = row![sp(), small(Btn::Danger).of(&[Bit::Ic("trash"), Bit::T("Delete")], Some(m(SndMsg::Delete)))].align_y(Alignment::Center);
        let body = column![
            column![wave, times].spacing(10),
            sliders,
            check(truthy(x.get("repeat")), words(t("Repeat until it is stopped"), th::FONT_SIZE, 400, th::TEXT), |on| Message::Sounds(SndMsg::Repeat(on))),
        ]
        .spacing(16);
        panel(top, column![scroll(container(body).padding(14)).height(Length::Fill), rule(), container(foot).padding([8, 12])].into())
    }
}

/// the place of a tile's two small buttons: a drag does not begin there
pub(crate) fn corner(b: Rectangle) -> Rectangle {
    Rectangle { x: b.x + b.width - 62.0, width: 62.0, height: 34.0, ..b }
}
/// The tile a name is typed on brought into sight, if it is not.
fn in_sight() -> Task<Message> {
    use iced::advanced::widget::operation::{Outcome, Scrollable, scrollable};
    use iced::advanced::widget::{Id, Operation};
    #[derive(Default)]
    struct Find {
        seen: Option<(Rectangle, Vector)>,
        at: Option<Rectangle>,
    }
    impl Operation<Message> for Find {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
            operate(self);
        }
        fn scrollable(&mut self, id: Option<&Id>, bounds: Rectangle, _c: Rectangle, moved: Vector, _s: &mut dyn Scrollable) {
            if id == Some(&Id::new(LIST)) {
                self.seen = Some((bounds, moved));
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&Id::new(NAMED)) {
                self.at = Some(bounds);
            }
        }
        fn finish(&self) -> Outcome<Message> {
            let (Some((v, moved)), Some(at)) = (self.seen, self.at) else { return Outcome::None };
            let (top, end) = (at.y - v.y - 12.0, at.y - v.y + at.height + 12.0);
            let y = if top < moved.y {
                top
            } else if end > moved.y + v.height {
                end - v.height
            } else {
                return Outcome::None;
            };
            Outcome::Chain(Box::new(scrollable::scroll_to(Id::new(LIST), scrollable::AbsoluteOffset { x: None, y: Some(y.max(0.0)) })))
        }
    }
    iced::advanced::widget::operate(Find::default())
}

/// How far a playing sound has come: a thin line at its tile's foot.
struct Bar {
    part: f32,
    on: bool,
}
impl Widget<Message, Theme, Renderer> for Bar {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(3.0))
    }
    fn layout(&mut self, _t: &mut Tree, _r: &Renderer, l: &Limits) -> Node {
        Node::new(Size::new(l.max().width, 3.0))
    }
    fn draw(&self, _t: &Tree, r: &mut Renderer, _th: &Theme, _st: &renderer::Style, layout: Layout<'_>, _c: mouse::Cursor, _v: &Rectangle) {
        use iced::advanced::Renderer as _;
        let b = layout.bounds();
        let border = iced::Border { radius: 1.5.into(), ..Default::default() };
        r.fill_quad(Quad { bounds: b, border, ..Quad::default() }, if self.on { th::STRONG_LINE } else { th::STRONG });
        if self.on && self.part * b.width >= 1.0 {
            r.fill_quad(Quad { bounds: Rectangle { width: b.width * self.part, ..b }, border, ..Quad::default() }, th::GOLD);
        }
    }
}
impl<'a> From<Bar> for El<'a> {
    fn from(w: Bar) -> Self {
        El::new(w)
    }
}

/// A sound's wave: the part that is played in gold between its two ends (dragged), and the white line: where "Play from
/// here" begins, and while it plays where it is (put elsewhere by a press, moved with the hand that holds it).
struct Wave {
    bars: Option<Arc<Vec<u8>>>,
    length: f64,
    from: f64,
    to: f64,
    mark: f64,
    at: Option<f64>,
}
/// what is dragged (an end: how far beside it the hand is, and whether it has moved it yet)
#[derive(Clone, Copy, PartialEq, Default)]
enum Held {
    #[default]
    No,
    End(End, f32, bool),
    Mark,
}
impl Wave {
    /// (8 px at each side for the handles)
    const SIDE: f32 = 8.0;
    fn x(&self, b: Rectangle, s: f64) -> f32 {
        b.x + Self::SIDE + (b.width - 2.0 * Self::SIDE) * (s / self.length).clamp(0.0, 1.0) as f32
    }
    fn s(&self, b: Rectangle, x: f32) -> f64 {
        ((x - b.x - Self::SIDE) / (b.width - 2.0 * Self::SIDE).max(1.0)).clamp(0.0, 1.0) as f64 * self.length
    }
    /// the end the pointer is on (two that are close: the one on its side)
    fn end_at(&self, b: Rectangle, x: f32) -> Option<(End, f32)> {
        let (a, z) = (self.x(b, self.from), self.x(b, self.to));
        let (da, dz) = (x - a, x - z);
        let near = |d: f32| d.abs() <= 10.0;
        match (near(da), near(dz)) {
            (true, true) if x < (a + z) / 2.0 => Some((End::From, da)),
            (_, true) => Some((End::To, dz)),
            (true, _) => Some((End::From, da)),
            _ => None,
        }
    }
}
impl Widget<Message, Theme, Renderer> for Wave {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Held>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Held::No)
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _t: &mut Tree, _r: &Renderer, l: &Limits) -> Node {
        Node::new(l.max())
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, _r: &Renderer, _cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, _v: &Rectangle) {
        let (held, b) = (tree.state.downcast_mut::<Held>(), layout.bounds());
        let mut say = |m: SndMsg| shell.publish(Message::Sounds(m));
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(p) = cursor.position_over(b) else { return };
                *held = match self.end_at(b, p.x) {
                    Some((e, off)) => Held::End(e, off, false),
                    None => {
                        say(SndMsg::Mark(self.s(b, p.x)));
                        Held::Mark
                    }
                };
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => match held {
                Held::End(e, off, moved) => {
                    *moved = true;
                    say(SndMsg::Drag(*e, self.s(b, position.x - *off)));
                }
                Held::Mark => say(SndMsg::Mark(self.s(b, position.x))),
                Held::No => return,
            },
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => match std::mem::take(held) {
                Held::No => return,
                Held::End(e, _, true) => say(SndMsg::DragDone(e)),
                // (pressed on an end and not moved: a press like any other, where the hand is)
                Held::End(e, off, false) => {
                    say(SndMsg::Mark(self.s(b, self.x(b, if e == End::From { self.from } else { self.to }) + off)));
                    say(SndMsg::MarkDone);
                }
                Held::Mark => say(SndMsg::MarkDone),
            },
            _ => return,
        }
        shell.capture_event();
    }
    fn draw(&self, _t: &Tree, r: &mut Renderer, _th: &Theme, _st: &renderer::Style, layout: Layout<'_>, _c: mouse::Cursor, _v: &Rectangle) {
        use iced::advanced::Renderer as _;
        let b = layout.bounds();
        let mut fill = |x: f32, y: f32, width: f32, height: f32, radius: f32, c: Color| {
            r.fill_quad(Quad { bounds: Rectangle { x, y, width, height }, border: iced::Border { radius: radius.into(), ..Default::default() }, ..Quad::default() }, c);
        };
        let (a, z, mid) = (self.x(b, self.from), self.x(b, self.to), b.y + b.height / 2.0);
        fill(a, b.y, z - a, b.height, 0.0, Color { a: 0.07, ..th::GOLD });
        let (left, wide) = (b.x + Self::SIDE, b.width - 2.0 * Self::SIDE);
        let count = (wide / 3.0).floor().max(1.0) as usize;
        for i in 0..count {
            let x = left + i as f32 * 3.0;
            let loud = match &self.bars {
                Some(w) => {
                    let at = |i: usize| i * w.len() / count;
                    w[at(i)..at(i + 1).max(at(i) + 1).min(w.len())].iter().copied().max().unwrap_or(0) as f32 / 255.0
                }
                None => 0.0,
            };
            // (quiet sounds are seen too)
            let h = (loud.sqrt() * (b.height - 18.0)).max(2.0).round();
            let inside = x + 1.0 >= a && x + 1.0 <= z;
            fill(x, (mid - h / 2.0).round(), 2.0, h, 0.0, if inside { Color { a: 0.85, ..th::GOLD } } else { th::STRONG_LINE });
        }
        for (x, side) in [(a, -1.0f32), (z, 1.0)] {
            fill(x - 1.0, b.y, 2.0, b.height, 0.0, th::GOLD);
            fill(if side < 0.0 { x - 7.0 } else { x }, mid - 13.0, 7.0, 26.0, 2.0, th::GOLD);
        }
        let m = self.x(b, self.at.unwrap_or(self.mark));
        fill(m - 1.0, b.y + 2.0, 2.0, b.height - 4.0, 0.0, Color::WHITE);
        if self.at.is_none() {
            fill(m - 4.0, b.y + 2.0, 8.0, 5.0, 1.0, Color::WHITE);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, _v: &Rectangle, _r: &Renderer) -> mouse::Interaction {
        let b = layout.bounds();
        match (tree.state.downcast_ref::<Held>(), cursor.position_over(b)) {
            (Held::End(..), _) => mouse::Interaction::ResizingHorizontally,
            (_, Some(p)) if self.end_at(b, p.x).is_some() => mouse::Interaction::ResizingHorizontally,
            (_, Some(_)) => mouse::Interaction::Pointer,
            _ => mouse::Interaction::default(),
        }
    }
}
impl<'a> From<Wave> for El<'a> {
    fn from(w: Wave) -> Self {
        El::new(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_and_links() {
        assert_eq!((clock(62.55), clock(0.0), clock(3725.0), short(59.2), short(3600.0)), ("1:02.6".into(), "0:00.0".into(), "1:02:05.0".into(), "1:00".into(), "1:00:00".into()));
        for (x, want) in [("62.5", Some(62.5)), ("1:02.5", Some(62.5)), (" ١:٠٢٫٥ ", Some(62.5)), ("1:02:03", Some(3723.0)), ("", None), ("1:x", None), ("-3", None), ("1:2:3:4", None)] {
            assert_eq!(read_clock(x), want, "{x}");
        }
        let id = Some("jNQXAC9IVRw".to_string());
        for l in [
            "https://www.youtube.com/watch?v=jNQXAC9IVRw",
            "https://www.youtube.com/watch?list=PLx&v=jNQXAC9IVRw&t=3s",
            "youtu.be/jNQXAC9IVRw?si=abc",
            "https://m.youtube.com/shorts/jNQXAC9IVRw",
            "https://www.youtube.com/live/jNQXAC9IVRw?feature=share",
            "https://www.youtube-nocookie.com/embed/jNQXAC9IVRw",
            " jNQXAC9IVRw ",
        ] {
            assert_eq!(video_id(l), id, "{l}");
        }
        assert_eq!(video_id("dQwfwAwgWcQ"), Some("dQwfwAwgWcQ".into()));
        for l in ["", "hello", "celebration", "Celebration", "CELEBRATION", "sad music for plays", "https://www.youtube.com/playlist?list=PL123", "https://example.com/watch?v=jNQXAC9IVRw", "https://www.youtube.com/watch?v=short"] {
            assert_eq!(video_id(l), None, "{l}");
        }
    }
}
