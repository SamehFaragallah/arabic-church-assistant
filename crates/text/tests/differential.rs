//! The differential test: what the old JS engine answered for a corpus (tests/data/js_dump.json, made by
//! tests/js/dump.js: the fixture sentences, the JS tests' strings, references from all 66 books) against this
//! crate, field by field.

use aca_text::*;
use serde_json::{Value, json};

#[test]
fn same_answers_as_the_js() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let dump = std::fs::read_to_string(format!("{dir}/tests/data/js_dump.json")).expect("tests/data/js_dump.json (node tests/js/dump.js)");
    let entries: Vec<Value> = serde_json::from_str(&dump).expect("the dump is JSON");
    let kjv = Bible::from_json(&std::fs::read_to_string(format!("{dir}/../../data/en_kjv.json")).expect("data/en_kjv.json")).expect("KJV");
    let lab = |p: &Passage| json!([ref_label(p, true, false), ref_label(p, false, false), ref_label(p, false, true)]);
    let (mut checks, mut bad) = (0, 0);
    for e in &entries {
        let s = e["s"].as_str().unwrap_or_default();
        let t = tokenize(s);
        let refs = find_refs(&t);
        let q = parse_query(s, Some(&kjv));
        let labels: Vec<Value> = refs
            .iter()
            .filter_map(|r| r.book.map(|book| lab(&Passage { book, chapter: r.chapter, verse: r.verse, verse_end: r.verse_end })))
            .collect();
        let got = json!({
            "norm": normalize(s), "tok": t, "num": (0..t.len()).map(|i| parse_number(&t, i)).collect::<Vec<_>>(),
            "refs": refs, "labels": labels, "nav": detect_nav_detail(s), "q": q, "q0": parse_query(s, None),
            "ql": q.as_ref().map(lab), "runs": lang_runs(s),
        });
        for k in ["norm", "tok", "num", "refs", "labels", "nav", "q", "q0", "ql", "runs"] {
            checks += 1;
            if got[k] != e[k] {
                bad += 1;
                if bad <= 20 {
                    eprintln!("DIFF {k} for {s:?}\n  js:   {}\n  rust: {}", e[k], got[k]);
                }
            }
        }
    }
    eprintln!("{} sentences, {checks} checks, {bad} differ", entries.len());
    assert!(entries.len() > 4000);
    assert_eq!(bad, 0);
}
