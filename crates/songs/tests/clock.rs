//! Stage 4, SongClock: the old tests' checks (engine.test.js 473-551), one for one, and made-up singing compared call for
//! call with the old JS (tests/data/clock.json from tests/js/dump_clock.js).
mod common;
use aca_songs::{ClockMove, ClockOpts, Slide, SongClock, SongPatterns};
use common::{Diff, load, s};
use serde_json::{Value, json};

fn opts_from(o: &Value) -> ClockOpts {
    let mut c = ClockOpts::default();
    let f = |k: &str| o.get(k).and_then(Value::as_f64);
    let b = |k: &str| o.get(k).and_then(Value::as_bool);
    if let Some(x) = f("early") {
        c.early = x;
    }
    if let Some(x) = f("pTh") {
        c.p_th = x;
    }
    if let Some(x) = f("lat") {
        c.lat = x;
    }
    if let Some(x) = f("maxQuiet") {
        c.max_quiet = x;
    }
    if o.get("readAhead").is_some() {
        c.read_ahead = f("readAhead");
    }
    for (k, v) in [("onceAll", &mut c.once_all), ("patOverall", &mut c.pat_overall), ("wordsLed", &mut c.words_led), ("wlLine", &mut c.wl_line), ("wlKnown", &mut c.wl_known)] {
        if let Some(x) = b(k) {
            *v = x;
        }
    }
    c
}

#[test]
fn song_clock_matches_the_js() {
    let d = load("clock.json");
    let mut diff = Diff::new("SongClock");
    for sc in d["scen"].as_array().expect("scen") {
        let slides: Vec<Slide> = serde_json::from_value(sc["slides"].clone()).expect("slides");
        let mut c = SongClock::new(Some(opts_from(&sc["opts"])));
        if !sc["patterns"].is_null() {
            c.patterns = Some(std::sync::Arc::new(serde_json::from_value::<SongPatterns>(sc["patterns"].clone()).expect("patterns")));
        }
        let out = |c: &SongClock, r: Option<ClockMove>| r.map_or(Value::Null, |r| json!({ "to": r.to, "why": r.why, "meta": c.meta }));
        for st in sc["steps"].as_array().expect("steps") {
            let f = |i: usize| st[i].as_f64().expect("number");
            match s(&st[0]) {
                "s" => c.start(st[1].as_i64().expect("id"), &slides, st[2].as_u64().expect("i") as usize, f(3)),
                "m" => c.music(Some(0.9), f(1)),
                "e" => c.ended(s(&st[1]), st[2].as_f64()),
                "mv" => {
                    let by = match s(&st[3]) {
                        "clock" => "clock",
                        "sung" => "sung",
                        "back" => "back",
                        _ => "operator",
                    };
                    c.moved(st[1].as_i64().expect("i"), f(2), by)
                }
                "w" => {
                    let r = c.words(s(&st[1]), f(2));
                    diff.check(format!("words {} @{}", st[1], st[2]), &out(&c, r), &st[3]);
                }
                "t" => {
                    let r = c.tick(f(1));
                    diff.check(format!("tick @{}", st[1]), &out(&c, r), &st[2]);
                }
                "p" => {
                    let since = st[2].as_f64().unwrap_or(f64::NEG_INFINITY);
                    let r = c.passes_of(st[1].as_u64().expect("k") as usize, since);
                    diff.check(format!("passesOf {}", st[1]), &json!(r), &st[3]);
                }
                x => panic!("unknown step {x}"),
            }
        }
    }
    diff.done();
    assert_eq!(diff.bad, 0, "outputs differ from the JS");
}

