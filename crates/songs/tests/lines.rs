//! Stage 3, SongLines. Its index (the old FuzzyQuoteIndex, aca-quotes' work) answers from what the JS index answered the
//! JS SongLines (tests/js/dump_lines.js): the old tests' checks, one for one, and made-up singing compared call for call.
mod common;
use aca_songs::{QueryOpts, SearchOpts, SlideHit, SlideIndex, SlideMatch, SongLines};
use common::{Diff, load, s, strs};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;

/// An index that answers from a record of the JS index's answers; what it was not asked in the JS is noted as missing.
struct Recorded {
    n: usize,
    ready: bool,
    ids: Vec<[i64; 3]>,
    toks: HashMap<usize, Vec<String>>,
    idf: HashMap<String, f64>,
    post: HashMap<String, Option<Vec<u32>>>,
    query: HashMap<String, Option<SlideMatch>>,
    search: HashMap<String, Vec<SlideHit>>,
    missing: RefCell<Vec<String>>,
}
fn qkey(words: &[String], new_from: usize, o: &QueryOpts) -> String {
    format!("{words:?} {new_from} {:?} {:?}", o.min_words, o.min_fresh)
}
fn skey(text: &str, o: &SearchOpts) -> String {
    format!("{text:?} {o:?}")
}
fn num<T: TryFrom<u64>>(v: &Value) -> Option<T> {
    v.as_u64().and_then(|x| T::try_from(x).ok())
}
impl Recorded {
    fn from(d: &Value) -> Recorded {
        let mut ids = Vec::new();
        for r in d["runs"].as_array().expect("runs") {
            let (b, c, k) = (r[0].as_i64().expect("b"), r[1].as_i64().expect("c"), r[2].as_i64().expect("k"));
            ids.extend((0..k).map(|i| [b, c + i, 0]));
        }
        let toks = d["toks"].as_object().expect("toks").iter().map(|(k, v)| (k.parse().expect("id"), strs(v))).collect();
        let idf = d["idf"].as_object().expect("idf").iter().map(|(k, v)| (k.clone(), v.as_f64().expect("idf"))).collect();
        let post = d["post"]
            .as_object()
            .expect("post")
            .iter()
            .map(|(k, v)| {
                let p = match v {
                    Value::Array(a) => Some(a.iter().map(|x| num::<u32>(x).expect("item")).collect()),
                    Value::Object(o) => Some(vec![0; num::<usize>(&o["len"]).expect("len")]),
                    _ => None,
                };
                (k.clone(), p)
            })
            .collect();
        let mut query = HashMap::new();
        for e in d["query"].as_array().expect("query") {
            let k: Value = serde_json::from_str(s(&e[0])).expect("key");
            let o = QueryOpts { min_words: num(&k[2]), min_fresh: k[3].as_i64(), min_score: None };
            let r = (!e[1].is_null()).then(|| SlideMatch {
                book: e[1]["book"].as_i64().expect("book"),
                chapter: e[1]["chapter"].as_i64().expect("chapter"),
                hits: e[1]["hits"].as_i64().expect("hits"),
                block: e[1]["block"].as_i64(),
                block_w: e[1]["blockW"].as_f64(),
                w0: e[1]["w0"].as_i64(),
            });
            query.insert(qkey(&strs(&k[0]), num(&k[1]).expect("from"), &o), r);
        }
        let mut search = HashMap::new();
        for e in d["search"].as_array().expect("search") {
            let k: Value = serde_json::from_str(s(&e[0])).expect("key");
            let o = &k[1];
            let so = SearchOpts {
                limit: num(&o["limit"]),
                need: num(&o["need"]),
                need_ratio: o["needRatio"].as_f64(),
                all_up_to: num(&o["allUpTo"]),
                typing: o["typing"].as_bool(),
                pool: num(&o["pool"]),
            };
            let r = e[1]
                .as_array()
                .expect("hits")
                .iter()
                .map(|x| SlideHit {
                    id: [x["id"][0].as_i64().expect("id"), x["id"][1].as_i64().expect("id"), x["id"][2].as_i64().unwrap_or(0)],
                    matched: num(&x["matched"]).expect("matched"),
                    of: num(&x["of"]).expect("of"),
                    sim: x["sim"].as_f64().expect("sim"),
                    order: x["order"].as_f64().expect("order"),
                })
                .collect();
            search.insert(skey(s(&k[0]), &so), r);
        }
        Recorded {
            n: num(&d["n"]).expect("n"),
            ready: d["ready"].as_bool().unwrap_or(true),
            ids,
            toks,
            idf,
            post,
            query,
            search,
            missing: RefCell::new(Vec::new()),
        }
    }
    fn miss(&self, what: String) {
        self.missing.borrow_mut().push(what);
    }
}
impl SlideIndex for Recorded {
    fn ready(&self) -> bool {
        self.ready
    }
    fn n(&self) -> usize {
        self.n
    }
    fn ids(&self) -> &[[i64; 3]] {
        &self.ids
    }
    fn toks(&self, id: usize) -> Vec<&str> {
        match self.toks.get(&id) {
            Some(t) => t.iter().map(String::as_str).collect(),
            None => {
                self.miss(format!("toks {id}"));
                Vec::new()
            }
        }
    }
    fn idf(&self, t: &str) -> f64 {
        self.idf.get(t).copied().unwrap_or_else(|| {
            self.miss(format!("idf {t}"));
            f64::NAN
        })
    }
    fn post(&self, t: &str) -> Option<&[u32]> {
        match self.post.get(t) {
            Some(p) => p.as_deref(),
            None => {
                self.miss(format!("post {t}"));
                None
            }
        }
    }
    fn query(&self, words: &[String], new_from: usize, o: &QueryOpts) -> Option<SlideMatch> {
        let k = qkey(words, new_from, o);
        self.query.get(&k).cloned().unwrap_or_else(|| {
            self.miss(format!("query {k}"));
            None
        })
    }
    fn search(&self, text: &str, o: &SearchOpts) -> Option<Vec<SlideHit>> {
        let k = skey(text, o);
        Some(self.search.get(&k).cloned().unwrap_or_else(|| {
            self.miss(format!("search {k}"));
            Vec::new()
        }))
    }
}
fn assert_complete(ix: &Recorded) {
    let m = ix.missing.borrow();
    assert!(m.is_empty(), "asked the index what the JS did not ask ({}): {:?}", m.len(), &m[..m.len().min(5)]);
}

