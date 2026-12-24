//! A song sung over a video, measured on real ones (ignored: their material is not in the project). NOTES.md, 23 Dec 2026,
//! says what they gave and how to run them.
//! - bench: BENCH=<My AI Model>/eval/follow: 60 songs from YouTube as a speech service heard them (RUN: a folder of runs/),
//!   each with its video's title, against when each slide was sung.
//! - church: CHURCH=<a folder with a service's log.txt and history.jsonl>: what the phones got during its videos and what
//!   they get now, through the brain and the app's own server, a stand-in translator beside it. OUT=<file> has it all.
//! - early: how soon a slide's translation is there, one of those videos in real time at the translator's real pace.
mod common;
mod phones;
use phones::{Phones, Run, alike, follow, page, real_titles, told};
use common::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

fn read(p: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap_or_else(|e| panic!("{p}: {e}"))
}
fn name(id: i64) -> String {
    SONGS.lyrics.get(id).map(|s| s.title.clone()).unwrap_or_default()
}
fn quantiles(v: &mut [f64]) -> String {
    v.sort_by(|a, b| a.total_cmp(b));
    let q = |p: f64| if v.is_empty() { f64::NAN } else { v[((v.len() - 1) as f64 * p) as usize] };
    format!("p10 {:.1} median {:.1} p75 {:.1} p90 {:.1}", q(0.1), q(0.5), q(0.75), q(0.9))
}

#[test]
#[ignore]
fn bench() {
    let root = std::env::var("BENCH").expect("BENCH=<My AI Model>/eval/follow");
    let run = std::env::var("RUN").unwrap_or("hear-church3b".into());
    let model = std::env::var("MODEL").unwrap_or("Sameh's AI Speech Model".into());
    let only: Option<i64> = std::env::var("ONLY").ok().and_then(|x| x.parse().ok());
    let v = std::env::var("V").is_ok();
    let truth = read(&format!("{root}/t/truth-cache-v2-list3.json"));
    let titles: HashMap<String, String> = real_titles().into_iter().map(|r| (r.0, r.1)).collect();
    let (mut on, mut miss, mut wrong_song, mut no_song, mut wrong, mut lines, mut raw, mut sentences, mut undone) = (0, 0, 0, 0, 0, 0, 0, 0, 0);
    let (mut delays, mut known, mut firsts): (Vec<f64>, Vec<f64>, Vec<f64>) = Default::default();
    for x in read(&format!("{root}/songs/list3.json")).as_array().unwrap() {
        let (n, vid, song) = (x["n"].as_i64().unwrap(), x["vid"].as_str().unwrap(), x["id"].as_i64().unwrap());
        if only.is_some_and(|o| o != n) {
            continue;
        }
        let mut visits: Vec<(f64, f64, String, usize)> = Vec::new();
        for q in truth[n.to_string()]["visits"].as_array().unwrap() {
            let (t, e, k) = (q["t"].as_f64().unwrap(), q["end"].as_f64().unwrap(), q["key"].as_str().unwrap().to_string());
            match visits.last_mut() {
                Some(l) if l.2 == k => l.1 = e,
                _ => visits.push((t, e, k, q["slide"].as_u64().unwrap() as usize)),
            }
        }
        let mut ev: Vec<(f64, String, String, f64)> = read(&format!("{root}/runs/{run}/{vid}.json"))["ev"].as_array().unwrap().iter().filter(|e| e["t"].is_number())
            .map(|e| (e["t"].as_f64().unwrap(), e["kind"].as_str().unwrap().into(), e["text"].as_str().unwrap_or("").into(), e["music"].as_f64().unwrap_or(0.0))).collect();
        ev.sort_by(|a, b| a.0.total_cmp(&b.0));
        let r = Run { vid: vid.into(), title: titles[vid].clone(), song, dur: x["dur"].as_f64().unwrap(), visits, ev };
        let s = follow(&r, &model);
        match s.song {
            None => no_song += 1,
            Some(is) if !alike(is, song) => {
                wrong_song += 1;
                println!("#{n} WRONG SONG: {} => {is} «{}» not {song} «{}»", r.title, name(is), name(song));
            }
            _ => {}
        }
        known.extend(s.known);
        firsts.push(s.after[0].unwrap_or(99.0));
        delays.extend(s.after.iter().flatten());
        let (m, soon) = (s.after.iter().filter(|a| a.is_none()).count(), s.after.iter().flatten().filter(|d| **d <= 2.0).count());
        println!("#{n:2} {:40} known {:>6} missed {m}/{} late {} wrong lines {}/{} raw {}", name(song).chars().take(38).collect::<String>(), s.known.map_or("never".into(), |f| format!("{f:+.1}")),
            r.visits.len(), r.visits.len() - m - soon, s.wrong, s.got.len(), s.raw.len());
        if v {
            println!("   {}", r.visits.iter().zip(&s.after).map(|(q, d)| format!("{}@{:.0}:{}", q.3 + 1, q.0, d.map_or("MISS".into(), |d| format!("{d:+.1}")))).collect::<Vec<_>>().join(" "));
            s.raw.iter().for_each(|r| println!("   raw {:6.1} {}", r.0, r.1));
        }
        (on, miss, wrong, lines, undone, sentences, raw) = (on + soon, miss + m, wrong + s.wrong, lines + s.got.len(), undone + s.undone, sentences + s.sentences, raw + s.raw.len());
    }
    let n = delays.len() + miss;
    println!("{run}: slides {n}: within 2 s {on} ({:.0}%), missed {miss}; after they began: {}; first slides: {}", 100.0 * on as f64 / n as f64, quantiles(&mut delays), quantiles(&mut firsts));
    println!("{run}: lines given {lines}, wrong {wrong}, taken back {undone}; no song {no_song}, wrong song {wrong_song}; song known after the first words: {}; sentences {sentences}, given as heard {raw}", quantiles(&mut known));
}

