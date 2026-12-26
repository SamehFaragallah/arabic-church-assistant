//! The song of the video on the screen, and the slide of it being sung, for the phones (23 Dec 2026, the user: «when a
//! YouTube song is going, get the words from matching in the slides and translate that instead of translating live what
//! is heard»).
//!
//! The song is found from the video's title («موسيقى ترنيمة تمر السنين | طبقة2 | توزيع …»): the songs that have a name in
//! it as their title, its beginning or a line. One named beyond doubt is known as the video goes up; else the words heard
//! say which (many songs begin alike), or find a song the title does not name. Then a song clock of its own follows the
//! singing through that song's slides, and the server is told which slide is being sung and which sentences were the
//! song's (POST /api/sung, its shape at `sing_tell`): the phones get the slide as it is written, not the words as they
//! were heard. Two sentences or more in a row that are not the song's: somebody is speaking over it, and what is heard
//! goes to the phones as before, until the song is heard again.
//! With a song's own slides on the screen the screen says which slide it is: only the sentences are looked at here.
//!
//! Measured (NOTES.md, 23 Dec 2026): 60 songs of real videos as our speech model heard them, and a service of 7 videos.
use crate::{AutoBrain, LyOn, conv};
use aca_console::Act;
use aca_console::model::{Slide, Song as LySong, no_rep, song_slides, truthy};
use aca_quotes::FuzzyQuoteIndex;
use aca_songs::quote_words::{Align, align_words, joins, quote_eq, soft};
use aca_songs::words::align;
use aca_songs::{SongClock, SongIndex, Video};
use aca_text::qtokens;
use aca_text::util::jlen;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// words in a video's title after which its singers, writers or channel are named, not the song
const BY_WHOM: &[&str] = &[
    "المرنم", "المرنمه", "المرنمين", "للمرنم", "للمرنمه", "مرنم", "بصوت", "اداء", "غناء", "ترنيم", "كورال", "فريق", "فرقه", "القس", "للقس", "الاب",
    "للاب", "ابونا", "لابونا", "الاخ", "للاخ", "الاخت", "الشماس", "الحان", "تاليف", "برنامج", "قناه", "قنوات", "شبكه", "انتاج", "موتمر", "كنيسه",
    "الكنيسه", "البوم", "حفل",
];
/// names in titles that are a programme's or a group's, not a song's
const NOT_SONGS: &[&str] = &["هانرنم", "هنرنم", "نرنم", "هانسبح", "هنسبح", "الحياه الافضل", "الحياه الافضل رايز"];

/// s: what the words said for a song fades, half gone in about 40 s
const FADE: f64 = 60.0;
/// how many songs of a title are listened for
const MOST: usize = 60;
/// the least the words must say for a song found by them alone (a song card's rules found it)
const BY_CARD: f64 = 14.0;
/// s: how long the clock must go on saying that a slide is up by time, before the phones get it (a word of the slide before
/// can still say no: fewer came too soon and were taken back)
const HOLD: f64 = 1.5;

/// A song the video may be of
#[derive(Debug, Clone, PartialEq)]
pub struct Cand {
    /// its place in the list of songs
    pub si: usize,
    /// how well the title names it: 3, the name is the song's title; about 2 to 2.4, one begins with the other; 1.5, the
    /// name is inside the title; 1 to 1.5, it is a line of the song; 0, found by the words heard
    pub by_title: f64,
    /// what the sentences heard say for it (fading), and the words still being said
    heard: f64,
    now: f64,
    /// the slide they said last (its item in the index)
    at: Option<usize>,
}
impl Cand {
    fn new(si: usize, by_title: f64) -> Cand {
        Cand { si, by_title, heard: 0.0, now: 0.0, at: None }
    }
    fn words(&self) -> f64 {
        self.heard + self.now
    }
    fn total(&self) -> f64 {
        4.0 * self.by_title + self.words()
    }
}

/// Sentences in a row that were not the song's: how many, their words, how long they took (s), and since when
#[derive(Default)]
struct Misses {
    n: u32,
    words: usize,
    secs: f64,
    since: f64,
}
impl Misses {
    /// Somebody is speaking over the song: two sentences or more, eight words or more, as fast as people speak (sung words
    /// heard badly come slowly: two words or more a second in speech, one or less in most singing). Or nothing of the song
    /// was heard for a long time.
    fn talk(&self, t: f64) -> bool {
        (self.n >= 2 && self.words >= 8 && self.words as f64 >= 1.3 * self.secs) || (self.n >= 4 && t - self.since > 45.0)
    }
}

