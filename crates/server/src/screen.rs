//! What is on the screen (server.js 443-502, 568-574, 1096-1117, 1812-1836). Every change of the screen comes through
//! here: it goes to the displays and consoles, into the history and the log (with the time, and who or what did it),
//! and the screen before it is kept for Back.
use crate::{Fx, Server, State, disk, js};
use serde_json::{Map, Value, json};

fn ty(o: &Map<String, Value>) -> &str {
    o.get("type").and_then(Value::as_str).unwrap_or("")
}
fn field<'a>(o: &'a Map<String, Value>, a: &str, b: &str) -> Option<&'a Value> {
    o.get(a).and_then(|x| x.get(b))
}

/// `sameScreen(a, b)`
pub(crate) fn same_screen(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    if !js::strict_eq(a.get("type"), b.get("type")) {
        return false;
    }
    match ty(a) {
        "clear" => true,
        "show" => js::same_json(a.get("ref"), b.get("ref")),
        "message" => js::strict_eq(a.get("title"), b.get("title")) && js::strict_eq(a.get("text"), b.get("text")),
        "video" => js::strict_eq(field(a, "video", "id"), field(b, "video", "id")),
        "link" => js::strict_eq(field(a, "link", "kind"), field(b, "link", "kind")) && js::strict_eq(field(a, "link", "url"), field(b, "link", "url")) && field(a, "link", "see") == field(b, "link", "see"),
        _ => false,
    }
}

impl Server {
    /// `setScreen(next, why)`
    pub(crate) fn set_screen_in(&self, st: &mut State, fx: &mut Vec<Fx>, next: Map<String, Value>, why: &str) {
        let same = same_screen(&st.screen, &next);
        if same && ty(&next) == "clear" {
            return;
        }
        let by = if why.is_empty() { "operator" } else { why };
        let (nt, ct) = (ty(&next).to_string(), ty(&st.screen).to_string());
        // the same picture, zoomed in or moved, or the next slide of the same song: changed where it is (Back and the
        // history do not keep every step of that)
        let deck = |s: &Map<String, Value>, k: &str| field(s, "image", "deck").and_then(|d| d.get(k)).cloned();
        let same_deck = nt == "image" && ct == "image" && deck(&next, "path").is_some() && deck(&next, "path") == deck(&st.screen, "path");
        if same_deck
            || (nt == "image" && ct == "image" && js::strict_eq(field(&st.screen, "image", "name"), field(&next, "image", "name")))
            || (nt == "lyrics" && ct == "lyrics" && js::strict_eq(field(&st.screen, "song", "id"), field(&next, "song", "id")))
            || (nt == "link" && ct == "link" && js::strict_eq(field(&st.screen, "link", "kind"), field(&next, "link", "kind")))
        {
            // (a song's slide moving on is in the log, with what moved it: 'sung' when its words were heard, so a service
            // shows where the following went; since 3.4.16)
            if nt == "lyrics" && !js::strict_eq(field(&next, "song", "slide"), field(&st.screen, "song", "slide")) {
                let slide = js::number(field(&next, "song", "slide")) + 1.0;
                self.log_line("screen", &format!("song: {}, slide {} of {}  ({by})", js::string(field(&next, "song", "title")),
                    js::num_string(slide), js::string(field(&next, "song", "total"))));
            }
            if same_deck && deck(&next, "i") != deck(&st.screen, "i") {
                self.log_line("screen", &format!("presentation: {}, slide {} of {}  ({by})", js::string(deck(&next, "name").as_ref()),
                    js::num_string(js::number(deck(&next, "i").as_ref()) + 1.0), js::string(deck(&next, "n").as_ref())));
            }
            st.screen = stamped(next, by);
            self.broadcast("screen", &Value::Object(st.screen.clone()));
            if nt == "lyrics" {
                self.sung_screen(st, fx);
            }
            if nt == "image" {
                Self::live_picture(st, true);
            }
            return;
        }
        // API.Bible's text going on the screen (or its English coming to a verse that is up): a view, reported to them
        if nt == "show" && js::truthy(next.get("fumsToken")) && (!same || !js::strict_eq(st.screen.get("fumsToken"), next.get("fumsToken"))) {
            fx.push(Fx::Fums(js::string(next.get("fumsToken"))));
        }
        if !same && ct != "video" {
            let prev = std::mem::take(&mut st.screen);
            st.stack.push(prev);
            if st.stack.len() > 10 {
                st.stack.remove(0);
            }
        }
        st.screen = stamped(next, by);
        self.broadcast("screen", &Value::Object(st.screen.clone()));
        self.record_screen(st, why);
        self.live_verse(st, fx);
        Self::live_picture(st, false);
        self.sung_screen(st, fx);
        self.send_phrases(st);
    }

