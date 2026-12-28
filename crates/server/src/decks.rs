//! The PowerPoint tab (26 Dec 2026, the user: "I want a powerpoint tab in the left side. This should have a column on the left
//! for files. It should search the entire computer and show the most recent 5 powerpoint slides ... Clicking on it should
//! open in a middle column its contents and the user can press on each slide to make it live. Do this in a very optimized
//! way", "it should also check other drives and flash drives too"). The files are found and their slides drawn by aca-decks;
//! a slide goes on the screen as a picture (data\decks\deck~….jpg), so every display shows it as it shows pictures.
//! Only this computer's own console may ask (routes.rs) by a file's place. The phone remote (28 Dec 2026, the user: "I want a
//! way to see the PowerPoints tab to select the PowerPoint and be able to use the phone like a clicker") knows each by a key
//! and is told nothing of where it is; it can ask for the presentations that were found, and those on the screen or in the plan.
use crate::{Server, images, js, lk, plan::obj};
use aca_decks::{Deck, Finder};
use aca_host::Response;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// How a slide's picture is named, among pictures
const MARK: &str = "deck~";
/// The room a slide's picture on the screen fills
const FULL: (f32, f32) = (1920.0, 1080.0);
/// Presentations kept open: the one looked at, the one on the screen, and the plan's
const KEPT: usize = 4;

#[derive(Default)]
pub(crate) struct Decks {
    finder: OnceLock<Arc<Finder>>,
    open: Mutex<Vec<(String, Arc<Deck>)>>,
    /// one slide's picture is made at a time (the ones beside it are made ahead)
    making: Mutex<()>,
    /// where each one that was on the screen is: its slide shown last
    at: Mutex<HashMap<String, usize>>,
    /// one press of a phone's clicker is answered at a time (each counts from where the last one led)
    stepping: Mutex<()>,
}

