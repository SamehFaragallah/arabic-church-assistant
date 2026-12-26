//! The On screen column: what is showing (the pill and the preview), its controls (video, song, picture), Prev / Next /
//! Back / Clear, what comes next, a message, the display links and the viewer's QR code; and putting things up.
use crate::model::{self, VRef, Vid, fmt_time, num, range_text, s, truthy, verses_json};
use crate::ui::*;
use crate::{Console, Message, Timer, View, Which, now_ms};
use aca_ui::Dir;
use aca_ui::i18n::{is_rtl, t};
use aca_ui::theme::{self as th, Btn};
use iced::widget::{Space, button, column, container, image, responsive, row, text_editor};
use iced::{Alignment, Color, Length, Padding, Task};
use serde_json::{Value, json};
use std::collections::HashMap;

const BUILT_IN_EN: [&str; 4] = ["kjv", "bsb", "web", "asv"];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LyOn {
    pub id: i64,
    pub slide: usize,
    pub total: usize,
    pub title: String,
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ImgOn {
    pub name: String,
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum NextAct {
    Slide,
    Deck,
    Verse,
    Plan,
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NextUi {
    pub key: String,
    pub what: String,
    pub plan_text: String,
    /// a video or a chapter in the plan: (its YouTube id or "", its title)
    pub card: Option<(String, String)>,
    /// a slide of a presentation: its file, which one
    pub deck: Option<(String, usize)>,
    pub act: Option<NextAct>,
}

#[derive(Default)]
pub(crate) struct ScreenUi {
    /// lastScreenState
    pub screen: Value,
    pub playing: Option<String>,
    pub paused: bool,
    pub vid_progress: bool,
    pub vid_pos: f32,
    pub vid_max: f32,
    pub vid_time: String,
    pub vid_dur: String,
    pub vid_state: String,
    pub vid_dragging: bool,
    pub vol_dragging: bool,
    pub volume: f32,
    pub muted: bool,
    pub ly_on: Option<LyOn>,
    pub img_on: Option<ImgOn>,
    pub link_on: Option<Value>,
    pub next_state: Option<Value>,
    pub next: Option<NextUi>,
    pub msg_title: String,
    pub msg_text: text_editor::Content,
    /// the three folding parts: a message, display links, the viewer
    pub sects: [bool; 3],
    pub lb_layout: String,
    pub lb_bg: String,
    pub lb_en: bool,
    pub show_seq: u64,
    /// the online translation's verses kept (enCache: 200 at most)
    pub en_cache: HashMap<String, Value>,
    pub en_order: Vec<String>,
    /// when each video was last started or stopped
    pub last_played: HashMap<String, f64>,
    /// the links (/api/links) and their QR codes
    pub links: Vec<Value>,
    pub qr: HashMap<String, image::Handle>,
    /// YouTube wants this computer signed in: a banner of its own, which no other one takes the place of. It stays until
    /// its button or its × is pressed, or a video plays.
    pub sign_in: Option<crate::Banner>,
}

#[derive(Debug, Clone)]
pub enum ScreenMsg {
    Clear,
    Back,
    BackDone(Result<Value, String>),
    Prev,
    Next,
    VidBack,
    VidFwd,
    VidPause,
    VidRestart,
    VidStop,
    VidMute,
    VidVol(f32),
    VidVolDone,
    VidPos(f32),
    VidPosDone,
    /// the banner's "Sign in to YouTube"
    YtSignIn,
    /// its ×
    YtNotNow,
    LyPrev,
    LyNext,
    LyAll,
    ImgOut,
    ImgIn,
    ImgAll,
    NextGo,
    MsgTitle(String),
    MsgText(text_editor::Action),
    MsgShow,
    Sect(usize),
    LbLayout(String),
    LbBg(String),
    LbEn(bool),
    Cast,
    VlShow,
    Links(Vec<Value>),
    /// the online translation's text for a verse going up (show_seq, the verse, why, the answer)
    English(u64, VRef, String, Result<Value, String>),
    Warmed(String, Value),
    DisplayEnglish(String, Option<std::sync::Arc<aca_text::Bible>>),
}

/// both(ar, en): a reference in both languages, the app's own first
pub(crate) fn both(ar: &str, en: &str) -> String {
    if is_rtl() { format!("{ar} · {en}") } else { format!("{en} · {ar}") }
}

impl Console {
    fn is_online_english(&self) -> bool {
        matches!(self.ss("englishVersion").as_str(), "esv" | "apibible")
    }
    fn online_name(&self) -> String {
        if self.ss("englishVersion") == "esv" {
            "ESV".into()
        } else if self.ss("apiBibleAbbr").is_empty() {
            "API.Bible".into()
        } else {
            self.ss("apiBibleAbbr")
        }
    }
    fn en_key(&self, r: &VRef) -> String {
        format!("{}|{}|{}.{}.{}-{}", self.ss("englishVersion"), self.ss("apiBibleId"), r.book, r.chapter, r.verse.unwrap_or(0), r.end())
    }
    fn en_path(r: &VRef) -> String {
        format!("/api/verse-en?b={}&c={}&v={}&e={}", r.book, r.chapter, r.verse.unwrap_or(0), r.end())
    }
    /// the English on this PC for a passage: (verses, version)
    pub(crate) fn english_local(&self, r: &VRef) -> Option<(Value, String)> {
        let b = self.bible_en.as_ref()?;
        Some((verses_json(&range_text(r, b)), self.bible_en_version.to_uppercase()))
    }
    /// an online answer kept: (verses, version, fumsToken)
    fn english_cached(&self, r: &VRef) -> Option<(Value, String, Value)> {
        let j = self.scr.en_cache.get(&self.en_key(r))?;
        let vs = j.get("verses").filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))?;
        Some((vs.clone(), s(j, "version").to_string(), j.get("fumsToken").cloned().unwrap_or(Value::Null)))
    }
    fn keep_english(&mut self, key: String, j: Value) {
        if !self.scr.en_cache.contains_key(&key) {
            self.scr.en_order.push(key.clone());
        }
        self.scr.en_cache.insert(key, j);
        if self.scr.en_order.len() > 200 {
            let old = self.scr.en_order.remove(0);
            self.scr.en_cache.remove(&old);
        }
    }

    // ------------------------------------------------------------------ showing (app.js 837-891)
    /// show(ref, why): through the rules (Director.show), then up
    pub(crate) fn show(&mut self, r: &VRef, why: &str) -> Task<Message> {
        if self.bible.is_none() || r.verse.is_none() {
            return Task::none();
        }
        match self.brain.show(r, why) {
            Some(x) => self.put_on_screen(x, why),
            None => Task::none(),
        }
    }
    /// putOnScreen(r, why): the verse with its English (online: asked for first, 4 s at most) to /api/show
    pub(crate) fn put_on_screen(&mut self, r: VRef, why: &str) -> Task<Message> {
        let force_english = r.lang.as_deref() == Some("en") && self.sb_not_false("englishForEnglish");
        self.current = Some(r.clone());
        for c in self.live.cards.iter_mut() {
            if let Some(v) = c.r.verse {
                if r.covers(c.r.book, c.r.chapter, v) {
                    c.shown = true;
                    // (its card came a moment before it was certain, from words still being said or from the second look: the card
                    //  said «Not on screen: …» while its verse was on the screen. 26 Dec 2026)
                    if why.starts_with("auto-") && c.auto == Some(false) && now_ms() - c.time < 90000.0 {
                        (c.auto, c.held) = (Some(true), None);
                    }
                }
            }
        }
        self.scr.show_seq += 1;
        let seq = self.scr.show_seq;
        let want = self.sb("showEnglish") || force_english;
        if want && self.is_online_english() {
            if let Some((vs, ver, fums)) = self.english_cached(&r) {
                return self.post_show(r, why, Some((vs, ver, fums)));
            }
            let (c, path, why) = (self.client.clone(), Self::en_path(&r), why.to_string());
            return crate::net::bg(move || {
                let res = with_timeout(4000, move || c.get(&path));
                Message::Screen(ScreenMsg::English(seq, r, why, res))
            });
        }
        let en = self.english_local(&r).map(|(v, n)| (v, n, Value::Null));
        self.post_show(r, why, en)
    }
    fn post_show(&mut self, r: VRef, why: &str, en: Option<(Value, String, Value)>) -> Task<Message> {
        let Some(b) = self.bible.clone() else { return Task::none() };
        let force_english = r.lang.as_deref() == Some("en") && self.sb_not_false("englishForEnglish");
        let (en_v, en_ver, fums) = match en {
            Some((v, n, f)) => (v, n, f),
            None => (Value::Null, String::new(), Value::Null),
        };
        let payload = json!({ "ref": r.to_json(), "label": r.label(), "labelEn": r.label_en(), "verses": verses_json(&range_text(&r, &b)),
            "en": en_v, "enVersion": en_ver, "fumsToken": if fums.is_null() { Value::Null } else { fums }, "forceEnglish": force_english, "why": why });
        let t = self.or_lost("/api/show", payload);
        self.mark_plan();
        let mut tasks = vec![t];
        if let Some(v) = r.verse {
            if let Some(n) = b.next(r.book, r.chapter, r.verse_end.unwrap_or(v)) {
                if n.book == r.book && n.chapter == r.chapter {
                    tasks.push(self.warm_english(&VRef::new(n.book, n.chapter, Some(n.verse), None), r.lang.as_deref() == Some("en")));
                }
            }
        }
        Task::batch(tasks)
    }
    /// warmEnglish (app.js 191-194): the online text asked for before it is needed
    pub(crate) fn warm_english(&mut self, r: &VRef, english: bool) -> Task<Message> {
        if r.verse.is_none() || !self.is_online_english() || !(self.sb("showEnglish") || (english && self.sb_not_false("englishForEnglish"))) {
            return Task::none();
        }
        let key = self.en_key(r);
        if self.scr.en_cache.contains_key(&key) {
            return Task::none();
        }
        let (c, path) = (self.client.clone(), Self::en_path(r));
        crate::net::bg(move || match with_timeout(4000, move || c.get(&path)) {
            Ok(j) => Message::Screen(ScreenMsg::Warmed(key, j)),
            Err(_) => Message::Noop,
        })
    }
    /// loadDisplayEnglish (app.js 150-158): the English on this PC that goes under a verse (an online translation's
    /// stand-in when it can't be reached: the KJV for the NKJV and its kin, else the BSB)
    pub(crate) fn load_display_english(&mut self) -> Task<Message> {
        let ev = self.ss("englishVersion");
        let v = if BUILT_IN_EN.contains(&ev.as_str()) {
            ev
        } else if self.ss("apiBibleAbbr").to_uppercase().contains("KJV") && ev == "apibible" {
            "kjv".into()
        } else {
            "bsb".into()
        };
        if self.bible_en.is_some() && self.bible_en_version == v {
            return Task::none();
        }
        let c = self.client.clone();
        crate::net::bg(move || {
            let fetch = |v: &str| c.get_bytes(&format!("/api/bible/en?v={v}")).ok().and_then(|b| aca_text::Bible::from_json(&String::from_utf8_lossy(&b)).ok());
            match fetch(&v) {
                Some(b) => Message::Screen(ScreenMsg::DisplayEnglish(v, Some(std::sync::Arc::new(b)))),
                None if v != "kjv" => Message::Screen(ScreenMsg::DisplayEnglish("kjv".into(), fetch("kjv").map(std::sync::Arc::new))),
                None => Message::Screen(ScreenMsg::DisplayEnglish(v, None)),
            }
        })
    }
    pub(crate) fn clear_screen(&mut self) -> Task<Message> {
        self.quiet("/api/clear", Value::Null)
    }
    /// Back: what was on the screen before (a verse, a message, or nothing)
    pub(crate) fn go_back(&mut self) -> Task<Message> {
        self.post("/api/back", Value::Null, |r| Message::Screen(ScreenMsg::BackDone(r)))
    }
    /// step(dir, by): the verse after or before the one up
    pub(crate) fn step(&mut self, dir: i64, by: &str) -> Task<Message> {
        if self.decks.on.is_some() {
            return self.step_deck(dir, by);
        }
        let (Some(cur), Some(b)) = (self.current.clone(), self.bible.clone()) else { return Task::none() };
        let Some(v) = cur.verse else { return Task::none() };
        let n = if dir > 0 { b.next(cur.book, cur.chapter, cur.verse_end.unwrap_or(v)) } else { b.prev(cur.book, cur.chapter, v) };
        match n {
            Some(n) => {
                let mut r = VRef::new(n.book, n.chapter, Some(n.verse), None);
                r.lang = cur.lang.clone();
                self.show(&r, by)
            }
            None => Task::none(),
        }
    }
    /// Enter: the newest card with a verse
    pub(crate) fn show_newest(&mut self, by: &str) -> Task<Message> {
        match self.live.cards.iter().find(|c| c.r.verse.is_some()).map(|c| c.r.clone()) {
            Some(r) => self.show(&r, by),
            None => Task::none(),
        }
    }
    /// playVideo(v, why) (app.js 597-601); why: 'auto-video' when its title was said and it started by itself
    pub(crate) fn play_video(&mut self, v: &Vid, why: Option<&str>) -> Task<Message> {
        self.scr.last_played.insert(v.id.clone(), now_ms());
        let mut body = json!({ "action": "play", "id": v.id, "title": v.title });
        if let Some(w) = why {
            body["why"] = json!(w);
        }
        let mut t = vec![self.or_lost("/api/video", body)];
        if !self.frame.display_open {
            let sh = self.shell.clone();
            t.push(crate::net::bg(move || {
                sh.open_display();
                Message::DisplayState(sh.display_open())
            }));
        }
        Task::batch(t)
    }

    // ------------------------------------------------------------------ the screen changed (onScreenState, app.js 1335-1415)
    pub(crate) fn on_screen_state(&mut self, s0: Value) -> Task<Message> {
        if !s0.is_object() {
            return Task::none();
        }
        let mut tasks = vec![];
        self.schedule_next();
        self.history_live();
        self.scr.screen = s0.clone();
        let sv = self.settings_value();
        self.preview.set(Which::Now, &s0, &sv);
        let acts = self.brain.screen(&s0, now_ms() / 1000.0);
        tasks.push(self.acts(acts));
        let ty = s(&s0, "type").to_string();
        let video = s0.get("video").filter(|v| ty == "video" && v.is_object()).cloned();
        let image = s0.get("image").filter(|v| ty == "image" && v.is_object()).cloned();
        let song = s0.get("song").filter(|v| ty == "lyrics" && v.is_object()).cloned();
        let ly_before = self.scr.ly_on.clone();
        self.scr.ly_on = song.as_ref().and_then(|x| {
            Some(LyOn { id: num(x.get("id"))?, slide: num(x.get("slide")).unwrap_or(0).max(0) as usize, total: num(x.get("total")).unwrap_or(0).max(0) as usize, title: s(x, "title").into() })
        });
        // (renderSongSlides: the slide on the screen brought into the Lyrics list's view)
        if self.scr.ly_on.is_some() && self.scr.ly_on != ly_before {
            tasks.push(self.ly_follow_screen());
        }
        self.scr.img_on = image.as_ref().map(|i| ImgOn {
            name: s(i, "name").into(),
            zoom: model::fnum(i.get("zoom")).unwrap_or(1.0),
            x: model::fnum(i.get("x")).unwrap_or(0.5),
            y: model::fnum(i.get("y")).unwrap_or(0.5),
        });
        let deck_was = std::mem::replace(&mut self.decks.on, image.as_ref().and_then(|i| i.get("deck")).and_then(crate::decks::DeckOn::from_json));
        if self.decks.on.is_some() && self.decks.on != deck_was {
            tasks.push(self.show_deck_cell());
        }
        let link_was = self.scr.link_on.as_ref().map(|l| s(l, "url").to_string());
        self.scr.link_on = s0.get("link").filter(|l| ty == "link" && l.is_object()).cloned();
        if self.scr.link_on.as_ref().map(|l| s(l, "url").to_string()) != link_was && self.scr.link_on.is_some() {
            tasks.push(self.load_links());
        }
        if let Some(on) = self.scr.img_on.clone() {
            if self.img.sel.as_deref() == Some(on.name.as_str()) && !self.img.dragging && !self.moved_here() {
                self.img.frame = (on.zoom, on.x, on.y);
                self.fit_frame();
            }
        }
        if video.is_none() {
            self.scr.vid_progress = false;
            self.clear_banner(Some("video"));
        }
        let was = self.scr.playing.clone();
        self.scr.playing = video.as_ref().map(|v| s(v, "id").to_string());
        if let Some(w) = &was {
            if Some(w) != self.scr.playing.as_ref() {
                self.scr.last_played.insert(w.clone(), now_ms());
            }
        }
        if let Some(v) = &video {
            self.scr.paused = truthy(s0.get("paused"));
            if was != self.scr.playing {
                self.scr.vid_progress = true;
                self.scr.vid_pos = 0.0;
                self.scr.vid_max = 0.0;
                self.scr.vid_time = "0:00".into();
                self.scr.vid_dur = "0:00".into();
                self.scr.vid_state = "Starting…".into();
            }
            if let Some(vol) = model::fnum(s0.get("volume")) {
                self.set_volume_ui(vol as f32, truthy(s0.get("muted")));
            }
            let _ = v;
        }
        if ty == "show" {
            if let Some(r) = s0.get("ref").and_then(VRef::from_json) {
                self.current = Some(r);
            }
            self.mark_plan();
        }
        Task::batch(tasks)
    }
    /// the pill over the preview: what is on the screen
    pub(crate) fn pill(&self) -> (String, bool) {
        let s0 = &self.scr.screen;
        match s(s0, "type") {
            "video" if s0.get("video").is_some() => (t(&format!("Video · {}", s0.get("video").map(|v| s(v, "title")).unwrap_or(""))), true),
            "image" if self.decks.on.is_some() => (self.decks.on.as_ref().map(|d| format!("{} · {}/{}", d.name, d.i + 1, d.n)).unwrap_or_default(), true),
            "image" if s0.get("image").is_some() => (t(&format!("Picture · {}", s0.get("image").map(|v| s(v, "name")).unwrap_or(""))), true),
            "lyrics" if self.scr.ly_on.is_some() => {
                let l = self.scr.ly_on.as_ref().map(|l| format!("{} · {}/{}", l.title, l.slide + 1, l.total)).unwrap_or_default();
                (l, true)
            }
            "show" => {
                let en = s(s0, "labelEn");
                (if en.is_empty() { s(s0, "label").to_string() } else { en.to_string() }, true)
            }
            "message" => {
                let title = s(s0, "title");
                let w = if title.is_empty() { s(s0, "text").chars().take(30).collect() } else { title.to_string() };
                (t(&format!("Message · {w}")), true)
            }
            "link" => (t(if s0.get("link").is_some_and(|l| s(l, "kind") == "pictures") { "The QR code for everyone’s photos" } else { "The viewer’s QR code" }), true),
            _ => (t("Nothing showing"), false),
        }
    }

    // ------------------------------------------------------------------ the video (app.js 783-835)
    pub(crate) fn on_video_status(&mut self, d: &Value) {
        if self.scr.playing.as_deref() != Some(s(d, "id")) || s(d, "id").is_empty() {
            return;
        }
        let st = s(d, "state");
        if st == "playing" || st == "paused" {
            self.preview.video_at(d);
            self.scr.vid_progress = true;
            let dur = model::fnum(d.get("duration")).unwrap_or(0.0).max(0.0).floor();
            self.scr.vid_max = dur as f32;
            if !self.scr.vid_dragging {
                let tm = model::fnum(d.get("time")).unwrap_or(0.0);
                self.scr.vid_pos = tm.floor() as f32;
                self.scr.vid_time = fmt_time(tm);
            }
            self.scr.vid_dur = fmt_time(dur);
            self.scr.vid_state = if st == "paused" { "⏸ Paused".into() } else { "▶ Playing".into() };
            if let Some(v) = model::fnum(d.get("volume")).filter(|_| !self.scr.vol_dragging) {
                self.set_volume_ui(v as f32, truthy(d.get("muted")));
            }
            self.clear_banner(Some("video"));
            if st == "playing" {
                self.scr.sign_in = None;
            }
        } else if st == "error" && truthy(d.get("signIn")) {
            // (YouTube wants a sign-in first: its own banner, with the button for it)
            let m = if s(d, "message").is_empty() { "YouTube asks this computer to sign in before it plays videos." } else { s(d, "message") };
            let button = Some(("Sign in to YouTube".to_string(), Box::new(Message::Screen(ScreenMsg::YtSignIn))));
            // (Google may refuse a sign-in in a program's window: the video in the browser instead; the banner stays)
            let second = Some(("Open it in the browser".to_string(), Box::new(Message::Videos(crate::VidMsg::Open(s(d, "id").to_string())))));
            self.scr.sign_in = Some(crate::Banner { parts: vec![(m.to_string(), false)], info: false, key: Some("sign-in".into()), button, second, link: None });
            self.clear_banner(Some("video"));
        } else if st == "error" {
            let m = if s(d, "message").is_empty() { "The video could not be played." } else { s(d, "message") };
            self.error(m.to_string(), "video", None);
        } else if st == "blocked" {
            self.info(s(d, "message").to_string(), "video", None);
        } else if st == "ended" {
            self.scr.vid_progress = false;
        }
    }
    fn set_volume_ui(&mut self, v: f32, muted: bool) {
        self.scr.volume = v;
        self.scr.muted = muted;
    }

    // ------------------------------------------------------------------ what comes next (updateNext, app.js 1285-1333)
    pub(crate) fn schedule_next(&mut self) {
        self.after(120, Timer::Next);
    }
    /// a verse's screen, as putOnScreen sends it, to look at only (verseState)
    pub(crate) fn verse_state(&self, r: &VRef) -> Option<Value> {
        let b = self.bible.as_ref()?;
        let force_english = r.lang.as_deref() == Some("en") && self.sb_not_false("englishForEnglish");
        let want = self.sb("showEnglish") || force_english;
        let en = if want && self.is_online_english() {
            self.english_cached(r).map(|(v, n, _)| (v, n)).or_else(|| self.english_local(r))
        } else {
            self.english_local(r)
        };
        let (en_v, en_ver) = en.unwrap_or((Value::Null, String::new()));
        Some(json!({ "type": "show", "ref": r.to_json(), "label": r.label(), "labelEn": r.label_en(), "verses": verses_json(&range_text(r, b)),
            "en": en_v, "enVersion": en_ver, "forceEnglish": force_english }))
    }
    pub(crate) fn update_next(&mut self) -> Task<Message> {
        let s0 = self.scr.screen.clone();
        let (mut state, mut card, mut what, mut key, mut act) = (None, None, String::new(), "Next (→)".to_string(), None);
        let mut deck: Option<(String, usize)> = None;
        if let Some((on, i)) = self.decks.on.clone().and_then(|on| on.beside(on.i, 1).map(|i| (on, i))) {
            deck = Some((on.path, i));
            what = t(&format!("Slide {} of {}", i + 1, on.n));
            act = Some(NextAct::Deck);
        }
        if let (Some(on), Some(ly)) = (self.scr.ly_on.clone(), self.ly.lyrics.clone()) {
            if let Some(song) = ly.get(on.id) {
                let slides = self.slides_for(song);
                let i = on.slide + 1;
                if let Some(sl) = slides.get(i) {
                    state = Some(json!({ "type": "lyrics", "song": { "id": song.id, "title": song.title, "slide": i, "total": slides.len(),
                        "tag": if sl.chorus { "القرار" } else { "" }, "look": model::slide_look(song, sl), "lines": sl.lines, "next": slides.get(i + 1).map(|x| x.lines.clone()).unwrap_or_default() } }));
                    what = t(&model::slide_name(Some(sl), i, slides.len()));
                    act = Some(NextAct::Slide);
                }
            }
        } else if s(&s0, "type") == "show" {
            if let (Some(cur), Some(b)) = (self.current.clone(), self.bible.clone()) {
                if let Some(n) = cur.verse.and_then(|v| b.next(cur.book, cur.chapter, cur.verse_end.unwrap_or(v))) {
                    let mut r = VRef::new(n.book, n.chapter, Some(n.verse), None);
                    r.lang = cur.lang.clone();
                    if let Some(st) = self.verse_state(&r) {
                        what = both(&r.label(), &r.label_en());
                        state = Some(st);
                        act = Some(NextAct::Verse);
                    }
                }
            }
        }
        let pi = usize::try_from(self.plan.pos + 1).ok().and_then(|i| self.plan.items.get(i)).cloned();
        let pi_name = |p: &model::PlanItem| match p {
            model::PlanItem::Video { title, .. } | model::PlanItem::Song { title, .. } => title.clone(),
            model::PlanItem::Verse { label, label_en, .. } => both(label, label_en),
            model::PlanItem::Deck { name, i, .. } => format!("{name} · {}", i + 1),
        };
        let mut plan_text = pi.as_ref().map(|p| t(&format!("Next in the plan (N): {}", pi_name(p)))).unwrap_or_default();
        if state.is_none() && deck.is_none() {
            if let Some(p) = &pi {
                key = "Next in the plan (N)".into();
                plan_text = String::new();
                what = pi_name(p);
                match p {
                    model::PlanItem::Video { id, title } => card = Some((id.clone(), title.clone())),
                    model::PlanItem::Deck { path, i, .. } => deck = Some((path.clone(), *i)),
                    model::PlanItem::Verse { r, .. } if r.verse.is_some() => state = self.verse_state(r),
                    _ => card = Some((String::new(), what.clone())),
                }
                act = Some(NextAct::Plan);
            }
        }
        self.scr.next_state = state.clone();
        if state.is_none() && card.is_none() && deck.is_none() {
            self.scr.next = None;
            return Task::none();
        }
        let sv = self.settings_value();
        self.preview.set(Which::Next, &state.unwrap_or(json!({ "type": "clear" })), &sv);
        let thumb = card.as_ref().map(|c| c.0.clone()).filter(|id| !id.is_empty());
        self.scr.next = Some(NextUi { key, what, plan_text, card, deck: deck.clone(), act });
        match (thumb, deck) {
            (Some(id), _) => self.want_thumb(&id),
            (_, Some((path, i))) => self.want_slide(&path, i, 380.0, false),
            _ => Task::none(),
        }
    }

    // ------------------------------------------------------------------ the links (app.js 1726-1765)
    pub(crate) fn load_links(&self) -> Task<Message> {
        self.get("/api/links", |r| match r {
            Ok(v) => Message::Screen(ScreenMsg::Links(v.get("links").and_then(Value::as_array).cloned().unwrap_or_default())),
            Err(_) => Message::Noop,
        })
    }
    pub(crate) fn show_link(&self, kind: &str) -> Task<Message> {
        self.post("/api/links/show", json!({ "kind": kind }), |r| match r {
            Ok(_) => Message::Noop,
            Err(e) => Message::Frame(crate::FrameMsg::Fail(String::new(), e, "link".into())),
        })
    }
    pub(crate) fn qr_for(&mut self, url: &str) {
        if !url.is_empty() && !self.scr.qr.contains_key(url) {
            if let Some(d) = qr_picture(url) {
                self.scr.qr.insert(url.to_string(), d);
            }
        }
    }
    /// the display link the builder makes (lb)
    pub(crate) fn link_url(&self) -> String {
        let mut q = Vec::new();
        if !self.scr.lb_layout.is_empty() {
            q.push(format!("layout={}", self.scr.lb_layout));
        }
        if !self.scr.lb_bg.is_empty() {
            q.push(format!("bg={}", self.scr.lb_bg));
        }
        if self.scr.lb_en {
            q.push("en=1".into());
        }
        q.push("obs=1".into());
        format!("{}/display?{}", self.client.base(), q.join("&"))
    }

    pub(crate) fn screen_update(&mut self, m: ScreenMsg) -> Task<Message> {
        use ScreenMsg as S;
        let send = |c: &Console, b: Value| c.or_lost("/api/video", b);
        match m {
            S::Clear => self.clear_screen(),
            S::Back => self.go_back(),
            S::BackDone(r) => {
                match r {
                    Ok(v) if !truthy(v.get("ok")) => self.info("Nothing to go back to.", "back", Some(3000)),
                    Err(_) => self.lost(),
                    _ => {}
                }
                Task::none()
            }
            S::Prev => self.step(-1, "arrows"),
            S::Next => self.step(1, "arrows"),
            S::VidBack => send(self, json!({ "action": "skip", "by": -10 })),
            S::VidFwd => send(self, json!({ "action": "skip", "by": 10 })),
            S::VidPause => {
                let paused = self.scr.paused;
                self.scr.paused = !paused;
                send(self, json!({ "action": if paused { "resume" } else { "pause" } }))
            }
            S::VidRestart => send(self, json!({ "action": "restart" })),
            S::VidStop => send(self, json!({ "action": "stop" })),
            S::VidMute => {
                self.scr.muted = !self.scr.muted;
                send(self, json!({ "action": "mute", "muted": self.scr.muted }))
            }
            S::VidVol(v) => {
                self.scr.vol_dragging = true;
                self.set_volume_ui(v, false);
                self.after(120, Timer::VolSend);
                Task::none()
            }
            S::VidVolDone => {
                self.cancel(Timer::VolSend);
                self.after(1200, Timer::VolDrag);
                send(self, json!({ "action": "volume", "volume": self.scr.volume }))
            }
            S::VidPos(v) => {
                self.scr.vid_dragging = true;
                self.scr.vid_pos = v;
                self.scr.vid_time = fmt_time(v as f64);
                Task::none()
            }
            S::VidPosDone => {
                self.after(1200, Timer::VidDrag);
                send(self, json!({ "action": "seek", "t": self.scr.vid_pos }))
            }
            S::YtSignIn => {
                self.shell.youtube_sign_in();
                self.scr.sign_in = None;
                Task::none()
            }
            S::YtNotNow => {
                self.scr.sign_in = None;
                Task::none()
            }
            S::LyPrev => self.step_slide(-1, "arrows"),
            S::LyNext => self.step_slide(1, "arrows"),
            S::LyAll => {
                let Some(on) = self.scr.ly_on.clone() else { return Task::none() };
                let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.get(on.id)).cloned() else { return Task::none() };
                let t = self.select_view(View::Lyrics);
                self.choose_song(&song, None);
                Task::batch([t, self.scroll_to_slide(on.slide)])
            }
            S::ImgOut => self.zoom_shown(0.8),
            S::ImgIn => self.zoom_shown(1.25),
            S::ImgAll => self.change_shown(Some(1.0), Some(0.5), Some(0.5)),
            S::NextGo => match self.scr.next.as_ref().and_then(|n| n.act) {
                Some(NextAct::Slide) => self.step_slide(1, "arrows"),
                Some(NextAct::Deck) => self.step_deck(1, "arrows"),
                Some(NextAct::Verse) => self.step(1, "arrows"),
                Some(NextAct::Plan) => self.plan_update(crate::PlanMsg::Next),
                None => Task::none(),
            },
            S::MsgTitle(v) => {
                self.scr.msg_title = v;
                Task::none()
            }
            S::MsgText(a) => {
                self.scr.msg_text.perform(a);
                Task::none()
            }
            S::MsgShow => {
                let text = self.scr.msg_text.text();
                let text = text.strip_suffix('\n').unwrap_or(&text).to_string();
                self.post("/api/message", json!({ "title": self.scr.msg_title, "text": text }), |r| match r {
                    Ok(_) => Message::Noop,
                    Err(e) => Message::Frame(crate::FrameMsg::Fail(String::new(), e, "msg".into())),
                })
            }
            S::Sect(i) => {
                if let Some(x) = self.scr.sects.get_mut(i) {
                    *x = !*x;
                }
                if i == 2 && self.scr.sects[2] { self.load_links() } else { Task::none() }
            }
            S::LbLayout(v) => {
                self.scr.lb_layout = v;
                Task::none()
            }
            S::LbBg(v) => {
                self.scr.lb_bg = v;
                Task::none()
            }
            S::LbEn(v) => {
                self.scr.lb_en = v;
                Task::none()
            }
            S::Cast => {
                let sh = self.shell.clone();
                crate::net::bg(move || {
                    sh.open_in_browser("/cast");
                    Message::Noop
                })
            }
            S::VlShow => self.show_link("viewer"),
            S::Links(list) => {
                for l in &list {
                    let u = s(l, "url").to_string();
                    self.qr_for(&u);
                }
                self.scr.links = list;
                Task::none()
            }
            S::English(seq, r, why, res) => {
                if seq != self.scr.show_seq {
                    return Task::none(); // something else was shown while the English text was loading
                }
                let key = self.en_key(&r);
                let got = res.as_ref().ok().filter(|j| j.get("verses").and_then(Value::as_array).is_some_and(|a| !a.is_empty())).cloned();
                let en = match got {
                    Some(j) => {
                        self.clear_banner(Some("english"));
                        self.keep_english(key, j.clone());
                        Some((j.get("verses").cloned().unwrap_or(Value::Null), s(&j, "version").to_string(), j.get("fumsToken").cloned().unwrap_or(Value::Null)))
                    }
                    None => {
                        let e = res.err().unwrap_or_default();
                        let name = self.online_name();
                        let ver = self.bible_en_version.to_uppercase();
                        let said = either(
                            format!("Couldn't get the {name} text ({e}), so the {ver} is shown instead. Check Settings → English on screen."),
                            format!("تعذّر جلب نص {name} ({e})، فيُعرض {ver} بدلًا منه. راجع الإعدادات ← الإنجليزية على الشاشة."),
                        );
                        self.info(said, "english", Some(12000));
                        self.english_local(&r).map(|(v, n)| (v, n, Value::Null))
                    }
                };
                self.post_show(r, &why, en)
            }
            S::Warmed(key, j) => {
                if j.get("verses").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                    self.keep_english(key, j);
                }
                Task::none()
            }
            S::DisplayEnglish(v, b) => {
                if let Some(b) = b {
                    self.bible_en = Some(b);
                    self.bible_en_version = v;
                }
                Task::none()
            }
        }
    }

    // ================================================================== the view
    pub(crate) fn screen_view(&self) -> El<'_> {
        // (the whole column scrolls, its title staying at the top: 13 Dec 2026)
        let top = || container(head(vec![h2("On screen").into(), sp(), self.pill_view()])).style(|_| container::background(th::PANEL));
        let all = responsive(move |size| scroll(sticky(top(), at_foot(size.height - th::PANEL_HEAD_H, self.screen_parts(), keys_legend()))).id(iced::widget::Id::new("screen")).height(Length::Fill).into());
        panel_of(all.into())
    }
    /// .live-pill: what is on the screen
    fn pill_view(&self) -> El<'_> {
        let (text, on) = self.pill();
        let is_video = self.scr.playing.is_some();
        // (.live-pill: a small red dot and the words, cut with "…" at 64 % of the column)
        let ink = if on { th::SOFT } else { th::MUTED };
        let mut pill = row![].spacing(6).align_y(Alignment::Center);
        if on || is_video {
            pill = pill.push(dot(if is_video { th::CORAL } else { th::RED }, 6.0, 6.0, 3.0));
        }
        pill = pill.push(container(clamp(text, 1, move |x| words(x, th::SMALL, 400, ink))).max_width(if self.hold { 190.0 } else { 236.0 }));
        if self.hold {
            let held = words(t("Hold"), th::TINY, 700, th::RED_TEXT);
            pill = pill.push(container(held).padding([0, 5]).style(|_| th::boxed(th::RED_SOFT, Color::TRANSPARENT, 3.0)));
        }
        pill.into()
    }

    /// everything in the column over the keys
    fn screen_parts(&self) -> El<'_> {
        let is_video = self.scr.playing.is_some();
        // .screen-block, .preview-pad
        let block = |e: El<'static>| -> El<'_> { container(e).padding(Padding { top: 12.0, right: 14.0, bottom: 0.0, left: 14.0 }).width(Length::Fill).into() };
        let sm = |m: ScreenMsg| Some(Message::Screen(m));
        let wide = |bits: &[Bit], kind: Btn, h: f32, m: ScreenMsg, said: &str| -> El<'static> { tip(big(kind).h(h).px(6.0).wide().of(bits, Some(Message::Screen(m))), said) };
        // (as wide as the column: 10 px less while its scroll bar is there)
        let now = responsive(move |size| framed(self.preview.view(Which::Now, size.width - 2.0).map(|_| Message::Noop), size.width)).height(Length::Shrink);
        let mut c = column![container(now).padding(Padding { top: 14.0, right: 14.0, bottom: 0.0, left: 14.0 })];
        // (.vp-time: tabular figures, 34 px at least)
        let time = |x: String, w: f32| -> El<'static> { muted(x).align(aca_ui::Align::Center).width(w).into() };
        if self.scr.vid_progress && is_video {
            let max = self.scr.vid_max.max(0.0);
            let bar = range(0.0, max.max(0.001), 1.0, self.scr.vid_pos.min(max), |v| Message::Screen(ScreenMsg::VidPos(v)), Message::Screen(ScreenMsg::VidPosDone), th::GOLD, th::Tone::FULL);
            c = c.push(block(
                column![
                    row![time(self.scr.vid_time.clone(), 34.0), tip(bar, "Drag to go to another part of the video"), time(self.scr.vid_dur.clone(), 34.0)].spacing(8).align_y(Alignment::Center),
                    container(vid_state(&self.scr.vid_state)).center_x(Length::Fill),
                ]
                .spacing(4)
                .into(),
            ));
        }
        if is_video {
            let grid = grid_n(
                vec![
                    wide(&[Bit::T("−10 s")], Btn::Normal, 36.0, ScreenMsg::VidBack, "Back 10 seconds"),
                    wide(&[Bit::T(if self.scr.paused { "Resume" } else { "Pause" })], Btn::Strong, 36.0, ScreenMsg::VidPause, ""),
                    wide(&[Bit::T("+10 s")], Btn::Normal, 36.0, ScreenMsg::VidFwd, "Forward 10 seconds"),
                    wide(&[Bit::Ic("restart"), Bit::T("Restart")], Btn::Normal, 36.0, ScreenMsg::VidRestart, ""),
                ],
                4,
                6.0,
            );
            let muted_ = self.scr.muted;
            let vol = range(0.0, 100.0, 1.0, self.scr.volume, |v| Message::Screen(ScreenMsg::VidVol(v)), Message::Screen(ScreenMsg::VidVolDone), th::GOLD, th::Tone::FULL);
            let line = row![
                tip(ibtn("volume", if muted_ { "Unmute" } else { "Mute" }, if muted_ { Btn::Danger } else { Btn::Normal }, true, sm(ScreenMsg::VidMute)), "Mute / unmute the video"),
                tip(vol, "Video volume"),
                time(if muted_ { t("muted") } else { format!("{}%", self.scr.volume.round()) }, if muted_ { 42.0 } else { 36.0 }),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            c = c.push(block(column![grid, line, big(Btn::Danger).wide().of(&[Bit::T("Stop video")], sm(ScreenMsg::VidStop))].spacing(8).into()));
        }
        if let Some(on) = &self.scr.ly_on {
            let wh = format!(
                "Slide {} of {}. ← → move between slides{}",
                on.slide + 1,
                on.total,
                if self.sb("songFollow") { "; the slide being sung is followed when it is heard." } else { "." }
            );
            c = c.push(block(
                column![
                    grid_n(vec![wide(&[Bit::T("Previous slide")], Btn::Normal, 40.0, ScreenMsg::LyPrev, "The slide before (←)"), wide(&[Bit::T("Next slide")], Btn::Strong, 40.0, ScreenMsg::LyNext, "The next slide (→)")], 2, 6.0),
                    tip(big(Btn::Normal).wide().of(&[Bit::T("See all the slides")], sm(ScreenMsg::LyAll)), "All the slides of this song"),
                    snug(note(&wh)),
                ]
                .spacing(8)
                .into(),
            ));
        }
        if let Some(on) = &self.decks.on {
            c = c.push(block(
                column![
                    grid_n(vec![wide(&[Bit::T("Previous slide")], Btn::Normal, 40.0, ScreenMsg::Prev, "The slide before (←)"), wide(&[Bit::T("Next slide")], Btn::Strong, 40.0, ScreenMsg::Next, "The next slide (→)")], 2, 6.0),
                    tip(big(Btn::Normal).wide().of(&[Bit::T("See all the slides")], Some(Message::Decks(crate::DeckMsg::All))), "All the slides of this presentation"),
                    snug(note(&format!("Slide {} of {}. ← → move between slides, and so does a clicker.", on.i + 1, on.n))),
                ]
                .spacing(8)
                .into(),
            ));
        } else if self.scr.img_on.is_some() {
            c = c.push(block(
                column![
                    grid_n(
                        vec![
                            wide(&[Bit::T("Zoom −")], Btn::Normal, 36.0, ScreenMsg::ImgOut, "Zoom out (−)"),
                            wide(&[Bit::T("Zoom +")], Btn::Normal, 36.0, ScreenMsg::ImgIn, "Zoom in (+)"),
                            wide(&[Bit::T("Whole")], Btn::Normal, 36.0, ScreenMsg::ImgAll, "The whole picture (0)")
                        ],
                        3,
                        6.0
                    ),
                    snug(note("The arrow keys move the zoomed part while the picture is up.")),
                ]
                .spacing(8)
                .into(),
            ));
        }
        c = c.push(container(block(grid_n(
            vec![
                wide(&[Bit::Ic("left"), Bit::T("Prev")], Btn::Normal, 36.0, ScreenMsg::Prev, "Previous verse (←)"),
                wide(&[Bit::T("Next"), Bit::Ic("right")], Btn::Normal, 36.0, ScreenMsg::Next, "Next verse (→)"),
                wide(&[Bit::Ic("back"), Bit::T("Back")], Btn::Normal, 36.0, ScreenMsg::Back, "Back to what was on screen before (Backspace)"),
                wide(&[Bit::Ic("x"), Bit::T("Clear")], Btn::Danger, 36.0, ScreenMsg::Clear, "Clear the screen (Esc)"),
            ],
            4,
            6.0,
        ))).padding(Padding { bottom: 14.0, ..Padding::ZERO }));
        if let Some(n) = &self.scr.next {
            let head = row![
                words(t(&n.key), th::TINY, 600, th::MUTED),
                clamp(n.what.clone(), 1, |x| words(x, 13.5, 600, th::TEXT).dir(Dir::Auto).width(Length::Fill)),
                tbtn("Show it", Btn::Normal, true, sm(ScreenMsg::NextGo)),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            let pic = responsive(move |size| {
                let (w, h) = (size.width - 2.0, (size.width - 2.0) * 9.0 / 16.0);
                if let Some((path, i)) = &n.deck {
                    return framed(self.deck_pic(path, *i, w), size.width);
                }
                framed(match &n.card {
                // (.next-card: a video in the plan: its picture dimmed, its title at the foot)
                Some((id, title)) => {
                    let pic: El = match self.vid.thumbs.get(id) {
                        Some(x) => iced::widget::image(x.clone()).width(w).height(h).content_fit(iced::ContentFit::Cover).opacity(0.55_f32).into(),
                        None => Space::new().into(),
                    };
                    let name = clamp(title.clone(), 2, |x| words(x, 14.0, 600, th::TEXT).font(plex_ar(600)).dir(Dir::Auto).line_height(1.4).width(Length::Fill));
                    let foot = container(name).width(w).height(h).padding(10).align_y(Alignment::End);
                    container(iced::widget::stack![container(pic).width(w).height(h), foot]).style(|_| container::background(th::FIELD)).into()
                }
                None => self.preview.view(Which::Next, w).map(|_| Message::Noop),
                }, size.width)
            })
            .height(Length::Shrink);
            let mut nb = column![head, pic].spacing(6);
            if !n.plan_text.is_empty() {
                nb = nb.push(snug(muted(n.plan_text.clone()).dir(Dir::Auto).width(Length::Fill)));
            }
            c = c.push(container(nb).padding(Padding { top: 12.0, right: 14.0, bottom: 0.0, left: 14.0 }));
        }
        c.push(self.sections()).into()
    }

    fn sections(&self) -> El<'_> {
        let sm = |m: ScreenMsg| Some(Message::Screen(m));
        let show = tbtn("Show on screen", Btn::Primary, true, sm(ScreenMsg::MsgShow));
        let msg = || -> El<'_> {
            column![
                field("Title (optional): إعلانات · Announcements", &self.scr.msg_title, |v| Message::Screen(ScreenMsg::MsgTitle(v))).on_submit(Message::Noop),
                area(&self.scr.msg_text, "The message: a sermon title, prayer points, an announcement…", |a| Message::Screen(ScreenMsg::MsgText(a))),
                container(show).padding(Padding { top: 8.0, ..Padding::ZERO }),
            ]
            .spacing(6)
            .into()
        };
        let links = || -> El<'_> {
            let one = |opts: &[(&str, &str)], cur: &str, f: fn(String) -> Message, w: f32| -> El<'_> {
                let opts: Vec<PickOpt> = opts.iter().map(|(v, l)| PickOpt(v.to_string(), t(l))).collect();
                let now = opts.iter().find(|o| o.0 == cur).cloned();
                select(opts, now, move |o: PickOpt| f(o.0), w, th::SMALL)
            };
            let builder = row![
                one(&LAYOUTS, &self.scr.lb_layout, |v| Message::Screen(ScreenMsg::LbLayout(v)), if is_rtl() { 142.0 } else { 155.0 }),
                one(&BACKS, &self.scr.lb_bg, |v| Message::Screen(ScreenMsg::LbBg(v)), if is_rtl() { 138.0 } else { 183.0 }),
                check_inline(self.scr.lb_en, "English", |v| Message::Screen(ScreenMsg::LbEn(v))),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .wrap()
            .vertical_spacing(6);
            // (a sentence with a link in it: its words one by one, so it breaks as a sentence does)
            let grey = |x: &str| -> Vec<El<'_>> { each_word(x, th::SMALL, 400, th::MUTED) };
            let mut said = grey("The look comes from ");
            said.push(link("Settings", th::SMALL, Message::Frame(crate::FrameMsg::Settings(String::new()))));
            said.extend(grey(". A link made here changes it for one screen only, like a lower third in OBS."));
            let url = self.link_url();
            let url = iced::widget::text_input("", &url).on_input(|_| Message::Noop).style(th::text_field).size(th::SMALL).line_height(iced::widget::text::LineHeight::Relative(th::LINE_HEIGHT)).padding([7, 10]).font(aca_ui::fonts::font(aca_ui::fonts::PLEX, 400));
            let cast = column![
                rule_in(th::LINE),
                container(
                    row![
                        icon("cast", 22.0, th::GOLD),
                        column![snug(words(t("Cast to a TV or another device"), 13.0, 600, th::TEXT).width(Length::Fill)), snug(note("A Chromecast, a smart TV, or a TV that takes a screen without a cable."))].spacing(2).width(Length::Fill),
                        tbtn("Cast…", Btn::Normal, true, sm(ScreenMsg::Cast)),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                )
                .padding(Padding { top: 10.0, ..Padding::ZERO })
            ];
            let apart = |e: El<'static>| container(e).padding([6, 0]);
            let mut c = column![container(flow(said, is_rtl(), [0.0, 0.0])).padding([6, 0]), builder, url].spacing(6);
            if !self.frame.lan_note.is_empty() {
                c = c.push(apart(snug(note(&self.frame.lan_note))));
            }
            c.push(container(cast).padding(Padding { top: 6.0, ..Padding::ZERO })).into()
        };
        let viewer = || -> El<'_> {
            let v = self.scr.links.iter().find(|l| s(l, "kind") == "viewer");
            let where_ = match v {
                None => "",
                Some(l) if s(l, "url").is_empty() => "This PC is not on a network",
                Some(_) if self.scr.link_on.as_ref().is_some_and(|l| s(l, "kind") == "viewer") => "On screen",
                Some(l) if truthy(l.get("web")) => "Works on any network",
                Some(_) => "Works on the church Wi-Fi",
            };
            let mut said = column![words(t("Anyone in church can follow on a phone"), 13.0, 600, th::TEXT)].spacing(5);
            if !where_.is_empty() {
                said = said.push(muted(t(where_)));
            }
            said = said.push(ibtn("monitor", "Show its QR code on the screen", Btn::Normal, true, sm(ScreenMsg::VlShow)));
            let mut r = row![].spacing(12).align_y(Alignment::Center);
            if let Some(d) = v.and_then(|l| self.scr.qr.get(s(l, "url"))) {
                r = r.push(qr(d, 78.0));
            }
            container(r.push(said)).padding(Padding { top: 2.0, ..Padding::ZERO }).into()
        };
        column![
            sect(self.scr.sects[0], 0, "message", "Put a message on screen", msg),
            sect(self.scr.sects[1], 1, "link", "Display links: OBS, another PC", links),
            sect(self.scr.sects[2], 2, "phone", "Viewer: follow along on a phone", viewer)
        ]
        .into()
    }
}

