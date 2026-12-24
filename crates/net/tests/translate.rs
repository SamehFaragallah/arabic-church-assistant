//! test/translate.test.js ported: the phone's Translate, the lines on the screen translated together and cut back into
//! lines, against a stand-in for Google's web translator on 127.0.0.1 (answers shaped like Google's), plus what the old
//! test left out: Retry-After, 503, other refusals, a timeout, the gap between requests and the cache kept on disk.
mod common;
use aca_net::translate::{Translator, TranslatorOptions, cut, share};
use common::{Reply, StandIn, TestHost, scratch};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

// Google's answer: the English in pieces ([text, source]), then how the words sound ([null, null, null, roman])
fn answer(en: &[&str], roman: &str) -> Reply {
    let mut parts: Vec<Value> = en.iter().map(|e| json!([e, e])).collect();
    parts.push(json!([null, null, null, roman]));
    Reply::json(&json!([parts]))
}

fn translator(host: &Arc<TestHost>, url: &str, clock: Option<Arc<AtomicU64>>) -> Translator {
    let mut o = TranslatorOptions { url: url.into(), gap_ms: 0, ..Default::default() };
    if let Some(c) = clock {
        o.now = Arc::new(move || c.load(Ordering::SeqCst));
    }
    Translator::new(host.clone(), o)
}

#[test]
fn cut_and_share() {
    assert_eq!(
        cut("[1] You promised [2] You would give me another reality [3] You promised", 3),
        Some(s(&["You promised", "You would give me another reality", "You promised"]))
    );
    // a number missing, or out of order: None
    assert_eq!([cut("[1] a [3] b", 2), cut("[2] a [1] b", 2), cut("Before it [1] b [2] c", 2)], [None, None, None]);
    // a comma put after a number goes with the line before
    assert_eq!(
        cut("[1] I will overcome my weakness [2], my illness, and my fear", 2),
        Some(s(&["I will overcome my weakness", "my illness, and my fear"]))
    );
    // the numbers lost, the English shared out by the length of the lines, at a comma or before "who"
    assert_eq!(
        share("By declaring my faith, I see my God who has authority", &s(&["باعلن إيماني شايف إلهي", "ليه السلطان"]), false),
        Some(s(&["By declaring my faith, I see my God", "who has authority"]))
    );
    assert_eq!(
        share("I will overcome my weakness, my illness and my fear with my faith", &s(&["أنا هاغلب ضعفي", "ومرضي وخوفي بإيماني"]), false),
        Some(s(&["I will overcome my weakness,", "my illness and my fear with my faith"]))
    );
    // how the words sound, word for word
    assert_eq!(
        share("baelin 'iimani shayif 'iilahi lih alsultan", &s(&["باعلن إيماني شايف إلهي", "ليه السلطان"]), true),
        Some(s(&["baelin 'iimani shayif 'iilahi", "lih alsultan"]))
    );
    // «【2】» and a zero-width space kept by the translator
    assert_eq!(cut("[1] Praise to the Lord, exalt me \u{200b}【2】 And joy", 2), Some(s(&["Praise to the Lord, exalt me", "And joy"])));
}

type ReplyFn = Box<dyn Fn(&str) -> Reply + Send + Sync>;

