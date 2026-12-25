//! asr.py's text rules against the old Python on 385 strings (the old engine's sentences on the five test recordings,
//! pieces of their references, made-up cases) and Transcriber.transcribe's choices on 500 made-up answers: expected
//! values from `tests/py/dump_rules.py`.
use aca_speech::rules::{Decoder, OTHER_SCRIPT, clean_text, latin_share, looped, transcribe, two_languages};
use serde_json::Value;

fn expected() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join("rules_expected.json");
    serde_json::from_str(&std::fs::read_to_string(p).expect("rules_expected.json")).expect("json")
}

#[test]
fn text_functions() {
    let j = expected();
    let rows = j["strings"].as_array().expect("strings");
    let mut bad = 0;
    for r in rows {
        let s = r[0].as_str().unwrap_or("");
        if s == "(one) (two)" {
            continue; // (no speech since 24 Dec 2026: names_of_speakers_are_no_speech)
        }
        let got = (latin_share(s), two_languages(s), looped(s), clean_text(s), OTHER_SCRIPT.is_match(s));
        let want = (r[1].as_f64().unwrap_or(-1.0), r[2].as_bool().unwrap_or(false), r[3].as_bool().unwrap_or(false), r[4].as_str().unwrap_or("").to_string(), r[5].as_bool().unwrap_or(false));
        if got != want {
            bad += 1;
            println!("differs for {s:?}:\n  rust   {got:?}\n  python {want:?}");
        }
    }
    println!("text rules: {} strings, {bad} differ", rows.len());
    assert_eq!(bad, 0);
}

struct Fake {
    answers: Value,
    calls: Vec<(Option<String>, usize)>,
    beams: usize,
    speed: f64,
}

impl Decoder for Fake {
    fn decode(&mut self, _audio: &[f32], lang: Option<&str>, beams: usize) -> Result<(String, f64), String> {
        self.calls.push((lang.map(|s| s.to_string()), beams));
        let a = &self.answers[lang.unwrap_or("auto")];
        Ok((a[0].as_str().unwrap_or("").to_string(), a[1].as_f64().unwrap_or(0.0)))
    }
    fn beams(&self) -> usize {
        self.beams
    }
    fn speed_mut(&mut self) -> &mut f64 {
        &mut self.speed
    }
}

#[test]
fn transcribe_choices() {
    let j = expected();
    let cases = j["transcribe"].as_array().expect("cases");
    let mut bad = 0;
    for c in cases {
        let mut f = Fake { answers: c["answers"].clone(), calls: vec![], beams: c["beams"].as_u64().unwrap_or(1) as usize, speed: 0.0 };
        let audio = vec![0f32; c["n"].as_u64().unwrap_or(0) as usize];
        let h = transcribe(&mut f, &audio, c["mode"].as_str().unwrap_or("auto"), c["final"].as_bool().unwrap_or(true), c["both"].as_bool().unwrap_or(false)).expect("transcribe");
        let calls: Vec<(Option<String>, usize)> = c["calls"].as_array().map(|a| a.iter().map(|x| (x[0].as_str().map(|s| s.to_string()), x[1].as_u64().unwrap_or(0) as usize)).collect()).unwrap_or_default();
        let same = h.text == c["text"].as_str().unwrap_or("") && h.lang == c["lang"].as_str().unwrap_or("") && h.score == c["score"].as_f64().unwrap_or(f64::NAN) && f.calls == calls;
        if !same {
            bad += 1;
            println!("differs: {c}\n  rust: {h:?} {:?}", f.calls);
        }
    }
    println!("transcribe: {} cases, {bad} differ", cases.len());
    assert_eq!(bad, 0);
}

/// Who speaks, as the model writes it of music and noise (24 Dec 2026 at church): nothing was said in English
#[test]
fn names_of_speakers_are_no_speech() {
    for t in ["(Derrick) (Michael) (M", "(Cheryl) (Cheryl)", "(Carl) The", "(Carl) I see the", "(Carl) And I'm not that we that I'm going to", "(Com, C', C'"] {
        assert_eq!(clean_text(t), "", "{t}");
    }
    assert_eq!(clean_text("(Cheryl) في بيتنا (Cheryl) أيها المبنى"), "في بيتنا أيها المبنى");
    // (what is said stays)
    for t in ["The angel said to him, \"Don't be afraid.\"", "This is John 3:16 (in the New Testament) for you", "قال يسوع (في إنجيل يوحنا) أنا هو الطريق"] {
        assert_eq!(clean_text(t), t);
    }
}
