//! Images: pictures to show (data\images), added by choosing, dropping or pasting them, shown whole or zoomed in on a
//! part; the frame over the chosen picture is what the projector shows (16:9). The viewer's QR code is a tile among them,
//! and a QR code beside the drop zone opens a page on a phone that adds pictures (web/add.html). app.js 1810-1858
//! (loadImages, setImages, renderImages, pickImage, deleteImage, selectImage), 1886-1948 (linkTiles), 1949-2096 (imgRegion,
//! fitFraming, drawFrame, cropImage, sendImage, liveImage, changeShown, zoomShown, panShown, addImages, wireImages);
//! index.html 298-350. The picture's pixels come from /images/<name>, decoded here (`aca_picture`: upright, and turned).
use crate::model::{s, truthy};
use crate::screen::PickOpt;
use crate::ui::*;
use crate::{Console, Framing, Message, Timer, View};
use aca_ui::i18n::{is_rtl, t};
use aca_ui::theme::{self as th, Btn};
use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell};
use iced::widget::{Space, button, column, container, image, responsive, row, stack};
use iced::{Alignment, Color, ContentFit, Event, Length, Padding, Rectangle, Renderer, Size, Task, Theme, mouse};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// the chosen picture: its size as it is shown (turned), for the screen and for Crop
pub(crate) struct Pic {
    pub name: String,
    /// quarter turns clockwise
    pub turn: u8,
    pub w: u32,
    pub h: u32,
    /// the copy the stage draws (turned), and its size: as many pixels as it is shown in (ImgMsg::Sharpen)
    pub handle: image::Handle,
    pub made: (u32, u32),
    /// kept drawable, so that a new copy takes its place without a blank frame
    pub _held: Option<iced_runtime::image::Allocation>,
    /// its own pixels, not turned
    pub rgba: Arc<::image::RgbaImage>,
}
/// The picture as it is shown: a copy, turned, of at most `room` pixels, and its size.
fn copy_for(rgba: &::image::RgbaImage, turn: u8, room: (u32, u32)) -> ((u32, u32), image::Handle) {
    let (w, h) = (rgba.width().max(1), rgba.height().max(1));
    let room = if turn % 2 == 1 { (room.1, room.0) } else { room };
    let k = (room.0 as f64 / w as f64).min(room.1 as f64 / h as f64).min(1.0);
    let made = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
    let px = if made == (w, h) { rgba.clone() } else { ::image::imageops::resize(rgba, made.0, made.1, ::image::imageops::FilterType::CatmullRom) };
    let px = aca_picture::turned(px, turn);
    ((px.width(), px.height()), image::Handle::from_rgba(px.width(), px.height(), px.into_raw()))
}
/// A copy turned by so many quarter turns more.
fn turned_copy(h: &image::Handle, by: u8) -> image::Handle {
    match h {
        image::Handle::Rgba { width, height, pixels, .. } => match ::image::RgbaImage::from_raw(*width, *height, pixels.to_vec()) {
            Some(px) => {
                let px = aca_picture::turned(px, by);
                image::Handle::from_rgba(px.width(), px.height(), px.into_raw())
            }
            None => h.clone(),
        },
        _ => h.clone(),
    }
}
/// how a picture of the list was turned
fn turn_of(i: &Value) -> u8 {
    i.get("turn").and_then(Value::as_u64).map_or(0, |t| (t % 4) as u8)
}
/// how what the tunnel says while Cloudflare takes its time begins (aca_net::tunnel::SLOW)
pub(crate) const SLOW: &str = "Cloudflare is slow";
/// the link that opens the page adding pictures from a phone (/api/pictures/link)
pub(crate) struct PhoneAdd {
    state: String,
    message: String,
    /// its address from any network while the temporary tunnel is open, and the one on this network ("": none)
    url: String,
    lan: String,
    /// when its code was put on the screen (ms; none: not yet)
    shown: Option<f64>,
}
impl PhoneAdd {
    /// the address in the QR code: none while the tunnel is being opened; when that takes long, the one on this network until then
    fn code(&self) -> &str {
        match self.state.as_str() {
            "on" => &self.url,
            "error" => &self.lan,
            _ if self.slow() => &self.lan,
            _ => "",
        }
    }
    fn slow(&self) -> bool {
        self.state == "starting" && self.message.starts_with(SLOW)
    }
}

#[derive(Default)]
pub(crate) struct ImgUi {
    /// the pictures on this PC (/api/images: [{ name, … }])
    pub list: Vec<Value>,
    pub sel: Option<String>,
    pub dragging: bool,
    /// the framing of the chosen picture (img): zoom, x, y
    pub frame: (f64, f64, f64),
    /// a part just cropped: marked in the list for a moment
    pub fresh: Option<String>,
    pub pic: Option<Pic>,
    /// how many of the screen's pixels the stage has for a picture (known once one was drawn), and a copy being made for it
    pub room: Option<(u32, u32)>,
    pub making: bool,
    /// how the chosen picture is to be turned (its copy follows a moment later: `Pic::turn`)
    pub turn: u8,
    /// the tiles' pictures, each with how it was turned; those asked for, and how many are being made
    pub thumbs: HashMap<String, (u8, image::Handle)>,
    pub asked: HashSet<String>,
    pub thumbing: usize,
    pub crop_busy: bool,
    /// liveImage: when the server was last sent the frame, whether that is still on its way, and whether the frame moved since
    pub live_at: Option<Instant>,
    pub sending: bool,
    pub unsent: bool,
    /// when it was moved, zoomed or turned here last, and how the program's own display is to show it (`Console::take_framing`)
    pub moved_at: Option<Instant>,
    pub led: Option<Framing>,
    /// the phones' link, and its code made larger
    pub phone: Option<PhoneAdd>,
    pub phone_big: bool,
    /// a drag of the frame: where it started (the cursor, the framing)
    pub drag_from: Option<(f32, f32, f64, f64)>,
    /// files being dragged over the window
    pub over: bool,
}

#[derive(Debug, Clone)]
pub enum ImgMsg {
    /// /api/images, and a picture to choose once it is in
    List(Option<Vec<Value>>, Option<String>),
    Pick(String),
    Delete(String),
    DeleteYes(String),
    /// Upload / the drop zone: files chosen
    Upload,
    Files(Vec<PathBuf>),
    /// what adding gave: (name, its answer) for each, and whether any was a picture
    Added(Vec<(String, Result<Value, String>)>),
    Loaded(String, u8, Option<(Arc<::image::RgbaImage>, (u32, u32), image::Handle)>),
    /// the stage shows the picture in another number of pixels than its copy has (the room it has): a copy for it, made aside
    Sharpen((u32, u32)),
    Sharp(String, u8, (u32, u32), image::Handle),
    Held(String, u8, (u32, u32), image::Handle, Option<iced_runtime::image::Allocation>),
    /// Rotate: a quarter turn clockwise; its copy turned, and ready to be drawn
    Turn,
    TurnMade(String, u8, image::Handle),
    Turned(String, u8, image::Handle, Option<iced_runtime::image::Allocation>),
    Thumb(String, u8, Option<(u32, u32, Vec<u8>)>),
    Zoom(f32),
    ZoomDone,
    ZoomIn,
    ZoomOut,
    Whole,
    Part,
    Show,
    /// the server has the frame (or what went wrong)
    Sent(Option<String>),
    Crop,
    Cropped(String, Result<Value, String>),
    /// the stage: the wheel, a drag of the frame (the cursor's place in the stage, and the picture's scale k)
    Wheel(f32),
    DragStart(f32, f32),
    Drag(f32, f32, f32),
    DragEnd,
    Over(bool),
    PhoneBig,
    PhoneAgain,
    PhoneLink(Value),
    /// what people see on the page (the setting `picturesSeen`)
    Seen(String),
    LinkShow(String),
    Failed(String),
}

