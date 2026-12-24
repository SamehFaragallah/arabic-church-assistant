//! The server's parts (`aca_server::parts`) filled from the other crates: the playlists, English and the fonts from
//! media; the song search and the hymn titles from songs; translation, reports and the tunnel from net (`crate::net`).
use aca_host::Host;
use aca_media::Media;
use aca_server::Server;
use aca_speech_api::SpeechEngine;
use serde_json::Value;
use aca_songs::{SongIndex, Video};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The playlists (server.js 1204-1431).
pub struct MediaVideos(pub Arc<Media>);
impl aca_server::Videos for MediaVideos {
    fn library(&self) -> Value {
        self.0.playlists.public_library()
    }
    fn youtube_search(&self, q: &str) -> Result<Value, String> {
        self.0.playlists.search(q).map(|s| s.to_json())
    }
    fn add_video(&self, id: &str) -> Result<(), String> {
        self.0.playlists.add_video(id)
    }
    /// `VE.splitTitle(v.title)[0]` of every video in the playlists, at most 40 letters.
    fn hymn_titles(&self) -> Vec<String> {
        let lib = self.0.playlists.public_library();
        let mut out = Vec::new();
        for p in lib.get("playlists").and_then(Value::as_array).into_iter().flatten() {
            for v in p.get("videos").and_then(Value::as_array).into_iter().flatten() {
                let t = hymn_title(v.get("title").and_then(Value::as_str).unwrap_or(""));
                if !t.is_empty() && t.encode_utf16().count() <= 40 {
                    out.push(t);
                }
            }
        }
        out
    }
}

/// `(VE.splitTitle(title)[0] || '').trim()`
pub fn hymn_title(title: &str) -> String {
    aca_songs::title::split_title(title).first().map(|t| t.trim().to_string()).unwrap_or_default()
}

/// `songIndexForPhone()`: the song rules' `SongIndex` over the video database (each video once), made when first asked
/// and made again after the database changed (the old `phoneSongIdx = null` in `songsChanged`).
pub struct SongSearch {
    media: Arc<Media>,
    index: Mutex<Option<(u64, Arc<SongIndex>)>>,
}
impl SongSearch {
    pub fn new(media: Arc<Media>) -> Self {
        SongSearch { media, index: Mutex::new(None) }
    }
    fn index(&self) -> Arc<SongIndex> {
        let changes = self.media.videos.changes();
        let mut g = self.index.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, i)) = g.as_ref().filter(|(c, _)| *c == changes) {
            return i.clone();
        }
        let text = |v: &Value| match v {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            v => v.to_string(),
        };
        let videos = self.media.videos.videos().into_iter().map(|(id, title, _)| Video::new(text(&id), text(&title))).collect();
        let i = Arc::new(SongIndex::new(videos));
        *g = Some((changes, i.clone()));
        i
    }
}
impl aca_server::SongSearch for SongSearch {
    /// `songIndexForPhone().search(q, n)`: `[{ id, title }]`, best first
    fn search(&self, q: &str, n: usize) -> Vec<Value> {
        self.index().search(q, Some(n)).into_iter().map(|v| serde_json::json!({ "id": v.id, "title": v.title })).collect()
    }
}

/// English on the screen (server.js 1555-1780).
pub struct MediaEnglish(pub Arc<Media>);
impl aca_server::English for MediaEnglish {
    fn fums_report(&self, token: &str) {
        self.0.english.fums_report(token);
    }
    fn keys_changed(&self) {
        self.0.english.clear_verse_cache();
    }
}

/// The display's fonts (server.js 1154-1203).
pub struct MediaFonts(pub Arc<Media>);
impl aca_server::Fonts for MediaFonts {
    fn font_chosen(&self, key: &str) {
        self.0.fonts.cache_soon(key);
    }
}

/// The running app as media sees it: the server, and when the playlists change (the `videos` event) the paid speech
/// service's hints are made again from the hymn titles (the old server made them at every `applySpeechSettings()`).
pub struct MediaHost(pub Arc<Server>);
impl Host for MediaHost {
    fn root(&self) -> &Path {
        self.0.root()
    }
    fn data(&self) -> &Path {
        self.0.data()
    }
    fn version(&self) -> &str {
        self.0.version()
    }
    fn setting(&self, key: &str) -> Value {
        Host::setting(&*self.0, key)
    }
    fn secret(&self, name: &str) -> String {
        Host::secret(&*self.0, name)
    }
    fn change_settings(&self, patch: Value) {
        Host::change_settings(&*self.0, patch);
    }
    fn broadcast(&self, event: &str, data: &Value) {
        Host::broadcast(&*self.0, event, data);
        if event == "videos" {
            // (on a thread of its own: media may still hold its playlists while it tells)
            let s = Arc::downgrade(&self.0);
            std::thread::spawn(move || {
                if let Some(s) = s.upgrade() {
                    s.refresh_keyterms();
                }
            });
        }
    }
    fn log_line(&self, tag: &str, text: &str) {
        Host::log_line(&*self.0, tag, text);
    }
    fn history(&self, kind: &str, data: Value) {
        Host::history(&*self.0, kind, data);
    }
    fn notice(&self, id: &str, text: &str, ms: u64) {
        Host::notice(&*self.0, id, text, ms);
    }
    fn clear_notice(&self, id: &str) {
        Host::clear_notice(&*self.0, id);
    }
    fn screen(&self) -> Value {
        Host::screen(&*self.0)
    }
    fn set_screen(&self, next: Value, why: &str) {
        Host::set_screen(&*self.0, next, why);
    }
    fn speech(&self) -> Arc<dyn SpeechEngine> {
        Host::speech(&*self.0)
    }
}

/// Every part the server calls.
pub fn parts(media: &Arc<Media>, net: &crate::net::Net) -> aca_server::Parts {
    let (translator, reports, tunnel) = net.parts();
    aca_server::Parts {
        translator,
        reports,
        tunnel,
        videos: Arc::new(MediaVideos(media.clone())),
        songs: Arc::new(SongSearch::new(media.clone())),
        english: Arc::new(MediaEnglish(media.clone())),
        fonts: Arc::new(MediaFonts(media.clone())),
    }
}
