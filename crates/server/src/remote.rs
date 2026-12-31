//! The phone remote (needs the PIN shown in Settings) and the viewer (no PIN: it only follows along), the phone's
//! "Found" list, spoken and typed commands (server.js 1851-1865, 1893-1935, 2203-2242, 2343-2351, 2588-2762; the Live view
//! is live.rs).
use crate::live::live_for_phone;
use crate::{Fx, Server, State, disk, http, js, lk, plan};
use aca_host::Response;
use aca_text::{BOOK_DEFS, Passage, ref_label};
use serde_json::{Map, Value, json};
use std::time::Duration;

/// The languages a phone can follow along in (7 Dec 2026, the user: "offer different translation languages in the phone
/// remote"). Their names are in remote.html (TLANGS). Only these: each one in use is a request to Google for each slide.
const TR_LANGS: [&str; 21] = ["en", "es", "fr", "de", "it", "pt", "nl", "el", "ru", "hy", "am", "sw", "tl", "hi", "ur", "fa", "tr", "he", "zh-CN", "ko", "ja"];
fn tr_lang(l: Option<&Value>) -> String {
    l.and_then(Value::as_str).filter(|l| TR_LANGS.contains(l)).unwrap_or("en").to_string()
}

fn ok_err(status: u16, msg: &str) -> Response {
    Response::error(status, msg)
}
fn g<'a>(b: &'a Map<String, Value>, k: &str) -> Option<&'a Value> {
    b.get(k)
}

/// `cleanSongs(list)`: songs to choose from, as a console sends them
pub(crate) fn clean_songs(list: Option<&Value>) -> Vec<Value> {
    let Some(Value::Array(a)) = list else { return Vec::new() };
    a.iter().take(8).map(|s| json!({ "id": js::slice(&js::str_or(s.get("id"), ""), 20), "title": js::slice(&js::str_or(s.get("title"), ""), 200) }))
        .filter(|s| s.get("id").and_then(Value::as_str).is_some_and(|i| !i.is_empty())).collect()
}

/// `phoneAnswer(a)`: what a command from the phone found, for the phone: the console's message, songs to choose from, a
/// verse to show
fn phone_answer(a: Option<Value>) -> Map<String, Value> {
    let mut out = Map::new();
    match a {
        Some(Value::Object(a)) => {
            out.insert("message".into(), if js::truthy(a.get("message")) { a["message"].clone() } else { json!("Sent to the console.") });
            if a.get("songs").and_then(Value::as_array).is_some_and(|s| !s.is_empty()) {
                out.insert("songs".into(), a["songs"].clone());
            }
            if js::truthy(a.get("verse")) {
                out.insert("verse".into(), a["verse"].clone());
            }
        }
        _ => {
            out.insert("message".into(), json!("Sent to the console."));
        }
    }
    out
}

/// `screenText()`: the words on the screen as lines, for the phone's Translate view: a song's slide, a verse (with the
/// English the screen has, when it has it), a message
pub(crate) fn screen_text(sc: &Map<String, Value>) -> Map<String, Value> {
    let ty = sc.get("type").and_then(Value::as_str).unwrap_or("");
    let s = |v: Option<&Value>| js::str_or(v, "");
    let out = if ty == "lyrics" && js::truthy(sc.get("song")) {
        let song = &sc["song"];
        let words = |l: Option<&Value>| -> Vec<Value> {
            l.and_then(Value::as_array).map(|a| a.iter().map(|x| crate::phrases::without_times(&js::string(Some(x)))).filter(|x| !x.is_empty()).map(Value::String).collect())
                .unwrap_or_default()
        };
        json!({ "kind": "song", "key": format!("song:{}:{}", js::string(song.get("id")), js::string(song.get("slide"))), "title": s(song.get("title")),
            "slide": js::num(js::number(song.get("slide")) + 1.0), "total": if js::truthy(song.get("total")) { song["total"].clone() } else { json!(0) },
            "lines": words(song.get("lines")), "next": words(song.get("next")) })
    } else if ty == "show" && sc.get("verses").is_some_and(Value::is_array) {
        let verses = sc["verses"].as_array().cloned().unwrap_or_default();
        let ns = verses.iter().map(|v| js::str_nn(v.get("n"))).collect::<Vec<_>>().join(",");
        let en = match sc.get("en").and_then(Value::as_array) {
            Some(e) if !e.is_empty() && e.len() == verses.len() => Value::Array(e.iter().map(|v| json!(s(v.get("text")))).collect()),
            _ => Value::Null,
        };
        json!({ "kind": "verse", "key": format!("verse:{}:{ns}", s(sc.get("label"))),
            "title": if js::truthy(sc.get("labelEn")) { js::string(sc.get("labelEn")) } else { s(sc.get("label")) },
            "lines": verses.iter().map(|v| js::trim(&crate::phrases::strip_marks(&s(v.get("text")), true)).to_string()).filter(|x| !x.is_empty()).collect::<Vec<_>>(),
            "en": en, "enVersion": s(sc.get("enVersion")) })
    } else if ty == "message" {
        let text = s(sc.get("text"));
        let lines: Vec<String> = text.split(['\n']).map(|l| js::trim(l).to_string()).filter(|l| !l.is_empty()).take(20).collect();
        json!({ "kind": "message", "key": format!("message:{}|{}", s(sc.get("title")), text), "title": s(sc.get("title")), "lines": lines })
    } else {
        let k = if ty.is_empty() { "clear".to_string() } else { ty.to_string() };
        // (another picture is another thing on the screen)
        let key = if ty == "image" { format!("image:{}", js::string(sc.get("image").and_then(|i| i.get("k")))) } else { k.clone() };
        json!({ "kind": k, "key": key, "title": "", "lines": [] })
    };
    plan::obj(out)
}