/// the part of a picture (in its own pixels) that the projector shows at a zoom: the whole of it at zoom 1
pub fn img_region(zoom: f64, iw: f64, ih: f64) -> (f64, f64) {
    let fit = (1920.0 / iw).min(1080.0 / ih);
    ((1920.0 / (fit * zoom)).min(iw), (1080.0 / (fit * zoom)).min(ih))
}
/// the middle of what shows is kept where the picture still fills the screen around it
pub fn fit_framing(f: (f64, f64, f64), iw: f64, ih: f64) -> (f64, f64, f64) {
    let z = if f.0.is_finite() && f.0 != 0.0 { f.0 } else { 1.0 };
    let zoom = z.min(6.0).max(1.0);
    let (vw, vh) = img_region(zoom, iw, ih);
    let at = |c: f64, v: f64, size: f64| if v >= size { 0.5 } else { (v / 2.0 / size).max((1.0 - v / 2.0 / size).min(c)) };
    (zoom, at(f.1, vw, iw), at(f.2, vh, ih))
}
/// a file a picture: by its type or its name
fn is_picture(p: &std::path::Path) -> bool {
    let n = p.to_string_lossy().to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"].iter().any(|e| n.ends_with(e))
}
fn content_type(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.ends_with(".png") {
        "image/png"
    } else if n.ends_with(".jpg") || n.ends_with(".jpeg") {
        "image/jpeg"
    } else if n.ends_with(".gif") {
        "image/gif"
    } else if n.ends_with(".webp") {
        "image/webp"
    } else if n.ends_with(".bmp") {
        "image/bmp"
    } else {
        "application/octet-stream"
    }
}
/// a cropped part's name: «name (crop).jpg» (a part of a part keeps one «(crop)»)
pub fn crop_name(from: &str, jpg: bool) -> String {
    let stem = match from.rfind('.') {
        Some(i) if !from[i + 1..].is_empty() => &from[..i],
        _ => from,
    };
    let re = regex::Regex::new(r" \(crop\)( \(\d+\))?$").expect("regex");
    format!("{} (crop){}", re.replace(stem, ""), if jpg { ".jpg" } else { ".png" })
}