    fn record_screen(&self, st: &State, why: &str) {
        let s = &st.screen;
        let g = |k: &str| s.get(k).cloned();
        let mut h = Map::new();
        let t = ty(s).to_string();
        let kind = match t.as_str() {
            "show" => {
                js::put(&mut h, "label", g("label"));
                js::put(&mut h, "labelEn", g("labelEn"));
                js::put(&mut h, "ref", g("ref"));
                "shown"
            }
            "message" => {
                js::put(&mut h, "title", g("title"));
                js::put(&mut h, "text", g("text"));
                "message"
            }
            "video" => {
                js::put(&mut h, "id", field(s, "video", "id").cloned());
                js::put(&mut h, "title", field(s, "video", "title").cloned());
                "video"
            }
            "image" if field(s, "image", "deck").is_some() => {
                for k in ["path", "name", "i", "n"] {
                    js::put(&mut h, k, field(s, "image", "deck").and_then(|d| d.get(k)).cloned());
                }
                "deck"
            }
            "image" => {
                js::put(&mut h, "name", field(s, "image", "name").cloned());
                "image"
            }
            // (the slide: the History tab's runs of slides)
            "lyrics" => {
                for k in ["id", "title", "slide", "total"] {
                    js::put(&mut h, k, field(s, "song", k).cloned());
                }
                "song"
            }
            "link" => {
                js::put(&mut h, "kind", field(s, "link", "kind").cloned());
                "link"
            }
            _ => "clear",
        };
        h.insert("why".into(), json!(why));
        self.history(kind, h);
        let opt = |v: Option<&Value>| if js::truthy(v) { js::string(v) } else { String::new() };
        let what = match t.as_str() {
            "show" => if js::truthy(s.get("labelEn")) { js::string(s.get("labelEn")) } else { js::string(s.get("label")) },
            "message" => format!("message: {}", if js::truthy(s.get("title")) { js::string(s.get("title")) } else { js::slice(&opt(s.get("text")), 40) }),
            "video" => format!("video: {}", js::string(field(s, "video", "title"))),
            "image" => match field(s, "image", "deck") {
                Some(d) => format!("presentation: {}, slide {} of {}", js::string(d.get("name")), js::num_string(js::number(d.get("i")) + 1.0), js::string(d.get("n"))),
                None => format!("picture: {}", js::string(field(s, "image", "name"))),
            },
            "lyrics" => format!("song: {}", js::string(field(s, "song", "title"))),
            "link" => format!("link: {}", js::string(field(s, "link", "kind"))),
            _ => "cleared".into(),
        };
        self.log_line("screen", &format!("{what}{}", if why.is_empty() { String::new() } else { format!("  ({why})") }));
    }

    /// `screenBack()`: the screen from before comes back (the wrong one is not kept)
    pub(crate) fn screen_back_in(&self, st: &mut State, fx: &mut Vec<Fx>) -> bool {
        let Some(mut prev) = st.stack.pop() else { return false };
        prev.insert("at".into(), json!(disk::now_ms()));
        prev.insert("back".into(), json!(true));
        let show = ty(&prev) == "show";
        if show {
            prev.insert("why".into(), json!("back"));
        }
        // (a picture that was turned since)
        self.as_turned(st, prev.get_mut("image"));
        if show && js::truthy(prev.get("fumsToken")) {
            fx.push(Fx::Fums(js::string(prev.get("fumsToken"))));
        }
        st.screen = prev;
        self.broadcast("screen", &Value::Object(st.screen.clone()));
        self.record_screen(st, "back");
        self.sung_screen(st, fx);
        self.send_phrases(st);
        true
    }
    pub fn screen_back(&self) -> bool {
        self.locked(|st, fx| self.screen_back_in(st, fx))
    }
    /// Puts something on the screen (`setScreen(next, why)`).
    pub fn set_screen(&self, next: Value, why: &str) {
        if let Value::Object(o) = next {
            self.locked(|st, fx| self.set_screen_in(st, fx, o, why));
        }
    }

