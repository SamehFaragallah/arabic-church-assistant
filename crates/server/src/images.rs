//! Pictures to show, kept on this PC (data\images: the church's own, never in the download). server.js 1971-1992,
//! 2045-2054, 2423-2486.
use crate::{Server, State, js, lk};
use aca_host::{Request, Response};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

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

/// How the pictures were turned in the Images tab, by their names: quarter turns clockwise, 1 to 3 (24 Dec 2026, the user:
/// "for the image viewer, add a rotate image"). Beside the pictures, whose files stay as they are.
const TURNS: &str = "picture-turns.json";
pub(crate) fn load_turns(data: &std::path::Path) -> Map<String, Value> {
    let v = std::fs::read_to_string(data.join(TURNS)).ok().and_then(|t| serde_json::from_str(&t).ok());
    if let Some(Value::Object(o)) = v { o } else { Map::new() }
}
fn turn_of(st: &State, name: &str) -> u8 {
    st.turns.get(name).and_then(Value::as_u64).map_or(0, |t| (t % 4) as u8)
}
/// for the phones' keys (`Server::as_turned`, `key_of`): another number each time the program runs
static SALT: LazyLock<std::collections::hash_map::RandomState> = LazyLock::new(Default::default);
/// What a phone asks for one of the shared pictures by (shared.rs): it tells nothing of the picture
pub(crate) fn key_of(name: &str, turn: u8, added: f64) -> String {
    format!("{:016x}", SALT.hash_one((name, turn, added.to_bits(), "shared")))
}
/// A picture as a JPEG file; what can be seen through is black behind, as on the display
pub(crate) fn jpeg(mut px: image::RgbaImage, quality: u8) -> Option<Vec<u8>> {
    px.pixels_mut().filter(|p| p.0[3] < 255).for_each(|p| (0..3).for_each(|c| p.0[c] = (p.0[c] as u32 * p.0[3] as u32 / 255) as u8));
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&image::DynamicImage::ImageRgba8(px).to_rgb8()).ok()?;
    Some(out)
}
/// The pictures made small for phones: the newest ones kept, 40 MB of them at most
#[derive(Default)]
pub struct Made {
    of: HashMap<String, Arc<Vec<u8>>>,
    order: VecDeque<String>,
    bytes: usize,
}
impl Made {
    pub(crate) fn get(&self, k: &str) -> Option<Arc<Vec<u8>>> {
        self.of.get(k).cloned()
    }
    pub(crate) fn keep(&mut self, k: &str, b: Arc<Vec<u8>>) {
        self.bytes += b.len();
        self.order.push_back(k.into());
        if let Some(was) = self.of.insert(k.into(), b) {
            self.bytes -= was.len();
            self.order.pop_back();
        }
        while self.bytes > 40 << 20 {
            let Some(old) = self.order.pop_front() else { break };
            self.bytes -= self.of.remove(&old).map_or(0, |b| b.len());
        }
    }
}
/// the most pictures there may be for phones to add more
const MOST: usize = 2000;

