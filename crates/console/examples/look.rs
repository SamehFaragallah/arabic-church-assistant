//! The console driven and drawn with no window (iced's headless renderer), on a server that is running: to compare its
//! look with the old page's on the same server (NOTES.md, "The look"). Real rules (aca-brain) and the display's own
//! previews are behind it, as in the program.
//!
//!   look --server http://127.0.0.1:5360 --ctl 5361 --shots <folder> [--size 1536x821] [--processor]
//!
//! Commands on 127.0.0.1:<ctl> (HTTP GET, one at a time; x, y as iced lays the window out):
//!   /click?x=&y=[&mods=shift]   /press /release /move   /wheel?x=&y=&d=-1   /key?k=enter[&mods=ctrl]   /type?t=
//!   /snap?name=[&crop=x,y,w,h][&scale=1.5]   /size?w=&h=   /wait?ms=   /event?name=&data=   /ask[?listening=1]   /probe   /quit
//!   /do?what=&a=[&b=]   a part's own message (`by_hand`), for a state that does not hang on where its button is
//!   /sweep?name=&scales=1,1.25,1.5   the window at each scale, made as small as at 100 %: <name>@125.png …
/// (shown.rs puts the display live over the preview while a video plays: Windows' doing, nothing here)
mod live {
    #[derive(Default)]
    pub struct Spot;
    pub fn preview<'a, M: 'a>(content: impl Into<iced::Element<'a, M>>, _: &std::rc::Rc<Spot>) -> iced::Element<'a, M> {
        content.into()
    }
}
#[path = "../../shell/src/shown.rs"]
#[allow(dead_code)]
mod shown;

use aca_client::{Client, Event};
use aca_console::{BibleMsg, Console, DisplayInfo, FrameMsg, GsMsg, ImgMsg, LiveMsg, LyMsg, Menu, Message, ScreenMsg, Shell, VidMsg, VidScope, View};
use iced::advanced::renderer::{self, Headless};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Font, Pixels, Point, Size, mouse, window};
use iced_runtime::user_interface::{Cache, UserInterface};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Two screens, and a made-up picture for each YouTube video (tools: the same as the old page is given)
struct Desk;
impl Shell for Desk {
    fn displays(&self) -> Vec<DisplayInfo> {
        vec![
            DisplayInfo { id: 1, number: 1, label: "Main".into(), width: 2560, height: 1440, primary: true, console: true, display: false },
            DisplayInfo { id: 2, number: 2, label: "Second".into(), width: 1920, height: 1080, primary: false, console: false, display: true },
        ]
    }
    fn display_open(&self) -> bool {
        std::env::var_os("LOOK_CLOSED").is_none()
    }
    fn screen_mode(&self, _m: &str) -> bool {
        false
    }
    fn video_thumb(&self, id: &str) -> Option<Vec<u8>> {
        let h = id.bytes().fold(0x811c9dc5u32, |a, b| (a ^ b as u32).wrapping_mul(0x01000193));
        let (r, g, b) = ((h & 0x7f) + 40, ((h >> 11) & 0x7f) + 40, ((h >> 22) & 0x7f) + 60);
        let img = image::RgbImage::from_fn(320, 180, |x, y| if (x / 40 + y / 30) % 2 == 0 { image::Rgb([r as u8, g as u8, b as u8]) } else { image::Rgb([(r / 2) as u8, (g / 2) as u8, (b / 2) as u8]) });
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(out.into_inner())
    }
}

struct Look {
    c: Console,
    r: iced::Renderer,
    cache: Cache,
    size: Size,
    at: Point,
    mods: Modifiers,
    tx: Sender<iced_runtime::Action<Message>>,
    rx: Receiver<iced_runtime::Action<Message>>,
    clip: String,
}
struct Clip<'a>(&'a mut String);
impl iced::advanced::Clipboard for Clip<'_> {
    fn read(&self, _k: iced::advanced::clipboard::Kind) -> Option<String> {
        Some(self.0.clone())
    }
    fn write(&mut self, _k: iced::advanced::clipboard::Kind, s: String) {
        *self.0 = s;
    }
}

