//! The phones' Live view and its translation (server.js 2499-2587): what is said, the verses put on the screen, and since
//! 23 Dec 2026 the slides of a song as they are sung (the user: «when a YouTube song is going, get the words from matching
//! in the slides and translate that instead of translating live what is heard»).
//!
//! A song: the console's rules know the song of the video on the screen and the slide being sung (aca-brain's singing.rs),
//! and say so with POST /api/sung. While it is sung the phones get its slides, exactly as they are written, each as one
//! line of the Live view and as the words on the screen (`screen_text`), and what is heard is kept back; when it was not
//! the song after all (somebody speaking over it) the sentences kept back are given and it goes on as without a song. A
//! song whose own slides are on the screen is the same: each slide put up is a line of the Live view.
//! Each slide is translated whole, after the slide before it, once: the song's slides one after another as soon as it is
//! known, in the languages the phones follow along in, and kept (aca-net's translate.rs).
use crate::parts::Translator;
use crate::phrases::without_times;
use crate::{Fx, Server, State, disk, js, lk, plan};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::Arc;

/// A song on the screen, by its slides or by a video of it, as the console told it last
#[derive(Default)]
pub(crate) struct Sung {
    /// "v:<video id>" or "l:<song id>"; "": no song known
    up: String,
    id: Value,
    title: String,
    total: usize,
    /// every slide's lines, in the order sung
    slides: Vec<Vec<String>>,
    /// a video's slide being sung, its lines and the next one's
    at: Option<usize>,
    lines: Vec<String>,
    next: Vec<String>,
    /// it is being sung: what is heard is kept back
    on: bool,
    /// the sentences kept back
    held: Vec<Map<String, Value>>,
    /// the last sentence that was the song's
    seg: Option<f64>,
    /// the lines given for it in the Live view, and since when
    given: Vec<String>,
    since: u64,
    /// the line given for the slide it is on (None: the line before it has the same words)
    fresh: Option<String>,
    /// the number of the last message (they may come in another order)
    n: f64,
    /// the slides asked for ahead: (language, lines)
    asked: HashSet<(String, String)>,
}

/// "v:<video id>" for a video on the screen, "l:<song id>" for a song's slides, "" for anything else
fn singing_of(sc: &Map<String, Value>) -> String {
    let id = |k: &str| js::string(sc.get(k).and_then(|x| x.get("id")));
    match sc.get("type").and_then(Value::as_str) {
        Some("video") => format!("v:{}", id("video")),
        Some("lyrics") => format!("l:{}", id("song")),
        _ => String::new(),
    }
}
/// a slide's lines as they come (12 at most), without the «×2» of a line sung twice
fn lines_in(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().map(|x| js::slice(&without_times(&js::string(Some(x))), 300)).filter(|x| !x.is_empty()).take(12).collect()).unwrap_or_default()
}
fn kind(l: &Map<String, Value>) -> &str {
    l.get("kind").and_then(Value::as_str).unwrap_or("")
}
fn text_of<'a>(l: &'a Map<String, Value>, k: &str) -> &'a str {
    l.get(k).and_then(Value::as_str).unwrap_or("")
}
fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}
fn list(l: &[String]) -> Value {
    json!(l)
}

/// the parts of a line kept for the server only
const OWN: [&str; 6] = ["trs", "trErr", "ask", "prev", "name", "turn"];

