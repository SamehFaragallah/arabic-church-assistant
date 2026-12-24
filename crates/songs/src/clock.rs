//! SongClock (engine.js 2699-3302): a song's words on the screen, moved on in time with the singing (Automatic → Follow
//! the song). The user (6 Dec 2026): the slides must follow «perfect, without any missed or slow switches», for Soniox
//! and for Chrome. Tested on 20 songs from YouTube (each 4-5 minutes, the words really sung and when, from Soniox's file
//! API), played to the app through Soniox and through Chrome: a change of slide is on time when the next slide is up after
//! the slide before has been sung to its end and by the time its own first words are sung. The clock before this one put
//! 39 of the 190 changes up on time with Soniox (late by 2 s in the middle); this one 101 (0.2 s early in the middle).
//!  - Every word heard is lined up with the song's words (each slide's lines in the order sung, «×N» written out): an
//!    online Viterbi over (slide, word), words not heard skipped (as many as the time since the word before says), words
//!    heard wrong absorbed, a line sung once more than written allowed, and from a slide's last words to the first words
//!    of the same slide (sung again), the next, the one before (two slides sung as a pair) or, at a cost, any other.
//!  - When the slide up will end is foreseen from its words heard so far and how the song goes: the same slide sung
//!    before, else a slide with lines as long (a verse to the same tune: the singers hold the same notes), else the song's
//!    own pace (line to line, word to word). The next slide goes up as its first words are due.
//!  - Which slide comes next is learnt from the song as it is sung: each slide twice («1 1 2 2»), two slides twice
//!    («1 2 1 2 3 4 3 4»), a chorus not written out again («2 1 3 1 4 1»), or straight on. Not sure enough (under pTh):
//!    it waits for the first words, and a slide likely next goes up on its first word heard.
//!  - Not one word of the slide up heard (moved on by time): the one after it by time too, once, while music is heard.
//! Times are seconds, given by the caller (now). `SongClock.patterns` (static in the JS) is the field `patterns` here.

use crate::quote_words::soft;
use crate::util::{jmax, jmin, js_log, js_round, to_fixed, to_fixed_str};
use aca_text::util::{edit_dist, is_js_space, jlen};
use aca_text::{normalize, qtokens};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const NEG: f64 = -1e9;

/// A slide: its lines (in the order sung; «×N» at the end of a line), chorus, and its verse or chorus (part)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Slide {
    pub lines: Vec<String>,
    #[serde(default)]
    pub chorus: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<f64>,
}

/// Each song's own way of being sung (since 3.4.26): for every slide (by its key), how many times in a row it was sung
/// each time it came; over all songs, how often a slide is sung again after its 1st / 2nd / 3rd time.
/// { songs: { id: { slides: { key: [passes, …] } } }, overall: { marked|unmarked: { again1, again2, again3, n } } }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SongPatterns {
    #[serde(default)]
    pub songs: HashMap<String, SongPattern>,
    #[serde(default)]
    pub overall: Option<Overall>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SongPattern {
    #[serde(default)]
    pub slides: HashMap<String, Vec<f64>>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Overall {
    #[serde(default)]
    pub marked: Option<Rates>,
    #[serde(default)]
    pub unmarked: Option<Rates>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Rates {
    pub again1: Option<f64>,
    pub again2: Option<f64>,
    pub again3: Option<f64>,
    pub n: Option<f64>,
}

/// The clock's settings (the JS defaults; why each is what it is: engine.js)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockOpts {
    /// the slider: 1, the next slide up as its first words are due; each 1 more, a second sooner
    pub early: f64,
    /// s from a word's end to when it first shows whole among the words still being said
    pub lat: f64,
    /// s a word takes, until the song shows its own pace
    pub wt: f64,
    pub ins: f64,
    pub mis: f64,
    pub r: usize,
    pub rend: usize,
    pub d: usize,
    pub gam: f64,
    pub skip: f64,
    pub t_next: f64,
    pub t_same: f64,
    pub t_pair: f64,
    pub t_jump: f64,
    pub t_rep: f64,
    pub p_th: f64,
    pub margin: f64,
    pub margin_plan: f64,
    pub min_hits: f64,
    pub ahead: f64,
    pub lead: f64,
    pub dwell: f64,
    pub music_hold: f64,
    pub heard_hold: f64,
    pub max_quiet: f64,
    /// None: off
    pub read_ahead: Option<f64>,
    pub ra_th: f64,
    pub ra_lead: f64,
    pub ra_time: f64,
    pub words_led: bool,
    pub silent_for: f64,
    pub wl_line: bool,
    pub wl_words: f64,
    pub wl_lead: f64,
    pub wl_known: bool,
    pub gap_est: f64,
    pub pair_prior: f64,
    pub done_prior: f64,
    pub str_: f64,
    pub shape_tol: f64,
    pub max_hist: usize,
    pub pat_str: f64,
    pub pat_str2: f64,
    pub once_lead: f64,
    pub once_all: bool,
    pub once_th: f64,
    pub pat_overall: bool,
}
impl Default for ClockOpts {
    fn default() -> Self {
        ClockOpts {
            early: 1.0,
            lat: 0.95,
            wt: 0.5,
            ins: -0.6,
            mis: -1.0,
            r: 4,
            rend: 5,
            d: 16,
            gam: 0.3,
            skip: 0.08,
            t_next: -0.3,
            t_same: -0.6,
            t_pair: -1.2,
            t_jump: -3.0,
            t_rep: -1.5,
            p_th: 0.45,
            margin: 2.5,
            margin_plan: 1.0,
            min_hits: 2.0,
            ahead: 0.25,
            lead: 0.0,
            dwell: 1.5,
            music_hold: 4.0,
            heard_hold: 8.0,
            max_quiet: 1.0,
            read_ahead: Some(0.0),
            ra_th: 0.5,
            ra_lead: 0.3,
            ra_time: 0.7,
            words_led: false,
            silent_for: 4.0,
            wl_line: false,
            wl_words: 2.0,
            wl_lead: 0.0,
            wl_known: false,
            gap_est: 0.7,
            pair_prior: 0.2,
            done_prior: 0.75,
            str_: 1.5,
            shape_tol: 1.0,
            max_hist: 1500,
            pat_str: 1.0,
            pat_str2: 3.0,
            once_lead: 0.6,
            once_all: false,
            once_th: 0.5,
            pat_overall: false,
        }
    }
}
/// How the words of the speech service in use come (SongClock.tuning)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    pub lat: f64,
    pub max_quiet: f64,
    pub words_led: bool,
    pub wl_line: bool,
    pub wl_known: bool,
}
impl ClockOpts {
    /// `Object.assign(opts, SongClock.tuning(model))`
    pub fn tune(&mut self, t: &Tuning) {
        self.lat = t.lat;
        self.max_quiet = t.max_quiet;
        self.words_led = t.words_led;
        self.wl_line = t.wl_line;
        self.wl_known = t.wl_known;
    }
}

/// a move: { to, why } (why: "music" by time, "sung" / "back" by words)
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ClockMove {
    pub to: usize,
    pub why: &'static str,
}
/// passesOf: { k, passes, words, len }
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Passes {
    pub k: usize,
    pub passes: u32,
    pub words: usize,
    pub len: usize,
}

