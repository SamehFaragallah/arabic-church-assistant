//! The Sounds tab (23 Dec 2026): what a press, a key, a slider and a dropped file ask of the server, what its events
//! change, and how it looks in both languages in every window, drawn whole and step by step.
//! Pictures beside the other tabs' (tests/shots/sounds-<en|ar>.png, sounds-options-<en|ar>.png); `ACA_SHOTS=<folder>`: one
//! of each state in each window there.
mod common;
#[path = "../../settings/tests/common/fits.rs"]
mod fits;
#[path = "../../ui/tests/common/window.rs"]
mod window;
use aca_console::*;
use common::*;
use iced::keyboard::{Key, Modifiers};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// one of these tests at a time: the language is the whole program's
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    aca_ui::i18n::set_lang(aca_ui::i18n::Lang::En);
    aca_ui::fonts::load().expect("fonts");
    g
}
fn sound(id: &str, name: &str, length: f64) -> Value {
    json!({ "id": id, "file": format!("{id}.mp3"), "name": name, "length": length, "volume": 100, "fadeIn": 0, "fadeOut": 0, "repeat": false, "from": 0, "to": length, "wave": true })
}
/// a dozen, long names in both languages among them
fn dozen() -> Vec<Value> {
    let mut v = vec![
        sound("s1", "Church bell", 6.4),
        sound("s2", "موسيقى هادئة أثناء التقدمة والصلاة من أجل المرضى والمسافرين في هذا الأسبوع", 312.0),
        sound("s3", "Soft piano under the prayer for the sick and for those who travel this week (long version, in D)", 1284.0),
        sound("s4", "تصفيق", 4.2),
        sound("s5", "Five-minute countdown before the service", 300.0),
        sound("s6", "جرس الكنيسة", 11.0),
        sound("s7", "Doxology", 48.0),
        sound("s8", "Drum roll", 3.1),
        sound("s9", "ترنيمة يا من تسمع الصلاة | كلمه ولحن | فريق التسبيح", 287.0),
        sound("s10", "Rain", 5400.0),
        sound("s11", "2026-12-20_recording_of_the_children_singing_final_version_2.m4a", 95.0),
        sound("s12", "Silent night", 201.0),
    ];
    v[1]["fadeIn"] = json!(3);
    v[1]["fadeOut"] = json!(6.5);
    v[1]["repeat"] = json!(true);
    v[1]["from"] = json!(41.3);
    v[1]["to"] = json!(188.75);
    v
}
fn state(sounds: Vec<Value>, playing: Value) -> Value {
    json!({ "sounds": sounds, "solo": true, "duck": false, "volume": 80, "playing": playing })
}
fn plays(id: &str, at: f64, from: f64, to: f64, repeat: bool, going: bool) -> Value {
    json!({ "n": 1, "id": id, "at": at, "from": from, "to": to, "repeat": repeat, "going": going })
}
/// a wave as a song has it
fn wave() -> Vec<u8> {
    (0..1000u32).map(|i| (((i as f32 / 37.0).sin().abs() * 0.5 + (i as f32 / 5.3).sin().abs() * 0.4 + 0.1) * 230.0 * (i as f32 / 60.0).min(1.0) * ((1000 - i) as f32 / 90.0).min(1.0)) as u8).collect()
}
fn server(list: Arc<Mutex<Value>>, add: Value) -> Router {
    Arc::new(move |m: &str, u: &str, _b: &Value| match (m, u.split('?').next().unwrap_or("")) {
        ("GET", "/api/sounds") => Some(Answer::Json(200, list.lock().ok()?.clone())),
        ("GET", "/api/sounds/wave") => Some(Answer::Bytes(wave())),
        ("POST", "/api/sounds/add") => Some(Answer::Json(200, add.clone())),
        _ => None,
    })
}
/// what a test picks in the file window, and the videos whose sound was asked for
#[derive(Default)]
struct Files {
    picked: Mutex<Vec<PathBuf>>,
    videos: Mutex<Vec<String>>,
}
impl Shell for Files {
    fn pick_sounds(&self) -> Vec<PathBuf> {
        self.picked.lock().map(|x| x.clone()).unwrap_or_default()
    }
    fn youtube_sound(&self, ask: SoundAsk) {
        self.videos.lock().expect("videos").push(match ask {
            SoundAsk::Video(id) => id,
            SoundAsk::Words(w) => format!("? {w}"),
        });
    }
}
fn snd(c: &Console) -> Value {
    c.probe()["sounds"].clone()
}
fn view(c: &mut Console, v: View) {
    act(c, Message::Frame(FrameMsg::View(v)));
}
fn key(c: &mut Console, k: &str) {
    act(c, Message::Key(Key::Character(k.into()), Modifiers::empty(), false));
}
fn go(c: &mut Console, m: SndMsg) {
    act(c, Message::Sounds(m));
}
fn lang(c: &mut Console, l: &str) {
    event(c, "settings", json!({ "uiLang": l }));
}
/// how many things the console waits for: one more while time is shown passing
fn waits(c: &Console) -> usize {
    iced::advanced::subscription::into_recipes(c.subscription()).len()
}