/// A video of a service as its log has it: when it went up, and what came until it was taken off
struct Clip {
    id: String,
    title: String,
    up: f64,
    ev: Vec<(f64, Ev)>,
}
enum Ev {
    Words(f64, String),
    Heard(f64, String),
    Music(f64),
    End,
}
/// the videos of a service (CHURCH: its folder with log.txt and history.jsonl; FROM: the time it began)
fn clips() -> Vec<Clip> {
    let dir = std::env::var("CHURCH").expect("CHURCH");
    let log = std::fs::read_to_string(format!("{dir}/log.txt")).unwrap();
    let hist = std::fs::read_to_string(format!("{dir}/history.jsonl")).unwrap();
    let vids: Vec<Value> = hist.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|r| r["type"] == json!("video")).collect();
    let secs = |s: &str| s.split(':').fold(0.0, |a, x| a * 60.0 + x.parse::<f64>().unwrap_or(0.0));
    let from = secs(&std::env::var("FROM").unwrap_or("19:24:40".into()));
    // (videos tried hours before are not the service's)
    let mut nv = vids.iter().position(|v| v["t"].as_f64().unwrap_or(0.0) > vids[0]["t"].as_f64().unwrap_or(0.0) + 3600e3).unwrap_or(0);
    let (mut out, mut open): (Vec<Clip>, bool) = (Vec::new(), false);
    for l in log.lines() {
        let Some((ts, rest)) = l.split_once(' ').filter(|x| x.0.len() >= 12) else { continue };
        let Some((src, msg)) = rest.trim_start().split_once(' ').filter(|_| secs(ts) >= from) else { continue };
        let (t, msg) = (secs(ts), msg.trim_start());
        if src == "screen" && msg.starts_with("video: ") {
            let of = |k: &str| vids[nv][k].as_str().unwrap_or("").to_string();
            out.push(Clip { id: of("id"), title: of("title"), up: t, ev: Vec::new() });
            (nv, open) = (nv + 1, true);
            continue;
        }
        let Some(c) = out.last_mut().filter(|_| open) else { continue };
        let cut = |m: &str| m.strip_prefix('#').and_then(|m| m.split_once(' ')).and_then(|(s, x)| Some((s.parse::<f64>().ok()?, x.to_string())));
        match src {
            "words" => c.ev.extend(cut(msg).map(|(s, x)| (t, Ev::Words(s, x)))),
            "heard" => c.ev.extend(cut(msg).map(|(s, x)| (t, Ev::Heard(s, x.rsplit_once("  [").map(|x| x.0.to_string()).unwrap_or(x))))),
            "music" => c.ev.push((t, Ev::Music(if msg.starts_with("heard") { 0.95 } else { 0.0 }))),
            "screen" if msg.starts_with("cleared") => {
                c.ev.push((t, Ev::End));
                open = false;
            }
            _ => {}
        }
    }
    out
}
fn hm(t: f64) -> String {
    format!("{}:{:02}:{:02}", (t / 3600.0) as i64 % 12, (t / 60.0) as i64 % 60, (t % 60.0) as i64)
}