#[test]
fn together_numbered_kept_and_shared() {
    let reply: Arc<Mutex<ReplyFn>> = Arc::new(Mutex::new(Box::new(|_| Reply::status(500, ""))));
    let r2 = reply.clone();
    let google = StandIn::start(move |h| (r2.lock().unwrap())(&h.query("q").unwrap_or_default()));
    let asked = || google.hits().iter().map(|h| h.query("q").unwrap_or_default()).collect::<Vec<_>>();
    let host = TestHost::new(&scratch("tr1"));
    let tr = translator(&host, &google.url, None);
    *reply.lock().unwrap() = Box::new(|_| answer(&["[1] You promised ", "[2] You would give me another reality"], "[1] 'iint waeudt [2] 'inak tadini waqie tani"));
    let r = tr.together(&s(&["إنت وعدت", "إنَّك تديني واقع تاني"]), "en", &[]);
    assert_eq!(asked(), s(&["[1] إنت وعدت [2] إنَّك تديني واقع تاني"]), "the screen's lines go together, numbered, in one request");
    let got: Vec<_> = r.iter().map(|x| (x.text.as_str(), x.en.as_str(), x.roman.as_str())).collect();
    assert_eq!(
        got,
        [("إنت وعدت", "You promised", "'iint wa'udt"), ("إنَّك تديني واقع تاني", "You would give me another reality", "'inak tadini waqi' tani")],
        "… and come back a line each, with how they sound"
    );
    let h = &google.hits()[0];
    assert_eq!((h.query("tl").as_deref(), h.query("sl").as_deref(), h.header("user-agent")), (Some("en"), Some("auto"), Some("Mozilla/5.0")));
    assert!(h.url.contains("client=gtx") && h.url.contains("dt=t&dt=rm"));
    let r = tr.together(&s(&["إنت وعدت", "إنَّك تديني واقع تاني"]), "en", &[]);
    assert_eq!((google.count(), r[1].en.as_str()), (1, "You would give me another reality"), "the same screen again: kept, not asked again");
    // … and told as kept, without asking: only what was asked before, in its language
    assert_eq!(tr.kept(&s(&["إنت وعدت", "إنَّك تديني واقع تاني"]), "en"), Some(r));
    assert_eq!((tr.kept(&s(&["إنت وعدت", "إنَّك تديني واقع تاني"]), "es"), tr.kept(&s(&["إنَّك تديني واقع تاني"]), "en")), (None, None));

    // the numbers not kept: the passage's English shared out among the lines, not each line asked again on its own (that
    // lost the meaning: «ليه السلطان», "Why the Sultan?")
    *reply.lock().unwrap() = Box::new(|_| answer(&["You promised. You will make my heart"], "x"));
    let r = tr.together(&s(&["قلبي", "في حتة تاني"]), "en", &[]);
    assert_eq!(google.count(), 2, "the numbers lost: one request");
    assert_eq!(r.iter().map(|x| x.en.as_str()).collect::<Vec<_>>(), ["You promised.", "You will make my heart"], "… the English shared out");

    // the line before, for its meaning: sent first, not given back
    *reply.lock().unwrap() = Box::new(|_| answer(&["[1] By declaring my faith, I see my God ", "[2] Who has the authority"], "[1] baelin 'iimani shayif 'iilahi [2] lih alsultan"));
    let r = tr.together(&s(&["ليه السلطان"]), "en", &s(&["باعلن إيماني شايف إلهي"]));
    assert_eq!(asked()[2], "[1] باعلن إيماني شايف إلهي [2] ليه السلطان", "the line before goes first, numbered with it");
    let got: Vec<_> = r.iter().map(|x| (x.text.as_str(), x.en.as_str(), x.roman.as_str())).collect();
    assert_eq!(got, [("ليه السلطان", "Who has the authority", "lih alsultan")], "… and only the line asked for comes back");

    // lines: one request for the lines not kept, each line's English up to the piece that ends it
    *reply.lock().unwrap() = Box::new(|_| answer(&["One. ", "Two\n", "Three\n"], "wahid\nithnan"));
    let r = tr.lines(&s(&["واحد", "اتنين", "واحد"]), "en");
    assert_eq!(asked()[3], "واحد\nاتنين", "each line once, joined by line ends");
    let got: Vec<_> = r.iter().map(|x| (x.en.as_str(), x.roman.as_str())).collect();
    assert_eq!(got, [("One. Two", "wahid"), ("Three", "ithnan"), ("One. Two", "wahid")]);
    // a language that is not one: English
    let r = tr.lines(&s(&["واحد"]), "english");
    assert_eq!((google.count(), r[0].en.as_str()), (4, "One. Two"));
    assert_eq!(tr.kept(&s(&["واحد"]), "en"), Some(r), "a slide of one line: as the line was kept");

    // kept on disk (5 s after the last change, or as the app closes), and read back by the next start
    tr.flush();
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(host.data.join("translate-cache.json")).unwrap()).unwrap();
    assert_eq!(kept["en|واحد"], json!({ "en": "One. Two", "roman": "wahid" }));
    assert_eq!(kept["en#إنت وعدت\nإنَّك تديني واقع تاني"][0], json!({ "en": "You promised", "roman": "'iint wa'udt" }));
    let tr_again = translator(&host, &google.url, None);
    let r = tr_again.together(&s(&["إنت وعدت", "إنَّك تديني واقع تاني"]), "en", &[]);
    assert_eq!((google.count(), r[0].en.as_str()), (4, "You promised"), "kept across a restart");
    assert!(tr_again.kept(&s(&["إنت وعدت", "إنَّك تديني واقع تاني"]), "en").is_some());
}

