//! The differential test of the Detector over whole sequences of sentences (tests/data/js_detector_*.json, made by
//! tests/js/dump.js): the old app's fixtures replayed as the Director drives the detector (previews, live quotes taken
//! and given back, finished sentences) and made-up services (references said aloud, verses read in pieces and
//! misheard, talk between, set prayers, the operator putting verses up, long pauses). Every result and the detector's
//! state after every step are compared with the JS's.

mod common;
use aca_quotes::*;
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

struct World {
    ar: Arc<aca_text::Bible>,
    qa: Arc<QuoteIndex>,
    fa: Arc<FuzzyQuoteIndex>,
    qe: Arc<QuoteIndex>,
    fe: Arc<FuzzyQuoteIndex>,
    lists: Vec<Value>,
}
static W: LazyLock<World> = LazyLock::new(|| {
    let ar = arc_bible("ar_vandyke.json");
    let (kjv, web) = (bible("en_kjv.json"), bible("en_web.json"));
    let mut qa = QuoteIndex::new(Tokenizer::Arabic);
    qa.build(&[&ar]);
    let mut fa = FuzzyQuoteIndex::new(Tokenizer::Arabic);
    fa.build(&ar);
    let mut qe = QuoteIndex::new(Tokenizer::English);
    qe.build(&[&kjv, &web]);
    let mut fe = FuzzyQuoteIndex::new(Tokenizer::English);
    fe.build_from(verses(&kjv).into_iter().chain(verses(&web)));
    let lists = dump("js_phrases.json")["lists"].as_array().cloned().unwrap_or_default();
    World { ar, qa: Arc::new(qa), fa: Arc::new(fa), qe: Arc::new(qe), fe: Arc::new(fe), lists }
});

fn apply(o: &mut DetectorOpts, v: &Value) {
    if let Some(x) = v["again"].as_bool() {
        o.again = x;
    }
    if let Some(x) = v["quotes"].as_bool() {
        o.quotes = x;
    }
    if let Some(x) = v["shortRunMs"].as_f64() {
        o.short_run_ms = x;
    }
}
/// a time as JS writes it in a string (they are whole numbers here)
fn num(t: f64) -> String {
    if t.fract() == 0.0 && t.abs() < 1e21 { format!("{}", t as i64) } else { format!("{t}") }
}
fn last3(m: &indexmap::IndexMap<String, f64>) -> String {
    let v: Vec<String> = m.iter().skip(m.len().saturating_sub(3)).map(|(k, t)| format!("{k},{}", num(*t))).collect();
    format!("{} {}", m.len(), v.join(" "))
}
fn lang(l: Lang) -> &'static str {
    if l == Lang::En { "en" } else { "ar" }
}
fn snap(d: &Detector) -> Value {
    let part = |p: &Option<Part>| {
        p.as_ref().map(|p| json!([p.words.join(" "), format!("{}:{}:{}", p.q.book, p.q.chapter, p.q.verse), p.added, p.time, p.near]))
    };
    let run = |r: &Option<ShortRun>| r.map(|r| json!([r.n, r.time]));
    let on = d.phrase_on.as_ref().map(|p| {
        let i = d.phrases.items.iter().position(|x| Arc::ptr_eq(x, &p.on.it)).map_or(-1, |i| i as i64);
        json!([i, p.on.done, lang(p.lang), p.time])
    });
    json!({
        "ctx": d.context.map(|c| json!([c.book, c.chapter, c.verse, c.time, c.quote])),
        "guess": d.guess.map(|g| json!([g.book, g.chapter, g.time])),
        "pre": d.preached.map(|g| json!([g.book, g.chapter, g.time])),
        "qs": d.quoted_seen, "qw": d.quote_words.join(" "), "ew": d.en_quote_words.join(" "), "tail": d.tail.join(" "),
        "part": [part(&d.part[0]), part(&d.part[1])], "run": [run(&d.short_run[0]), run(&d.short_run[1])], "on": on,
        "rec": last3(&d.recent), "gs": last3(&d.guessed), "seq": d.seq, "ir": d.interim_refs.as_ref().map(|r| r.join(" ")),
    })
}
/// a card as the dump has it: its verse text by its hash
fn slim(c: &Card) -> Value {
    let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
    if let Some(t) = c.text.as_deref() {
        v["text"] = json!(str_hash(t, 2166136261));
    }
    v
}