/// The song, once it is known
struct Song {
    si: usize,
    id: i64,
    title: String,
    /// in the order sung
    slides: Vec<Slide>,
    /// its words (soft, and as they are written)
    vocab: Vec<(String, String)>,
    /// follows the singing (a video's; the slides on the screen are the screen's own)
    clock: Option<SongClock>,
    /// the slide being sung, since when (s), and whether a word of it was heard (the clock goes on by time too)
    at: Option<usize>,
    since: f64,
    sure: bool,
    /// it went to another than the next one, by its words
    far: bool,
    /// the slide that may be up by time, and since when the clock says so
    due: Option<(usize, f64)>,
    /// the slide told before was not sung after all: the clock went on too soon
    undo: bool,
    /// the sentences in a row that were not the song's
    misses: Misses,
    /// the song is being sung: the phones get its slides, not what is heard
    on: bool,
}
impl Song {
    /// the slide being sung is k now (heard: by its words, not by time; back: the clock had gone on too soon)
    fn go(&mut self, k: usize, heard: bool, back: bool, t: f64) {
        let src = |i: usize| self.slides.get(i).map(|x| x.src);
        self.far = heard && self.at.is_some_and(|p| k != p + 1);
        self.undo = (back && t - self.since < 6.0) || self.at.is_some_and(|p| !self.sure && src(p) != src(k) && k != p + 1);
        self.at = Some(k);
        self.sure = heard;
        self.since = t;
    }
    /// the words heard with those of the song's that came as two or three («عمان يقيل» for «عمانوئيل») as it writes them
    fn own(&self, text: &str) -> String {
        let w = qtokens(text);
        let (s, wj) = said(&w);
        let has = |x: &String| self.vocab.iter().any(|v| v.0 == *x);
        let mut out: Vec<&str> = Vec::with_capacity(w.len());
        let mut i = 0;
        while i < w.len() {
            let two = (0..2).find_map(|k| {
                let apart = i + k + 1 < w.len() && !(i..=i + k + 1).any(|j| has(&s[j]));
                self.vocab.iter().find(|v| apart && jlen(&v.0) >= 4 && quote_eq(&wj[i][k], &v.0)).map(|v| (k + 2, v.1.as_str()))
            });
            let (n, x) = two.unwrap_or((1, w[i].as_str()));
            out.push(x);
            i += n;
        }
        out.join(" ")
    }
    /// the clock moved, or may have heard the slide it is on -> there is something to tell
    fn moved(&mut self, mut mv: Option<(usize, &'static str)>, t: f64) -> bool {
        let Some(clock) = self.clock.as_mut() else { return false };
        self.due = mv.filter(|m| m.1 == "music").map(|(to, _)| self.due.filter(|d| d.0 == to).unwrap_or((to, t)));
        if self.due.is_some_and(|d| t - d.1 < HOLD) {
            mv = None;
        }
        if let Some((to, why)) = mv {
            self.due = None;
            clock.moved(to as i64, t, if why == "music" { "clock" } else { why });
            self.go(to, why != "music", why == "back", t);
            return true;
        }
        let Ok(k) = usize::try_from(clock.i) else { return false };
        // (the first slide: once two of its words were heard; one gone on to by time: once one was)
        let (need, since) = match self.at {
            None => (2, t - 20.0),
            Some(_) if !self.sure => (1, self.since - 2.0),
            Some(_) => return false,
        };
        if clock.passes_of(k, since).is_none_or(|p| p.words < need) {
            return false;
        }
        if self.at.is_none() {
            self.go(k, true, false, t);
        }
        self.sure = true;
        true
    }
    /// the words said, to the clock (fin: the sentence is over)
    fn follow(&mut self, text: &str, t: f64, fin: bool) -> bool {
        let text = self.own(text);
        let Some(clock) = self.clock.as_mut() else { return false };
        let mv = clock.words(&text, t);
        if fin {
            clock.ended(&text, None);
        }
        self.moved(mv.map(|m| (m.to, m.why)), t)
    }
}

#[derive(Default)]
pub(crate) struct Singing {
    /// what is up: "v:<video id>", "l:<song id>"; "": neither
    up: String,
    title: String,
    /// the songs the video may be of (None: not looked for yet)
    cands: Option<Vec<Cand>>,
    song: Option<Song>,
    /// the sentences since the video went up (s, words), for the clock of a song found later
    said: Vec<(f64, String)>,
    /// when what the words said was last made to fade (s)
    faded: f64,
    /// the last close look at the words being said (s), and how many they were
    look: (f64, usize),
    /// when the first words of the sentence came (s)
    began: Option<f64>,
    /// the sentence last told as the song's
    seg: Option<f64>,
    /// the last message's number
    n: f64,
}

// ------------------------------------------------------------------ the title

/// The names in a video's title that may be the song's
pub fn names_of(title: &str) -> Vec<Vec<String>> {
    // («#انت_نور_العالم»: a name too)
    let c: Vec<char> = title.chars().collect();
    let inside = |i: usize| i > 0 && [c.get(i - 1), c.get(i + 1)].iter().all(|x| x.is_some_and(|x| x.is_alphanumeric()));
    let t: String = (0..c.len()).map(|i| if c[i] == '#' { '|' } else if c[i] == '_' && inside(i) { ' ' } else { c[i] }).collect();
    let ix = SongIndex::new(vec![Video::new("", t)]);
    let mut out: Vec<Vec<String>> = Vec::new();
    for p in ix.entries.iter().flat_map(|e| e.phrases.iter()) {
        let end = p.words.iter().position(|w| BY_WHOM.contains(&w.as_str())).unwrap_or(p.words.len());
        let w = qtokens(&p.words[..end].join(" "));
        let arabic = w.iter().any(|x| x.chars().any(|c| ('\u{621}'..='\u{64A}').contains(&c)));
        if arabic && (w.len() >= 2 || w.iter().any(|x| jlen(x) >= 4)) && !NOT_SONGS.contains(&w.join(" ").as_str()) && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// The songs a name may be. titles: each song's title, its words as they are and made soft
fn songs_named(ix: &FuzzyQuoteIndex, titles: &[(Vec<&str>, Vec<String>)], name: &[String]) -> HashMap<usize, f64> {
    let n = name.len();
    let mut by: HashMap<usize, f64> = HashMap::new();
    let mut put = |si: usize, v: f64| {
        let e = by.entry(si).or_insert(0.0);
        *e = e.max(v);
    };
    // (looked at closely: a title with a word like the name's first or second)
    let heads: Vec<String> = name.iter().take(2).chain(std::iter::once(&name[..n.min(2)].concat())).map(|x| soft(x)).collect();
    for (si, (t, softs)) in titles.iter().enumerate() {
        if !softs.iter().any(|x| heads.iter().any(|h| quote_eq(h, x))) {
            continue;
        }
        // one begins with the other (two words written as one, or one as two, still count)
        let k = n.min(t.len());
        let (m, used) = if n <= t.len() { align(name, &t[..(n + 1).min(t.len())]) } else { align(t, &name[..(t.len() + 1).min(n)]) };
        let share = m / k as f64;
        if share >= 0.75 && (k >= 2 || (share >= 0.99 && jlen(&name[0]) >= 4)) {
            let long = n.max(t.len());
            let whole = share >= 0.97 && used + 1 >= long && (n == t.len() || (n.abs_diff(t.len()) == 1 && k >= 3) || name.concat() == t.concat());
            put(si, if whole { 3.0 } else { 1.5 + 0.5 * share + 0.4 * k as f64 / long as f64 });
            continue;
        }
        // the name inside the title: «يسوع يا كمالي»
        for s in 1..=if n >= 2 { t.len().saturating_sub(n) } else { 0 } {
            let (m, used) = align(name, &t[s..(s + n + 1).min(t.len())]);
            if m >= n as f64 - 0.3 && used <= n + 1 {
                put(si, 1.5);
            }
        }
    }
    // a line of the song
    if n >= 2 {
        let (w, wj) = said(name);
        let distinct: Vec<&String> = w.iter().enumerate().filter(|(k, t)| !w[..*k].contains(t)).map(|x| x.1).collect();
        let mut count: HashMap<u32, usize> = HashMap::new();
        for t in &distinct {
            for &id in ix.post_of(t).unwrap_or(&[]) {
                *count.entry(id).or_insert(0) += 1;
            }
        }
        let need = if distinct.len() >= 4 { distinct.len() - 1 } else { distinct.len() };
        for (id, _) in count.into_iter().filter(|x| x.1 >= need) {
            let a = fit(ix, &w, &wj, id as usize);
            if a.n < need.max(2) as i64 || a.block < need as i64 || a.block_w < 6.0 {
                continue;
            }
            let [song, slide, _] = ix.ids()[id as usize];
            put(song as usize, 1.0 + if a.v0 == 0 { 0.4 } else { 0.0 } + if slide == 0 { 0.1 } else { 0.0 });
        }
    }
    by
}

/// The songs a video's title may name, best first, 60 at most.
pub fn songs_of_title(ix: &FuzzyQuoteIndex, songs: &[LySong], title: &str) -> Vec<Cand> {
    let names = names_of(title);
    if names.is_empty() {
        return Vec::new();
    }
    // (a song's key is its title normalized)
    let titles: Vec<(Vec<&str>, Vec<String>)> = songs
        .iter()
        .map(|s| {
            let w: Vec<&str> = s.key.split(' ').filter(|x| !x.is_empty()).collect();
            let soft = w.iter().map(|x| soft(x)).collect();
            (w, soft)
        })
        .collect();
    let mut by: HashMap<usize, f64> = HashMap::new();
    for name in &names {
        for (si, v) in songs_named(ix, &titles, name) {
            let e = by.entry(si).or_insert(0.0);
            *e = e.max(v);
        }
    }
    let mut out: Vec<Cand> = by.into_iter().map(|(si, v)| Cand::new(si, v)).collect();
    out.sort_by(|a, b| b.by_title.total_cmp(&a.by_title).then(a.si.cmp(&b.si)));
    out.truncate(MOST);
    out
}

/// The song a title names beyond doubt: its very title, and no other song's begins like it (nor is there another name in
/// the title that is a song's). None: the words heard must say.
pub fn named_at_once(ix: &FuzzyQuoteIndex, list: &[Cand]) -> Option<usize> {
    let top = list.first().filter(|c| c.by_title >= 3.0)?;
    let head = |si: usize| items(ix, si).next();
    let same = |c: &Cand| matches!((head(c.si), head(top.si)), (Some(a), Some(b)) if alike(ix, a, b));
    list[1..].iter().all(|c| c.by_title < 2.2 || same(c)).then_some(top.si)
}

// ------------------------------------------------------------------ the words

/// words (qtokens) as they are lined up: soft, and two and three of them at a time as one
fn said(words: &[String]) -> (Vec<String>, Vec<[String; 2]>) {
    (words.iter().map(|x| soft(x)).collect(), joins(words))
}
/// the slides of song `si` in the index (they were added song by song)
fn items(ix: &FuzzyQuoteIndex, si: usize) -> Range<usize> {
    let (ids, si) = (ix.ids(), si as i64);
    ids.partition_point(|x| x[0] < si)..ids.partition_point(|x| x[0] <= si)
}
/// how the words said fit an item's
fn fit(ix: &FuzzyQuoteIndex, w: &[String], wj: &[[String; 2]], at: usize) -> Align {
    let v = ix.toks(at);
    let wv: Vec<f64> = v.iter().map(|t| ix.idf(t).min(6.0)).collect();
    align_words(w, &v, &wv, 0, wj)
}
/// The slide of song `si` the words are from (its item), if they are from one: two of its words or more in their order,
/// close together, rare enough together (as SongLines.follow asks)
fn slide_of(ix: &FuzzyQuoteIndex, w: &[String], wj: &[[String; 2]], si: usize) -> Option<(Align, usize)> {
    let have: HashSet<&str> = w.iter().map(String::as_str).collect();
    let mut list: Vec<(usize, usize)> = items(ix, si).map(|at| (at, ix.toks(at).iter().filter(|x| have.contains(*x)).count())).filter(|x| x.1 > 0).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1));
    let mut best: Option<(Align, usize)> = None;
    for (at, _) in list.into_iter().take(6) {
        let a = fit(ix, w, wj, at);
        if best.is_none_or(|b| a.score > b.0.score) {
            best = Some((a, at));
        }
    }
    best.filter(|(a, _)| a.n >= 2 && a.block >= 2 && a.score >= 7.0 && a.n as f64 / (a.w1 - a.w0 + 1) as f64 >= 0.5)
}
/// the same words in two slides, or nearly (a song that is in the list twice)
fn alike(ix: &FuzzyQuoteIndex, a: usize, b: usize) -> bool {
    let (x, y): (HashSet<&str>, HashSet<&str>) = (ix.toks(a).into_iter().collect(), ix.toks(b).into_iter().collect());
    x.intersection(&y).count() as f64 >= 0.6 * x.len().min(y.len()) as f64
}

impl AutoBrain {
    /// the 'screen' event: a video went up, or a song's slides, or neither is up any more
    pub(crate) fn sing_screen(&mut self, s: &Value, out: &mut Vec<Act>) {
        let kind = s.get("type").and_then(Value::as_str).unwrap_or("");
        let video = s.get("video").filter(|v| kind == "video" && truthy(Some(v)));
        let of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let (up, title) = match (video, &self.ly_on) {
            (Some(v), _) => (format!("v:{}", of(v, "id")), of(v, "title")),
            (None, Some(LyOn { id, .. })) => (format!("l:{id}"), String::new()),
            _ => (String::new(), String::new()),
        };
        if up == self.sing.up {
            return;
        }
        self.sing = Singing { up, title, n: self.sing.n, faded: self.now() / 1000.0, ..Singing::default() };
        let id = self.ly_on.as_ref().map(|l| l.id).filter(|_| self.sing.up.starts_with("l:"));
        if let Some(si) = id.and_then(|id| self.lyrics.as_ref().and_then(|l| l.by_id.get(&id).copied())) {
            self.sing_song(si, out);
        }
        self.sing_title(out);
    }