#[test]
fn refused_rests_and_recovers() {
    // Google refusing ("too many requests"): left alone for a minute, then 2…; nothing asked meanwhile (5 Dec, the church
    // laptop: each refusal was asked again at once, and the phone's Live tab asked every second)
    let clock = Arc::new(AtomicU64::new(1_000_000_000_000));
    let status = Arc::new(AtomicU16::new(429));
    let st = status.clone();
    let google = StandIn::start(move |_| match st.load(Ordering::SeqCst) {
        200 => answer(&["[1] One ", "[2] Two"], "[1] wahid [2] ithnan"),
        n => Reply::status(n, "null"),
    });
    let host = TestHost::new(&scratch("tr2"));
    let tr2 = translator(&host, &google.url, Some(clock.clone()));
    let r = tr2.together(&s(&["واحد", "اتنين"]), "en", &[]);
    assert_eq!(google.count(), 1, "refused: one request, not again for each line");
    let wait = "Google Translate asked us to wait (too many requests)";
    let got: Vec<_> = r.iter().map(|x| (x.en.as_str(), x.error.as_deref(), x.retry_in)).collect();
    assert_eq!(got, [("", Some(wait), Some(60000)), ("", Some(wait), Some(60000))], "… the lines say so, and in how long it asks again");
    let log = host.logged().join("\n");
    assert!(log.contains("refused (429) after 1 requests in 10 minutes and 1 in the hour: not asked again for 1 min"), "{log}");
    clock.fetch_add(30_000, Ordering::SeqCst);
    let r = tr2.lines(&s(&["واحد"]), "en");
    assert_eq!((google.count(), r[0].retry_in), (1, Some(30000)), "half a minute later: not asked, 30 s to go");
    clock.fetch_add(31_000, Ordering::SeqCst);
    let r = tr2.lines(&s(&["واحد"]), "en");
    assert_eq!((google.count(), r[0].retry_in), (2, Some(120000)), "a minute later: asked again, refused again: 2 minutes");
    clock.fetch_add(121_000, Ordering::SeqCst);
    status.store(200, Ordering::SeqCst);
    let r = tr2.together(&s(&["واحد", "اتنين"]), "en", &[]);
    assert_eq!((google.count(), r.iter().map(|x| x.en.as_str()).collect::<Vec<_>>()), (3, vec!["One", "Two"]), "then answered");
    // answered: the rest starts again at a minute; 503 is a refusal too
    status.store(503, Ordering::SeqCst);
    let r = tr2.lines(&s(&["تلاتة"]), "en");
    assert_eq!(r[0].retry_in, Some(60000), "after an answer, a refusal rests a minute again");
    // a Retry-After longer than the rest is kept to
    let google2 = StandIn::start(|_| Reply::status(429, "").header("Retry-After", "300"));
    let tr5 = translator(&TestHost::new(&scratch("tr5")), &google2.url, Some(clock.clone()));
    assert_eq!(tr5.lines(&s(&["خمسة"]), "en")[0].retry_in, Some(300_000), "Retry-After: 300");
    // another answer: an error, and no rest
    let google3 = StandIn::start(|_| Reply::status(500, "oops"));
    let tr6 = translator(&TestHost::new(&scratch("tr6")), &google3.url, Some(clock.clone()));
    let r = tr6.lines(&s(&["ستة"]), "en");
    assert_eq!((r[0].error.as_deref(), r[0].retry_in), (Some("the translator answered 500"), None));
    tr6.lines(&s(&["ستة"]), "en");
    assert_eq!(google3.count(), 2, "not left alone after a 500");
}