#[derive(Debug, Clone, Copy)]
struct LinePos {
    r: i64,
    i: i64,
    n: i64,
}
#[derive(Debug, Clone)]
struct Hist {
    w: String,
    t: f64,
    tentative: bool,
    pos: usize,
    sent_id: u64,
    prev_cur: Vec<f64>,
    prev_last_t: Option<f64>,
    bk: Vec<i32>,
}
#[derive(Debug, Clone, Copy)]
struct Anchor {
    p: usize,
    t: f64,
    tent: bool,
}
#[derive(Debug, Clone)]
struct Visit {
    k: usize,
    g: usize,
    x0: Option<usize>,
    anchors: Vec<Anchor>,
    pass: u32,
    start: Option<f64>,
    next_start: Option<f64>,
}
#[derive(Debug, Clone, Copy)]
struct Tm {
    w_in: f64,
    lam: f64,
    gap: Option<f64>,
    hold: Option<f64>,
}
#[derive(Debug)]
struct Analysis {
    g_best: Vec<f64>,
    visits: Vec<Visit>,
    head: Option<usize>,
}
#[derive(Debug, Clone)]
struct Again {
    overall: bool,
    p: [Option<f64>; 3],
}
#[derive(Debug, Clone)]
struct Plan {
    i: i64,
    x0: Option<usize>,
    to: usize,
    at: f64,
    end: f64,
    why: &'static str,
    p: f64,
    m: &'static str,
}
#[derive(Debug, Clone, Copy)]
struct NextProb {
    k: usize,
    p: f64,
    why: &'static str,
}
#[derive(Debug, Clone, Copy, Default)]
struct Ctx {
    pair: Option<usize>,
    ret: Option<usize>,
    done: Option<usize>,
    fwd: i64,
}
#[derive(Debug, Clone)]
enum TlKind {
    Gen,
    Tmpl { anchors: Vec<Anchor>, wk: usize },
    Shape { anchors: Vec<Anchor>, wk: usize },
}
/// _timeline's T: the time of each word of v's slide from its first, as a function of the word's place
#[derive(Debug, Clone)]
struct Timeline {
    kind: TlKind,
    vk: usize,
    tm: Tm,
    hold: f64,
    model: &'static str,
    next: Option<f64>,
}

/// `/ ×(\d+)\s*$/`: the number of a «×N» at the end of a line, and where the mark starts (bytes)
fn mark(l: &str) -> Option<(usize, &str)> {
    let t = l.trim_end_matches(is_js_space);
    let digits = t.len() - t.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return None;
    }
    let before = &t[..t.len() - digits];
    before.strip_suffix(" ×").map(|b| (b.len(), &t[t.len() - digits..]))
}
/// `String(l).replace(/ ×\d+\s*$/, '')`
fn bare(l: &str) -> &str {
    mark(l).map_or(l, |(at, _)| &l[..at])
}
/// A word of a song's line or of the singing, as the clock compares them: without «و» in front (Google often drops it,
/// or the singer does: «انت وعدت» for «وإنت وعدت», 4 Dec)
fn clock_tok(w: &str) -> String {
    match w.strip_prefix('و') {
        Some(r) if jlen(w) > 2 => soft(r),
        _ => soft(w),
    }
}
/// how well a word heard fits a word of the song: 2 the same, less for a letter or two off, -1 another word
fn clock_sim(a: &str, b: &str) -> f64 {
    if a == b {
        return 2.0;
    }
    let (la, lb) = (jlen(a), jlen(b));
    if la >= 4 && lb >= 4 && la.abs_diff(lb) <= 1 && edit_dist(a, b) <= 1 {
        return 1.2;
    }
    if la >= 6 && lb >= 6 && la.abs_diff(lb) <= 2 && edit_dist(a, b) <= 2 {
        return 0.8;
    }
    if la == 3 && lb == 3 && a.encode_utf16().next() == b.encode_utf16().next() && edit_dist(a, b) <= 1 {
        return 0.8;
    }
    -1.0
}
fn words_of_line(l: &str) -> Vec<String> {
    qtokens(bare(l)).iter().map(|w| clock_tok(w)).filter(|w| !w.is_empty()).collect()
}
/// the middle of the last 30 (d with fewer than 3)
fn med(a: &[f64], d: f64) -> f64 {
    if a.len() < 3 {
        return d;
    }
    let mut c = a[a.len().saturating_sub(30)..].to_vec();
    c.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    c[c.len() >> 1]
}
/// JS `arr[p]` for a place that may be NaN, negative or past the end
fn at_pos<T: Copy>(v: &[T], p: f64) -> Option<T> {
    if p >= 0.0 && p.fract() == 0.0 && (p as usize) < v.len() { Some(v[p as usize]) } else { None }
}

pub struct SongClock {
    pub opts: ClockOpts,
    /// SongClock.patterns (set by the console): read when a song is loaded
    pub patterns: Option<Arc<SongPatterns>>,
    pub id: Option<i64>,
    pub slides: Vec<Slide>,
    /// the slide up (-1: none)
    pub i: i64,
    /// each slide's lines as the patterns name them
    pub keys: Vec<String>,
    /// what the last move by the clock was based on (debugging, as the JS's this.meta)
    pub meta: Option<Value>,
    pub start_slide: Option<usize>,
    e: Vec<Vec<u32>>,
    vocab: Vec<String>,
    in_df: Vec<bool>,
    w_of: Vec<f64>,
    marked: Vec<bool>,
    last_known: Vec<bool>,
    part_of: Vec<f64>,
    again: Vec<Option<Again>>,
    usual: Vec<Option<f64>>,
    line_of: Vec<Vec<LinePos>>,
    shape: Vec<Vec<Option<usize>>>,
    line_start: Vec<Vec<Option<usize>>>,
    off: Vec<usize>,
    pre: usize,
    ns: usize,
    slide_of: Vec<usize>,
    pos_of: Vec<usize>,
    grp: Vec<usize>,
    g: usize,
    next_of: Vec<i64>,
    prev_of: Vec<i64>,
    cur: Vec<f64>,
    hist: Vec<Hist>,
    sent: Vec<(String, f64)>,
    sent_id: u64,
    last_t: Option<f64>,
    music_at: f64,
    heard_at: f64,
    moved_at: f64,
    moved_by: Option<&'static str>,
    from: i64,
    quiet: f64,
    screen_start: Option<f64>,
    cache: Option<Arc<Analysis>>,
    wt_: Option<f64>,
    plan: Option<Plan>,
    cand: Option<Vec<NextProb>>,
    cand_x: Option<usize>,
    pred_from: Option<usize>,
    pred_end: Option<f64>,
    tm: Option<Tm>,
    last_model: &'static str,
    last_end: f64,
    last_next: f64,
    tl: Option<Timeline>,
}

impl Default for SongClock {
    fn default() -> Self {
        SongClock::new(None)
    }
}