    /// Hold: nothing goes on the screen by itself (every console follows it)
    pub(crate) fn set_hold_in(&self, st: &mut State, on: bool, by: &str) {
        if st.hold == on {
            return;
        }
        st.hold = on;
        self.broadcast("hold", &json!({ "on": on }));
        let mut h = Map::new();
        h.insert("by".into(), json!(by));
        self.history(if on { "hold-on" } else { "hold-off" }, h);
        self.log_line("screen", &format!("Hold {}{}", if on { "on" } else { "off" }, if by.is_empty() { String::new() } else { format!("  ({by})") }));
    }
    pub fn set_hold(&self, on: bool, by: &str) {
        let mut st = crate::lk(&self.st);
        self.set_hold_in(&mut st, on, by);
    }
    pub fn hold(&self) -> bool {
        crate::lk(&self.st).hold
    }

    /// `videoAction(b)`: play / pause / resume / restart / stop / seek (t) / skip (by) / volume / mute, from the console
    /// or the phone
    pub(crate) fn video_action_in(&self, st: &mut State, fx: &mut Vec<Fx>, b: &Map<String, Value>) {
        let num = |x: Option<&Value>, lo: f64, hi: f64| {
            let n = js::parse_float(x);
            n.is_finite().then(|| hi.min(lo.max(n)))
        };
        let action = b.get("action").and_then(Value::as_str).unwrap_or("");
        let is_video = ty(&st.screen) == "video";
        let why = js::str_or(b.get("why"), "operator");
        if action == "play" && js::truthy(b.get("id")) {
            st.video_status = None;
            let mut v = Map::new();
            v.insert("type".into(), json!("video"));
            v.insert("video".into(), json!({ "id": js::slice(&js::string(b.get("id")), 20), "title": js::slice(&js::str_or(b.get("title"), ""), 300) }));
            v.insert("paused".into(), json!(false));
            v.insert("volume".into(), json!(st.video_volume));
            v.insert("muted".into(), json!(st.video_muted));
            self.set_screen_in(st, fx, v, &why);
        } else if is_video && matches!(action, "pause" | "resume" | "restart") {
            st.screen.insert("paused".into(), json!(action == "pause"));
            self.log_line("video", &format!("{}  ({why})", match action { "pause" => "paused", "resume" => "plays on", _ => "from its start again" }));
            self.broadcast("video-control", &json!({ "action": action, "at": disk::now_ms() }));
        } else if is_video && action == "seek" && num(b.get("t"), 0.0, 86400.0).is_some() {
            self.broadcast("video-control", &json!({ "action": "seek", "t": js::num(num(b.get("t"), 0.0, 86400.0).unwrap_or(0.0)), "at": disk::now_ms() }));
        } else if is_video && action == "skip" && num(b.get("by"), -3600.0, 3600.0).is_some() {
            self.broadcast("video-control", &json!({ "action": "skip", "by": js::num(num(b.get("by"), -3600.0, 3600.0).unwrap_or(0.0)), "at": disk::now_ms() }));
        } else if action == "volume" && num(b.get("volume"), 0.0, 100.0).is_some() {
            st.video_volume = js::round(num(b.get("volume"), 0.0, 100.0).unwrap_or(100.0)) as i64;
            if st.video_volume > 0 {
                st.video_muted = false;
            }
            self.video_audio_changed(st);
        } else if action == "mute" {
            st.video_muted = js::truthy(b.get("muted"));
            self.video_audio_changed(st);
        } else if action == "stop" && is_video {
            let mut c = Map::new();
            c.insert("type".into(), json!("clear"));
            self.set_screen_in(st, fx, c, &why);
        }
    }
    fn video_audio_changed(&self, st: &mut State) {
        if ty(&st.screen) == "video" {
            st.screen.insert("volume".into(), json!(st.video_volume));
            st.screen.insert("muted".into(), json!(st.video_muted));
        }
        self.broadcast("video-control", &json!({ "action": "volume", "volume": st.video_volume, "muted": st.video_muted, "at": disk::now_ms() }));
    }