    /// the songs the video's title may name (once the songs are in); one named beyond doubt is known at once
    fn sing_title(&mut self, out: &mut Vec<Act>) {
        if self.sing.cands.is_some() || !self.sing.up.starts_with("v:") {
            return;
        }
        let (Some(ly), Some(ix)) = (self.lyrics.as_ref(), self.lines.as_ref().map(|l| l.index.0.clone())) else { return };
        let list = songs_of_title(&ix, &ly.songs, &self.sing.title);
        let sure = named_at_once(&ix, &list);
        self.sing.cands = Some(list);
        if let Some(si) = sure {
            self.sing_song(si, out);
        }
    }

    /// the song is known: its slides, and for a video a clock that follows it, told what was heard so far
    fn sing_song(&mut self, si: usize, out: &mut Vec<Act>) {
        let Some(s) = self.lyrics.as_ref().and_then(|l| l.songs.get(si)).cloned() else { return };
        let clock = self.sing.up.starts_with("v:").then(|| {
            let mut c = SongClock::new(None);
            c.patterns = self.patterns.clone();
            c.opts.tune(&SongClock::tuning(&self.model));
            c.opts.early = self.early();
            let t0 = self.sing.said.first().map_or(self.now() / 1000.0, |x| x.0);
            c.start(s.id, &conv::clock_slides(&s), 0, t0);
            c
        });
        let mut vocab: Vec<(String, String)> = Vec::new();
        for w in s.verses.iter().flat_map(|v| v.1.iter()).flatten().flat_map(|l| qtokens(&no_rep(l))) {
            let x = soft(&w);
            if !vocab.iter().any(|v| v.0 == x) {
                vocab.push((x, w));
            }
        }
        let mut song = Song {
            si,
            id: s.id,
            title: s.title.clone(),
            slides: song_slides(&s),
            vocab,
            clock,
            at: None,
            since: 0.0,
            sure: false,
            far: false,
            due: None,
            undo: false,
            misses: Misses::default(),
            on: false,
        };
        for (t, text) in &self.sing.said {
            song.follow(text, *t, true);
        }
        song.undo = false;
        self.sing.song = Some(song);
        self.sing_tell(None, true, out);
    }