impl Console {
    // ------------------------------------------------------------------ the list (loadImages, setImages)
    pub(crate) fn load_images(&mut self) -> Task<Message> {
        self.load_images_then(None)
    }
    fn load_images_then(&mut self, then: Option<String>) -> Task<Message> {
        self.get("/api/images", move |r| match r {
            Ok(v) => Message::Images(ImgMsg::List(v.get("images").and_then(Value::as_array).cloned(), then)),
            // (the list stays as it was)
            Err(_) => Message::Images(ImgMsg::List(None, then)),
        })
    }
    pub(crate) fn set_images(&mut self, list: Option<&Value>) -> Task<Message> {
        self.img.list = list.and_then(Value::as_array).cloned().unwrap_or_default();
        let there: HashMap<&str, u8> = self.img.list.iter().map(|i| (s(i, "name"), turn_of(i))).collect();
        // (one that is gone: another file may come by its name)
        self.img.asked.retain(|n| there.contains_key(n.as_str()));
        self.img.thumbs.retain(|n, _| there.contains_key(n.as_str()));
        let turned = self.img.sel.as_deref().map(|n| there.get(n).copied());
        self.turn_thumbs();
        match turned {
            Some(None) => self.select_image(None),
            // (turned in another window; not while it is being turned here: the server is a step behind then)
            Some(Some(t)) if t != self.img.turn && !self.moved_here() => self.turn_to(t),
            _ => Task::none(),
        }
    }
    /// moved, zoomed or turned here a moment ago: what the server says of it is a step behind
    pub(crate) fn moved_here(&self) -> bool {
        self.img.moved_at.is_some_and(|t| t.elapsed().as_millis() < 600)
    }
    /// The pictures of the list's tiles, made small off the thread: two at a time, and once the tab is open (a phone's
    /// photograph takes 50 MB while it is read, and there may be hundreds).
    pub(crate) fn img_thumbs(&mut self) -> Task<Message> {
        let mut t = Vec::new();
        while self.view == View::Images && self.img.thumbing < 2 {
            let Some((n, turn)) = self.img.list.iter().map(|i| (s(i, "name"), turn_of(i))).find(|(n, _)| !n.is_empty() && !self.img.asked.contains(*n)) else { break };
            let n = n.to_string();
            self.img.asked.insert(n.clone());
            self.img.thumbing += 1;
            let (c, side) = (self.client.clone(), (320.0 * self.px.clamp(1.0, 2.0)).round() as u32);
            t.push(crate::net::bg(move || {
                let px = c.get_bytes(&format!("/images/{}", crate::net::enc(&n))).ok().and_then(|b| aca_picture::from_bytes(&b, turn, Some((side, side))));
                Message::Images(ImgMsg::Thumb(n, turn, px.map(|i| (i.width(), i.height(), i.into_raw()))))
            }));
        }
        Task::batch(t)
    }
    /// the tiles' pictures as their pictures are turned now
    fn turn_thumbs(&mut self) {
        for i in &self.img.list {
            if let Some(t) = self.img.thumbs.get_mut(s(i, "name")).filter(|t| t.0 != turn_of(i)) {
                *t = (turn_of(i), turned_copy(&t.1, (turn_of(i) + 4 - t.0) % 4));
            }
        }
    }
    /// selectImage: the picture chosen, framed as it is on the screen if it is up there, else whole
    fn select_image(&mut self, name: Option<String>) -> Task<Message> {
        self.img.sel = name.clone();
        let turn = self.img.list.iter().find(|i| Some(s(i, "name")) == name.as_deref()).map_or(0, turn_of);
        self.img.turn = turn;
        let up = self.scr.img_on.as_ref().filter(|o| Some(&o.name) == name.as_ref()).map(|o| (o.zoom, o.x, o.y));
        self.img.frame = up.unwrap_or((1.0, 0.5, 0.5));
        self.img.pic = None;
        let Some(n) = name else { return Task::none() };
        // (640: until the stage has said how many it has. More drew nothing in the tests' pictures, which have no window)
        let (c, room) = (self.client.clone(), self.img.room.unwrap_or((640, 640)));
        crate::net::bg(move || {
            let px = c.get_bytes(&format!("/images/{}", crate::net::enc(&n))).ok().and_then(|b| aca_picture::from_bytes(&b, 0, None)).map(|i| {
                let (made, handle) = copy_for(&i, turn, room);
                (Arc::new(i), made, handle)
            });
            Message::Images(ImgMsg::Loaded(n, turn, px))
        })
    }
    /// The chosen picture turned so far: its copy aside, and once that can be drawn, the frame, the tile and the screen with
    /// it (`ImgMsg::Turned`).
    fn turn_to(&mut self, turn: u8) -> Task<Message> {
        self.img.turn = turn;
        let Some(p) = self.img.pic.as_ref().filter(|p| p.turn != turn) else { return Task::none() };
        let (name, h, by) = (p.name.clone(), p.handle.clone(), (turn + 4 - p.turn) % 4);
        crate::net::bg(move || Message::Images(ImgMsg::TurnMade(name, turn, turned_copy(&h, by))))
    }
    fn turned(&mut self, name: String, turn: u8, handle: image::Handle, held: Option<iced_runtime::image::Allocation>) -> Task<Message> {
        // (pressed again meanwhile, or another picture chosen: what comes next counts)
        let Some(p) = self.img.pic.as_mut().filter(|p| p.name == name && p.turn != turn && self.img.turn == turn) else { return Task::none() };
        let by = (turn + 4 - p.turn) % 4;
        (p.turn, p.handle, p._held) = (turn, handle, held);
        if by % 2 == 1 {
            (p.w, p.h, p.made) = (p.h, p.w, (p.made.1, p.made.0));
        }
        // (the same part of the picture shows)
        let (z, x, y) = self.img.frame;
        self.img.frame = match by {
            1 => (z, 1.0 - y, x),
            2 => (z, 1.0 - x, 1.0 - y),
            _ => (z, y, 1.0 - x),
        };
        self.fit_frame();
        let Some(i) = self.img.list.iter_mut().find(|i| s(i, "name") == name).filter(|i| turn_of(i) != turn) else { return Task::none() };
        i["turn"] = json!(turn);
        self.turn_thumbs();
        self.lead(false);
        let (zoom, x, y) = self.img.frame;
        self.post("/api/images/turn", json!({ "name": name, "turn": turn, "zoom": zoom, "x": x, "y": y }), |r| match r {
            Err(e) => Message::Images(ImgMsg::Failed(e)),
            Ok(_) => Message::Noop,
        })
    }
    /// drawFrame's part that is not drawing: the framing kept where the picture fills the screen
    pub(crate) fn fit_frame(&mut self) {
        if let Some(p) = &self.img.pic {
            self.img.frame = fit_framing(self.img.frame, p.w as f64, p.h as f64);
        }
    }
    fn whole(&self) -> bool {
        self.img.frame.0 <= 1.001
    }
    /// A picture on the screen, framed so. `moved`: it is there already (see `framed`).
    pub(crate) fn send_image(&self, name: &str, f: (f64, f64, f64), moved: bool) -> Task<Message> {
        self.post("/api/image", framed(name, f, moved), |r| match r {
            Err(e) => Message::Images(ImgMsg::Failed(e)),
            Ok(_) => Message::Noop,
        })
    }
    /// The chosen picture, if it is on the screen, is there as it is framed here: at once on the program's own display and
    /// in the preview (`held`: a hand moves it). False: it is not up.
    fn lead(&mut self, held: bool) -> bool {
        self.img.moved_at = Some(Instant::now());
        let (Some(p), Some(on)) = (&self.img.pic, &self.scr.img_on) else { return false };
        if on.name != p.name || self.img.sel.as_ref() != Some(&p.name) {
            return false;
        }
        let (zoom, x, y) = self.img.frame;
        let f = Framing { name: p.name.clone(), turn: p.turn, zoom, x, y, held };
        self.preview.framing(&f);
        self.img.led = Some(f);
        true
    }
    /// liveImage: while the chosen picture is on the screen, the screen follows its frame: this program's own at once
    /// (24 Dec 2026, the user: "I want the main screen to also show as I move it live"), the server, for the others (a TV,
    /// a browser), a few times a second at most
    fn live_image(&mut self, now: bool, held: bool) -> Task<Message> {
        if !self.lead(held) {
            return Task::none();
        }
        self.cancel(Timer::ImgLive);
        if now || self.img.live_at.is_none_or(|t| t.elapsed().as_millis() > 100) {
            self.send_framing()
        } else {
            self.after(100, Timer::ImgLive);
            Task::none()
        }
    }
    /// (one after the other, each with the frame as it is by then: two on their way at once could change places)
    pub(crate) fn send_framing(&mut self) -> Task<Message> {
        // (not over what came up instead of it meanwhile: a verse, by itself)
        let Some(sel) = self.img.sel.clone().filter(|n| self.scr.img_on.as_ref().is_some_and(|o| o.name == *n)) else { return Task::none() };
        if self.img.sending && self.img.live_at.is_some_and(|t| t.elapsed().as_secs() < 5) {
            self.img.unsent = true;
            return Task::none();
        }
        (self.img.sending, self.img.unsent, self.img.live_at) = (true, false, Some(Instant::now()));
        self.post("/api/image", framed(&sel, self.img.frame, true), |r| Message::Images(ImgMsg::Sent(r.err())))
    }
    /// changeShown: the controls under the preview, and the keys, act on the picture on the screen
    pub(crate) fn change_shown(&mut self, zoom: Option<f64>, x: Option<f64>, y: Option<f64>) -> Task<Message> {
        let Some(on) = self.scr.img_on.clone() else { return Task::none() };
        let mut nf = (zoom.unwrap_or(on.zoom), x.unwrap_or(on.x), y.unwrap_or(on.y));
        match &self.img.pic {
            Some(p) if self.img.sel.as_deref() == Some(on.name.as_str()) && p.name == on.name => {
                nf = fit_framing(nf, p.w as f64, p.h as f64);
                self.img.frame = nf;
            }
            _ => nf = (nf.0.min(6.0).max(1.0), nf.1.min(1.0).max(0.0), nf.2.min(1.0).max(0.0)),
        }
        self.send_image(&on.name, nf, true)
    }
    pub(crate) fn zoom_shown(&mut self, by: f64) -> Task<Message> {
        let Some(on) = self.scr.img_on.clone() else { return Task::none() };
        self.change_shown(Some(on.zoom * by), None, None)
    }
    pub(crate) fn pan_shown(&mut self, dx: f64, dy: f64) -> Task<Message> {
        let Some(on) = self.scr.img_on.clone() else { return Task::none() };
        self.change_shown(None, Some(on.x + dx * 0.12 / on.zoom), Some(on.y + dy * 0.12 / on.zoom))
    }

