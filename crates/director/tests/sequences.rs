//! Stage 4: the differential test over whole services. tests/js/dump.js drove the old app's own Director with its
//! Detector, SongLines and SongClock the way the console does (the sermon fixtures replayed four ways, and made-up
//! services: references, quotes in pieces and misheard, "next verse", readings, interpreters, set prayers, hymns
//! announced and sung with their slides up, pictures, the operator's clicks, Hold, Back, settings switched, English),
//! and wrote down every call with what it gave, the effects (cards, shows, sightings) and the state after it. Here the
//! same calls go through the Rust crates joined together (aca-text, aca-quotes, aca-songs with `Slides`, aca-director)
//! and everything is compared: each call's answer, each effect, and the Director's and its detector's state after
//! every step. Only one service: DIRECTOR_ONLY=<its name>; every step printed: DIRECTOR_VERBOSE=1.
mod common;
use aca_director::{Card, Director, DirectorOpts, Effect, FinalOpts, Settings, ShowRef, Shown, Slides};
use aca_quotes::{Detector, DetectorOpts, Lang, Part, ShortRun, str_hash};
use aca_songs::{ClockMove, ClockOpts, Slide, SongClock, SongLines};
use common::{SONGS, WORLD, gz, same};
use serde_json::{Map, Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

// ---------------------------------------------------------------- the snapshots, as the dump writes them
fn lang(l: Option<Lang>) -> Value {
    l.map_or(Value::Null, |l| json!(if l == Lang::En { "en" } else { "ar" }))
}
fn rj(r: &Shown) -> Value {
    json!([r.book, r.chapter, r.verse, r.verse_end, lang(r.lang)])
}
fn last3<'a, I: ExactSizeIterator<Item = (&'a String, &'a f64)>>(it: I) -> String {
    let n = it.len();
    let v: Vec<String> = it.skip(n.saturating_sub(3)).map(|(k, t)| format!("{k},{t}")).collect();
    format!("{n} {}", v.join(" "))
}
fn snap(d: &Director) -> Map<String, Value> {
    let v = json!({
        "cur": d.current.as_ref().map(rj), "st": d.screen_type, "sa": d.song_at, "hold": d.hold, "lva": d.last_verse_at, "lfa": d.last_follow_at,
        "lc": d.last_card.as_ref().map(|c| json!([c.book, c.chapter, c.verse, c.verse_end, c.source.as_str(), c.label_en])),
        "shows": d.shows.iter().map(|s| json!([rj(&s.r), s.t, s.why, s.read])).collect::<Vec<_>>(),
        "mine": d.mine.iter().map(|m| json!([m.key, m.t])).collect::<Vec<_>>(),
        "armed": d.armed.as_ref().map(|a| json!([a.book, a.chapter, a.t])),
        "passage": d.passage.as_ref().map(|p| json!([p.book, p.chapter, p.start, p.end, p.open])),
        "undone": d.undone.as_ref().map(|u| json!([u.book, u.chapter, u.verse, u.t])),
        "eov": d.eov.as_ref().map(|e| json!([rj(&e.prev), rj(&e.to), e.t, e.en, e.left])),
        "track": d.track.as_ref().map(|k| json!([k.key, k.t, k.finals.iter().map(|f| json!([f.text, f.skip, f.en])).collect::<Vec<_>>(), k.open, k.head,
            k.paid, k.seq, k.read.ar, k.read.en, k.ended])),
        "both": d.both,
        "noEov": d.no_eov.as_ref().map(|a| json!([a.book, a.chapter, a.t])),
        "lh": d.lang_hist.iter().map(|x| json!([x.en, x.t])).collect::<Vec<_>>(),
        "rd": d.runs_done.as_ref().map(|r| json!([r.seg, r.n])),
        "seq": d.text_seq,
        "cu": [d.cursor_text, d.cursor_at, d.cursor_toks.as_ref().map(|t| t.join(" ")), d.cursor_en, d.cursor_seg],
        "gone": d.gone.iter().map(|g| json!([rj(&g.r), g.t])).collect::<Vec<_>>(),
        "lq": d.live_q.as_ref().map(|q| json!([q.key, q.seg, q.n])),
        "ld": d.live_done.as_ref().map(|q| json!([q.key, q.seg])),
        "it": i32::from(d.in_text.is_some()),
    });
    let x = &d.detector;
    let part = |p: &Option<Part>| p.as_ref().map(|p| json!([p.words.join(" "), format!("{}:{}:{}", p.q.book, p.q.chapter, p.q.verse), p.added, p.time, p.near]));
    let run = |r: &Option<ShortRun>| r.map(|r| json!([r.n, r.time]));
    let on = x.phrase_on.as_ref().map(|p| {
        let i = x.phrases.items.iter().position(|it| Arc::ptr_eq(it, &p.on.it)).map_or(-1, |i| i as i64);
        json!([i, p.on.done, lang(Some(p.lang)), p.time])
    });
    let xv = json!({
        "xctx": x.context.map(|c| json!([c.book, c.chapter, c.verse, c.time, c.quote])),
        "xguess": x.guess.map(|g| json!([g.book, g.chapter, g.time])),
        "xpre": x.preached.map(|g| json!([g.book, g.chapter, g.time])),
        "xqs": x.quoted_seen, "xqw": x.quote_words.join(" "), "xew": x.en_quote_words.join(" "), "xtail": x.tail.join(" "),
        "xpart": [part(&x.part[0]), part(&x.part[1])], "xrun": [run(&x.short_run[0]), run(&x.short_run[1])], "xon": on,
        "xrec": last3(x.recent.iter()), "xgs": last3(x.guessed.iter()), "xseq": x.seq, "xir": x.interim_refs.as_ref().map(|r| r.join(" ")),
    });
    let mut m = match v {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    if let Value::Object(xm) = xv {
        m.extend(xm);
    }
    m
}
/// a card as the dump has it: its verse text by its hash, the fields false or null left out
fn card_j(c: &Card) -> Value {
    let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        if let Some(t) = c.text.as_deref() {
            o.insert("text".into(), json!(str_hash(t, 2166136261)));
        }
        o.retain(|_, x| !(x.is_null() || *x == Value::Bool(false)));
    }
    v
}
fn effect_j(e: &Effect) -> Value {
    match e {
        Effect::Card(c, info) => json!(["c", card_j(c), [info.partial, info.auto, info.held.as_deref().filter(|h| !h.is_empty())]]),
        Effect::Show(r, why) => json!(["s", rj(r), why]),
        Effect::Sighted(s) => json!(["g", [s.book, s.chapter, s.verse, lang(Some(s.lang))]]),
    }
}
fn mv(r: Option<ClockMove>) -> Value {
    r.map_or(Value::Null, |r| json!([r.to, r.why]))
}
fn by(s: &str) -> &'static str {
    match s {
        "clock" => "clock",
        "sung" => "sung",
        "back" => "back",
        "music" => "music",
        _ => "operator",
    }
}