    /// words heard (fin: a finished sentence)
    pub(crate) fn sing_heard(&mut self, text: &str, seg: Option<f64>, fin: bool, out: &mut Vec<Act>) {
        if self.sing.up.is_empty() {
            return;
        }
        let Some(ix) = self.lines.as_ref().map(|l| l.index.0.clone()) else { return };
        self.sing_title(out);
        let t = self.now() / 1000.0;
        let words = qtokens(text);
        let began = *self.sing.began.get_or_insert(t);
        if fin {
            self.sing.began = None;
        }
        // (the words still being said: looked at closely every 0.7 s, when there are more)
        let (at, n) = self.sing.look;
        if !fin && (words.len() < 2 || words.len() == n || (t - at < 0.7 && words.len() <= n + 2)) {
            if self.sing.song.as_mut().is_some_and(|s| s.follow(text, t, false) && s.on) {
                self.sing_tell(None, false, out);
            }
            return;
        }
        self.sing.look = (t, if fin { 0 } else { words.len() });
        let (w, wj) = said(&words[words.len().saturating_sub(if fin { 40 } else { 14 })..]);
        self.sing_weigh(&ix, &w, &wj, fin, t);
        if fin {
            self.sing.said.push((t, text.to_string()));
            let extra = self.sing.said.len().saturating_sub(40);
            self.sing.said.drain(..extra);
        }
        // which song it is, or another than it was taken for
        let was = self.sing.song.as_ref().map(|s| s.si);
        let is = if self.sing.up.starts_with("v:") { self.sing_choice(&ix, was) } else { was };
        let new = is.filter(|x| Some(*x) != was);
        if let Some(si) = new {
            self.sing_song(si, out); // (its clock is told the sentences so far, this one too when it is finished)
        }
        let Some(song) = self.sing.song.as_mut() else { return };
        let told = (song.since, song.far);
        let mut news = new.is_some();
        if !(news && fin) {
            news |= song.follow(text, t, fin);
        }
        let its = slide_of(&ix, &w, &wj, song.si).is_some() && (song.at.is_some() || song.clock.is_none());
        if its {
            song.misses = Misses::default();
            news |= !song.on || self.sing.seg != seg || seg.is_none();
            song.on = true;
            self.sing.seg = seg;
            if news {
                self.sing_tell(seg, false, out);
            }
            return;
        }
        // not the song's (a word or two that are in the song, «سباني.», say nothing against it)
        let si = song.si;
        let own = |x: &String| jlen(x) >= 2 && items(&ix, si).any(|at| ix.toks(at).iter().any(|y| quote_eq(x, y)));
        if fin && !(w.len() <= 3 && w.iter().any(own)) {
            let m = &mut song.misses;
            if m.n == 0 {
                m.since = began;
            }
            // (a sentence that came at once, with no words before it: as long as it takes to say)
            m.secs += if t - began > 0.3 { t - began } else { w.len() as f64 / 2.0 };
            (m.n, m.words) = (m.n + 1, m.words + w.len());
            if !song.on || m.talk(t) {
                // (the slide it went to by words they said, «يا رب»: not sung)
                song.undo = song.on && told.1 && told.0 >= m.since;
                song.on = false;
                self.sing_tell(None, false, out);
                return;
            }
        }
        if news && song.on {
            self.sing_tell(None, false, out);
        }
    }