    // ------------------------------------------------------------------ adding (addImages): chosen, dropped, pasted
    fn add_images(&mut self, files: Vec<(String, Vec<u8>)>) -> Task<Message> {
        let base = self.client.base().to_string();
        crate::net::bg(move || {
            let out = files
                .into_iter()
                .map(|(name, bytes)| {
                    let r = crate::net::upload(&base, "/api/images", &name, content_type(&name), &bytes);
                    (name, r)
                })
                .collect();
            Message::Images(ImgMsg::Added(out))
        })
    }
    pub(crate) fn images_dropped(&mut self, p: Vec<PathBuf>) -> Task<Message> {
        let list: Vec<PathBuf> = p.into_iter().filter(|f| is_picture(f)).collect();
        if list.is_empty() {
            self.info("Only pictures can be added here: PNG, JPG, GIF, WebP or BMP.", "image", Some(5000));
            return Task::none();
        }
        let files = list.iter().filter_map(|f| Some((f.file_name()?.to_string_lossy().to_string(), std::fs::read(f).ok()?))).collect();
        self.add_images(files)
    }
    /// Ctrl+V outside a box: a picture on the clipboard (a screenshot comes as "image.png": named by when it was pasted)
    pub(crate) fn paste_image(&mut self) -> Task<Message> {
        let sh = self.shell.clone();
        let base = self.client.base().to_string();
        crate::net::bg(move || {
            let Some((name, bytes)) = sh.clipboard_image() else { return Message::Noop };
            let name = if !name.is_empty() && name != "image.png" { name } else { format!("Pasted {}.png", chrono::Local::now().format("%I.%M.%S %p")) };
            let r = crate::net::upload(&base, "/api/images", &name, "image/png", &bytes);
            Message::Images(ImgMsg::Added(vec![(name, r)]))
        })
    }
    /// The link that adds pictures from a phone, opened when the tab is (24 Dec 2026, the user: "it should open using the
    /// cloudflared temporary tunnel … its own separate dashboard that lets the user add images only … not include a pin").
    pub(crate) fn open_phone_add(&self) -> Task<Message> {
        self.post("/api/pictures/link", json!({ "action": "open" }), said_link)
    }
    /// it changed: asked for again
    pub(crate) fn load_phone_add(&self) -> Task<Message> {
        self.get("/api/pictures/link", said_link)
    }

