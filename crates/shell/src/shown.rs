//! The display as the program draws it: in its own window (from the server's events, with the change from one slide to
//! the next), small in the console (`ConsolePreview`: the page's two iframes of /display?obs=1&embed=1) and in Settings
//! (/display?sample=1: a sample verse with the settings being changed, "Try it" alternating two verses).
use aca_console::{Preview, Which};
use aca_display::{Anim, DisplayState, Plan, Transition, plan, view};
use iced::widget::responsive;
use iced::{Element, Size};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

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
    matches!(st.screen, Some(aca_display::Screen::Show { .. } | aca_display::Screen::Lyrics { .. } | aca_display::Screen::Message { .. }))
}

/// What is up, and the slide leaving while the next comes in.
#[derive(Default)]
pub struct Shown {
    pub st: DisplayState,
    version_no: u64,
    old: Option<(DisplayState, u64)>,
    trans: Option<Transition>,
    cache: Cache,
}

impl Shown {
    pub fn new(images: Option<PathBuf>) -> Shown {
        Shown { st: DisplayState { images_dir: images, ..DisplayState::default() }, ..Shown::default() }
    }
    /// A `screen` event (render(s)): the old slide leaves, the new one comes in.
    pub fn screen(&mut self, sc: &Value, now: Instant) {
        let was_on = is_slide(&self.st);
        let before = self.st.clone();
        if !self.st.apply_screen(sc) {
            return;
        }
        let old_gen = self.version_no;
        self.version_no += 1;
        self.old = was_on.then_some((before, old_gen));
        let t = Transition::new(&self.st, was_on, now);
        self.trans = (t.leaving || (is_slide(&self.st) && t.ms > 0.0)).then_some(t);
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
}
impl ConsolePreview {
    pub fn new(images: Option<PathBuf>, spot: Rc<crate::live::Spot>) -> ConsolePreview {
        let (mut now, mut next) = (Shown::new(images.clone()), Shown::new(images));
        (now.st.preview, next.st.preview) = (true, true);
        ConsolePreview { now, next, thumbs: None, came: std::sync::Arc::new(|| {}), pictures: Default::default(), asked: String::new(), spot }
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
                Some(aca_display::state::Screen::Video { id, .. }) => have.iter().find(|p| p.0 == *id).map(|(_, h, w, ht)| (h.clone(), *w, *ht)),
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
        if let Some(aca_display::state::Screen::Video { id, .. }) = &s.st.screen {
            let id = id.clone();
            self.fetch(&id);
        }
        self.apply();
    }
    /// (a picture that was fetched has come, or the page's video-status while it plays)
    fn video_at(&mut self, _status: &Value) {
        self.apply();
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
        let mut p = ConsolePreview::new(None, Default::default()).with_thumbs(from, move || tx.send(()).unwrap_or(()));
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