    /// `liveVerse(sc)`: a verse going on the screen comes into the Live view too, with its words (and its English, when
    /// the screen has it), not only what was said around it (the user, 6 Dec: «when a Bible verse shows on screen, I need
    /// it to show here too, not just the reference»). Its English often comes a moment after the verse: the same verse
    /// within a minute is changed where it is (a new seq, so the phones that have it take the change), not added again.
    fn live_verse(&self, st: &mut State, fx: &mut Vec<Fx>) {
        let sc = &st.screen;
        let Some(verses) = sc.get("verses").and_then(Value::as_array).filter(|v| ty(sc) == "show" && !v.is_empty()) else { return };
        let many = verses.len() > 1;
        let strip = |s: String| js::trim(&crate::phrases::strip_marks(&s, true)).to_string();
        let num_of = |v: &Value| match v.get("n") {
            Some(n) if many && !n.is_null() => format!("{} ", js::string(Some(n))),
            _ => String::new(),
        };
        let text = js::slice(&verses.iter().map(|v| num_of(v) + &strip(js::str_or(v.get("text"), ""))).filter(|s| !s.is_empty())
            .collect::<Vec<_>>().join(" "), 2400);
        let en = match sc.get("en").and_then(Value::as_array).filter(|a| !a.is_empty()) {
            Some(a) => js::slice(&a.iter().map(|v| num_of(v) + js::trim(&js::str_or(v.get("text"), ""))).collect::<Vec<_>>().join(" "), 2400),
            None => String::new(),
        };
        let label = if js::truthy(sc.get("labelEn")) { js::string(sc.get("labelEn")) } else { js::str_or(sc.get("label"), "") };
        let key = format!("{label}:{}", verses.iter().map(|v| js::str_nn(v.get("n"))).collect::<Vec<_>>().join(","));
        let en_version = js::str_or(sc.get("enVersion"), "");
        let (label_ar, label_en) = (js::str_or(sc.get("label"), ""), js::str_or(sc.get("labelEn"), ""));
        let now = disk::now_ms();
        let live = &mut st.live;
        if let Some(last) = live.lines.iter_mut().rev().find(|l| l.get("kind").and_then(Value::as_str) == Some("verse")) {
            if last.get("key").and_then(Value::as_str) == Some(key.as_str()) && now.saturating_sub(last.get("t").and_then(Value::as_u64).unwrap_or(0)) < 60000 {
                let changed_text = last.get("text").and_then(Value::as_str) != Some(text.as_str());
                if changed_text || last.get("en").and_then(Value::as_str) != Some(en.as_str()) {
                    if changed_text {
                        last.insert("trs".into(), Value::Null);
                        last.insert("trErr".into(), Value::Null);
                    }
                    live.seq += 1;
                    last.insert("text".into(), json!(text));
                    last.insert("en".into(), json!(en));
                    last.insert("enVersion".into(), json!(en_version));
                    last.insert("seq".into(), json!(live.seq));
                }
                return;
            }
        }
        live.seq += 1;
        let seq = live.seq;
        let line = json!({ "seq": seq, "id": format!("verse{seq}"), "t": now, "kind": "verse", "key": key, "text": text, "en": en,
            "enVersion": en_version, "label": label_ar, "labelEn": label_en, "lang": "ar" });
        if let Value::Object(o) = line {
            live.lines.push(o);
        }
        if live.lines.len() > 60 {
            live.lines.remove(0);
        }
        fx.push(Fx::LiveTranslate);
    }
}

fn stamped(mut next: Map<String, Value>, by: &str) -> Map<String, Value> {
    next.insert("at".into(), json!(disk::now_ms()));
    next.insert("by".into(), json!(by));
    next
}