    pub(crate) fn img_update(&mut self, m: ImgMsg) -> Task<Message> {
        match m {
            ImgMsg::List(list, then) => {
                let mut t = Vec::new();
                if let Some(l) = list {
                    t.push(self.set_images(Some(&Value::Array(l))));
                }
                t.push(self.img_thumbs());
                if let Some(n) = then {
                    t.push(self.select_view(View::Images));
                    t.push(self.select_image(Some(n)));
                }
                Task::batch(t)
            }
            ImgMsg::Pick(name) => {
                // a picture pressed in the list goes on the screen at once: as it is framed when it is the one chosen
                // already (or up already), else whole
                let t = if self.img.sel.as_deref() != Some(name.as_str()) { self.select_image(Some(name.clone())) } else { Task::none() };
                Task::batch([t, self.send_image(&name, self.img.frame, false)])
            }
            ImgMsg::Delete(name) => {
                let up = self.scr.img_on.as_ref().is_some_and(|o| o.name == name);
                let q = either(
                    format!("Delete “{name}” from the pictures on this PC?{}", if up { "\n\nIt is on the screen now and will be taken off." } else { "" }),
                    format!("هل تريد حذف «{name}» من الصور على هذا الكمبيوتر؟{}", if up { "\n\nهي على الشاشة الآن وستُزال عنها." } else { "" }),
                );
                self.frame.confirm = Some((q, Box::new(Message::Images(ImgMsg::DeleteYes(name)))));
                Task::none()
            }
            ImgMsg::DeleteYes(name) => self.post("/api/images/remove", json!({ "name": name }), |r| match r {
                Err(e) => Message::Images(ImgMsg::Failed(e)),
                Ok(_) => Message::Noop,
            }),
            ImgMsg::Upload => {
                let sh = self.shell.clone();
                crate::net::bg(move || Message::Images(ImgMsg::Files(sh.pick_images())))
            }
            ImgMsg::Files(f) if f.is_empty() => Task::none(),
            ImgMsg::Files(f) => self.images_dropped(f),
            ImgMsg::Added(list) => {
                let mut last = None;
                for (name, r) in list {
                    match r {
                        Ok(j) => last = Some(if s(&j, "name").is_empty() { name } else { s(&j, "name").to_string() }),
                        Err(e) => self.error(either(format!("Could not add “{name}”: {e}"), format!("تعذّرت إضافة «{name}»: {e}")), "image", Some(7000)),
                    }
                }
                self.load_images_then(last)
            }
            ImgMsg::Loaded(name, turn, px) => {
                if self.img.sel.as_deref() == Some(name.as_str()) {
                    if let Some((rgba, made, handle)) = px {
                        // (drawn from a copy, Crop takes the picture's own pixels. The copy had 640 pixels at most, whatever the
                        // screen: a large view was blurred, 24 Dec 2026, the user)
                        let (w, h) = if turn % 2 == 1 { (rgba.height(), rgba.width()) } else { rgba.dimensions() };
                        self.img.pic = Some(Pic { name, turn, w, h, handle, made, _held: None, rgba });
                        self.fit_frame();
                        return self.turn_to(self.img.turn);
                    }
                }
                Task::none()
            }
            ImgMsg::Turn => match &self.img.pic {
                Some(p) if self.img.sel.as_ref() == Some(&p.name) => {
                    self.img.moved_at = Some(Instant::now());
                    self.turn_to((self.img.turn + 1) % 4)
                }
                _ => Task::none(),
            },
            ImgMsg::TurnMade(name, turn, handle) => {
                iced_runtime::image::allocate(handle.clone()).map(move |a| Message::Images(ImgMsg::Turned(name.clone(), turn, handle.clone(), a.ok())))
            }
            ImgMsg::Turned(name, turn, handle, held) => self.turned(name, turn, handle, held),
            ImgMsg::Sharpen(room) => {
                let Some(p) = self.img.pic.as_ref().filter(|_| !self.img.making) else { return Task::none() };
                (self.img.room, self.img.making) = (Some(room), true);
                let (name, turn, rgba) = (p.name.clone(), p.turn, p.rgba.clone());
                crate::net::bg(move || {
                    let (made, handle) = copy_for(&rgba, turn, room);
                    Message::Images(ImgMsg::Sharp(name, turn, made, handle))
                })
            }
            ImgMsg::Sharp(name, turn, made, handle) => {
                iced_runtime::image::allocate(handle.clone()).map(move |a| Message::Images(ImgMsg::Held(name.clone(), turn, made, handle.clone(), a.ok())))
            }
            ImgMsg::Held(name, turn, made, handle, held) => {
                self.img.making = false;
                if let Some(p) = self.img.pic.as_mut().filter(|p| p.name == name && p.turn == turn) {
                    (p.made, p.handle, p._held) = (made, handle, held);
                }
                Task::none()
            }
            ImgMsg::Thumb(name, turn, px) => {
                self.img.thumbing = self.img.thumbing.saturating_sub(1);
                if let Some((w, h, b)) = px.filter(|_| self.img.asked.contains(&name)) {
                    self.img.thumbs.insert(name, (turn, image::Handle::from_rgba(w, h, b)));
                    self.turn_thumbs();
                }
                self.img_thumbs()
            }
            ImgMsg::Zoom(v) => {
                self.img.frame.0 = v as f64 / 100.0;
                self.fit_frame();
                self.live_image(false, true)
            }
            ImgMsg::ZoomDone => self.live_image(true, false),
            ImgMsg::ZoomIn => {
                self.img.frame.0 = (self.img.frame.0 * 1.25).min(6.0);
                self.fit_frame();
                self.live_image(true, false)
            }
            ImgMsg::ZoomOut => {
                self.img.frame.0 = (self.img.frame.0 / 1.25).max(1.0);
                self.fit_frame();
                self.live_image(true, false)
            }
            ImgMsg::Whole => {
                self.img.frame = (1.0, 0.5, 0.5);
                self.fit_frame();
                self.live_image(true, false)
            }
            ImgMsg::Part => {
                if self.whole() {
                    self.img.frame.0 = 2.0;
                }
                self.fit_frame();
                self.live_image(true, false)
            }
            ImgMsg::Show => match self.img.sel.clone() {
                Some(n) => self.send_image(&n, self.img.frame, false),
                None => Task::none(),
            },
            ImgMsg::Sent(wrong) => {
                self.img.sending = false;
                if let Some(e) = wrong {
                    self.img.unsent = false;
                    self.error(e, "image", Some(5000));
                }
                if std::mem::take(&mut self.img.unsent) { self.send_framing() } else { Task::none() }
            }
            ImgMsg::Crop => self.crop(),
            ImgMsg::Cropped(from, r) => {
                self.img.crop_busy = false;
                match r {
                    Ok(j) => {
                        let name = s(&j, "name").to_string();
                        self.img.fresh = Some(name.clone());
                        self.info(either(format!("The part is saved as a new picture: “{name}”"), format!("حُفظ الجزء صورة جديدة: «{name}»")), "image", Some(4000));
                        self.after(4000, Timer::ImgFresh);
                        self.load_images()
                    }
                    Err(e) => {
                        self.error(either(format!("Could not crop “{from}”: {e}"), format!("تعذّر قص «{from}»: {e}")), "image", Some(7000));
                        Task::none()
                    }
                }
            }
            ImgMsg::Wheel(dy) => {
                if self.img.sel.is_none() {
                    return Task::none();
                }
                let z = self.img.frame.0 * if dy > 0.0 { 1.12 } else { 1.0 / 1.12 };
                self.img.frame.0 = z.min(6.0).max(1.0);
                self.fit_frame();
                self.live_image(false, false)
            }
            ImgMsg::DragStart(px, py) => {
                if self.whole() || self.img.pic.is_none() {
                    return Task::none();
                }
                self.img.dragging = true;
                self.img.drag_from = Some((px, py, self.img.frame.1, self.img.frame.2));
                Task::none()
            }
            ImgMsg::Drag(px, py, k) => {
                let (Some((sx, sy, x0, y0)), Some(p)) = (self.img.drag_from, self.img.pic.as_ref()) else { return Task::none() };
                let k = k.max(0.0001) as f64;
                self.img.frame.1 = x0 + (px - sx) as f64 / k / p.w as f64;
                self.img.frame.2 = y0 + (py - sy) as f64 / k / p.h as f64;
                self.fit_frame();
                self.live_image(false, true)
            }
            ImgMsg::DragEnd => {
                if self.img.drag_from.take().is_none() {
                    return Task::none();
                }
                self.img.dragging = false;
                self.live_image(true, false)
            }
            ImgMsg::Over(on) => {
                self.img.over = on;
                Task::none()
            }
            ImgMsg::PhoneBig => {
                self.img.phone_big = !self.img.phone_big;
                Task::none()
            }
            ImgMsg::PhoneAgain => self.open_phone_add(),
            ImgMsg::PhoneLink(l) => {
                let t = |k: &str| s(&l, k).to_string();
                let shown = l["since"].as_f64().filter(|_| truthy(l.get("shown")));
                let p = PhoneAdd { state: t("state"), message: t("message"), url: t("url"), lan: t("lan"), shown };
                self.qr_for(p.code());
                self.img.phone = Some(p);
                Task::none()
            }
            ImgMsg::LinkShow(kind) => self.show_link(&kind).chain(self.load_phone_add()), // (since when: said in the choice under it)
            ImgMsg::Seen(v) => self.save_settings(json!({ "picturesSeen": v })),
            ImgMsg::Failed(e) => {
                self.error(e, "image", Some(5000));
                Task::none()
            }
        }
    }
    /// Crop: the part in the frame, saved as a picture of its own in its own pixels (the picture itself stays as it is).
    /// It comes first in the list, marked for a moment; the chosen picture stays chosen, for another part of it.
    fn crop(&mut self) -> Task<Message> {
        let (Some(from), Some(p)) = (self.img.sel.clone(), self.img.pic.as_ref()) else { return Task::none() };
        if self.whole() || self.img.crop_busy {
            return Task::none();
        }
        let (iw, ih) = (p.w as f64, p.h as f64);
        let (zoom, x, y) = self.img.frame;
        let (vw, vh) = img_region(zoom, iw, ih);
        let sx = (x * iw - vw / 2.0).round().max(0.0);
        let sy = (y * ih - vh / 2.0).round().max(0.0);
        let sw = (iw - sx).min(vw.round()).max(1.0);
        let sh = (ih - sy).min(vh.round()).max(1.0);
        let turn = p.turn;
        let (sx, sy, sw, sh) = aca_picture::before_turn((sx as u32, sy as u32, sw as u32, sh as u32), turn, p.rgba.width(), p.rgba.height());
        let lower = from.to_lowercase();
        let jpg = lower.ends_with(".jpg") || lower.ends_with(".jpeg");
        let name = crop_name(&from, jpg);
        self.img.crop_busy = true;
        let (rgba, base) = (p.rgba.clone(), self.client.base().to_string());
        crate::net::bg(move || {
            let part = aca_picture::turned(::image::imageops::crop_imm(&*rgba, sx, sy, sw, sh).to_image(), turn);
            let mut out = Vec::new();
            let made = if jpg {
                ::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&::image::DynamicImage::ImageRgba8(part).to_rgb8()).is_ok()
            } else {
                ::image::DynamicImage::ImageRgba8(part).write_to(&mut std::io::Cursor::new(&mut out), ::image::ImageFormat::Png).is_ok()
            };
            let r = if made { crate::net::upload(&base, "/api/images", &name, if jpg { "image/jpeg" } else { "image/png" }, &out) } else { Err("the picture could not be made".into()) };
            Message::Images(ImgMsg::Cropped(from, r))
        })
    }

    /// the tab's state in short (Console::probe)
    pub(crate) fn img_probe(&self) -> Value {
        json!({ "count": self.img.list.len(), "sel": self.img.sel, "frame": [self.img.frame.0, self.img.frame.1, self.img.frame.2],
            "loaded": self.img.pic.as_ref().map(|p| [p.w, p.h]), "fresh": self.img.fresh, "thumbs": self.img.thumbs.len(),
            "turn": self.img.pic.as_ref().map(|p| p.turn), "turns": self.img.thumbs.iter().filter(|t| t.1.0 != 0).map(|t| (t.0.clone(), json!(t.1.0))).collect::<serde_json::Map<_, _>>(),
            "phone": self.img.phone.as_ref().map(|p| p.code()), "links": self.scr.links.len() })
    }

    // ================================================================== the view (index.html 298-350)
    pub(crate) fn images_view(&self) -> El<'_> {
        iced::widget::Row::with_children([
            container(self.img_lib()).width(Length::FillPortion(1)).height(Length::Fill).into(),
            container(self.img_frame_panel()).width(Length::FillPortion(1)).height(Length::Fill).into(),
        ])
        .spacing(12)
        .height(Length::Fill)
        .into()
    }
    fn img_lib(&self) -> El<'_> {
        let n = if self.img.list.is_empty() { String::new() } else { self.img.list.len().to_string() };
        let top: Vec<El> = vec![h2("Images").into(), dim(n), sp(), ibtn("upload", "Upload", Btn::Normal, true, Some(Message::Images(ImgMsg::Upload)))];
        // .drop: the drop zone (a click chooses files)
        let over = self.img.over;
        let say = |x: &str| -> Vec<El<'_>> { each_word(x, 13.0, 400, th::SOFT) };
        let mut said = say("Drop pictures here, paste one (");
        said.extend([kbd(if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" }), words("+", 13.0, 400, th::SOFT).into(), kbd("V")]);
        said.extend(say("), or"));
        said.push(gap(4.0));
        said.push(link("choose files", 13.0, Message::Images(ImgMsg::Upload)));
        let said = flow_mid(said, is_rtl(), [0.0, 0.0]);
        let words_ = column![icon("upload", 20.0, th::SOFT), said, muted(t("PNG, JPG, GIF or WebP. Kept on this PC.")).align(aca_ui::Align::Center).width(Length::Fill)].spacing(6).align_x(Alignment::Center);
        let zone = Dashed {
            fill: if over { th::GOLD_SOFT } else { th::BAR },
            line: if over { th::GOLD } else { th::STRONG_LINE },
            radius: th::R,
        };
        // (112 px, and more where its words take another line)
        let inner = tall_at_least(112.0, container(words_).width(Length::Fill).padding(13));
        let drop_zone = button(stack![inner].push_under(zone)).width(Length::Fill).padding(0).style(|_, _| iced::widget::button::Style::default()).on_press(Message::Images(ImgMsg::Upload));
        let add: El = match &self.img.phone {
            None => drop_zone.into(),
            // .phone-add: beside it (under it when there is no room), the QR code that opens the page adding pictures
            Some(p) => {
                let size = if self.img.phone_big { 230.0 } else { 92.0 };
                let code: El = match self.scr.qr.get(p.code()) {
                    Some(d) => {
                        let b = button(qr(d, size)).padding(0).style(|_, _| iced::widget::button::Style::default()).on_press(Message::Images(ImgMsg::PhoneBig));
                        tip(b, "Click to make the code larger")
                    }
                    // (its place while the link is made: nothing moves when it comes)
                    None => container(icon("phone", 26.0, th::MUTED)).center(size).style(|_| th::boxed(th::FIELD, th::LINE_2, th::R)).into(),
                };
                let where_ = match p.state.as_str() {
                    "on" => "Scan this with the phone's camera and choose the pictures. It works on any network, with no PIN.",
                    "error" if p.lan.is_empty() => "This PC is not on a network, so a phone cannot reach it. Connect it to the church Wi-Fi.",
                    "error" => "There is no link over the internet just now. This one works on the church Wi-Fi.",
                    _ if p.message.starts_with("Getting cloudflared") => p.message.as_str(),
                    _ if p.slow() && p.lan.is_empty() => p.message.as_str(),
                    _ if p.slow() => "Cloudflare is slow to open new links right now. Until it has, this code works on the church Wi-Fi.",
                    _ => "Making a temporary link. It can take half a minute…",
                };
                let mut said = column![words(t("Add pictures from your phone"), 13.0, 700, th::TEXT).width(Length::Fill), note(where_)].spacing(4).width(Length::Fill);
                // (24 Dec 2026, the user: "a button in the images tab that lets me show everyone the QR code to add images". Theirs
                // offers their own photos only)
                if !p.code().is_empty() && !p.slow() {
                    let up = self.scr.link_on.as_ref().is_some_and(|l| s(l, "kind") == "pictures");
                    let (label, does, kind, m) = if up {
                        ("Take the code off the screen", "The screen is cleared", Btn::GhostOn, Message::Screen(crate::ScreenMsg::Clear))
                    } else {
                        ("Show it to everyone", "A large QR code on the screen: anyone can add photos from their phone’s library", Btn::Normal, Message::Images(ImgMsg::LinkShow("pictures".into())))
                    };
                    let b = container(tip(ibtn("full", label, kind, true, Some(m)), does)).width(Length::Fill).padding(Padding { top: 4.0, ..Padding::ZERO });
                    said = said.push(if is_rtl() { b.align_right(Length::Fill) } else { b });
                }
                if p.state == "error" {
                    let again = container(link("Try again", th::SMALL, Message::Images(ImgMsg::PhoneAgain))).width(Length::Fill);
                    said = said.push(if is_rtl() { again.align_right(Length::Fill) } else { again });
                }
                // (the large code over its words: beside it there is no room for them in a small window)
                let r: El = if self.img.phone_big { column![container(code).center_x(Length::Fill), said].spacing(12).into() } else { row![code, said].spacing(12).align_y(Alignment::Center).into() };
                // (25 Dec 2026, the user: "the option to see all images and an option to view all images from today or since the QR
                // code was shown, this way people can see each other's images only")
                let since = p.shown.map(|ms| chrono::DateTime::from_timestamp_millis(ms as i64).unwrap_or_default().with_timezone(&chrono::Local).format("%-I:%M %p").to_string());
                let since = since.map_or_else(|| t("People see: photos added since the code was shown"), |at| either(format!("People see: photos added since {at}"), format!("يرى الناس: الصور المضافة منذ \u{2066}{at}\u{2069}")));
                let opts: Vec<PickOpt> = [("since", since), ("today", t("People see: today’s pictures")), ("all", t("People see: all pictures")), ("none", t("People see no pictures: they only add"))]
                    .map(|(v, l)| PickOpt(v.into(), l)).into();
                let now = opts.iter().find(|o| o.0 == self.ss("picturesSeen")).or(opts.first()).cloned();
                let seen = select(opts, now, |o: PickOpt| Message::Images(ImgMsg::Seen(o.0)), Length::Fill, th::SMALL);
                let r = column![r, seen].spacing(10);
                let phone = container(r).padding([11, 13]).width(Length::Fill).align_y(Alignment::Center).style(|_| th::boxed(th::RAISED, th::LINE_2, th::RADIUS));
                // (as tall as each other when they are side by side)
                share(drop_zone, phone, (260.0, 300.0), 10.0)
            }
        };
        let mut tiles: Vec<El> = self.scr.links.iter().map(|l| self.link_tile(l)).collect();
        tiles.extend(self.img.list.iter().map(|it| self.img_tile(s(it, "name"))));
        let body = scroll(column![add, auto_grid(tiles, 150.0, [10.0, 10.0])].spacing(12).padding(12)).height(Length::Fill);
        panel(top, body.into())
    }
    /// the viewer's QR code, a tile like the pictures
    fn link_tile<'a>(&'a self, l: &'a Value) -> El<'a> {
        let kind = s(l, "kind").to_string();
        let url = s(l, "url");
        let up = self.scr.link_on.as_ref().is_some_and(|x| s(x, "kind") == kind);
        let pic: El = match self.scr.qr.get(url).filter(|_| !url.is_empty()) {
            Some(d) => qr(d, 124.0),
            None => container(muted(t("This PC is not on a network")).align(aca_ui::Align::Center).width(Length::Fill)).padding([0, 12]).into(),
        };
        let name = if kind == "viewer" { t("Viewer: follow along on a phone") } else { kind.clone() };
        let st = if up {
            "On screen"
        } else if truthy(l.get("web")) {
            "Its QR code: works on any network"
        } else {
            "Its QR code: works on the church Wi-Fi"
        };
        tip(tile_button(pic, name, t(st), up, false, Message::Images(ImgMsg::LinkShow(kind))), "Show its QR code on the screen")
    }
    fn img_tile<'a>(&'a self, name: &'a str) -> El<'a> {
        let on = self.img.sel.as_deref() == Some(name);
        let fresh = self.img.fresh.as_deref() == Some(name);
        let up = self.scr.img_on.as_ref().filter(|o| o.name == name);
        let st = match up {
            Some(o) if o.zoom > 1.001 => "On screen, zoomed in",
            Some(_) => "On screen",
            None if fresh => "Just cropped",
            None => "",
        };
        let pic: El = match self.img.thumbs.get(name) {
            Some((_, h)) => image(h.clone()).width(Length::Fill).height(140).content_fit(ContentFit::Contain).into(),
            None => Space::new().width(Length::Fill).height(140).into(),
        };
        let pick = tip(tile_button(pic, name.to_string(), t(st), on, fresh, Message::Images(ImgMsg::Pick(name.to_string()))), "Show it on the screen");
        // .del: in the picture's corner, on every one (it asks first)
        let del = |over: bool| -> El<'a> {
            let ink = if over { th::RED_TEXT } else { Color { a: 0.85, ..th::SOFT } };
            let (bg, line) = if over { (Color::from_rgb8(0x2a, 0x17, 0x19), th::RED_LINE) } else { (Color::from_rgba8(15, 16, 18, 0.7), Color::from_rgb8(0x2a, 0x2c, 0x31)) };
            button(container(icon("trash", 13.0, ink)).center_x(Length::Fill).center_y(Length::Fill))
                .width(26)
                .height(26)
                .padding(0)
                .style(move |_, _| th::plain_button(bg, line, 6.0, ink))
                .on_press(Message::Images(ImgMsg::Delete(name.to_string())))
                .into()
        };
        let del = tip(hover(del(false), del(true)), "Delete this picture");
        stack![pick, container(del).width(Length::Fill).align_x(Alignment::End).padding(13)].into()
    }
    fn img_frame_panel(&self) -> El<'_> {
        let im = |m: ImgMsg| Some(Message::Images(m));
        let name = clamp(self.img.sel.clone().unwrap_or_else(|| t("No picture chosen")), 1, |x| words(x, th::FONT_SIZE, 600, th::TEXT));
        let loaded = self.img.pic.as_ref().is_some_and(|p| Some(&p.name) == self.img.sel.as_ref());
        let whole = self.whole();
        let part = choose(vec![(t("Whole picture"), loaded && whole, Message::Images(ImgMsg::Whole)), (t("Part of it"), loaded && !whole, Message::Images(ImgMsg::Part))]);
        let stage: El = if self.img.sel.is_none() {
            let said = rich(&[("Press a picture to show it. Zoom and drag to show a part;", false), (" ", false), ("Crop", true), (" ", false), ("saves that part.", false)], th::FONT_SIZE, th::MUTED);
            container(container(said.align(aca_ui::Align::Center)).max_width(360).padding([12, 2])).center(Length::Fill).into()
        } else {
            responsive(move |size| self.img_stage(size)).into()
        };
        let stage = container(stage).width(Length::Fill).height(Length::Fill).clip(true).style(|_| container::background(th::FIELD));
        // (no picture chosen: 100 %, as the page's #imgZoomN started)
        let z = if self.img.sel.is_none() || self.img.frame.0 <= 0.0 { 100.0 } else { (self.img.frame.0 * 100.0).round() };
        let zoom = container(range(100.0, 600.0, 10.0, z as f32, |v| Message::Images(ImgMsg::Zoom(v)), Message::Images(ImgMsg::ZoomDone), th::GOLD, th::Tone::FULL));
        // .img-bar
        let bar = wrap(
            vec![
                (tip(tbtn("−", Btn::Normal, true, im(ImgMsg::ZoomOut)), "Zoom out"), None),
                (zoom.into(), Some(160.0)),
                (tip(tbtn("+", Btn::Normal, true, im(ImgMsg::ZoomIn)), "Zoom in"), None),
                (words(format!("{z}%"), th::SMALL, 400, th::SOFT).width(42).into(), None),
                (sp(), Some(0.0)),
                (tip(ibtn("rotate", "Rotate", Btn::Normal, false, loaded.then_some(Message::Images(ImgMsg::Turn))), "Turn the picture a quarter to the right"), None),
                (tip(ibtn("crop", "Crop", Btn::Normal, false, (loaded && !whole && !self.img.crop_busy).then_some(Message::Images(ImgMsg::Crop))), "Save the part in the frame as a new picture"), None),
                (tbtn("Show on screen", Btn::Primary, false, self.img.sel.is_some().then_some(Message::Images(ImgMsg::Show))), None),
            ],
            [10.0, 10.0],
        );
        let bar = container(bar).padding([12, 14]);
        panel_of(column![head_wrap(vec![name], vec![part], th::PANEL_HEAD_H), stage, rule(), bar].into())
    }
    /// the chosen picture fitted in the stage (18 px around it) with the frame over the part the projector shows
    fn img_stage(&self, size: Size) -> El<'_> {
        let Some(p) = self.img.pic.as_ref().filter(|p| Some(&p.name) == self.img.sel.as_ref()) else { return Space::new().into() };
        let (iw, ih) = (p.w as f32, p.h as f32);
        let k = ((size.width - 36.0) / iw).min((size.height - 36.0) / ih).max(0.01);
        let (w, h) = (iw * k, ih * k);
        let (ox, oy) = ((size.width - w) / 2.0, (size.height - h) / 2.0);
        let (zoom, x, y) = self.img.frame;
        let (vw, vh) = img_region(zoom, iw as f64, ih as f64);
        let fr = Rectangle {
            x: ox + ((x * iw as f64 - vw / 2.0) * k as f64) as f32,
            y: oy + ((y * ih as f64 - vh / 2.0) * k as f64) as f32,
            width: (vw * k as f64) as f32,
            height: (vh * k as f64) as f32,
        };
        let whole = self.whole();
        let label = chip(if whole { "All of it shows" } else { "This part shows" }, 700, th::ON_GOLD, th::GOLD, [2.0, 6.0]);
        let label = container(label).padding(Padding { top: (fr.y - 22.0).max(0.0), right: 0.0, bottom: 0.0, left: fr.x.max(0.0) });
        // (the pixels the picture has here, its own at most)
        let room = (((size.width - 36.0) * self.px).round().max(1.0) as u32, ((size.height - 36.0) * self.px).round().max(1.0) as u32);
        let least = (self.px * k).min(1.0);
        let want = ((iw * least).round() as i64, (ih * least).round() as i64);
        let blurred = !self.img.making && ((want.0 - p.made.0 as i64).abs() > 1 || (want.1 - p.made.1 as i64).abs() > 1);
        let pic = container(image(p.handle.clone()).width(w).height(h).content_fit(ContentFit::Fill)).padding(Padding { top: oy, right: 0.0, bottom: 0.0, left: ox });
        stack![pic, El::new(Stage { frame: fr, whole, k, sharpen: blurred.then_some(room) }), label].width(Length::Fill).height(Length::Fill).into()
    }
}