/// One service replayed: the console's pieces (the clock in seconds, the Director with its detector, SongLines, SongClock)
struct Console {
    clock: Arc<AtomicU64>,
    d: Director,
    lines: SongLines<Slides>,
    sc: SongClock,
}
impl Console {
    fn new(set: &Value, model: &str) -> Console {
        let w = &*WORLD;
        let quotes = aca_director::types::truthy(set.get("catchQuotes").unwrap_or(&Value::Null));
        // (what the old app did: the rules of 23 Dec 2026 are not in its dumps)
        let mut o = DetectorOpts { quotes, old_rules: true, ..DetectorOpts::default() };
        o.tune(Detector::tuning(model));
        let mut det = Detector::new(w.ar.clone(), o);
        det.set_quote_index(w.qi.clone());
        det.set_fuzzy_quote_index(w.fi.clone());
        det.set_english_quote_index(w.qe.clone());
        det.set_english_fuzzy_index(w.fe.clone());
        let clock = Arc::new(AtomicU64::new(1000f64.to_bits()));
        let c = clock.clone();
        let now: aca_director::Clock = Arc::new(move || f64::from_bits(c.load(Ordering::Relaxed)) * 1000.0);
        let d = Director::new(w.ar.clone(), det, DirectorOpts { settings: Settings::new(set.clone()), english: w.en.clone(), now: Some(now) });
        let s = &*SONGS;
        let mut co = ClockOpts::default();
        co.tune(&SongClock::tuning(model));
        Console { clock, d, lines: SongLines::new(s.slides.clone(), &s.titles, None), sc: SongClock::new(Some(co)) }
    }
    /// one call: what it gave
    fn call(&mut self, e: &[Value]) -> Value {
        let t = e[1].as_f64().unwrap_or(0.0);
        self.clock.store(t.to_bits(), Ordering::Relaxed);
        let ms = t * 1000.0;
        let st = |i: usize| e.get(i).and_then(Value::as_str).unwrap_or("");
        let f = |i: usize| e.get(i).and_then(Value::as_f64);
        let b = |i: usize| e.get(i).is_some_and(aca_director::types::truthy);
        let refo = |i: usize| e.get(i).filter(|v| v.is_object()).map(|v| serde_json::from_value::<ShowRef>(v.clone()).expect("a ref"));
        let d = &mut self.d;
        match st(0) {
            "tk" => {
                d.tick();
                Value::Null
            }
            "f" => {
                let r = d.final_(st(2), b(3), f(4), b(5).then_some(FinalOpts { hymn: true }));
                json!([r.found.iter().map(card_j).collect::<Vec<_>>(), r.followed, r.quoted])
            }
            "i" => {
                d.interim(st(2), f(3));
                Value::Null
            }
            "sh" => d.show(refo(2).expect("a ref to show"), Some(st(3))).as_ref().map_or(Value::Null, rj),
            "os" => {
                d.on_screen(st(2), refo(3), b(4));
                Value::Null
            }
            "sg" => {
                d.song_heard();
                Value::Null
            }
            "nc" => {
                let c: Card = serde_json::from_value(e[2].clone()).expect("a card");
                d.note_card(&c);
                Value::Null
            }
            "hd" => {
                d.hold = b(2);
                Value::Null
            }
            "st" => {
                d.settings = Settings::new(e[2].clone());
                Value::Null
            }
            "Ln" => {
                let words: Vec<String> = e[2].as_array().into_iter().flatten().map(|w| w.as_str().unwrap_or("").to_string()).collect();
                j(self.lines.named(&words, b(3)))
            }
            "Lh" => j(self.lines.heard(st(2), ms, b(3))),
            "Lp" => j(self.lines.partial(st(2), ms)),
            "Le" => j(self.lines.evidence(st(2), ms)),
            "Lt" => j(self.lines.title(st(2))),
            "Ls" => j(self.lines.searched(ms)),
            "Lf" => j(self.lines.follow(st(2), ms, e[3].as_i64().unwrap_or(-1))),
            "Cs" => {
                let slides: Vec<Slide> = serde_json::from_value(e[3].clone()).expect("slides");
                self.sc.start(e[2].as_i64().unwrap_or(0), &slides, e[4].as_u64().unwrap_or(0) as usize, t);
                Value::Null
            }
            "Cm" => {
                self.sc.moved(e[2].as_i64().unwrap_or(0), t, by(st(3)));
                Value::Null
            }
            "Cw" => mv(self.sc.words(st(2), t)),
            "Ce" => {
                self.sc.ended(st(2), None);
                Value::Null
            }
            "Cu" => {
                self.sc.music(f(2), t);
                Value::Null
            }
            "Ct" => mv(self.sc.tick(t)),
            "Cx" => {
                self.sc.stop();
                Value::Null
            }
            "dp" => {
                d.detector.set_phrases(&e[2]);
                Value::Null
            }
            k => panic!("event {k}"),
        }
    }
}
/// what a call gave, as JSON
fn j<T: serde::Serialize>(v: T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

#[derive(Default)]
struct Tally {
    services: usize,
    steps: usize,
    checks: usize,
    bad: usize,
    bad_services: Vec<String>,
}
fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 400 { format!("{}…", s.chars().take(400).collect::<String>()) } else { s }
}