impl SongClock {
    pub fn new(opts: Option<ClockOpts>) -> SongClock {
        let mut c = SongClock {
            opts: opts.unwrap_or_default(),
            patterns: None,
            id: None,
            slides: Vec::new(),
            i: -1,
            keys: Vec::new(),
            meta: None,
            start_slide: None,
            e: Vec::new(),
            vocab: Vec::new(),
            in_df: Vec::new(),
            w_of: Vec::new(),
            marked: Vec::new(),
            last_known: Vec::new(),
            part_of: Vec::new(),
            again: Vec::new(),
            usual: Vec::new(),
            line_of: Vec::new(),
            shape: Vec::new(),
            line_start: Vec::new(),
            off: Vec::new(),
            pre: 0,
            ns: 0,
            slide_of: Vec::new(),
            pos_of: Vec::new(),
            grp: Vec::new(),
            g: 0,
            next_of: Vec::new(),
            prev_of: Vec::new(),
            cur: Vec::new(),
            hist: Vec::new(),
            sent: Vec::new(),
            sent_id: 0,
            last_t: None,
            music_at: -1e9,
            heard_at: -1e9,
            moved_at: -1e9,
            moved_by: None,
            from: -1,
            quiet: 0.0,
            screen_start: None,
            cache: None,
            wt_: None,
            plan: None,
            cand: None,
            cand_x: None,
            pred_from: None,
            pred_end: None,
            tm: None,
            last_model: "",
            last_end: 0.0,
            last_next: 0.0,
            tl: None,
        };
        c.reset();
        c
    }
    /// the slides' keys as the patterns name them (a slide's lines, normalized, joined by /)
    pub fn slide_key<S: AsRef<str>>(lines: &[S]) -> String {
        lines.iter().map(|l| normalize(bare(l.as_ref()))).collect::<Vec<String>>().join("/")
    }
    /// The order a slide's lines are sung in: «×N» at the end of a line sings the lines since the mark before it (or the
    /// start of the slide) N times; a slide with none, once. -> [line number, …]
    pub fn order<S: AsRef<str>>(lines: &[S]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut from = 0;
        for (j, l) in lines.iter().enumerate() {
            let m = mark(l.as_ref());
            if m.is_none() && j + 1 < lines.len() {
                continue;
            }
            let n = m.map_or(1, |(_, d)| d.parse::<u64>().unwrap_or(u64::MAX).clamp(1, 4)) as usize;
            for _ in 0..n {
                out.extend(from..=j);
            }
            from = j + 1;
        }
        out
    }
    /// How the words of the speech service in use come (its model's name): s from a word's end to when it first shows
    /// whole (6 Dec, the 20 songs: Soniox 0.95 in the middle, Chrome 0.6). (maxQuiet 0 with Soniox, 6 Dec: in the 20 test
    /// songs 6 fewer wrong moves and one more on time.) Words lead with the last line: Soniox and the church models only.
    pub fn tuning(model: &str) -> Tuning {
        let m = model.to_ascii_lowercase();
        let on = m.contains("soniox") || m.contains("church model") || m.contains("sameh's ai speech model");
        let (lat, max_quiet) = if m.contains("google") { (0.6, 1.0) } else { (0.95, 0.0) };
        Tuning { lat, max_quiet, words_led: on, wl_line: on, wl_known: on }
    }
    pub fn reset(&mut self) {
        self.id = None;
        self.slides.clear();
        self.i = -1;
        self.e.clear();
        self.ns = 0;
        self.cur.clear();
        self.hist.clear();
        self.sent.clear();
        self.sent_id = 0;
        self.last_t = None;
        self.music_at = -1e9;
        self.heard_at = -1e9;
        self.moved_at = -1e9;
        self.moved_by = None;
        self.from = -1;
        self.quiet = 0.0;
        self.screen_start = None;
        self.cache = None;
        self.wt_ = None;
        self.plan = None;
        self.cand = None;
        self.cand_x = None;
        self.meta = None;
        self.pred_from = None;
        self.pred_end = None;
    }
    pub fn stop(&mut self) {
        self.reset();
    }
    fn load(&mut self, id: i64, slides: &[Slide]) {
        self.reset();
        self.id = Some(id);
        self.slides = slides.to_vec();
        let mut word_id: HashMap<String, u32> = HashMap::new();
        let mut vocab: Vec<String> = Vec::new();
        let mut idof = |w: String, vocab: &mut Vec<String>| -> u32 {
            *word_id.entry(w.clone()).or_insert_with(|| {
                vocab.push(w);
                vocab.len() as u32 - 1
            })
        };
        let mut e: Vec<Vec<u32>> = Vec::new();
        let mut line_of: Vec<Vec<LinePos>> = Vec::new();
        for sl in slides {
            let mut ws = Vec::new();
            let mut lo = Vec::new();
            for (r, j) in SongClock::order(&sl.lines).into_iter().enumerate() {
                let w = words_of_line(&sl.lines[j]);
                let n = w.len() as i64;
                for (i, x) in w.into_iter().enumerate() {
                    ws.push(idof(x, &mut vocab));
                    lo.push(LinePos { r: r as i64, i: i as i64, n });
                }
            }
            e.push(ws);
            line_of.push(lo);
        }
        self.keys = slides.iter().map(|sl| SongClock::slide_key(&sl.lines)).collect();
        self.marked = slides.iter().map(|sl| sl.lines.iter().any(|l| mark(l).is_some())).collect();
        // (the slide's last line sung twice in it, by «×N»)
        self.last_known = slides
            .iter()
            .map(|sl| {
                let od = SongClock::order(&sl.lines);
                od.len() > 1 && od.last().is_some_and(|l| od.iter().position(|x| x == l).is_some_and(|p| p < od.len() - 1))
            })
            .collect();
        self.part_of = slides.iter().map(|sl| sl.part.unwrap_or(0.0)).collect(); // (its verse or chorus, in the order sung)
        // (song patterns) for each slide: how likely it is sung again after its 1st, 2nd, 3rd time (its performances, drawn
        // a little toward the rate over all songs), and the number of times in a row it is most often sung; None: no pattern
        let p = self.patterns.clone();
        let pat = p.as_ref().and_then(|p| p.songs.get(&id.to_string()));
        let o = self.opts;
        self.again = (0..slides.len())
            .map(|k| {
                let ov = p.as_ref().and_then(|p| p.overall.as_ref()).and_then(|ov| if self.marked[k] { ov.marked.as_ref() } else { ov.unmarked.as_ref() });
                let pr = [ov.and_then(|r| r.again1), ov.and_then(|r| r.again2), ov.and_then(|r| r.again3)];
                let l = pat.and_then(|pt| pt.slides.get(&self.keys[k])).filter(|l| !l.is_empty());
                let Some(l) = l else {
                    return (pr[0].is_some() && o.pat_overall).then(|| Again { overall: true, p: pr });
                };
                let a = o.pat_str;
                let mut ps = [None; 3];
                for n in 1..=3 {
                    let nf = n as f64;
                    let at = l.iter().filter(|&&x| x >= nf).count() as f64;
                    let more = l.iter().filter(|&&x| x > nf).count() as f64;
                    let q = pr[n - 1].unwrap_or(0.3);
                    ps[n - 1] = Some(if at + a > 0.0 { (more + a * q) / (at + a) } else { q });
                }
                Some(Again { overall: false, p: ps })
            })
            .collect();
        self.usual = (0..slides.len())
            .map(|k| {
                let l = pat.and_then(|pt| pt.slides.get(&self.keys[k])).filter(|l| !l.is_empty())?;
                let mut c: Vec<(f64, usize)> = Vec::new();
                for &x in l {
                    match c.iter_mut().find(|(v, _)| *v == x) {
                        Some(e) => e.1 += 1,
                        None => c.push((x, 1)),
                    }
                }
                c.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal)));
                c.first().map(|x| x.0)
            })
            .collect();
        // each slide's lines (in the order sung): how many words, where each starts
        self.shape = line_of
            .iter()
            .map(|lo| {
                let mut c: Vec<Option<usize>> = Vec::new();
                for x in lo {
                    let r = x.r as usize;
                    if c.len() <= r {
                        c.resize(r + 1, None);
                    }
                    c[r] = Some(x.n as usize);
                }
                c
            })
            .collect();
        self.line_start = line_of
            .iter()
            .map(|lo| {
                let mut st: Vec<Option<usize>> = Vec::new();
                for (p, x) in lo.iter().enumerate() {
                    if x.i == 0 {
                        let r = x.r as usize;
                        if st.len() <= r {
                            st.resize(r + 1, None);
                        }
                        st[r] = Some(p);
                    }
                }
                st
            })
            .collect();
        self.off.clear();
        let mut n = 0;
        for x in &e {
            self.off.push(n);
            n += x.len();
        }
        self.pre = n;
        self.ns = n + 1;
        self.slide_of = vec![0; n];
        self.pos_of = vec![0; n];
        for (k, x) in e.iter().enumerate() {
            for p in 0..x.len() {
                self.slide_of[self.off[k] + p] = k;
                self.pos_of[self.off[k] + p] = p;
            }
        }
        let mut by_key: HashMap<&str, usize> = HashMap::new();
        self.grp = self
            .keys
            .iter()
            .map(|k| {
                let next = by_key.len();
                *by_key.entry(k.as_str()).or_insert(next)
            })
            .collect();
        self.g = by_key.len();
        // a word counts for more the fewer slides have it (a short word, little)
        let mut df: Vec<(u32, f64)> = Vec::new();
        let mut df_at: HashMap<u32, usize> = HashMap::new();
        let mut seen: HashSet<usize> = HashSet::new();
        for (k, x) in e.iter().enumerate() {
            if !seen.insert(self.grp[k]) {
                continue;
            }
            let mut once: Vec<u32> = Vec::new();
            for &w in x {
                if !once.contains(&w) {
                    once.push(w);
                }
            }
            for w in once {
                match df_at.get(&w) {
                    Some(&i) => df[i].1 += 1.0,
                    None => {
                        df_at.insert(w, df.len());
                        df.push((w, 1.0));
                    }
                }
            }
        }
        let gl = js_log(self.g as f64 + 1.0);
        self.w_of = vec![f64::NAN; vocab.len()];
        self.in_df = vec![false; vocab.len()];
        for &(w, d) in &df {
            let short = jlen(&vocab[w as usize]) <= 2;
            self.w_of[w as usize] =
                (if short { 0.5 } else { 1.0 }) * jmax(0.3, jmin(1.0, js_log((self.g as f64 + 1.0) / (d + 0.5)) / gl + 0.15));
            self.in_df[w as usize] = true;
        }
        self.next_of = (0..e.len()).map(|k| (k + 1..e.len()).find(|&j| !e[j].is_empty()).map_or(-1, |j| j as i64)).collect();
        self.prev_of = (0..e.len()).map(|k| (0..k).rev().find(|&j| !e[j].is_empty()).map_or(-1, |j| j as i64)).collect();
        self.cur = vec![NEG; self.ns];
        self.cur[self.pre] = 0.0;
        self.e = e;
        self.vocab = vocab;
        self.line_of = line_of;
    }
    /// a song went up (slides in the order sung), at slide i; now in seconds
    pub fn start(&mut self, id: i64, slides: &[Slide], i: usize, now: f64) {
        if self.id != Some(id) || self.slides.len() != slides.len() {
            self.load(id, slides);
        }
        self.start_slide = Some(i);
        self.moved(i as i64, now, "start");
    }

    // ---- the words heard, lined up with the song
    fn trans(&self, j: usize, k: usize) -> f64 {
        let o = &self.opts;
        // (a slide with the same words as the next, or as itself, elsewhere in the song: the same, a little less likely)
        let nx = self.next_of[j];
        if k as i64 == nx {
            return o.t_next;
        }
        if nx >= 0 && self.keys[k] == self.keys[nx as usize] {
            return o.t_next - 0.6;
        }
        if k == j {
            return o.t_same;
        }
        if self.keys[k] == self.keys[j] {
            return o.t_same - 0.6;
        }
        if k as i64 == self.prev_of[j] {
            return o.t_pair;
        }
        o.t_jump
    }
    fn adv(&self, d: f64, m: f64) -> f64 {
        let ex = jmax(1.0, m);
        let tol = 0.6 + 0.35 * ex;
        -self.opts.skip * (d - 1.0) - self.opts.gam * jmax(0.0, (d - ex).abs() - tol)
    }
    fn cross(&self, skipped: f64, m: f64) -> f64 {
        let d = skipped + 1.0;
        let ex = jmax(1.0, m);
        let tol = 0.6 + 0.35 * ex;
        -self.opts.skip * skipped - self.opts.gam * jmax(0.0, d - ex - tol)
    }
    fn step(&mut self, w: &str, t: f64, tentative: bool, pos: usize) {
        let o = self.opts;
        let (ns, pre) = (self.ns, self.pre);
        let mut nx = vec![NEG; ns];
        let mut bk = vec![-1i32; ns];
        let dt = self.last_t.map_or(0.0, |l| jmax(0.0, t - l));
        let m = dt / self.wt();
        let wl = jlen(w);
        let em: Vec<f64> = self
            .vocab
            .iter()
            .enumerate()
            .map(|(u, us)| {
                if !self.in_df[u] {
                    return f64::NAN;
                }
                let mut s = clock_sim(w, us);
                if s < 0.0 && tentative && wl >= 3 && jlen(us) > wl && us.starts_with(w) {
                    s = 0.8; // (half a word, still being said)
                }
                if s > 0.0 { s * self.w_of[u] } else { o.mis }
            })
            .collect();
        let cur = &self.cur;
        let mut put = |s: usize, v: f64, from: usize| {
            if v > nx[s] {
                nx[s] = v;
                bk[s] = from as i32;
            }
        };
        put(pre, cur[pre] - 0.3, pre);
        let n = self.e.len();
        let alive = |x: f64| x > NEG / 2.0;
        for k in 0..n {
            let e = &self.e[k];
            let l = e.len();
            for p in 0..l {
                let s = self.off[k] + p;
                let ev = em[e[p] as usize];
                if alive(cur[s]) {
                    put(s, cur[s] + o.ins, s);
                }
                let mut d = 1;
                while d <= o.d && d <= p {
                    let f = s - d;
                    if alive(cur[f]) {
                        put(s, cur[f] + ev + self.adv(d as f64, m), f);
                    }
                    d += 1;
                }
                // a line (or two) of the slide sung once more than written: from near the end of this line or of the next
                // two back to its start
                let lo = &self.line_of[k];
                let x = lo[p];
                if x.i == 0 {
                    let mut q = p;
                    while q < l && lo[q].r <= x.r + 2 {
                        if !(lo[q].i < lo[q].n - 2 || !alive(cur[self.off[k] + q])) {
                            put(s, cur[self.off[k] + q] + ev + o.t_rep, self.off[k] + q);
                        }
                        q += 1;
                    }
                }
                if p < o.r {
                    if alive(cur[pre]) {
                        put(s, cur[pre] + ev + if Some(k) == self.start_slide { 0.0 } else { o.t_jump / 2.0 } - o.skip * p as f64, pre);
                    }
                    for j in 0..n {
                        let lj = self.e[j].len();
                        if lj == 0 {
                            continue;
                        }
                        let tr = self.trans(j, k);
                        for q in lj.saturating_sub(o.rend)..lj {
                            let f = self.off[j] + q;
                            if !alive(cur[f]) {
                                continue;
                            }
                            put(s, cur[f] + ev + tr + self.cross((lj - 1 - q + p) as f64, m), f);
                        }
                    }
                }
            }
        }
        let mut mx = NEG;
        for &v in &nx {
            if v > mx {
                mx = v;
            }
        }
        for v in nx.iter_mut() {
            if *v > NEG / 2.0 {
                *v -= mx;
            }
        }
        let prev_cur = std::mem::replace(&mut self.cur, nx);
        self.hist.push(Hist { w: w.to_string(), t, tentative, pos, sent_id: self.sent_id, prev_cur, prev_last_t: self.last_t, bk });
        if self.hist.len() > o.max_hist {
            let extra = self.hist.len() - o.max_hist;
            self.hist.drain(..extra);
        }
        self.last_t = Some(t);
        self.heard_at = jmax(self.heard_at, t);
        self.cache = None;
    }
    /// back to the state before the sentence's word at position pos
    fn rollback(&mut self, pos: usize) {
        while let Some(h) = self.hist.last() {
            if h.sent_id != self.sent_id || h.pos < pos {
                break;
            }
            if let Some(h) = self.hist.pop() {
                self.cur = h.prev_cur;
                self.last_t = h.prev_last_t;
                self.cache = None;
            }
        }
    }
    /// the sentence being heard, now: its words new or changed since the last time are lined up (their time: when each
    /// first showed as it is now, less the delay)
    fn update(&mut self, text: &str, now: f64, fin: bool) {
        if self.id.is_none() {
            return;
        }
        let old = std::mem::take(&mut self.sent);
        let w = Self::join(&old, qtokens(text).iter().map(|w| clock_tok(w)).filter(|w| !w.is_empty()).collect());
        let neu = self.times(&old, w, now);
        let mut c = 0;
        while c < old.len() && c < neu.len() && old[c].0 == neu[c].0 {
            c += 1;
        }
        // (a word lined up as the newest, maybe half a word, is lined up again)
        let tent = match self.hist.last() {
            Some(top) if top.sent_id == self.sent_id && top.tentative => top.pos,
            _ => usize::MAX,
        };
        let from = c.min(tent);
        self.rollback(from);
        // (the words lined up so far in this sentence may be fewer than 'from' when the text shrank)
        let done = match self.hist.last() {
            Some(last) if last.sent_id == self.sent_id => last.pos + 1,
            _ => 0,
        };
        let lat = self.opts.lat;
        for j in from.min(done)..neu.len() {
            let (s, t) = (neu[j].0.clone(), neu[j].1);
            self.step(&s, t - lat, !fin && j == neu.len() - 1, j);
        }
        self.sent = neu;
    }
    fn lcs(old: &[(String, f64)], w: &[String]) -> Vec<Vec<i32>> {
        let (n, m) = (old.len(), w.len());
        let mut l = vec![vec![0i32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                l[i][j] = if old[i].0 == w[j] { l[i + 1][j + 1] + 1 } else { l[i + 1][j].max(l[i][j + 1]) };
            }
        }
        l
    }
    /// the words of the sentence so far: the words before kept when the text now leaves them out (Chrome shows a sentence
    /// in pieces: after a piece it takes as said, only the next piece's words, and its finished sentence has them all
    /// again; 6 Dec, the 20 songs: the earlier piece was taken back each time, and came again at the end, all at once)
    fn join(old: &[(String, f64)], w: Vec<String>) -> Vec<String> {
        let (n, m) = (old.len(), w.len());
        if n < 2 || m == 0 {
            return w;
        }
        let l = Self::lcs(old, &w);
        let (mut i, mut j) = (0, 0);
        while i < n && j < m && old[i].0 != w[j] {
            if l[i + 1][j] >= l[i][j + 1] { i += 1 } else { j += 1 }
        }
        let keep = |k: usize, w: Vec<String>| old[..k].iter().map(|x| x.0.clone()).chain(w).collect::<Vec<String>>();
        // (no word in common: the next piece; its first word may be the last before, still being said then)
        if i >= n || j >= m {
            let last = &old[n - 1].0;
            let k = if jlen(last) < jlen(&w[0]) && w[0].starts_with(last.as_str()) { n - 1 } else { n };
            return keep(k, w);
        }
        if j == 0 && i >= 2 { keep(i, w) } else { w }
    }
    /// when each word of the sentence now (W) first showed: a word it had before keeps its time, though words before it
    /// changed (Chrome's finished sentence is often its words while being said with a word or two more, fewer or other:
    /// all the words after the change were taken as new, at once, and the slides' times learnt from them came out 0);
    /// a word new among them, between its neighbours' times; new at the end, now
    fn times(&self, old: &[(String, f64)], w: Vec<String>, now: f64) -> Vec<(String, f64)> {
        let (n, m) = (old.len(), w.len());
        let l = Self::lcs(old, &w);
        let mut t: Vec<Option<f64>> = vec![None; m];
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if old[i].0 == w[j] {
                t[j] = Some(old[i].1);
                i += 1;
                j += 1;
            } else if l[i + 1][j] >= l[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
        let mut last = m;
        while last > 0 && t[last - 1].is_none() {
            last -= 1;
        }
        // (new at the end: several at once were sung at the song's pace, the last just now; Chrome's finished sentence
        // sometimes brings words of 20 s it never showed while they were sung)
        let pace = self.wt();
        let t_prev = if last > 0 { t[last - 1].unwrap_or(f64::NAN) } else { self.last_t.map_or(-1e9, |l| l + self.opts.lat) };
        for j in last..m {
            t[j] = Some(jmin(now, jmax(t_prev + 0.05 * (j - last + 1) as f64, now - (m - 1 - j) as f64 * pace)));
        }
        for j in 0..last {
            if t[j].is_some() {
                continue;
            }
            let mut a = j as i64 - 1;
            while a >= 0 && t[a as usize].is_none() {
                a -= 1;
            }
            let mut b = j + 1;
            while b < m && t[b].is_none() {
                b += 1;
            }
            let tb = t[b].unwrap_or(f64::NAN);
            let ta = if a >= 0 { t[a as usize].unwrap_or(f64::NAN) } else { tb };
            t[j] = Some(ta + (tb - ta) * (j as i64 - a) as f64 / (b as i64 - a) as f64);
        }
        for j in 1..m {
            if t[j].unwrap_or(f64::NAN) < t[j - 1].unwrap_or(f64::NAN) {
                t[j] = t[j - 1];
            }
        }
        w.into_iter().zip(t).map(|(s, t)| (s, t.unwrap_or(f64::NAN))).collect()
    }
    /// the words of the sentence being said (all of it so far), now in seconds -> a move or None
    pub fn words(&mut self, text: &str, now: f64) -> Option<ClockMove> {
        self.update(text, now, false);
        self.decide(now)
    }
    /// the sentence is over (its words as they ended, when it ended; now None: as last heard)
    pub fn ended(&mut self, text: &str, now: Option<f64>) {
        match now {
            Some(now) => self.update(text, now, true),
            None => {
                if let Some(h) = self.hist.last() {
                    if h.tentative && h.sent_id == self.sent_id {
                        let (w, t, pos) = (h.w.clone(), h.t, h.pos);
                        self.rollback(pos);
                        self.step(&w, t, false, pos);
                    }
                }
            }
        }
        self.sent_id += 1;
        self.sent.clear();
    }
    /// the music meter's level (m.music)
    pub fn music(&mut self, music: Option<f64>, now: f64) {
        if music.is_some_and(|m| m >= 0.5) {
            self.music_at = now;
        }
    }
    // ---- what the words say: the path, the slides sung so far, the song's pace
    fn wt(&self) -> f64 {
        match self.wt_ {
            Some(w) if w != 0.0 && !w.is_nan() => w,
            _ => self.opts.wt,
        }
    }
    fn analyse(&mut self) -> Arc<Analysis> {
        if let Some(c) = &self.cache {
            return c.clone();
        }
        let o = self.opts;
        let n = self.hist.len();
        let (mut b, mut bv) = (self.pre, NEG);
        for s in 0..self.ns {
            if self.cur[s] > bv {
                bv = self.cur[s];
                b = s;
            }
        }
        let mut g_best = vec![NEG; self.g];
        for s in 0..self.pre {
            let g = self.grp[self.slide_of[s]];
            if self.cur[s] > g_best[g] {
                g_best[g] = self.cur[s];
            }
        }
        let mut path = vec![0usize; n];
        let mut s = b;
        for x in (0..n).rev() {
            path[x] = s;
            let p = self.hist[x].bk.get(s).copied().unwrap_or(-1);
            s = if p < 0 { self.pre } else { p as usize };
        }
        // the visits: a slide's words from (near) its start on, until another slide or the same from its start again
        let mut visits: Vec<Visit> = Vec::new();
        let mut last_p: i64 = -1;
        for x in 0..n {
            let st = path[x];
            if st == self.pre {
                continue;
            }
            let (k, p) = (self.slide_of[st], self.pos_of[st]);
            let h = &self.hist[x];
            let ek = &self.vocab[self.e[k][p] as usize];
            let fit = clock_sim(&h.w, ek) > 0.0 || (h.tentative && jlen(&h.w) >= 3 && ek.starts_with(h.w.as_str()));
            let lk = self.e[k].len() as i64;
            let new_visit = visits.last().is_none_or(|v| v.k != k) || (p < o.r && last_p >= lk - o.rend as i64 && (p as i64) < last_p);
            if new_visit {
                let g = self.grp[k];
                let pass = visits.last().filter(|pv| pv.g == g).map_or(1, |pv| pv.pass + 1);
                visits.push(Visit { k, g, x0: Some(x), anchors: Vec::new(), pass, start: None, next_start: None });
            }
            last_p = p as i64;
            if fit {
                if let Some(v) = visits.last_mut() {
                    v.anchors.push(Anchor { p, t: h.t, tent: h.tentative });
                }
            }
        }
        // the song's timing, from the words heard on each visit: seconds from a word to the next in a line, from a line's
        // start to the next line's, a line's last word held
        let (mut w_in, mut lam, mut hold, mut pace) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for vv in &visits {
            let (lo, an) = (&self.line_of[vv.k], &vv.anchors);
            for a in 1..an.len() {
                let (aa, bb) = (an[a - 1], an[a]);
                let (la, lb) = (lo[aa.p], lo[bb.p]);
                let dp = bb.p as f64 - aa.p as f64;
                let dtt = bb.t - aa.t;
                if la.r == lb.r && dp >= 1.0 && dp <= 2.0 && dtt > 0.1 && dtt / dp < 2.5 && lb.i < lb.n - 1 {
                    w_in.push(dtt / dp);
                }
                if la.r == lb.r && dp == 1.0 && lb.i == lb.n - 1 && dtt > 0.1 && dtt < 5.0 {
                    hold.push(dtt);
                }
                if lb.r == la.r + 1 && lb.i == 0 && la.i == 0 && dtt > 1.0 && dtt < 12.0 {
                    lam.push(dtt);
                }
            }
            // (the pace for lining words up, across lines too: a slow hymn's words are not taken as skipped)
            let wh: Vec<&Anchor> = an.iter().filter(|x| !x.tent).collect();
            for a in 1..wh.len() {
                let dp = wh[a].p as f64 - wh[a - 1].p as f64;
                let dtt = wh[a].t - wh[a - 1].t;
                if dp >= 1.0 && dp <= 3.0 && dtt / dp > 0.15 && dtt / dp < 4.0 {
                    pace.push(dtt / dp);
                }
            }
        }
        let mut tm = Tm { w_in: med(&w_in, 0.84), lam: med(&lam, 3.96), gap: None, hold: None };
        if pace.len() >= 4 {
            self.wt_ = Some(jmax(0.3, jmin(2.5, med(&pace, 0.5))));
        }
        // (when each visit began, worked back from its first word heard; the time from a slide's last word to the next's start)
        let mut gaps = Vec::new();
        for u in 0..visits.len() {
            let f = visits[u].anchors.iter().find(|x| !x.tent).or(visits[u].anchors.first()).copied();
            let start = f.map(|f| f.t - (f.p as f64 + 1.0) * tm.w_in);
            visits[u].start = start;
            let Some(start) = start else { continue };
            if u == 0 {
                continue;
            }
            visits[u - 1].next_start = Some(start);
            let pv = &visits[u - 1];
            let la = pv.anchors.iter().filter(|x| !x.tent).next_back();
            if let (Some(la), Some(f)) = (la, f) {
                if la.p + 1 == self.e[pv.k].len() && f.p <= 2 {
                    gaps.push(start - la.t);
                }
            }
        }
        tm.gap = Some(jmax(0.0, jmin(2.0, med(&gaps, 0.9))));
        tm.hold = Some(med(&hold, tm.w_in + 0.3) - tm.w_in);
        self.tm = Some(tm);
        let head = if visits.is_empty() { None } else { Some(visits.len() - 1) };
        let a = Arc::new(Analysis { g_best, visits, head });
        self.cache = Some(a.clone());
        a
    }

    /// how likely each slide is to come after visit vi (the slides sung so far): likeliest first. The ways a song goes
    /// on, each learnt from the song itself (from a guess before it shows): same (the slide once more: «1 1 2 2»), done
    /// (back on the first of two slides sung as a pair, the second again), pair (the slide before once more: «1 2 [1] 2»),
    /// ret (back to the slide the singing went back to before: «2 1 3 1 4 1»), fwd (on: the next, or the first not sung).
    fn next_probs(&self, visits: &[Visit], vi: usize) -> Vec<NextProb> {
        let v = &visits[vi];
        let real: Vec<&Visit> = visits.iter().enumerate().filter(|(i, x)| *i == vi || x.anchors.len() >= 2).map(|(_, x)| x).collect();
        let k = v.k;
        let marked = self.marked[k];
        let any_marked = self.marked.iter().any(|&m| m);
        let ctx = |a: usize| -> Ctx {
            let x = real[a];
            let pv = a.checked_sub(1).map(|i| real[i]);
            let ppv = a.checked_sub(2).map(|i| real[i]);
            let pppv = a.checked_sub(3).map(|i| real[i]);
            let mut c = Ctx::default();
            // (two slides of one verse or chorus)
            if let Some(pv) = pv {
                let twice = matches!((ppv, pppv), (Some(pp), Some(ppp)) if pp.g == x.g && ppp.k == pv.k);
                if x.pass == 1 && pv.k as i64 == self.prev_of[x.k] && self.part_of[pv.k] == self.part_of[x.k] && !twice {
                    c.pair = Some(pv.g);
                }
            }
            // the slide gone back to: the newest visit that went back to a slide sung before (not the slide before it)
            let mut r: Option<&Visit> = None;
            let mut b = a;
            while b >= 1 {
                let (y, z) = (real[b], real[b - 1]);
                if y.g != z.g && y.k < z.k && y.k as i64 != self.prev_of[z.k] && real[..b - 1].iter().any(|w| w.g == y.g) {
                    r = Some(y);
                    break;
                }
                b -= 1;
            }
            if let Some(r) = r.filter(|r| r.g != x.g) {
                c.ret = Some(r.g);
            }
            // (by the slides' places: a chorus written out again after each verse is the next slide, sung before or not)
            let mut front: i64 = -1;
            let mut sung: HashSet<usize> = HashSet::new();
            for y in &real[..=a] {
                front = front.max(y.k as i64);
                sung.insert(y.k);
            }
            let fresh = ((front + 1) as usize..self.e.len()).find(|&j| !self.e[j].is_empty() && !sung.contains(&j)).map_or(-1, |j| j as i64);
            let nx = self.next_of[x.k];
            if let Some(pv) = pv {
                if nx >= 0 && pv.g != x.g && pv.g == self.grp[nx as usize] && self.part_of[nx as usize] == self.part_of[x.k] {
                    c.done = Some(self.grp[nx as usize]);
                }
            }
            c.fwd = if nx >= 0 && !sung.contains(&(nx as usize)) { nx } else if fresh >= 0 { fresh } else { nx };
            c
        };
        // learnt from each visit and the one after it
        let (mut s1, mut s2, mut pr, mut rt, mut dn) = ([0f64; 2], [0f64; 2], [0f64; 2], [0f64; 2], [0f64; 2]);
        for a in 0..real.len().saturating_sub(1) {
            let (x, y, c) = (real[a], real[a + 1], ctx(a));
            let same = y.g == x.g;
            if !self.marked[x.k] {
                (if x.pass == 1 { &mut s1 } else { &mut s2 })[if same { 0 } else { 1 }] += 1.0;
            }
            if same {
                continue;
            }
            if let Some(d) = c.done {
                dn[if y.g == d { 0 } else { 1 }] += 1.0;
            }
            if let Some(p) = c.pair {
                pr[if y.g == p { 0 } else { 1 }] += 1.0;
            }
            if let Some(r) = c.ret {
                if !(c.pair.is_some_and(|p| y.g == p)) {
                    rt[if y.g == r { 0 } else { 1 }] += 1.0;
                }
            }
        }
        let o = &self.opts;
        let post = |prior: f64, c: [f64; 2]| (prior * o.str_ + c[0]) / (o.str_ + c[0] + c[1]);
        let mut p_same = if v.pass >= 2 {
            post(if marked { 0.02 } else { 0.12 }, s2)
        } else {
            post(if marked { 0.05 } else if any_marked { 0.15 } else { 0.4 }, s1)
        };
        if v.pass >= 3 {
            p_same = jmin(p_same, 0.08);
        }
        // (song patterns) the song's own rate for this slide, or the rate over all songs, in place of the guess; what this
        // singing has shown so far still counts (a church that sings every slide once)
        if let Some(ag) = self.again.get(k).and_then(Option::as_ref) {
            let idx = (v.pass.min(3) as usize).saturating_sub(1);
            if let Some(q) = ag.p[idx] {
                let c = if v.pass >= 2 { s2 } else { s1 };
                let st = if ag.overall { o.str_ } else { o.pat_str2 };
                p_same = (q * st + c[0]) / (st + c[0] + c[1]);
            }
        }
        let c = ctx(real.len() - 1);
        let mut left = 1.0 - p_same;
        let mut out = vec![NextProb { k, p: p_same, why: "same" }];
        let inst = |g: usize| -> usize {
            let ks: Vec<usize> = (0..self.grp.len()).filter(|&j| self.grp[j] == g).collect();
            ks.iter().copied().find(|&j| j > k).or(ks.last().copied()).unwrap_or(0)
        };
        if c.done.is_some() {
            let p = post(o.done_prior, dn) * left;
            out.push(NextProb { k: self.next_of[k].max(0) as usize, p, why: "done" });
            left -= p;
        }
        if let Some(g) = c.pair {
            let p = post(o.pair_prior * if any_marked { 0.6 } else { 1.0 }, pr) * left;
            out.push(NextProb { k: inst(g), p, why: "pair" });
            left -= p;
        }
        if let Some(g) = c.ret {
            let p = post(0.5, rt) * left;
            out.push(NextProb { k: inst(g), p, why: "ret" });
            left -= p;
        }
        if c.fwd >= 0 {
            out.push(NextProb { k: c.fwd as usize, p: left * 0.9, why: "fwd" });
        }
        // (two ways to the same slide: one)
        let mut by: Vec<(usize, NextProb)> = Vec::new();
        for x in out {
            let g = self.grp[x.k];
            match by.iter_mut().find(|(gg, _)| *gg == g) {
                Some((_, w)) => w.p += x.p,
                None => by.push((g, x)),
            }
        }
        let mut r: Vec<NextProb> = by.into_iter().map(|(_, x)| x).collect();
        r.sort_by(|x, y| y.p.partial_cmp(&x.p).unwrap_or(std::cmp::Ordering::Equal));
        r
    }
    /// the singer on the last line of visit h's slide (la: the newest word of it heard), its words sung before (twice in the
    /// slide by «×N», the slide sung again, or an earlier visit of the same words), and by the song's pace most of the
    /// slide gone by since it began (words skipped, the people singing alone: allowed)
    fn last_line(&self, hi: usize, la: Anchor, visits: &[Visit], need_known: bool, once: bool) -> bool {
        let h = &visits[hi];
        let lo = &self.line_of[h.k];
        let n = self.e[h.k].len();
        let Some(start) = h.start else { return false };
        if n == 0 || la.p >= lo.len() {
            return false;
        }
        let last_r = lo[n - 1].r;
        if lo[la.p].r != last_r {
            return false;
        }
        // (song patterns) a slide this song sings N times in a row: its last line counts on its Nth time, not before; a
        // slide it sings once, on its first time (once: the caller puts the next up as its last word is due)
        if let Some(u) = self.usual.get(h.k).copied().flatten() {
            if (h.pass as f64) < u {
                return false;
            }
        }
        if !once
            && need_known
            && !(self.last_known[h.k]
                || h.pass >= 2
                || visits.iter().enumerate().any(|(u, w)| u != hi && w.g == h.g && w.x0 < h.x0 && w.anchors.len() >= 2))
        {
            return false;
        }
        let mut pl = n - 1;
        while pl > 0 && lo[pl - 1].r == last_r {
            pl -= 1;
        }
        let tl = self.timeline(h, Some(hi), visits);
        la.t - start >= self.opts.ra_time * (tl.at(self, pl as f64) - tl.at(self, 0.0))
    }
    /// when the last word of visit vi is due to end (and the next slide's first word: last_next)
    fn end_of(&mut self, vi: usize, visits: &[Visit]) -> Option<f64> {
        let v = &visits[vi];
        let l = self.e[v.k].len();
        if v.anchors.is_empty() {
            return None;
        }
        let tl = self.timeline(v, Some(vi), visits);
        self.last_model = tl.model;
        // (from whole words: the newest may be half a word, shown before the word ends)
        let whole: Vec<Anchor> = v.anchors.iter().filter(|x| !x.tent).copied().collect();
        let use_ = if whole.is_empty() { v.anchors.clone() } else { whole };
        let mut off: Vec<f64> = use_[use_.len().saturating_sub(3)..].iter().map(|x| x.t - tl.at(self, x.p as f64)).collect();
        off.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let o = off[off.len() >> 1];
        self.last_end = o + tl.at(self, l as f64 - 1.0);
        self.last_next = match tl.next {
            Some(nx) => o + nx,
            None => self.last_end + self.tm.and_then(|t| t.gap).unwrap_or(f64::NAN),
        };
        self.tl = Some(tl);
        Some(self.last_end)
    }
    /// the time of each word of v's slide, from its first: as an earlier visit of the same slide went (its words heard,
    /// the ones between in step), else as a slide with lines as long went (a verse to the same tune), else by the song's
    /// line timing
    fn timeline(&self, v: &Visit, vi: Option<usize>, visits: &[Visit]) -> Timeline {
        let l = self.e[v.k].len();
        let tm = self.tm.unwrap_or(Tm { w_in: 0.84, lam: 3.96, gap: None, hold: None });
        let hold = tm.hold.unwrap_or(0.3);
        let base = |kind: TlKind, model: &'static str, next: Option<f64>| Timeline { kind, vk: v.k, tm, hold, model, next };
        for u in (0..visits.len()).rev() {
            let w = &visits[u];
            if Some(u) == vi || self.keys[w.k] != self.keys[v.k] || w.anchors.len() < 3 {
                continue;
            }
            let a = &w.anchors;
            if (a[a.len() - 1].p as i64) < l as i64 - 3 {
                continue;
            }
            let next = w.next_start.map(|ns| ns - a[0].t);
            return base(TlKind::Tmpl { anchors: a.clone(), wk: w.k }, "tmpl", next);
        }
        let sv = &self.shape[v.k];
        for u in (0..visits.len()).rev() {
            let w = &visits[u];
            if Some(u) == vi || self.keys[w.k] == self.keys[v.k] || w.anchors.len() < 4 {
                continue;
            }
            let sw = &self.shape[w.k];
            let lw = self.e[w.k].len();
            let a = &w.anchors;
            let differs = sv.iter().enumerate().any(|(r, nn)| match (nn, sw.get(r).copied().flatten()) {
                (Some(nn), Some(m)) => (*nn as f64 - m as f64).abs() > self.opts.shape_tol,
                _ => false, // (a hole is skipped; a number against a hole is NaN, never more)
            });
            if sv.len() != sw.len() || differs || (a[a.len() - 1].p as i64) < lw as i64 - 2 {
                continue;
            }
            let next = w.next_start.map(|ns| ns - a[0].t);
            return base(TlKind::Shape { anchors: a.clone(), wk: w.k }, "shape", next);
        }
        base(TlKind::Gen, "gen", None)
    }
    // ---- what to do now
    fn decide(&mut self, now: f64) -> Option<ClockMove> {
        if self.id.is_none() || self.i < 0 || self.hist.is_empty() {
            return self.by_time(now);
        }
        let an = self.analyse();
        let Some(hi) = an.head else { return self.by_time(now) };
        let h = &an.visits[hi];
        let o = self.opts;
        let gi = self.grp[self.i as usize];
        if now - self.moved_at < o.dwell {
            return None;
        }
        let plan = self.plan.clone().filter(|p| p.i == self.i);
        // the singer on another slide than the one up (not the slide just left by time, its end still being heard)
        let newest = h.anchors.last().map_or(-1e9, |a| a.t + o.lat);
        if h.g != gi && !(self.pred_from.is_some() && h.x0 == self.pred_from) && newest > self.moved_at {
            let hits = h.anchors.len();
            let mg = an.g_best[h.g] - an.g_best[gi];
            let mut info = json!({ "m": "words", "np": plan.as_ref().map_or("none".to_string(), |p| format!("{} {}", p.why, to_fixed_str(p.p, 2))),
                "hits": hits, "mg": to_fixed(mg, 1), "by": self.moved_by, "ago": to_fixed(now - self.moved_at, 1),
                "at": plan.as_ref().map(|p| to_fixed(p.at - now, 1)) });
            let why = if h.k as i64 == self.from && self.moved_by == Some("clock") { "back" } else { "sung" };
            // clearly, by its words
            if hits as f64 >= o.min_hits && mg >= o.margin {
                return self.go(h.k, why, info);
            }
            // the slide foreseen next, or one likely next, its first word heard: the words and the song agree
            if let Some(p) = &plan {
                if self.grp[p.to] == h.g && hits >= 1 && mg >= o.margin_plan {
                    return self.go(p.to, "sung", info);
                }
            }
            if hits >= 1 && mg >= o.margin_plan && self.cand.as_ref().is_some_and(|c| c.iter().any(|c| self.grp[c.k] == h.g && c.p >= 0.08)) {
                info["m"] = json!("cand");
                return self.go(h.k, why, info);
            }
        }
        // the singer on the slide up: when its end is due and it is clear which comes next, that goes up as its first
        // words are due (planned, so it holds while the words heard are unclear)
        if h.g == gi && !h.anchors.is_empty() {
            if h.x0 != self.pred_from {
                self.quiet = 0.0;
            }
            let end = self.end_of(hi, &an.visits);
            let nps = self.next_probs(&an.visits, hi);
            if h.x0 != self.cand_x {
                self.cand = Some(nps.clone());
                self.cand_x = h.x0;
            }
            match (end, nps.first()) {
                (Some(end), Some(np)) if np.why != "same" && np.p >= o.p_th => {
                    let la = h.anchors[h.anchors.len() - 1];
                    let nk = self.e[h.k].len() as f64;
                    let floor = la.t + 0.3 * (nk - 1.0 - la.p as f64);
                    let near = o.read_ahead.is_some_and(|ra| la.p as f64 >= nk - 1.0 - ra) && np.p >= o.ra_th;
                    // (6 Dec, the user: "when it hears the last line sung (for the second time ...), then go to the next
                    // slide", "only move when close to the entire slide has been sung twice (make allowance for many words
                    // not being said ...)", "listen to the last verse and close to when the last 2 words are being said,
                    // switch") (song patterns) a slide this song sings once, with no «×N»: the next goes up as its last word
                    // is due (onceAll: any slide on its first time that is likely not sung again, its pattern silent)
                    let usual = self.usual.get(h.k).copied().flatten();
                    let once = !self.last_known[h.k] && h.pass == 1 && (usual == Some(1.0) || (o.once_all && np.p >= o.once_th && usual.is_none()));
                    let wl = o.wl_line && !near && np.p >= o.ra_th && self.last_line(hi, la, &an.visits, o.wl_known, once);
                    if o.words_led && !near && !wl && now - self.heard_at < o.silent_for {
                        self.plan = None;
                    } else {
                        let sh = 1.0 - o.early; // (the Next slide slider moves every kind of move: 1 as here, each 1 more a second sooner)
                        let at = if wl {
                            let t2 = self.tl.clone();
                            let span = match &t2 {
                                Some(t2) => t2.at(self, nk - 1.0) - t2.at(self, jmax(0.0, nk - o.wl_words)),
                                None => f64::NAN,
                            };
                            jmax(end - (if once { o.once_lead } else { span }) - o.wl_lead + sh, la.t)
                        } else if near {
                            jmax(end - o.ra_lead, floor) + sh
                        } else {
                            jmax(jmax(self.last_next - o.lead, end - 0.3), floor) + sh
                        };
                        let m = if wl { "last line" } else if near { "word" } else { self.last_model };
                        self.plan = Some(Plan { i: self.i, x0: h.x0, to: np.k, at, end, why: np.why, p: np.p, m });
                    }
                }
                _ => self.plan = None,
            }
        }
        let pl = self.plan.clone().filter(|p| p.i == self.i);
        // (not on words heard before the slide up went up whose end was due before then: time alone moves it, once)
        if let Some(pl) = pl {
            if now >= pl.at && (h.x0 == pl.x0 || h.g != gi) && (pl.at >= self.moved_at - 0.5 || newest > self.moved_at) {
                self.pred_from = pl.x0;
                self.pred_end = Some(pl.end);
                let info = json!({ "m": pl.m, "end": pl.end, "np": format!("{} {}", pl.why, to_fixed_str(pl.p, 2)) });
                return self.go(pl.to, "music", info);
            }
        }
        if h.g != gi || h.anchors.is_empty() {
            return self.by_time(now);
        }
        None
    }
    fn go(&mut self, to: usize, why: &'static str, meta: Value) -> Option<ClockMove> {
        self.meta = Some(meta);
        self.plan = None;
        Some(ClockMove { to, why })
    }
    /// nothing of the slide up heard yet (moved on by time): the one after it by time too, once, while music is heard
    fn by_time(&mut self, now: f64) -> Option<ClockMove> {
        let o = self.opts;
        let screen_start = self.screen_start?;
        if self.i < 0 || self.moved_by != Some("clock") {
            return None;
        }
        if now - self.music_at > o.music_hold && now - self.heard_at > o.heard_hold {
            return None;
        }
        if self.quiet >= o.max_quiet {
            return None;
        }
        let l = self.e.get(self.i as usize).map_or(0, Vec::len);
        if l == 0 {
            return None;
        }
        let an = self.analyse();
        an.head?;
        let k = self.i as usize;
        let v = Visit { k, g: self.grp[k], x0: None, anchors: Vec::new(), pass: 1, start: None, next_start: None };
        let tl = self.timeline(&v, None, &an.visits);
        let end = screen_start + tl.at(self, l as f64 - 1.0) - tl.at(self, 0.0);
        if now < end + o.ahead + (1.0 - o.early) {
            return None;
        }
        let mut all = an.visits.clone();
        all.push(v);
        let vi = all.len() - 1;
        let np = *self.next_probs(&all, vi).first()?;
        if np.why == "same" || np.p < o.p_th {
            return None;
        }
        self.quiet += 1.0;
        self.screen_start = Some(end + o.gap_est);
        self.meta = Some(json!({ "m": "time", "end": end }));
        Some(ClockMove { to: np.k, why: "music" })
    }
    /// every quarter second
    pub fn tick(&mut self, now: f64) -> Option<ClockMove> {
        self.decide(now)
    }
    /// the slide up is now i (by: "clock" when this moved it by time; "sung" / "back" by words; "operator"; "start")
    pub fn moved(&mut self, i: i64, now: f64, by: &'static str) {
        if self.id.is_none() || i == self.i {
            return;
        }
        self.from = self.i;
        self.i = i;
        self.moved_at = now;
        self.moved_by = Some(by);
        if by == "clock" {
            self.screen_start = Some(self.pred_end.unwrap_or(now) + self.opts.gap_est);
            self.pred_end = None;
        } else {
            self.screen_start = None;
            self.quiet = 0.0;
            self.pred_from = None;
        }
    }
    /// how many times in a row slide k was sung (the clock's own count: the pass of its latest visit), how many of its
    /// words were heard on those passes, and its words: for learning the song's pattern (app.js learnSlide); None when it
    /// was not heard since `since` (seconds: when it went up, less a little for a late operator; -∞ for any time)
    pub fn passes_of(&mut self, k: usize, since: f64) -> Option<Passes> {
        let len = self.e.get(k)?.len();
        if self.grp.is_empty() || self.keys.is_empty() {
            return None;
        }
        let an = self.analyse();
        let g = self.grp[k];
        for i in (0..an.visits.len()).rev() {
            if an.visits[i].g != g {
                continue;
            }
            let a = &an.visits[i].anchors;
            if a.last().is_none_or(|x| x.t < since) {
                return None;
            }
            let mut words = 0;
            let mut j = i as i64;
            while j >= 0 && an.visits[j as usize].g == g {
                words += an.visits[j as usize].anchors.iter().filter(|x| !x.tent).count();
                j -= 1;
            }
            return Some(Passes { k, passes: an.visits[i].pass, words, len });
        }
        None
    }
}

