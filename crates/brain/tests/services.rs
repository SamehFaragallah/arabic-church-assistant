//! Whole services gone through again (ignored unless run by hand): a log of the program (data\logs, or a report's log.txt)
//! fed to the brain as it was heard: its "words" lines are the words still being said, its "heard" lines the finished
//! sentences, "music" the band, and what a person did to the screen (cleared, a card shown, the arrows, a video, a
//! picture) is done again at the same time; what the rules do is the brain's own. What came up, when, and how long each
//! call took is written to a file, one line each, for comparing one version of the rules with another.
//!
//!   ACA_LOGS="<log.txt>;<log.txt>…" ACA_OUT=<folder> [ACA_SET='{"quoteMatch":2}'] [ACA_OLD=1] [ACA_TAG=before] cargo test --profile fast
//!     -p aca-brain --target-dir target/rel --test services -- --ignored --nocapture
//!
//! ACA_SECOND=0: without the second look (aca-quotes' second.rs), to compare.
//! ACA_PUT=<file>: songs that the operator puts on the screen besides, one a line, "19:20:15.0<tab>its title": what a song's
//! words on the screen change for the song after it.
//!
//! The logs are a church's own: they stay where they are, and so does what this writes.
mod common;
use aca_console::model::VRef;
use aca_console::{Act, Brain};
use aca_songs::{SongIndex, Video};
use common::*;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::sync::{Arc, LazyLock};
use std::time::Instant;

/// the video database as the program has it (songs.json and the given lists)
static DB: LazyLock<Arc<SongIndex>> = LazyLock::new(|| {
    let mut seen = std::collections::HashSet::new();
    let mut vids = Vec::new();
    for f in ["songs.json", "songs-given.json"] {
        let j: Value = serde_json::from_str(&std::fs::read_to_string(data(f)).unwrap_or_default()).unwrap_or(Value::Null);
        for src in j["sources"].as_array().into_iter().flatten() {
            for v in src["videos"].as_array().into_iter().flatten() {
                let (Some(id), Some(t)) = (v[0].as_str(), v[1].as_str()) else { continue };
                if seen.insert(id.to_string()) {
                    let mut x = Video::new(id, t);
                    x.extra.insert("playlist".into(), src["title"].clone());
                    vids.push(x);
                }
            }
        }
    }
    Arc::new(SongIndex::new(vids))
});

/// "19:24:37.031" -> seconds of the day
fn clock(s: &str) -> Option<f64> {
    let mut p = s.split(':');
    let (h, m, x) = (p.next()?.parse::<f64>().ok()?, p.next()?.parse::<f64>().ok()?, p.next()?.parse::<f64>().ok()?);
    Some(h * 3600.0 + m * 60.0 + x)
}
fn hms(t: f64) -> String {
    let t = t.rem_euclid(86400.0);
    format!("{:02}:{:02}:{:06.3}", (t / 3600.0) as i64, (t / 60.0) as i64 % 60, t % 60.0)
}

enum Ev {
    Words(f64, String),
    Heard(f64, String, bool),
    Music(bool),
    Screen(String, String),
    Hold(bool),
    Settings(String),
}

/// "#12 the words" -> (12, the words)
fn numbered(x: &str) -> Option<(f64, String)> {
    let r = x.strip_prefix('#')?;
    let (n, t) = r.split_once(' ')?;
    Some((n.parse().ok()?, t.to_string()))
}