/// a line for a phone, with its translation in the phone's language (as tr and trError, the names before 7 Dec 2026)
pub(crate) fn live_for_phone(l: &Map<String, Value>, lang: &str) -> Value {
    let of = |k: &str| l.get(k).and_then(|t| t.get(lang)).filter(|t| js::truthy(Some(t))).cloned();
    let mut out: Map<String, Value> = l.iter().filter(|(k, _)| !OWN.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    out.insert("tr".into(), of("trs").unwrap_or(Value::Null));
    out.insert("trError".into(), of("trErr").unwrap_or(json!("")));
    Value::Object(out)
}

fn has(l: &Map<String, Value>, field: &str, lang: &str) -> bool {
    l.get(field).and_then(|t| t.get(lang)).is_some_and(|t| js::truthy(Some(t)))
}
fn asks(l: &Map<String, Value>, lang: &str) -> bool {
    l.get("ask").and_then(Value::as_array).is_some_and(|a| a.iter().any(|x| x.as_str() == Some(lang)))
}
/// a line's translation (trs) or why there is none (trErr) in a language, and nobody asks for it any more
fn put(l: &mut Map<String, Value>, field: &str, lang: &str, v: Value, seq: u64) {
    let mut m = l.get(field).and_then(Value::as_object).cloned().unwrap_or_default();
    m.insert(lang.into(), v);
    l.insert(field.into(), Value::Object(m));
    if let Some(Value::Array(a)) = l.get_mut("ask") {
        a.retain(|x| x.as_str() != Some(lang));
        if a.is_empty() {
            l.insert("ask".into(), Value::Null);
        }
    }
    l.insert("seq".into(), json!(seq));
}
/// a slide's translation as its line has it: whole (en, roman: as a sentence's, for a page that knows no songs) and line by line
fn slide_tr(res: &[Value]) -> Value {
    let all = |k: &str| res.iter().map(|t| js::str_or(t.get(k), "")).collect::<Vec<_>>().join("\n");
    json!({ "en": all("en"), "roman": all("roman"), "lines": res.iter().map(|t| json!({ "en": t.get("en"), "roman": t.get("roman") })).collect::<Vec<_>>() })
}
/// whether every line of an answer is a translation
fn whole(res: &[Value], n: usize) -> bool {
    res.len() == n && res.iter().all(|t| !js::truthy(t.get("error")) && !js::truthy(t.get("retryIn")))
}

/// What is asked of the translator next
struct Job {
    lang: String,
    texts: Vec<String>,
    /// the lines just before them, for their meaning
    before: Vec<String>,
    to: To,
}
enum To {
    /// sentences of the Live view (their ids), one text each
    Lines(Vec<String>),
    /// a song's slide in the Live view: its lines
    Slide(String),
    /// a slide not sung yet
    Ahead,
}

impl Sung {
    /// a song is being sung: what is heard is not shown
    pub(crate) fn singing(&self) -> bool {
        self.on
    }
}

impl Server {
    // ------------------------------------------------------------------ the lines

    /// one more line in the Live view (the newest 60 are kept) -> its id
    fn live_push(st: &mut State, id: &str, l: Value) -> String {
        st.live.seq += 1;
        let id = format!("{id}{}", st.live.seq);
        let mut o = plan::obj(json!({ "seq": st.live.seq, "id": id }));
        o.extend(plan::obj(l));
        st.live.lines.push(o);
        if st.live.lines.len() > 60 {
            st.live.lines.remove(0);
        }
        id
    }
    /// a picture put on the screen is a line of the Live view too (24 Dec 2026, the user: "Live tab should also show the
    /// image"). still: it was up already, and may have been turned
    pub(crate) fn live_picture(st: &mut State, still: bool) {
        let Some(i) = st.screen.get("image").and_then(Value::as_object).filter(|_| st.screen.get("type").and_then(Value::as_str) == Some("image")) else { return };
        let (k, name, turn, now) = (text_of(i, "k").to_string(), text_of(i, "name").to_string(), i.get("turn").cloned().unwrap_or(json!(0)), disk::now_ms());
        let last = st.live.lines.iter_mut().rev().find(|l| kind(l) == "image" && text_of(l, "name") == name);
        if let Some(l) = last.filter(|l| still || now.saturating_sub(l.get("t").and_then(Value::as_u64).unwrap_or(0)) < 60_000) {
            if text_of(l, "k") != k {
                st.live.seq += 1;
                l.extend(plan::obj(json!({ "seq": st.live.seq, "k": k, "turn": turn })));
            }
            return;
        }
        Self::live_push(st, "image", json!({ "t": now, "kind": "image", "k": k, "name": name, "turn": turn, "text": "", "lang": "" }));
    }
    /// a line taken back: the pages that have it are told (`gone`)
    fn live_back(st: &mut State, id: &str) {
        st.live.lines.retain(|l| text_of(l, "id") != id);
        st.sung.given.retain(|g| g != id);
        st.live.gone.push(id.to_string());
        let extra = st.live.gone.len().saturating_sub(20);
        st.live.gone.drain(..extra);
    }
    /// words heard (on_transcript): into the Live view, unless they are a song's
    pub(crate) fn live_heard(&self, st: &mut State, fx: &mut Vec<Fx>, t: &Value, text: &str, fin: bool) {
        // (a paused video: nobody sings along)
        let kept = st.sung.on && !js::truthy(st.screen.get("paused"));
        if !fin {
            st.live.words = if kept { String::new() } else { js::slice_end(text, 400) };
            return;
        }
        st.live.words.clear();
        let line = json!({ "t": disk::now_ms(), "text": js::slice(text, 600), "lang": js::str_or(t.get("lang"), "") });
        let seg = js::number(t.get("seg"));
        if st.sung.up.is_empty() || (st.sung.on && !kept) {
            let id = Self::live_push(st, "s", line);
            st.live.said = Some((seg, id));
            fx.push(Fx::LiveTranslate);
        } else if st.sung.seg != Some(seg) {
            st.sung.held.push(plan::obj(line));
            if !kept {
                // (the song is known and not sung yet: the console says at once whether this is the first of it; should it say
                //  nothing, the sentence is given a second later)
                self.after(1000, |s| {
                    s.locked(|st, fx| {
                        if !st.sung.on {
                            Self::live_held(st, fx);
                        }
                    })
                });
            }
        }
    }
    /// the sentences kept back were not the song's: given
    fn live_held(st: &mut State, fx: &mut Vec<Fx>) {
        for l in std::mem::take(&mut st.sung.held) {
            Self::live_push(st, "s", Value::Object(l));
            fx.push(Fx::LiveTranslate);
        }
    }
    /// a slide being sung: a line of its own, unless it is the last one there already
    fn live_slide(st: &mut State, fx: &mut Vec<Fx>, k: usize, lines: &[String]) {
        let text = lines.join("\n");
        if st.live.lines.last().is_some_and(|l| kind(l) == "song" && text_of(l, "text") == text) {
            return;
        }
        let s = &st.sung;
        let prev = k.checked_sub(1).and_then(|p| s.slides.get(p)).cloned().unwrap_or_default();
        let line = json!({ "t": disk::now_ms(), "kind": "song", "key": format!("song:{}:{k}", js::string(Some(&s.id))), "title": s.title, "slide": k + 1,
            "total": s.total, "lines": list(lines), "text": text, "lang": "ar", "prev": list(&prev) });
        let id = Self::live_push(st, "song", line);
        if st.sung.given.is_empty() {
            st.sung.since = disk::now_ms();
        }
        st.sung.given.push(id.clone());
        st.sung.fresh = Some(id);
        fx.push(Fx::LiveTranslate);
    }

    // ------------------------------------------------------------------ the song

    /// the screen changed: a song that is not on it any more, and a song's slide put up
    pub(crate) fn sung_screen(&self, st: &mut State, fx: &mut Vec<Fx>) {
        let up = singing_of(&st.screen);
        if up != st.sung.up {
            // (kept back while it was being sung to its end: badly heard words of it, or a word or two over it)
            if !st.sung.on {
                Self::live_held(st, fx);
            }
            st.sung = Sung { n: st.sung.n, ..Sung::default() };
        }
        let Some(song) = st.screen.get("song").filter(|s| up.starts_with("l:") && js::truthy(Some(s))).cloned() else { return };
        let of = |k: &str| js::number(song.get(k)).max(0.0) as usize;
        let lines = lines_in(song.get("lines"));
        if lines.is_empty() {
            return;
        }
        let s = &mut st.sung;
        (s.up, s.id, s.title, s.total) = (up, song.get("id").cloned().unwrap_or(Value::Null), js::str_or(song.get("title"), ""), of("total"));
        // (slides gone through quickly: the one it stops at)
        let quick = st.live.lines.last().filter(|l| kind(l) == "song" && disk::now_ms().saturating_sub(l.get("t").and_then(Value::as_u64).unwrap_or(0)) < 1500);
        if let Some(id) = quick.filter(|l| text_of(l, "text") != lines.join("\n")).map(|l| text_of(l, "id").to_string()) {
            Self::live_back(st, &id);
        }
        Self::live_slide(st, fx, of("slide"), &lines);
    }

    /// `POST /api/sung`: what the console's rules say of the song on the screen (aca-brain's singing.rs, sing_tell): { n, up,
    /// song, title, total, on, seg?, slide?, lines?, next?, sure?, undo?, slides? }
    pub fn sung(&self, b: &Value) {
        self.locked(|st, fx| {
            let (up, n) = (js::str_or(b.get("up"), ""), js::number(b.get("n")));
            if up.is_empty() || up != singing_of(&st.screen) {
                return; // (it is not on the screen any more)
            }
            let video = up.starts_with("v:");
            if st.sung.up != up || !js::strict_eq(Some(&st.sung.id), b.get("song")) {
                if n <= st.sung.n {
                    return; // (late: of the song it was taken for before)
                }
                // (another song than it was taken for at first: its slides are taken back; later on, another song of the same video)
                if disk::now_ms().saturating_sub(st.sung.since) < 60_000 {
                    for id in std::mem::take(&mut st.sung.given) {
                        Self::live_back(st, &id);
                    }
                }
                let held = std::mem::take(&mut st.sung.held);
                let title = js::slice(&js::str_or(b.get("title"), ""), 200);
                self.log_line("sung", &format!("the song of the video: «{title}»"));
                st.sung = Sung { up, id: b.get("song").cloned().unwrap_or(Value::Null), title, total: js::number(b.get("total")).max(0.0) as usize, held, n: st.sung.n,
                    ..Sung::default() };
            }
            if let Some(all) = b.get("slides").and_then(Value::as_array) {
                // (not given to the speech model as words to listen for: it then heard them where nobody sang them: crates/brain/NOTES.md)
                st.sung.slides = all.iter().take(200).map(|x| lines_in(Some(x))).collect();
                fx.push(Fx::LiveTranslate);
            }
            if n <= st.sung.n {
                return;
            }
            st.sung.n = n;
            let on = js::truthy(b.get("on"));
            if let Some(seg) = b.get("seg").and_then(Value::as_f64) {
                st.sung.seg = Some(seg);
                st.sung.held.clear(); // (the sentences before it were the song's too, heard badly)
                // (the sentence the song was found by, given already)
                if let Some((_, id)) = st.live.said.take_if(|x| x.0 == seg) {
                    Self::live_back(st, &id);
                }
            }
            let k = Some(js::number(b.get("slide"))).filter(|k| video && on && *k >= 0.0).map(|k| k as usize);
            let new = k.is_some() && k != st.sung.at;
            // (the slide told before was not sung)
            let undo = js::truthy(b.get("undo"));
            if let Some(id) = st.sung.fresh.take_if(|_| new || undo).filter(|_| undo) {
                Self::live_back(st, &id);
            }
            if let Some(k) = k {
                let lines = lines_in(b.get("lines"));
                (st.sung.at, st.sung.lines, st.sung.next) = (Some(k), lines.clone(), lines_in(b.get("next")));
                if !lines.is_empty() {
                    Self::live_slide(st, fx, k, &lines);
                    if new {
                        let how = if js::truthy(b.get("sure")) { "" } else { "  (by time)" };
                        self.log_line("sung", &format!("«{}», slide {} of {}{how}", st.sung.title, k + 1, st.sung.total));
                    }
                }
            }
            if on {
                st.live.words.clear();
            } else {
                if st.sung.on && video {
                    self.log_line("sung", "not the song: what is heard goes to the phones");
                }
                Self::live_held(st, fx);
            }
            st.sung.on = on;
        });
    }

    /// The words on the screen for the phones (`screen_text`), and for a video those of its song's slide being sung
    pub(crate) fn screen_words(st: &State) -> Map<String, Value> {
        let s = &st.sung;
        match s.at {
            Some(k) if s.on && s.up.starts_with("v:") && !s.lines.is_empty() => plan::obj(json!({ "kind": "song",
                "key": format!("song:{}:{k}", js::string(Some(&s.id))), "title": s.title, "slide": k + 1, "total": s.total, "lines": list(&s.lines), "next": list(&s.next) })),
            _ => crate::remote::screen_text(&st.screen),
        }
    }
    /// The slide before the one in `text`, sent with it for its meaning: the song's own, or as the phones have seen it
    /// (`slideBefore(st)`: key -> lines)
    pub(crate) fn slide_before(st: &mut State, text: &Map<String, Value>) -> Vec<String> {
        if kind(text) != "song" {
            return Vec::new();
        }
        let key = text_of(text, "key").to_string();
        let (song, k) = key.rsplit_once(':').map_or((key.as_str(), None), |(a, b)| (a, b.parse::<usize>().ok()));
        let Some(p) = k.and_then(|k| k.checked_sub(1)) else { return Vec::new() };
        if song == format!("song:{}", js::string(Some(&st.sung.id))) {
            if let Some(l) = st.sung.slides.get(p) {
                return l.clone();
            }
        }
        let before = st.slides_seen.get(&format!("{song}:{p}")).cloned().unwrap_or_default();
        st.slides_seen.insert(key, strings(text.get("lines")));
        if st.slides_seen.len() > 200 {
            st.slides_seen.shift_remove_index(0);
        }
        before
    }

    // ------------------------------------------------------------------ their translation

    /// `liveWant(b, lang)`: a phone with "Translate all" on wants the newest sentences in its language (for 30 s), and
    /// the sentences it tapped
    pub(crate) fn live_want(st: &mut State, b: &Map<String, Value>, lang: &str) {
        let now = disk::now_ms();
        if js::truthy(b.get("translate")) {
            st.tr.want.insert(lang.into(), now + 30_000);
            Self::songs_want(st, lang);
            if js::truthy(b.get("ro")) {
                st.tr.ro_until = now + 30_000;
            }
        }
        for id in b.get("ask").and_then(Value::as_array).map(|a| a.iter().take(6).collect::<Vec<_>>()).unwrap_or_default() {
            let id = js::string(Some(id));
            if let Some(l) = st.live.lines.iter_mut().find(|x| text_of(x, "id") == id) {
                if !has(l, "trs", lang) {
                    if !asks(l, lang) {
                        let mut a = l.get("ask").and_then(Value::as_array).cloned().unwrap_or_default();
                        a.push(json!(lang));
                        l.insert("ask".into(), Value::Array(a));
                    }
                    if let Some(Value::Object(e)) = l.get_mut("trErr") {
                        e.shift_remove(lang);
                    }
                }
            }
        }
    }
    /// a phone follows along in this language: a song's slides are put into it ahead (for five minutes: a page that shows
    /// the words on the screen asks only when they change)
    pub(crate) fn songs_want(st: &mut State, lang: &str) {
        st.tr.songs.insert(lang.into(), disk::now_ms() + 300_000);
    }

    /// The slides whose translation is kept already: put in, without asking
    fn live_kept(&self, tr: &Arc<dyn Translator>) {
        let (lines, ahead) = {
            let st = lk(&self.st);
            let now = disk::now_ms();
            let langs: Vec<&String> = st.tr.songs.iter().filter(|x| *x.1 > now).map(|x| x.0).collect();
            let mut lines: Vec<(String, String, Vec<String>)> = Vec::new();
            for l in st.live.lines.iter().rev().filter(|l| kind(l) == "song").take(30) {
                lines.extend(langs.iter().filter(|g| !has(l, "trs", g)).map(|g| (text_of(l, "id").to_string(), g.to_string(), strings(l.get("lines")))));
            }
            let mut ahead: Vec<(String, Vec<String>)> = Vec::new();
            for g in &langs {
                ahead.extend(st.sung.slides.iter().filter(|s| !s.is_empty() && !st.sung.asked.contains(&(g.to_string(), s.join("\n")))).map(|s| (g.to_string(), s.clone())));
            }
            (lines, ahead)
        };
        let lines: Vec<_> = lines.into_iter().filter_map(|(id, g, l)| tr.kept(&l, &g).filter(|r| whole(r, l.len())).map(|r| (id, g, slide_tr(&r)))).collect();
        let ahead: Vec<_> = ahead.into_iter().filter(|(g, l)| tr.kept(l, g).is_some()).map(|(g, l)| (g, l.join("\n"))).collect();
        if lines.is_empty() && ahead.is_empty() {
            return;
        }
        let mut st = lk(&self.st);
        st.sung.asked.extend(ahead);
        for (id, lang, v) in lines {
            st.live.seq += 1;
            let seq = st.live.seq;
            if let Some(l) = st.live.lines.iter_mut().find(|l| text_of(l, "id") == id) {
                put(l, "trs", &lang, v, seq);
            }
        }
    }

    /// What to ask next: a verse, a song's slide or the newest sentences in the languages in use, which take turns; else a
    /// slide of the song that is still to come
    /// (-> and whose turn it is after)
    fn live_next(st: &State, now: u64) -> Option<(Job, usize)> {
        let lines = &st.live.lines;
        let mut langs: Vec<String> = st.tr.want.iter().filter(|(_, u)| **u > now).map(|(k, _)| k.clone()).collect();
        for k in lines.iter().flat_map(|l| strings(l.get("ask"))) {
            if !langs.contains(&k) {
                langs.push(k);
            }
        }
        langs.sort();
        let newest = lines.len().saturating_sub(3);
        // (a song: the slide being sung; those before it wait until those to come have theirs)
        let sung = lines.iter().rposition(|l| kind(l) == "song");
        for i in 0..langs.len() {
            let at = (st.tr.turn + i) % langs.len();
            let lang = &langs[at];
            let wants = st.tr.want.get(lang).is_some_and(|u| *u > now);
            // (into English, what is said in Arabic; into another language, what is said in English too)
            let todo: Vec<&Map<String, Value>> = (0..lines.len()).filter(|&j| {
                let l = &lines[j];
                let verse = kind(l) == "verse";
                kind(l) != "image" && !has(l, "trs", lang) && !has(l, "trErr", lang) && (lang != "en" || text_of(l, "text").chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)))
                    && (asks(l, lang) || (wants && j >= newest && (!verse || lang != "en" || now < st.tr.ro_until) && (kind(l) != "song" || Some(j) == sung)))
            }).map(|j| &lines[j]).collect();
            let id = |l: &Map<String, Value>| text_of(l, "id").to_string();
            let job = |texts, before, to| Some((Job { lang: lang.clone(), texts, before, to }, at + 1));
            if let Some(v) = todo.iter().find(|l| kind(l) == "verse") {
                return job(vec![text_of(v, "text").to_string()], Vec::new(), To::Lines(vec![id(v)]));
            }
            if let Some(s) = todo.iter().rev().find(|l| kind(l) == "song") {
                return job(strings(s.get("lines")), strings(s.get("prev")), To::Slide(id(s)));
            }
            let batch = &todo[todo.len().saturating_sub(4)..];
            if let Some(first) = batch.first() {
                let at = lines.iter().position(|l| std::ptr::eq(l, *first)).unwrap_or(0);
                let before = lines[..at].iter().rev().find(|l| kind(l).is_empty()).map(|l| vec![text_of(l, "text").to_string()]).unwrap_or_default();
                return job(batch.iter().map(|l| text_of(l, "text").to_string()).collect(), before, To::Lines(batch.iter().map(|l| id(l)).collect()));
            }
        }
        // the song's slides from the next one on, then those before it
        let s = &st.sung;
        let from = s.at.map_or(0, |k| k + 1).min(s.slides.len());
        for k in (from..s.slides.len()).chain(0..from).filter(|&k| !s.slides[k].is_empty()) {
            let text = s.slides[k].join("\n");
            if let Some((lang, _)) = st.tr.songs.iter().find(|x| *x.1 > now && !s.asked.contains(&(x.0.clone(), text.clone()))) {
                let before = k.checked_sub(1).map(|p| s.slides[p].clone()).unwrap_or_default();
                return Some((Job { lang: lang.clone(), texts: s.slides[k].clone(), before, to: To::Ahead }, st.tr.turn));
            }
        }
        None
    }

    /// `liveTranslate()`: while a phone has "Translate all" on, the newest sentences as they are said, a few to a
    /// request, each after the sentence before it for its meaning (the user: "give it more context around it so it can
    /// translate correctly"), a request every 4 s (a slide being sung: 2 s), the languages in use taking turns; a verse on the screen by
    /// itself (in English only for how it sounds, when a phone shows that: its English is the Bible's; in another
    /// language for its meaning too); a song's slide by itself, and between those the song's other slides, ahead of the
    /// singing; an older sentence when a phone taps it. The phones get it with their next poll (the sentence comes again,
    /// with a new seq).
    pub(crate) fn live_translate(&self) {
        let tr = self.parts().translator;
        if !tr.available() {
            return;
        }
        self.live_kept(&tr);
        let job = {
            let mut st = lk(&self.st);
            if st.tr.busy || st.tr.timer {
                return;
            }
            let now = disk::now_ms();
            let Some((job, turn)) = Self::live_next(&st, now) else { return };
            // (the slide being sung now need not wait as long)
            let gap = st.tr.gap.unwrap_or(4000).min(if matches!(job.to, To::Slide(_)) { 2000 } else { 4000 });
            let wait = (st.tr.last + gap).max(st.tr.rest_until) as i64 - now as i64;
            if wait > 0 {
                st.tr.timer = true;
                self.after(wait as u64, |s| {
                    lk(&s.st).tr.timer = false;
                    s.live_translate();
                });
                return;
            }
            match &job.to {
                // (a slide is asked for once ahead; not answered, it is asked for again when it is sung)
                To::Ahead | To::Slide(_) => {
                    st.sung.asked.insert((job.lang.clone(), job.texts.join("\n")));
                }
                To::Lines(_) => {}
            }
            st.tr.turn = turn; // (the next language first, the next time)
            st.tr.busy = true;
            st.tr.last = now;
            job
        };
        let me = self.me.clone();
        std::thread::spawn(move || {
            let res = tr.together(&job.texts, &job.lang, &job.before);
            let Some(s) = me.upgrade() else { return };
            {
                let mut st = lk(&s.st);
                match res {
                    Ok(res) => Self::live_answer(&mut st, &job, &res),
                    Err(e) => s.log(&format!("Live translation: {e}")),
                }
                st.tr.busy = false;
            }
            s.live_translate();
        });
    }
    /// (tests) the phones' translation at another pace
    #[doc(hidden)]
    pub fn live_gap(&self, ms: u64) {
        lk(&self.st).tr.gap = Some(ms);
    }
    /// the translator's answer: into the lines it was asked for
    fn live_answer(st: &mut State, job: &Job, res: &[Value]) {
        // (Google asked to be left alone: again when it lets it)
        let rest = res.iter().map(|t| js::number(t.get("retryIn"))).filter(|x| *x > 0.0).fold(0.0, f64::max);
        if rest > 0.0 {
            st.tr.rest_until = st.tr.rest_until.max(disk::now_ms() + rest as u64);
            st.sung.asked.remove(&(job.lang.clone(), job.texts.join("\n")));
        }
        let none = json!({ "error": "not translated" });
        let mut set = |id: &str, field: &str, v: Value| {
            st.live.seq += 1;
            let seq = st.live.seq;
            if let Some(l) = st.live.lines.iter_mut().find(|x| text_of(x, "id") == id) {
                put(l, field, &job.lang, v, seq);
            }
        };
        match &job.to {
            To::Ahead => {}
            To::Slide(_) if rest > 0.0 => {}
            To::Slide(id) if whole(res, job.texts.len()) => set(id, "trs", slide_tr(res)),
            To::Slide(id) => {
                let why = res.iter().find_map(|t| t.get("error").filter(|e| js::truthy(Some(e))).cloned());
                set(id, "trErr", why.unwrap_or(json!("not translated")));
            }
            To::Lines(ids) => {
                for (k, id) in ids.iter().enumerate() {
                    let t = res.get(k).unwrap_or(&none);
                    if js::truthy(t.get("retryIn")) {
                        continue;
                    }
                    match t.get("error").filter(|e| js::truthy(Some(e))) {
                        Some(e) => set(id, "trErr", e.clone()),
                        None => set(id, "trs", json!({ "en": t.get("en"), "roman": t.get("roman") })),
                    }
                }
            }
        }
    }
}