/// .vp-state: "▶ Playing", "⏸ Paused" (their signs drawn: the fonts have them as colour pictures)
fn vid_state<'a>(said: &str) -> El<'a> {
    let said = t(said);
    let sign = said.chars().next().and_then(|c| match c {
        '▶' => Some("play-sign"),
        '⏸' => Some("paused"),
        _ => None,
    });
    match sign {
        Some(ic) => {
            let rest = said.chars().skip(1).collect::<String>().trim_start_matches(['\u{fe0e}', '\u{fe0f}', ' ']).to_string();
            row![icon(ic, 9.0, th::MUTED), muted(rest)].spacing(5).align_y(Alignment::Center).into()
        }
        None => muted(said).into(),
    }
}
/// .preview-wrap: a picture of the display in its line
fn framed(e: El<'_>, w: f32) -> El<'_> {
    // (16:9 with its line, as the page's; whole pixels, or the line under it is smeared over two)
    let h = (w * 9.0 / 16.0).round();
    container(container(e).height(h - 2.0).clip(true)).padding(1).style(|_| th::boxed(Color::BLACK, th::LINE_2, th::R)).into()
}

const LAYOUTS: [(&str, &str); 3] = [("", "Layout: from Settings"), ("full", "Full screen"), ("lower", "Lower third")];
const BACKS: [(&str, &str); 6] = [("", "Background: from Settings"), ("dark", "Dark"), ("black", "Black"), ("light", "Light"), ("transparent", "Transparent"), ("green", "Green screen")];

/// a choice in a list: its value, its words
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PickOpt(pub String, pub String);
impl std::fmt::Display for PickOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// .sect: a folding part (its body is made only when it is open)
fn sect<'a>(open: bool, i: usize, ic: &'static str, label: &'static str, body: impl FnOnce() -> El<'a>) -> El<'a> {
    let head = button(
        row![icon(ic, 15.0, th::SOFT), words(t(label), 13.0, 400, th::SOFT).width(Length::Fill), icon(if open { "up" } else { "down" }, 13.0, th::SOFT)]
            .spacing(10)
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(42)
    .padding([0, 14])
    .style(|_, st| th::plain_button(if matches!(st, button::Status::Hovered | button::Status::Pressed) { Color::from_rgb8(0x17, 0x18, 0x1c) } else { Color::TRANSPARENT }, Color::TRANSPARENT, 0.0, th::SOFT))
    .on_press(Message::Screen(ScreenMsg::Sect(i)));
    let mut c = column![rule(), head];
    if open {
        c = c.push(container(body()).padding(Padding { top: 4.0, right: 14.0, bottom: 14.0, left: 14.0 }));
    }
    c.into()
}