#[test]
fn a_press_a_key_and_what_plays() {
    let _one = alone();
    let list = Arc::new(Mutex::new(state(dozen(), json!([]))));
    let st = stand(server(list, json!({})));
    let mut c = console_with(&st, Arc::new(Files::default()), Box::new(NoBrain));
    st.clear();
    // (a digit elsewhere is no sound's)
    key(&mut c, "1");
    view(&mut c, View::Sounds);
    assert_eq!((st.requests().len(), st.gets("/api/sounds").len(), st.posts("/api/sounds/ready")), (2, 1, vec![json!({ "on": true })]));
    assert_eq!(snd(&c)["names"].as_array().map(Vec::len), Some(12));
    // the first tile, pressed anywhere on it; the ninth and the second by their keys, in Arabic digits too
    let mut p = Page::new(1536.0, 821.0);
    p.draw(&mut c);
    p.click(&mut c, 130.0, 140.0 + BOX);
    for k in ["9", "٢", "0"] {
        key(&mut c, k);
    }
    assert_eq!(st.posts("/api/sounds/press"), [json!({ "id": "s1" }), json!({ "id": "s9" }), json!({ "id": "s2" })]);
    // nothing plays: nothing is waited for but what always is; one plays: time passes while the tab is in view
    timers(&mut c);
    let quiet = waits(&c);
    event(&mut c, "sounds", state(dozen(), json!([plays("s2", 100.0, 41.3, 188.75, true, false), plays("s5", 10.0, 0.0, 300.0, false, true)])));
    assert_eq!(waits(&c), quiet + 1);
    view(&mut c, View::Plan);
    assert_eq!(waits(&c), quiet, "another tab: the time of the sounds is not drawn");
    assert_eq!(st.posts("/api/sounds/ready").last(), Some(&json!({ "on": false })));
    key(&mut c, "1");
    assert_eq!(st.posts("/api/sounds/press").len(), 3);
    // all of them: out slowly, at once
    view(&mut c, View::Sounds);
    go(&mut c, SndMsg::FadeAll);
    go(&mut c, SndMsg::StopAll);
    assert_eq!(st.posts("/api/sounds/stop"), [json!({ "over": 4 }), json!({ "over": 0 })]);
    event(&mut c, "sounds", state(dozen(), json!([])));
    assert_eq!(waits(&c), quiet);
    // the volume of all: sent a few times a second while the slider moves, and where it is let go; not put back meanwhile
    (0..20).for_each(|i| go(&mut c, SndMsg::Volume(80.0 - i as f32)));
    event(&mut c, "sounds", state(dozen(), json!([])));
    assert!(st.posts("/api/sounds/options").is_empty());
    go(&mut c, SndMsg::VolumeDone);
    assert_eq!(st.posts("/api/sounds/options"), [json!({ "volume": 61.0 })]);
    go(&mut c, SndMsg::Solo(false));
    go(&mut c, SndMsg::Duck(true));
    assert_eq!(st.posts("/api/sounds/options")[1..], [json!({ "solo": false }), json!({ "duck": true })]);
}

#[test]
fn one_sounds_own_options() {
    let _one = alone();
    let list = Arc::new(Mutex::new(state(dozen(), json!([]))));
    let st = stand(server(list, json!({})));
    let mut c = console_with(&st, Arc::new(Files::default()), Box::new(NoBrain));
    view(&mut c, View::Sounds);
    let sent = || st.posts("/api/sounds/change");
    go(&mut c, SndMsg::Options("s5".into()));
    assert_eq!((snd(&c)["sel"].as_str(), st.gets("/api/sounds/wave")), (Some("s5"), vec!["/api/sounds/wave?id=s5".into()]));
    // a slider that moves: shown at once, sent once in a while, all of it when it is let go; what the server says
    // meanwhile does not take it back
    (1..=30).for_each(|i| go(&mut c, SndMsg::Set("fadeOut", i as f32 / 4.0)));
    event(&mut c, "sounds", state(dozen(), json!([])));
    assert_eq!((sent().len(), snd(&c)["chosen"]["fadeOut"].as_f64()), (0, Some(7.5)));
    go(&mut c, SndMsg::SetDone);
    assert_eq!(sent(), [json!({ "id": "s5", "fadeOut": 7.5 })]);
    // the two ends: never past each other, nor out of the sound
    go(&mut c, SndMsg::Drag(SoundEnd::To, 120.4567));
    go(&mut c, SndMsg::Drag(SoundEnd::From, 400.0));
    go(&mut c, SndMsg::DragDone);
    assert_eq!(sent()[1], json!({ "id": "s5", "from": 120.357, "to": 120.457 }));
    go(&mut c, SndMsg::Drag(SoundEnd::From, -3.0));
    go(&mut c, SndMsg::Drag(SoundEnd::To, 9999.0));
    go(&mut c, SndMsg::DragDone);
    assert_eq!(sent()[2], json!({ "id": "s5", "from": 0.0, "to": 300.0 }));
    // typed, in Arabic digits too; nudged by a tenth to a whole one
    go(&mut c, SndMsg::Typed(SoundEnd::From, "١:٠٢٫٥".into()));
    go(&mut c, SndMsg::Typed(SoundEnd::To, "2:0".into()));
    go(&mut c, SndMsg::TypedDone(SoundEnd::To));
    assert_eq!(sent()[3], json!({ "id": "s5", "from": 62.5, "to": 120.0 }));
    go(&mut c, SndMsg::Drag(SoundEnd::From, 62.537));
    go(&mut c, SndMsg::Nudge(SoundEnd::From, 0.1));
    timers(&mut c);
    assert_eq!(sent()[4], json!({ "id": "s5", "from": 62.6 }));
    // from the white line, which goes with the start; a press on the wave moves it
    go(&mut c, SndMsg::PlayHere);
    go(&mut c, SndMsg::Mark(80.0));
    go(&mut c, SndMsg::PlayHere);
    assert_eq!(st.posts("/api/sounds/play"), [json!({ "id": "s5", "at": 62.6 }), json!({ "id": "s5", "at": 80.0 })]);
    event(&mut c, "sounds", state(dozen(), json!([plays("s5", 80.0, 62.6, 120.0, false, false)])));
    go(&mut c, SndMsg::PlayHere);
    assert_eq!(st.posts("/api/sounds/stop"), [json!({ "id": "s5", "over": 0.1 })]);
    // its name; an empty box is only being typed in
    go(&mut c, SndMsg::Name("".into()));
    timers(&mut c);
    go(&mut c, SndMsg::Name("عدّ تنازلي".into()));
    go(&mut c, SndMsg::NameDone);
    assert_eq!(sent()[5..], [json!({ "id": "s5", "name": "عدّ تنازلي" })]);
    go(&mut c, SndMsg::Repeat(true));
    assert_eq!(sent()[6], json!({ "id": "s5", "repeat": true }));
    // what is not sent yet goes to the sound it was changed on, though another one is chosen
    go(&mut c, SndMsg::Set("volume", 55.0));
    go(&mut c, SndMsg::Options("s7".into()));
    assert_eq!((sent()[7].clone(), snd(&c)["sel"].as_str()), (json!({ "id": "s5", "volume": 55.0 }), Some("s7")));
    // two changes close together: the second waits for the answer to the first, so that it is the last the server hears of
    let n = sent().len();
    let _ = c.update(Message::Sounds(SndMsg::Set("volume", 10.0)));
    let first = c.update(Message::Sounds(SndMsg::SetDone));
    let _ = c.update(Message::Sounds(SndMsg::Set("volume", 20.0)));
    let second = c.update(Message::Sounds(SndMsg::SetDone));
    assert!(iced_runtime::task::into_stream(second).is_none(), "the first is not answered yet");
    run(&mut c, first);
    assert_eq!(sent()[n..], [json!({ "id": "s7", "volume": 10.0 }), json!({ "id": "s7", "volume": 20.0 })]);
    // deleted: asked first, by its name, and that it is for good
    for (l, says) in [("en", ["Delete “Doxology”", "cannot be undone"]), ("ar", ["حذف «Doxology»", "لا يمكن التراجع"])] {
        lang(&mut c, l);
        go(&mut c, SndMsg::Delete);
        let q = c.probe()["confirm"].as_str().unwrap_or("").to_string();
        assert!(says.iter().all(|s| q.contains(s)), "{q}");
        act(&mut c, Message::Frame(FrameMsg::Confirm(false)));
    }
    assert!(st.posts("/api/sounds/remove").is_empty());
    go(&mut c, SndMsg::Delete);
    act(&mut c, Message::Frame(FrameMsg::Confirm(true)));
    assert_eq!(st.posts("/api/sounds/remove"), [json!({ "id": "s7" })]);
    assert!(snd(&c)["sel"].is_null());
}