/// the log's lines as things that happen, in time order (seconds of the day; a log runs over one day)
fn read(path: &str) -> Vec<(f64, Ev)> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut out: Vec<(f64, Ev)> = Vec::new();
    for l in text.lines() {
        let Some((at, rest)) = l.split_once("  ") else { continue };
        let Some(t) = clock(at) else { continue };
        let (kind, x) = rest.split_once(' ').unwrap_or((rest, ""));
        let x = x.trim_start();
        match kind {
            "words" => {
                if let Some((n, w)) = numbered(x) {
                    out.push((t, Ev::Words(n, w)));
                }
            }
            "heard" => {
                if let Some((n, w)) = numbered(x) {
                    let late = w.ends_with("; late]");
                    let w = w.rsplit_once("  [").map_or(w.clone(), |(a, _)| a.to_string());
                    out.push((t, Ev::Heard(n, w, late)));
                }
            }
            // (the line comes 3 s after the band began and 5 s after it stopped)
            "music" => out.push((t - if x.starts_with("heard") { 3.0 } else { 5.0 }, Ev::Music(x.starts_with("heard")))),
            "screen" => {
                if let Some(h) = x.strip_prefix("Hold ") {
                    out.push((t, Ev::Hold(h.starts_with("on"))));
                } else if let Some((what, why)) = x.strip_suffix(')').and_then(|x| x.rsplit_once("  (")) {
                    out.push((t, Ev::Screen(what.to_string(), why.to_string())));
                } else {
                    out.push((t, Ev::Screen(x.to_string(), "operator".to_string())));
                }
            }
            "settings" => out.push((t, Ev::Settings(x.to_string()))),
            _ => {}
        }
    }
    if let Ok(put) = std::env::var("ACA_PUT") {
        let list = std::fs::read_to_string(&put).unwrap_or_else(|e| panic!("{put}: {e}"));
        let put = list.lines().filter_map(|l| l.split_once('\t')).filter_map(|(at, title)| Some((clock(at)?, format!("song: {title}"))));
        out.extend(put.map(|(t, what)| (t, Ev::Screen(what, "operator".to_string()))));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

const SWITCHES: [(&str, &str); 9] = [
    ("References", "autoShow"),
    ("Clear quotes", "autoShowQuotes"),
    ("Look for quotes", "catchQuotes"),
    ("Quotes while still being said", "quoteLive"),
    ("Follow the reading", "readAlong"),
    ("Spoken next verse", "navFollow"),
    ("Follow the song", "songFollow"),
    ("Announced hymns", "videoAutoPlay"),
    ("Hymn titles noticed", "videoDetect"),
];

fn tail(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(n)..].iter().collect()
}

