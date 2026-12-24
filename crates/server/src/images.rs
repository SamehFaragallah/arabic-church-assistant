//! Pictures to show, kept on this PC (data\images: the church's own, never in the download). server.js 1971-1992,
//! 2045-2054, 2423-2486.
use crate::{Server, js, lk};
use aca_host::Response;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const IMAGE_EXT: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

fn ext_of(name: &str) -> String {
    // (path.extname: the last dot, not the first character)
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}
fn is_image(name: &str) -> bool {
    IMAGE_EXT.contains(&ext_of(name).as_str())
}
/// `path.basename`
fn basename(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

/// `encodeURIComponent`
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Server {
    fn image_dir(&self) -> PathBuf {
        self.data_dir().join("images")
    }
    /// `listImages()`: newest first
    pub fn list_images(&self) -> Vec<Value> {
        let Ok(rd) = std::fs::read_dir(self.image_dir()) else { return Vec::new() };
        let mut out: Vec<(f64, Value)> = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !is_image(&name) {
                continue;
            }
            let Ok(m) = e.metadata() else { return Vec::new() };
            let added = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
            out.push((added, json!({ "name": name, "size": m.len(), "added": js::round(added) as u64 })));
        }
        out.sort_by(|a, b| b.0.round().partial_cmp(&a.0.round()).unwrap_or(std::cmp::Ordering::Equal));
        out.into_iter().map(|(_, v)| v).collect()
    }
    /// `imageName(n)`: a picture's name as given, if it is one of them (never a path elsewhere)
    pub fn image_name(&self, n: Option<&Value>) -> Option<String> {
        let s = js::str_or(n, "");
        let b = basename(&s);
        (!b.is_empty() && is_image(b) && self.image_dir().join(b).is_file()).then(|| b.to_string())
    }
    /// `saveImageUpload(req, res, who)`: a picture added (the console: chosen, dropped or pasted; the phone remote:
    /// chosen from the phone), its bytes the body and its name in X-File-Name. who: said in the log after its name.
    pub fn save_image_upload(&self, body: &[u8], file_name: Option<&str>, content_type: Option<&str>, who: &str) -> Response {
        let raw = file_name.map(|n| percent_encoding::percent_decode_str(n).decode_utf8_lossy().into_owned()).unwrap_or_else(|| "picture".into());
        let mut ext = ext_of(basename(&raw));
        if !IMAGE_EXT.contains(&ext.as_str()) {
            let ct = content_type.unwrap_or("").split(';').next().unwrap_or("").trim().to_string();
            ext = match ct.as_str() {
                "image/png" => "png",
                "image/jpeg" => "jpg",
                "image/gif" => "gif",
                "image/webp" => "webp",
                "image/bmp" => "bmp",
                _ => "",
            }
            .into();
        }
        if ext.is_empty() {
            return Response::error(400, "Only pictures can be added: PNG, JPG, GIF, WebP or BMP.");
        }
        if body.len() as f64 > 40e6 {
            return Response::error(413, "That picture is too large (over 40 MB).");
        }
        let file = basename(&raw);
        let stem = match file.rfind('.') {
            Some(i) if i > 0 => &file[..i],
            _ => file,
        };
        let clean: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || "_-. ()".contains(c) || ('\u{0600}'..='\u{06FF}').contains(&c) { c } else { '_' }).collect();
        let mut base = js::slice(js::trim(&clean), 80);
        if base.is_empty() {
            base = "picture".into();
        }
        let dir = self.image_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut name = format!("{base}.{ext}");
        let mut k = 2;
        while dir.join(&name).exists() {
            name = format!("{base} ({k}).{ext}");
            k += 1;
        }
        if let Err(e) = std::fs::write(dir.join(&name), body) {
            return Response::error(500, &e.to_string());
        }
        self.log_line("app", &format!("Picture added: {name}{who}"));
        self.broadcast("images", &json!({ "images": self.list_images() }));
        Response::ok(&json!({ "name": name }))
    }
    /// `POST /api/images/remove`
    pub fn remove_image(&self, name: Option<&Value>) -> Response {
        let Some(name) = self.image_name(name) else { return Response::error(404, "That picture is not there.") };
        self.locked(|st, fx| {
            let on = st.screen.get("type").and_then(Value::as_str) == Some("image")
                && st.screen.get("image").and_then(|i| i.get("name")).and_then(Value::as_str) == Some(name.as_str());
            if on {
                self.set_screen_in(st, fx, crate::plan::obj(json!({ "type": "clear" })), "operator");
            }
        });
        if let Err(e) = std::fs::remove_file(self.image_dir().join(&name)) {
            return Response::error(500, &e.to_string());
        }
        self.broadcast("images", &json!({ "images": self.list_images() }));
        Response::ok(&json!({ "ok": true }))
    }
    /// `POST /api/image`: a picture on the screen: whole (zoom 1), or zoomed in on a part of it (x, y: where the middle
    /// of the screen is on the picture, 0 to 1 across and down)
    pub fn show_image(&self, b: &Value) -> Response {
        let Some(name) = self.image_name(b.get("name")) else { return Response::error(404, "That picture is not there.") };
        let num = |k: &str, lo: f64, hi: f64, d: f64| {
            let n = js::number(b.get(k));
            js::num(if n.is_finite() { lo.max(hi.min(n)) } else { d })
        };
        self.set_screen(json!({ "type": "image", "image": { "name": name, "url": format!("/images/{}", encode_uri_component(&name)),
            "zoom": num("zoom", 1.0, 8.0, 1.0), "x": num("x", 0.0, 1.0, 0.5), "y": num("y", 0.0, 1.0, 0.5) } }), "operator");
        Response::ok(&json!({ "ok": true }))
    }
    /// `GET /images/<name>`
    pub(crate) fn image_file(&self, name: &str) -> Option<PathBuf> {
        let n = self.image_name(Some(&json!(name)))?;
        Some(self.image_dir().join(n))
    }
    /// `sendThumb(res, n)`: a picture made small (320 wide, JPEG) for the phone's list; where it cannot be read, the
    /// picture itself
    pub fn thumb(&self, n: Option<&Value>) -> Response {
        let Some(name) = self.image_name(n) else { return Response::new(404, "text/plain", Vec::new()) };
        let file = self.image_dir().join(&name);
        let key = format!("{name}|{:?}", std::fs::metadata(&file).ok().and_then(|m| m.modified().ok()));
        let cached = lk(&self.st).thumbs.get(&key).cloned();
        let buf = cached.or_else(|| {
            let img = image::open(&file).ok()?;
            let small = if img.width() > 320 { img.resize(320, u32::MAX, image::imageops::FilterType::Triangle) } else { img };
            let mut out = Vec::new();
            let q = if small.width() == 320 { 75 } else { 80 };
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q).encode_image(&small.to_rgb8()).ok()?;
            let out = Arc::new(out);
            let mut st = lk(&self.st);
            if st.thumbs.len() > 300 {
                st.thumbs.clear();
            }
            st.thumbs.insert(key, out.clone());
            Some(out)
        });
        match buf {
            Some(b) => Response::new(200, "image/jpeg", b.as_ref().clone()).header("Cache-Control", "private, max-age=3600"),
            None => Response::file(&file, crate::routes::mime(&file)).header("Cache-Control", "private, max-age=3600"),
        }
    }
}