#[test]
fn added_from_files_and_from_youtube() {
    let _one = alone();
    let list = Arc::new(Mutex::new(state(vec![], json!([]))));
    let added = json!({ "added": [sound("n1", "Bell", 6.0)], "failed": [{ "name": "words.mp3", "error": "That is not a sound this app can read. It reads MP3, M4A, WAV, FLAC, OGG and video files." }] });
    let st = stand(server(list, added));
    let files = Arc::new(Files::default());
    let mut c = console_with(&st, files.clone(), Box::new(NoBrain));
    view(&mut c, View::Sounds);
    // (the window closed with nothing chosen)
    go(&mut c, SndMsg::AddFiles);
    assert!(st.posts("/api/sounds/add").is_empty());
    *files.picked.lock().expect("files") = vec!["C:\\x\\Bell.mp3".into(), "C:\\x\\جرس.wav".into()];
    go(&mut c, SndMsg::AddFiles);
    assert_eq!(st.posts("/api/sounds/add"), [json!({ "paths": ["C:\\x\\Bell.mp3", "C:\\x\\جرس.wav"] })]);
    assert_eq!(snd(&c)["adding"], 0);
    assert_eq!(c.banner_text().as_deref(), Some("Could not add “words.mp3”: That is not a sound this app can read. It reads MP3, M4A, WAV, FLAC, OGG and video files."));
    lang(&mut c, "ar");
    // dropped on the tab; on another tab it is a picture's place
    act(&mut c, Message::Dropped("D:\\Doxology.m4a".into()));
    assert_eq!(st.posts("/api/sounds/add")[1], json!({ "paths": ["D:\\Doxology.m4a"] }));
    assert!(c.banner_text().is_some_and(|b| b.starts_with("تعذّرت إضافة «words.mp3»: هذا الملف ليس صوتًا")), "{:?}", c.banner_text());
    lang(&mut c, "en");
    view(&mut c, View::Images);
    act(&mut c, Message::Dropped("D:\\Doxology.m4a".into()));
    assert_eq!(st.posts("/api/sounds/add").len(), 2);
    view(&mut c, View::Sounds);
    // YouTube: nothing typed; a video's link; words to search for; a link that is no video's says so; the video on the screen
    let find = |c: &mut Console, what: &str| {
        go(c, SndMsg::Find(what.into()));
        go(c, SndMsg::FindGo);
    };
    find(&mut c, " ");
    find(&mut c, "https://youtu.be/jNQXAC9IVRw?si=x");
    find(&mut c, " sad music  for plays ");
    find(&mut c, "celebration");
    find(&mut c, "https://www.youtube.com/playlist?list=PL123");
    assert_eq!(c.banner_text().as_deref(), Some("That is not the link of a YouTube video."));
    go(&mut c, SndMsg::FindOnScreen("abcdefghijk".into()));
    assert_eq!(*files.videos.lock().expect("videos"), ["jNQXAC9IVRw", "? sad music for plays", "? celebration", "abcdefghijk"]);
}