impl Timeline {
    fn gen_at(&self, c: &SongClock, k: usize, p: f64) -> f64 {
        match at_pos(&c.line_of[k], p) {
            None => 0.0,
            Some(x) => x.r as f64 * self.tm.lam + x.i as f64 * self.tm.w_in + if x.i == x.n - 1 { self.hold } else { 0.0 },
        }
    }
    /// as visit w went: its words heard, the ones between in step; w's own word places
    fn tmpl(&self, c: &SongClock, a: &[Anchor], wk: usize, p: f64) -> f64 {
        let mut j = 0;
        while j + 1 < a.len() && a[j + 1].p as f64 <= p {
            j += 1;
        }
        let (aa, bb) = (a[j], a.get(j + 1));
        if p <= aa.p as f64 {
            return aa.t - a[0].t - (aa.p as f64 - p) * self.tm.w_in;
        }
        match bb {
            None => aa.t - a[0].t + self.gen_at(c, wk, p) - self.gen_at(c, wk, aa.p as f64),
            Some(bb) => aa.t - a[0].t + (bb.t - aa.t) * (p - aa.p as f64) / (bb.p as f64 - aa.p as f64),
        }
    }
    fn at(&self, c: &SongClock, p: f64) -> f64 {
        match &self.kind {
            TlKind::Gen => self.gen_at(c, self.vk, p),
            TlKind::Tmpl { anchors, wk } => self.tmpl(c, anchors, *wk, p),
            TlKind::Shape { anchors, wk } => {
                let Some(x) = at_pos(&c.line_of[self.vk], p) else { return 0.0 };
                let sw = &c.shape[*wk];
                let nw = sw.get(x.r as usize).copied().flatten().map_or(f64::NAN, |n| n as f64);
                let i2 = if x.i == x.n - 1 {
                    nw - 1.0
                } else if x.n > 1 {
                    js_round(x.i as f64 * (nw - 1.0) / (x.n as f64 - 1.0))
                } else {
                    0.0
                };
                let ls = c.line_start[*wk].get(x.r as usize).copied().flatten().map_or(f64::NAN, |n| n as f64);
                self.tmpl(c, anchors, *wk, ls + jmin(nw - 1.0, i2))
            }
        }
    }
}
