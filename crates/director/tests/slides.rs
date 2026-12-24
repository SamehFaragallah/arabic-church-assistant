//! Stage 2: `Slides` (aca-songs' SlideIndex over aca-quotes' FuzzyQuoteIndex, built over the songs' slides as the console
//! builds it) against the old JS index over the same slides (tests/js/dump.js, 1 in 12 of Tasbe7na's songs): the whole
//! index (its size, ids, every slide's words, the idf of every word, postings), and every question the JS SongLines
//! asked its index over the services of the differential test (query, search), with the JS index's answer. SongLines
//! itself running over `Slides` is compared call for call in tests/sequences.rs.
mod common;
use aca_songs::{QueryOpts, SearchOpts, SlideIndex};
use common::{SONGS, gz, same};
use serde_json::{Value, json};

#[derive(Default)]
struct Diff {
    checks: usize,
    bad: usize,
}
impl Diff {
    fn check(&mut self, what: &str, js: &Value, rust: &Value) {
        self.checks += 1;
        if !same(js, rust) {
            self.bad += 1;
            if self.bad <= 12 {
                eprintln!("DIFF {what}\n  js:   {js}\n  rust: {rust}");
            }
        }
    }
}
fn strs(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(|x| x.as_str().unwrap_or("").to_string()).collect()
}
fn num<T: TryFrom<u64>>(v: &Value) -> Option<T> {
    v.as_u64().and_then(|x| T::try_from(x).ok())
}

#[test]
fn slides_same_as_js() {
    let s = &SONGS.slides;
    let j = gz("slides.json.gz");
    let mut d = Diff::default();
    // the whole index
    d.check("N", &j["n"], &json!(s.n()));
    d.check("size", &j["size"], &json!(s.0.size()));
    d.check("ready", &j["ready"], &json!(s.ready()));
    let mut ids = Vec::new();
    for r in j["ids"].as_array().expect("ids") {
        let (b, c, k) = (r[0].as_i64().unwrap_or(0), r[1].as_i64().unwrap_or(0), r[2].as_i64().unwrap_or(0));
        ids.extend((0..k).map(|i| [b, c + i, 0]));
    }
    d.check("ids", &json!(ids), &json!(s.ids()));
    let toks = j["toks"].as_array().expect("toks");
    for (i, t) in toks.iter().enumerate() {
        d.check(&format!("toks[{i}]"), t, &json!(s.toks(i)));
    }
    let idf = j["idf"].as_array().expect("idf");
    for e in idf {
        let t = e[0].as_str().unwrap_or("");
        d.check(&format!("idf({t})"), &e[1], &json!(s.idf(t)));
    }
    let post = j["post"].as_array().expect("post");
    for e in post {
        let t = e[0].as_str().unwrap_or("");
        d.check(&format!("post({t})"), &e[1], &json!(s.post(t)));
    }
    // what SongLines asked
    let (mut prefer, mut nq, mut ns) = (0, 0, 0);
    for e in j["query"].as_array().expect("query") {
        let k: Value = serde_json::from_str(e[0].as_str().unwrap_or("")).expect("a key");
        if k[5] != json!(true) {
            prefer += 1;
            continue;
        }
        nq += 1;
        let o = QueryOpts { min_words: num(&k[2]), min_fresh: k[3].as_i64(), min_score: k[4].as_f64() };
        let r = s
            .query(&strs(&k[0]), num(&k[1]).unwrap_or(0), &o)
            .map_or(Value::Null, |m| json!([m.book, m.chapter, m.hits, m.block, m.block_w, m.w0]));
        d.check(&format!("query {}", e[0]), &e[1], &r);
    }
    for e in j["search"].as_array().expect("search") {
        let k: Value = serde_json::from_str(e[0].as_str().unwrap_or("")).expect("a key");
        let o = &k[1];
        let so = SearchOpts {
            limit: num(&o["limit"]),
            need: num(&o["need"]),
            need_ratio: o["needRatio"].as_f64(),
            all_up_to: num(&o["allUpTo"]),
            typing: o["typing"].as_bool(),
            pool: num(&o["pool"]),
        };
        ns += 1;
        let r: Vec<Value> = s
            .search(k[0].as_str().unwrap_or(""), &so)
            .unwrap_or_default()
            .iter()
            .map(|h| json!([h.id, h.matched, h.of, h.sim, h.order]))
            .collect();
        d.check(&format!("search {}", e[0]), &e[1], &json!(r));
    }
    eprintln!(
        "slides: {} slides, {} words' idf, {} postings, {} queries and {} searches SongLines asked ({} with a preferred chapter, left out): {} checks, {} differ",
        toks.len(),
        idf.len(),
        post.len(),
        nq,
        ns,
        prefer,
        d.checks,
        d.bad
    );
    assert!(nq > 0 && toks.len() > 1000);
    assert_eq!(prefer, 0);
    assert_eq!(d.bad, 0);
}