/// The wave with a hand's own mouse: an end taken by its handle and drawn along, never past the other; a press elsewhere
/// puts the white line there.
#[test]
fn the_wave_is_dragged() {
    let _one = alone();
    let list = Arc::new(Mutex::new(state(dozen(), json!([]))));
    let st = stand(server(list, json!({})));
    let mut c = console_with(&st, Arc::new(Files::default()), Box::new(NoBrain));
    view(&mut c, View::Sounds);
    go(&mut c, SndMsg::Options("s5".into()));
    let mut p = Page::new(1536.0, 807.0);
    p.draw(&mut c);
    // (the wave as it is drawn: 607 + 14 to 1119 - 14 across, 105 + 14 down, a pixel of line round it and 8 px at its ends)
    let (left, wide, y) = (621.0 + 9.0, 484.0 - 18.0, 170.0);
    let x = |s: f32| left + wide * s / 300.0;
    use iced::mouse::{Button, Cursor, Event as M};
    let to = |p: &mut Page, c: &mut Console, x: f32, y: f32| {
        let position = iced::Point::new(x, y);
        p.at = Cursor::Available(position);
        p.events(c, &[iced::Event::Mouse(M::CursorMoved { position })]);
    };
    let down = |p: &mut Page, c: &mut Console| _ = p.events(c, &[iced::Event::Mouse(M::ButtonPressed(Button::Left))]);
    let up = |p: &mut Page, c: &mut Console| _ = p.events(c, &[iced::Event::Mouse(M::ButtonReleased(Button::Left))]);
    let at = |c: &Console, k: &str| snd(c)["chosen"][k].as_f64().unwrap_or(-1.0);
    // the start, taken a few px beside the line, to a minute; the mouse may leave the wave meanwhile
    to(&mut p, &mut c, x(0.0) - 5.0, y);
    down(&mut p, &mut c);
    to(&mut p, &mut c, x(30.0) - 5.0, y);
    to(&mut p, &mut c, x(60.0) - 5.0, y + 300.0);
    assert!((at(&c, "from") - 60.0).abs() < 0.7, "{}", at(&c, "from"));
    up(&mut p, &mut c);
    // (let go: it does not follow the mouse any more)
    to(&mut p, &mut c, x(200.0), y);
    assert!((at(&c, "from") - 60.0).abs() < 0.7);
    // the end, past the start: a tenth of a second is left
    to(&mut p, &mut c, x(300.0) + 4.0, y);
    down(&mut p, &mut c);
    to(&mut p, &mut c, x(20.0), y);
    up(&mut p, &mut c);
    assert!((at(&c, "to") - at(&c, "from") - 0.1).abs() < 0.002, "{} {}", at(&c, "from"), at(&c, "to"));
    // (both lie there now: the one on the mouse's side is taken)
    to(&mut p, &mut c, x(60.0) + 6.0, y);
    down(&mut p, &mut c);
    to(&mut p, &mut c, x(180.0) + 6.0, y);
    up(&mut p, &mut c);
    assert!((at(&c, "to") - 180.0).abs() < 0.7 && (at(&c, "from") - 60.0).abs() < 0.7);
    let sent = st.posts("/api/sounds/change");
    assert_eq!((sent[0]["from"].as_f64(), sent.last().and_then(|v| v["to"].as_f64())), (Some(at(&c, "from")), Some(at(&c, "to"))));
    // the white line
    to(&mut p, &mut c, x(120.0), y);
    down(&mut p, &mut c);
    up(&mut p, &mut c);
    assert!((snd(&c)["mark"].as_f64().unwrap_or(0.0) - 120.0).abs() < 0.7);
    assert_eq!(st.posts("/api/sounds/change").len(), sent.len());
}

/// The tab in a window with a hand on its mouse and its keys. What is asked of the parts themselves (the list scrolled, a box
/// typed in) is done as the program does it.
struct Desk<'c> {
    p: Page,
    c: &'c mut Console,
    /// whether the last event was taken by a part of the window (else it is a shortcut's)
    taken: bool,
}
use iced::mouse::{Button, Event as M};
impl Desk<'_> {
    fn new(c: &mut Console, w: f32, h: f32) -> Desk<'_> {
        let mut d = Desk { p: Page::new(w, h), c, taken: false };
        (0..3).for_each(|_| _ = d.frame());
        d
    }
    fn event(&mut self, e: iced::Event) -> iced::window::RedrawRequest {
        use iced_runtime::user_interface::{State, UserInterface};
        let mut said = vec![];
        let mut ui = UserInterface::build(self.c.view(), self.p.size, std::mem::take(&mut self.p.cache), &mut self.p.r);
        let (st, taken) = ui.update(&[e], self.p.at, &mut self.p.r, &mut iced::advanced::clipboard::Null, &mut said);
        self.p.cache = ui.into_cache();
        self.taken = taken[0] == iced::event::Status::Captured;
        said.into_iter().for_each(|m| self.act(m));
        match st {
            State::Updated { redraw_request, .. } => redraw_request,
            State::Outdated => iced::window::RedrawRequest::NextFrame,
        }
    }
    fn act(&mut self, m: Message) {
        use iced::advanced::widget::operation::Outcome;
        use iced::futures::{StreamExt, executor::block_on};
        let mut queue = vec![self.c.update(m)];
        while let Some(t) = queue.pop() {
            let Some(mut stream) = iced_runtime::task::into_stream(t) else { continue };
            // (one by one: some wait until what they asked for is done)
            while let Some(a) = block_on(stream.next()) {
                match a {
                    iced_runtime::Action::Output(m) => queue.push(self.c.update(m)),
                    iced_runtime::Action::Widget(mut op) => loop {
                        self.p.look(self.c, op.as_mut());
                        match op.finish() {
                            Outcome::Chain(next) => op = next,
                            _ => break,
                        }
                    },
                    _ => {}
                }
            }
        }
    }
    fn frame(&mut self) -> iced::window::RedrawRequest {
        self.event(iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now())))
    }
    fn to(&mut self, (x, y): (f32, f32)) {
        let position = iced::Point::new(x, y);
        self.p.at = iced::mouse::Cursor::Available(position);
        self.event(iced::Event::Mouse(M::CursorMoved { position }));
        self.frame();
    }
    fn down(&mut self) {
        self.event(iced::Event::Mouse(M::ButtonPressed(Button::Left)));
    }
    fn up(&mut self) {
        self.event(iced::Event::Mouse(M::ButtonReleased(Button::Left)));
        self.frame();
    }
    /// from one place to another in steps, as a hand goes, the button held; not let go
    fn drag(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.to(a);
        self.down();
        (1..=12).for_each(|i| self.to((a.0 + (b.0 - a.0) * i as f32 / 12.0, a.1 + (b.1 - a.1) * i as f32 / 12.0)));
    }
    /// a key, first to the parts of the window, then (not taken) to the shortcuts
    fn key(&mut self, key: Key, text: Option<&str>) {
        let k = iced::keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key: iced::keyboard::key::Physical::Unidentified(iced::keyboard::key::NativeCode::Unidentified),
            location: iced::keyboard::Location::Standard,
            modifiers: Modifiers::empty(),
            text: text.map(Into::into),
            repeat: false,
        };
        self.event(iced::Event::Keyboard(k));
        let taken = self.taken;
        self.act(Message::Key(key, Modifiers::empty(), taken));
    }
    fn typed(&mut self, s: &str) {
        for ch in s.chars().map(String::from) {
            let k = if ch == " " { Key::Named(iced::keyboard::key::Named::Space) } else { Key::Character(ch.as_str().into()) };
            self.key(k, Some(&ch));
        }
    }
    fn names(&self) -> Vec<String> {
        snd(self.c)["names"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
    }
    /// the middle of a tile's lower half (no small button there); `wide`: the tab's own width, less the panel's line
    fn tile(&self, i: usize, wide: f32) -> (f32, f32) {
        let n = ((wide - 24.0 + 10.0) / 210.0).floor();
        let w = (wide - 24.0 - 10.0 * (n - 1.0)) / n;
        (81.0 + 12.0 + (i % n as usize) as f32 * (w + 10.0) + w / 2.0, 105.0 + BOX + 12.0 + (i / n as usize) as f32 * 99.0 + 62.0)
    }
}
/// YouTube's box over the tiles, with its line
const BOX: f32 = 69.0;
/// (1536 px: the tab is 1040 with its line)
const WIDE: f32 = 1038.0;

