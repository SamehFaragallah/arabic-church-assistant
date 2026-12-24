//! Bibles (server.js 83-219, 1838-1849). Arabic: the getBible copy of the Smith & Van Dyck text has the full printed
//! tashkeel and hamzas; the plain copy (no hamza/tashkeel) is only a fallback. They come with the app (`data\` in the
//! app's folder); a data folder of a church that has its own copies (the old app downloaded them there) is used first.
//! The program people get has them packed (`<name>.gz`, gzip: 21 Dec 2026, 28.3 MB -> 7.4 MB of the app's folder); a
//! plain `<name>` (the workspace's, or a church's own copy) is taken first where both are.
use crate::{Server, lk};
use aca_host::Response;
use aca_text::Bible;
use std::collections::HashMap;
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

/// key -> its file
pub const FILES: [(&str, &str); 6] = [("arFull", "ar_vandyke.json"), ("arPlain", "ar_svd.json"), ("en", "en_kjv.json"), ("bsb", "en_bsb.json"),
    ("web", "en_web.json"), ("asv", "en_asv.json")];
/// version -> the key of the English Bible that comes with the app
pub const ENGLISH_BUILT_IN: [(&str, &str); 4] = [("kjv", "en"), ("bsb", "bsb"), ("web", "web"), ("asv", "asv")];

impl Server {
    /// `bibleFile(key)` where it is (the data folder's, else the app's)
    pub fn bible_file(&self, key: &str) -> Option<PathBuf> {
        let name = FILES.iter().find(|(k, _)| *k == key)?.1;
        copies(&self.data_dir(), name).into_iter().chain(copies(&self.root_dir().join("data"), name))
            .find(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 100_000) && readable(p))
    }
    /// `haveBible(key)`
    pub fn have_bible(&self, key: &str) -> bool {
        self.bible_file(key).is_some()
    }
    /// The best Arabic copy there is.
    pub fn arabic_file(&self) -> Option<PathBuf> {
        self.bible_file("arFull").or_else(|| self.bible_file("arPlain"))
    }
    /// `remoteBible()`: the Arabic Bible for the phone's Bible picker (and the verses after the one on the screen), read
    /// once, the first time it is needed
    pub fn remote_bible(&self) -> Option<Arc<Bible>> {
        let mut b = lk(&self.bible);
        if b.is_none() {
            let file = self.arabic_file()?;
            let txt = read_bible(&file).ok()?;
            *b = Some(Arc::new(Bible::from_json(txt.strip_prefix('\u{FEFF}').unwrap_or(&txt)).ok()?));
        }
        b.clone()
    }
}

/// A Bible's file in a folder: plain, then packed.
fn copies(dir: &Path, name: &str) -> [PathBuf; 2] {
    [dir.join(name), dir.join(format!("{name}.gz"))]
}

fn packed(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gz"))
}

/// A Bible file's text, unpacked when it is packed.
pub fn read_bible(p: &Path) -> std::io::Result<String> {
    if !packed(p) {
        return std::fs::read_to_string(p);
    }
    let mut txt = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(p)?).read_to_string(&mut txt)?;
    Ok(txt)
}

/// `GET /api/bible/ar|en`: the file as it is. A packed one goes out packed to a client that takes gzip (browsers), and
/// unpacked to one that does not (the app's own client); `X-Bible-Edition` names the edition as before (`ar_vandyke.json`).
pub(crate) fn bible_response(f: &Path, accept_encoding: Option<&str>) -> Response {
    const JSON: &str = "application/json; charset=utf-8";
    let name = f.file_name().map(|n| n.to_string_lossy().trim_end_matches(".gz").to_string()).unwrap_or_default();
    let r = if !packed(f) {
        Response::file(f, JSON)
    } else if takes_gzip(accept_encoding) {
        Response::file(f, JSON).header("Content-Encoding", "gzip").header("Vary", "Accept-Encoding")
    } else {
        match read_bible(f) {
            Ok(t) => Response::new(200, JSON, t.into_bytes()).header("Vary", "Accept-Encoding"),
            Err(e) => return Response::error(500, &format!("The Bible could not be read: {e}")),
        }
    };
    r.header("Cache-Control", "no-cache").header("X-Bible-Edition", &name)
}

