//! The whole path against the real program (ignored unless run by hand): the console with this brain, the real server's
//! event stream, and the real speech engine reading a test recording through the file route with play: false (nothing
//! through the speakers; a file is never recorded). The sentences arrive, the brain's cards appear in the console, a
//! verse goes up by itself and the program's own 'screen' event shows it.
//!
//! Start the program (its own data folder, port 5253, 127.0.0.1, offline), then:
//!   ACA_WHOLE=http://127.0.0.1:5253 cargo test --profile fast -p aca-brain --target-dir target/rel --test whole -- --ignored --nocapture
//! Stop it: curl.exe -X POST -H "x-aca-app: 1" http://127.0.0.1:5253/api/app/quit
//!
//! Every call into the brain is written down (`ACA_WHOLE_LOG=<file>` keeps it): when (seconds from the recording's
//! start), which indexes were in, what it was given and what it answered (cards, why one stayed a card, what went up).
mod desk;
use aca_brain::AutoBrain;
use aca_client::Client;
use aca_console::model::{Card, Lyrics, VRef, Vid};
use aca_console::{Act, Brain, Console, FrameMsg, Heard, Message};
use aca_quotes::FuzzyQuoteIndex;
use aca_songs::SongIndex;
use aca_text::Bible;
use desk::stand::{TestShell, act, run};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
type Log = Arc<Mutex<Vec<(Instant, String)>>>;

/// which indexes the brain has in, and what decides whether a quote goes up by itself
fn state(b: &AutoBrain) -> String {
    match &b.director {
        None => format!("no-director busy={}", b.busy()),
        Some(d) => {
            let x = &d.detector;
            format!(
                "qi={} fz={} en={}/{} ph={} ly={} busy={} run={} aq={} hold={} scr={}",
                x.quote_index.is_some() as u8,
                x.fuzzy_index.is_some() as u8,
                x.en_quote_index.is_some() as u8,
                d.english.len(),
                x.phrases.items.len(),
                b.lyrics_ready() as u8,
                b.busy(),
                x.opts.short_run_ms,
                d.settings.truthy("autoShowQuotes") as u8,
                d.hold as u8,
                d.screen_type
            )
        }
    }
}
fn card(c: &Card) -> String {
    format!(
        "{} [{}{}{}{}] auto={} held={}",
        c.r.label_en(),
        c.source,
        if c.fuzzy { " fuzzy" } else { "" },
        if c.probable { " probable" } else { "" },
        if c.partial { " partial" } else { "" },
        c.auto.map_or("-".to_string(), |a| a.to_string()),
        c.held.as_deref().unwrap_or("-")
    )
}
fn acts(a: &[Act]) -> String {
    let mut out = Vec::new();
    for x in a {
        out.push(match x {
            Act::Card(c) => format!("CARD {}", card(c)),
            Act::Show(r, why) => format!("SHOW {} ({why})", r.label_en()),
            Act::Slide { song, slide, why } => format!("slide {song}/{slide} ({why})"),
            Act::Play(v, why) => format!("play {} ({})", v.id, why.as_deref().unwrap_or("")),
            Act::VideoCard(v) => format!("video-card {}", v["op"].as_str().unwrap_or("")),
            Act::SongsCard(v) => format!("songs-card {}", v["op"].as_str().unwrap_or("")),
            Act::SongCard(v) => format!("song-card {} {}", v["op"].as_str().unwrap_or(""), v["song"]["id"]),
            Act::Post(k, _) => format!("post {k}"),
            Act::Warm(r, en) => format!("warm {}{}", r.label_en(), if *en { " en" } else { "" }),
        });
    }
    out.join("; ")
}