#[test]
fn a_web_page_a_timeout_and_one_request_for_two_phones() {
    // Google's "unusual traffic" page in place of the answer: refused too (and the rest starts at a minute)
    let page = StandIn::start(|_| Reply::status(200, "<html>unusual traffic</html>"));
    let host = TestHost::new(&scratch("tr3"));
    let clock = Arc::new(AtomicU64::new(5_000_000));
    let tr3 = translator(&host, &page.url, Some(clock));
    let r = tr3.lines(&s(&["تلاتة"]), "en");
    assert_eq!(r[0].retry_in, Some(60000), "a web page in place of the answer: refused");
    assert!(host.logged().iter().any(|l| l.contains("refused (200, a web page)")));

    // no answer in time
    let slow = StandIn::start(|_| answer(&["Late"], "").delay(1500));
    let tr = Translator::new(TestHost::new(&scratch("tr7")), TranslatorOptions { url: slow.url.clone(), gap_ms: 0, timeout_ms: 300, ..Default::default() });
    let r = tr.lines(&s(&["سبعة"]), "en");
    assert_eq!(r[0].error.as_deref(), Some("the translator did not answer"));

    // two phones asking for the same line at once: one request
    let google = StandIn::start(|_| answer(&["Four"], "arba3a").delay(300));
    let tr4 = translator(&TestHost::new(&scratch("tr4")), &google.url, None);
    let both: Vec<_> = (0..2)
        .map(|_| {
            let t = tr4.clone();
            std::thread::spawn(move || t.lines(&s(&["أربعة"]), "en"))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().unwrap()[0].en.clone())
        .collect();
    assert_eq!((google.count(), both), (1, vec!["Four".to_string(), "Four".to_string()]), "the same line asked twice at once: one request");
    // a screen asked by two phones at once: one request too
    let google = StandIn::start(|_| answer(&["[1] Five ", "[2] Six"], "").delay(300));
    let tr8 = translator(&TestHost::new(&scratch("tr8")), &google.url, None);
    let both: Vec<_> = (0..2)
        .map(|_| {
            let t = tr8.clone();
            std::thread::spawn(move || t.together(&s(&["خمسة", "ستة"]), "en", &[]))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().unwrap()[1].en.clone())
        .collect();
    assert_eq!((google.count(), both), (1, vec!["Six".to_string(), "Six".to_string()]));
}

#[test]
fn requests_go_one_at_a_time_at_least_the_gap_apart() {
    let google = StandIn::start(|h| {
        let n = h.query("q").unwrap_or_default().split('\n').count();
        answer(&vec!["x\n"; n], "")
    });
    let tr = Translator::new(TestHost::new(&scratch("tr9")), TranslatorOptions { url: google.url.clone(), gap_ms: 400, ..Default::default() });
    let hs: Vec<_> = ["واحد", "اتنين", "تلاتة"]
        .iter()
        .map(|w| {
            let t = tr.clone();
            let w = w.to_string();
            std::thread::spawn(move || t.lines(&[w], "en"))
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let mut at: Vec<_> = google.hits().iter().map(|h| h.at).collect();
    at.sort();
    assert_eq!(at.len(), 3);
    for w in at.windows(2) {
        assert!(w[1] - w[0] >= std::time::Duration::from_millis(380), "{:?}", w[1] - w[0]);
    }
}
