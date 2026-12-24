//! The rules for quotes over hours of talk, to see how often they are wrong: podcasts with no verse in them, and sermons.
//! Run by hand, on this PC's own transcripts (JSON lines with text, dur, channel; nothing of them is kept here):
//!   ACA_TALK=<file.jsonl> ACA_OUT=<file> [ACA_SET='{"quoteMatch":2}'] [ACA_OLD=1]
//!   cargo test --profile fast -p aca-director --test talk -- --ignored --nocapture
//! It says how many quotes went up by themselves in how many hours, and writes to ACA_OUT (JSON lines) every quote's card (how
//! it matched, whether it went up, its words) and everything that went up (`show`, why), with the number of the sentence.
mod common;
use aca_director::Effect;
use common::{Desk, label_en};
use serde_json::{Value, json};
use std::fmt::Write;
use std::io::BufRead;

#[test]
#[ignore = "measures: run by hand (see the top of this file)"]
fn talk() {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let mut k = Desk::new(serde_json::from_str(&var("ACA_SET")).unwrap_or(json!({})));
    k.d.detector.opts.old_rules = var("ACA_OLD") == "1";
    let (mut n, mut hours, mut ups, mut cards, mut out) = (0, 0.0, 0, 0, String::new());
    for l in std::io::BufReader::new(std::fs::File::open(var("ACA_TALK")).expect("ACA_TALK")).lines().map_while(Result::ok) {
        let Ok(r) = serde_json::from_str::<Value>(&l) else { continue };
        let text = r["text"].as_str().unwrap_or("");
        n += 1;
        let dur = r["dur"].as_f64().unwrap_or(5.0);
        hours += dur / 3600.0;
        k.set_t(k.t() + dur);
        k.d.final_(text, false, None, None);
        let channel = r["channel"].as_str().unwrap_or("");
        for e in k.d.drain() {
            match e {
                Effect::Card(c, info) if c.source.as_str() == "quote" => {
                    cards += 1;
                    ups += usize::from(info.auto);
                    let Some(m) = c.match_.as_ref() else { continue };
                    let t = m.said.as_ref();
                    let row = json!({ "i": n, "up": info.auto, "held": info.held, "ref": c.label_en, "channel": channel, "text": text, "n": m.hits, "cov": m.coverage, "fresh": m.fresh, "block": m.block, "bw": m.block_w,
                        "w": m.weight, "intro": m.intro, "hand": m.at_hand, "whole": m.whole, "exact": !m.fuzzy, "pieces": t.map(|t| t.pieces), "pw": t.map(|t| t.pieces_w), "len": t.map(|t| t.len),
                        "also": c.also_in.as_ref().map_or(0, Vec::len), "as_in": c.also_in.as_ref().map(|a| a.iter().map(|x| x.label_en.clone()).collect::<Vec<_>>()) });
                    let _ = writeln!(out, "{row}");
                }
                Effect::Show(r, why) => {
                    if why == "auto-quote" && !out.lines().next_back().is_some_and(|l| l.contains(&label_en(&r))) {
                        ups += 1; // (one that only had a card, said again)
                        let _ = writeln!(out, "{}", json!({ "i": n, "up": true, "again": true, "ref": label_en(&r), "channel": channel, "text": text }));
                    }
                    let _ = writeln!(out, "{}", json!({ "i": n, "show": label_en(&r), "why": why }));
                }
                _ => {}
            }
        }
    }
    println!("{n} sentences, {hours:.1} hours: {ups} quotes up by themselves ({:.2} an hour), {cards} quote cards", ups as f64 / hours);
    std::fs::write(var("ACA_OUT"), out).expect("ACA_OUT");
}