#[test]
fn a_hand_puts_them_in_order() {
    let _one = alone();
    let list = Arc::new(Mutex::new(state(dozen(), json!([]))));
    let st = stand(server(list, json!({})));
    let mut c = console_with(&st, Arc::new(Files::default()), Box::new(NoBrain));
    view(&mut c, View::Sounds);
    // (two of them play all the while: a hand that moves them stops nothing)
    let playing = json!([plays("s1", 1.0, 0.0, 6.4, true, false), plays("s5", 10.0, 0.0, 300.0, false, false)]);
    event(&mut c, "sounds", state(dozen(), playing.clone()));
    let mut d = Desk::new(&mut c, 1536.0, 807.0);
    let sent = || st.posts("/api/sounds/order");
    let first = d.names();
    // a press that shakes a little is a press
    let at = d.tile(0, WIDE);
    d.to(at);
    d.down();
    d.to((at.0 + 4.0, at.1 - 3.0));
    d.up();
    assert_eq!(st.posts("/api/sounds/press"), [json!({ "id": "s1" })]);
    // the first to the last place: lifted while it goes, there at once when it is let go
    d.drag(at, d.tile(11, WIDE));
    assert_eq!((snd(d.c)["lifted"].as_str(), d.names(), sent().len()), (Some("s1"), first.clone(), 0));
    // (held still: nothing is drawn again)
    d.frame();
    assert_eq!(d.frame(), iced::window::RedrawRequest::Wait);
    d.up();
    let now = d.names();
    assert_eq!((now.last(), &now[..11]), (Some(&first[0]), &first[1..]));
    assert_eq!(sent().last().map(|v| v["ids"][11].clone()), Some(json!("s1")));
    // what the server said before it heard of it does not put it back
    event(d.c, "sounds", state(dozen(), playing.clone()));
    assert_eq!(d.names(), now);
    // and back to the first; the keys follow
    d.drag(d.tile(11, WIDE), d.tile(0, WIDE));
    d.up();
    assert_eq!((d.names(), sent().len()), (first.clone(), 2));
    d.drag(d.tile(4, WIDE), d.tile(1, WIDE));
    d.up();
    assert_eq!(d.names()[..3], [first[0].clone(), first[4].clone(), first[1].clone()]);
    d.key(Key::Character("2".into()), Some("2"));
    assert_eq!(st.posts("/api/sounds/press").last(), Some(&json!({ "id": "s5" })));
    let (n, now) = (sent().len(), d.names());
    // onto its own place; outside the list; Esc, which does nothing more: nothing is sent, all as it was
    let own = d.tile(6, WIDE);
    d.drag(own, (own.0 + 60.0, own.1 - 20.0));
    d.up();
    d.drag(own, (1300.0, 300.0));
    assert_eq!(snd(d.c)["lifted"], "s7");
    d.up();
    d.drag(own, (400.0, 770.0));
    d.up();
    st.clear();
    d.drag(own, d.tile(2, WIDE));
    d.key(Key::Named(iced::keyboard::key::Named::Escape), None);
    assert!(d.taken && snd(d.c)["lifted"].is_null());
    d.up();
    assert_eq!((d.names(), sent().len(), st.requests().len()), (now.clone(), 0, 0), "{:?} (before: {n})", st.requests());
    // one is added and one removed under the hand: it goes before the one it is held over, by name and not by number
    d.drag(d.tile(0, WIDE), d.tile(5, WIDE));
    let mut other: Vec<Value> = d.names().iter().filter_map(|n| dozen().into_iter().find(|x| x["name"] == n.as_str())).collect();
    other.remove(2);
    other.push(sound("new", "Added meanwhile", 5.0));
    event(d.c, "sounds", state(other.clone(), playing.clone()));
    d.frame();
    assert_eq!(snd(d.c)["lifted"], "s1");
    let over = other[6]["name"].as_str().unwrap_or("").to_string();
    d.up();
    let now = d.names();
    assert_eq!((now.len(), now.iter().position(|n| *n == first[0]), &now[6]), (12, Some(5), &over));
    assert_eq!(sent().last().and_then(|v| v["ids"].as_array().map(Vec::len)), Some(12));
    // the one in the hand is removed: the hand is empty
    let n = sent().len();
    d.drag(d.tile(3, WIDE), d.tile(8, WIDE));
    let held = snd(d.c)["lifted"].clone();
    event(d.c, "sounds", state(other.iter().filter(|x| x["id"] != held).cloned().collect(), json!([])));
    d.to(d.tile(9, WIDE));
    d.up();
    assert_eq!((snd(d.c)["lifted"].clone(), sent().len()), (Value::Null, n));
    // and nothing was played or stopped by any of it, nor is anything drawn while nobody drags
    assert!(st.posts("/api/sounds/press").is_empty() && st.posts("/api/sounds/stop").is_empty());
    d.frame();
    assert_eq!(d.frame(), iced::window::RedrawRequest::Wait);
}