impl Look {
    fn run(&self, t: iced::Task<Message>) {
        let Some(s) = iced_runtime::task::into_stream(t) else { return };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            for a in iced::futures::executor::block_on_stream(s) {
                if tx.send(a).is_err() {
                    break;
                }
            }
        });
    }
    fn msg(&mut self, m: Message) {
        let t = self.c.update(m);
        self.run(t);
    }
    fn actions(&mut self) {
        while let Ok(a) = self.rx.try_recv() {
            match a {
                iced_runtime::Action::Output(m) => self.msg(m),
                iced_runtime::Action::Widget(mut op) => {
                    let mut ui = UserInterface::build(self.c.view(), self.size, std::mem::take(&mut self.cache), &mut self.r);
                    let mut next: Option<Box<dyn iced::advanced::widget::Operation>> = None;
                    ui.operate(&self.r, op.as_mut());
                    if let iced::advanced::widget::operation::Outcome::Chain(n) = op.finish() {
                        next = Some(n);
                    }
                    while let Some(mut n) = next.take() {
                        ui.operate(&self.r, n.as_mut());
                        if let iced::advanced::widget::operation::Outcome::Chain(x) = n.finish() {
                            next = Some(x);
                        }
                    }
                    self.cache = ui.into_cache();
                }
                _ => {}
            }
        }
    }
    /// events to the widgets, then what they said to the console
    fn events(&mut self, evs: &[iced::Event]) -> Vec<iced::event::Status> {
        let mut out = Vec::new();
        let mut msgs = Vec::new();
        for e in evs {
            let mut ui = UserInterface::build(self.c.view(), self.size, std::mem::take(&mut self.cache), &mut self.r);
            let (_, st) = ui.update(std::slice::from_ref(e), mouse::Cursor::Available(self.at), &mut self.r, &mut Clip(&mut self.clip), &mut msgs);
            self.cache = ui.into_cache();
            out.extend(st);
            for m in msgs.drain(..) {
                self.msg(m);
            }
            self.actions();
        }
        out
    }
    fn key(&mut self, key: Key, text: Option<String>) {
        let ev = iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: self.mods,
            text: text.map(Into::into),
            repeat: false,
        });
        let st = self.events(&[ev]);
        let taken = st.iter().any(|s| *s == iced::event::Status::Captured);
        self.msg(Message::Key(key, self.mods, taken));
        self.actions();
    }
    fn snap(&mut self, scale: f32) -> image::RgbaImage {
        let now = Instant::now();
        // (the widgets take their look, hovered or not, when a frame is asked for; the parts that measure settle first)
        for _ in 0..3 {
            self.events(&[iced::Event::Window(window::Event::RedrawRequested(now))]);
        }
        let mut ui = UserInterface::build(self.c.view(), self.size, std::mem::take(&mut self.cache), &mut self.r);
        let mut msgs = Vec::new();
        ui.update(&[iced::Event::Window(window::Event::RedrawRequested(now))], mouse::Cursor::Available(self.at), &mut self.r, &mut Clip(&mut self.clip), &mut msgs);
        ui.draw(&mut self.r, &aca_ui::theme::theme(), &renderer::Style { text_color: aca_ui::theme::TEXT }, mouse::Cursor::Available(self.at));
        let (w, h) = ((self.size.width * scale).round() as u32, (self.size.height * scale).round() as u32);
        let px = self.r.screenshot(Size::new(w, h), scale, aca_ui::theme::BG);
        self.cache = ui.into_cache();
        image::RgbaImage::from_raw(w, h, px).unwrap_or_default()
    }
}

/// what `/do` can ask for
fn by_hand(what: &str, a: &str, b: &str) -> Vec<Message> {
    let n = |s: &str| s.parse::<i64>().unwrap_or(0);
    match what {
        "view" => View::from_name(a).map(|v| Message::Frame(FrameMsg::View(v))).into_iter().collect(),
        "menu" => vec![Message::Frame(FrameMsg::MenuToggle(match a {
            "input" => Menu::Input,
            "auto" => Menu::Auto,
            _ => Menu::Display,
        }))],
        "close" => vec![Message::Frame(FrameMsg::MenusClose), Message::Search(GsMsg::Close), Message::Frame(FrameMsg::Confirm(false)), Message::Frame(FrameMsg::Quit(false))],
        "book" => vec![Message::Bible(BibleMsg::Book(n(a) as u8))],
        "chapter" => vec![Message::Bible(BibleMsg::Chapter(n(a)))],
        "home" => vec![Message::Bible(BibleMsg::Home)],
        "lyrics" => vec![Message::Lyrics(LyMsg::Search(a.into()))],
        "song" => vec![Message::Lyrics(LyMsg::Choose(n(a) as usize, n(b)))],
        "slide" => vec![Message::Lyrics(LyMsg::Slide(n(a) as usize))],
        "scope" => vec![Message::Videos(VidMsg::Scope(match a {
            "lists" => VidScope::Lists,
            "db" => VidScope::Db,
            _ => VidScope::Yt,
        }))],
        "videos" => vec![Message::Videos(VidMsg::Input(a.into())), Message::Videos(VidMsg::Go)],
        "lists" => vec![Message::Videos(VidMsg::Lists)],
        "remove-list" => vec![Message::Videos(VidMsg::Remove(a.into(), b.into()))],
        "pick" => vec![Message::Images(ImgMsg::Pick(a.into()))],
        "part" => vec![Message::Images(ImgMsg::Part)],
        "search" => vec![Message::Search(GsMsg::Input(a.into()))],
        "sect" => vec![Message::Screen(ScreenMsg::Sect(n(a) as usize))],
        "say" => vec![Message::Live(LiveMsg::Sim(a.into())), Message::Live(LiveMsg::SimSend)],
        "find" => vec![Message::Live(LiveMsg::Search(a.into())), Message::Live(LiveMsg::SearchSend)],
        "found" => vec![Message::Live(LiveMsg::SearchClose), Message::Live(LiveMsg::Search(String::new()))],
        _ => vec![],
    }
}