fn lines_of(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().map(|x| js::string(Some(x))).collect()).unwrap_or_default()
}

/// a verse the phone named, if the Bible has it
fn verse_of(b: &Map<String, Value>, bible: Option<&aca_text::Bible>) -> Option<(i64, i64, i64, Option<i64>)> {
    let bible = bible?;
    let (bk, ch, v) = (js::parse_int(g(b, "book"))?, js::parse_int(g(b, "chapter"))?, js::parse_int(g(b, "verse"))?);
    if !bible.valid(bk, Some(ch), Some(v)) {
        return None;
    }
    let e = js::parse_int(g(b, "verseEnd")).filter(|e| *e != 0);
    Some((bk, ch, v, e.filter(|e| *e > v && bible.valid(bk, Some(ch), Some(*e)))))
}
fn label(bk: i64, ch: i64, v: i64, e: Option<i64>, en: bool) -> String {
    ref_label(&Passage { book: bk as u8, chapter: Some(ch), verse: Some(v), verse_end: e }, en, false)
}

impl Server {
    /// `addFound(f)`: what the console found lately (verses heard, hymns announced), newest first, for the phone's
    /// "Found" list. The same verse or hymn found again moves to the top.
    pub(crate) fn add_found(st: &mut State, mut f: Map<String, Value>) {
        st.found_seq += 1;
        f.insert("n".into(), json!(st.found_seq));
        f.insert("t".into(), json!(disk::now_ms()));
        let key = f.get("key").cloned();
        st.found.retain(|x| !js::strict_eq(x.get("key"), key.as_ref()));
        st.found.insert(0, Value::Object(f));
        st.found.truncate(30);
    }

    /// `planForPhone(it)`: one plan item, as the phone's plan list shows it (verses with the start of their text)
    fn plan_for_phone(&self, it: &Value) -> Value {
        if let Some(k @ ("video" | "song")) = it.get("kind").and_then(Value::as_str) {
            return json!({ "kind": k, "id": it.get("id"), "title": it.get("title") });
        }
        // (a slide of a presentation: not where its file is)
        if it.get("kind").and_then(Value::as_str) == Some("deck") {
            return json!({ "kind": "deck", "title": it.get("title"), "i": it.get("i"), "n": it.get("n") });
        }
        let b = if it.get("verse").is_some_and(|v| !v.is_null()) { self.remote_bible() } else { None };
        let n = |k: &str| js::number(it.get(k)) as i64;
        let text = b.and_then(|b| b.verse(n("book"), n("chapter"), n("verse")).map(|t| crate::phrases::strip_marks(t, false))).unwrap_or_default();
        let text = if js::len16(&text) > 90 { js::slice(&text, 90) + "…" } else { text };
        let mut o = Map::new();
        o.insert("kind".into(), json!("verse"));
        js::put(&mut o, "label", it.get("label").cloned());
        js::put(&mut o, "labelEn", it.get("labelEn").cloned());
        o.insert("text".into(), json!(text));
        Value::Object(o)
    }

