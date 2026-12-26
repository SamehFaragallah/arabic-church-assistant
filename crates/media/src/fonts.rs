//! Fonts for the web display, downloaded once from Google Fonts and kept in data\fonts so the display works offline:
//! data\fonts\<key>.css (pointing at /fonts/files/...) and data\fonts\files\*.
use crate::{http, lock};
use aca_host::{Host, Module, Request, Response};
use regex::Regex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, Weak};

pub const FONT_FAMILIES: [(&str, &str); 10] = [
    ("naskh", "family=Noto+Naskh+Arabic:wght@400;700"),
    ("amiri", "family=Amiri:wght@400;700"),
    ("scheherazade", "family=Scheherazade+New:wght@400;700"),
    ("cairo", "family=Cairo:wght@400;700"),
    ("tajawal", "family=Tajawal:wght@400;700"),
    ("readex", "family=Readex+Pro:wght@400;600"),
    ("kufi", "family=Noto+Kufi+Arabic:wght@400;700"),
    ("jomhuria", "family=Jomhuria"),
    ("ui", "family=IBM+Plex+Sans:wght@400;500;600&family=IBM+Plex+Sans+Arabic:wght@400;500;600"),
    ("en", "family=EB+Garamond:ital@0;1"),
];
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36";

type Job = Arc<(Mutex<Option<bool>>, Condvar)>;

pub struct Fonts {
    host: Arc<dyn Host>,
    me: Weak<Fonts>,
    /// Google Fonts' CSS (`https://fonts.googleapis.com`) and its files (`https://fonts.gstatic.com`)
    pub css_base: String,
    pub files_base: String,
    jobs: Mutex<HashMap<String, Job>>,
}

impl Fonts {
    pub fn new(host: Arc<dyn Host>) -> Arc<Self> {
        Self::with(host, "https://fonts.googleapis.com", "https://fonts.gstatic.com")
    }
    pub fn with(host: Arc<dyn Host>, css_base: &str, files_base: &str) -> Arc<Self> {
        Arc::new_cyclic(|me| Fonts { host, me: me.clone(), css_base: css_base.into(), files_base: files_base.into(), jobs: Mutex::new(HashMap::new()) })
    }
    fn dir(&self) -> PathBuf {
        self.host.data().join("fonts")
    }
    fn family(key: &str) -> Option<&'static str> {
        FONT_FAMILIES.iter().find(|f| f.0 == key).map(|f| f.1)
    }

    /// Downloads a font once (its CSS and files); true when it is on this PC. Asked for while it is being downloaded:
    /// the same answer.
    pub fn cache_font(&self, key: &str) -> bool {
        let Some(family) = Self::family(key) else { return false };
        if self.dir().join(format!("{key}.css")).exists() {
            return true;
        }
        let (job, mine) = {
            let mut jobs = lock(&self.jobs);
            match jobs.get(key) {
                Some(j) => (j.clone(), false),
                None => {
                    let j: Job = Arc::new((Mutex::new(None), Condvar::new()));
                    jobs.insert(key.into(), j.clone());
                    (j, true)
                }
            }
        };
        if !mine {
            let mut done = lock(&job.0);
            while done.is_none() {
                done = job.1.wait(done).unwrap_or_else(|e| e.into_inner());
            }
            return done.unwrap_or(false);
        }
        let ok = self.download(key, family).is_ok();
        lock(&self.jobs).remove(key);
        *lock(&job.0) = Some(ok);
        job.1.notify_all();
        ok
    }
    fn download(&self, key: &str, family: &str) -> Result<(), String> {
        let files = self.dir().join("files");
        std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
        let res = http::get(&format!("{}/css2?{family}&display=swap", self.css_base), 15000, &[("User-Agent", UA)])?;
        if !res.ok() {
            return Err(format!("HTTP {}", res.status));
        }
        let mut css = res.text();
        let re = Regex::new(&format!(r"url\(({}/[^)]+)\)", regex::escape(&self.files_base))).map_err(|e| e.to_string())?;
        let mut urls: Vec<String> = Vec::new();
        for c in re.captures_iter(&css) {
            if !urls.contains(&c[1].to_string()) {
                urls.push(c[1].to_string());
            }
        }
        for u in urls {
            let name: String = u[self.files_base.len() + 1..]
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
                .collect();
            let dest = files.join(&name);
            if !dest.exists() {
                let r = http::get(&u, 30000, &[])?;
                if !r.ok() {
                    return Err(format!("HTTP {}", r.status));
                }
                std::fs::write(&dest, &r.body).map_err(|e| e.to_string())?;
            }
            css = css.replace(&u, &format!("/fonts/files/{name}"));
        }
        std::fs::write(self.dir().join(format!("{key}.css")), css).map_err(|e| e.to_string())
    }
    /// On a thread of its own (the server calls this when the `font` setting changes, as the old one did).
    pub fn cache_soon(&self, key: &str) {
        if let Some(me) = self.me.upgrade() {
            let key = key.to_string();
            std::thread::spawn(move || me.cache_font(&key));
        }
    }
    /// Every font: the consoles', the display's chosen one, the English one, then all the others.
    pub fn cache_all(&self) {
        let chosen = self.host.setting("font").as_str().map(str::to_string).unwrap_or_default();
        for key in ["ui", chosen.as_str(), "en"].into_iter().chain(FONT_FAMILIES.iter().map(|f| f.0)) {
            self.cache_font(key);
        }
    }
}

impl Module for Fonts {
    fn name(&self) -> &'static str {
        "fonts"
    }
    /// `/fonts/<key>.css` and `/fonts/files/<name>` (whatever the method, as the old server matched them)
    fn handle(&self, req: &Request) -> Option<Response> {
        let p = req.path.as_str();
        if let Some(key) = p.strip_prefix("/fonts/").and_then(|k| k.strip_suffix(".css")) {
            if !key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase()) && Self::family(key).is_some() {
                let css = self.dir().join(format!("{key}.css"));
                if css.is_file() {
                    return Some(Response::file(css, "text/css; charset=utf-8").header("Cache-Control", "no-cache"));
                }
                self.cache_soon(key);
                return Some(Response::new(200, "text/css; charset=utf-8", "/* font not downloaded yet */").header("Cache-Control", "no-store"));
            }
        }
        if let Some(name) = p.strip_prefix("/fonts/files/") {
            if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) {
                let f = self.dir().join("files").join(name);
                if name != "." && name != ".." && f.is_file() {
                    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
                    let mime = match ext.as_str() {
                        "woff2" => "font/woff2",
                        "woff" => "font/woff",
                        "ttf" => "font/ttf",
                        "css" => "text/css; charset=utf-8",
                        _ => "application/octet-stream",
                    };
                    return Some(Response::file(f, mime).header("Cache-Control", "max-age=31536000"));
                }
                return Some(Response::new(404, "text/plain; charset=utf-8", Vec::new()));
            }
        }
        None
    }
    /// The fonts downloaded at the start (on a thread of their own).
    fn start(&self) {
        if let Some(me) = self.me.upgrade() {
            std::thread::spawn(move || me.cache_all());
        }
    }
}
