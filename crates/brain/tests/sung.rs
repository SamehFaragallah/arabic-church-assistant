//! The song of the video on the screen and the slide of it being sung (singing.rs): found from real titles and by the
//! words heard, followed, talked over and left; and what the phones get of it through the app's own server. What it does on
//! 60 real videos and on a real service is measured by sung_bench.rs.
mod common;
mod phones;
use aca_brain::singing::{named_at_once, names_of, songs_of_title};
use aca_console::model::{no_rep, song_slides};
use common::*;
use phones::{Phones, Run, alike, follow, page, real_titles, told};
use serde_json::{Value, json};

/// «تمر السنين», and «أنت تهتم بي»
const YEARS: i64 = 505;
const CARES: i64 = 171;

/// A page with something on its screen, songs sung to it and sentences said
struct Stage {
    k: Page,
    seen: usize,
    seg: f64,
    /// as it was told last: sung or not, and the slide
    was: (bool, Option<u64>),
}
impl Stage {
    fn new() -> Stage {
        let mut k = page("Sameh's AI Speech Model");
        k.band = Some(0.95);
        Stage { k, seen: 0, seg: 0.0, was: (false, None) }
    }
    fn video(&mut self, title: &str) -> Vec<String> {
        self.was = (false, None);
        self.k.set_screen(json!({ "type": "video", "video": { "id": format!("v{}", self.k.t), "title": title } }));
        self.news()
    }
    /// what the server was told since the last look: "song 505", "slide 2", "not slide 2" (it was not sung after all),
    /// "sung" (its own slides are on the screen), "spoken"
    fn news(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for b in told(&self.k, &mut self.seen) {
            if b["slides"].is_array() {
                out.push(format!("song {}", b["song"]));
                self.was = (false, None);
            }
            if b["undo"] == json!(true) {
                out.push(format!("not slide {}", self.was.1.map_or(0, |k| k + 1)));
            }
            let now = (b["on"] == json!(true), b["slide"].as_u64());
            if now != self.was {
                match now {
                    (true, Some(k)) => out.push(format!("slide {}", k + 1)),
                    (true, None) => out.push("sung".into()),
                    (false, _) if self.was.0 => out.push("spoken".into()),
                    _ => {}
                }
                self.was = now;
            }
        }
        out
    }
    /// words said one after another (each: s), then the finished sentence
    fn words(&mut self, text: &str, each: f64) {
        self.seg += 1.0;
        let w: Vec<&str> = text.split(' ').collect();
        for i in 1..=w.len() {
            self.k.wait(each);
            self.k.interim_now(&w[..i].join(" "), Some(self.seg));
        }
        self.k.wait(0.6);
        self.k.final_now(text, Some(self.seg));
    }
    /// a slide of the song sung (0-based, in the order sung)
    fn sing(&mut self, song: i64, slide: usize) -> Vec<String> {
        let s = song_slides(SONGS.lyrics.get(song).unwrap());
        let text = s[slide].lines.iter().map(|l| no_rep(l)).collect::<Vec<_>>().join(" ");
        self.words(&text, 0.6);
        self.k.wait(1.2);
        self.news()
    }
    fn speak(&mut self, text: &str) -> Vec<String> {
        self.words(text, 0.33);
        self.k.wait(0.5);
        self.news()
    }
}


#[test]
fn a_songs_name_in_a_videos_title() {
    let has = |title: &str, name: &str| {
        let all: Vec<String> = names_of(title).iter().map(|n| n.join(" ")).collect();
        assert!(all.iter().any(|n| n == name), "{title}: {all:?}");
        all
    };
    has("موسيقى ترنيمة تمر السنين | طبقة2 | توزيع جديد", "تمر السنين");
    has("هرماس سمير|| ترنيمة ها أذنى أثقبها", "ها اذني اثقبها");
    has("#انت_نور_العالم", "انت نور العالم");
    // (whose song it is and the programme are no names of songs)
    let n = has("ترنيمة ما من ألم مر بى - المرنم ماهر فايز - فريق الكاروز - برنامج هانرنم HD", "ما من الم مر بي");
    assert!(!n.iter().any(|x| x.contains("ماهر") || x.contains("هانرنم") || x.contains("الكاروز")), "{n:?}");
    assert!(names_of("Live worship night 2026").is_empty());
}