/// a long list in a small window, its options open beside it: it scrolls under a hand near its edges
#[test]
fn a_hand_goes_through_a_long_list() {
    let _one = alone();
    let many: Vec<Value> = (1..=20).map(|i| sound(&format!("m{i}"), &format!("Sound {i}"), 10.0)).collect();
    let list = Arc::new(Mutex::new(state(many.clone(), json!([]))));
    let st = stand(server(list, json!({})));
    let mut c = console_with(&st, Arc::new(Files::default()), Box::new(NoBrain));
    view(&mut c, View::Sounds);
    go(&mut c, SndMsg::Options("m3".into()));
    let mut d = Desk::new(&mut c, 1180.0, 600.0);
    // (336 px with its line: one tile beside the other fits no more)
    let (x, y) = d.tile(0, 334.0);
    d.drag((x, y), (x, 462.0));
    let mut frames = 0;
    while frames < 2000 && d.frame() == iced::window::RedrawRequest::NextFrame {
        frames += 1;
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(frames > 20, "{frames}");
    d.up();
    let now = d.names();
    assert_eq!((now.iter().position(|n| n == "Sound 1"), now.len(), st.posts("/api/sounds/order").len()), (Some(19), 20, 1), "{now:?}");
    // back up from there
    d.drag((x, 440.0), (x, 112.0 + BOX));
    frames = 0;
    while frames < 2000 && d.frame() == iced::window::RedrawRequest::NextFrame {
        frames += 1;
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!((20..2000).contains(&frames), "{frames}");
    d.up();
    assert_eq!(d.names()[0], "Sound 1");
    assert_eq!(d.names()[1..], many.iter().skip(1).map(|x| x["name"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>());
}

#[test]
fn a_name_is_typed_on_its_tile() {
    use iced::keyboard::key::Named;
    let _one = alone();
    let list = Arc::new(Mutex::new(state(dozen(), json!([]))));
    let st = stand(server(list, json!({})));
    let mut c = console_with(&st, Arc::new(Files::default()), Box::new(NoBrain));
    view(&mut c, View::Sounds);
    let mut d = Desk::new(&mut c, 1536.0, 807.0);
    let sent = || st.posts("/api/sounds/change");
    // the pencil: beside the options' button, with the mouse over the tile
    let pencil = |d: &Desk, i: usize| {
        let (x, y) = d.tile(i, WIDE);
        (x + 246.0 / 2.0 - 5.0 - 28.0 - 14.0, y - 62.0 + 19.0)
    };
    for (l, i, typed) in [("en", 0, "Bell 2 for Sunday"), ("ar", 5, "جرس الأحد 12 (٣)")] {
        lang(d.c, l);
        st.clear();
        let was = d.names();
        let begin = |d: &mut Desk| {
            let at = d.tile(i, WIDE);
            d.to(at);
            d.to(pencil(d, i));
            d.down();
            d.up();
            assert_eq!(snd(d.c)["naming"].as_str(), Some(was[i].as_str()), "{l}");
        };
        // all of it is chosen: what is typed takes its place; no digit plays anything, no letter is a shortcut
        begin(&mut d);
        d.typed(typed);
        assert_eq!((snd(d.c)["naming"].as_str(), d.names()), (Some(typed), was.clone()));
        d.key(Key::Named(Named::Enter), None);
        assert!(snd(d.c)["naming"].is_null());
        assert_eq!((&d.names()[i], sent().len(), sent()[0]["name"].as_str()), (&typed.to_string(), 1, Some(typed)));
        // Esc: as it was; and nothing is cleared from the screen
        let was = d.names();
        let begin = |d: &mut Desk| {
            let at = d.tile(i, WIDE);
            d.to(at);
            d.to(pencil(d, i));
            d.down();
            d.up();
            assert!(!snd(d.c)["naming"].is_null());
        };
        begin(&mut d);
        d.typed("no");
        d.key(Key::Named(Named::Escape), None);
        assert_eq!((snd(d.c)["naming"].clone(), d.names(), sent().len()), (Value::Null, was.clone(), 1));
        // an empty one changes nothing
        begin(&mut d);
        d.typed(" ");
        d.key(Key::Named(Named::Enter), None);
        assert_eq!((d.names(), sent().len()), (was.clone(), 1));
        // a press on another tile keeps it, and does not play that one; the next press does
        begin(&mut d);
        d.typed("Bell");
        let other = d.tile(2, WIDE);
        d.to(other);
        d.down();
        d.up();
        assert_eq!((snd(d.c)["naming"].clone(), &d.names()[i], sent().len()), (Value::Null, &"Bell".to_string(), 2));
        assert!(st.posts("/api/sounds/press").is_empty());
        d.down();
        d.up();
        assert_eq!(st.posts("/api/sounds/press"), [json!({ "id": "s3" })]);
        let all: Vec<String> = st.requests().into_iter().map(|r| r.1).collect();
        assert_eq!(all, ["/api/sounds/change", "/api/sounds/change", "/api/sounds/press"], "nothing else was done");
    }
    // F2: the one whose options are open, also when it has to be brought into sight; its name in the options follows
    d.key(Key::Named(Named::F2), None);
    assert!(snd(d.c)["naming"].is_null());
    d.act(Message::Sounds(SndMsg::Options("s12".into())));
    d.p.size = iced::Size::new(1180.0, 600.0);
    (0..3).for_each(|_| _ = d.frame());
    d.key(Key::Named(Named::F2), None);
    (0..3).for_each(|_| _ = d.frame());
    d.typed("ليلة هادئة");
    let shown = d.p.draw(d.c);
    // (its box is in the list's sight, with a gold line round it as every box that is typed in)
    let gold = |c: [u8; 4]| c[0].abs_diff(0xd9) < 12 && c[1].abs_diff(0xb2) < 12 && c[2].abs_diff(0x6a) < 12;
    let line = (120..470).filter(|&y| (150..380).filter(|&x| gold(shown.get_pixel(x, y).0)).count() > 150).count();
    assert!(line >= 2, "{line} lines of the box in sight");
    d.key(Key::Named(Named::Enter), None);
    assert_eq!(snd(d.c)["chosen"]["name"], "ليلة هادئة");
}

/// A drag under way and a name being typed, as they are seen: drawn by the card, and by the processor step by step (nothing is
/// left behind where the tile was). The pictures: tests/shots/sounds-drag-<en|ar>.png, sounds-name-<en|ar>.png.
#[test]
fn what_a_hand_sees() {
    let _one = alone();
    let list = Arc::new(Mutex::new(state(dozen(), json!([]))));
    let st = stand(server(list, json!({})));
    let mut c = console_with(&st, Arc::new(Files::default()), Box::new(NoBrain));
    view(&mut c, View::Sounds);
    event(&mut c, "sounds", state(dozen(), json!([plays("s2", 101.0, 41.3, 188.75, true, false)])));
    let shots = root().join("crates").join("console").join("tests").join("shots");
    let _ = std::fs::create_dir_all(&shots);
    let more = std::env::var("ACA_SHOTS").ok().map(PathBuf::from);
    let (pressed, let_go) = (iced::Event::Mouse(M::ButtonPressed(Button::Left)), iced::Event::Mouse(M::ButtonReleased(Button::Left)));
    // the second tile (it plays) on its way to the seventh's place
    let (from, to, pencil) = ((93.0 + 246.0 * 1.5 + 10.0 - 40.0, 180.0 + BOX), (93.0 + 246.0 * 2.5 + 20.0 - 90.0, 272.0 + BOX), (93.0 + 246.0 * 2.0 + 10.0 - 47.0, 136.0 + BOX));
    for l in ["en", "ar"] {
        lang(&mut c, l);
        {
            let mut d = Desk::new(&mut c, 1536.0, 807.0);
            d.drag(from, to);
            let img = d.p.draw(d.c);
            image::DynamicImage::ImageRgba8(img).to_rgb8().save(shots.join(format!("sounds-drag-{l}.png"))).expect("saved");
            d.key(Key::Named(iced::keyboard::key::Named::Escape), None);
            d.up();
            d.to((from.0, from.1));
            d.to(pencil);
            d.down();
            d.up();
            d.typed(if l == "en" { "Quiet music" } else { "موسيقى هادئة" });
            let img = d.p.draw(d.c);
            image::DynamicImage::ImageRgba8(img).to_rgb8().save(shots.join(format!("sounds-name-{l}.png"))).expect("saved");
            d.key(Key::Named(iced::keyboard::key::Named::Escape), None);
        }
        for (scale, name) in [(1.0f32, "100"), (1.5, "150")] {
            let mut win = window::Window::new(iced::Size::new(1536.0, 807.0), scale, aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), aca_ui::theme::theme(), aca_ui::theme::BG);
            let mut cost: Vec<(f32, f32)> = vec![];
            let mut step = |win: &mut window::Window, c: &mut Console, e: &[iced::Event], what: &str| {
                let said = win.frame(c.view(), e);
                let first = (win.drawn * 100.0, win.took.0 + win.took.1);
                said.into_iter().for_each(|m| act(c, m));
                // (what the messages changed is seen in the next frame)
                win.frame(c.view(), &[]).into_iter().for_each(|m| act(c, m));
                if let Some((n, r)) = win.left_behind() {
                    window::save(&win.px, &std::env::temp_dir().join("aca-left-behind.png"));
                    panic!("{l} at {scale}, {what}: {n} points left behind in {r:?}");
                }
                cost.push((first.0 + win.drawn * 100.0, first.1 + win.took.0 + win.took.1));
            };
            step(&mut win, &mut c, &[], "nothing yet");
            step(&mut win, &mut c, &[window::moved(from.0, from.1)], "the mouse over it");
            step(&mut win, &mut c, &[pressed.clone()], "pressed");
            for i in 1..=14 {
                let k = i as f32 / 14.0;
                step(&mut win, &mut c, &[window::moved(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k)], "on its way");
            }
            if let Some(d) = &more {
                std::fs::create_dir_all(d).expect("a folder");
                window::save(&win.px, &d.join(format!("drag-{l}-processor-{name}.png")));
            }
            // out of the list and back in, then put back with Esc
            for p in [(1300.0, 300.0), (300.0, 300.0), (500.0, 780.0), (500.0, 200.0)] {
                step(&mut win, &mut c, &[window::moved(p.0, p.1)], "out and in");
            }
            let esc = iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
            let esc = iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key: esc.clone(), modified_key: esc, physical_key: iced::keyboard::key::Physical::Unidentified(iced::keyboard::key::NativeCode::Unidentified), location: iced::keyboard::Location::Standard, modifiers: Modifiers::empty(), text: None, repeat: false });
            step(&mut win, &mut c, &[esc.clone()], "Esc");
            step(&mut win, &mut c, &[let_go.clone()], "let go");
            // its name: the pencil, a press in the box
            for e in [window::moved(pencil.0, pencil.1), pressed.clone(), let_go.clone(), window::moved(pencil.0 - 60.0, pencil.1 + 9.0), pressed.clone(), let_go.clone()] {
                step(&mut win, &mut c, &[e], "the pencil");
            }
            assert!(!snd(&c)["naming"].is_null());
            if let Some(d) = &more {
                window::save(&win.px, &d.join(format!("name-{l}-processor-{name}.png")));
            }
            step(&mut win, &mut c, &[esc], "Esc");
            println!("{l} at {scale}: of the window drawn again, and how long (%, ms): the mouse over a tile {:.1?}, lifted {:.1?}, on its way {:.1?}, named {:.1?}", cost[1], cost[3], &cost[4..17], &cost[cost.len() - 7..]);
        }
    }
    assert!(st.posts("/api/sounds/order").is_empty() && st.posts("/api/sounds/press").is_empty());
}

/// every state of the tab: what is done to come to it
fn states() -> Vec<(&'static str, fn(&mut Console))> {
    vec![
        ("empty", |c| {
            view(c, View::Sounds);
            event(c, "sounds", state(vec![], json!([])));
        }),
        ("empty-dropping", |c| act(c, Message::Images(ImgMsg::Over(true)))),
        ("sounds", |c| {
            act(c, Message::Images(ImgMsg::Over(false)));
            event(c, "sounds", state(dozen(), json!([plays("s2", 101.0, 41.3, 188.75, true, false), plays("s5", 210.0, 0.0, 300.0, false, false), plays("s8", 1.0, 0.0, 3.1, false, true)])));
        }),
        ("dropping", |c| act(c, Message::Images(ImgMsg::Over(true)))),
        ("youtube", |c| {
            act(c, Message::Images(ImgMsg::Over(false)));
            go(c, SndMsg::Find("sad music for plays".into()));
            event(c, "screen", json!({ "type": "video", "video": { "id": "dQw4w9WgXcQ", "title": "ترنيمة" }, "volume": 80 }));
        }),
        ("options", |c| {
            go(c, SndMsg::Find(String::new()));
            event(c, "screen", json!({ "type": "clear" }));
            go(c, SndMsg::Options("s2".into()));
        }),
    ]
}
/// The windows to try (as they are laid out: the console draws itself smaller in a smaller one)
const WINDOWS: [(f32, f32); 6] = [(1180.0, 600.0), (1180.0, 658.0), (1366.0, 700.0), (1536.0, 807.0), (1920.0, 1010.0), (2560.0, 1370.0)];

/// Nothing hangs out of its box or lies on its neighbour; a frame drawn step by step is what it would be drawn from
/// nothing; and with nothing new no frame is asked for.
#[test]
fn it_holds_in_every_window() {
    let _one = alone();
    let list = Arc::new(Mutex::new(state(vec![], json!([]))));
    let st = stand(server(list, json!({})));
    let mut c = console_with(&st, Arc::new(Files::default()), Box::new(NoBrain));
    let r = fits::renderer();
    let to = std::env::var("ACA_SHOTS").ok().map(PathBuf::from);
    let mut wrong = vec![];
    for l in ["en", "ar"] {
        lang(&mut c, l);
        for (name, f) in states() {
            f(&mut c);
            timers(&mut c);
            for (w, h) in WINDOWS {
                let n = fits::laid_out(&r, c.view(), iced::Size::new(w, h));
                // (what scrolls holds more than its height; what is left out for want of room stands far outside)
                let f = fits::look(&n, &|b| b.height > 60.0, &|_| false);
                wrong.extend(f.wrong.into_iter().filter(|x| !x.contains("-100") && !x.contains("-99")).map(|x| format!("{name}-{l} {w}x{h}: {x}")));
                let mut p = Page::new(w, h);
                if let Some(d) = &to {
                    let img = p.draw(&mut c);
                    std::fs::create_dir_all(d).expect("a folder");
                    image::DynamicImage::ImageRgba8(img).to_rgb8().save(d.join(format!("{name}-{l}-{w}x{h}.png"))).expect("saved");
                } else {
                    (0..3).for_each(|_| _ = p.frame(&mut c));
                }
                assert_eq!(p.frame(&mut c), iced::window::RedrawRequest::Wait, "{name}-{l} {w}x{h}");
            }
            if let Some(n) = [("sounds", "sounds"), ("options", "sounds-options")].iter().find(|x| x.0 == name) {
                let shots = root().join("crates").join("console").join("tests").join("shots");
                let _ = std::fs::create_dir_all(&shots);
                let f = shots.join(format!("{}-{l}.png", n.1));
                image::DynamicImage::ImageRgba8(Page::new(1400.0, 860.0).draw(&mut c)).to_rgb8().save(f).expect("saved");
            }
            for (w, h, scale) in [(1536.0f32, 807.0f32, 1.25f32), (1180.0, 600.0, 1.5)] {
                let mut win = window::Window::new(iced::Size::new(w, h), scale, aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), aca_ui::theme::theme(), aca_ui::theme::BG);
                for i in 0..14 {
                    let at = window::moved(90.0 + (i * 173) as f32 % (w - 420.0), 60.0 + (i * 97) as f32 % (h - 80.0));
                    let said = win.frame(c.view(), &if i == 0 { vec![] } else { vec![at, window::wheel(if i < 9 { 83.0 } else { -121.0 })] });
                    if let Some((n, r)) = win.left_behind() {
                        panic!("{name}-{l} {w}x{h} at {scale}: {n} points left behind in {r:?} after {i} steps");
                    }
                    said.into_iter().for_each(|m| act(&mut c, m));
                }
            }
        }
        go(&mut c, SndMsg::Options("s2".into()));
    }
    assert!(wrong.is_empty(), "{} parts: {:#?}", wrong.len(), &wrong[..wrong.len().min(20)]);
}
