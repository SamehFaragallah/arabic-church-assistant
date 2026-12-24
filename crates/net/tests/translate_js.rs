//! translate.js's pure functions against the JavaScript: tests/data/translate_js.json is what the old code answered
//! (node crates/net/tests/js/dump_translate.js).
use aca_net::translate::{cut, for_google, friendly, share};
use serde_json::Value;

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
}

#[test]
fn the_same_as_the_javascript() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/translate_js.json");
    let dump: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("translate_js.json")).expect("json");
    let mut bad = vec![];
    for c in dump["forGoogle"].as_array().unwrap() {
        let (line, want) = (c[0].as_str().unwrap(), c[1].as_str().unwrap());
        if for_google(line) != want {
            bad.push(format!("forGoogle {line:?}: {:?} != {want:?}", for_google(line)));
        }
    }
    for c in dump["friendly"].as_array().unwrap() {
        let (roman, original, want) = (c[0].as_str().unwrap(), c[1].as_str().unwrap(), c[2].as_str().unwrap());
        if friendly(roman, original) != want {
            bad.push(format!("friendly {roman:?} / {original:?}: {:?} != {want:?}", friendly(roman, original)));
        }
    }
    for c in dump["cut"].as_array().unwrap() {
        let (s, n, want) = (c[0].as_str().unwrap(), c[1].as_u64().unwrap() as usize, strings(&c[2]));
        if cut(s, n) != want {
            bad.push(format!("cut {s:?} {n}: {:?} != {want:?}", cut(s, n)));
        }
    }
    for c in dump["share"].as_array().unwrap() {
        let (s, src, words, want) = (c[0].as_str().unwrap(), strings(&c[1]).unwrap(), c[2].as_bool().unwrap(), strings(&c[3]));
        if share(s, &src, words) != want {
            bad.push(format!("share {s:?} {src:?} {words}: {:?} != {want:?}", share(s, &src, words)));
        }
    }
    let n = ["forGoogle", "friendly", "cut", "share"].iter().map(|k| dump[*k].as_array().unwrap().len()).sum::<usize>();
    assert!(bad.is_empty(), "{} of {n} differ:\n{}", bad.len(), bad.iter().take(15).cloned().collect::<Vec<_>>().join("\n"));
    assert!(n > 3000);
}