    /// what the words say for each song the video may be of
    fn sing_weigh(&mut self, ix: &FuzzyQuoteIndex, w: &[String], wj: &[[String; 2]], fin: bool, t: f64) {
        let k = (-(t - self.sing.faded) / FADE).exp();
        self.sing.faded = t;
        // (one word over and over, «يا قلبي يا قلبي يا قلبي», says nothing of which song it is)
        let one = w.len() >= 4 && w.iter().filter(|x| jlen(x) > 2).collect::<HashSet<_>>().len() < 2;
        for c in self.sing.cands.iter_mut().flatten() {
            c.heard *= k;
            c.now = 0.0;
            if one {
                continue;
            }
            let Some((a, at)) = slide_of(ix, w, wj, c.si) else { continue };
            c.at = Some(at);
            let v = a.score.min(30.0);
            if fin { c.heard += v } else { c.now = v }
        }
    }

    /// the song sung, as far as the title and the words say (was: the one it was taken for)
    fn sing_choice(&self, ix: &FuzzyQuoteIndex, was: Option<usize>) -> Option<usize> {
        let list = self.sing.cands.as_ref()?;
        let top = list.iter().filter(|c| c.words() > 0.0).max_by(|a, b| a.total().total_cmp(&b.total()));
        if let Some(w) = was {
            // (another only when the words are well for it, more so when the title does not name it: singing heard badly,
            //  «يا قلبي يا قلبي», is like many songs)
            let old = list.iter().find(|c| c.si == w).map_or(0.0, Cand::total);
            return Some(top.filter(|c| c.total() >= old + if c.by_title > 0.0 { 10.0 } else { 25.0 }).map_or(w, |c| c.si));
        }
        let top = top.filter(|c| c.words() >= if c.by_title >= 1.4 { 7.0 } else if c.by_title > 0.0 { 9.0 } else { BY_CARD })?;
        // (not while another song is nearly as likely, unless the words heard are in both)
        let clear = list
            .iter()
            .filter(|c| c.si != top.si && c.words() > 0.0 && c.total() > top.total() - 4.0)
            .all(|c| matches!((c.at, top.at), (Some(a), Some(b)) if alike(ix, a, b)));
        clear.then_some(top.si)
    }

