//! For the tests of a song sung over a video (sung.rs, sung_bench.rs): what the brain tells the server of it, and the app's
//! own server with a speech engine that only passes on what it is given and a stand-in translator.
#![allow(dead_code)]
use crate::common::{Page, SONGS};
use aca_client::Client;
use aca_console::{Act, Brain};
use aca_server::{Parts, Server, Translator};
use aca_speech_api::{SpeechEngine, SpeechEvent};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// a page with the songs, hearing with this model
pub fn page(model: &str) -> Page {
    let mut k = Page::new(json!({}));
    k.b.lyrics(SONGS.lyrics.clone(), SONGS.slides.clone(), &SONGS.passes);
    k.b.speech_model(model);
    k.b.settle();
    k
}
/// what the brain told the server about the song since the last look (`seen`)
pub fn told(k: &Page, seen: &mut usize) -> Vec<Value> {
    let new = k.acts[*seen..].iter().filter_map(|a| if let Act::Post(p, b) = a { (p == "/api/sung").then(|| b.clone()) } else { None }).collect();
    *seen = k.acts.len();
    new
}

fn words_of_song(id: i64) -> HashSet<String> {
    let s = SONGS.lyrics.get(id).cloned().unwrap_or_default();
    s.verses.iter().flat_map(|v| v.1.iter()).flatten().flat_map(|l| aca_text::qtokens(&aca_console::model::no_rep(l))).collect()
}
/// the same song written twice in the list
pub fn alike(a: i64, b: i64) -> bool {
    let (x, y) = (words_of_song(a), words_of_song(b));
    a == b || x.intersection(&y).count() as f64 >= 0.75 * x.len().min(y.len()).max(1) as f64
}
/// the real titles of videos, each with the song really sung in it: (video, title, song)
pub fn real_titles() -> Vec<(String, String, i64)> {
    let j: Value = serde_json::from_str(include_str!("../data/video-songs.json")).unwrap();
    j.as_array().unwrap().iter().map(|r| (r[0].as_str().unwrap().into(), r[1].as_str().unwrap().into(), r[2].as_i64().unwrap())).collect()
}
/// a slide's lines as one, to compare
pub fn key_of(lines: &[String]) -> String {
    lines.iter().map(|l| aca_text::normalize(&aca_console::model::no_rep(l))).collect::<Vec<_>>().join("/")
}

