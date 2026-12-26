//! What is on the screen and how the display looks, from the server's `screen` and `settings` events (the same JSON
//! the web display gets: field names kept). Anything missing or of the wrong kind falls back to the old page's default.
use serde_json::{Map, Value};
use std::path::PathBuf;

/// JS truthiness.
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}
/// JS Number(v) (NaN as None).
pub fn number(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() { Some(0.0) } else { t.parse::<f64>().ok() }
        }
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Null => Some(0.0),
        _ => None,
    }
    .filter(|x| x.is_finite())
}
/// `String(v || '')`
pub fn string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) if truthy(v) => n.to_string(),
        Some(Value::Bool(true)) => "true".into(),
        _ => String::new(),
    }
}

/// A verse's number and words.
#[derive(Debug, Clone, PartialEq)]
pub struct VerseText {
    pub n: String,
    pub text: String,
}

fn verses(v: Option<&Value>) -> Vec<VerseText> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().map(|x| VerseText { n: string(x.get("n")), text: string(x.get("text")) }).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    /// a verse or a passage: `label`, `labelEn`, `verses`, `en`, `enVersion`, `forceEnglish`
    Show { label: String, label_en: String, verses: Vec<VerseText>, en: Vec<VerseText>, en_version: String, force_english: bool },
    /// a song's slide: `song.lines` (« ×2» at a line's end), `song.title`, `song.tag`; for Tasbe7na's look `song.look`: the
    /// sign before its part ("1", "ق"), whether it is the chorus, and where what is sung again begins and ends (line,
    /// letter, times; 0: it begins)
    Lyrics { title: String, tag: String, lines: Vec<String>, slide: f64, total: f64, lead: String, chorus: bool, marks: Vec<(usize, usize, u32)> },
    /// the operator's own message: `title`, `text`
    Message { title: String, text: String },
    /// a picture: `image.name`, `url`, `zoom` (1 whole), `x`, `y` (0..1: the point in the middle of the screen), `turn`
    /// (quarter turns clockwise)
    Image { name: String, url: String, zoom: f64, x: f64, y: f64, turn: u8 },
    /// a display link: `link.url` as a QR code, and the address
    Link { kind: String, url: String },
    /// a YouTube video (played by a web view over the black)
    Video { id: String, title: String, paused: bool },
    /// nothing (`clear`, or a kind the page does not draw)
    Clear,
}

impl Screen {
    /// As the page's onScreen() takes it.
    pub fn from_json(sc: &Value) -> Screen {
        let ty = sc.get("type").and_then(Value::as_str).unwrap_or("");
        let o = |k: &str| sc.get(k);
        if ty == "video" && truthy(o("video")) {
            let v = o("video");
            return Screen::Video {
                id: string(v.and_then(|v| v.get("id"))),
                title: string(v.and_then(|v| v.get("title"))),
                paused: truthy(o("paused")),
            };
        }
        if ty == "image" && truthy(o("image")) {
            let i = o("image");
            let g = |k: &str| i.and_then(|i| i.get(k));
            let at = |k: &str| if g(k).is_none_or(Value::is_null) { 0.5 } else { number(g(k)).unwrap_or(0.5) };
            return Screen::Image {
                name: string(g("name")),
                url: string(g("url")),
                zoom: number(g("zoom")).filter(|z| *z > 0.0).unwrap_or(1.0),
                x: at("x"),
                y: at("y"),
                turn: number(g("turn")).map_or(0, |t| t as i64 & 3) as u8,
            };
        }
        if ty == "link" && truthy(o("link").and_then(|l| l.get("url"))) {
            let l = o("link");
            // ("pictures-seen": people see each other's photos on its page)
            let seen = if truthy(l.and_then(|l| l.get("see"))) { "-seen" } else { "" };
            return Screen::Link { kind: string(l.and_then(|l| l.get("kind"))) + seen, url: string(l.and_then(|l| l.get("url"))) };
        }
        match ty {
            "lyrics" if truthy(o("song")) => {
                let s = o("song");
                let g = |k: &str| s.and_then(|s| s.get(k));
                let look = |k: &str| g("look").and_then(|l| l.get(k));
                let mark = |m: &Value| Some((m.get(0)?.as_u64()? as usize, m.get(1)?.as_u64()? as usize, m.get(2)?.as_u64()? as u32));
                Screen::Lyrics {
                    lead: string(look("lead")),
                    chorus: truthy(look("chorus")),
                    marks: look("marks").and_then(Value::as_array).map(|a| a.iter().filter_map(mark).collect()).unwrap_or_default(),
                    title: string(g("title")),
                    tag: string(g("tag")),
                    lines: g("lines").and_then(Value::as_array).map(|a| a.iter().map(|x| string(Some(x))).collect()).unwrap_or_default(),
                    slide: number(g("slide")).unwrap_or(0.0),
                    total: number(g("total")).unwrap_or(0.0),
                }
            }
            "message" => Screen::Message { title: string(o("title")), text: string(o("text")) },
            "show" | "lyrics" => Screen::Show {
                label: string(o("label")),
                label_en: string(o("labelEn")),
                verses: verses(o("verses")),
                en: verses(o("en")),
                en_version: string(o("enVersion")),
                force_english: truthy(o("forceEnglish")),
            },
            _ => Screen::Clear,
        }
    }
}

