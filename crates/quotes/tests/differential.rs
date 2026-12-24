//! The differential tests: what the old JS quote rules answered (tests/data/js_*.json, made by tests/js/dump.js) against
//! this crate, field by field.

mod common;
use aca_quotes::*;
use common::*;
use serde_json::{Value, json};
use std::time::Instant;

fn words(v: &Value) -> Vec<String> {
    v.as_str().unwrap_or("").split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect()
}
fn prefer(v: &Value) -> Option<(i64, i64)> {
    v.as_array().map(|a| (a[0].as_i64().unwrap_or(0), a[1].as_i64().unwrap_or(0)))
}
const NEAR: QueryOpts = QueryOpts { min_words: Some(3), min_fresh: Some(2), min_score: Some(9.0) };

#[test]
fn indexes_same_as_js() {
    let d = dump("js_index.json");
    let (ar, kjv, web) = (bible("ar_vandyke.json"), bible("en_kjv.json"), bible("en_web.json"));
    let t = Instant::now();
    let mut qa = QuoteIndex::new(Tokenizer::Arabic);
    qa.build(&[&ar]);
    let t_qa = t.elapsed();
    let t = Instant::now();
    let mut fa = FuzzyQuoteIndex::new(Tokenizer::Arabic);
    fa.build(&ar);
    let t_fa = t.elapsed();
    let t = Instant::now();
    let mut qe = QuoteIndex::new(Tokenizer::English);
    qe.build(&[&kjv, &web]);
    let t_qe = t.elapsed();
    let t = Instant::now();
    let mut fe = FuzzyQuoteIndex::new(Tokenizer::English);
    fe.build_from(verses(&kjv).into_iter().chain(verses(&web)));
    let t_fe = t.elapsed();
    eprintln!("built: Arabic QuoteIndex {t_qa:?}, Fuzzy {t_fa:?}; English (KJV + WEB) QuoteIndex {t_qe:?}, Fuzzy {t_fe:?}");
    let mut diff = Diff::default();
    let sizes = json!({ "qa": qa.size(), "fa": fa.size(), "qe": qe.size(), "fe": fe.size(), "faN": fa.n(), "feN": fe.n() });
    diff.check("sizes", "", &d["sizes"], &sizes);
    // idf: ln(N / k) bit for bit
    for (name, n) in [("fa", fa.n()), ("fe", fe.n())] {
        for e in d["idf"][name].as_array().expect("idf") {
            let k = e[0].as_f64().unwrap_or(0.0);
            let got = if k == 0.0 { js_log(n as f64) } else { js_log(n as f64 / k) };
            diff.check("idf", name, &e[1], &json!(got));
        }
    }
    for e in d["soft"].as_array().expect("soft") {
        let w = e[0].as_str().unwrap_or("");
        diff.check("soft", w, &e[1], &json!(soft(w)));
    }
    for e in d["en"].as_array().expect("en") {
        let s = e[0].as_str().unwrap_or("");
        diff.check("enTokens", s, &e[1], &json!(en_tokens(s)));
    }
    let is_en: String = d["isEnS"].as_array().expect("isEnS").iter().map(|s| if is_english(s.as_str().unwrap_or("")) { '1' } else { '0' }).collect();
    diff.check("isEnglish", "fixture sentences", &d["isEn"], &json!(is_en));
    for (key, q, f) in [("ar", &qa, &fa), ("eng", &qe, &fe)] {
        for e in d[key].as_array().expect("windows") {
            let w = words(&e["w"]);
            let nf = e["nf"].as_u64().unwrap_or(0) as usize;
            let o = if e["o"].as_i64() == Some(1) { Some(&NEAR) } else { None };
            let s = e["w"].as_str().unwrap_or("");
            diff.check("QuoteIndex.query", s, &e["q"], &json!(q.query(&w)));
            diff.check("FuzzyQuoteIndex.query", s, &e["f"], &json!(f.query(&w, nf, prefer(&e["p"]), o)));
        }
    }
    for e in d["sim"].as_array().expect("sim") {
        let w = words(&e["w"]);
        let at = &e["at"];
        let (b, c, v) = (at[0].as_i64().unwrap_or(0), at[1].as_i64().unwrap_or(0), at[2].as_i64().unwrap_or(0));
        let idf = |x: &str| fa.idf(x).min(6.0);
        let s = e["w"].as_str().unwrap_or("");
        diff.check("verseSimilarity", s, &e["a"], &json!(verse_similarity(&w, ar.verse(b, c, v).unwrap_or(""), Some(&idf))));
        let nx = ar.next(b as u8, c, v);
        let got = nx.map(|n| verse_similarity(&w, ar.verse(n.book as i64, n.chapter, n.verse).unwrap_or(""), Some(&idf)));
        diff.check("verseSimilarity next", s, &e["b"], &json!(got));
        diff.check("verseSimilarity (no idf)", s, &e["c"], &json!(verse_similarity(&w, ar.verse(b, c, v).unwrap_or(""), None)));
    }
    // the forgiving search over the video titles
    let songs: Value = serde_json::from_str(&std::fs::read_to_string(data("songs.json")).expect("songs.json")).expect("songs.json is JSON");
    let titles: Vec<String> = songs["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .flat_map(|s| s["videos"].as_array().cloned().unwrap_or_default())
        .map(|v| v[1].as_str().unwrap_or("").to_string())
        .collect();
    let mut fs = FuzzyQuoteIndex::new(Tokenizer::Arabic);
    fs.build_from(titles.iter().enumerate().map(|(i, t)| (i as i64, 0, 0, t.as_str())));
    for e in d["search"].as_array().expect("search") {
        let o = &e["o"];
        let n = |k: &str| o[k].as_u64().map(|x| x as usize);
        let opts = SearchOpts {
            limit: n("limit"),
            need: n("need"),
            need_ratio: o["needRatio"].as_f64(),
            all_up_to: n("allUpTo"),
            typing: o["typing"].as_bool(),
            pool: n("pool"),
        };
        let s = e["s"].as_str().unwrap_or("");
        let got: Vec<Value> = fs.search(s, &opts).iter().map(|r| json!([r.at, r.matched, r.of, r.sim, r.order])).collect();
        diff.check("search", s, &e["r"], &json!(got));
    }
    eprintln!("indexes: {} checks, {} differ", diff.checks, diff.bad);
    assert!(diff.checks > 7000);
    assert_eq!(diff.bad, 0);
}

#[test]
fn phrases_same_as_js() {
    let d = dump("js_phrases.json");
    let ar = bible("ar_vandyke.json");
    let lists: Vec<Phrases> = d["lists"].as_array().expect("lists").iter().map(|l| Phrases::new(l, Some(&ar))).collect();
    let mut diff = Diff::default();
    for (p, items) in lists.iter().zip(d["items"].as_array().expect("items")) {
        let got: Vec<Value> = p
            .items
            .iter()
            .map(|it| json!({ "en": it.en, "head": it.head, "tail": it.tail, "need": it.need, "action": it.action, "ref": it.reference, "text": it.text }))
            .collect();
        diff.check("Phrases items", "", items, &json!(got));
    }
    for e in d["scans"].as_array().expect("scans") {
        let p = &lists[e["l"].as_u64().unwrap_or(0) as usize];
        let w = words(&e["w"]);
        let index_of = |it: &std::sync::Arc<PhraseItem>| p.items.iter().position(|x| std::sync::Arc::ptr_eq(x, it)).map_or(-1, |i| i as i64);
        let on = e["on"].as_object().map(|o| PhraseOn {
            it: p.items[o["it"].as_u64().unwrap_or(0) as usize].clone(),
            done: o["done"].as_u64().unwrap_or(0) as usize,
        });
        let r = p.scan(&w, e["en"].as_bool().unwrap_or(false), on.as_ref(), e["from"].as_u64().unwrap_or(0) as usize);
        let got = json!({
            "keep": r.keep.iter().map(|&k| if k { '1' } else { '0' }).collect::<String>(),
            "hits": r.hits.iter().map(index_of).collect::<Vec<_>>(),
            "cont": r.cont.as_ref().map(|c| json!({ "it": index_of(&c.it), "done": c.done })),
        });
        let js = json!({ "keep": e["keep"], "hits": e["hits"], "cont": e["cont"] });
        diff.check("Phrases.scan", e["w"].as_str().unwrap_or(""), &js, &got);
    }
    eprintln!("phrases: {} checks, {} differ", diff.checks, diff.bad);
    assert!(diff.checks > 500);
    assert_eq!(diff.bad, 0);
}