#[test]
fn real_titles_find_their_songs() {
    let (ix, songs) = (&SONGS.slides, &SONGS.lyrics.songs);
    let rows = real_titles();
    let (mut first, mut listed, mut at_once, mut wrong) = (0, 0, 0, Vec::new());
    for (_, title, song) in &rows {
        let c = songs_of_title(ix, songs, title);
        let same = |si: usize| alike(songs[si].id, *song);
        first += c.first().is_some_and(|x| same(x.si)) as usize;
        listed += c.iter().any(|x| same(x.si)) as usize;
        if let Some(si) = named_at_once(ix, &c) {
            at_once += 1;
            if !same(si) {
                wrong.push(format!("{title} -> {}", songs[si].title));
            }
        }
    }
    // (373: 313 the first of those it may be, 360 among them, 161 known at once, 3 of those another song)
    println!("{} titles: the song first {first}, among those it may be {listed}, known at once {at_once}, wrong {wrong:?}", rows.len());
    assert!(rows.len() == 373 && first >= 310 && listed >= 358 && at_once >= 158 && wrong.len() <= 3);
}

#[test]
fn followed() {
    // the title names it, and songs like it: the first words say which. Each slide once as it is sung, the chorus again each time
    let mut s = Stage::new();
    let mut all = s.video("موسيقى ترنيمة تمر السنين | طبقة2 | توزيع جديد");
    for k in 0..6 {
        all.extend(s.sing(YEARS, k));
    }
    assert_eq!(all, ["song 505", "slide 1", "slide 2", "slide 3", "slide 4", "slide 5", "slide 6"]);
    // the last one again and again: it is up already
    assert_eq!([s.sing(YEARS, 5), s.sing(YEARS, 5)].concat(), [""; 0]);
    // the singers go back, and on to any slide (2, 4 and 6 are the chorus)
    for (k, slide) in [(0, 1), (4, 5), (2, 3), (1, 4), (0, 1)] {
        assert_eq!(s.sing(YEARS, k), [format!("slide {slide}")], "sung: {}", k + 1);
    }
}

#[test]
fn another_song_than_the_title_says_or_none() {
    // the title is another song's: known by its name as the video goes up, by the words sung to be this one
    let mut s = Stage::new();
    assert_eq!(s.video("ترنيمة أنت تهتم بي"), [format!("song {CARES}")]);
    assert_eq!(s.sing(YEARS, 0), ["song 505", "slide 1"]);
    // no name in the title: found by its words
    assert_eq!(s.video("Live worship night 2026"), [""; 0]);
    assert_eq!([s.sing(YEARS, 2), s.sing(YEARS, 3)].concat()[..2], ["song 505", "slide 3"]);
    // a song that is not in the list: nothing is told, all goes on as without this
    assert_eq!(s.video("ترنيمة زهور الصباح البعيدة - فريق الأمل"), [""; 0]);
    for x in ["زهور الصباح البعيدة تفتح", "على شباك بيتنا القديم", "والندى يلمع على الورق"] {
        assert_eq!(s.speak(x), [""; 0]);
    }
}

#[test]
fn spoken_over_and_ended() {
    let mut s = Stage::new();
    s.video("ترنيمة تمر السنين");
    // (said before the singing: not the song)
    assert_eq!(s.speak("يا جماعة خلونا نقف كلنا مع بعض ونرنم"), [""; 0]);
    s.sing(YEARS, 0);
    s.sing(YEARS, 1);
    // one sentence that is not the song's may be singing heard badly; the second in a row, at the pace of speech, is not
    // (slide 3 had come by time and was not begun; two words of the prayer are like slide 1's)
    assert_eq!(s.speak("احنا بنشكرك يا رب على كل حاجة عملتها معانا"), ["not slide 3", "slide 1"]);
    assert_eq!(s.speak("وعايزين نقول لك النهارده اننا محتاجين لك"), ["not slide 1", "spoken"]);
    assert_eq!(s.speak("كل واحد فينا يرفع ايده ويصلي"), [""; 0]);
    // the clock says nothing while they speak, and the slide is told again as soon as it is sung
    s.k.wait(20.0);
    assert_eq!(s.news(), [""; 0]);
    assert_eq!(s.sing(YEARS, 1)[0], "slide 2");
    // the video ends: nothing more
    s.k.set_screen(json!({ "type": "clear" }));
    s.news();
    assert_eq!([s.sing(YEARS, 2), s.speak("اتفضلوا اقعدوا")].concat(), [""; 0]);
}