fn replay(file: &str) -> (usize, usize, usize) {
    let w = &*W;
    let scenarios = dump(file);
    let mut diff = Diff::default();
    let mut steps = 0;
    for sc in scenarios.as_array().expect("scenarios") {
        // (what the old app did: the words passed over and the chapter at hand, 23 Dec 2026, are not in its dumps)
        let mut o = DetectorOpts { old_rules: true, ..DetectorOpts::default() };
        apply(&mut o, &sc["opts"]);
        let mut d = Detector::new(w.ar.clone(), o);
        d.set_clock(|| 1.8e12);
        if sc["idx"].as_bool() == Some(true) {
            d.set_quote_index(w.qa.clone());
            d.set_fuzzy_quote_index(w.fa.clone());
            d.set_english_quote_index(w.qe.clone());
            d.set_english_fuzzy_index(w.fe.clone());
        }
        let name = sc["name"].as_str().unwrap_or("");
        let (mut found, mut taken): (Option<Found>, Option<Card>) = (None, None);
        for (k, (e, want)) in sc["ev"].as_array().expect("ev").iter().zip(sc["out"].as_array().expect("out")).enumerate() {
            steps += 1;
            let kind = e[0].as_str().unwrap_or("");
            let (text, t) = (e[1].as_str().unwrap_or(""), e[2].as_f64().unwrap_or(0.0));
            let r: Value = match kind {
                "f" => json!(d.process_final(text, t).iter().map(slim).collect::<Vec<_>>()),
                "i" => json!(d.process_interim(text, t).iter().map(slim).collect::<Vec<_>>()),
                "l" => {
                    found = d.quote_live(text, t);
                    json!(found)
                }
                "k" => {
                    taken = found.as_ref().and_then(|f| d.take(f, e[1].as_f64().unwrap_or(0.0)));
                    taken.as_ref().map_or(Value::Null, slim)
                }
                "u" => {
                    if let Some(c) = &taken {
                        d.untake(c);
                    }
                    Value::Null
                }
                "c" => {
                    let book = e[1].as_u64().unwrap_or(0) as u8;
                    d.set_context(book, e[2].as_i64().unwrap_or(0), e[3].as_f64().unwrap_or(0.0), e[4].as_i64(), e[5].as_bool().unwrap_or(false));
                    Value::Null
                }
                "r" => {
                    d.reset();
                    Value::Null
                }
                "p" => {
                    d.set_phrases(&w.lists[e[1].as_u64().unwrap_or(0) as usize]);
                    Value::Null
                }
                "o" => {
                    apply(&mut d.opts, &e[1]);
                    Value::Null
                }
                _ => panic!("event {e}"),
            };
            let at = format!("{name} #{k} {kind} {text}");
            diff.check("result", &at, &want["r"], &r);
            if kind == "i" || kind == "l" {
                diff.check("interimRefs", &at, &want["ir"], &json!(d.interim_refs.as_ref().map(|r| r.join(" "))));
            } else {
                diff.check("state", &at, &want["s"], &snap(&d));
            }
        }
    }
    (steps, diff.checks, diff.bad)
}

#[test]
fn detector_same_as_js() {
    let (mut steps, mut checks, mut bad) = (0, 0, 0);
    for f in ["js_detector_fx1.json", "js_detector_fx2.json", "js_detector_syn1.json", "js_detector_syn2.json"] {
        let (s, c, b) = replay(f);
        eprintln!("{f}: {s} steps, {c} checks, {b} differ");
        steps += s;
        checks += c;
        bad += b;
    }
    eprintln!("detector: {steps} steps, {checks} checks, {bad} differ");
    assert!(steps > 30000);
    assert_eq!(bad, 0);
}
