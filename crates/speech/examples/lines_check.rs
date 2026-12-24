//! What the lines on the screen do to what is heard (24 Dec 2026: a sentence in English became words of the Arabic verse that
//! was up): each sentence decoded without lines and with them, its text and how sure the model is of it both ways.
//!   cargo run -p aca-speech --example lines_check --profile fast -- <in.jsonl> <out.jsonl> [boost]
//! in: {"wav": a 16 kHz file, "lines": [...]} a line; out: the same with "plain" (no lines), "lined" and "taken" (as the program
//! takes it): [text, score]
//! With "app" as the boost: each sentence as the whole program hears it (the language found, asked again in the other one):
//! "now", and where that is not what was heard up to 4.0.1, "before" and "none" (without any lines) as well.
use std::io::{BufRead, Write};
use std::sync::Arc;

use aca_speech::model::{Device, MODEL_FILE, MODEL_NAME, Model};
use aca_speech::rules::{Decoder, transcribe};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let boost = a.get(3).and_then(|b| b.parse().ok()).unwrap_or(1.5);
    let gguf = aca_speech::engine_dir().join("models").join(MODEL_NAME).join(MODEL_FILE);
    let without = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = without.clone();
    let log = move |s: &str| {
        w.fetch_add(s.contains("taken without them") as usize, std::sync::atomic::Ordering::Relaxed);
    };
    let mut m = Model::load_with_fallback(&gguf, Device::Auto, None, Arc::new(log)).expect("the model");
    let (all, mut out) = (std::io::BufReader::new(std::fs::File::open(&a[1]).expect("in")), std::io::BufWriter::new(std::fs::File::create(&a[2]).expect("out")));
    let t = std::time::Instant::now();
    let mut n = 0;
    let app = a.get(3).is_some_and(|b| b == "app");
    for l in all.lines() {
        let mut j: serde_json::Value = serde_json::from_str(&l.expect("a line")).expect("json");
        let audio = aca_speech::wav::read_16k_mono(std::path::Path::new(j["wav"].as_str().expect("wav"))).expect("its sound");
        let lines: Vec<String> = j["lines"].as_array().expect("lines").iter().filter_map(|x| x.as_str().map(String::from)).collect();
        if app {
            let was = without.load(std::sync::atomic::Ordering::Relaxed);
            for (k, p, as_before) in [("now", &lines[..], false), ("before", &lines[..], true), ("none", &[][..], false)] {
                if k != "now" && without.load(std::sync::atomic::Ordering::Relaxed) == was {
                    break;
                }
                m.set_decoding(1, p, None);
                m.set_sung(as_before); // (while singing the lines are taken as they are, which is how it was for all)
                let h = transcribe(&mut m, &audio, "auto", true, false).expect("heard");
                j[k] = serde_json::json!([h.text, h.score, h.lang]);
            }
            writeln!(out, "{j}").expect("written");
            n += 1;
            continue;
        }
        for (k, p) in [("plain", &[][..]), ("lined", &lines[..]), ("taken", &lines[..])] {
            m.set_decoding(1, p, Some(boost));
            let (text, score) = if k == "taken" { m.decode(&audio, None, 1) } else { m.decode_raw(&audio, None, 1) }.expect("decoded");
            j[k] = serde_json::json!([text, score]);
        }
        writeln!(out, "{j}").expect("written");
        n += 1;
    }
    println!("{n} sentences in {:.0} s on the {}", t.elapsed().as_secs_f64(), m.describe());
}