    /// `viewerShare(viaTunnel)`: the viewer's link from any network, while the remote's "From any network" is on (the
    /// tunnel's address, without the remote's code), and on this network (for a viewer opened on this PC; not told
    /// through the tunnel)
    pub(crate) fn viewer_share(&self, via_tunnel: bool) -> Value {
        let st = self.parts().tunnel.status();
        let url = js::str_or(st.get("url"), "");
        let web = origin(&url).map(|o| o + "/viewer").unwrap_or_default();
        let ip = if via_tunnel { None } else { http::lan_addresses().into_iter().next() };
        json!({ "web": web, "lan": ip.map(|ip| format!("http://{ip}:{}/viewer", self.http_port())).unwrap_or_default() })
    }
    /// `displayLink(kind)`: the address a phone opens (from any network while that is on, else on this network)
    /// `viewer`: to follow along. `pictures` (24 Dec 2026, the user: "a button in the images tab that lets me show everyone the
    /// QR code to add images. This should only let them add from photo library"): the page that adds pictures, marked `.all`
    /// after its code, by which it offers a phone's own photos only.
    pub fn display_link(&self, kind: &str) -> Option<Value> {
        let (web, lan) = match kind {
            "viewer" => {
                let sh = self.viewer_share(false);
                (js::str_or(sh.get("web"), ""), js::str_or(sh.get("lan"), ""))
            }
            "pictures" => {
                let l = self.pictures_link(true);
                let all = |k: &str, mark: &str| Some(js::str_or(l.get(k), "")).filter(|u| !u.is_empty()).map(|u| u + mark).unwrap_or_default();
                (all("url", ".all"), all("lan", "#.all"))
            }
            _ => return None,
        };
        let url = if web.is_empty() { lan } else { web.clone() };
        let mut l = json!({ "kind": kind, "url": url, "web": !web.is_empty() });
        // (people see each other's photos on its page: said beside the code)
        if kind == "pictures" && self.see_any() {
            l["see"] = json!(true);
        }
        Some(l)
    }
    /// The tunnel changed (tunnel.js `onChange`): every console told, and the code on the screen follows the address
    /// ("From any network" turned on or off while it is up).
    pub fn tunnel_changed(&self, status: &Value) {
        self.broadcast("tunnel", status);
        self.link_again();
    }
    /// The code on the screen, made again: its address is another one, or what people see on its page.
    pub(crate) fn link_again(&self) {
        let kind = {
            let st = lk(&self.st);
            if st.screen.get("type").and_then(Value::as_str) != Some("link") {
                return;
            }
            js::string(st.screen.get("link").and_then(|l| l.get("kind")))
        };
        if let Some(l) = self.display_link(&kind) {
            let url = l.get("url").and_then(Value::as_str).unwrap_or("").to_string();
            self.locked(|st, fx| {
                if !url.is_empty() && st.screen.get("link") != Some(&l) && st.screen.get("type").and_then(Value::as_str) == Some("link") {
                    self.set_screen_in(st, fx, plan::obj(json!({ "type": "link", "link": l })), "address");
                }
            });
        }
    }
    /// `GET /api/pictures/link`: the page that only adds pictures (web/add.html; 24 Dec 2026, the user: "its own separate
    /// dashboard that lets the user add images only, not the full remote. So this should not include a pin"): `{ state,
    /// message, url }` of its temporary tunnel (its address, with its code, only told on this PC) and `lan`, the page on
    /// this network, for when there is no internet
    pub fn pictures_link(&self, local: bool) -> Value {
        let st = self.parts().tunnel.pictures();
        let s = |k: &str| js::str_or(st.get(k), "");
        let lan = http::lan_addresses().into_iter().next().map(|ip| format!("http://{ip}:{}/add", self.http_port())).unwrap_or_default();
        let (since, shown) = self.code_since();
        json!({ "state": s("state"), "message": s("message"), "url": if local { s("url") } else { String::new() }, "lan": lan, "since": since, "shown": shown })
    }
    /// `POST /api/pictures/link` `{ action: "open" }`: its tunnel opened, if it is not; the consoles are told when it is
    /// (the event `tunnel`)
    pub fn open_pictures_link(&self) -> Value {
        self.code_shown(false);
        self.link_opened(self.pictures_link(true), |t| {
            t.open_pictures();
            t.pictures()
        })
    }
    /// A link of the tunnel's, which is opened for it (`open`: back when it is, or could not be, with its state). One that is being
    /// opened already is not waited for again: each change is told.
    pub(crate) fn link_opened(&self, mut l: Value, open: fn(&dyn crate::Tunnel) -> Value) -> Value {
        if l["state"] != "on" && l["state"] != "starting" {
            (l["state"], l["message"]) = (json!("starting"), json!(""));
            let (t, me) = (self.parts().tunnel, self.me.clone());
            let _ = std::thread::Builder::new().name("aca-link".into()).spawn(move || {
                let state = open(&*t);
                if let Some(s) = me.upgrade() {
                    s.broadcast("tunnel", &state);
                }
            });
        }
        l
    }

    /// Waits for the console's answer to a command from the phone (8 s at most).
    fn ask_console(&self, text: &str) -> Option<Value> {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut id = format!("v{}", disk::now_ms());
        {
            let mut w = lk(&self.voice);
            let mut n = disk::now_ms();
            while w.contains_key(&id) {
                n += 1;
                id = format!("v{n}");
            }
            w.insert(id.clone(), tx);
        }
        self.broadcast("voice-command", &json!({ "id": id, "text": text }));
        let a = rx.recv_timeout(Duration::from_secs(8)).ok().flatten();
        lk(&self.voice).remove(&id);
        a
    }
    /// `POST /api/remote/voice-result`: the console's answer to a command from the phone
    pub fn voice_result(&self, b: &Value) {
        let Some(done) = b.get("id").and_then(Value::as_str).and_then(|id| lk(&self.voice).remove(id)) else { return };
        let v = b.get("verse").filter(|v| js::truthy(Some(v))).cloned().unwrap_or(json!({}));
        let p = |k: &str| js::pos_int(v.get(k));
        let verse = match (p("book"), p("chapter"), p("verse")) {
            (Some(bk), Some(ch), Some(vs)) => json!({ "book": bk, "chapter": ch, "verse": vs, "labelEn": js::slice(&js::str_or(v.get("labelEn"), ""), 100),
                "label": js::slice(&js::str_or(v.get("label"), ""), 100) }),
            _ => Value::Null,
        };
        let _ = done.send(Some(json!({ "message": js::str_or(b.get("message"), ""), "songs": clean_songs(b.get("songs")), "verse": verse })));
    }