/// what /api/image is asked; `moved`: a picture moved where it is, on the screen (when it is not up any more nothing is done)
fn framed(name: &str, (zoom, x, y): (f64, f64, f64), moved: bool) -> Value {
    let mut b = json!({ "name": name, "zoom": zoom, "x": x, "y": y });
    if moved {
        b["moved"] = json!(true);
    }
    b
}
/// what /api/pictures/link answered
fn said_link(r: Result<Value, String>) -> Message {
    match r {
        Ok(v) => Message::Images(ImgMsg::PhoneLink(v)),
        // (the next time the tab is opened)
        Err(_) => Message::Noop,
    }
}

/// .img-tile's .pick: the picture (140 px tall), its name, what it is doing (.on: chosen, .fresh: just cropped)
fn tile_button<'a>(pic: El<'a>, name: String, st: String, on: bool, fresh: bool, m: Message) -> El<'a> {
    let pic = container(pic).width(Length::Fill).center_x(Length::Fill).center_y(140).clip(true).style(|_| th::boxed(th::FIELD, Color::TRANSPARENT, th::R));
    let mut body = column![pic, clamp(name, 1, |x| words(x, th::SMALL, 500, th::TEXT).dir(aca_ui::Dir::Auto).align(aca_ui::Align::Left).width(Length::Fill))].spacing(6);
    if !st.is_empty() {
        body = body.push(words(st, th::TINY, 400, if fresh { th::GOLD } else { th::MUTED }).align(aca_ui::Align::Left).width(Length::Fill));
    }
    button(body)
        .width(Length::Fill)
        .padding(7)
        .style(move |_, st| {
            let over = matches!(st, iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed);
            let bg = if fresh { th::GOLD_SOFT } else if over { crate::lyrics::TILE_OVER } else if on { Color { a: 0.06, ..th::GOLD } } else { Color::TRANSPARENT };
            th::plain_button(bg, if on || fresh { th::GOLD } else { Color::TRANSPARENT }, th::RADIUS, th::TEXT)
        })
        .on_press(m)
        .into()
}