impl Server {
    pub(crate) fn image_dir(&self) -> PathBuf {
        self.data_dir().join("images")
    }
    /// The pictures changed: the consoles are told, and the phones that look at them get a new list
    fn images_changed(&self) {
        lk(&self.st).shared.changed();
        self.broadcast("images", &json!({ "images": self.list_images() }));
    }
    /// A picture as a JPEG for phones, at most so many pixels wide and high, of that quality. A whole church asks for it in the
    /// same second: made once, one at a time (`one`), the others wait for that.
    pub(crate) fn made(&self, key: &str, file: &Path, turn: u8, (side, quality): (u32, u8), one: &Mutex<()>) -> Option<Arc<Vec<u8>>> {
        let ready = || lk(&self.st).thumbs.get(key);
        ready().or_else(|| {
            let _one = lk(one);
            ready().or_else(|| {
                let b = Arc::new(jpeg(aca_picture::open(file, turn, Some((side, side)))?, quality)?);
                lk(&self.st).thumbs.keep(key, b.clone());
                Some(b)
            })
        })
    }
    /// `listImages()`: newest first
    pub fn list_images(&self) -> Vec<Value> {
        let Ok(rd) = std::fs::read_dir(self.image_dir()) else { return Vec::new() };
        let turns = lk(&self.st).turns.clone();
        let mut out: Vec<(f64, Value)> = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !is_image(&name) {
                continue;
            }
            let Ok(m) = e.metadata() else { return Vec::new() };
            let added = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
            let mut i = json!({ "name": name, "size": m.len(), "added": js::round(added) as u64 });
            if let Some(t) = turns.get(&name) {
                i["turn"] = t.clone();
            }
            out.push((added, i));
        }
        out.sort_by(|a, b| b.0.round().partial_cmp(&a.0.round()).unwrap_or(std::cmp::Ordering::Equal));
        out.into_iter().map(|(_, v)| v).collect()
    }
    /// A picture on the screen (`screen.image`): turned as it is in the list, and `k`, what the phones that follow along ask
    /// for it by (`viewer_picture`): it tells nothing of the picture, and is another one when the picture changes
    pub(crate) fn as_turned(&self, st: &State, image: Option<&mut Value>) {
        let Some(Value::Object(i)) = image else { return };
        let name = i.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let t = turn_of(st, &name);
        if t == 0 {
            i.shift_remove("turn");
        } else {
            i.insert("turn".into(), json!(t));
        }
        let made = std::fs::metadata(self.picture_file(&name)).ok().and_then(|m| m.modified().ok());
        i.insert("k".into(), json!(format!("{:016x}", SALT.hash_one((name, t, made)))));
    }
    /// `imageName(n)`: a picture's name as given, if it is one of them (never a path elsewhere)
    pub fn image_name(&self, n: Option<&Value>) -> Option<String> {
        let s = js::str_or(n, "");
        let b = basename(&s);
        (!b.is_empty() && is_image(b) && self.picture_file(b).is_file()).then(|| b.to_string())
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
        // (24 Dec 2026: only its name was looked at. Another kind of file by a picture's name was an empty tile, and black on
        // the projector)
        if !aca_picture::is_picture(body) {
            return Response::error(400, "Only pictures can be added: PNG, JPG, GIF, WebP or BMP.");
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
        self.images_changed();
        Response::ok(&json!({ "name": name }))
    }
    /// `POST /api/pictures/add`: a picture from the page that only adds them (web/add.html). `all`: opened with the QR code
    /// shown to everyone.
    pub(crate) fn phone_picture(&self, req: &Request) -> Response {
        if self.list_images().len() >= MOST {
            return Response::error(409, "The church’s computer has no room for more pictures.");
        }
        let who = if req.query("all").is_some() { " (from a phone, by the QR code for everyone)" } else { " (from a phone)" };
        let r = self.save_image_upload(&req.body, req.header("x-file-name"), req.header("content-type"), who);
        let name = match &r.body {
            aca_host::Body::Bytes(b) if r.status == 200 => serde_json::from_slice::<Value>(b).ok().and_then(|v| Some(v["name"].as_str()?.to_string())),
            _ => None,
        };
        let Some(name) = name else { return r };
        // (whose it is, and the key the page knows it by from now on)
        let k = self.from_phone(&name, req.query("by").unwrap_or(""));
        Response::ok(&json!({ "name": name, "k": k }))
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
        self.keep_turn(&name, 0);
        self.images_changed();
        Response::ok(&json!({ "ok": true }))
    }
    /// `POST /api/image`: a picture on the screen: whole (zoom 1), or zoomed in on a part of it (x, y: where the middle
    /// of the screen is on the picture, 0 to 1 across and down). `moved`: only moved on the screen, so nothing when it is not
    /// up any more (a verse came up by itself meanwhile)
    pub fn show_image(&self, b: &Value) -> Response {
        let Some(name) = self.image_name(b.get("name")) else { return Response::error(404, "That picture is not there.") };
        self.put_framed(&name, b, js::truthy(b.get("moved")));
        Response::ok(&json!({ "ok": true }))
    }
    fn put_framed(&self, name: &str, b: &Value, moved: bool) {
        let num = |k: &str, lo: f64, hi: f64, d: f64| {
            let n = js::number(b.get(k));
            js::num(if n.is_finite() { lo.max(hi.min(n)) } else { d })
        };
        self.put_picture(name, (num("zoom", 1.0, 8.0, 1.0), num("x", 0.0, 1.0, 0.5), num("y", 0.0, 1.0, 0.5)), "operator", moved);
    }
    /// A picture on the screen, framed so (`zoom`, `x`, `y`), turned as it is in the list. `moved`: only if it is up.
    pub(crate) fn put_picture(&self, name: &str, (zoom, x, y): (Value, Value, Value), why: &str, moved: bool) {
        self.locked(|st, fx| {
            let up = st.screen.get("type").and_then(Value::as_str) == Some("image") && st.screen.get("image").and_then(|i| i.get("name")).and_then(Value::as_str) == Some(name);
            if moved && !up {
                return;
            }
            let mut i = json!({ "name": name, "url": format!("/images/{}", encode_uri_component(name)), "zoom": zoom, "x": x, "y": y });
            // (a presentation's slide zoomed or moved is still that slide)
            if let Some(d) = st.screen.get("image").filter(|_| up).and_then(|x| x.get("deck")) {
                i["deck"] = d.clone();
            }
            self.as_turned(st, Some(&mut i));
            self.set_screen_in(st, fx, crate::plan::obj(json!({ "type": "image", "image": i })), why);
        });
    }
    fn keep_turn(&self, name: &str, turn: u8) {
        let mut st = lk(&self.st);
        if turn_of(&st, name) == turn {
            return;
        }
        if turn == 0 {
            st.turns.shift_remove(name);
        } else {
            st.turns.insert(name.into(), json!(turn));
        }
        let file = self.data_dir().join(TURNS);
        let _ = if st.turns.is_empty() { std::fs::remove_file(file) } else { std::fs::write(file, js::pretty(&Value::Object(st.turns.clone()), 1)) };
    }
    /// `POST /api/images/turn`: `{ name, turn, zoom, x, y }`: a picture turned (quarter turns clockwise from how it was
    /// added), from now on; on the screen, if it is up there, framed so
    pub fn turn_image(&self, b: &Value) -> Response {
        let Some(name) = self.image_name(b.get("name")) else { return Response::error(404, "That picture is not there.") };
        let turn = b.get("turn").and_then(Value::as_i64).map_or(0, |t| (t & 3) as u8);
        self.keep_turn(&name, turn);
        self.images_changed();
        self.put_framed(&name, b, true);
        Response::ok(&json!({ "ok": true }))
    }
    /// `GET /images/<name>`
    pub(crate) fn image_file(&self, name: &str) -> Option<PathBuf> {
        let n = self.image_name(Some(&json!(name)))?;
        Some(self.picture_file(&n))
    }
    /// `GET /api/viewer/picture?k=…`: the picture on the screen, or one that was (it is in the Live list), for the phones that
    /// follow along (24 Dec 2026, the user: "actually show the image"). No PIN: only these, by the key those phones were given.
    pub(crate) fn viewer_picture(&self, k: &str) -> Response {
        let is = |o: &Map<String, Value>| !k.is_empty() && o.get("k").and_then(Value::as_str) == Some(k);
        let of = |o: &Map<String, Value>| (js::str_or(o.get("name"), ""), o.get("turn").and_then(Value::as_u64).map_or(0, |t| (t % 4) as u8));
        let found = {
            let st = lk(&self.st);
            st.screen.get("image").and_then(Value::as_object).filter(|i| is(i)).or_else(|| st.live.lines.iter().rev().find(|l| is(l))).map(of)
        };
        let gone = || Response::new(404, "text/plain", Vec::new());
        let Some((name, turn)) = found else { return gone() };
        static ONE: Mutex<()> = Mutex::new(());
        let b = self.made(&format!("phones|{k}"), &self.picture_file(&name), turn, (1280, 78), &ONE);
        b.map_or_else(gone, |b| Response::new(200, "image/jpeg", b.as_ref().clone()).header("Cache-Control", "private, max-age=86400, immutable"))
    }
    /// `sendThumb(res, n)`: a picture made small (320 wide, JPEG) for the phone's list; where it cannot be read, the
    /// picture itself
    pub fn thumb(&self, n: Option<&Value>) -> Response {
        let Some(name) = self.image_name(n) else { return Response::new(404, "text/plain", Vec::new()) };
        let file = self.picture_file(&name);
        let turn = turn_of(&lk(&self.st), &name);
        let key = format!("{name}|{turn}|{:?}", std::fs::metadata(&file).ok().and_then(|m| m.modified().ok()));
        let ready = lk(&self.st).thumbs.get(&key);
        let buf = ready.or_else(|| {
            let small = aca_picture::open(&file, turn, Some((320, u32::MAX)))?;
            let mut out = Vec::new();
            let q = if small.width() == 320 { 75 } else { 80 };
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q).encode_image(&image::DynamicImage::ImageRgba8(small).to_rgb8()).ok()?;
            let out = Arc::new(out);
            lk(&self.st).thumbs.keep(&key, out.clone());
            Some(out)
        });
        match buf {
            Some(b) => Response::new(200, "image/jpeg", b.as_ref().clone()).header("Cache-Control", "private, max-age=3600"),
            None => Response::file(&file, crate::routes::mime(&file)).header("Cache-Control", "private, max-age=3600"),
        }
    }
}