#[test]
#[ignore]
fn church() {
    let p = Phones::new("church");
    let mut k = page(&std::env::var("MODEL").unwrap_or("Soniox (live)".into()));
    k.band = Some(0.0);
    let clips = clips();
    let base = 1000.0 - clips[0].up;
    let (mut seen, mut dump, mut ids, mut out) = (0, Vec::new(), HashSet::new(), Vec::new());
    for c in &clips {
        k.go(base + c.up);
        p.post("/api/video", &json!({ "action": "play", "id": c.id, "title": c.title }));
        k.set_screen(json!({ "type": "video", "video": { "id": c.id, "title": c.title } }));
        let asked = p.tr.asked.lock().unwrap().len();
        let (mut old, mut new): (Vec<String>, Vec<(String, f64, String)>) = Default::default();
        for (t, e) in &c.ev {
            while k.t + 0.25 <= base + t {
                k.go(k.t + 0.25);
                let t = k.t - base;
                for b in told(&k, &mut seen) {
                    p.post("/api/sung", &b);
                    dump.push(json!({ "t": t, "b": b }));
                }
            }
            k.go(base + t);
            match e {
                Ev::Words(s, x) => k.interim_now(x, Some(*s)),
                Ev::Heard(s, x) => {
                    p.heard(x, *s);
                    k.final_now(x, Some(*s));
                    old.push(format!("{}  {x}", hm(*t)));
                }
                Ev::Music(m) => k.band = Some(*m),
                Ev::End => {}
            }
            for b in told(&k, &mut seen) {
                p.post("/api/sung", &b);
                dump.push(json!({ "t": t, "b": b }));
            }
            // the phone: what is new, what was taken back
            let live = p.live("en");
            for l in live["lines"].as_array().unwrap() {
                let id = l["id"].as_str().unwrap().to_string();
                if ids.insert(id.clone()) {
                    let text = l["text"].as_str().unwrap().replace('\n', " / ");
                    new.push((id, *t, if l["kind"] == json!("song") { format!("[slide {} of {}] {text}", l["slide"], l["total"]) } else { format!("(as heard) {text}") }));
                }
            }
            let gone: Vec<String> = live["gone"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            for x in new.iter_mut().filter(|x| gone.contains(&x.0) && !x.2.ends_with("taken back")) {
                x.2 += &format!("   … {}: taken back", hm(*t));
            }
        }
        p.post("/api/clear", &json!({}));
        k.set_screen(json!({ "type": "clear" }));
        seen = k.acts.len();
        std::thread::sleep(Duration::from_millis(200));
        let n = p.tr.asked.lock().unwrap().len() - asked;
        let count = |f: &str| new.iter().filter(|x| x.2.starts_with(f)).count();
        out.push(format!("===== {}  {}\n--- before: {} sentences as heard", hm(c.up), c.title, old.len()));
        out.append(&mut old);
        out.push(format!("--- now: {} slides, {} sentences as heard, {n} translations asked for", count("[slide"), count("(as heard)")));
        out.extend(new.iter().map(|x| format!("{}  {}", hm(x.1), x.2)));
    }
    p.stop();
    let text = out.join("\n");
    match std::env::var("OUT") {
        Ok(f) => std::fs::write(f, text).unwrap(),
        Err(_) => println!("{text}"),
    }
    if let Ok(f) = std::env::var("DUMP") {
        std::fs::write(f, serde_json::to_string(&dump).unwrap()).unwrap();
    }
}

/// How soon the phones have a slide's translation: one video of the service (ONLY, from 0) as fast as it went, the
/// translator asked at the real pace and answering in a second; a phone in each of LANGS (en) looks every second.
#[test]
#[ignore]
fn early() {
    let only: usize = std::env::var("ONLY").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let langs = std::env::var("LANGS").unwrap_or("en".into());
    let langs: Vec<&str> = langs.split(',').collect();
    let c = &clips()[only];
    let p = Phones::new(&format!("early-{only}"));
    p.s.live_gap(4000);
    p.tr.slow.store(1000, std::sync::atomic::Ordering::SeqCst);
    let mut k = page(&std::env::var("MODEL").unwrap_or("Soniox (live)".into()));
    k.band = Some(0.0);
    let (base, t0, mut seen) = (k.t - c.up, std::time::Instant::now(), 0);
    p.post("/api/video", &json!({ "action": "play", "id": c.id, "title": c.title }));
    k.set_screen(json!({ "type": "video", "video": { "id": c.id, "title": c.title } }));
    // each slide on the phones: when it came, and in each language when its translation did
    let mut slides: Vec<(String, f64, String, Vec<Option<f64>>)> = Vec::new();
    let mut looked = -9.0;
    let look = |now: f64, slides: &mut Vec<(String, f64, String, Vec<Option<f64>>)>| {
        for (i, g) in langs.iter().enumerate() {
            let live = p.live(g);
            // (a slide taken back was not sung)
            slides.retain(|s| !live["gone"].as_array().unwrap().contains(&json!(s.0)));
            for l in live["lines"].as_array().unwrap().iter().filter(|l| l["kind"] == json!("song")) {
                let id = l["id"].as_str().unwrap();
                let at = slides.iter().position(|s| s.0 == id).unwrap_or_else(|| {
                    slides.push((id.into(), now, format!("{} of {}", l["slide"], l["total"]), vec![None; langs.len()]));
                    slides.len() - 1
                });
                if !l["tr"].is_null() && slides[at].3[i].is_none() {
                    slides[at].3[i] = Some(now - slides[at].1);
                }
            }
        }
    };
    let mut ev = c.ev.iter().peekable();
    while let Some((end, _)) = c.ev.last().filter(|e| t0.elapsed().as_secs_f64() < e.0 - c.up) {
        let now = t0.elapsed().as_secs_f64();
        while let Some((t, e)) = ev.next_if(|e| e.0 - c.up <= now) {
            k.go(base + t);
            match e {
                Ev::Words(s, x) => k.interim_now(x, Some(*s)),
                Ev::Heard(s, x) => {
                    p.heard(x, *s);
                    k.final_now(x, Some(*s));
                }
                Ev::Music(m) => k.band = Some(*m),
                Ev::End => {}
            }
        }
        k.go((base + c.up + now).min(base + end));
        told(&k, &mut seen).iter().for_each(|b| {
            p.post("/api/sung", b);
        });
        if now - looked >= 1.0 {
            looked = now;
            look(now, &mut slides);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let asked = p.tr.asked.lock().unwrap().len();
    p.stop();
    let mut all: Vec<f64> = slides.iter().flat_map(|s| s.3.iter()).map(|x| x.unwrap_or(99.0)).collect();
    let at_once = all.iter().filter(|x| **x < 1.5).count();
    println!("EARLY {only} {} in {langs:?}: {} slides, {asked} asked; with the slide {at_once} of {}; {}; each: {}", c.title, slides.len(), all.len(), quantiles(&mut all),
        slides.iter().map(|s| format!("{}@{:.0}:{}", s.2, s.1, s.3.iter().map(|x| x.map_or("-".into(), |x| format!("{x:.0}"))).collect::<Vec<_>>().join("/"))).collect::<Vec<_>>().join(" "));
}
