//! The display as the program draws it: in its own window (from the server's events, with the change from one slide to
//! the next), small in the console (`ConsolePreview`: the page's two iframes of /display?obs=1&embed=1) and in Settings
//! (/display?sample=1: a sample verse with the settings being changed, "Try it" alternating two verses).
use aca_console::{Framing, Preview, Which};
use aca_display::{Anim, DisplayState, Plan, Screen, Transition, plan, view};
use iced::widget::responsive;
use iced::{Element, Size};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A state's plan for one size, kept until the state or the size changes (fit() is costly).
#[derive(Default)]
struct Cache(RefCell<Vec<(u64, (u32, u32), Rc<Plan>)>>);
impl Cache {
    fn get(&self, version_no: u64, st: &DisplayState, w: f32, h: f32) -> Rc<Plan> {
        let key = (w.round() as u32, h.round() as u32);
        let mut c = self.0.borrow_mut();
        if let Some((_, _, p)) = c.iter().find(|(g, k, _)| *g == version_no && *k == key) {
            return p.clone();
        }
        let p = Rc::new(plan(st, w, h));
        c.retain(|(g, _, _)| *g + 2 > version_no);
        if c.len() > 6 {
            c.remove(0);
        }
        c.push((version_no, key, p.clone()));
        p
    }
}

fn is_slide(st: &DisplayState) -> bool {
    matches!(st.screen, Some(Screen::Show { .. } | Screen::Lyrics { .. } | Screen::Message { .. }))
}

/// What is up, and the slide leaving while the next comes in.
#[derive(Default)]
pub struct Shown {
    pub st: DisplayState,
    version_no: u64,
    old: Option<(DisplayState, u64)>,
    trans: Option<Transition>,
    /// the picture that was framed in the console last, and when (`framing`)
    led: Option<(String, Instant)>,
    /// reads a picture aside and says when it is there (`picture_came`); none: it is read as it is drawn
    reader: Option<Reader>,
    /// a picture on its way to the screen (its `screen` event): what was up stays until it is read
    coming: Option<Value>,
    cache: Cache,
}
pub type Reader = std::sync::Arc<dyn Fn(PathBuf, u8) + Send + Sync>;
/// A `Reader` on threads of its own: each picture read once, for the display and then for the preview; `came`: one of them
/// is there.
pub fn reader(came: impl Fn() + Send + Sync + 'static) -> Reader {
    let (came, reading) = (std::sync::Arc::new(came), std::sync::Arc::new(std::sync::Mutex::new(Vec::<(PathBuf, u8)>::new())));
    std::sync::Arc::new(move |path: PathBuf, turn: u8| {
        let it = (path, turn);
        if let Ok(mut r) = reading.lock() {
            if r.contains(&it) {
                return;
            }
            r.push(it.clone());
        }
        let (came, reading) = (came.clone(), reading.clone());
        let _ = std::thread::Builder::new().name("aca-picture".into()).spawn(move || {
            aca_display::widgets::load_picture(&it.0, it.1, false);
            came();
            aca_display::widgets::load_picture(&it.0, it.1, true);
            if let Ok(mut r) = reading.lock() {
                r.retain(|r| *r != it);
            }
            came();
        });
    })
}
/// So long after the console framed a picture its own framing counts: what the server says of it is a step behind.
const LED_FOR: Duration = Duration::from_millis(600);