/// The display settings as the page uses them (its `cfg`: Settings, merged as each `settings` event comes).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplaySettings {
    cfg: Map<String, Value>,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        let cfg = serde_json::json!({ "font": "naskh", "layout": "full", "background": "dark", "showEnglish": false,
            "textSize": 1, "lineSpacing": 1, "tashkeel": true, "transition": "rise", "transitionMs": 450, "showReference": true,
            "textBold": 0, "showSongName": true, "slideLook": "own" });
        DisplaySettings { cfg: cfg.as_object().cloned().unwrap_or_default() }
    }
}

impl DisplaySettings {
    /// `cfg = Object.assign(cfg, settings)` (a value that is not an object changes nothing).
    pub fn merge(&mut self, v: &Value) {
        if let Some(o) = v.as_object() {
            for (k, x) in o {
                self.cfg.insert(k.clone(), x.clone());
            }
        }
    }
    fn get(&self, k: &str) -> Option<&Value> {
        self.cfg.get(k)
    }
    pub fn font_key(&self) -> String {
        string(self.get("font"))
    }
    pub fn font(&self) -> &'static aca_ui::fonts::ArabicFont {
        aca_ui::fonts::arabic_font(if self.tasbe7na() { "jomhuria" } else { self.cfg.get("font").and_then(Value::as_str).unwrap_or("naskh") })
    }
    /// slides as the Tasbe7na app shows them
    pub fn tasbe7na(&self) -> bool {
        self.get("slideLook").and_then(Value::as_str) == Some("tasbe7na")
    }
    pub fn lower(&self) -> bool {
        self.get("layout").and_then(Value::as_str) == Some("lower")
    }
    /// "dark" (the default gradient), "black", "light", "transparent", "green"
    pub fn background(&self) -> &str {
        match self.get("background").and_then(Value::as_str) {
            Some(b @ ("black" | "light" | "transparent" | "green")) => b,
            _ => "dark",
        }
    }
    pub fn show_english(&self) -> bool {
        truthy(self.get("showEnglish"))
    }
    /// `--scale: c.textSize || 1`
    pub fn text_size(&self) -> f32 {
        if !truthy(self.get("textSize")) {
            return 1.0;
        }
        number(self.get("textSize")).filter(|x| *x > 0.0).map_or(1.0, |x| x as f32)
    }
    /// Settings → Display → Line spacing: 0.7 to 1.3
    pub fn line_spacing(&self) -> f32 {
        let n = number(self.get("lineSpacing")).filter(|x| *x != 0.0).unwrap_or(1.0);
        n.clamp(0.7, 1.3) as f32
    }
    pub fn tashkeel(&self) -> bool {
        truthy(self.get("tashkeel"))
    }
    /// `c.showReference !== false`
    pub fn show_reference(&self) -> bool {
        self.get("showReference") != Some(&Value::Bool(false))
    }
    /// the song's name and «القرار» under a song's words (off: larger words)
    pub fn show_song_name(&self) -> bool {
        self.get("showSongName") != Some(&Value::Bool(false))
    }
    /// how bold the Arabic words are: 0 as the font is, 1 its bold, 2 as much heavier again
    pub fn boldness(&self) -> f32 {
        number(self.get("textBold")).unwrap_or(0.0).clamp(0.0, 2.0) as f32
    }
    /// "rise", "fade", "slideup", "slide", "zoom", "none" (unknown: rise)
    pub fn transition(&self) -> &str {
        match self.get("transition").and_then(Value::as_str) {
            Some(t @ ("fade" | "slideup" | "slide" | "zoom" | "none")) => t,
            _ => "rise",
        }
    }
    /// transMs(): 0 for none, else transitionMs within 0..3000 (450 when it is not a number)
    pub fn transition_ms(&self) -> f32 {
        if self.get("transition").and_then(Value::as_str) == Some("none") {
            return 0.0;
        }
        number(self.get("transitionMs")).map_or(450.0, |x| x.clamp(0.0, 3000.0) as f32)
    }
}