    /// the song of the video on the screen, once it is known
    pub(crate) fn sing_song_on(&self) -> Option<i64> {
        self.sing.song.as_ref().filter(|_| self.sing.up.starts_with("v:")).map(|s| s.si as i64)
    }

    /// the rules for the song cards found a song in the words (lyrics_heard, song_card_early): perhaps one the title does
    /// not name
    pub(crate) fn sing_hit(&mut self, si: i64) {
        let (Ok(si), Some(list)) = (usize::try_from(si), self.sing.cands.as_mut()) else { return };
        match list.iter_mut().find(|c| c.si == si) {
            Some(c) => c.heard = c.heard.max(BY_CARD),
            None => list.push(Cand { heard: BY_CARD, ..Cand::new(si, 0.0) }),
        }
    }

    /// every 250 ms: the clock goes on by time too
    pub(crate) fn sing_tick(&mut self, now: f64, out: &mut Vec<Act>) {
        let Some(song) = self.sing.song.as_mut().filter(|s| s.on) else { return };
        let t = now / 1000.0;
        let mv = song.clock.as_mut().and_then(|c| c.tick(t)).map(|m| (m.to, m.why));
        if mv.is_none() {
            song.due = None;
        } else if song.moved(mv, t) {
            self.sing_tell(None, false, out);
        }
    }
    pub(crate) fn sing_music(&mut self, level: Option<f64>, now: f64) {
        if let Some(c) = self.sing.song.as_mut().and_then(|s| s.clock.as_mut()) {
            c.music(level, now / 1000.0);
        }
    }