/// `Accept-Encoding` names gzip (or `*`) without `q=0`.
fn takes_gzip(h: Option<&str>) -> bool {
    h.unwrap_or("").split(',').any(|e| {
        let mut parts = e.split(';');
        let coding = parts.next().unwrap_or("").trim();
        let refused = parts.any(|p| p.trim().strip_prefix("q=").is_some_and(|q| q.trim().parse::<f32>().is_ok_and(|q| q <= 0.0)));
        (coding.eq_ignore_ascii_case("gzip") || coding == "*") && !refused
    })
}

/// Whether a Bible file reads as JSON (one cut off in the middle does not: 21 Dec 2026, a copy in the data folder cut in
/// half was served as it was, and the old app did the same). Checked once for each file as it is now (length, date).
fn readable(p: &Path) -> bool {
    type Seen = HashMap<PathBuf, (u64, Option<SystemTime>, bool)>;
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let Ok(m) = std::fs::metadata(p) else { return false };
    let (len, at) = (m.len(), m.modified().ok());
    if let Some(&(l, a, ok)) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).get(p) {
        if l == len && a == at {
            return ok;
        }
    }
    // (a Bible that ships gzip-packed, <name>.json.gz, is taken by its header: its words are read where it is opened)
    let gz = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    let ok = std::fs::File::open(p).ok().is_some_and(|f| {
        let mut r = std::io::BufReader::with_capacity(1 << 16, f);
        if gz {
            return r.fill_buf().is_ok_and(|b| b.starts_with(&[0x1F, 0x8B]));
        }
        if r.fill_buf().is_ok_and(|b| b.starts_with(b"\xEF\xBB\xBF")) {
            r.consume(3);
        }
        serde_json::from_reader::<_, serde::de::IgnoredAny>(r).is_ok()
    });
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert(p.to_path_buf(), (len, at, ok));
    ok
}

impl Server {
    /// What a church must hear about at the start (the log, and a notice that stays): a Bible in the data folder that is
    /// damaged (the app's own copy is used instead), and what the app's folder lacks that nothing can stand in for. The
    /// old app downloaded a missing Bible; this one has no download, so the operator is told to install the app again.
    pub(crate) fn check_app_files(&self) {
        for (_, name) in FILES {
            for p in copies(&self.data_dir(), name) {
                if std::fs::metadata(&p).is_ok_and(|m| m.len() > 100_000) && !readable(&p) {
                    let shipped = copies(&self.root_dir().join("data"), name);
                    let instead = if !shipped.contains(&p) { "the copy that came with the app is used" } else { "it cannot be used" };
                    let file = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.log(&format!("  {file} in the data folder is damaged (cut off?): {instead}."));
                }
            }
        }
        let mut missing = Vec::new();
        if self.arabic_file().is_none() {
            missing.push(("the Arabic Bible", "data\\ar_vandyke.json: no verse can be found or shown"));
        }
        if !self.root_dir().join("web").join("remote.html").is_file() {
            missing.push(("the web pages", "web\\: the phone remote, the viewer and the web display cannot open"));
        }
        let songs = [self.data_dir().join("lyrics.json"), self.data_dir().join("lyrics-source.sqlite"), self.root_dir().join("data").join("songs.db")];
        if !songs.iter().any(|p| p.is_file()) {
            missing.push(("the song database", "data\\songs.db: no song's words can be shown until one is added"));
        }
        for (what, why) in &missing {
            self.log(&format!("  Missing from the app's folder: {what} ({why})."));
        }
        if !missing.is_empty() {
            let what: Vec<&str> = missing.iter().map(|m| m.0).collect();
            self.notice_with("app-files", &format!("Missing from the app's folder: {}. Install the app again.", what.join(", ")), None, 0);
        }
    }
}
