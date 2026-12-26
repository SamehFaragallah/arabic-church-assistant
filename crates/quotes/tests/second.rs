//! The second look (`SecondLook`) against what the version it was tried out in gives (tests/data/second_look.json: 160 made-up looks,
//! verses with words left out, changed and moved, among everyday words), what it costs, and its data.
mod common;
use aca_quotes::{Held, Place, SecondLook};
use common::bible;
use serde_json::Value;
use std::sync::LazyLock;
use std::time::Instant;

static LOOK: LazyLock<SecondLook> = LazyLock::new(|| SecondLook::new(&bible("ar_vandyke.json")));

fn at(v: &Value) -> (i64, i64, i64) {
    let n = |i: usize| v[i].as_i64().unwrap_or(0);
    (n(0), n(1), n(2))
}

#[test]
fn same_as_where_it_was_tried_out() {
    let list: Vec<Value> = serde_json::from_str(include_str!("data/second_look.json")).expect("the looks");
    let near = |a: f64, b: &Value, by: f64| (a - b.as_f64().unwrap_or(f64::NAN)).abs() <= by;
    for x in &list {
        let text = x["text"].as_str().unwrap_or("");
        let l = LOOK.look(text);
        let b = LOOK.best(&l).expect("a verse");
        assert_eq!((b.book, b.chapter, b.verse), at(&x["best"]), "{text}");
        assert_eq!(b.shared, x["shared"].as_i64().unwrap_or(-1), "{text}");
        assert!(near(b.sure, &x["sure"], 0.002), "{} for {}: {text}", b.sure, x["sure"]);
        let of = at(&x["of"]);
        let p = LOOK.place(&l, of.0, of.1, of.2).expect("its place");
        assert_eq!(p.rank as i64, x["rank"].as_i64().unwrap_or(-1), "{text}");
        assert!(near(p.gap, &x["gap"], 0.01) && near(p.score, &x["score"], 0.01) && near(p.words, &x["words"], 0.01), "{p:?} for {x}");
        let a = LOOK.among(&l, of.1, of.2).expect("one of them");
        assert_eq!((a.book, a.chapter, a.verse), at(&x["among"]), "{text}");
        assert!(near(a.sure, &x["among_sure"], 0.002), "{} for {}: {text}", a.sure, x["among_sure"]);
    }
    assert_eq!(list.len(), 160);
}

#[test]
fn a_verse_with_its_words_in_another_order() {
    // Isaiah 41:13, its end first and a word in between
    let l = LOOK.look("لا تخف يعني القائل لك أنا الرب إلهك الممسك بيمينك");
    let b = LOOK.best(&l).expect("a verse");
    assert_eq!((b.book, b.chapter, b.verse), (23, 41, 13));
    assert!(b.sure > 0.9, "{b:?}");
    // everyday talk
    let l = LOOK.look("يعني إحنا النهارده هنروح البيت ونقعد مع بعض شوية وبعدين نرجع تاني");
    let b = LOOK.best(&l).expect("a verse");
    assert!(b.sure < 0.3, "{b:?}");
}

#[test]
fn a_place_with_no_book() {
    // one book alone has a chapter 118
    let a = LOOK.among(&LOOK.look("هناخد من عدد واحد"), 118, 1).expect("a psalm");
    assert_eq!((a.book, a.sure), (19, 1.0));
    // «32:5» and a few of its words: Psalm 32:5, not one of the nine other books that have it
    let a = LOOK.among(&LOOK.look("داود بيقول أعترف لك بخطيتي ولا أكتم إثمي"), 32, 5).expect("a verse");
    assert_eq!((a.book, a.chapter, a.verse), (19, 32, 5));
    assert!(a.sure > 0.8, "{a:?}");
    assert!(LOOK.among(&LOOK.look("كلام"), 151, 1).is_none());
}

#[test]
fn doubtful_cards() {
    // four words of a verse, some heard differently, three in a row: with the verse far down the list, and at its top
    let h = Held { hits: 4, coverage: 0.2, fresh: 4, block: 3, block_w: 14.5, weight: 17.0, fuzzy: true, live: true, intro: false, whole: false };
    assert!(h.doubtful(Place { rank: 300, gap: 6.0, score: 2.0, words: 5.0 }));
    assert!(!h.doubtful(Place { rank: 1, gap: 0.0, score: 12.0, words: 25.0 }));
}

#[test]
fn what_it_costs() {
    let bible = bible("ar_vandyke.json");
    let t = Instant::now();
    let s = SecondLook::new(&bible);
    let built = t.elapsed();
    let list: Vec<Value> = serde_json::from_str(include_str!("data/second_look.json")).expect("the looks");
    let texts: Vec<&str> = list.iter().filter_map(|x| x["text"].as_str()).collect();
    let t = Instant::now();
    let mut n = 0;
    for _ in 0..5 {
        for x in &texts {
            let l = s.look(x);
            n += usize::from(s.best(&l).is_some());
        }
    }
    let one = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
    eprintln!("built in {built:.0?}, {:.1} MB; a look {one:.3} ms", s.heap_bytes() as f64 / 1e6);
    assert!(s.heap_bytes() < 8_000_000);
}