/// The brain as the console holds it, writing down every call that matters
struct Logged {
    b: Arc<Mutex<AutoBrain>>,
    log: Log,
    last: String,
}
impl Logged {
    fn note(&self, s: String) {
        lk(&self.log).push((Instant::now(), s));
    }
    fn changed(&mut self) {
        let s = state(&lk(&self.b));
        let key = s.split(" busy=").next().unwrap_or("").to_string() + s.split(" run=").nth(1).unwrap_or("");
        if key != self.last {
            self.last = key;
            self.note(format!("indexes: {s}"));
        }
    }
}
impl Brain for Logged {
    fn bible(&mut self, ar: Arc<Bible>, fuzzy: Option<Arc<FuzzyQuoteIndex>>) {
        self.note(format!("bible {}", if fuzzy.is_some() { "+index" } else { "alone" }));
        lk(&self.b).bible(ar, fuzzy);
        self.changed();
    }
    fn english(&mut self, bibles: Vec<Arc<Bible>>) {
        self.note(format!("english {}", bibles.len()));
        lk(&self.b).english(bibles)
    }
    fn phrases(&mut self, list: &Value) {
        self.note(format!("phrases {}", list.as_array().map_or(-1, |a| a.len() as i64)));
        lk(&self.b).phrases(list);
        self.changed();
    }
    fn ready(&self) -> (bool, bool) {
        lk(&self.b).ready()
    }
    fn settings(&mut self, s: &Value) {
        lk(&self.b).settings(s);
        self.changed();
    }
    fn speech_model(&mut self, m: &str) {
        self.note(format!("speech_model «{m}»"));
        lk(&self.b).speech_model(m);
        self.changed();
    }
    fn hold(&mut self, on: bool) {
        self.note(format!("hold {on}"));
        lk(&self.b).hold(on)
    }
    fn show(&mut self, r: &VRef, why: &str) -> Option<VRef> {
        let x = lk(&self.b).show(r, why);
        self.note(format!("show {} {why} -> {}", r.label_en(), x.as_ref().map_or("-".into(), |v| v.label_en())));
        x
    }
    fn note_card(&mut self, c: &Card) {
        lk(&self.b).note_card(c)
    }
    fn screen(&mut self, s: &Value, now: f64) -> Vec<Act> {
        let a = lk(&self.b).screen(s, now);
        let r = s.get("ref").and_then(VRef::from_json).map(|r| r.label_en()).unwrap_or_default();
        self.note(format!("screen {} {r} (by {}) -> {}", s["type"].as_str().unwrap_or(""), s["by"].as_str().unwrap_or(""), acts(&a)));
        self.changed();
        a
    }
    fn final_text(&mut self, text: &str, late: bool, seg: Option<f64>, now: f64) -> Heard {
        let st = state(&lk(&self.b));
        let h = lk(&self.b).final_text(text, late, seg, now);
        self.note(format!("FINAL seg={seg:?} late={late} [{st}] «{text}»"));
        let found: Vec<String> = h.found.iter().map(card).collect();
        self.note(format!("   found: {} | acts: {}", found.join(" / "), acts(&h.acts)));
        self.changed();
        h
    }
    fn interim(&mut self, text: &str, seg: Option<f64>, now: f64) -> Vec<Act> {
        let a = lk(&self.b).interim(text, seg, now);
        self.note(format!("interim seg={seg:?} «{text}»{}", if a.is_empty() { String::new() } else { format!(" -> {}", acts(&a)) }));
        a
    }
    fn ticks(&self) -> bool {
        lk(&self.b).ticks()
    }
    fn tick(&mut self, now: f64) -> Vec<Act> {
        let a = lk(&self.b).tick(now);
        if !a.is_empty() {
            self.note(format!("tick -> {}", acts(&a)));
        }
        self.changed();
        a
    }
    fn music(&mut self, level: &Value, now: f64) {
        lk(&self.b).music(level, now)
    }
    fn reset(&mut self) {
        self.note("reset".into());
        lk(&self.b).reset()
    }
    fn playlists(&mut self, v: &[Vid]) {
        self.note(format!("playlists {}", v.len()));
        lk(&self.b).playlists(v)
    }
    fn video_db(&mut self, i: Arc<SongIndex>) {
        self.note(format!("video_db {}", i.videos.len()));
        lk(&self.b).video_db(i)
    }
    fn lyrics(&mut self, songs: Arc<Lyrics>, slides: Arc<FuzzyQuoteIndex>, passes: &Value) {
        self.note(format!("lyrics {}", songs.songs.len()));
        lk(&self.b).lyrics(songs, slides, passes)
    }
    fn church_passes(&mut self, p: &Value) {
        lk(&self.b).church_passes(p)
    }
    fn voice_video(&mut self, text: &str) -> Option<Vid> {
        lk(&self.b).voice_video(text)
    }
    fn voice_verse(&mut self, text: &str) -> Option<VRef> {
        lk(&self.b).voice_verse(text)
    }
    fn voice_song(&mut self, text: &str) -> Option<(i64, usize)> {
        lk(&self.b).voice_song(text)
    }
    fn card_gone(&mut self, key: &str, top: Option<&str>) {
        self.note(format!("card_gone {key}"));
        lk(&self.b).card_gone(key, top)
    }
    fn cards_cleared(&mut self) {
        self.note("cards_cleared".into());
        lk(&self.b).cards_cleared()
    }
    fn voice_hymn(&mut self, text: &str, found: &[Vid]) -> Vec<Act> {
        lk(&self.b).voice_hymn(text, found)
    }
    fn lyrics_gone(&mut self) {
        self.note("lyrics_gone".into());
        lk(&self.b).lyrics_gone()
    }
}

