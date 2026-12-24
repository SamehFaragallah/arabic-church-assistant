//! A song sung over a video (or from its slides), as the phones get it (live.rs): the console's word (POST /api/sung), the
//! slides in place of what is heard, their translation once and ahead; a stand-in translator, nothing asked of anybody.
mod common;
use aca_server::{Parts, Translator};
use aca_speech_api::SpeechEvent;
use common::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A translator that writes «en:<line>», keeps what it gave, and says what it was asked
#[derive(Default)]
struct Double {
    /// (language, the lines, the lines before them)
    asked: Mutex<Vec<(String, Vec<String>, Vec<String>)>>,
    kept: Mutex<HashMap<(String, String), Vec<Value>>>,
    /// refuses for this long (ms), once
    refuse: AtomicU64,
    /// (look) real words for some lines: the line -> its English, how it sounds
    words: HashMap<&'static str, (&'static str, &'static str)>,
}
impl Translator for Double {
    fn available(&self) -> bool {
        true
    }
    fn together(&self, texts: &[String], lang: &str, before: &[String]) -> Result<Vec<Value>, String> {
        if let Some(k) = self.kept(texts, lang) {
            return Ok(k);
        }
        self.asked.lock().unwrap().push((lang.into(), texts.to_vec(), before.to_vec()));
        let rest = self.refuse.swap(0, Ordering::SeqCst);
        if rest > 0 {
            return Ok(texts.iter().map(|t| json!({ "text": t, "en": "", "roman": "", "error": "wait", "retryIn": rest })).collect());
        }
        let of = |l: &String| self.words.get(l.as_str()).map_or((format!("{lang}:{l}"), format!("ro:{l}")), |w| (w.0.into(), w.1.into()));
        let r: Vec<Value> = texts.iter().map(|l| (l, of(l))).map(|(l, w)| json!({ "text": l, "en": w.0, "roman": w.1 })).collect();
        self.kept.lock().unwrap().insert((lang.into(), texts.join("\n")), r.clone());
        Ok(r)
    }
    fn kept(&self, texts: &[String], lang: &str) -> Option<Vec<Value>> {
        self.kept.lock().unwrap().get(&(lang.to_string(), texts.join("\n"))).cloned()
    }
}
impl Double {
    fn asked(&self) -> Vec<(String, Vec<String>, Vec<String>)> {
        self.asked.lock().unwrap().clone()
    }
}