/// .keys: the keys, at the foot of the column
fn keys_legend<'a>() -> El<'a> {
    let k = |keys: &[&'static str], what: &'static str| -> El<'a> {
        let mut parts: Vec<El<'a>> = keys.iter().map(|x| kbd(x)).collect();
        parts.push(container(words(t(what), 11.5, 400, th::MUTED)).padding(if is_rtl() { Padding { right: 3.0, ..Padding::ZERO } } else { Padding { left: 3.0, ..Padding::ZERO } }).into());
        if is_rtl() {
            parts.reverse();
        }
        row(parts).spacing(3).align_y(Alignment::Center).into()
    };
    let items = [
        k(&["Enter"], "show newest"),
        k(&["←", "→"], "verse"),
        k(&["⌫"], "back"),
        k(&["Esc"], "clear"),
        k(&["H"], "hold"),
        k(&["L"], "listen"),
        k(&["N"], "next in plan"),
        k(&["B"], "Bible"),
        k(&["/"], "search"),
    ];
    column![rule(), container(iced::widget::Row::with_children(items).spacing(14).wrap().vertical_spacing(6)).padding([12, 14])].into()
}

/// a call that gives up after ms (withTimeout): "took too long"
pub(crate) fn with_timeout<T: Send + 'static>(ms: u64, f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("aca-console-timed".into()).spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_millis(ms)).unwrap_or_else(|_| Err("took too long".into()))
}