#[test]
#[ignore]
fn the_whole_path_with_the_real_program() {
    let base = std::env::var("ACA_WHOLE").unwrap_or_else(|_| "http://127.0.0.1:5253".into());
    let client = Client::new(&base);
    if client.get("/api/settings").is_err() {
        panic!("the program is not answering at {base}");
    }
    let rec = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../speech/tests/data/church_cut.wav");
    let rec = std::path::absolute(&rec).unwrap_or(rec);
    // (a screen left up by an earlier run taken off first: the log then shows only this run's)
    let _ = client.post("/api/clear", &json!({}));
    let b = Arc::new(Mutex::new(AutoBrain::new(Some(Arc::new(Client::new(&base))))));
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let events = client.events();
    let mut c = Console::new(Client::new(&base), Arc::new(TestShell::default()), Box::new(Logged { b: b.clone(), log: log.clone(), last: String::new() }));
    let t0 = Instant::now();
    let note = |s: String| lk(&log).push((Instant::now(), s));
    note("console start".into());
    let start = c.start();
    run(&mut c, start);
    note("start tasks done".into());
    lk(&b).settle();
    note(format!("settled: {}", state(&lk(&b))));
    // the server's hello (settings, screen, hold, speech …) and whatever came meanwhile
    let pump = |c: &mut Console| {
        while let Ok(e) = events.try_recv() {
            match e.name.as_str() {
                "transcript" if e.data["final"] == true => note(format!("event: heard «{}»", e.data["text"].as_str().unwrap_or(""))),
                "screen" => note(format!(
                    "event: SCREEN {} {} (by {})",
                    e.data["type"].as_str().unwrap_or(""),
                    e.data["labelEn"].as_str().or(e.data["song"]["title"].as_str()).unwrap_or(""),
                    e.data["by"].as_str().unwrap_or("")
                )),
                "file" => note(format!("event: file {}", e.data["state"].as_str().unwrap_or(""))),
                "speech" => note(format!("event: speech {} {}", e.data["state"].as_str().unwrap_or(""), e.data["model"].as_str().unwrap_or(""))),
                _ => {}
            }
            act(c, Message::Event(e));
        }
    };
    // Everything in before the first word, and nothing left up: the Bible's indexes (exact, tolerant, English), the set
    // prayers, the song lines, the speech model ready and its name known, the screen clear. (A fixed wait is not enough:
    // in a fresh data folder the program is still importing the song database when the console starts, and its lyrics
    // came 0.2-0.6 s before a recording started 2 s later; a second run against the same program found the first run's
    // last verse still on the screen, which the rules and the speech model's "verses on the screen" both act on.)
    let all_in = |b: &AutoBrain| {
        b.director.as_ref().is_some_and(|d| {
            let x = &d.detector;
            x.quote_index.is_some() && x.fuzzy_index.is_some() && x.en_quote_index.is_some() && !x.phrases.items.is_empty() && d.screen_type == "clear"
        }) && b.lyrics_ready()
            && b.busy() == 0
    };
    let speech_ready = || lk(&log).iter().any(|(_, l)| l.starts_with("event: speech ready ") && l.len() > "event: speech ready ".len());
    let wait0 = Instant::now();
    loop {
        pump(&mut c);
        act(&mut c, Message::BrainTick(Instant::now()));
        if all_in(&lk(&b)) && speech_ready() {
            break;
        }
        assert!(wait0.elapsed() < Duration::from_secs(90), "not ready after 90 s: {} (speech ready: {})", state(&lk(&b)), speech_ready());
        std::thread::sleep(Duration::from_millis(100));
    }
    note(format!("all in: {}", state(&lk(&b))));
    eprintln!("ready after {:.1} s: {}", t0.elapsed().as_secs_f64(), c.probe()["status"]);
    // Clear quotes on (the Automatic menu): a quote goes up by itself too (references do by default)
    act(&mut c, Message::Frame(FrameMsg::Auto("autoShowQuotes", true)));
    let r = client.post("/api/speech/input", &json!({ "kind": "file", "path": rec.to_string_lossy(), "play": false }));
    let began = Instant::now();
    note(format!("RECORDING STARTS ({})", if r.is_ok() { "listening" } else { "refused" }));
    let (mut ended, mut ticks) = (None::<Instant>, 0u64);
    while began.elapsed().as_secs_f64() < 150.0 {
        pump(&mut c);
        act(&mut c, Message::BrainTick(Instant::now()));
        ticks += 1;
        if ticks % 4 == 0 {
            act(&mut c, Message::Tick(Instant::now()));
        }
        if ended.is_none() && lk(&log).iter().any(|(_, l)| l == "event: file ended") {
            ended = Some(Instant::now());
        }
        if ended.is_some_and(|e| e.elapsed().as_secs_f64() > 4.0) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    pump(&mut c);
    let p = c.probe();
    let lines: Vec<String> = lk(&log)
        .iter()
        .map(|(t, l)| {
            let s = if *t >= began { t.duration_since(began).as_secs_f64() } else { -began.duration_since(*t).as_secs_f64() };
            format!("{s:7.2} {l}")
        })
        .collect();
    if let Ok(f) = std::env::var("ACA_WHOLE_LOG") {
        let _ = std::fs::write(&f, lines.join("\n") + "\n");
    }
    eprintln!("---- what happened (seconds from the recording's start)");
    for l in lines.iter().filter(|l| !l.contains(" interim ") || l.contains(" -> ")) {
        eprintln!("{l}");
    }
    eprintln!("---- the console's cards:");
    for x in p["cards"].as_array().into_iter().flatten() {
        eprintln!("  verse {} ({}, went up: {}, held: {})", x["labelEn"], x["source"], x["auto"], x["held"]);
    }
    for x in p["others"].as_array().into_iter().flatten() {
        eprintln!("  {} {} {}", x["kind"], x["key"], x["data"]["song"]["title"].as_str().or(x["data"]["video"]["title"].as_str()).unwrap_or(""));
    }
    eprintln!("status: {}", p["status"]);
    let heard = lines.iter().filter(|l| l.contains("event: heard")).count();
    let up: Vec<(String, String)> = lines
        .iter()
        .filter(|l| l.contains("event: SCREEN show") && l.contains("(by auto"))
        .filter_map(|l| {
            let at = l.split_whitespace().next()?.to_string();
            let label = l.split("SCREEN show ").nth(1)?.split(" (by").next()?.to_string();
            Some((label, at))
        })
        .collect();
    eprintln!("went up by itself: {}", up.iter().map(|(l, at)| format!("{l} at {at} s")).collect::<Vec<_>>().join(", "));
    assert!(heard >= 5, "sentences from the recording: {heard}");
    assert!(p["cards"].as_array().is_some_and(|a| !a.is_empty()) || p["others"].as_array().is_some_and(|a| !a.is_empty()), "no card from the brain");
    // (the two that went up in every run; Exodus 15:11 depends on the words the model heard at the end of the verse: a
    // card held for "not enough of its words", or nothing)
    for v in ["Isaiah 9:6", "Isaiah 53:5"] {
        assert!(up.iter().any(|(l, _)| l == v), "{v} did not go up by itself");
    }
}