    /// Tells the server how it stands (POST /api/sung): { n: ms, each message's larger than the one before's; up: what is
    /// on the screen; song, title, total: the song and how many slides; on: it is being sung (else what is heard goes to the
    /// phones, the sentences kept back too); seg: the sentence that was the song's; for a video being sung slide, lines,
    /// next: the slide, its lines and the next one's; sure: a word of it was heard; undo: the one told before was not sung;
    /// slides: every slide's lines (once, for their translation ahead) }
    fn sing_tell(&mut self, seg: Option<f64>, all: bool, out: &mut Vec<Act>) {
        self.sing.n = self.now().max(self.sing.n + 1.0);
        let Some(s) = self.sing.song.as_mut() else { return };
        let lines = |i: usize| s.slides.get(i).map(|x| x.lines.iter().map(|l| no_rep(l)).collect::<Vec<_>>()).unwrap_or_default();
        let mut b = json!({ "n": self.sing.n, "up": self.sing.up, "song": s.id, "title": s.title, "total": s.slides.len(), "on": s.on });
        if let (Some(k), true) = (s.at, s.on && s.clock.is_some()) {
            b["slide"] = json!(k);
            b["lines"] = json!(lines(k));
            b["next"] = json!(lines(k + 1));
            b["sure"] = json!(s.sure);
        }
        if s.undo {
            b["undo"] = json!(true);
        }
        if let Some(seg) = seg {
            b["seg"] = json!(seg);
        }
        if all {
            b["slides"] = json!((0..s.slides.len()).map(lines).collect::<Vec<_>>());
        }
        s.undo = false; // (told once)
        out.push(Act::Post("/api/sung".into(), b));
    }
}