/// The stage: the frame over the picture (dashed when all of it shows; else the rest dimmed), dragged, and zoomed with the
/// wheel. Drawn as plain boxes: a canvas is drawn anew on every frame, which costs a PC whose processor draws the window.
struct Stage {
    frame: Rectangle,
    whole: bool,
    /// how large a pixel of the picture is here
    k: f32,
    /// its copy has not the pixels it is shown in: the room there is for them
    sharpen: Option<(u32, u32)>,
}
impl Widget<Message, Theme, Renderer> for Stage {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<bool>()
    }
    /// (dragged now)
    fn state(&self) -> tree::State {
        tree::State::new(false)
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _t: &mut Tree, _r: &Renderer, l: &Limits) -> Node {
        Node::new(l.max())
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, _r: &Renderer, _cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, _v: &Rectangle) {
        if matches!(event, Event::Window(iced::window::Event::RedrawRequested(_))) {
            if let Some(room) = self.sharpen.take() {
                shell.publish(Message::Images(ImgMsg::Sharpen(room)));
            }
        }
        let (dragged, b) = (tree.state.downcast_mut::<bool>(), layout.bounds());
        let at = cursor.position_in(b);
        let m = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => match at {
                Some(p) if !self.whole && self.frame.contains(p) => {
                    *dragged = true;
                    ImgMsg::DragStart(p.x, p.y)
                }
                _ => return,
            },
            Event::Mouse(mouse::Event::CursorMoved { position }) if *dragged => ImgMsg::Drag(position.x - b.x, position.y - b.y, self.k),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if *dragged => {
                *dragged = false;
                ImgMsg::DragEnd
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { y, .. } | mouse::ScrollDelta::Pixels { y, .. } }) if at.is_some() && *y != 0.0 => ImgMsg::Wheel(*y),
            _ => return,
        };
        shell.publish(Message::Images(m));
        shell.capture_event();
    }
    fn draw(&self, _t: &Tree, r: &mut Renderer, _th: &Theme, _st: &renderer::Style, layout: Layout<'_>, _c: mouse::Cursor, _v: &Rectangle) {
        use iced::advanced::Renderer as _;
        let (b, f) = (layout.bounds(), self.frame);
        let mut fill = |x: f32, y: f32, width: f32, height: f32, c: Color| {
            if width > 0.0 && height > 0.0 {
                r.fill_quad(Quad { bounds: Rectangle { x: b.x + x, y: b.y + y, width, height }, ..Quad::default() }, c);
            }
        };
        let (right, below) = (f.x + f.width, f.y + f.height);
        if self.whole {
            // (border: 2px dashed: 6 px and 4 px between)
            for (from, len, across) in [(f.x, f.width, true), (f.y, f.height, false)] {
                let mut at = 0.0;
                while at < len {
                    let d = 6.0f32.min(len - at);
                    if across {
                        fill(from + at, f.y, d, 2.0, th::GOLD);
                        fill(from + at, below - 2.0, d, 2.0, th::GOLD);
                    } else {
                        fill(f.x, from + at, 2.0, d, th::GOLD);
                        fill(right - 2.0, from + at, 2.0, d, th::GOLD);
                    }
                    at += 10.0;
                }
            }
            return;
        }
        // (box-shadow: 0 0 0 9999px rgba(8, 9, 11, .55): all but the frame dimmed)
        let dim = Color::from_rgba8(8, 9, 11, 0.55);
        fill(0.0, 0.0, b.width, f.y, dim);
        fill(0.0, below, b.width, b.height - below, dim);
        fill(0.0, f.y.max(0.0), f.x, f.height, dim);
        fill(right, f.y.max(0.0), b.width - right, f.height, dim);
        for (x, y, w, h) in [(f.x, f.y, f.width, 2.0), (f.x, below - 2.0, f.width, 2.0), (f.x, f.y, 2.0, f.height), (right - 2.0, f.y, 2.0, f.height)] {
            fill(x, y, w, h, th::GOLD);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, _v: &Rectangle, _r: &Renderer) -> mouse::Interaction {
        match cursor.position_in(layout.bounds()) {
            Some(p) if !self.whole && (self.frame.contains(p) || *tree.state.downcast_ref::<bool>()) => mouse::Interaction::Grab,
            _ => mouse::Interaction::default(),
        }
    }
}

#[cfg(test)]
mod copies {
    use super::copy_for;
    /// The chosen picture's copy has the pixels it is shown in, never more than the picture itself (it had 640 at most, and a
    /// large view was blurred: 24 Dec 2026).
    #[test]
    fn as_many_pixels_as_it_is_shown_in() {
        for (own, room, made) in [
            ((4000, 2400), (1537, 1700), (1537, 922)),
            ((2400, 4000), (1537, 1700), (1020, 1700)),
            ((800, 450), (1537, 1700), (800, 450)),
            ((5000, 1), (640, 640), (640, 1)),
        ] {
            assert_eq!(copy_for(&::image::RgbaImage::new(own.0, own.1), 0, room).0, made, "{own:?} in {room:?}");
            // (turned a quarter: as the picture lying the other way)
            assert_eq!(copy_for(&::image::RgbaImage::new(own.1, own.0), 1, room).0, made, "{own:?} turned in {room:?}");
        }
    }
}
