//! The console: the operator's main window (public/index.html + public/app.js of the old app), native with iced 0.14.
//! It talks to the app's own server on 127.0.0.1 through aca-client exactly as the page did (every `fetch(` is a client
//! call off the interface thread, the event stream is read the same way). The automatic part (what is heard: the
//! Detector, the Director, SongLines, SongClock) is behind `Brain` (stage 2); what the page asked of Electron is behind
//! `Shell`; the picture of the display is the `Preview` slot. Arabic text only through aca_ui's Para.
pub mod model;
pub mod seams;
pub mod ui;

mod bible;
mod cards;
pub mod cover;
mod decks;
mod frame;
mod gsearch;
mod history;
mod images;
mod live;
mod lyrics;
mod net;
mod phone;
mod screen;
mod sounds;
mod tiles;
mod videos;
mod widgets;

pub use bible::{BibleMsg, PlanMsg};
pub use cards::{CardMsg, OtherKind};
pub use decks::DeckMsg;
pub use frame::{FrameMsg, Menu};
pub use gsearch::{GsAct, GsMsg};
pub use history::{DayOpt, HistMsg};
pub use images::ImgMsg;
/// the picture's framing rules (imgRegion, fitFraming) and Crop's name, for tests
pub mod images_math {
    pub use crate::images::{crop_name, fit_framing, img_region};
}
pub use live::LiveMsg;
pub use lyrics::LyMsg;
pub use phone::PhoneMsg;
pub use model::{Card, Lyrics, PlanItem, Slide, Song, VRef, Vid};
pub use screen::ScreenMsg;
pub use seams::{Act, Brain, DisplayInfo, Framing, Heard, NoBrain, NoShell, PlainPreview, Preview, Shell, SoundAsk, Which};
pub use sounds::{End as SoundEnd, SndMsg, video_id};
pub use videos::{Scope as VidScope, VidMsg};

use aca_client::{Client, Event};
use aca_quotes::FuzzyQuoteIndex;
use aca_text::Bible;
use iced::keyboard::{self, Key, Modifiers};
use iced::{Subscription, Task};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The least room the console is laid out in (CSS px): its three columns side by side, its longest menu whole
pub const ROOM: (f32, f32) = (1180.0, 600.0);
/// How large the console is drawn in a window `w` x `h` (CSS px at the screen's own scale): 1, and less in a window
/// smaller than `ROOM`, whose console is then the one of a larger window, a little smaller. 1080p at 175 % is 1097 x 565,
/// 1366x768 at 125 % is 1093 x 555, 1080p at 200 % is 960 x 500: all are drawn between 0.81 and 0.93. (The old page put its
/// columns under one another there: what is said, what was found and what is on the screen were never in sight together.)
/// The program's `scale_factor` for the console's window.
pub fn zoom(w: f32, h: f32) -> f32 {
    if w > 0.0 && h > 0.0 { (w / ROOM.0).min(h / ROOM.1).clamp(0.6, 1.0) } else { 1.0 }
}

/// The files the PowerPoint tab opens (aca-decks KINDS)
const PRESENTATIONS: [&str; 11] = ["pptx", "pptm", "ppsx", "ppsm", "potx", "potm", "ppt", "pps", "pot", "odp", "key"];