// ---- the song clock: a song's slides in time with the singing and the band (Follow the song)
const W: &str = "سلام نور فرح محبة رجاء ايمان قوة نعمة مجد حياة خلاص راحة سماء ارض جبل طريق قلب روح صوت يوم شمس قمر نجم زرع حصاد ماء خبز ملح نار ريح غيم مطر ثلج زهر شجر عشب تراب صخر رمل موج نهر سيف درع تاج عرش كنز سور جسر صبر";
fn bare(l: &str) -> String {
    match l.rfind(" ×") {
        Some(i) if l[i + " ×".len()..].chars().all(|c| c.is_ascii_digit()) => l[..i].to_string(),
        _ => l.to_string(),
    }
}
/// four slides of four lines of four words, «×2» at the end: each slide is its lines twice (20 s a slide)
fn sl() -> Vec<Slide> {
    let w: Vec<&str> = W.split(' ').collect();
    // words as long as most sung ones (the short test words count for little in which slide the words are from)
    let lw: Vec<String> = (0..48).map(|i| format!("{}{}", w[i], w[(i * 7 + 3) % 48])).collect();
    (0..4)
        .map(|k| Slide {
            lines: (0..4)
                .map(|j| {
                    let mut x = lw[k * 12 + j * 3..k * 12 + j * 3 + 3].to_vec();
                    x.push(w[48].to_string());
                    x.join(" ") + if j == 3 { " ×2" } else { "" }
                })
                .collect(),
            chorus: false,
            part: None,
        })
        .collect()
}
type Heard<'a> = Option<&'a dyn Fn(usize, usize, Vec<String>) -> Vec<String>>;
/// sung: (slide, times through its lines, silent) (slide None: that many s of the band alone); 2.5 s a line, its words 0.6
/// s apart; each word reaches the app 0.95 s after it ends (Soniox), a line's words as one sentence; the band plays all
/// along. heard(k, j, words): the words of slide k's line j as heard. -> the slides put up: (slide, when, why)
fn run(sung: &[(Option<usize>, f64, bool)], opts: ClockOpts, heard: Heard, slides: &[Slide]) -> Vec<(usize, f64, &'static str)> {
    let mut c = SongClock::new(Some(opts));
    let (line, word, lat, start) = (2.5, 0.6, 0.95, 10.0);
    struct L {
        t: f64,
        words: Vec<String>,
    }
    let mut lines: Vec<L> = Vec::new();
    let mut t = start;
    for &(k, times, silent) in sung {
        let Some(k) = k else {
            t += times;
            continue;
        };
        for _ in 0..times as usize {
            for j in SongClock::order(&slides[k].lines) {
                if !silent {
                    let w: Vec<String> = bare(&slides[k].lines[j]).split(' ').map(String::from).collect();
                    lines.push(L { t, words: heard.map_or(w.clone(), |h| h(k, j, w)) });
                }
                t += line;
            }
        }
    }
    let end = t;
    c.start(1, slides, 0, start - 3.0);
    let mut cur = 0;
    let mut open: Option<usize> = None;
    let mut moves = Vec::new();
    let mut now = start - 3.0;
    while now < end + 5.0 {
        c.music(Some(0.9), now);
        let ln = lines.iter().rposition(|x| x.t + word + lat <= now);
        if ln.is_some() && ln != open {
            if let Some(o) = open {
                c.ended(&lines[o].words.join(" "), Some(now));
            }
            open = ln;
        }
        let mut take = |c: &mut SongClock, r: Option<ClockMove>, now: f64| {
            if let Some(r) = r.filter(|r| r.to != cur) {
                moves.push((r.to, now, r.why));
                cur = r.to;
                c.moved(cur as i64, now, if r.why == "music" { "clock" } else { r.why });
            }
        };
        if let Some(i) = ln {
            let x = &lines[i];
            let n = (x.words.len() as f64).min(((now - x.t - lat) / word).floor()) as usize;
            let r = c.words(&x.words[..n].join(" "), now);
            take(&mut c, r, now);
        }
        let r = c.tick(now);
        take(&mut c, r, now);
        now += 0.25;
    }
    moves
}
/// slide `to` put up at `want`, give or take `by`
fn near(m: &[(usize, f64, &str)], to: usize, want: f64, by: f64) -> bool {
    m.iter().find(|y| y.0 == to).is_some_and(|x| (x.1 - want).abs() <= by)
}
fn ord(a: &[&str]) -> Vec<usize> {
    SongClock::order(a)
}