/// A real video: its title, its song, what a speech model heard of it, and when each slide was sung
pub struct Run {
    pub vid: String,
    pub title: String,
    pub song: i64,
    pub dur: f64,
    /// (from, to, the slide's lines as `key_of` has them, the slide); the same words twice in a row: once
    pub visits: Vec<(f64, f64, String, usize)>,
    /// (s, "words", "final" or "music", the text, the music meter's level)
    pub ev: Vec<(f64, String, String, f64)>,
}
impl Run {
    /// two of the 60 videos of the bench as our own model heard them (data/sung.json: [s, the words, "+" and what came after
    /// those before], [s, ".", the finished sentence], [s, the music meter's level])
    pub fn fixture() -> Vec<Run> {
        let j: Value = serde_json::from_str(include_str!("../data/sung.json")).unwrap();
        j.as_array().unwrap().iter().map(|r| {
            let slides = aca_console::model::song_slides(SONGS.lyrics.get(r["song"].as_i64().unwrap()).unwrap());
            let mut words = String::new();
            let ev = r["ev"].as_array().unwrap().iter().map(|e| {
                let t = e[0].as_f64().unwrap();
                match (e[1].as_str(), e[2].as_str()) {
                    (_, Some(text)) => {
                        words.clear();
                        (t, "final".into(), text.into(), 0.0)
                    }
                    (Some(w), _) => {
                        words = w.strip_prefix('+').map_or(w.into(), |x| format!("{words}{x}"));
                        (t, "words".into(), words.clone(), 0.0)
                    }
                    _ => (t, "music".into(), String::new(), e[1].as_f64().unwrap()),
                }
            }).collect();
            let visits = r["visits"].as_array().unwrap().iter().map(|v| {
                let k = v[2].as_u64().unwrap() as usize;
                (v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), key_of(&slides[k].lines), k)
            }).collect();
            Run { vid: r["vid"].as_str().unwrap().into(), title: r["title"].as_str().unwrap().into(), song: r["song"].as_i64().unwrap(), dur: r["dur"].as_f64().unwrap(), visits, ev }
        }).collect()
    }
}
/// How the phones fared
#[derive(Default)]
pub struct Score {
    /// the song at the end, and when it was known (s after the first slide began)
    pub song: Option<i64>,
    pub known: Option<f64>,
    /// for each slide sung: how long after it began the phones got it (None: missed)
    pub after: Vec<Option<f64>>,
    /// the slides given, those not sung then, and those taken back
    pub got: Vec<(f64, usize)>,
    pub wrong: usize,
    pub undone: usize,
    /// the sentences, and those the phones got as they were heard
    pub sentences: usize,
    pub raw: Vec<(f64, String)>,
}
/// plays a real video to the brain
pub fn follow(r: &Run, model: &str) -> Score {
    let mut k = page(model);
    let base = k.t;
    k.set_screen(json!({ "type": "video", "video": { "id": r.vid, "title": r.title } }));
    let (mut all, mut seen, mut seg, mut last, mut s): (Vec<(f64, Value)>, _, _, _, _) = (Vec::new(), 0, 1.0, String::new(), Score::default());
    for (t, kind, text, music) in r.ev.iter().chain(std::iter::once(&(r.dur, "end".to_string(), String::new(), 0.0))) {
        while k.t + 0.25 <= base + t {
            k.go(k.t + 0.25);
            let t = k.t - base;
            all.extend(told(&k, &mut seen).into_iter().map(|b| (t, b)));
        }
        k.go(base + t);
        match kind.as_str() {
            "music" => k.music(*music),
            // (words of the sentence just finished, come late)
            "words" if !last.starts_with(text.as_str()) => k.interim_now(text, Some(seg)),
            "final" => {
                k.final_now(text, Some(seg));
                last = text.clone();
            }
            _ => {}
        }
        let new = told(&k, &mut seen);
        let its = new.iter().any(|b| b["seg"] == json!(seg));
        all.extend(new.into_iter().map(|b| (*t, b)));
        if kind == "final" {
            s.sentences += 1;
            if !its && all.last().is_none_or(|x| x.1["on"] != json!(true)) {
                s.raw.push((*t, text.clone()));
            }
            seg += 1.0;
        }
    }
    // (as the server does it: a slide with the words of the one before has no line of its own)
    let (mut got, mut at, mut fresh): (Vec<(f64, String, usize)>, _, _) = (Vec::new(), None, false);
    for (t, b) in &all {
        s.song = b["song"].as_i64().or(s.song);
        if b["undo"] == json!(true) && std::mem::take(&mut fresh) {
            got.pop();
            s.undone += 1;
        }
        let Some(sl) = b["slide"].as_u64() else { continue };
        if at.replace(sl) != Some(sl) {
            fresh = false;
        }
        let key = key_of(&b["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect::<Vec<_>>());
        if got.last().is_none_or(|g| g.1 != key) {
            got.push((*t, key, sl as usize));
            fresh = true;
        }
    }
    let v = &r.visits;
    s.known = all.first().map(|x| x.0 - v[0].0);
    s.after = (0..v.len()).map(|i| {
        let (t, next, prev) = (v[i].0, v.get(i + 1).map_or(r.dur, |x| x.0), if i > 0 { v[i - 1].0 } else { 0.0 });
        let it = |(j, g): &(usize, &(f64, String, usize))| g.1 == v[i].2 && g.0 < next && g.0 > prev.max(t - 15.0) && got.get(j + 1).is_none_or(|h| h.0 > t);
        got.iter().enumerate().find(it).map(|x| x.1.0 - t)
    }).collect();
    s.wrong = got.iter().enumerate().filter(|(j, g)| {
        let end = got.get(j + 1).map_or(r.dur, |h| h.0);
        !v.iter().enumerate().any(|(i, q)| q.2 == g.1 && q.0 - 4.0 < end && v.get(i + 1).map_or(q.1 + 5.0, |h| h.0) > g.0)
    }).count();
    s.got = got.into_iter().map(|g| (g.0, g.2)).collect();
    s
}

/// a speech engine that only passes on what it is given
#[derive(Default)]
pub struct Said {
    subs: Mutex<Vec<Sender<SpeechEvent>>>,
}
impl SpeechEngine for Said {
    fn status(&self) -> Value {
        json!({ "state": "listening", "listening": true, "running": true })
    }
    fn devices(&self) -> Value {
        json!({ "mics": [], "speakers": [] })
    }
    fn log(&self) -> Vec<String> {
        vec![]
    }
    fn add_log(&self, _: &str) {}
    fn listening(&self) -> bool {
        true
    }
    fn set_listening(&self, _: bool) {}
    fn set_config(&self, _: Value) {}
    fn config(&self) -> Value {
        json!({ "provider": "local" })
    }
    fn set_input(&self, _: Value) {}
    fn input(&self) -> Value {
        json!({})
    }
    fn file_control(&self, _: &str, _: Option<f64>) {}
    fn set_phrases(&self, _: Vec<String>, _: Vec<String>) {}
    fn transcribe_once(&self, _: &Path) -> Result<String, String> {
        Ok(String::new())
    }
    fn refresh_devices(&self) {}
    fn set_cloud_key(&self, _: &str) {}
    fn start(&self) {}
    fn stop(&self) {}
    fn restart(&self) {}
    fn subscribe(&self) -> Receiver<SpeechEvent> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.subs.lock().unwrap().push(tx);
        rx
    }
}

/// a translator that writes «en:<words>», keeps it, and says what it was asked
#[derive(Default)]
pub struct Double {
    pub asked: Mutex<Vec<Vec<String>>>,
    kept: Mutex<HashMap<(String, String), Vec<Value>>>,
    /// answers after this long (ms)
    pub slow: std::sync::atomic::AtomicU64,
}
impl Translator for Double {
    fn available(&self) -> bool {
        true
    }
    fn together(&self, texts: &[String], lang: &str, _: &[String]) -> Result<Vec<Value>, String> {
        if let Some(k) = self.kept(texts, lang) {
            return Ok(k);
        }
        self.asked.lock().unwrap().push(texts.to_vec());
        std::thread::sleep(Duration::from_millis(self.slow.load(std::sync::atomic::Ordering::SeqCst)));
        let r: Vec<Value> = texts.iter().map(|t| json!({ "text": t, "en": format!("{lang}:{t}"), "roman": "" })).collect();
        self.kept.lock().unwrap().insert((lang.into(), texts.join("\n")), r.clone());
        Ok(r)
    }
    fn kept(&self, texts: &[String], lang: &str) -> Option<Vec<Value>> {
        self.kept.lock().unwrap().get(&(lang.to_string(), texts.join("\n"))).cloned()
    }
}

/// the app's server, its screen, and a phone that follows along
pub struct Phones {
    pub s: Arc<Server>,
    pub sp: Arc<Said>,
    pub tr: Arc<Double>,
    c: Client,
    data: PathBuf,
}
impl Phones {
    pub fn new(name: &str) -> Phones {
        let data = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let (sp, tr) = (Arc::new(Said::default()), Arc::new(Double::default()));
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let s = Server::new(&root, &data, sp.clone(), vec![]);
        let at = s.start(aca_server::StartOptions { host: "127.0.0.1".parse().unwrap(), port: 0, port_tries: 0, https_port: None, tunnel: false, speech: true }).unwrap();
        s.set_parts(Parts { translator: tr.clone(), ..Parts::default() });
        s.live_gap(1);
        Phones { s, sp, tr, c: Client::new(&format!("http://127.0.0.1:{}", at.port)), data }
    }
    pub fn post(&self, p: &str, b: &Value) -> Value {
        self.c.post(p, b).unwrap_or_else(|e| panic!("{p}: {e}"))
    }
    /// a sentence of the speech engine's
    pub fn heard(&self, text: &str, seg: f64) {
        self.sp.subs.lock().unwrap().iter().for_each(|c| {
            let _ = c.send(SpeechEvent::Transcript(json!({ "text": text, "final": true, "lang": "ar", "seg": seg })));
        });
        std::thread::sleep(Duration::from_millis(12));
    }
    /// the Live view of a phone that follows along in this language
    pub fn live(&self, lang: &str) -> Value {
        self.post("/api/viewer", &json!({ "action": "live", "since": 0, "translate": true, "lang": lang }))["live"].clone()
    }
    pub fn stop(self) {
        self.s.stop();
        let _ = std::fs::remove_dir_all(&self.data);
    }
}