/// What the display shows and how.
#[derive(Debug, Clone, Default)]
pub struct DisplayState {
    pub screen: Option<Screen>,
    pub settings: DisplaySettings,
    /// the `at` of the last screen taken (an older one coming late is left out)
    pub last_at: f64,
    /// where pictures are (the server's data\images)
    pub images_dir: Option<PathBuf>,
    /// the picture is moved by a hand just now: drawn where it is, without a glide there
    pub still: bool,
    /// drawn for a page's preview (the console's On screen): a video shows its picture and title instead of black
    pub preview: bool,
    /// that video's picture (YouTube's mqdefault, decoded), when the preview's owner has it: (handle, width, height)
    pub video_picture: Option<(iced::widget::image::Handle, u32, u32)>,
}

impl DisplayState {
    /// A `screen` event. False when it was older than the one up.
    pub fn apply_screen(&mut self, sc: &Value) -> bool {
        let at = number(sc.get("at")).unwrap_or(0.0);
        if at != 0.0 && at < self.last_at {
            return false;
        }
        if at != 0.0 {
            self.last_at = at;
        }
        self.screen = Some(Screen::from_json(sc));
        true
    }
    /// A `settings` event.
    pub fn apply_settings(&mut self, s: &Value) {
        self.settings.merge(s);
    }
    /// The file of the picture on the screen, if one is.
    pub fn picture_path(&self) -> Option<PathBuf> {
        let Some(Screen::Image { name, .. }) = &self.screen else { return None };
        self.picture_file(name)
    }
    /// The file of a picture: one of data\images, or a presentation's slide, which is beside them (data\decks, `deck~…`).
    pub fn picture_file(&self, name: &str) -> Option<PathBuf> {
        let dir = self.images_dir.as_ref()?;
        let n = std::path::Path::new(name).file_name()?;
        if n.to_string_lossy().starts_with("deck~") { Some(dir.parent()?.join("decks").join(n)) } else { Some(dir.join(n)) }
    }
    /// A state from a file holding `{"screen": …, "settings": …}` (or a screen alone); pictures next to it in `images`.
    pub fn from_file(path: &std::path::Path) -> Result<DisplayState, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut st = DisplayState::default();
        if let Some(s) = v.get("settings") {
            st.apply_settings(s);
        }
        st.apply_screen(v.get("screen").unwrap_or(&v));
        st.images_dir = path.parent().map(|p| p.join("images"));
        Ok(st)
    }
}