/// The rail's views (VIEWS)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum View {
    Live,
    Bible,
    Lyrics,
    Hymns,
    Images,
    Decks,
    Sounds,
    Plan,
    History,
}
impl View {
    pub const ALL: [View; 9] = [View::Live, View::Bible, View::Lyrics, View::Hymns, View::Images, View::Decks, View::Sounds, View::Plan, View::History];
    /// selectView's names ('detected' and 'videos' too)
    pub fn from_name(n: &str) -> Option<View> {
        Some(match n {
            "live" | "detected" => View::Live,
            "bible" => View::Bible,
            "lyrics" => View::Lyrics,
            "hymns" | "videos" => View::Hymns,
            "images" => View::Images,
            "decks" | "powerpoint" => View::Decks,
            "sounds" => View::Sounds,
            "plan" => View::Plan,
            "history" => View::History,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Noop,
    /// the server's event stream (EventSource on /api/events)
    Event(Event),
    /// the console's timers (setTimeout)
    Tick(Instant),
    /// the automatic part's clock (setInterval of the Director and the song clock)
    BrainTick(Instant),
    /// a key, and whether a widget (a text box) took it already
    Key(Key, Modifiers, bool),
    Modifiers(Modifiers),
    /// a file dropped on the window
    Dropped(PathBuf),
    Frame(FrameMsg),
    Screen(ScreenMsg),
    Live(LiveMsg),
    Bible(BibleMsg),
    Plan(PlanMsg),
    Lyrics(LyMsg),
    Videos(VidMsg),
    Images(ImgMsg),
    Decks(DeckMsg),
    Sounds(SndMsg),
    History(HistMsg),
    Search(GsMsg),
    /// the hymn, song and video cards
    Cards(CardMsg),
    /// the dialog that makes a phone the microphone
    Phone(PhoneMsg),
    /// from the program: the display window opened or closed (desktop.onDisplayState)
    DisplayState(bool),
    /// from the program: a screen was plugged in, taken out or changed (desktop.onScreens)
    ScreensChanged,
    /// from the program: the console window is being closed; ask "Quit?" (desktop.onAskQuit), listening or not
    AskQuit(bool),
}

/// setTimeout's kinds: one of each pending at a time (a new one takes the old one's place, as clearTimeout + setTimeout)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Timer {
    Banner,
    Redraw,
    Next,
    HistLive,
    GsRun,
    GsYt,
    LySearch,
    LyRetry,
    VidDrag,
    VolDrag,
    VolSend,
    Seek,
    DmRender,
    ImgFresh,
    ImgLive,
    SndSend,
    SndVolume,
    SndFresh,
    Decks,
    PhoneHere,
    PeekGone(u64),
}

#[derive(Debug, Clone)]
pub(crate) struct Banner {
    /// the words, each part bold or not (translated when drawn)
    pub parts: Vec<(String, bool)>,
    pub info: bool,
    pub key: Option<String>,
    /// a button in it: its words and what it does
    pub button: Option<(String, Box<Message>)>,
    /// a second one after it
    pub second: Option<(String, Box<Message>)>,
    /// a link to a part of Settings: its words and the part
    pub link: Option<(String, String)>,
}

/// A card's copy at the bottom right while another view is open (peekCard)
#[derive(Debug, Clone)]
pub(crate) struct Peek {
    pub id: u64,
    pub card: u64,
    pub title: String,
    pub went_up: Option<bool>,
    pub hovered: bool,
}

pub struct Console {
    pub(crate) client: Client,
    pub(crate) shell: Arc<dyn Shell>,
    pub(crate) brain: Box<dyn Brain>,
    pub(crate) preview: Box<dyn Preview>,
    pub(crate) settings: Map<String, Value>,
    pub(crate) ids: u64,
    pub(crate) timers: Vec<(Instant, Timer)>,
    pub(crate) mods: Modifiers,
    pub(crate) view: View,
    /// how many of the screen's pixels a point of this window has (`drawn`)
    pub(crate) px: f32,
    pub(crate) live_new: usize,
    pub(crate) banner: Option<Banner>,
    pub(crate) status: String,
    pub(crate) peeks: Vec<Peek>,
    pub(crate) bible: Option<Arc<Bible>>,
    pub(crate) bible_en: Option<Arc<Bible>>,
    pub(crate) bible_en_version: String,
    pub(crate) fuzzy: Option<Arc<FuzzyQuoteIndex>>,
    /// every verse normalized, for the search by words (plainVerses)
    pub(crate) plain: Option<Arc<Vec<(u8, i64, i64, String)>>>,
    pub(crate) hold: bool,
    /// the verse on the screen, or last shown (current)
    pub(crate) current: Option<VRef>,
    pub(crate) frame: frame::FrameUi,
    pub(crate) scr: screen::ScreenUi,
    pub(crate) live: live::LiveUi,
    pub(crate) picker: bible::Picker,
    pub(crate) plan: bible::PlanUi,
    pub(crate) ly: lyrics::LyUi,
    pub(crate) vid: videos::VidUi,
    pub(crate) img: images::ImgUi,
    pub(crate) decks: decks::DeckUi,
    pub(crate) snd: sounds::SndUi,
    pub(crate) hist: history::HistUi,
    pub(crate) gs: gsearch::GsUi,
    pub(crate) phone: phone::PhoneUi,
    /// what the status line last said of the quote indexes (the Brain's ready())
    pub(crate) brain_ready: (bool, bool),
}

impl Console {
    /// How many of the screen's pixels a point of the window has now: the screen's scaling, and how large the console is drawn
    /// in it (`zoom`). Pictures get copies with as many pixels as they are shown in.
    pub fn drawn(&mut self, px: f32) {
        self.px = px.clamp(0.5, 8.0);
    }
    /// The console over the app's server (`client`), the program around it (`shell`) and the automatic part (`brain`).
    /// Call `start()` for its first requests; put `subscription()` in the program's.
    pub fn new(client: Client, shell: Arc<dyn Shell>, brain: Box<dyn Brain>) -> Console {
        let mut c = Console {
            client,
            shell,
            brain,
            preview: Box::new(PlainPreview::default()),
            settings: model::default_settings(),
            ids: 0,
            timers: Vec::new(),
            mods: Modifiers::default(),
            px: 1.0,
            view: View::Live,
            live_new: 0,
            banner: None,
            status: aca_ui::i18n::t("Loading…"),
            peeks: Vec::new(),
            bible: None,
            bible_en: None,
            bible_en_version: String::new(),
            fuzzy: None,
            plain: None,
            hold: false,
            current: None,
            frame: frame::FrameUi::default(),
            scr: screen::ScreenUi::default(),
            live: live::LiveUi::default(),
            picker: bible::Picker::default(),
            plan: bible::PlanUi::default(),
            ly: lyrics::LyUi::default(),
            vid: videos::VidUi::default(),
            img: images::ImgUi::default(),
            decks: decks::DeckUi::default(),
            snd: sounds::SndUi::default(),
            hist: history::HistUi::default(),
            gs: gsearch::GsUi::default(),
            phone: phone::PhoneUi::default(),
            brain_ready: (true, true),
        };
        // (the page's first state of the speech engine until its 'speech' event: the status line says "starting…")
        c.frame.speech = json!({ "state": "starting" });
        c.refresh_inputs();
        c.vid.scope = videos::Scope::Yt;
        c
    }
    /// The picture on the screen as it was framed by this update, for the program's own display (`Framing`).
    pub fn take_framing(&mut self) -> Option<Framing> {
        self.img.led.take()
    }
    /// A picture the preview waited for has come (the program fetches a video's on a thread of its own).
    pub fn preview_changed(&mut self) {
        self.preview.video_at(&Value::Null);
    }
    /// The display's picture in the console (the program's aca-display); a plain box until it is set.
    pub fn set_preview(&mut self, p: Box<dyn Preview>) {
        self.preview = p;
        let s = Value::Object(self.settings.clone());
        self.preview.set(Which::Now, &self.scr.screen, &s);
        self.preview.set(Which::Next, &self.scr.next_state.clone().unwrap_or(json!({ "type": "clear" })), &s);
    }
    /// boot (app.js 3187-3212): the speech model's state, the settings, the songs, pictures and song database, the
    /// addresses, then the Bible (the listen button waits for it).
    pub fn start(&mut self) -> Task<Message> {
        Task::batch([
            self.get("/api/model", |r| Message::Frame(FrameMsg::Model(r.ok()))),
            self.get("/api/settings", |r| match r {
                Ok(v) => Message::Event(Event { name: "settings".into(), data: v }),
                Err(_) => Message::Noop,
            }),
            self.load_songs(),
            self.load_images(),
            self.load_lyrics(),
            self.get("/api/status", |r| Message::Frame(FrameMsg::Status(r.ok()))),
            self.load_bibles(),
        ])
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run_with(self.client.base().to_string(), net::event_stream),
            iced::event::listen_with(|e, status, _| match e {
                iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, repeat, .. }) => {
                    // (a digit held down is one press: it plays a sound, or stops it)
                    let digit = matches!(&key, Key::Character(c) if c.chars().all(char::is_numeric));
                    (!repeat || !digit).then(|| Message::Key(key, modifiers, status == iced::event::Status::Captured))
                }
                iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(m)),
                iced::Event::Window(iced::window::Event::FileDropped(p)) => Some(Message::Dropped(p)),
                // (pictures dragged over the window: the drop zone lit, as .images-lib.over)
                iced::Event::Window(iced::window::Event::FileHovered(_)) => Some(Message::Images(ImgMsg::Over(true))),
                iced::Event::Window(iced::window::Event::FilesHoveredLeft) => Some(Message::Images(ImgMsg::Over(false))),
                _ => None,
            }),
        ];
        if !self.timers.is_empty() {
            subs.push(iced::time::every(Duration::from_millis(100)).map(Message::Tick));
        }
        if self.brain.ticks() {
            subs.push(iced::time::every(Duration::from_millis(250)).map(Message::BrainTick));
        }
        if let Some(ms) = self.snd_moves() {
            subs.push(iced::time::every(Duration::from_millis(ms)).map(|_| Message::Sounds(SndMsg::Tick)));
        }
        Subscription::batch(subs)
    }

    pub fn update(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::Noop => Task::none(),
            Message::Event(e) => self.on_event(e),
            Message::Tick(now) => {
                let mut due = Vec::new();
                self.timers.retain(|(at, t)| {
                    if *at <= now {
                        due.push(*t);
                        false
                    } else {
                        true
                    }
                });
                Task::batch(due.into_iter().map(|t| self.fire(t)))
            }
            Message::BrainTick(_) => {
                let acts = self.brain.tick(now_ms());
                // (the quote indexes built in the background: the status line says so, as the page's updateStatusLine)
                if self.brain.ready() != self.brain_ready {
                    self.update_status_line();
                }
                self.acts(acts)
            }
            Message::Key(k, m, taken) => self.on_key(k, m, taken),
            Message::Modifiers(m) => {
                self.mods = m;
                Task::none()
            }
            Message::Dropped(p) => {
                self.img.over = false;
                // (26 Dec 2026: a recording dropped anywhere but on the Sounds tab is listened to)
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if PRESENTATIONS.contains(&ext.as_str()) {
                    self.deck_dropped(p.to_string_lossy().into_owned())
                } else if self.view == View::Sounds {
                    self.sounds_dropped(vec![p])
                } else if frame::RECORDINGS.contains(&ext.as_str()) {
                    let t = self.select_view(View::Live);
                    Task::batch([t, self.start_file(p.to_string_lossy().into_owned(), 0.0)])
                } else {
                    self.images_dropped(vec![p])
                }
            }
            Message::Frame(m) => self.frame_update(m),
            Message::Screen(m) => self.screen_update(m),
            Message::Live(m) => self.live_update(m),
            Message::Bible(m) => self.bible_update(m),
            Message::Plan(m) => self.plan_update(m),
            Message::Lyrics(m) => self.ly_update(m),
            Message::Videos(m) => self.vid_update(m),
            Message::Images(m) => self.img_update(m),
            Message::Decks(m) => self.decks_update(m),
            Message::Sounds(m) => self.snd_update(m),
            Message::History(m) => self.hist_update(m),
            Message::Search(m) => self.gs_update(m),
            Message::Cards(m) => self.cards_update(m),
            Message::Phone(m) => self.phone_update(m),
            Message::DisplayState(open) => self.on_display_state(open),
            Message::ScreensChanged => {
                if self.frame.menu == Some(Menu::Display) {
                    self.render_display_menu()
                } else {
                    Task::none()
                }
            }
            Message::AskQuit(listening) => {
                // (a menu would lie over the question)
                self.frame.menu = None;
                self.frame.quit = Some(listening);
                Task::none()
            }
        }
    }

    pub fn view(&self) -> iced::Element<'_, Message> {
        self.frame_view()
    }

    /// The current state of the screen, as the last 'screen' event said
    pub fn screen(&self) -> &Value {
        &self.scr.screen
    }
    pub fn current_view(&self) -> View {
        self.view
    }
    pub fn settings(&self) -> &Map<String, Value> {
        &self.settings
    }
    /// What the window shows, in short (for tests and the log): the view, the banner, the cards, the plan, the tabs' state
    pub fn probe(&self) -> Value {
        let cards: Vec<Value> = self.live.cards.iter().map(|c| json!({ "label": c.label, "labelEn": c.label_en, "source": c.source,
            "verse": c.r.verse, "verseEnd": c.r.verse_end, "lang": c.r.lang, "shown": c.shown, "planned": c.planned,
            "id": c.id, "from": c.r.from, "auto": c.auto, "held": c.held, "partial": c.partial })).collect();
        json!({
            "view": format!("{:?}", self.view),
            "banner": self.banner_text(),
            "status": self.status,
            "listening": self.frame.listening,
            "button": format!("{:?}", self.frame.button),
            "ready": self.frame.ready,
            "hold": self.hold,
            "menu": self.frame.menu.map(|m| format!("{m:?}")),
            "confirm": self.frame.confirm.as_ref().map(|c| c.0.clone()),
            "current": self.current.as_ref().map(|r| r.label_en()),
            "pill": self.pill().0,
            "cards": cards,
            "others": self.live.others.iter().map(|o| json!({ "id": o.id, "kind": format!("{:?}", o.kind), "key": o.key, "top": o.top, "shown": o.shown, "data": o.data })).collect::<Vec<_>>(),
            "segs": self.live.segs.iter().map(|s| s.text.clone()).collect::<Vec<_>>(),
            "segIds": self.live.segs.iter().map(|s| s.id).collect::<Vec<_>>(),
            "chosen": self.chosen_text(),
            "interim": self.live.interim,
            "writing": self.live.writing,
            "results": self.live.results.as_ref().map(|r| r.0.iter().map(|(v, f)| format!("{}{}", v.label_en(), if *f { " ≈" } else { "" })).collect::<Vec<_>>()),
            "plan": self.plan.items.iter().map(PlanItem::key).collect::<Vec<_>>(),
            "decks": self.decks_probe(),
            "planPos": self.plan.pos,
            "picker": { "book": self.picker.book, "chapter": self.picker.chapter, "anchor": self.picker.anchor, "found": self.picker.found },
            "inputs": self.frame.inputs.iter().map(|o| o.0.clone()).collect::<Vec<_>>(),
            "input": self.frame.input_value,
            "liveNew": self.live_new,
            "peeks": self.peeks.len(),
            "next": self.scr.next.as_ref().map(|n| json!({ "key": n.key, "what": n.what, "plan": n.plan_text })),
            "lyOn": self.scr.ly_on.as_ref().map(|l| json!({ "id": l.id, "slide": l.slide, "total": l.total })),
            "imgOn": self.scr.img_on.as_ref().map(|i| json!({ "name": i.name, "zoom": i.zoom })),
            "playing": self.scr.playing,
            "file": self.frame.file.is_some(),
            "places": self.live.segs.iter().map(|s| s.place.as_ref().map(|p| p.1)).collect::<Vec<_>>(),
            "tabs": self.probe_tabs(),
            "sounds": self.snd_probe(),
            "phone": self.phone_probe(),
        })
    }
    pub fn banner_text(&self) -> Option<String> {
        self.banner.as_ref().or(self.scr.sign_in.as_ref()).map(|b| b.parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(""))
    }

    // ------------------------------------------------------------------ the event stream (connectEvents, app.js 2988-3069)
    fn on_event(&mut self, e: Event) -> Task<Message> {
        let d = e.data;
        match e.name.as_str() {
            "open" => {
                self.clear_banner(Some("conn"));
                Task::none()
            }
            "error" => {
                self.lost();
                Task::none()
            }
            "settings" => self.on_server_settings(&d),
            "screen" => self.on_screen_state(d),
            "hold" => {
                self.on_hold(model::truthy(d.get("on")));
                Task::none()
            }
            "phrases" => {
                self.brain.phrases(&d);
                Task::none()
            }
            "videos" => self.set_library(&d),
            "songs" => self.load_songs(),
            "images" => {
                let t = self.set_images(d.get("images"));
                // (a picture added from the phone or another page: its tile's picture too, as the page's <img> loaded it)
                Task::batch([t, self.img_thumbs()])
            }
            "tunnel" => {
                let mut t = vec![];
                if self.view == View::Images || self.scr.sects[2] {
                    t.push(self.load_links());
                }
                if self.view == View::Images {
                    t.push(self.load_phone_add());
                }
                t.push(self.load_phone_link());
                Task::batch(t)
            }
            // (the presentations found so far: more of them, or a drive came or went)
            "decks" => if self.view == View::Decks { self.load_decks() } else { Task::none() },
            // a phone became the microphone, or is not any more
            "mic" => self.on_phone(&d),
            "sounds" => self.set_sounds(&d),
            "lyrics" => self.load_lyrics(),
            "video-status" => {
                self.on_video_status(&d);
                Task::none()
            }
            "plan" => {
                self.set_plan(&d);
                self.plan_pictures()
            }
            "speech" => {
                self.on_speech(d);
                self.no_microphone()
            }
            "devices" => {
                if !d.is_null() {
                    self.frame.devices = d;
                }
                self.refresh_inputs();
                self.no_microphone()
            }
            "level" => {
                self.on_level(&d);
                Task::none()
            }
            "music" => {
                self.brain.music(&d, now_ms());
                Task::none()
            }
            "file" => {
                // (null: the recording is over and forgotten, as the page's onFile(null))
                self.on_file(if d.is_null() { None } else { Some(&d) });
                Task::none()
            }
            "speech-warn" => {
                self.banner(vec![(model::s(&d, "message").to_string(), false)], true, Some("warn"), Some(10000), None);
                Task::none()
            }
            "model" => {
                self.render_dl(Some(d));
                Task::none()
            }
            "notice" => {
                self.on_notice(&d);
                Task::none()
            }
            "transcript" => {
                let text = model::s(&d, "text").to_string();
                let seg = model::fnum(d.get("seg"));
                if model::truthy(d.get("final")) {
                    if let Some(ms) = model::fnum(d.get("ms")) {
                        self.frame.last_latency = Some(ms);
                    }
                    let lang = d.get("lang").and_then(Value::as_str).map(str::to_string);
                    // (rec: the sound file it is in, `at` seconds into it: the service's own recording, or the one tested with)
                    let place = Some(model::s(&d, "rec").to_string()).filter(|n| !n.is_empty() && self.frame.tested.as_deref() == Some(n)).zip(model::fnum(d.get("at")));
                    let t = self.handle_final(&text, lang, model::truthy(d.get("late")), seg, place);
                    self.update_status_line();
                    t
                } else {
                    self.handle_interim(&text, seg)
                }
            }
            "voice-command" => self.run_voice_command(&d),
            "remote" => self.on_remote(&d),
            _ => Task::none(),
        }
    }

    /// what the automatic part asks for
    pub(crate) fn acts(&mut self, acts: Vec<Act>) -> Task<Message> {
        let mut tasks = Vec::new();
        for a in acts {
            tasks.push(match a {
                Act::Card(c) => self.add_card(c),
                Act::Show(r, why) => self.put_on_screen(r, &why),
                Act::Slide { song, slide, why } => self.show_slide_of(song, slide, &why),
                Act::Play(v, why) => self.play_video(&v, why.as_deref()),
                Act::Post(path, body) => self.quiet(&path, body),
                Act::Warm(r, en) => self.warm_english(&r, en),
                Act::VideoCard(v) => self.other_card(OtherKind::Video, v),
                Act::SongsCard(v) => self.other_card(OtherKind::Hymn, v),
                Act::SongCard(v) => self.other_card(OtherKind::Song, v),
            });
        }
        Task::batch(tasks)
    }

    // ------------------------------------------------------------------ timers
    pub(crate) fn after(&mut self, ms: u64, t: Timer) {
        self.timers.retain(|(_, x)| *x != t);
        self.timers.push((Instant::now() + Duration::from_millis(ms), t));
    }
    pub(crate) fn cancel(&mut self, t: Timer) {
        self.timers.retain(|(_, x)| *x != t);
    }
    fn fire(&mut self, t: Timer) -> Task<Message> {
        match t {
            Timer::Banner => {
                self.banner = None;
                Task::none()
            }
            Timer::Redraw => Task::none(),
            Timer::Next => self.update_next(),
            Timer::HistLive => self.load_history(None, true),
            Timer::GsRun => self.run_search(),
            Timer::GsYt => self.gs_youtube(),
            Timer::LySearch => {
                self.render_lyrics();
                Task::none()
            }
            Timer::LyRetry => self.load_lyrics(),
            Timer::VidDrag => {
                self.scr.vid_dragging = false;
                Task::none()
            }
            Timer::VolDrag => {
                self.scr.vol_dragging = false;
                Task::none()
            }
            Timer::VolSend => {
                let v = self.scr.volume;
                self.or_lost("/api/video", json!({ "action": "volume", "volume": v }))
            }
            Timer::Seek => {
                self.frame.seeking = false;
                Task::none()
            }
            Timer::DmRender => self.render_display_menu(),
            Timer::ImgFresh => {
                self.img.fresh = None;
                Task::none()
            }
            Timer::ImgLive => self.send_framing(),
            Timer::SndSend => self.snd_send(),
            Timer::SndVolume => self.snd_send_volume(),
            Timer::Decks => self.decks_in_view(),
            Timer::SndFresh => {
                self.snd_settled();
                Task::none()
            }
            Timer::PhoneHere => {
                self.phone.open = None;
                Task::none()
            }
            Timer::PeekGone(id) => {
                if self.peeks.iter().any(|p| p.id == id && p.hovered) {
                    self.after(15000, Timer::PeekGone(id));
                } else {
                    self.peeks.retain(|p| p.id != id);
                }
                Task::none()
            }
        }
    }

    pub(crate) fn next_id(&mut self) -> u64 {
        self.ids += 1;
        self.ids
    }

    // ------------------------------------------------------------------ settings (app.js 64-86)
    pub(crate) fn sb(&self, k: &str) -> bool {
        model::truthy(self.settings.get(k))
    }
    /// settings.k !== false
    pub(crate) fn sb_not_false(&self, k: &str) -> bool {
        !matches!(self.settings.get(k), Some(Value::Bool(false)))
    }
    pub(crate) fn ss(&self, k: &str) -> String {
        match self.settings.get(k) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        }
    }
    pub(crate) fn settings_value(&self) -> Value {
        Value::Object(self.settings.clone())
    }
    /// saveSettings(partial): the setting kept here at once, then sent; a refusal said in the banner
    pub(crate) fn save_settings(&mut self, partial: Value) -> Task<Message> {
        if let Value::Object(m) = &partial {
            for (k, v) in m {
                self.settings.insert(k.clone(), v.clone());
            }
        }
        self.brain.settings(&Value::Object(self.settings.clone()));
        self.post("/api/settings", partial, |r| match r {
            Ok(_) => Message::Noop,
            Err(e) => Message::Frame(FrameMsg::Fail("Could not save the setting: ".into(), e, "save".into())),
        })
    }
    fn on_server_settings(&mut self, s: &Value) -> Task<Message> {
        let ver0 = format!("{}|{}", self.ss("englishVersion"), self.ss("apiBibleId"));
        if let Value::Object(m) = s {
            for (k, v) in m {
                self.settings.insert(k.clone(), v.clone());
            }
        }
        let sv = self.settings_value();
        self.preview.set(Which::Now, &self.scr.screen, &sv);
        self.preview.set(Which::Next, &self.scr.next_state.clone().unwrap_or(json!({ "type": "clear" })), &sv);
        self.brain.settings(&sv);
        self.refresh_inputs();
        let lang = aca_ui::i18n::lang_of(if self.ss("uiLang") == "ar" { "ar" } else { "en" });
        if lang != aca_ui::i18n::lang() {
            aca_ui::i18n::set_lang(lang);
            self.schedule_next();
        }
        self.update_status_line();
        let phone = self.no_microphone(); // (the welcome was read just now)
        if ver0 != format!("{}|{}", self.ss("englishVersion"), self.ss("apiBibleId")) { Task::batch([phone, self.load_display_english()]) } else { phone }
    }

    // ------------------------------------------------------------------ requests (api.get / api.post)
    pub(crate) fn get(&self, path: &str, done: impl FnOnce(Result<Value, String>) -> Message + Send + 'static) -> Task<Message> {
        let (c, p) = (self.client.clone(), path.to_string());
        net::bg(move || done(c.get(&p)))
    }
    /// api.post(p, body): a JSON body always ({} when none)
    pub(crate) fn post(&self, path: &str, body: Value, done: impl FnOnce(Result<Value, String>) -> Message + Send + 'static) -> Task<Message> {
        let (c, p) = (self.client.clone(), path.to_string());
        let body = if body.is_null() { json!({}) } else { body };
        net::bg(move || done(c.post(&p, &body)))
    }
    /// .catch(() => {})
    pub(crate) fn quiet(&self, path: &str, body: Value) -> Task<Message> {
        self.post(path, body, |_| Message::Noop)
    }
    /// .catch(lost)
    pub(crate) fn or_lost(&self, path: &str, body: Value) -> Task<Message> {
        self.post(path, body, |r| if r.is_err() { Message::Frame(FrameMsg::Lost) } else { Message::Noop })
    }
}

