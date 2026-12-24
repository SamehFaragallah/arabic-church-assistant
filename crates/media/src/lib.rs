//! The media parts of the app (the old server.js's): the church's YouTube playlists (`data\videos.json`), the video
//! database (`data\songs.json`), English on the screen (the ESV and API.Bible), the song database's words
//! (`data\songs.db` -> `data\lyrics.json`) and the display's fonts (`data\fonts`). Each part is a struct made with the
//! running app (`Host`); its operations are plain functions, and as a `Module` it answers the old HTTP routes with the
//! same JSON.
pub mod english;
pub mod fonts;
pub mod http;
pub mod js;
pub mod lyrics;
pub mod playlists;
pub mod songdb;
pub mod youtube;

pub use english::English;
pub use fonts::Fonts;
pub use lyrics::Lyrics;
pub use playlists::Playlists;
pub use songdb::VideoDb;
pub use youtube::YouTube;

use aca_host::{Host, Module, Request, Response};
use serde_json::{Map, Value};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

/// The media parts together, one `Module` for the server (each part is also a `Module` of its own, and its functions are
/// there for the desktop program's own screens).
pub struct Media {
    pub playlists: Arc<Playlists>,
    pub videos: Arc<VideoDb>,
    pub english: Arc<English>,
    pub lyrics: Arc<Lyrics>,
    pub fonts: Arc<Fonts>,
}

/// Where the media parts reach the internet: the real services, or stand-ins (tests; a copy started to try the pages
/// without reaching any service).
#[derive(Clone, Debug)]
pub struct Services {
    /// `https://www.youtube.com`
    pub youtube: String,
    /// Google Fonts' CSS and its files
    pub fonts_css: String,
    pub fonts_files: String,
    /// the ESV, API.Bible and FUMS (`ESV_API_BASE`, `APIBIBLE_BASE`, `FUMS_BASE` as before)
    pub english: english::EnglishConfig,
}
impl Default for Services {
    fn default() -> Self {
        Services {
            youtube: youtube::YOUTUBE.into(),
            fonts_css: "https://fonts.googleapis.com".into(),
            fonts_files: "https://fonts.gstatic.com".into(),
            english: english::EnglishConfig::default(),
        }
    }
}
impl Services {
    /// Every service at one address (a stand-in on this computer).
    pub fn all_at(base: &str) -> Self {
        Services {
            youtube: base.into(),
            fonts_css: base.into(),
            fonts_files: base.into(),
            english: english::EnglishConfig { esv: base.into(), apibible: base.into(), fums: base.into(), ..Default::default() },
        }
    }
}

impl Media {
    pub fn new(host: Arc<dyn Host>) -> Self {
        Self::with(host, Services::default())
    }
    pub fn with(host: Arc<dyn Host>, services: Services) -> Self {
        let mut playlists = Playlists::new(host.clone());
        playlists.youtube.base = services.youtube.clone();
        let mut videos = VideoDb::new(host.clone());
        videos.youtube.base = services.youtube;
        Media {
            playlists: Arc::new(playlists),
            videos: Arc::new(videos),
            english: English::with(host.clone(), services.english),
            lyrics: Lyrics::new(host.clone()),
            fonts: Fonts::with(host, &services.fonts_css, &services.fonts_files),
        }
    }
}

impl Module for Media {
    fn name(&self) -> &'static str {
        "media"
    }
    fn handle(&self, req: &Request) -> Option<Response> {
        self.playlists
            .handle(req)
            .or_else(|| self.videos.handle(req))
            .or_else(|| self.english.handle(req))
            .or_else(|| self.lyrics.handle(req))
            .or_else(|| self.fonts.handle(req))
    }
    /// As the old server did once it was listening: the fonts downloaded, the playlists not read for 12 hours read again,
    /// the given lists put in and the video database's timers started, Tasbe7na's songs made ready (3 s), API.Bible's kept
    /// chapters read and the first request to it made.
    fn start(&self) {
        self.fonts.start();
        let p = self.playlists.clone();
        std::thread::spawn(move || p.refresh(true));
        self.videos.start_timers();
        self.lyrics.start();
        self.english.start();
    }
    /// The timers stopped, and what was waiting to be written (the song passes, API.Bible's chapters) written now.
    fn stop(&self) {
        self.videos.stop_timers();
        self.lyrics.flush();
        self.english.flush();
    }
}

/// A lock, also after a thread panicked holding it (what it guards is whole between changes).
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// An object of the fields that are there (`JSON.stringify` leaves out those that are undefined).
pub(crate) fn obj<const N: usize>(fields: [(&str, Option<Value>); N]) -> Value {
    let mut m = Map::new();
    for (k, v) in fields {
        if let Some(v) = v {
            m.insert(k.to_string(), v);
        }
    }
    Value::Object(m)
}

/// Writes a file whole and then puts it in place (never half a file), making its folder if needed.
pub(crate) fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