impl Shown {
    pub fn new(images: Option<PathBuf>) -> Shown {
        Shown { st: DisplayState { images_dir: images, ..DisplayState::default() }, ..Shown::default() }
    }
    /// Another number when there is something else to draw.
    pub fn version(&self) -> u64 {
        self.version_no
    }
    /// Pictures read aside (`reader`).
    pub fn with_reader(mut self, r: Reader) -> Shown {
        self.reader = Some(r);
        self
    }
    /// A `screen` event (render(s)): the old slide leaves, the new one comes in. A picture that is not read yet comes once it
    /// is: nothing stands still meanwhile, and the screen does not go black.
    pub fn screen(&mut self, sc: &Value, now: Instant) {
        self.coming = None;
        let file = |sc: &Value| match Screen::from_json(sc) { Screen::Image { name, turn, .. } => self.st.picture_file(&name).map(|p| (p, turn)), _ => None };
        if let (Some(read), Some((path, turn))) = (&self.reader, file(sc)) {
            if !aca_display::widgets::picture_ready(&path, turn, self.st.preview) {
                self.coming = Some(sc.clone());
                return read(path, turn);
            }
        }
        self.put(sc, now);
    }
    /// The picture that was waited for is read: true when it is up now.
    pub fn picture_came(&mut self, now: Instant) -> bool {
        let Some(sc) = self.coming.take() else { return false };
        let ready = match Screen::from_json(&sc) {
            Screen::Image { name, turn, .. } => self.st.picture_file(&name).is_none_or(|p| aca_display::widgets::picture_ready(&p, turn, self.st.preview)),
            _ => true,
        };
        // (another one was: this one is still being read)
        if ready { self.put(&sc, now) } else { self.coming = Some(sc) }
        ready
    }
    /// The picture that is up or on its way, if there is one.
    pub fn picture(&self) -> Option<PathBuf> {
        match &self.coming {
            Some(sc) => sc.get("image").and_then(|i| i.get("name")).and_then(Value::as_str).and_then(|n| self.st.picture_file(n)),
            None => self.st.picture_path(),
        }
    }
    fn put(&mut self, sc: &Value, now: Instant) {
        let was_on = is_slide(&self.st);
        let before = self.st.clone();
        if !self.st.apply_screen(sc) {
            return;
        }
        let led = self.led.take().filter(|(_, t)| now.saturating_duration_since(*t) < LED_FOR);
        match (&mut self.st.screen, &before.screen, led) {
            (Some(Screen::Image { name, zoom, x, y, turn, .. }), Some(Screen::Image { name: n, zoom: z, x: px, y: py, turn: t, .. }), Some(l)) if name == n && *name == l.0 => {
                (*zoom, *x, *y, *turn) = (*z, *px, *py, *t);
                self.led = Some(l);
            }
            _ => self.st.still = false,
        }
        let old_gen = self.version_no;
        self.version_no += 1;
        self.old = was_on.then_some((before, old_gen));
        let t = Transition::new(&self.st, was_on, now);
        self.trans = (t.leaving || (is_slide(&self.st) && t.ms > 0.0)).then_some(t);
    }
    /// The picture that is up, framed or turned in the console just now: drawn so at once.
    pub fn framing(&mut self, f: &Framing, now: Instant) {
        // (still being read: so when it comes)
        if let Some(i) = self.coming.as_mut().and_then(|c| c.get_mut("image")).filter(|i| i.get("name").and_then(Value::as_str) == Some(&f.name)) {
            (i["zoom"], i["x"], i["y"]) = (json!(f.zoom), json!(f.x), json!(f.y));
            return;
        }
        let Some(Screen::Image { name, zoom, x, y, turn, .. }) = &mut self.st.screen else { return };
        if *name != f.name {
            return;
        }
        (*zoom, *x, *y, *turn) = (f.zoom, f.x, f.y, f.turn);
        self.st.still = f.held;
        self.version_no += 1;
        self.led = Some((f.name.clone(), now));
    }
    /// A `settings` event, or the settings being changed in Settings.
    pub fn settings(&mut self, s: &Value) {
        self.st.apply_settings(s);
        self.version_no += 1;
        if let Some(o) = &mut self.old {
            o.0.apply_settings(s);
            o.1 = self.version_no + 1_000_000;
        }
    }
    /// A change is being drawn (frames are wanted).
    pub fn moving(&self, now: Instant) -> bool {
        self.trans.as_ref().is_some_and(|t| !t.done(now))
    }
    /// The display filling the space it is given.
    pub fn view<'a, M: 'a>(&'a self, now: Instant) -> Element<'a, M> {
        responsive(move |size: Size| {
            let (w, h) = (size.width.max(1.0), size.height.max(1.0));
            let (leaving, anim) = match &self.trans {
                Some(t) if !t.done(now) => t.at(now, w, h),
                _ => (false, Anim::default()),
            };
            match (&self.old, leaving) {
                (Some((st, g)), true) => {
                    let p = self.cache.get(*g, st, w, h);
                    view(st, &p, w, h, anim)
                }
                _ => {
                    let p = self.cache.get(self.version_no, &self.st, w, h);
                    view(&self.st, &p, w, h, if is_slide(&self.st) { anim } else { Anim::default() })
                }
            }
        })
        .into()
    }
}

/// The sample verses of Settings' preview (display.html SAMPLES)
pub fn sample(n: u64) -> Value {
    if n % 2 == 0 {
        json!({ "type": "show", "at": 1, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16",
            "verses": [{ "n": 16, "text": "لِأَنَّهُ هَكَذَا أَحَبَّ ٱللَّهُ ٱلْعَالَمَ حَتَّى بَذَلَ ٱبْنَهُ ٱلْوَحِيدَ، لِكَيْ لَا يَهْلِكَ كُلُّ مَنْ يُؤْمِنُ بِهِ، بَلْ تَكُونُ لَهُ ٱلْحَيَاةُ ٱلْأَبَدِيَّةُ." }],
            "en": [{ "n": 16, "text": "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life." }] })
    } else {
        json!({ "type": "show", "at": 0, "label": "يوحنا ٣: ١٧", "labelEn": "John 3:17",
            "verses": [{ "n": 17, "text": "لِأَنَّهُ لَمْ يُرْسِلِ ٱللهُ ٱبْنَهُ إِلَى ٱلْعَالَمِ لِيَدِينَ ٱلْعَالَمَ، بَلْ لِيَخْلُصَ بِهِ ٱلْعَالَمُ." }],
            "en": [{ "n": 17, "text": "For God sent not his Son into the world to condemn the world; but that the world through him might be saved." }] })
    }
}

/// Settings' preview: a sample verse drawn with the settings as they are on that screen (before saving).
pub struct SettingsPreview {
    pub shown: Shown,
    replays: u64,
    values: String,
}
impl SettingsPreview {
    pub fn new() -> SettingsPreview {
        let mut shown = Shown::new(None);
        shown.screen(&sample(0), Instant::now());
        shown.trans = None;
        SettingsPreview { shown, replays: 0, values: String::new() }
    }
    /// Settings' values and its "Try it" count, after each of its updates.
    pub fn follow(&mut self, values: &serde_json::Map<String, Value>, replays: u64, now: Instant) {
        let v = Value::Object(values.clone());
        let text = v.to_string();
        if text != self.values {
            self.values = text;
            self.shown.settings(&v);
        }
        if replays != self.replays {
            self.replays = replays;
            let mut s = sample(replays);
            s["at"] = json!(0);
            self.shown.st.last_at = 0.0;
            self.shown.screen(&s, now);
        }
    }
}
impl Default for SettingsPreview {
    fn default() -> Self {
        SettingsPreview::new()
    }
}

/// YouTube videos' pictures for the preview, by the video's id: (the id, the picture, width, height), the last few.
type Pictures = std::sync::Arc<std::sync::Mutex<Vec<(String, iced::widget::image::Handle, u32, u32)>>>;

/// The console's two pictures of the screen: what is up and what comes next. A video shows its picture with its title
/// and "▶ Playing on the display" (aca-display's preview card; display.html 372-392), not black; over it, while the
/// display plays it, the display itself, live (`live::Spot`).
pub struct ConsolePreview {
    now: Shown,
    next: Shown,
    /// a video's picture (i.ytimg.com, fetched on a thread of its own: none offline), and what is done when one has come
    thumbs: Option<std::sync::Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>>,
    came: std::sync::Arc<dyn Fn() + Send + Sync>,
    pictures: Pictures,
    /// the video whose picture was asked for last
    asked: String,
    spot: Rc<crate::live::Spot>,
    /// small pictures of other screens (the plan's rows): a name, what it was made of, the picture
    small: Vec<(String, String, Shown)>,
}
impl ConsolePreview {
    pub fn new(images: Option<PathBuf>, spot: Rc<crate::live::Spot>, read: Option<Reader>) -> ConsolePreview {
        let (mut now, mut next) = (Shown::new(images.clone()), Shown::new(images));
        now.reader = read;
        (now.st.preview, next.st.preview) = (true, true);
        ConsolePreview { now, next, thumbs: None, came: std::sync::Arc::new(|| {}), pictures: Default::default(), asked: String::new(), spot, small: Vec::new() }
    }
    /// Where a video's picture comes from (the console's `Shell::video_thumb`); `came` is called when one has come.
    pub fn with_thumbs(mut self, f: std::sync::Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>, came: impl Fn() + Send + Sync + 'static) -> ConsolePreview {
        (self.thumbs, self.came) = (Some(f), std::sync::Arc::new(came));
        self
    }
    /// Each video with its own picture, or none yet. (A second video kept the first one's: 23 Dec 2026.)
    fn apply(&mut self) {
        let Ok(have) = self.pictures.lock() else { return };
        for s in [&mut self.now, &mut self.next] {
            s.st.video_picture = match &s.st.screen {
                Some(Screen::Video { id, .. }) => have.iter().find(|p| p.0 == *id).map(|(_, h, w, ht)| (h.clone(), *w, *ht)),
                _ => None,
            };
        }
    }
    fn fetch(&mut self, id: &str) {
        let Some(f) = self.thumbs.clone() else { return };
        if id.is_empty() || self.asked == id {
            return;
        }
        self.asked = id.to_string();
        if self.pictures.lock().is_ok_and(|p| p.iter().any(|p| p.0 == id)) {
            return;
        }
        let (kept, came, id) = (self.pictures.clone(), self.came.clone(), id.to_string());
        let _ = std::thread::Builder::new().name("aca-preview-thumb".into()).spawn(move || {
            let Some(img) = f(&id).and_then(|b| image::load_from_memory(&b).ok()) else { return };
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            if let Ok(mut p) = kept.lock() {
                if p.len() >= 6 {
                    p.remove(0);
                }
                p.push((id, iced::widget::image::Handle::from_rgba(w, h, rgba.into_raw()), w, h));
            }
            came();
        });
    }
}
impl Preview for ConsolePreview {
    fn set(&mut self, which: Which, screen: &Value, settings: &Value) {
        let s = if which == Which::Now { &mut self.now } else { &mut self.next };
        s.settings(settings);
        // (the console gives each state as it is: no change drawn, an old `at` taken too)
        s.st.last_at = 0.0;
        s.screen(screen, Instant::now());
        s.trans = None;
        s.old = None;
        if let Some(Screen::Video { id, .. }) = &s.st.screen {
            let id = id.clone();
            self.fetch(&id);
        }
        self.apply();
    }
    fn framing(&mut self, f: &Framing) {
        self.now.framing(f, Instant::now());
    }
    /// (a picture that was fetched has come, or the page's video-status while it plays)
    fn video_at(&mut self, _status: &Value) {
        if self.now.picture_came(Instant::now()) {
            (self.now.trans, self.now.old) = (None, None);
        }
        self.apply();
    }
    fn small(&mut self, screens: &[(String, Value)], settings: &Value) {
        let mut was = std::mem::take(&mut self.small);
        let set = settings.to_string();
        for (name, sc) in screens {
            let of = format!("{sc}|{set}");
            // (one that is as it was is not made again)
            let s = match was.iter().position(|x| x.0 == *name && x.1 == of) {
                Some(i) => was.swap_remove(i).2,
                None => {
                    let mut s = Shown::new(self.now.st.images_dir.clone());
                    s.st.preview = true;
                    s.settings(settings);
                    s.screen(sc, Instant::now());
                    (s.trans, s.old) = (None, None);
                    s
                }
            };
            self.small.push((name.clone(), of, s));
        }
    }
    fn small_view(&self, name: &str, width: f32) -> Option<Element<'_, ()>> {
        let s = &self.small.iter().find(|x| x.0 == name)?.2;
        Some(iced::widget::container(s.view(Instant::now())).width(width).height((width * 9.0 / 16.0).round()).clip(true).into())
    }
    fn view(&self, which: Which, width: f32) -> Element<'_, ()> {
        let s = if which == Which::Now { &self.now } else { &self.next };
        let small = iced::widget::container(s.view(Instant::now())).width(width).height(width * 9.0 / 16.0).clip(true);
        if which == Which::Now { crate::live::preview(small, &self.spot) } else { small.into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// One video after another: each with its own picture (the user, 23 Dec 2026: "when I launch a video a second time, the
    /// control view preview is showing the first video still").
    #[test]
    fn each_video_has_its_own_picture() {
        let (tx, rx) = std::sync::mpsc::channel();
        let png = |side: u32| {
            let mut b = std::io::Cursor::new(Vec::new());
            image::RgbImage::new(side, side).write_to(&mut b, image::ImageFormat::Png).expect("a PNG");
            b.into_inner()
        };
        // (the pictures told apart by their size)
        let from = Arc::new(move |id: &str| match id {
            "first" => Some(png(11)),
            "second" => Some(png(22)),
            _ => None,
        });
        let mut p = ConsolePreview::new(None, Default::default(), None).with_thumbs(from, move || tx.send(()).unwrap_or(()));
        let wide = |p: &ConsolePreview| p.now.st.video_picture.as_ref().map(|x| x.1);
        let play = |p: &mut ConsolePreview, id: &str, fetched: bool| {
            p.set(Which::Now, &json!({ "type": "video", "video": { "id": id, "title": id } }), &json!({}));
            if fetched {
                rx.recv_timeout(std::time::Duration::from_secs(5)).expect("its picture came");
                p.video_at(&Value::Null);
            }
        };
        play(&mut p, "first", true);
        assert_eq!(wide(&p), Some(11));
        play(&mut p, "none", false);
        assert_eq!(wide(&p), None, "a video without a picture does not keep the last one's");
        play(&mut p, "second", true);
        assert_eq!(wide(&p), Some(22));
        play(&mut p, "first", false);
        assert_eq!(wide(&p), Some(11), "the first again: at once");
        p.set(Which::Now, &json!({ "type": "clear" }), &json!({}));
        assert_eq!(wide(&p), None);
    }
}