#[test]
#[ignore = "goes through a church's own logs: run by hand (see the top of this file)"]
fn services_again() {
    let logs = std::env::var("ACA_LOGS").expect("ACA_LOGS");
    let out_dir = std::env::var("ACA_OUT").expect("ACA_OUT");
    let tag = std::env::var("ACA_TAG").unwrap_or_else(|_| "run".into());
    let over: Value = std::env::var("ACA_SET").ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}));
    let rules = ["auto-", "spoken-", "read-", "end-of-verse", "reading-stopped", "chapter-opening", "song-clock", "sung"];
    for (i, path) in logs.split(';').filter(|x| !x.trim().is_empty()).enumerate() {
        let evs = read(path.trim());
        let mut settings = desk_settings(json!({ "readLead": 1 }));
        let set = |s: &mut Value, over: &Value| {
            for (k, v) in over.as_object().into_iter().flatten() {
                s[k] = v.clone();
            }
        };
        set(&mut settings, &over);
        let (w, with_second) = (&*WORLD, !std::env::var("ACA_SECOND").is_ok_and(|x| x == "0"));
        let pre = aca_brain::Prebuilt { quotes: w.qi.clone(), second: with_second.then(|| w.second.clone()), english: Some((w.qe.clone(), w.fe.clone(), w.en.clone())) };
        let mut k = Page::custom(settings.clone(), Srv::default(), Some(pre));
        k.b.video_db(DB.clone());
        k.b.lyrics(SONGS.lyrics.clone(), SONGS.slides.clone(), &SONGS.passes);
        k.b.speech_model(&std::env::var("ACA_MODEL").unwrap_or_else(|_| "Soniox (live)".into()));
        k.b.settle();
        // (ACA_SURE=0.6: how sure the second look must be)
        if let (Some(x), Some(d)) = (std::env::var("ACA_SURE").ok().and_then(|x| x.parse().ok()), k.b.director.as_mut()) {
            d.detector.second.sure = x;
        }
        // (ACA_OLD=1: the rules as they were before 23 Dec 2026)
        if std::env::var("ACA_OLD").is_ok_and(|x| x == "1") {
            k.b.as_before();
        }
        let mut out = String::new();
        let mut first = true;
        let (mut said, mut seg_now) = (String::new(), 0.0);
        let mut times: Vec<(f64, bool)> = Vec::new();
        for (t, ev) in evs {
            let t = t + 1000.0;
            if first {
                k.t = t;
                first = false;
            }
            if t > k.t {
                let n = k.acts.len();
                k.go(t);
                write_acts(&mut out, &k.acts[n..], k.t, "(nothing said)", seg_now);
            }
            let n = k.acts.len();
            match ev {
                Ev::Words(seg, w) => {
                    said.clone_from(&w);
                    seg_now = seg;
                    let at = Instant::now();
                    k.interim_now(&w, Some(seg));
                    times.push((at.elapsed().as_secs_f64() * 1000.0, false));
                }
                Ev::Heard(seg, w, late) => {
                    said.clone_from(&w);
                    seg_now = seg;
                    let at = Instant::now();
                    if late {
                        let h = k.b.final_text(&w, true, Some(seg), k.ms());
                        k.apply(h.acts);
                    } else {
                        k.final_now(&w, Some(seg));
                    }
                    times.push((at.elapsed().as_secs_f64() * 1000.0, true));
                }
                Ev::Music(on) => {
                    k.band = Some(if on { 0.9 } else { 0.0 });
                    k.music(if on { 0.9 } else { 0.0 });
                }
                Ev::Hold(on) => k.b.hold(on),
                Ev::Settings(x) => {
                    let whole = x.strip_prefix("Automatic: ").unwrap_or(&x);
                    for part in whole.split(", ") {
                        for (name, key) in SWITCHES {
                            if let Some(v) = part.strip_prefix(name).map(str::trim).filter(|v| *v == "on" || *v == "off") {
                                settings[key] = json!(v == "on");
                            }
                        }
                    }
                    set(&mut settings, &over);
                    k.b.settings(&settings);
                }
                Ev::Screen(what, why) => {
                    if rules.iter().any(|r| why.starts_with(r)) || why == "auto-video" {
                        continue; // (the rules' own: the brain does what it does now)
                    }
                    let _ = writeln!(out, "{}\tperson\t{what}\t{why}", hms(t - 1000.0));
                    person(&mut k, &what, &why);
                }
            }
            write_acts(&mut out, &k.acts[n..], k.t, &said, seg_now);
        }
        let _ = std::fs::create_dir_all(&out_dir);
        let name = std::path::Path::new(path.trim()).parent().and_then(|p| p.file_name()).map_or(format!("log{i}"), |x| x.to_string_lossy().into_owned());
        let file = std::path::Path::new(&out_dir).join(format!("{name}.{tag}.tsv"));
        std::fs::write(&file, &out).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        for (fin, what) in [(false, "words still being said"), (true, "finished sentences")] {
            let mut v: Vec<f64> = times.iter().filter(|x| x.1 == fin).map(|x| x.0).collect();
            v.sort_by(f64::total_cmp);
            if !v.is_empty() {
                let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
                eprintln!("{name} {tag}: {} {what}: mean {:.1} ms, middle {:.1}, 95 in 100 under {:.1}, longest {:.1}", v.len(),
                    v.iter().sum::<f64>() / v.len() as f64, at(0.5), at(0.95), at(1.0));
            }
        }
        let shows: Vec<&Sh> = k.shows.iter().filter(|s| rules.iter().any(|r| s.why.starts_with(r))).collect();
        eprintln!("{name} {tag}: {} verses up by themselves, {} verse cards, {} hymn cards, {} song cards", shows.len(), k.cards.len(),
            k.songs_cards().iter().filter(|x| x["op"] == "new").count(), k.song_cards().iter().filter(|x| x["op"] == "new").count());
    }
}

/// what a person did to the screen, done again
fn person(k: &mut Page, what: &str, why: &str) {
    if what == "cleared" {
        k.set_screen(json!({ "type": "clear", "by": why }));
    } else if let Some(t) = what.strip_prefix("video: ") {
        k.set_screen(json!({ "type": "video", "video": { "id": format!("log:{t}"), "title": t }, "by": why }));
    } else if let Some(t) = what.strip_prefix("picture: ") {
        k.set_screen(json!({ "type": "image", "image": { "name": t }, "by": why }));
    } else if what.starts_with("link: ") {
        k.set_screen(json!({ "type": "link", "link": { "kind": "viewer" }, "by": why }));
    } else if what.starts_with("message: ") {
        k.set_screen(json!({ "type": "message", "title": what, "by": why }));
    } else if let Some(t) = what.strip_prefix("song: ") {
        let (title, slide) = match t.rsplit_once(", slide ") {
            Some((a, b)) => (a, b.split(' ').next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).saturating_sub(1)),
            None => (t, 0),
        };
        let id = SONGS.lyrics.songs.iter().find(|s| s.title == title).map(|s| s.id);
        if let Some(id) = id {
            let s = k.slide_screen(id, slide, why);
            k.set_screen(s);
        }
    } else if let Some(p) = aca_text::parse_query(what, Some(&WORLD.ar)) {
        let r = VRef::new(p.book, p.chapter.unwrap_or(1), p.verse, p.verse_end).lang("ar");
        if why == "back" {
            let j = json!({ "type": "show", "ref": r.to_json(), "label": r.label(), "labelEn": r.label_en(), "by": "back", "back": true });
            k.set_screen(j);
        } else {
            k.show(r, why);
        }
    }
}