#[test]
fn its_own_slides_on_the_screen() {
    // (the screen says which slide: only what is sung and what is said is told)
    let mut s = Stage::new();
    let slide = s.k.slide_screen(YEARS, 0, "operator");
    s.k.set_screen(slide);
    assert_eq!(s.news(), ["song 505"]);
    assert_eq!(s.sing(YEARS, 0), ["sung"]);
    assert!(s.k.posts("/api/sung").iter().all(|b| b.get("slide").is_none()));
    assert_eq!([s.speak("احنا بنشكرك يا رب على كل حاجة عملتها معانا"), s.speak("وعايزين نقول لك النهارده اننا محتاجين لك")].concat(), ["spoken"]);
    assert_eq!(s.sing(YEARS, 1), ["sung"]);
}

#[test]
fn two_real_videos() {
    // as our own model heard them: every slide given, none wrong, the first a few seconds after it began, the others by 2 s
    for r in Run::fixture() {
        let s = follow(&r, "Sameh's AI Speech Model");
        println!("{}: known {:.1?} s, slides {:.1?}, as heard {:?}", r.title, s.known, s.after, s.raw);
        assert_eq!((s.song, s.wrong, s.got.len()), (Some(r.song), 0, r.visits.len()));
        assert!(s.after[0].is_some_and(|d| d < 7.0) && s.after[1..].iter().all(|d| d.is_some_and(|d| d < 2.0)), "{:?}", s.after);
        // (the second ends with a prayer: given as it was heard, but the two words before the song was known)
        let prayer = s.raw.iter().filter(|x| x.0 > 350.0).count();
        assert!(s.raw.len() - prayer <= 1 && if r.song == 8659 { prayer >= 7 } else { prayer == 0 }, "{:?}", s.raw);
    }
}

#[test]
fn to_the_phones() {
    // the whole way: the brain hears, the app's server is told, a phone that follows along in English looks
    let mut s = Stage::new();
    let p = Phones::new("sung-phones");
    let title = "موسيقى ترنيمة تمر السنين | طبقة2 | توزيع جديد";
    let vid = "NVwHSjpWJOk";
    p.post("/api/video", &json!({ "action": "play", "id": vid, "title": title }));
    s.k.set_screen(json!({ "type": "video", "video": { "id": vid, "title": title } }));
    let song = song_slides(SONGS.lyrics.get(YEARS).unwrap());
    let lines = |k: usize| song[k].lines.iter().map(|l| no_rep(l)).collect::<Vec<_>>();
    // (what the console posts, as it comes)
    let send = |s: &mut Stage| told(&s.k, &mut s.seen).iter().for_each(|b| {
        p.post("/api/sung", b);
    });
    let say = |s: &mut Stage, text: &str, each: f64| {
        s.seg += 1.0;
        let w: Vec<&str> = text.split(' ').collect();
        for i in 1..=w.len() {
            s.k.wait(each);
            s.k.interim_now(&w[..i].join(" "), Some(s.seg));
            send(s);
        }
        s.k.wait(0.6);
        p.heard(text, s.seg);
        s.k.final_now(text, Some(s.seg));
        send(s);
        s.k.wait(1.2);
        send(s);
    };
    say(&mut s, "صباح الخير عليكم كلكم", 0.33);
    p.live("en");
    for k in 0..6 {
        let text = lines(k).join(" ");
        // (heard badly here and there: what the phones get is as the song is written)
        say(&mut s, &text.replace("المنيع", "المنيغ").replace("وتفضل", "وتفضلي"), 0.6);
    }
    say(&mut s, "احنا بنشكرك يا رب على كل حاجة عملتها معانا", 0.33);
    say(&mut s, "وعايزين نقول لك النهارده اننا محتاجين لك", 0.33);
    let shown = |p: &Phones| -> Vec<(String, Value)> { p.live("en")["lines"].as_array().unwrap().iter().map(|l| (l["text"].as_str().unwrap().to_string(), l["tr"]["en"].clone())).collect() };
    let t0 = std::time::Instant::now();
    while shown(&p).iter().any(|x| x.1.is_null()) && t0.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let mut want: Vec<String> = vec!["صباح الخير عليكم كلكم".into()];
    want.extend((0..6).map(|k| lines(k).join("\n")));
    want.extend(["احنا بنشكرك يا رب على كل حاجة عملتها معانا".into(), "وعايزين نقول لك النهارده اننا محتاجين لك".into()]);
    let got = shown(&p);
    assert_eq!(got.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), want);
    assert!(got.iter().all(|x| x.1.is_string()), "each with its English: {got:?}");
    // the four slides asked for once each, no word as it was heard
    let asked = p.tr.asked.lock().unwrap().clone();
    let slides: Vec<&Vec<String>> = asked.iter().filter(|a| (0..6).any(|k| **a == lines(k))).collect();
    assert_eq!((slides.len(), asked.len()), (4, 6), "{asked:?}");
    p.stop();
}