fn query(u: &str) -> (String, HashMap<String, String>) {
    let (p, q) = u.split_once('?').unwrap_or((u, ""));
    let dec = |s: &str| {
        let b = s.replace('+', " ").into_bytes();
        let (mut o, mut i) = (Vec::new(), 0);
        while i < b.len() {
            if b[i] == b'%' && i + 2 < b.len() {
                if let Ok(x) = u8::from_str_radix(&String::from_utf8_lossy(&b[i + 1..i + 3]), 16) {
                    o.push(x);
                    i += 3;
                    continue;
                }
            }
            o.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&o).to_string()
    };
    (p.to_string(), q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), dec(v))).collect())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let server = arg("--server").unwrap_or_else(|| "http://127.0.0.1:5360".into());
    let ctl: u16 = arg("--ctl").and_then(|s| s.parse().ok()).unwrap_or(5361);
    let shots = PathBuf::from(arg("--shots").unwrap_or_else(|| ".".into()));
    let size = arg("--size").and_then(|s| s.split_once('x').and_then(|(w, h)| Some(Size::new(w.parse().ok()?, h.parse().ok()?)))).unwrap_or(Size::new(1536.0, 821.0));
    let backend = args.iter().any(|a| a == "--processor").then_some("tiny-skia");
    aca_ui::fonts::load().expect("fonts");
    let r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(13.0), backend)).expect("a renderer");
    let client = Client::new(&server);
    let desk: Arc<Desk> = Arc::new(Desk);
    let brain = aca_brain::AutoBrain::new(Some(Arc::new(client.clone())));
    let mut c = Console::new(client.clone(), desk.clone(), Box::new(brain));
    let d2 = desk.clone();
    let images = arg("--images").map(PathBuf::from);
    c.set_preview(Box::new(shown::ConsolePreview::new(images, Default::default(), None).with_thumbs(Arc::new(move |id: &str| d2.video_thumb(id)), || {})));
    let (tx, rx) = channel();
    let start = c.start();
    let mut l = Look { c, r, cache: Cache::default(), size, at: Point::new(-10.0, -10.0), mods: Modifiers::empty(), tx, rx, clip: String::new() };
    l.run(start);
    let ev: Receiver<Event> = client.events();
    let http = tiny_http::Server::http(("127.0.0.1", ctl)).expect("the control port");
    let (mut tick, mut brain_tick) = (Instant::now(), Instant::now());
    let mut until = Instant::now();
    let mut waiting: Option<tiny_http::Request> = None;
    l.msg(Message::DisplayState(l_open()));
    loop {
        while let Ok(e) = ev.try_recv() {
            l.msg(Message::Event(e));
        }
        l.actions();
        let now = Instant::now();
        if now >= tick {
            l.msg(Message::Tick(now));
            tick = now + Duration::from_millis(100);
        }
        if now >= brain_tick {
            l.msg(Message::BrainTick(now));
            brain_tick = now + Duration::from_millis(250);
        }
        if let Some(q) = waiting.take() {
            if now < until {
                waiting = Some(q);
                std::thread::sleep(Duration::from_millis(4));
                continue;
            }
            let _ = q.respond(tiny_http::Response::from_string("ok"));
        }
        let Ok(Some(q)) = http.recv_timeout(Duration::from_millis(5)) else { continue };
        let (p, a) = query(q.url());
        let f = |k: &str| a.get(k).and_then(|v| v.parse::<f32>().ok());
        if let (Some(x), Some(y)) = (f("x"), f("y")) {
            l.at = Point::new(x, y);
            l.events(&[iced::Event::Mouse(mouse::Event::CursorMoved { position: l.at })]);
        }
        let m = a.get("mods").map(String::as_str).unwrap_or("");
        let mods = if m.contains("shift") { Modifiers::SHIFT } else { Modifiers::empty() } | if m.contains("ctrl") { Modifiers::CTRL } else { Modifiers::empty() };
        if mods != l.mods {
            l.mods = mods;
            l.events(&[iced::Event::Keyboard(keyboard::Event::ModifiersChanged(mods))]);
            l.msg(Message::Modifiers(mods));
        }
        let mut ans = String::from("ok");
        let left = |down: bool| iced::Event::Mouse(if down { mouse::Event::ButtonPressed(mouse::Button::Left) } else { mouse::Event::ButtonReleased(mouse::Button::Left) });
        match p.as_str() {
            "/click" => {
                l.events(&[left(true), left(false)]);
            }
            "/press" => {
                l.events(&[left(true)]);
            }
            "/release" => {
                l.events(&[left(false)]);
            }
            "/wheel" => {
                l.events(&[iced::Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { x: 0.0, y: f("d").unwrap_or(-1.0) } })]);
            }
            "/key" => {
                let k = a.get("k").cloned().unwrap_or_default();
                let key: Key = match k.as_str() {
                    "enter" => Key::Named(Named::Enter),
                    "esc" => Key::Named(Named::Escape),
                    "backspace" => Key::Named(Named::Backspace),
                    "tab" => Key::Named(Named::Tab),
                    "left" => Key::Named(Named::ArrowLeft),
                    "right" => Key::Named(Named::ArrowRight),
                    "up" => Key::Named(Named::ArrowUp),
                    "down" => Key::Named(Named::ArrowDown),
                    "delete" => Key::Named(Named::Delete),
                    x => Key::Character(x.into()),
                };
                let text = match &key {
                    Key::Character(c) if !l.mods.control() => Some(c.to_string()),
                    _ => None,
                };
                l.key(key, text);
            }
            "/type" => {
                for ch in a.get("t").cloned().unwrap_or_default().chars() {
                    l.key(Key::Character(ch.to_string().into()), Some(ch.to_string()));
                }
            }
            "/do" => {
                let g = |k: &str| a.get(k).cloned().unwrap_or_default();
                for m in by_hand(&g("what"), &g("a"), &g("b")) {
                    l.msg(m);
                }
                l.actions();
            }
            "/sweep" => {
                let name = a.get("name").cloned().unwrap_or_else(|| "sweep".into());
                for s in a.get("scales").map(String::as_str).unwrap_or("1").split(',').filter_map(|s| s.parse::<f32>().ok()) {
                    let img = image::DynamicImage::ImageRgba8(l.snap(s)).to_rgb8();
                    let small = if s == 1.0 { img } else { image::imageops::resize(&img, l.size.width.round() as u32, l.size.height.round() as u32, image::imageops::FilterType::Triangle) };
                    let _ = small.save(shots.join(format!("{name}@{}.png", (s * 100.0).round())));
                }
            }
            "/size" => {
                l.size = Size::new(f("w").unwrap_or(1536.0), f("h").unwrap_or(821.0));
            }
            "/wait" => {
                until = Instant::now() + Duration::from_millis(f("ms").unwrap_or(200.0) as u64);
                waiting = Some(q);
                continue;
            }
            "/probe" => ans = l.c.probe().to_string(),
            // an event as the server would send it; the window's close button pressed
            "/event" => {
                let data = a.get("data").and_then(|d| serde_json::from_str(d).ok()).unwrap_or(serde_json::Value::Null);
                l.msg(Message::Event(Event { name: a.get("name").cloned().unwrap_or_default(), data }));
            }
            "/ask" => l.msg(Message::AskQuit(a.contains_key("listening"))),
            "/snap" => {
                let img = l.snap(f("scale").unwrap_or(1.0));
                let img = match a.get("crop").map(|c| c.split(',').filter_map(|n| n.parse::<u32>().ok()).collect::<Vec<_>>()) {
                    Some(v) if v.len() == 4 => image::imageops::crop_imm(&img, v[0], v[1], v[2], v[3]).to_image(),
                    _ => img,
                };
                let out = shots.join(format!("{}.png", a.get("name").cloned().unwrap_or_else(|| "snap".into())));
                ans = match image::DynamicImage::ImageRgba8(img).to_rgb8().save(&out) {
                    Ok(()) => json!({ "saved": out, "by": l.r.name() }).to_string(),
                    Err(e) => e.to_string(),
                };
            }
            "/quit" => {
                let _ = q.respond(tiny_http::Response::from_string("bye"));
                return;
            }
            _ => ans = "?".into(),
        }
        let _ = q.respond(tiny_http::Response::from_string(ans));
    }
}

fn l_open() -> bool {
    std::env::var_os("LOOK_CLOSED").is_none()
}