/// a server with the stand-in translator, a video of a song on its screen
struct Desk {
    t: T,
    tr: Arc<Double>,
    n: f64,
    seg: i64,
}
const VID: &str = "NVwHSjpWJOk";
fn slides() -> Vec<Vec<String>> {
    [["تمر السنين", "وتفضل أمين"], ["إله الأمانة", "عظيم الصنيع"], ["بنلجأ إليك", "على طول بنلاقيك"], ["إله الأمانة", "عظيم الصنيع"], ["في وقت الجروح", "بنجيلك يا غالي"]]
        .iter().map(|s| s.iter().map(|x| x.to_string()).collect()).collect()
}
impl Desk {
    fn new(name: &str, gap: u64) -> Desk {
        Desk::with(name, gap, Double::default())
    }
    fn with(name: &str, gap: u64, tr: Double) -> Desk {
        let t = start(name);
        let tr = Arc::new(tr);
        t.s.set_parts(Parts { translator: tr.clone(), ..Parts::default() });
        t.s.live_gap(gap);
        Desk { t, tr, n: 0.0, seg: 0 }
    }
    fn video(&self) {
        self.t.post("/api/video", &json!({ "action": "play", "id": VID, "title": "موسيقى ترنيمة تمر السنين | طبقة2" }));
    }
    /// what the console says of the song (over what every message has)
    fn tell(&mut self, more: Value) {
        self.n += 1.0;
        let mut b = json!({ "n": self.n, "up": format!("v:{VID}"), "song": 505, "title": "تمر السنين", "total": 5, "on": true });
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        assert_eq!(self.t.post("/api/sung", &b).status, 200);
    }
    fn known(&mut self) {
        self.tell(json!({ "on": false, "slides": slides() }));
    }
    fn slide(&mut self, k: usize, more: Value) {
        let s = slides();
        let mut b = json!({ "slide": k, "lines": s[k], "next": s.get(k + 1).cloned().unwrap_or_default(), "sure": true });
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        self.tell(b);
    }
    fn hear(&mut self, text: &str) -> i64 {
        self.seg += 1;
        self.t.sp.emit(SpeechEvent::Transcript(json!({ "text": text, "final": true, "lang": "ar", "seg": self.seg })));
        settle();
        self.seg
    }
    fn say(&self, text: &str) {
        self.t.sp.emit(SpeechEvent::Transcript(json!({ "text": text, "final": false, "lang": "ar", "seg": self.seg + 1 })));
        settle();
    }
    fn live(&self, more: Value) -> Value {
        let mut b = json!({ "action": "live", "since": 0 });
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        self.t.post("/api/viewer", &b).json()["live"].clone()
    }
    /// the Live view as a phone shows it: each line's words, a song's slide as "slide n: …"
    fn shown(&self) -> Vec<String> {
        self.live(json!({}))["lines"].as_array().unwrap().iter().map(|l| match l["kind"].as_str() {
            Some("song") => format!("slide {}: {}", l["slide"], l["text"].as_str().unwrap().replace('\n', " / ")),
            _ => l["text"].as_str().unwrap().to_string(),
        }).collect()
    }
    fn words(&self) -> String {
        self.t.sp.listening.store(true, Ordering::SeqCst);
        self.live(json!({}))["words"].as_str().unwrap().to_string()
    }
    fn screen(&self) -> Value {
        self.t.post("/api/viewer", &json!({ "action": "screen-text" })).json()["screenText"].clone()
    }
}
/// What was said has gone through the server (GitHub's Macs are slow and shared: 60 ms were not enough there now and then).
fn settle() {
    std::thread::sleep(Duration::from_millis(if std::env::var_os("CI").is_some() { 400 } else { 60 }));
}
fn until(what: &str, f: impl Fn() -> bool) {
    let t0 = Instant::now();
    while !f() {
        assert!(t0.elapsed() < Duration::from_secs(12), "not in 12 s: {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn slides_in_place_of_what_is_heard() {
    let mut d = Desk::new("sung-slides", 1);
    d.t.sp.listening.store(true, Ordering::SeqCst);
    d.video();
    // no song known yet: as before
    d.say("صباح الخير");
    assert_eq!(d.words(), "صباح الخير");
    d.hear("صباح الخير عليكم كلكم");
    assert_eq!(d.shown(), ["صباح الخير عليكم كلكم"]);
    // the song known from the title, somebody still speaking: the console says at once that it is not the song
    d.known();
    d.hear("خلونا نقف مع بعض");
    d.tell(json!({ "on": false }));
    assert_eq!(d.shown(), ["صباح الخير عليكم كلكم", "خلونا نقف مع بعض"]);
    assert_eq!((d.screen()["kind"].clone(), d.screen()["lines"].clone()), (json!("video"), json!([])), "nothing sung yet: a video is playing");
    // sung: its slide as it is written, not what was heard; nothing of the words being said
    d.say("تمر السن");
    let seg = d.hear("تمر السنين وتفضل آمين.");
    d.slide(0, json!({ "seg": seg }));
    let said = d.shown();
    assert_eq!(said[2..], ["slide 1: تمر السنين / وتفضل أمين"]);
    d.say("إلهي الأبد");
    assert_eq!(d.words(), "");
    assert_eq!(d.live(json!({}))["song"], json!(true));
    d.hear("إلهي الأبد عظيم."); // (heard badly: kept back)
    let seg = d.hear("عظيم الصنيع");
    d.slide(1, json!({ "seg": seg }));
    d.slide(1, json!({ "seg": seg })); // (told again: one line)
    d.slide(2, json!({}));
    d.slide(3, json!({}));
    assert_eq!(d.shown()[2..], ["slide 1: تمر السنين / وتفضل أمين", "slide 2: إله الأمانة / عظيم الصنيع", "slide 3: بنلجأ إليك / على طول بنلاقيك", "slide 4: إله الأمانة / عظيم الصنيع"],
        "each once when it begins, the chorus again when it is sung again");
    // the words on the screen, for the phones' Translate tab and the viewer: the slide sung and the next one
    let s = d.screen();
    assert_eq!((s["kind"].clone(), s["key"].clone(), s["title"].clone(), s["slide"].clone(), s["total"].clone()), (json!("song"), json!("song:505:3"), json!("تمر السنين"), json!(4), json!(5)));
    assert_eq!((s["lines"].clone(), s["next"].clone()), (json!(["إله الأمانة", "عظيم الصنيع"]), json!(["في وقت الجروح", "بنجيلك يا غالي"])));
    let st = d.t.remote(json!({ "action": "state" })).json();
    assert_eq!((st["screen"]["type"].clone(), st["screen"]["key"].clone(), st["video"]["id"].clone()), (json!("video"), json!("song:505:3"), json!(VID)), "the video and its controls as before");
    // somebody speaks over it: the sentences kept back are given, the next ones as they come
    d.hear("يا رب احنا بنشكرك");
    d.hear("على كل اللي بتعمله معانا");
    assert_eq!(d.shown().len(), 6);
    d.tell(json!({ "on": false }));
    d.hear("آمين يا جماعة");
    d.tell(json!({ "on": false }));
    assert_eq!(d.shown()[6..], ["يا رب احنا بنشكرك", "على كل اللي بتعمله معانا", "آمين يا جماعة"]);
    assert_eq!(d.screen()["kind"], json!("video"));
    // sung again: the slide it is on again, after what was said
    let seg = d.hear("إله الأمانة");
    d.slide(3, json!({ "seg": seg }));
    assert_eq!(d.shown()[9..], ["slide 4: إله الأمانة / عظيم الصنيع"]);
    // the video ends while it is sung: what was kept back was the song's, heard badly; after it as without a song
    d.hear("مالي منيع");
    d.t.post("/api/video/status", &json!({ "id": VID, "state": "ended" }));
    d.hear("اتفضلوا اقعدوا");
    assert_eq!(d.shown()[10..], ["اتفضلوا اقعدوا"]);
    assert_eq!(d.screen()["kind"], json!("clear"));
    // the console's word on a video that is not up any more changes nothing
    d.slide(4, json!({}));
    assert_eq!(d.shown().len(), 11);
    d.t.s.stop();
}

#[test]
fn a_slide_or_a_song_taken_back() {
    let mut d = Desk::new("sung-back", 1);
    d.video();
    d.known();
    d.slide(0, json!({}));
    // the clock went on by time, and it was too soon: that line goes, and the slide before is the last again
    d.slide(1, json!({ "sure": false }));
    assert_eq!(d.shown().len(), 2);
    let gone = d.live(json!({}))["lines"][1]["id"].clone();
    d.slide(0, json!({ "undo": true }));
    assert_eq!(d.shown(), ["slide 1: تمر السنين / وتفضل أمين"]);
    assert_eq!(d.live(json!({ "since": 99 }))["gone"], json!([gone]), "the pages that have it are told");
    // by time and then heard: one line. The next with the same words has no line of its own: taken back, the one before stays
    d.slide(1, json!({ "sure": false }));
    d.slide(1, json!({ "sure": true }));
    d.slide(3, json!({ "sure": false }));
    d.slide(2, json!({ "undo": true }));
    assert_eq!(d.shown(), ["slide 1: تمر السنين / وتفضل أمين", "slide 2: إله الأمانة / عظيم الصنيع", "slide 3: بنلجأ إليك / على طول بنلاقيك"]);
    // it went to a slide by the words of somebody speaking over the song: that slide goes, what they say is given
    d.slide(0, json!({}));
    d.hear("يا رب احنا بنشكرك");
    d.tell(json!({ "on": false, "undo": true }));
    assert_eq!(d.shown()[3..], ["يا رب احنا بنشكرك"]);
    // messages in another order: an older one says nothing any more
    let n = d.n;
    d.t.post("/api/sung", &json!({ "n": n - 2.0, "up": format!("v:{VID}"), "song": 505, "on": true, "slide": 2, "lines": ["بنلجأ إليك"], "sure": true }));
    assert_eq!(d.shown().len(), 4);
    // another song than it was taken for at first: its slides are taken back
    d.tell(json!({ "song": 77, "title": "أخرى", "total": 1, "slides": [["سطر أول", "سطر ثان"]], "on": true, "slide": 0, "lines": ["سطر أول", "سطر ثان"], "sure": true }));
    assert_eq!(d.shown(), ["يا رب احنا بنشكرك", "slide 1: سطر أول / سطر ثان"]);
    assert_eq!(d.live(json!({}))["gone"].as_array().unwrap().len(), 5);
    // a paused video: nobody sings along
    d.t.post("/api/video", &json!({ "action": "pause" }));
    d.hear("نقف مع بعض");
    assert_eq!(d.shown()[1..], ["slide 1: سطر أول / سطر ثان", "نقف مع بعض"]);
    // a song found by its words, its video's title names none: the sentence it was found by is the slide now
    d.t.post("/api/clear", &json!({}));
    d.video();
    let before = d.shown().len();
    let seg = d.hear("تمر السنين وتفضل آمين");
    assert_eq!(d.shown()[before..], ["تمر السنين وتفضل آمين"]);
    d.slide(0, json!({ "slides": slides(), "seg": seg }));
    assert_eq!(d.shown()[before..], ["slide 1: تمر السنين / وتفضل أمين"]);
    d.t.s.stop();
}

#[test]
fn a_songs_own_slides_on_the_screen() {
    let mut d = Desk::new("sung-lyrics", 1);
    let s = slides();
    let put = |k: usize| d.t.post("/api/lyrics/show", &json!({ "id": 505, "title": "تمر السنين", "slide": k, "total": 5, "lines": s[k].iter().map(|l| format!("{l} ×2")).collect::<Vec<_>>(),
        "next": s.get(k + 1).cloned().unwrap_or_default(), "all": s.concat() }));
    put(0);
    assert_eq!(d.shown(), ["slide 1: تمر السنين / وتفضل أمين"], "a slide put up is a line of the Live view");
    // slides gone through quickly: the one it stops at
    put(1);
    put(2);
    assert_eq!(d.shown(), ["slide 3: بنلجأ إليك / على طول بنلاقيك"]);
    let l = |more: Value| {
        let mut b = json!({ "up": "l:505", "song": 505, "title": "تمر السنين", "total": 5 });
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        d.t.post("/api/sung", &b);
    };
    l(json!({ "n": 1, "on": false, "slides": s }));
    // sung: what is heard is kept back; spoken: given
    d.t.sp.emit(SpeechEvent::Transcript(json!({ "text": "بنلجأ إليك", "final": true, "lang": "ar", "seg": 1 })));
    settle();
    l(json!({ "n": 2, "on": true, "seg": 1 }));
    assert_eq!(d.shown().len(), 1);
    std::thread::sleep(Duration::from_millis(1600));
    put(3);
    assert_eq!(d.shown(), ["slide 3: بنلجأ إليك / على طول بنلاقيك", "slide 4: إله الأمانة / عظيم الصنيع"]);
    let words = |t: &str, seg: i64| {
        d.t.sp.emit(SpeechEvent::Transcript(json!({ "text": t, "final": true, "lang": "ar", "seg": seg })));
        settle();
    };
    words("النهارده هنتكلم عن الإيمان", 2);
    words("افتحوا معايا الكتاب المقدس", 3);
    l(json!({ "n": 3, "on": false }));
    assert_eq!(d.shown()[2..], ["النهارده هنتكلم عن الإيمان", "افتحوا معايا الكتاب المقدس"]);
    // the console says nothing (it is not there): the sentence a second later
    words("كلام تاني", 4);
    assert_eq!(d.shown().len(), 4);
    until("the sentence given", || d.shown().len() == 5);
    d.seg = 5;
    d.t.s.stop();
}

#[test]
fn a_slides_translation_once_and_ahead() {
    let mut d = Desk::new("sung-translated", 1);
    d.video();
    // a phone follows along in English: the song's slides are asked for as soon as it is known, one after another, each after
    // the slide before it; the chorus, twice in the song, once
    d.live(json!({ "translate": true, "ro": true, "lang": "en" }));
    d.known();
    until("four slides asked for", || d.tr.asked().len() == 4);
    let s = slides();
    assert_eq!(d.tr.asked(), [
        ("en".to_string(), s[0].clone(), vec![]),
        ("en".to_string(), s[1].clone(), s[0].clone()),
        ("en".to_string(), s[2].clone(), s[1].clone()),
        ("en".to_string(), s[4].clone(), s[3].clone()),
    ]);
    // sung: the slide has its translation at once, whole for a page that knows no songs, and line by line
    d.slide(1, json!({}));
    until("the slide's English", || !d.live(json!({ "lang": "en" }))["lines"][0]["tr"].is_null());
    let l = d.live(json!({ "lang": "en" }))["lines"][0].clone();
    assert_eq!(l["tr"], json!({ "en": "en:إله الأمانة\nen:عظيم الصنيع", "roman": "ro:إله الأمانة\nro:عظيم الصنيع",
        "lines": [{ "en": "en:إله الأمانة", "roman": "ro:إله الأمانة" }, { "en": "en:عظيم الصنيع", "roman": "ro:عظيم الصنيع" }] }));
    // the wire: what a sentence has, the song's own beside it, nothing of the server's
    assert_eq!(l.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>(), ["seq", "id", "t", "kind", "key", "title", "slide", "total", "lines", "text", "lang", "tr", "trError"]);
    d.slide(3, json!({}));
    d.slide(4, json!({}));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(d.tr.asked().len(), 4, "nothing asked again");
    // another phone, in Spanish, comes in the middle: the slide being sung first, then the rest from there
    d.slide(2, json!({}));
    d.live(json!({ "translate": true, "lang": "es" }));
    until("the four in Spanish", || d.tr.asked().len() == 8);
    let es: Vec<_> = d.tr.asked()[4..].iter().map(|a| (a.0.clone(), a.1.clone())).collect();
    assert_eq!(es[0], ("es".to_string(), s[2].clone()));
    assert!(es.iter().all(|a| a.0 == "es"));
    until("the older slides too", || d.live(json!({ "lang": "es" }))["lines"].as_array().unwrap().iter().all(|l| !l["tr"].is_null()));
    // the Translate tab (and the viewer) asks for the same slide with the same request: kept
    let t = d.t.post("/api/viewer", &json!({ "action": "screen-text", "translate": true, "lang": "es" })).json()["screenText"].clone();
    assert_eq!(t["translated"][0]["en"], json!("es:بنلجأ إليك"));
    let nx = d.t.post("/api/viewer", &json!({ "action": "screen-text", "translate": true, "next": true, "lang": "es" })).json()["screenText"].clone();
    assert_eq!(nx["nextTranslated"][1]["en"], json!("es:عظيم الصنيع"));
    assert_eq!(d.tr.asked().len(), 8);
    // nothing of what is heard over the song is put into any language
    d.hear("بنلجأ إليه على طول");
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(d.tr.asked().len(), 8);
    // the same song in another video, another day: kept (nothing asked)
    d.t.post("/api/clear", &json!({}));
    d.video();
    d.live(json!({ "translate": true, "lang": "en" }));
    d.known();
    d.slide(0, json!({}));
    until("kept", || d.live(json!({ "lang": "en" }))["lines"].as_array().unwrap().last().is_some_and(|l| !l["tr"].is_null()));
    assert_eq!(d.tr.asked().iter().filter(|a| a.0 == "en" && s.contains(&a.1)).count(), 4);
    d.t.s.stop();
}

#[test]
fn every_language_and_googles_rest() {
    let mut d = Desk::new("sung-languages", 1);
    let langs = ["en", "es", "fr", "de", "it", "pt", "nl", "el", "ru", "hy", "am", "sw", "tl", "hi", "ur", "fa", "tr", "he", "zh-CN", "ko", "ja"];
    d.video();
    d.known();
    d.slide(0, json!({}));
    d.tr.refuse.store(400, Ordering::SeqCst); // (the first request is refused: left alone, then asked again)
    let t0 = Instant::now();
    for l in langs {
        d.live(json!({ "translate": true, "lang": l }));
    }
    until("the slide in the 21 languages", || langs.iter().all(|l| d.live(json!({ "lang": l }))["lines"][0]["tr"]["en"] == json!(format!("{l}:تمر السنين\n{l}:وتفضل أمين"))));
    assert!(t0.elapsed() > Duration::from_millis(380), "nothing asked while it rests");
    // … and each of the four slides in each language once (and the one refused once more)
    until("all of them", || d.tr.asked().len() >= 21 * 4 + 1);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(d.tr.asked().len(), 21 * 4 + 1);
    // the slide being sung came before the slides to come
    let first = &d.tr.asked()[1..22];
    assert!(first.iter().all(|a| a.1 == slides()[0]), "{first:?}");
    d.t.s.stop();
}

#[test]
fn the_pace() {
    // (the real pace: a request every 4 s at most, for all the languages together)
    let mut d = Desk::new("sung-pace", 4000);
    d.video();
    d.live(json!({ "translate": true, "lang": "en" }));
    d.known();
    std::thread::sleep(Duration::from_millis(3000));
    assert_eq!(d.tr.asked().len(), 1);
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(d.tr.asked().len(), 2);
    d.t.s.stop();
}

/// For looking at the phone's page in a browser: prints the port, and goes a step on at each line of stdin
/// (`--test sung look -- --ignored --nocapture`)
#[test]
#[ignore]
fn look() {
    let words = [
        ("صباح الخير عليكم كلكم", "Good morning, all of you", "sabah alkhayr ealaykum kulukum"),
        ("تمر السنين", "The years go by", "tamuru alsinin"),
        ("وتفضل أمين", "and You remain faithful", "watifdal 'amin"),
        ("إله الأمانة", "God of faithfulness", "'iilah al'amana"),
        ("عظيم الصنيع", "great in all You do", "eazim alsanie"),
        ("بنلجأ إليك", "We take refuge in You", "binilja 'iilayk"),
        ("على طول بنلاقيك", "we always find You", "ealaa tul binilaqik"),
        ("في وقت الجروح", "In the time of wounds", "fi waqt aljuruh"),
        ("بنجيلك يا غالي", "we come to You, our precious One", "binjilk ya ghali"),
        ("يا رب احنا بنشكرك على كل اللي بتعمله معانا", "Lord, we thank You for all that You do with us", "ya rabu ahna binashkurk ealaa kuli ally bitaemiluh maeana"),
        ("اتفضلوا اقعدوا", "Please be seated", "aitafadaluu aqeuduu"),
    ];
    let mut d = Desk::with("sung-look", 1, Double { words: words.iter().map(|w| (w.0, (w.1, w.2))).collect(), ..Double::default() });
    d.t.sp.listening.store(true, Ordering::SeqCst);
    println!("PORT {} PIN {}", d.t.port, d.t.pin());
    let mut n = 0;
    while std::io::stdin().read_line(&mut String::new()).is_ok_and(|x| x > 0) {
        n += 1;
        match n {
            1 => {
                d.video();
                d.hear("صباح الخير عليكم كلكم");
                d.say("يا جماعة خلونا نقف");
            }
            2 => {
                d.known();
                d.slide(0, json!({}));
            }
            3 => d.slide(1, json!({ "sure": false })),
            4 => d.slide(0, json!({ "undo": true })),
            5 => {
                d.slide(1, json!({}));
                d.slide(2, json!({}));
            }
            6 => {
                d.hear("يا رب احنا بنشكرك على كل اللي بتعمله معانا");
                d.tell(json!({ "on": false }));
            }
            7 => d.slide(4, json!({})),
            _ => {
                d.t.post("/api/clear", &json!({}));
                d.hear("اتفضلوا اقعدوا");
            }
        }
        println!("STEP {n}");
    }
    d.t.s.stop();
}