#[test]
fn song_lines_match_the_js() {
    let d = load("lines_diff.json");
    let ix = Recorded::from(&d["index"]);
    let titles = strs(&d["titles"]);
    let mut diff = Diff::new("SongLines");
    for steps in d["scen"].as_array().expect("scen") {
        let mut sl = SongLines::new(&ix, &titles, None);
        for st in steps.as_array().expect("steps") {
            let f = |i: usize| st[i].as_f64().expect("now");
            let (what, got, want) = match s(&st[0]) {
                "named" => ("named", json!(sl.named(&strs(&st[1]), st[2].as_bool().unwrap_or(false))), &st[3]),
                "partial" => ("partial", json!(sl.partial(s(&st[1]), f(2))), &st[3]),
                "heard" => ("heard", json!(sl.heard(s(&st[1]), f(2), st[3].as_bool().unwrap_or(false))), &st[4]),
                "searched" => ("searched", json!(sl.searched(f(1))), &st[2]),
                "title" => ("title", json!(sl.title(s(&st[1]))), &st[2]),
                "evidence" => ("evidence", json!(sl.evidence(s(&st[1]), f(2))), &st[3]),
                "follow" => ("follow", json!(sl.follow(s(&st[1]), f(2), st[3].as_i64().expect("si"))), &st[4]),
                _ => {
                    sl.reset();
                    continue;
                }
            };
            diff.check(format!("{what} {}", st[1]), &got, want);
        }
    }
    diff.done();
    assert_complete(&ix);
    assert_eq!(diff.bad, 0, "outputs differ from the JS");
}