/// A deck's own name in the pictures' names: its file as it is now (another one when it is saved again)
fn id_of(path: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    if let Ok(m) = std::fs::metadata(path) {
        (m.len(), m.modified().ok()).hash(&mut h);
    }
    format!("{:016x}", h.finish())
}
/// What a phone calls a presentation: the same each time, and nothing of where its file is
fn key_of(path: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("deck", path).hash(&mut h);
    format!("{:016x}", h.finish())
}
fn name_of(path: &str) -> String {
    Path::new(path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Server {
    /// Where a picture that can be on the screen is: one of the church's pictures, or a slide's
    pub(crate) fn picture_file(&self, name: &str) -> PathBuf {
        if name.starts_with(MARK) { self.data_dir().join("decks").join(name) } else { self.image_dir().join(name) }
    }
    fn finder(&self) -> &Arc<Finder> {
        self.decks.finder.get_or_init(|| {
            let dir = self.data_dir().join("decks");
            let _ = std::fs::create_dir_all(&dir);
            // (slides' pictures of other days)
            let old = dir.clone();
            let _ = std::thread::Builder::new().name("aca-decks-old".into()).spawn(move || {
                for f in std::fs::read_dir(old).into_iter().flatten().flatten() {
                    let of_a_slide = f.file_name().to_string_lossy().starts_with(MARK);
                    let days = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).unwrap_or_default();
                    if of_a_slide && days > Duration::from_secs(3 * 24 * 3600) {
                        let _ = std::fs::remove_file(f.path());
                    }
                }
            });
            let me = self.me.clone();
            Finder::new(dir.join("found.json"), Arc::new(move || {
                if let Some(s) = me.upgrade() {
                    s.broadcast("decks", &json!({}));
                }
            }))
        })
    }
    /// `GET /api/decks?n=5&q=…`: the newest presentations on this computer (those with every word of `q` in their names or
    /// their folders'), as many as `n`; a search begins when none was made in the last hour. A drive put in or taken out since
    /// the last call is seen by it.
    pub(crate) fn decks_list(&self, n: usize, q: &str) -> Value {
        let f = self.finder();
        f.search(false);
        f.drives_changed();
        // (a copy of the same file in another folder is not shown again: the first by its path, so this computer's own drive before
        //  another one. 26 Dec 2026: 1,250 of 16,500 on the user's PC)
        let once = |l: Vec<aca_decks::Found>| -> Vec<aca_decks::Found> {
            let mut had = std::collections::HashSet::new();
            l.into_iter().filter(|x| had.insert((x.name.to_lowercase(), x.ext.clone(), x.size, x.modified))).collect()
        };
        let words: Vec<String> = aca_text::normalize(q).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
        let (all, total) = if words.is_empty() {
            (once(f.newest(3 * n + 10)), None)
        } else {
            let has = |x: &aca_decks::Found| {
                let folder = x.path.parent().and_then(Path::file_name).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                let of = aca_text::normalize(&format!("{} {folder} {}", x.name, x.ext));
                words.iter().all(|w| of.contains(w.as_str()))
            };
            let l = once(f.list().into_iter().filter(has).collect());
            let n = l.len();
            (l, Some(n))
        };
        let more = all.len() > n;
        let files: Vec<Value> = all.iter().take(n).map(|x| json!({ "path": x.path.to_string_lossy(), "name": x.name, "ext": x.ext, "modified": x.modified,
            "size": x.size, "online": x.online, "drive": x.drive,
            "folder": x.path.parent().and_then(Path::file_name).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default() })).collect();
        let (folders, seen) = f.looked();
        json!({ "files": files, "more": more, "found": total, "searching": f.searching(), "folders": folders, "seen": seen })
    }
    /// `POST /api/decks/search`: every drive gone over again
    pub(crate) fn decks_search(&self) -> Response {
        self.finder().search(true);
        Response::ok(&json!({ "ok": true }))
    }

    /// The presentation opened (kept: the last few), or why it cannot be, in a sentence.
    fn deck(&self, path: &str) -> Result<Arc<Deck>, String> {
        let p = Path::new(path);
        if !p.extension().is_some_and(|e| aca_decks::KINDS.contains(&e.to_string_lossy().to_lowercase().as_str())) {
            return Err("This file is not a presentation that can be read.".into());
        }
        let key = format!("{path}|{}", id_of(path));
        let kept = |o: &mut Vec<(String, Arc<Deck>)>| {
            let i = o.iter().position(|d| d.0 == key)?;
            let d = o.remove(i);
            o.push(d.clone());
            Some(d.1)
        };
        if let Some(d) = kept(&mut lk(&self.decks.open)) {
            return Ok(d);
        }
        // (pulled out with its stick: what was read of it is still there)
        if !p.exists() {
            let from = format!("{path}|");
            if let Some(d) = lk(&self.decks.open).iter().rev().find(|d| d.0.starts_with(&from)) {
                return Ok(d.1.clone());
            }
        }
        let d = Deck::open(p)?;
        let mut o = lk(&self.decks.open);
        if kept(&mut o).is_none() {
            o.push((key, d.clone()));
            if o.len() > KEPT {
                o.remove(0);
            }
        }
        Ok(d)
    }
    /// `GET /api/decks/open?path=…`: `{ path, name, w, h, slides: [{ title, text, hidden }] }`
    pub(crate) fn deck_open(&self, path: &str) -> Response {
        let d = match self.deck(path) {
            Ok(d) => d,
            Err(e) => return Response::error(400, &e),
        };
        let (w, h) = d.size();
        let slides: Vec<Value> = d.slides().iter().map(|s| json!({ "title": s.title, "text": js::slice(&s.text, 400), "hidden": s.hidden })).collect();
        Response::ok(&json!({ "path": path, "name": name_of(path), "w": w, "h": h, "slides": slides }))
    }
    /// `GET /api/decks/slide?path=…&i=0&w=320`: a slide's picture as it is drawn: its width and height (two numbers of four
    /// bytes, the smaller end first), then its points (red, green, blue, opaque)
    pub(crate) fn deck_slide(&self, path: &str, i: usize, w: u32) -> Response {
        let d = match self.deck(path) {
            Ok(d) => d,
            Err(e) => return Response::error(400, &e),
        };
        let Some(px) = d.draw(i, w.clamp(40, 2560)) else { return Response::error(404, &d.trouble().unwrap_or_else(|| "This slide could not be drawn.".into())) };
        let mut out = Vec::with_capacity(8 + px.len());
        out.extend_from_slice(&px.width().to_le_bytes());
        out.extend_from_slice(&px.height().to_le_bytes());
        out.extend_from_slice(&px);
        Response::new(200, "application/octet-stream", out).header("Cache-Control", "no-store")
    }

    /// A slide's picture for the screen, made unless it was: its name
    fn deck_picture(&self, d: &Deck, path: &str, i: usize) -> Result<String, String> {
        let name = format!("{MARK}{}~{}.jpg", id_of(path), i + 1);
        let file = self.picture_file(&name);
        if file.is_file() {
            return Ok(name);
        }
        let _one = lk(&self.decks.making);
        if file.is_file() {
            return Ok(name);
        }
        let (w, h) = d.size();
        let wide = (FULL.0 / w.max(1.0)).min(FULL.1 / h.max(1.0)) * w;
        let px = d.draw(i, wide.round() as u32).ok_or_else(|| d.trouble().unwrap_or_else(|| "This slide could not be drawn.".into()))?;
        let bytes = images::jpeg(px, 93).ok_or("This slide could not be drawn.")?;
        let _ = std::fs::create_dir_all(self.data_dir().join("decks"));
        // (whole or not at all: a display may read it at once)
        let half = file.with_extension("tmp");
        std::fs::write(&half, bytes).and_then(|_| std::fs::rename(&half, &file)).map_err(|e| format!("The slide’s picture could not be written: {e}"))?;
        Ok(name)
    }
    /// `POST /api/decks/show { path, i, why }`
    pub(crate) fn deck_show(&self, b: &Value) -> Response {
        let i = b.get("i").and_then(Value::as_u64).unwrap_or(0) as usize;
        match self.deck_up(&js::str_or(b.get("path"), ""), i, &js::str_or(b.get("why"), "operator")) {
            Ok(name) => Response::ok(&json!({ "ok": true, "name": name })),
            Err(e) => Response::error(400, &e),
        }
    }
    /// A slide on the screen; the ones beside it are made ready. Its picture's name.
    fn deck_up(&self, path: &str, i: usize, why: &str) -> Result<String, String> {
        let d = self.deck(path)?;
        if i >= d.slides().len() {
            return Err("There is no such slide.".into());
        }
        let name = self.deck_picture(&d, path, i)?;
        lk(&self.decks.at).insert(path.into(), i);
        let (path, n) = (path.to_string(), d.slides().len());
        // (hidden: those left out when it is shown, for the arrows to pass over)
        let hidden: Vec<usize> = d.slides().iter().enumerate().filter(|s| s.1.hidden).map(|s| s.0).collect();
        let mut image = json!({ "name": name, "url": format!("/images/{}", images::encode_uri_component(&name)), "zoom": 1, "x": 0.5, "y": 0.5,
            "deck": { "path": path, "name": name_of(&path), "i": i, "n": n, "hidden": hidden } });
        let why = js::slice(why, 30);
        self.locked(|st, fx| {
            self.as_turned(st, Some(&mut image)); // (what the phones ask for it by)
            self.set_screen_in(st, fx, obj(json!({ "type": "image", "image": image })), &why);
        });
        if let Some(me) = self.me.upgrade() {
            let _ = std::thread::Builder::new().name("aca-decks-ahead".into()).spawn(move || {
                for j in [i + 1, i.wrapping_sub(1), i + 2] {
                    if j < n {
                        let _ = me.deck_picture(&d, &path, j);
                    }
                }
            });
        }
        Ok(name)
    }

    // ------------------------------------------------------------------ for the phone remote
    /// The file of the presentation a phone names by its key: the one on the screen, one of the plan's, or one of those found.
    fn deck_of(&self, key: &str) -> Result<String, String> {
        let own = {
            let st = lk(&self.st);
            let on = st.screen.get("image").and_then(|i| i.get("deck")).and_then(|d| d.get("path")).and_then(Value::as_str).map(str::to_string);
            let plan = crate::plan::items(&st.plan).into_iter().filter(|it| it.get("kind").and_then(Value::as_str) == Some("deck"));
            on.into_iter().chain(plan.filter_map(|it| it.get("path").and_then(Value::as_str).map(str::to_string))).collect::<Vec<_>>()
        };
        let known = own.into_iter().chain(lk(&self.decks.at).keys().cloned().collect::<Vec<_>>()).find(|p| key_of(p) == key);
        known.or_else(|| self.finder().list().iter().map(|f| f.path.to_string_lossy().into_owned()).find(|p| key_of(p) == key)).ok_or_else(|| "This file is no longer there.".into())
    }
    /// What the phone is told of the presentation on the screen: its key, its name, and which slide of how many it is at.
    pub(crate) fn deck_for_phone(d: &Value) -> Option<Value> {
        let path = d.get("path").and_then(Value::as_str)?;
        Some(json!({ "id": key_of(path), "name": d.get("name"), "i": d.get("i"), "n": d.get("n") }))
    }
    /// The phone's list, as `decks_list`.
    pub(crate) fn decks_for_phone(&self, n: usize, q: &str) -> Value {
        let mut l = self.decks_list(n, q);
        for f in l["files"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
            let path = f.remove("path");
            f.insert("id".into(), json!(key_of(path.as_ref().and_then(Value::as_str).unwrap_or(""))));
        }
        l
    }
    /// One of them opened: `{ id, name, v, shape, slides: [{ title, hidden }] }`. (v: another one when the file is saved again; a
    /// slide with no title has its first words.)
    pub(crate) fn deck_open_for_phone(&self, key: &str) -> Result<Value, String> {
        let path = self.deck_of(key)?;
        let d = self.deck(&path)?;
        let (w, h) = d.size();
        let slides: Vec<Value> = d
            .slides()
            .iter()
            .map(|s| {
                let first = if s.title.trim().is_empty() { s.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("") } else { s.title.trim() };
                json!({ "title": js::slice(&first.split_whitespace().collect::<Vec<_>>().join(" "), 80), "hidden": s.hidden })
            })
            .collect();
        let at = lk(&self.decks.at).get(&path).copied();
        Ok(json!({ "id": key, "name": name_of(&path), "v": id_of(&path), "shape": w / h.max(1.0), "slides": slides, "at": at }))
    }
    /// A slide of it on the screen.
    pub(crate) fn deck_show_for_phone(&self, key: &str, i: usize) -> Result<(), String> {
        self.deck_up(&self.deck_of(key)?, i, "phone").map(|_| ())
    }
    /// The phone as a clicker: the slide after the one it is at, or the one before it (those left out are passed over). With
    /// something else on the screen (a verse that came up by itself, or nothing) forward goes on, and back shows the slide that
    /// was there. False: there is none that way.
    pub(crate) fn deck_step(&self, key: &str, by: i64) -> Result<bool, String> {
        let _one = lk(&self.decks.stepping);
        let path = self.deck_of(key)?;
        let d = self.deck(&path)?;
        let up = {
            let st = lk(&self.st);
            let on = st.screen.get("image").and_then(|i| i.get("deck"));
            on.filter(|d| d.get("path").and_then(Value::as_str) == Some(path.as_str())).and_then(|d| d.get("i")).and_then(Value::as_u64).map(|i| i as i64)
        };
        let last = lk(&self.decks.at).get(&path).map(|i| *i as i64);
        let by = if by < 0 { -1 } else { 1 };
        let mut i = match (up, last) {
            (Some(i), _) => i + by,
            (None, Some(i)) if by < 0 => i,
            (None, Some(i)) => i + 1,
            (None, None) => 0,
        };
        while d.slides().get(i.max(0) as usize).is_some_and(|s| s.hidden) && i >= 0 && !(up.is_none() && last == Some(i)) {
            i += by;
        }
        if i < 0 || i as usize >= d.slides().len() {
            return Ok(false);
        }
        self.deck_up(&path, i as usize, "phone").map(|_| true)
    }
    /// `GET /api/remote/slide?pin=…&d=…&i=0&w=640`: a slide as a picture for the phone's page (a few sizes; the last ones kept)
    pub(crate) fn deck_slide_for_phone(&self, key: &str, i: usize, w: u32) -> Response {
        let w = [320, 640, 1280].into_iter().find(|x| w <= *x).unwrap_or(1280);
        let made = (|| {
            let path = self.deck_of(key)?;
            let k = format!("{MARK}{}~{i}~{w}", id_of(&path));
            if let Some(b) = lk(&self.st).thumbs.get(&k) {
                return Ok(b);
            }
            let d = self.deck(&path)?;
            let px = d.draw(i, w).ok_or_else(|| d.trouble().unwrap_or_else(|| "This slide could not be drawn.".into()))?;
            let b = Arc::new(images::jpeg(px, if w > 640 { 85 } else { 78 }).ok_or("This slide could not be drawn.")?);
            lk(&self.st).thumbs.keep(&k, b.clone());
            Ok::<_, String>(b)
        })();
        match made {
            // (its address has the file's version in it: another one when it is saved again)
            Ok(b) => Response::new(200, "image/jpeg", b.as_ref().clone()).header("Cache-Control", "private, max-age=86400"),
            Err(e) => Response::error(404, &e),
        }
    }
}