/// Something large made off the interface thread, passed in a message (shown as "…" when printed)
pub struct Shared<T>(pub Arc<T>);
impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(self.0.clone())
    }
}
impl<T> std::fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("…")
    }
}

thread_local! {
    /// (tests) how far this thread's clock was moved on (`clock_shift`)
    static SHIFT: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}
/// ms since 1970 (Date.now())
pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0) + SHIFT.with(|s| s.get())
}
/// For tests: the console's clock (`now_ms`, which it gives the Brain) moved on by `ms` on this thread, so that a
/// service's minutes pass at once (the 250 ms ticks driven with `Message::BrainTick`)
#[doc(hidden)]
pub fn clock_shift(ms: f64) {
    SHIFT.with(|s| s.set(s.get() + ms));
}

/// A few words for what a screen state shows (the pill, the plain preview)
pub fn screen_summary(s: &Value) -> String {
    let t = model::s(s, "type");
    match t {
        "show" => {
            let en = model::s(s, "labelEn");
            if en.is_empty() { model::s(s, "label").to_string() } else { en.to_string() }
        }
        "video" => s.get("video").map(|v| model::s(v, "title").to_string()).unwrap_or_default(),
        "image" => s.get("image").map(|v| model::s(v, "name").to_string()).unwrap_or_default(),
        "lyrics" => s.get("song").map(|v| v.get("lines").and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")).unwrap_or_default()).unwrap_or_default(),
        "message" => format!("{}\n{}", model::s(s, "title"), model::s(s, "text")).trim().to_string(),
        "link" => "QR".into(),
        _ => String::new(),
    }
}