#[test]
fn old_song_clock_checks() {
    assert_eq!(ord(&["a", "b ×2", "c", "d ×2"]), [0, 1, 0, 1, 2, 3, 2, 3], "order: «×2» sings the lines since the mark before it twice");
    assert_eq!(ord(&["a", "b", "c"]), [0, 1, 2], "order: no mark, once");
    let s = sl();
    let d = ClockOpts::default();
    let once = |k: &[usize]| k.iter().map(|&k| (Some(k), 1.0, false)).collect::<Vec<_>>();
    let m = run(&once(&[0, 1, 2, 3]), d, None, &s);
    assert!(near(&m, 1, 30.0, 1.0), "steady singing: slide 2 up as its first words are due");
    assert!(near(&m, 2, 50.0, 1.0) && near(&m, 3, 70.0, 1.0), "… slide 3, and 4, in time");
    assert!(m.iter().all(|x| x.2 == "music") && m.windows(2).all(|w| w[1].0 > w[0].0), "… moved on by time, never back");
    let m = run(&once(&[0, 1, 2, 3]), ClockOpts { early: 2.0, ..d }, None, &s);
    assert!(near(&m, 2, 49.0, 0.8), "the slider one more: a second sooner");
    // (the user, 5 Dec: the people sing a part, or the band plays it; the slides should still go on when it is over)
    let m = run(&[(Some(0), 1.0, false), (Some(1), 1.0, true), (Some(2), 1.0, true), (Some(3), 1.0, true)], d, None, &s);
    assert!(near(&m, 1, 30.0, 1.2), "the singer stops, the band plays on: the next slide still goes up in time");
    assert!(near(&m, 2, 50.0, 1.2), "… and one more, nothing heard of the one up, by its time");
    assert!(!m.iter().any(|x| x.0 == 3), "… then it waits for words");
    // (6 Dec, the user: "we need to see the next slide so we know what we will sing next") 8 s of band after slide 1
    let after = |mm: &[(usize, f64, &str)], to: usize, t0: f64| mm.iter().find(|y| y.0 == to && y.1 > t0).map_or(f64::NAN, |y| y.1);
    let brk = [(Some(0), 1.0, false), (None, 8.0, false), (Some(1), 1.0, false), (Some(0), 1.0, false), (None, 8.0, false), (Some(1), 1.0, false)];
    let m = run(&brk, d, None, &s);
    assert!(after(&m, 1, 70.0) < 82.0, "a band break after the slide up: the next goes up once its last word is heard");
    let m = run(&brk, ClockOpts { read_ahead: None, ..d }, None, &s);
    assert!(after(&m, 1, 70.0) > 84.0, "(that off: as the first words of the next are due)");
    let m = run(&[(Some(0), 1.0, false), (Some(1), 2.0, false), (Some(2), 1.0, false), (Some(3), 1.0, false)], d, None, &s);
    assert!(m.iter().any(|x| x.0 == 1 && x.2 == "back" && (x.1 - 52.0).abs() <= 2.5), "a slide sung once more: back to it as its first words are heard");
    let last2: Vec<_> = m.iter().filter(|x| x.0 == 2).copied().collect();
    assert!(near(&last2[last2.len().saturating_sub(1)..], 2, 70.0, 1.5), "… and on when it is over");
    // two slides sung as a pair, twice («1 2 1 2 3 4 3 4»): once the song shows it, the slide before goes up again by time
    let plain: Vec<Slide> = s.iter().enumerate().map(|(k, x)| Slide { lines: x.lines.iter().map(|l| bare(l)).collect(), chorus: false, part: Some((k >> 1) as f64) }).collect();
    let m = run(&once(&[0, 1, 0, 1, 2, 3, 2, 3]), d, None, &plain);
    assert!(
        m.iter().any(|x| x.0 == 2 && x.2 == "music" && (x.1 - 70.0).abs() <= 1.5 && m.iter().any(|y| y.0 == 3 && y.1 < x.1)),
        "two slides sung as a pair: learnt, the first of the second pair again in time"
    );
    // out of order (the user, 5 Dec): slide 1 sung after each slide, not written again
    let m = run(&once(&[0, 1, 0, 2, 0, 3]), d, None, &s);
    assert!(m.iter().any(|x| x.0 == 0 && (x.1 - 51.5).abs() <= 2.0), "out of order: slide 1 sung again after slide 2, the screen goes back to it");
    assert!(m.iter().any(|x| x.0 == 2 && (x.1 - 71.0).abs() <= 2.0), "… then slide 3, not yet sung, as its words begin");
    assert!(m.iter().any(|x| x.0 == 3 && x.2 == "music" && (x.1 - 110.0).abs() <= 1.5), "… after slide 1 once more, slide 4 (not sung yet) up in time");
    // the next slide's first line heard with a word wrong (5 Dec, songs through a speaker): its words still say which
    let wrong = |k: usize, j: usize, w: Vec<String>| if k == 1 && j == 0 { vec![w[0].clone(), "كلمة".into(), w[2].clone(), w[3].clone()] } else { w };
    let m = run(&once(&[0, 1]), ClockOpts { p_th: 2.0, ..d }, Some(&wrong), &s);
    assert!(m.len() == 1 && m[0].0 == 1 && m[0].1 < 33.0, "the next slide's first line, a word of it misheard: it goes up");
    // a «و» the singer or Google leaves out («انت وعدت» for «وإنت وعدت», 4 Dec through Google): the line still counts
    let wa = |k: usize, j: usize, w: Vec<String>| if k == 1 && j == 0 { w.iter().map(|x| format!("و{x}")).collect() } else { w };
    let m = run(&once(&[0, 1]), ClockOpts { p_th: 2.0, ..d }, Some(&wa), &s);
    assert!(m.len() == 1 && m[0].0 == 1 && m[0].1 < 33.0, "a «و» more or less: the line still counts");
    assert!(SongClock::tuning("Google (Chrome)").lat < SongClock::tuning("Soniox").lat, "Google sends words sooner after they are sung");
    let (so, gc, co) = (SongClock::tuning("Soniox (live)"), SongClock::tuning("Google (Chrome)"), SongClock::tuning("Cohere Transcribe Arabic"));
    assert_eq!([so.wl_line, gc.wl_line, gc.words_led, co.words_led], [true, false, false, false], "words lead with the last line: Soniox only");
}