fn replay(file: &str, tally: &mut Tally) {
    let only = std::env::var("DIRECTOR_ONLY").ok();
    let verbose = std::env::var("DIRECTOR_VERBOSE").is_ok();
    let all = gz(file);
    for sv in all.as_array().expect("services") {
        let name = sv["name"].as_str().unwrap_or("");
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        tally.services += 1;
        let mut k = Console::new(&sv["set"], sv["model"].as_str().unwrap_or(""));
        let mut js = Map::new();
        let mut first = true;
        let evs = sv["ev"].as_array().expect("ev");
        for (i, (e, want)) in evs.iter().zip(sv["out"].as_array().expect("out")).enumerate() {
            tally.steps += 1;
            let e = e.as_array().expect("event");
            let got = k.call(e);
            let fx: Vec<Value> = k.d.drain().iter().map(effect_j).collect();
            let s = snap(&k.d);
            let (w_res, w_fx) = if want.is_array() { (&want[0], want[1].clone()) } else { (&Value::Null, json!([])) };
            if let Some(delta) = want.get(2).and_then(Value::as_object) {
                for (key, v) in delta {
                    js.insert(key.clone(), v.clone());
                }
            }
            let mut diffs = Vec::new();
            tally.checks += 2;
            if !same(w_res, &got) {
                diffs.push(format!("answer\n    js:   {}\n    rust: {}", short(w_res), short(&got)));
            }
            if !same(&w_fx, &json!(fx)) {
                diffs.push(format!("effects\n    js:   {}\n    rust: {}", short(&w_fx), short(&json!(fx))));
            }
            for (key, v) in &js {
                tally.checks += 1;
                let r = s.get(key).unwrap_or(&Value::Null);
                if !same(v, r) {
                    diffs.push(format!("state {key}\n    js:   {}\n    rust: {}", short(v), short(r)));
                }
            }
            if verbose {
                eprintln!("{name} #{i} {}", short(&Value::Array(e.clone())));
            }
            if !diffs.is_empty() {
                tally.bad += diffs.len();
                if first {
                    first = false;
                    tally.bad_services.push(name.to_string());
                    if tally.bad_services.len() <= 6 {
                        eprintln!("DIFF in {name:?} at step {i}: {}", short(&Value::Array(e.clone())));
                        for p in evs[i.saturating_sub(4)..i].iter() {
                            eprintln!("  (before: {})", short(p));
                        }
                        for d in diffs.iter().take(6) {
                            eprintln!("  {d}");
                        }
                    }
                }
            }
        }
    }
}

fn run(files: &[&str]) -> Tally {
    let mut t = Tally::default();
    for f in files {
        replay(f, &mut t);
    }
    eprintln!(
        "{}: {} services, {} steps, {} checks, {} differ (in {} services: {:?})",
        files.join(" "),
        t.services,
        t.steps,
        t.checks,
        t.bad,
        t.bad_services.len(),
        t.bad_services.iter().take(12).collect::<Vec<_>>()
    );
    t
}

#[test]
fn fixtures_same_as_js() {
    let t = run(&["svc_fx.json.gz"]);
    assert_eq!(t.bad, 0);
}
#[test]
fn services_1_same_as_js() {
    let t = run(&["svc_1.json.gz"]);
    assert_eq!(t.bad, 0);
}
#[test]
fn services_2_same_as_js() {
    let t = run(&["svc_2.json.gz"]);
    assert_eq!(t.bad, 0);
}
#[test]
fn services_3_same_as_js() {
    let t = run(&["svc_3.json.gz"]);
    assert_eq!(t.bad, 0);
}
#[test]
fn services_4_same_as_js() {
    let t = run(&["svc_4.json.gz"]);
    assert_eq!(t.bad, 0);
}
