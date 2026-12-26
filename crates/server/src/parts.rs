//! What the server needs from the parts of the app that are not its own (other crates), each as a small trait with a
//! do-nothing default, so the server runs and is tested alone. They are wired when all crates are done
//! (`Server::set_parts`). Each names the old function it stands for.
use serde_json::{Value, json};
use std::sync::Arc;

/// translate.js (`createTranslator`): the phones' translation, put into a language here once for every phone.
pub trait Translator: Send + Sync {
    /// Whether there is a translator at all (without one the phones get no translation, and no errors).
    fn available(&self) -> bool {
        false
    }
    /// `translator.together(texts, lang, { before })`: one passage, each text after the ones before it for its meaning.
    /// One answer per text: `{ en, roman }`, `{ error }` or `{ retryIn }` (ms: Google refused for now).
    fn together(&self, _texts: &[String], _lang: &str, _before: &[String]) -> Result<Vec<Value>, String> {
        Err("Translation is not available.".into())
    }
    /// `together`'s answer when it is kept already, without asking for it (None: it is not)
    fn kept(&self, _texts: &[String], _lang: &str) -> Option<Vec<Value>> {
        None
    }
    /// `translator.lines(texts, lang)`: each text on its own.
    fn lines(&self, _texts: &[String], _lang: &str) -> Result<Vec<Value>, String> {
        Err("Translation is not available.".into())
    }
}

/// reports.js (`createReporter`): recordings and the day's log to the developer.
pub trait Reports: Send + Sync {
    /// `reporter.settingChanged(before, settings)`
    fn setting_changed(&self, _before: &Value, _after: &Value) {}
    /// `reporter.listeningEnded(since, now)` (ms since 1970)
    fn listening_ended(&self, _since: u64, _now: u64) {}
    /// `reporter.recordingEnded(r)`: `{ file, on: false, seconds }`
    fn recording_ended(&self, _r: &Value) {}
}

/// tunnel.js (`createTunnel`): the phone remote from any network.
pub trait Tunnel: Send + Sync {
    /// `tunnel.status()`: `{ state, url, ... }`; `url` is the remote's address with its code (`…/remote#…`) while it is on.
    fn status(&self) -> Value {
        json!({ "state": "off", "url": "" })
    }
    /// `isToken(code)`: the code from the QR code (the tunnel's server asks it for every call of the remote).
    fn is_token(&self, _code: &str) -> bool {
        false
    }
    /// The same tunnel for the page that only adds pictures (24 Dec 2026): `{ state, message, url }`, `url` its address
    /// with a code of its own.
    fn pictures(&self) -> Value {
        json!({ "state": "error", "message": "", "url": null })
    }
    /// Opened for the pictures (or left open): back when it is, or could not be.
    fn open_pictures(&self) {}
    fn is_pictures_code(&self, _code: &str) -> bool {
        false
    }
    /// And for the page that makes a phone the microphone (26 Dec 2026), the same way.
    fn mic(&self) -> Value {
        json!({ "state": "error", "message": "", "url": null })
    }
    fn open_mic(&self) {}
    fn is_mic_code(&self, _code: &str) -> bool {
        false
    }
}

/// The YouTube playlists (server.js 1204-1431, crate media).
pub trait Videos: Send + Sync {
    /// `publicLibrary()`: `{ playlists: [{ id, url, title, fetchedAt, partial, error, videos: [{ id, title, duration, … }] }] }`
    fn library(&self) -> Value {
        json!({ "playlists": [] })
    }
    /// `youtubeSearch(q)`: `{ videos, corrected }`
    fn youtube_search(&self, _q: &str) -> Result<Value, String> {
        Err("YouTube is not available here.".into())
    }
    /// `addToLibrary('https://www.youtube.com/watch?v=' + id)` with `saveVideoLib()`, `syncPlaylistSetting()` and the
    /// `videos` event.
    fn add_video(&self, _id: &str) -> Result<(), String> {
        Err("YouTube is not available here.".into())
    }
    /// `VE.splitTitle(v.title)[0]` of every video in the playlists (hymn titles for the paid speech service's hints).
    fn hymn_titles(&self) -> Vec<String> {
        Vec::new()
    }
}

/// `songIndexForPhone().search(q, n)`: the engine's `SongIndex` (crate songs) over the video database (crate media).
pub trait SongSearch: Send + Sync {
    /// `[{ id, title }]`, best first
    fn search(&self, _q: &str, _n: usize) -> Vec<Value> {
        Vec::new()
    }
}

/// English on the screen (server.js 1555-1780, crate media).
pub trait English: Send + Sync {
    /// `fumsReport(token)`: API.Bible's text went on the screen (a view, reported to them).
    fn fums_report(&self, _token: &str) {}
    /// `verseCache.clear()`: the Bible keys changed.
    fn keys_changed(&self) {}
}

/// Fonts (server.js 1154-1203, crate media).
pub trait Fonts: Send + Sync {
    /// `cacheFont(key)`: the display's font was changed.
    fn font_chosen(&self, _key: &str) {}
}

pub struct Nothing;
impl Translator for Nothing {}
impl Reports for Nothing {}
impl Tunnel for Nothing {}
impl Videos for Nothing {}
impl SongSearch for Nothing {}
impl English for Nothing {}
impl Fonts for Nothing {}

/// The other parts, as the server calls them.
#[derive(Clone)]
pub struct Parts {
    pub translator: Arc<dyn Translator>,
    pub reports: Arc<dyn Reports>,
    pub tunnel: Arc<dyn Tunnel>,
    pub videos: Arc<dyn Videos>,
    pub songs: Arc<dyn SongSearch>,
    pub english: Arc<dyn English>,
    pub fonts: Arc<dyn Fonts>,
}

impl Default for Parts {
    fn default() -> Self {
        let n = Arc::new(Nothing);
        Parts { translator: n.clone(), reports: n.clone(), tunnel: n.clone(), videos: n.clone(), songs: n.clone(), english: n.clone(), fonts: n }
    }
}