// ---- the old tests' checks (engine.test.js: song lines with Tasbe7na's songs; hymns named by a line; sentences together)
#[test]
fn old_song_line_checks() {
    let d = load("lines_checks.json");
    let titles = strs(&d["titles"]);
    let ix = Recorded::from(&d["lyrics"]);
    let lines = || SongLines::new(&ix, &titles, None);
    let title = |h: Option<aca_songs::SongHit>| h.and_then(|h| titles.get(h.song as usize).cloned());
    let t = |x: &str| Some(x.to_string());
    // 29 Nov, the family's test: a line of «أدنو إليك», four words; «تكفيني نعمتك» sung in three pieces
    let mut sl = lines();
    assert_eq!(title(sl.heard("حبيبي سباني بحبه سباني", 1000.0, false)), t("أدنو إليك"), "a four-word line");
    let mut sl = lines();
    let a = sl.heard("تكفيني نعمتك.", 1000.0, false);
    let b = sl.heard("لأن قوتك.", 3000.0, false);
    assert_eq!((a, b.as_ref().and_then(|b| b.window), title(b)), (None, Some(true), t("تكفيني نعمتك")), "a line in pieces, a pause between");
    let mut sl = lines();
    sl.heard("تكفيني نعمتك.", 1000.0, false);
    assert_eq!(sl.heard("لأن قوتك.", 30000.0, false), None, "… not when the pieces are more than 20 s apart");
    let mut sl = lines();
    sl.heard("تكفيني نعمتك.", 1000.0, true);
    assert_eq!(sl.heard("لأن قوتك.", 3000.0, false), None, "… nor after a verse was found in the first");
    let mut sl = lines();
    let talk = [sl.heard("كان قبل كده الشهد فوق هنا", 1000.0, false), sl.heard("خليته في السطر هنا فكده", 3000.0, false), sl.heard("يبقى مكانه أكبر", 5000.0, false)];
    assert!(talk.iter().all(Option::is_none), "talk: four everyday words of a line are not a song");
    // a hymn announced by its title or a line of it
    let mut sl = lines();
    let nm = |sl: &mut SongLines<&Recorded>, x: &str, strong: bool| {
        let w: Vec<String> = aca_text::normalize(x).split(' ').map(String::from).collect();
        title(sl.named(&w, strong))
    };
    assert_eq!(nm(&mut sl, "حبيبي سباني بحبك سباني", true), t("أدنو إليك"), "named by a line, misheard");
    assert_eq!(nm(&mut sl, "ادنو اليك ارتاح", true), t("أدنو إليك"), "named by its title, a word more");
    assert_eq!(nm(&mut sl, "اا تكفيني نعمتك", true), t("تكفيني نعمتك"), "named: «تكفيني نعمتك» after «آآ»");
    assert_eq!(nm(&mut sl, "انا اكتر واحد محتاج لك", true), t("انا اكتر واحد محتاجلك"), "named: the longer title");
    assert_eq!(nm(&mut sl, "طب اجيب لك حاجه قديمه شويه", false), None, "talk after «موقع تسبيح»: no song");
    assert_ne!(nm(&mut sl, "قدوس قدوس قدوس حصوت الملايكه", true), t("قدوس قدوس"), "not a song that only begins alike");
    // 2 Dec: two lines sung as one sentence; a title heard a little differently
    let mut sl = lines();
    assert_eq!(title(sl.heard("يعني حس دوي مطر في أرضنا. حس دوي مطر يغمرنا.", 1000.0, false)), t("حس دوي مطر"), "two lines in one sentence");
    assert_eq!(nm(&mut sl, "وص البحر الهايش", true), t("وسط البحر الهايج"), "a title heard a little differently");
    assert_eq!(nm(&mut sl, "وصف البحر الهايش", true), t("وسط البحر الهايج"), "… «وصف البحر الهايش» too");
    assert_eq!(nm(&mut sl, "وص البحر الهايش", false), None, "… only when it was asked for as a hymn");
    assert_eq!(nm(&mut sl, "تيجي علينا", true), None, "talk after «ترنيمة» is no song");
    // 6 Dec: words still being said (partial)
    let mut sl = lines();
    let pa = [sl.partial("حس دوي مطر في أرضنا حس", 1000.0), sl.partial("حس دوي مطر في أرضنا حس دوي مط", 1700.0)];
    assert_eq!((pa[0].clone(), title(pa[1].clone())), (None, t("حس دوي مطر")), "words still being sung: found twice");
    let mut sl = lines();
    assert!(sl.partial("حس دوي مطر في أرضنا حس", 1000.0).is_none() && sl.partial("حس دوي مطر في أرضنا حس دوي مط", 1200.0).is_none(), "… not looked at twice in half a second");
    let mut sl = lines();
    let talk = ["كان قبل كده الشهد فوق", "كان قبل كده الشهد فوق هنا خليته في", "كان قبل كده الشهد فوق هنا خليته في السطر هنا فكده يبقى"];
    assert!(talk.iter().enumerate().all(|(i, x)| sl.partial(x, 1000.0 + i as f64 * 700.0).is_none()), "… talk makes none");
    // 6 Dec, Google in songs: a title sung, and a song heard a few words at a time (evidence)
    let sl = lines();
    assert_eq!((title(sl.title("يغفر ذنبي.")), sl.title("يغفر ذنبي يا رب"), sl.title("ذنبي")), (t("يغفر ذنبي"), None, None), "a sentence that is a title");
    let mut sl = lines();
    let g: Vec<Option<String>> =
        [("يا غالي", 25000.0), ("انا قبل عيني", 33000.0), ("حققي لي امالي", 38000.0), ("يا غالي على قلبي العالي", 46000.0)].iter().map(|(x, ms)| title(sl.evidence(x, *ms))).collect();
    assert_eq!(g, [None, None, None, t("يا يسوع يا غالي")], "«يا يسوع يا غالي» as Google heard it");
    let mut sl = lines();
    let talk = ["كان قبل كده الشهد فوق هنا", "خليته في السطر هنا فكده", "يبقى مكانه أكبر", "وأنا كان عندي لسه الكلام ده عشر سنين", "فين السلامة"];
    assert!(talk.iter().enumerate().all(|(i, x)| sl.evidence(x, 1000.0 + i as f64 * 4000.0).is_none()), "… talk makes none");
    // 4 Dec: with a song's words up, the slides of that song first, and the line just sung (follow)
    let up = |id: &str| d["ups"][id].as_i64().expect("song");
    let fol = |sl: &mut SongLines<&Recorded>, si: i64, x: &str, ms: f64| {
        sl.follow(x, ms, si).first().map(|f| format!("src {}{}", f.src, if f.mv { ", move" } else { "" }))
    };
    let mut sl = lines();
    let az = up("5629"); // «سوف ينتهي العذاب»
    if az >= 0 {
        assert_eq!([fol(&mut sl, az, "نعبر وادي الدموع.", 1000.0), fol(&mut sl, az, "وهناك في السحاب سيلاقينا يسوع.", 8000.0)], [t("src 0, move"), t("src 0, move")], "its chorus");
        assert_eq!(fol(&mut sl, az, "يفتح سفر الحياة في.", 13000.0), t("src 2, move"), "its second verse");
        assert_eq!(fol(&mut sl, az, "اسمي مكتوب هناك.", 21000.0), t("src 2"), "«اسمي مكتوب هناك» is a line of it");
    }
    let mut sl = lines();
    let mt = up("420"); // «انا مطمن وانا وياه»
    if mt >= 0 {
        assert_eq!(fol(&mut sl, mt, "آه، أمشي فخر وأنا ماشي معاك.", 1000.0), t("src 0, move"), "the verse");
        assert!(sl.follow("أصل أبويا.", 9000.0, mt).iter().all(|f| !f.mv), "«أصل أبويا» is in the verse and the chorus");
        assert_eq!(fol(&mut sl, mt, "هو صنعني وهو فداني.", 14000.0), t("src 1, move"), "the chorus");
        assert_eq!(fol(&mut sl, mt, "أنت الراحة لكل جريء.", 60000.0), t("src 3, move"), "the third verse");
    }
    let mut sl = lines();
    let kt = up("545"); // «كتر أغانيك», left up while Isaiah 43 is read
    if kt >= 0 {
        let talk = ["لأنه هكذا قال الرب إلهك.", "خالقك وجابلك من الرحم. قدوس إسرائيل مخلصك.", "لا تخف لأني فديتك.", "دعوتك باسمك أنت لي.",
            "إذا اكتست في المياه فأنا معك، وفي الأنهار فلا تغمرك.", "إشعياء 6 من 1 إلى 8.", "العدد التالت."];
        let moves: Vec<bool> = talk.iter().enumerate().map(|(i, x)| sl.follow(x, 1000.0 + i as f64 * 5000.0, kt).iter().any(|f| f.mv)).collect();
        assert!(moves.iter().all(|m| !m), "a song left up while a reading goes on: the screen stays");
    }
    assert_complete(&ix);
    // ---- hymns named by a line inside the song, «محلى» for «ما أحلى» (8 Dec)
    let ix6 = Recorded::from(&d["small6"]);
    let mut sl = SongLines::new(&ix6, &["اضاءت علينا", "اضاءت علينا 2", "حضني", "مديون", "ما أحلى الإخوة", "الرب راعي"], None);
    let mut named = |h: &str| {
        let w: Vec<String> = aca_text::normalize(h).split(' ').map(String::from).collect();
        sl.named(&w, true).map_or(-1, |r| r.song)
    };
    assert_eq!(named("محلى الإخوة متجمعين"), 4, "hymn named «محلى الإخوة متجمعين» (8 Dec)");
    assert_eq!(named("يا أبانا حمدًا ليك"), 1, "hymn named «يا أبانا حمدًا ليك», a line inside the song");
    assert_complete(&ix6);
    // ---- a song's short sentences put together and looked for as the search boxes do (10 Dec)
    let ix5 = Recorded::from(&d["small5"]);
    let sung = |said: &[(&str, f64)]| {
        let mut sl = SongLines::new(&ix5, &["أشكرك على ظروفي", "ها نخاف من إيه", "يا ملك الملوك", "انت حياتي"], None);
        let (mut t, mut r) = (1e6, None);
        for (x, gap) in said {
            t += gap * 1000.0;
            sl.heard(x, t, false);
            r = sl.searched(t);
        }
        r.map_or(-1, |r| r.song)
    };
    assert_eq!(sung(&[("ربي وسيب", 0.0), ("يا مكفيني بخيرك. وحدك ما ليش غيرك.", 5.0)]), 0, "sentences together (10 Dec)");
    assert_eq!(sung(&[("يا مكفيني بخيرق", 0.0), ("وحدق ما ليش غيرق وبحكمتك", 4.0)]), 0, "letters heard differently");
    assert_eq!(sung(&[("يا مكفيني بخيرك وحدك ما ليش غيرك", 0.0)]), -1, "one sentence alone is not enough");
    assert_eq!(sung(&[("يا مكفيني بخيرك", 0.0), ("وحدك ما ليش", 16.0)]), -1, "more than 15 s apart");
    assert_eq!(sung(&[("النهارده هنتكلم عن الصلاه", 0.0), ("وازاي نصلي كل يوم في البيت", 5.0)]), -1, "talk");
    assert_complete(&ix5);
}