/// what came of a call: one line each (time, kind, what, why, the words said)
fn write_acts(out: &mut String, acts: &[Act], t: f64, said: &str, seg: f64) {
    let t = hms(t - 1000.0);
    let said = tail(said, 90).replace('\t', " ");
    for a in acts {
        let _ = match a {
            Act::Card(c) => writeln!(
                out,
                "{t}\tcard\t{}\t{}{}{}\t{}\t#{seg} {said}",
                c.r.label_en(),
                c.source,
                if c.partial { ", live" } else { "" },
                c.match_info.as_ref().map_or(String::new(), |m| format!(
                    " [{} hits, cov {:.2}, fresh {}, block {}/{:.1}{}{}{}, w {:.1}{}{}]",
                    m["hits"], m["coverage"].as_f64().unwrap_or(0.0), m["fresh"], m["block"], m["blockW"].as_f64().unwrap_or(0.0),
                    if m["fuzzy"] == true { " fuzzy" } else { "" }, if m["whole"] == true { " whole" } else { "" }, if m["intro"] == true { " intro" } else { "" },
                    m["weight"].as_f64().unwrap_or(0.0),
                    m["atHand"].as_str().map_or(String::new(), |x| format!(", {x}")),
                    m.get("said").filter(|x| x.is_object()).map_or(String::new(), |x| {
                        format!(", {} of {}, pieces {}/{:.1}", x["n"], x["len"], x["pieces"], x["pieces_w"].as_f64().unwrap_or(0.0))
                    })
                )),
                if c.auto == Some(true) { "up".to_string() } else { format!("card: {}", c.held.as_deref().unwrap_or("-")) }
            ),
            Act::Show(r, why) => writeln!(out, "{t}\tshow\t{}\t{why}\t\t#{seg} {said}", r.label_en()),
            Act::Slide { song, slide, why } => writeln!(out, "{t}\tslide\t{}, slide {}\t{why}\t\t#{seg} {said}",
                SONGS.lyrics.get(*song).map_or("", |s| s.title.as_str()), slide + 1),
            Act::Play(v, why) => writeln!(out, "{t}\tplay\t{}\t{}\t\t#{seg} {said}", v.title, why.as_deref().unwrap_or("")),
            Act::SongsCard(v) => writeln!(
                out,
                "{t}\thymn\t{}\t{} {}\t{} videos{}\t#{seg} {said}",
                v["heard"].as_str().or_else(|| v["key"].as_str()).unwrap_or(""),
                v["op"].as_str().unwrap_or(""),
                v["how"].as_str().unwrap_or(""),
                v["matches"].as_array().map_or(0, Vec::len),
                v["song"]["title"].as_str().map_or(String::new(), |s| format!(", its song «{s}»"))
            ),
            Act::SongCard(v) => writeln!(
                out,
                "{t}\tsong\t{}\t{}\t{}\t#{seg} {said}",
                v["song"]["title"].as_str().or_else(|| v["key"].as_str()).unwrap_or(""),
                v["op"].as_str().unwrap_or(""),
                v["videos"].as_array().map_or_else(|| v["video"]["title"].as_str().unwrap_or("").to_string(), |a| format!("{} videos", a.len()))
            ),
            Act::VideoCard(v) => writeln!(out, "{t}\tvideo\t{}\t{}\t\t#{seg} {said}", v["video"]["title"].as_str().unwrap_or(""), v["op"].as_str().unwrap_or("")),
            _ => Ok(()),
        };
    }
}
