//! Stage 1, the hymn cues against the old JS (tests/data/cues.json from tests/js/dump_cues.js): herald and heraldAfter at
//! every place of every sentence, the word tests, saysHymn, hymnAsked, tokSim, align, splitTitle.
mod common;
use aca_songs::words::{align, herald, herald_after, hymn_asked, is_after_cue, is_connect, is_cue, is_hymn_noun, is_misheard_hymn, is_we_sing, says_hymn, split_ya, tok_sim};
use aca_songs::split_title;
use common::{Diff, load, s, strs};
use serde_json::{Value, json};

#[test]
fn cues_match_the_js() {
    let d = load("cues.json");
    let mut words = Diff::new("words");
    let mut her = Diff::new("herald / heraldAfter / word tests");
    let mut asked = Diff::new("saysHymn / hymnAsked");
    for e in d["sentences"].as_array().expect("sentences") {
        let (text, prev) = (s(&e["s"]), s(&e["prev"]));
        let ws = split_ya(&aca_songs::words::words_of_text(text));
        words.check(text, &json!(ws), &e["ws"]);
        let h: Vec<Value> = (0..=ws.len()).map(|i| json!(herald(&ws, i))).collect();
        let a: Vec<Value> = (0..=ws.len()).map(|i| json!(herald_after(&ws, i))).collect();
        let p: Vec<u32> = ws
            .iter()
            .map(|w| {
                u32::from(is_cue(w)) | u32::from(is_we_sing(w)) << 1 | u32::from(is_hymn_noun(w)) << 2 | u32::from(is_misheard_hymn(w)) << 3
                    | u32::from(is_connect(w)) << 4 | u32::from(is_after_cue(w)) << 5
            })
            .collect();
        her.check(text, &json!([h, a, p]), &json!([e["her"], e["aft"], e["pred"]]));
        let r = json!([says_hymn(text), hymn_asked(prev, text), hymn_asked("", text)]);
        asked.check(format!("{prev} | {text}"), &r, &json!([e["says"], e["asked"], e["asked0"]]));
    }
    let mut sims = Diff::new("tokSim");
    for e in d["sims"].as_array().expect("sims") {
        let (a, b) = (s(&e[0]), s(&e[1]));
        sims.check(format!("{a} / {b}"), &json!([tok_sim(a, b), tok_sim(b, a)]), &json!([e[2], e[3]]));
    }
    let mut al = Diff::new("align");
    for e in d["aligns"].as_array().expect("aligns") {
        let (p, w) = (strs(&e[0]), strs(&e[1]));
        let (m, used) = align(&p, &w);
        al.check(format!("{p:?} / {w:?}"), &json!([m, used]), &e[2]);
    }
    let mut sp = Diff::new("splitTitle");
    for e in d["split"].as_array().expect("split") {
        sp.check(s(&e[0]), &json!(split_title(s(&e[0]))), &e[1]);
    }
    let all = [&words, &her, &asked, &sims, &al, &sp];
    all.iter().for_each(|x| x.done());
    assert_eq!(all.iter().map(|x| x.bad).sum::<usize>(), 0, "outputs differ from the JS");
}