    /// `remoteVoice(req, res)`: a spoken command from the phone (hold to speak, let go: its recording)
    pub(crate) fn remote_voice(&self, body: &[u8], content_type: &str) -> Response {
        let ext = if content_type.contains("wav") {
            ".wav"
        } else if content_type.contains("mp4") || content_type.contains("aac") || content_type.contains("m4a") {
            ".m4a"
        } else if content_type.contains("ogg") {
            ".ogg"
        } else {
            ".webm"
        };
        let dir = self.data_dir().join("uploads");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("voice-{}{ext}", disk::now_ms()));
        let res = (|| -> Result<Response, String> {
            std::fs::write(&file, body).map_err(|e| e.to_string())?;
            let text = self.speech_engine().transcribe_once(&file)?;
            if js::trim(&text).is_empty() {
                return Ok(Response::ok(&json!({ "text": "", "message": "Didn't catch anything. Hold the button while you speak." })));
            }
            let mut out = Map::new();
            out.insert("text".into(), json!(text));
            out.extend(phone_answer(self.ask_console(&text)));
            Ok(Response::ok(&Value::Object(out)))
        })();
        let f = file.clone();
        self.after(2000, move |_| {
            let _ = std::fs::remove_file(f);
        });
        res.unwrap_or_else(|e| ok_err(500, &e))
    }

    /// `viewerAction(b, res, viaTunnel)`: the viewer (6 Dec 2026): the remote's page at /viewer, with no PIN, for anyone
    /// in church to follow along in English: what is on the screen, what is said, and the link to pass on. It changes
    /// nothing, and it cannot send words of its own to Google: only what is on the screen and what was said are put into
    /// English, here, once for all.
    pub fn viewer_action(&self, b: &Value, via_tunnel: bool) -> Response {
        let action = js::str_or(b.get("action"), "");
        if !["state", "screen-text", "live"].contains(&action.as_str()) {
            return ok_err(403, "This page only follows along.");
        }
        let mut v = Map::new();
        v.insert("action".into(), json!(action));
        js::put(&mut v, "since", b.get("since").cloned());
        v.insert("translate".into(), json!(js::truthy(b.get("translate"))));
        v.insert("ro".into(), json!(js::truthy(b.get("ro"))));
        v.insert("next".into(), json!(js::truthy(b.get("next"))));
        js::put(&mut v, "lang", b.get("lang").cloned());
        js::put(&mut v, "ask", b.get("ask").and_then(Value::as_array).map(|a| Value::Array(a.iter().take(3).cloned().collect())));
        self.remote_action(&v, Some(via_tunnel))
    }

    /// `remoteAction(b, res, viewer)`: the phone remote's calls (POST /api/remote with the PIN on the network; the
    /// tunnel's server with its code). viewer: Some(via the tunnel) for the viewer.
    pub fn remote_action(&self, b: &Map<String, Value>, viewer: Option<bool>) -> Response {
        let action = js::str_or(g(b, "action"), "");
        let mut extra = Map::new();
        let s = |k: &str| js::str_or(g(b, k), "");
        match action.as_str() {
            "clear" => self.set_screen(json!({ "type": "clear" }), "phone"),
            // the pictures (13 Dec 2026): the phone lists them, and a picture tapped there goes on the screen whole
            "images" => {
                let list: Vec<Value> = self.list_images().iter().map(|i| json!({ "name": i.get("name"), "added": i.get("added"), "turn": i.get("turn").unwrap_or(&json!(0)) })).collect();
                extra.insert("images".into(), Value::Array(list));
            }
            "show-image" => {
                let Some(name) = self.image_name(g(b, "name")) else { return ok_err(404, "That picture is not there any more.") };
                self.put_picture(&name, (json!(1), json!(0.5), json!(0.5)), "phone", false);
            }
            // PowerPoint (28 Dec 2026): the presentations on the computer, one of them opened, a slide tapped, and the clicker
            "decks" => {
                let n = js::parse_int(g(b, "n")).unwrap_or(10).clamp(1, 100) as usize;
                extra.insert("decks".into(), self.decks_for_phone(n, &js::slice(&s("q"), 100)));
            }
            "decks-search" => _ = self.decks_search(),
            "deck-open" => match self.deck_open_for_phone(&s("id")) {
                Ok(d) => _ = extra.insert("deck".into(), d),
                Err(e) => return ok_err(400, &e),
            },
            "deck-show" => {
                if let Err(e) = self.deck_show_for_phone(&s("id"), js::parse_int(g(b, "i")).unwrap_or(-1).max(-1) as usize) {
                    return ok_err(400, &e);
                }
            }
            "deck-step" => match self.deck_step(&s("id"), js::parse_int(g(b, "by")).unwrap_or(1)) {
                Ok(moved) => _ = extra.insert("moved".into(), json!(moved)),
                Err(e) => return ok_err(400, &e),
            },
            "back" => {
                let m = if self.screen_back() { "Back to what was on screen before." } else { "Nothing to go back to." };
                extra.insert("message".into(), json!(m));
            }
            "hold-on" | "hold-off" => self.set_hold(action == "hold-on", "phone"),
            "next" | "prev" | "show-latest" | "plan-next" | "listen-on" | "listen-off" => {
                if action == "listen-on" || action == "listen-off" {
                    self.set_listening(action == "listen-on", "phone");
                }
                self.broadcast("remote", &json!({ "action": action }));
            }
            "message" => self.set_screen(json!({ "type": "message", "title": js::slice(&s("title"), 200), "text": js::slice(&s("text"), 2000) }), "phone"),
            "video" => {
                let mut v = g(b, "video").and_then(Value::as_object).cloned().unwrap_or_default();
                v.insert("why".into(), json!("phone"));
                self.locked(|st, fx| self.video_action_in(st, fx, &v));
            }
            "videos" => {
                let lib = self.parts().videos.library();
                let mut out = Vec::new();
                for p in lib.get("playlists").and_then(Value::as_array).into_iter().flatten() {
                    for v in p.get("videos").and_then(Value::as_array).into_iter().flatten() {
                        out.push(json!({ "id": v.get("id"), "title": v.get("title"), "duration": js::str_or(v.get("duration"), "") }));
                    }
                }
                extra.insert("videos".into(), Value::Array(out));
            }
            "youtube" => match self.parts().videos.youtube_search(&js::slice(&s("q"), 200)) {
                Ok(r) => {
                    extra.insert("videos".into(), r.get("videos").cloned().unwrap_or(Value::Null));
                    js::put(&mut extra, "corrected", r.get("corrected").cloned());
                }
                Err(e) => return ok_err(502, &format!("YouTube search failed: {e}")),
            },
            "add-video" => {
                if let Err(e) = self.parts().videos.add_video(&s("id")) {
                    return ok_err(400, &e);
                }
            }
            "plan-video" => {
                let id = js::slice(&s("id"), 20);
                let mut st = lk(&self.st);
                let mut items = plan::items(&st.plan);
                // (already in the plan: nothing to add)
                if !id.is_empty() && !items.iter().any(|it| it.get("kind").and_then(Value::as_str) == Some("video") && it.get("id").and_then(Value::as_str) == Some(id.as_str())) {
                    items.push(json!({ "kind": "video", "id": id, "title": js::slice(&s("title"), 300), "text": "", "label": "", "labelEn": "", "book": 0, "chapter": 0,
                        "verse": null, "verseEnd": null }));
                    self.set_plan_in(&mut st, items);
                }
            }
            // the phone's song search: your playlists first, then the video database
            "find-songs" => {
                let q = js::slice(js::trim(&s("q")), 100);
                let nq = aca_text::normalize(&q);
                let mut mine: Vec<Value> = Vec::new();
                if !nq.is_empty() {
                    let lib = self.parts().videos.library();
                    for p in lib.get("playlists").and_then(Value::as_array).into_iter().flatten() {
                        for v in p.get("videos").and_then(Value::as_array).into_iter().flatten() {
                            if aca_text::normalize(&js::str_or(v.get("title"), "")).contains(&nq) && !mine.iter().any(|x| js::strict_eq(x.get("id"), v.get("id"))) {
                                mine.push(json!({ "id": v.get("id"), "title": v.get("title"), "duration": js::str_or(v.get("duration"), ""), "mine": true }));
                            }
                        }
                    }
                }
                let more: Vec<Value> = if nq.is_empty() {
                    Vec::new()
                } else {
                    self.parts().songs.search(&q, 40).into_iter().filter(|v| !mine.iter().any(|x| js::strict_eq(x.get("id"), v.get("id"))))
                        .map(|v| json!({ "id": v.get("id"), "title": v.get("title") })).collect()
                };
                mine.truncate(30);
                mine.extend(more);
                extra.insert("songs".into(), Value::Array(mine));
            }
            // "＋ Plan" on a verse the phone was shown
            "plan-verse" => {
                let bible = self.remote_bible();
                let Some((bk, ch, v, e)) = verse_of(b, bible.as_deref()) else { return ok_err(400, "No such verse.") };
                let mut st = lk(&self.st);
                let mut items = plan::items(&st.plan);
                let there = items.iter().any(|it| {
                    !matches!(it.get("kind").and_then(Value::as_str), Some("video" | "song")) && it.get("book").and_then(Value::as_i64) == Some(bk)
                        && it.get("chapter").and_then(Value::as_i64) == Some(ch) && it.get("verse").and_then(Value::as_i64) == Some(v)
                        && it.get("verseEnd").filter(|x| js::truthy(Some(x))).and_then(Value::as_i64) == e
                });
                if !there {
                    items.push(json!({ "kind": "verse", "book": bk, "chapter": ch, "verse": v, "verseEnd": e, "label": label(bk, ch, v, e, false),
                        "labelEn": label(bk, ch, v, e, true) }));
                    self.set_plan_in(&mut st, items);
                }
                extra.insert("message".into(), json!(format!("Added to the plan: {}", label(bk, ch, v, e, true))));
            }
            // "In Plan" tapped on the phone: take that video out of the plan
            "unplan-video" => {
                let id = js::slice(&s("id"), 20);
                let mut st = lk(&self.st);
                let items = plan::items(&st.plan);
                let is_it = |it: &Value| it.get("kind").and_then(Value::as_str) == Some("video") && it.get("id").and_then(Value::as_str) == Some(id.as_str());
                if items.iter().any(is_it) {
                    let rest = items.into_iter().filter(|it| !is_it(it)).collect();
                    self.set_plan_in(&mut st, rest);
                }
            }
            // PowerPoint on a song in the phone's Found list: the console shows its words
            "show-song" => {
                let id = match g(b, "id") {
                    Some(Value::String(x)) => Some(json!(js::slice(x, 40))),
                    Some(Value::Number(n)) => Some(Value::Number(n.clone())),
                    _ => None,
                };
                let Some(id) = id.filter(|i| i.as_str() != Some("")) else { return ok_err(400, "No such song.") };
                let src = g(b, "src").and_then(Value::as_f64).filter(|f| *f == f.trunc()).map_or(json!(0), js::num);
                self.broadcast("remote", &json!({ "action": "show-song", "id": id, "src": src }));
                let t = js::slice(&s("title"), 200);
                extra.insert("message".into(), json!(format!("On screen: {}", if t.is_empty() { "the song".to_string() } else { t })));
            }
            // a slide tapped in the phone's strip under the song on the screen: the console shows it
            "slide" => {
                let i = js::parse_int(g(b, "index"));
                let total = {
                    let st = lk(&self.st);
                    let song = st.screen.get("song").filter(|s| js::truthy(Some(s)) && st.screen.get("type").and_then(Value::as_str) == Some("lyrics"));
                    song.map(|s| { let t = js::number(s.get("total")); if t.is_nan() { 0.0 } else { t } })
                };
                match (i, total) {
                    (Some(i), Some(t)) if i >= 0 && (i as f64) < t => self.broadcast("remote", &json!({ "action": "slide", "index": i })),
                    _ => return ok_err(400, "That slide is not there."),
                }
            }
            // a plan item tapped on the phone: the console runs it (and keeps its place for "Next in plan")
            "plan-go" => {
                let i = js::parse_int(g(b, "index"));
                let it = i.filter(|i| *i >= 0).and_then(|i| plan::items(&lk(&self.st).plan).get(i as usize).cloned()).filter(|it| js::truthy(Some(it)));
                let (Some(i), Some(it)) = (i, it) else { return ok_err(400, "That plan item is gone.") };
                self.broadcast("remote", &json!({ "action": "plan-go", "index": i }));
                let m = if it.get("kind").and_then(Value::as_str) == Some("video") {
                    format!("Playing: {}", js::string(it.get("title")))
                } else {
                    format!("On screen: {}", if js::truthy(it.get("labelEn")) { js::string(it.get("labelEn")) } else { js::string(it.get("label")) })
                };
                extra.insert("message".into(), json!(m));
            }
            // a verse or hymn typed on the phone: the console does it, like hold-to-speak
            "command" => {
                let text = js::slice(js::trim(&s("text")), 300);
                if text.is_empty() {
                    return ok_err(400, "Type a verse or a hymn title.");
                }
                extra.extend(phone_answer(self.ask_console(&text)));
            }
            // the phone's Bible picker: book names and chapter counts…
            "books" => {
                let Some(bible) = self.remote_bible() else { return ok_err(503, "The Arabic Bible is still downloading. Try again in a minute.") };
                let books: Vec<Value> = BOOK_DEFS.iter().map(|k| json!({ "n": k.num, "ar": crate::phrases::strip_marks(k.ar, false), "en": k.en,
                    "ch": bible.chapter_count(k.num as i64) })).collect();
                extra.insert("books".into(), Value::Array(books));
            }
            // …the verses of one chapter…
            "chapter" => {
                let bible = self.remote_bible();
                let (bk, ch) = (js::parse_int(g(b, "book")), js::parse_int(g(b, "chapter")));
                let (Some(bible), Some(bk), Some(ch)) = (bible, bk, ch) else { return ok_err(400, "No such chapter.") };
                if !bible.valid(bk, Some(ch), None) {
                    return ok_err(400, "No such chapter.");
                }
                let verses: Vec<Value> = (1..=bible.verse_count(bk, ch)).map(|v| json!(crate::phrases::strip_marks(bible.verse(bk, ch, v).unwrap_or(""), false))).collect();
                extra.insert("verses".into(), Value::Array(verses));
            }
            // …and one verse on the screen (the console shows it, as it does for Next)
            "show-ref" => {
                let bible = self.remote_bible();
                let Some((bk, ch, v, e)) = verse_of(b, bible.as_deref()) else { return ok_err(400, "No such verse.") };
                self.broadcast("remote", &json!({ "action": "show-ref", "book": bk, "chapter": ch, "verse": v, "verseEnd": e }));
                extra.insert("message".into(), json!(format!("On screen: {}", label(bk, ch, v, e, true))));
            }
            // the phone's Live view: the sentences said since the last one it has, and the words being said
            "live" => {
                let since = js::parse_int(g(b, "since")).unwrap_or(0);
                let lang = tr_lang(g(b, "lang"));
                let listening = self.speech_engine().listening();
                let live = self.locked(|st, fx| {
                    Self::live_want(st, b, &lang);
                    fx.push(Fx::LiveTranslate);
                    let lines: Vec<&Map<String, Value>> = st.live.lines.iter().filter(|l| l.get("seq").and_then(Value::as_i64).unwrap_or(0) > since).collect();
                    let from = lines.len().saturating_sub(30);
                    // (gone: lines taken back, a slide that was not sung after all; song: one is being sung, so no words being said)
                    json!({ "seq": st.live.seq, "lines": lines[from..].iter().map(|l| live_for_phone(l, &lang)).collect::<Vec<_>>(), "gone": st.live.gone,
                        "words": if listening { st.live.words.clone() } else { String::new() }, "song": st.sung.singing(),
                        "rest": st.tr.rest_until.saturating_sub(disk::now_ms()) })
                });
                extra.insert("live".into(), live);
            }
            // lines into English, with how they sound in English letters (together: one passage, as the screen's lines
            // are, so the next slide asked for ahead is the same request, kept, when it is up)
            "translate" => {
                let texts = lines_of(g(b, "texts"));
                let tr = self.parts().translator;
                let r = if js::truthy(g(b, "together")) { tr.together(&texts, "en", &[]) } else { tr.lines(&texts, "en") };
                match r {
                    Ok(t) => {
                        extra.insert("translated".into(), Value::Array(t));
                    }
                    Err(e) => return ok_err(502, &format!("Could not translate: {e}")),
                }
            }
            // what is on the screen as lines (a song's slide, a verse, a message), and in the phone's language
            "screen-text" => {
                let lang = tr_lang(g(b, "lang"));
                let (mut text, before) = self.locked(|st, fx| {
                    if js::truthy(g(b, "translate")) {
                        Self::songs_want(st, &lang);
                        fx.push(Fx::LiveTranslate);
                    }
                    let t = Self::screen_words(st);
                    let before = Self::slide_before(st, &t);
                    (t, before)
                });
                let lines = lines_of(text.get("lines"));
                if js::truthy(g(b, "translate")) && !lines.is_empty() {
                    // (each slide after the slide before it, for its meaning; b.next: the song's next slide after this one,
                    //  asked for ahead so its English is ready when it is up)
                    let tr = self.parts().translator;
                    let r = if js::truthy(g(b, "next")) {
                        let next = lines_of(text.get("next"));
                        if next.is_empty() { Ok(Vec::new()) } else { tr.together(&next, &lang, &lines) }.map(|t| ("nextTranslated", t))
                    } else {
                        tr.together(&lines, &lang, &before).map(|t| ("translated", t))
                    };
                    match r {
                        Ok((k, t)) => {
                            text.insert(k.into(), Value::Array(t));
                        }
                        Err(e) => {
                            text.insert("error".into(), json!(format!("Could not translate: {e}")));
                        }
                    }
                }
                extra.insert("screenText".into(), Value::Object(text));
            }
            "state" => {}
            _ => return ok_err(400, "unknown action"),
        }
        self.remote_answer(extra, viewer)
    }

    fn remote_answer(&self, extra: Map<String, Value>, viewer: Option<bool>) -> Response {
        let sp = self.speech_engine();
        let (listening, status, engine) = (sp.listening(), sp.status(), js::str_or(sp.config().get("provider"), ""));
        let share = viewer.map(|t| self.viewer_share(t));
        let st = lk(&self.st);
        let sc = &st.screen;
        let ty = sc.get("type").and_then(Value::as_str).unwrap_or("");
        let song = if ty == "lyrics" { sc.get("song").filter(|s| js::truthy(Some(s))) } else { None };
        let text = Self::screen_words(&st);
        // (lines: the words on the screen, for the phone's picture of it; next: the first lines of the song's next slide)
        let image = sc.get("image").filter(|_| ty == "image");
        let title = [sc.get("title"), sc.get("video").and_then(|v| v.get("title")), song.and_then(|s| s.get("title")),
            image.filter(|_| viewer.is_none()).and_then(|i| i.get("deck").and_then(|d| d.get("name")).or_else(|| i.get("name")))]
            .into_iter().find(|v| js::truthy(*v)).flatten().cloned().unwrap_or(if ty == "link" { json!("Viewer") } else { json!("") });
        let mut scr = Map::new();
        scr.insert("type".into(), sc.get("type").cloned().unwrap_or(Value::Null));
        js::put(&mut scr, "label", sc.get("label").cloned());
        js::put(&mut scr, "labelEn", sc.get("labelEn").cloned());
        scr.insert("title".into(), title);
        // (a song's slide, or a presentation's)
        let deck = image.and_then(|i| i.get("deck"));
        js::put(&mut scr, "slide", song.map(|s| s.get("slide")).or(deck.map(|d| d.get("i"))).map(|n| js::num(js::number(n) + 1.0)));
        js::put(&mut scr, "total", song.map(|s| s.get("total").cloned().unwrap_or(Value::Null)).or(deck.and_then(|d| d.get("n")).cloned()));
        // (which presentation, for the remote's PowerPoint tab)
        js::put(&mut scr, "deck", deck.filter(|_| viewer.is_none()).and_then(Self::deck_for_phone));
        scr.insert("key".into(), text.get("key").cloned().unwrap_or(Value::Null));
        // (the picture itself, by its key, and the part of it that is on the screen)
        js::put(&mut scr, "pic", image.map(|i| json!({ "k": i.get("k"), "zoom": i.get("zoom"), "x": i.get("x"), "y": i.get("y") })));
        js::put(&mut scr, "link", sc.get("link").filter(|_| ty == "link").and_then(|l| l.get("kind")).cloned());
        let lines = text.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
        scr.insert("lines".into(), Value::Array(lines.into_iter().take(12).collect()));
        let next = text.get("next").and_then(Value::as_array).filter(|n| !n.is_empty()).map(|n| Value::Array(n.iter().take(6).cloned().collect()));
        js::put(&mut scr, "next", next);
        let mut out = Map::new();
        out.insert("ok".into(), json!(true));
        out.insert("screen".into(), Value::Object(scr));
        if let Some(share) = share {
            // (the viewer: what is on the screen and whether it listens; not the plan, the cards found or the video's controls)
            out.insert("listening".into(), json!(listening));
            out.insert("engine".into(), json!(engine));
            out.insert("share".into(), share);
        } else {
            let video = if ty == "video" {
                let vid = sc.get("video");
                let mut v = Map::new();
                v.insert("id".into(), vid.and_then(|v| v.get("id")).cloned().unwrap_or(Value::Null));
                v.insert("title".into(), vid.and_then(|v| v.get("title")).cloned().unwrap_or(Value::Null));
                v.insert("paused".into(), json!(js::truthy(sc.get("paused"))));
                v.insert("volume".into(), json!(st.video_volume));
                v.insert("muted".into(), json!(st.video_muted));
                if let Some(vs) = st.video_status.as_ref().filter(|vs| js::strict_eq(vs.get("id"), vid.and_then(|v| v.get("id")))) {
                    for k in ["time", "duration", "playing"] {
                        v.insert(k.into(), vs.get(k).cloned().unwrap_or(Value::Null));
                    }
                    v.insert("age".into(), json!(disk::now_ms().saturating_sub(vs.get("at").and_then(Value::as_u64).unwrap_or(0))));
                }
                Value::Object(v)
            } else {
                Value::Null
            };
            let items = plan::items(&st.plan);
            out.insert("video".into(), video);
            out.insert("planItems".into(), json!(items.len()));
            let found: Vec<Value> = st.found.iter().take(15).cloned().collect();
            let (hold, can_back, found_seq) = (st.hold, !st.stack.is_empty(), st.found_seq);
            drop(st);
            out.insert("plan".into(), Value::Array(items.iter().map(|it| self.plan_for_phone(it)).collect()));
            out.insert("listening".into(), json!(listening));
            out.insert("speech".into(), status.get("state").cloned().unwrap_or(Value::Null));
            out.insert("engine".into(), json!(engine));
            out.insert("hold".into(), json!(hold));
            out.insert("canBack".into(), json!(can_back));
            out.insert("found".into(), Value::Array(found));
            out.insert("foundSeq".into(), json!(found_seq));
        }
        for (k, v) in extra {
            out.insert(k, v);
        }
        Response::ok(&js::norm(Value::Object(out)))
    }
}

/// `new URL(url).origin`
fn origin(url: &str) -> Option<String> {
    let i = url.find("://")?;
    let rest = &url[i + 3..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    (end > 0).then(|| format!("{}://{}", url[..i].to_lowercase(), &rest[..end]))
}
