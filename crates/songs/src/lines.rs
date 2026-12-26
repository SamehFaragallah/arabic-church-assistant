//! SongLines (engine.js 2427-2697): the words of a song heard.
//!
//! Tasbe7na's songs: an index of every slide, as [song, slide, 0, words], that the console builds. A line is often sung or
//! said in pieces, with pauses between them («تكفيني نعمتك.» «لأن قوتك.» «بتكمن في ضعفي.», 29 Nov), and a whole line may
//! be four words («حبيبي سباني بحبه سباني»): so the sentences of the last 20 seconds are looked at together with each new
//! one. A song is found by four of a slide's words or more said in their order that are not everyday words (blockW: what
//! they weigh, from how few slides have them), or, in one sentence, five of them with four in order (the rule before
//! 3.4.7). Seven services and tests replayed: the songs sung or named in them are found; talk is not («أنا عارف إنك …»,
//! four everyday words, is not «عايز أشوف النور»).
//! A hymn announced («يلا نرنم ترنيمة …») by its title or a line of it, misheard a little («حبيبي سباني بحبك سباني» for
//! «… بحبه …»): named() finds the song with less (the title, or three words of a line in order).
//!
//! The index of the slides is the old FuzzyQuoteIndex (aca-quotes): SongLines asks it through `SlideIndex`.

use crate::index::nearest_title;
use crate::quote_words::{Stretch, align_words, joins, quote_eq, soft, spoken, stretch};
use crate::util::{jmin, js_exp, js_log, to_fixed};
use crate::words::{TITLE_COMMON, is_after_cue, is_connect, plain_name, prefix_dist, u16s};
use aca_text::util::{jlen, strip_al};
use aca_text::{normalize, qtokens};
use indexmap::IndexMap;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// `o` of FuzzyQuoteIndex.query: { minWords, minFresh, minScore } in place of the index's own
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct QueryOpts {
    pub min_words: Option<usize>,
    pub min_fresh: Option<i64>,
    pub min_score: Option<f64>,
}
/// `o` of FuzzyQuoteIndex.search: { limit, need, needRatio, allUpTo, typing, pool }
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SearchOpts {
    pub limit: Option<usize>,
    pub need: Option<usize>,
    pub need_ratio: Option<f64>,
    pub all_up_to: Option<usize>,
    pub typing: Option<bool>,
    pub pool: Option<usize>,
}
/// What FuzzyQuoteIndex.query gives that SongLines reads (book: the song, chapter: the slide)
#[derive(Debug, Clone, PartialEq)]
pub struct SlideMatch {
    pub book: i64,
    pub chapter: i64,
    pub hits: i64,
    pub block: Option<i64>,
    pub block_w: Option<f64>,
    pub w0: Option<i64>,
}
/// One item FuzzyQuoteIndex.search found: { id: [song, slide, 0], matched, of, sim, order }
#[derive(Debug, Clone, PartialEq)]
pub struct SlideHit {
    pub id: [i64; 3],
    pub matched: usize,
    pub of: usize,
    pub sim: f64,
    pub order: f64,
}

/// What SongLines asks of the index of the songs' slides (the old app's FuzzyQuoteIndex built over [song, slide, 0, words]).
pub trait SlideIndex {
    /// built (ix.ready)
    fn ready(&self) -> bool;
    /// N: the items
    fn n(&self) -> usize;
    /// [song, slide, 0] of each item, by its number
    fn ids(&self) -> &[[i64; 3]];
    /// the soft words of item id
    fn toks(&self, id: usize) -> Vec<&str>;
    fn idf(&self, t: &str) -> f64;
    /// the items that have the soft word t (ix.post.get(t)), each once
    fn post(&self, t: &str) -> Option<&[u32]>;
    /// FuzzyQuoteIndex.query(words, newFrom, null, o)
    fn query(&self, words: &[String], new_from: usize, o: &QueryOpts) -> Option<SlideMatch>;
    /// FuzzyQuoteIndex.search(text, o); None: the index has no search
    fn search(&self, text: &str, o: &SearchOpts) -> Option<Vec<SlideHit>>;
}
macro_rules! forward_slide_index {
    ($t:ty) => {
        impl<T: SlideIndex + ?Sized> SlideIndex for $t {
            fn ready(&self) -> bool {
                (**self).ready()
            }
            fn n(&self) -> usize {
                (**self).n()
            }
            fn ids(&self) -> &[[i64; 3]] {
                (**self).ids()
            }
            fn toks(&self, id: usize) -> Vec<&str> {
                (**self).toks(id)
            }
            fn idf(&self, t: &str) -> f64 {
                (**self).idf(t)
            }
            fn post(&self, t: &str) -> Option<&[u32]> {
                (**self).post(t)
            }
            fn query(&self, words: &[String], new_from: usize, o: &QueryOpts) -> Option<SlideMatch> {
                (**self).query(words, new_from, o)
            }
            fn search(&self, text: &str, o: &SearchOpts) -> Option<Vec<SlideHit>> {
                (**self).search(text, o)
            }
        }
    };
}
forward_slide_index!(&T);
forward_slide_index!(std::sync::Arc<T>);
forward_slide_index!(Box<T>);

/// A song found (the fields each way of finding it gives; the others left out of the JSON as the JS leaves them out):
/// heard / partial { song, slide, hits, block, blockW, window }, evidence { song, slide, evidence, window }, title
/// { song, slide: 0, title }, searched { song, slide, window, searched }, named { song, slide, how, near? }
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SongHit {
    pub song: i64,
    pub slide: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hits: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_w: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub searched: Option<bool>,
    /// "title" | "line"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub how: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near: Option<bool>,
}
/// follow(): a slide of the song up that the sentence is from { src, score, n, block, move }
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FollowHit {
    pub src: i64,
    pub score: f64,
    pub n: i64,
    pub block: i64,
    /// enough to take the screen there
    #[serde(rename = "move")]
    pub mv: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinesOpts {
    pub window_ms: f64,
    pub window_words: usize,
    pub follow_ms: f64,
    pub follow_score: f64,
    /// evidence(): fading (half gone in about 30 s), the evidence needed, how far ahead of the next, sentences, block
    pub ev_tau: f64,
    pub ev_th: f64,
    pub ev_ratio: f64,
    pub ev_min: f64,
    pub ev_block: i64,
    /// searched(): the sentences of this many ms
    pub search_ms: f64,
}
impl Default for LinesOpts {
    fn default() -> Self {
        LinesOpts {
            window_ms: 20000.0,
            window_words: 16,
            follow_ms: 8000.0,
            follow_score: 7.0,
            ev_tau: 45.0,
            ev_th: 20.0,
            ev_ratio: 1.3,
            ev_min: 3.0,
            ev_block: 2,
            search_ms: 15000.0,
        }
    }
}

#[derive(Debug, Clone)]
struct Said {
    t: f64,
    si: i64,
    words: Vec<String>,
}
#[derive(Debug, Clone)]
struct Partial {
    at: f64,
    n: usize,
    prev: Option<SongHit>,
    /// a song was found the last time
    hit: bool,
}
/// The words still being said, as they were looked at last (`sung`)
#[derive(Default)]
struct Live {
    /// the last preview's words; those looked at last, when, and the song they were found to be
    words: Vec<String>,
    looked: Vec<String>,
    at: f64,
    found: Vec<Found>,
    /// they are a song's line (one that is on, too), and the song that is on that they are a line of
    line: bool,
    own: Option<i64>,
    /// the songs found lately: in how many looks in a row, and when last
    seen: Vec<(i64, u32, f64)>,
    /// how much of what was said each slide has (all 0 between two looks)
    shared: Vec<f32>,
    buf: Vec<Stretch>,
}
/// A song that words are a line of
#[derive(Debug, Clone, Copy)]
struct Found {
    song: i64,
    slide: i64,
    n: i64,
    w: f64,
    /// looks in a row that must find it
    looks: u32,
}
#[derive(Debug, Clone, Copy)]
struct EvSong {
    v: f64,
    n: u32,
    slide: i64,
}
#[derive(Debug, Clone, Default)]
struct Evidence {
    t: Option<f64>,
    songs: IndexMap<i64, EvSong>,
}

fn last_n<T: Clone>(v: &[T], n: usize) -> Vec<T> {
    v[v.len().saturating_sub(n)..].to_vec()
}
/// `/^(ا+|ا+م+|ام+|اه+|اها|ه+م+|يعني)$/`: «آآ تكفيني نعمتك»
fn is_filler(w: &str) -> bool {
    if w == "يعني" || w == "اها" {
        return true;
    }
    let c: Vec<char> = w.chars().collect();
    let Some(&lead) = c.first() else { return false };
    let a = c.iter().take_while(|&&x| x == lead).count();
    let rest = &c[a..];
    match lead {
        'ا' => rest.is_empty() || rest.iter().all(|&x| x == 'م') || (a == 1 && rest.iter().all(|&x| x == 'ه')),
        'ه' => !rest.is_empty() && rest.iter().all(|&x| x == 'م'),
        _ => false,
    }
}

pub struct SongLines<I> {
    pub index: I,
    pub opts: LinesOpts,
    win: Vec<Said>,
    /// a title's first word (soft) -> [song, its words (soft)]
    titles: IndexMap<String, Vec<(usize, Vec<String>)>>,
    /// titles of three words or more, for a title heard a little differently
    near_titles: Vec<(usize, Vec<String>)>,
    pt: Option<Partial>,
    ev: Option<Evidence>,
    fwin: Vec<Said>,
    by_song: Option<HashMap<i64, Vec<usize>>>,
    first_ids: Option<HashMap<i64, usize>>,
    live: Live,
}

impl<I: SlideIndex> SongLines<I> {
    /// index: the index of the slides; titles: each song's title, by its number in the index
    pub fn new<S: AsRef<str>>(index: I, titles: &[S], opts: Option<LinesOpts>) -> SongLines<I> {
        let mut by_first: IndexMap<String, Vec<(usize, Vec<String>)>> = IndexMap::new();
        let mut near_titles = Vec::new();
        for (si, t) in titles.iter().enumerate() {
            let w = qtokens(t.as_ref());
            if w.len() >= 3 {
                near_titles.push((si, w.clone()));
            }
            // (two words or more, and not only words every prayer is full of: «يا رب» names a hundred songs)
            if w.len() < 2
                || w.iter().map(|x| jlen(x)).sum::<usize>() < 6
                || w.iter().all(|x| TITLE_COMMON.contains(x.as_str()) || TITLE_COMMON.contains(strip_al(x)))
            {
                continue;
            }
            let s: Vec<String> = w.iter().map(|x| soft(x)).collect();
            by_first.entry(s[0].clone()).or_default().push((si, s));
        }
        SongLines {
            index,
            opts: opts.unwrap_or_default(),
            win: Vec::new(),
            titles: by_first,
            near_titles,
            pt: None,
            ev: None,
            fwin: Vec::new(),
            by_song: None,
            first_ids: None,
            live: Live::default(),
        }
    }
    fn strong(a: &SlideMatch) -> bool {
        let (block, bw) = (a.block, a.block_w);
        let b4 = block.is_some_and(|b| b >= 4);
        (a.hits >= 5 && b4 && bw.is_some_and(|w| w >= 12.0)) || (b4 && bw.is_some_and(|w| w >= 15.0))
    }
    fn long_block(w: &SlideMatch) -> bool {
        w.block.is_some_and(|b| b >= 4) && w.block_w.is_some_and(|b| b >= 15.0)
    }
    fn hit(q: &SlideMatch, window: bool) -> SongHit {
        SongHit { song: q.book, slide: q.chapter, hits: Some(q.hits), block: q.block, block_w: q.block_w, window: Some(window), ..Default::default() }
    }
    fn qo(min_words: usize, min_fresh: i64) -> QueryOpts {
        QueryOpts { min_words: Some(min_words), min_fresh: Some(min_fresh), min_score: None }
    }

    /// The words being said were a song's when they were last looked at (partial), in the last two seconds
    pub fn partly(&self, now: f64) -> bool {
        self.pt.as_ref().is_some_and(|p| p.hit && now - p.at < 2000.0)
    }
    /// The sentences before are let go: a verse was said (as `heard` does with used)
    pub fn let_go(&mut self) {
        self.win.clear();
    }
    /// A finished sentence. used: its words were a verse's (a verse card came from them): no song from them, and the
    /// sentences before are let go too. -> { song, slide, hits, block, blockW, window: found with the sentences before }
    pub fn heard(&mut self, text: &str, now: f64, used: bool) -> Option<SongHit> {
        if let Some(p) = self.pt.as_mut() {
            p.n = 0;
        }
        if used {
            self.win.clear();
            return None;
        }
        let cur = qtokens(text);
        if cur.is_empty() {
            return None;
        }
        let wm = self.opts.window_ms;
        self.win.retain(|x| now - x.t <= wm);
        let all: Vec<String> = self.win.iter().flat_map(|x| x.words.iter().cloned()).chain(cur.iter().cloned()).collect();
        let words = last_n(&all, self.opts.window_words);
        self.win.push(Said { t: now, si: 0, words: cur.clone() });
        let a = if cur.len() >= 4 { self.index.query(&cur, 0, &Self::qo(4, 3)) } else { None };
        if let Some(a) = a.filter(Self::strong) {
            return Some(Self::hit(&a, false));
        }
        if words.len() <= cur.len() {
            return None;
        }
        let w = self.index.query(&words, words.len() - cur.len(), &Self::qo(3, 1));
        w.filter(Self::long_block).map(|w| Self::hit(&w, true))
    }

    /// Words still being said (the console asks only with the band playing and no song up): a card as soon as a line is
    /// plain, before its sentence ends. Asked as much of them as of a finished sentence (with the sentences before it),
    /// looked at every half second at most, and the same song found twice in a row. (6 Dec, 20 YouTube songs: the card
    /// came a median 13 s after the first words through Google, 9 s this way; through Soniox, 12 s and 6 s.)
    pub fn partial(&mut self, text: &str, now: f64) -> Option<SongHit> {
        let p = self.pt.get_or_insert(Partial { at: -1e15, n: 0, prev: None, hit: false });
        let mut cur = qtokens(text);
        cur.pop(); // (the last word may be half said)
        if cur.len() < 3 || now - p.at < 500.0 || (cur.len() == p.n && now - p.at < 2000.0) {
            return None;
        }
        p.at = now;
        p.n = cur.len();
        let q = self.index.query(&last_n(&cur, 12), 0, &Self::qo(4, 3));
        let hit = match q.filter(Self::strong) {
            Some(q) => Some(Self::hit(&q, false)),
            None => {
                let wm = self.opts.window_ms;
                let all: Vec<String> =
                    self.win.iter().filter(|x| now - x.t <= wm).flat_map(|x| x.words.iter().cloned()).chain(cur.iter().cloned()).collect();
                let words = last_n(&all, self.opts.window_words);
                let w = if words.len() > cur.len() { self.index.query(&words, words.len() - cur.len(), &Self::qo(3, 1)) } else { None };
                w.filter(Self::long_block).map(|w| Self::hit(&w, true))
            }
        };
        let p = self.pt.as_mut()?;
        p.hit = hit.is_some();
        let hit = hit?;
        let again = p.prev.as_ref().is_some_and(|x| x.song == hit.song);
        p.prev = Some(hit.clone());
        if again { Some(hit) } else { None }
    }

    /// Words still being said: the song they are a line of (or two, when they have the same line, the likelier first), when
    /// they fit it better than the ones that are `on` (the numbers of the song on the screen, the video's and the one heard
    /// last). For a live singer, who goes from one song straight to the next (26 Dec 2026, the user: "Find song while text is
    /// being written, even if currently singing a different song … Having extra wrong song slides is fine as long as it means
    /// we get the correct one faster"). What makes a song: four words or more of a slide in their order (`stretch`) that weigh
    /// 15, or the first three of its title; once is enough. had: the songs that had their card, the one heard last first: of
    /// several with the same line it is that one, sung again. band: something is being sung (the music meter, a song or a video on
    /// the screen); without it five words that weigh 20, no other song's, in two previews: the finished sentence is soon there.
    pub fn sung(&mut self, text: &str, now: f64, on: &[i64], had: &[i64], band: bool) -> Vec<SongHit> {
        let all = qtokens(text);
        let last = std::mem::replace(&mut self.live.words, all.clone());
        let mut cur = all;
        // (the last word may be half said, until a second preview has it)
        if last.len() < cur.len() || last.get(cur.len().wrapping_sub(1)) != cur.last() {
            cur.pop();
        }
        if cur.len() < 2 || now - self.live.at < 400.0 {
            return Vec::new();
        }
        if cur != self.live.looked {
            (self.live.found, self.live.line) = self.look(&cur, now, on, had, band);
            self.live.looked = cur;
        } else if now - self.live.at < 900.0 {
            return Vec::new();
        }
        let Live { at, found, line, seen, .. } = &mut self.live;
        *at = now;
        let p = self.pt.get_or_insert(Partial { at: -1e15, n: 0, prev: None, hit: false });
        (p.at, p.hit) = (now, *line);
        seen.retain(|x| now - x.2 < 4000.0);
        let mut enough = |f: &&Found| {
            let i = seen.iter().position(|x| x.0 == f.song).unwrap_or_else(|| {
                seen.push((f.song, 0, now));
                seen.len() - 1
            });
            (seen[i].1, seen[i].2) = (seen[i].1 + 1, now);
            seen[i].1 >= f.looks
        };
        let hit = |f: &Found| SongHit { song: f.song, slide: f.slide, hits: Some(f.n), block: Some(f.n), block_w: Some(f.w), window: Some(false), ..Default::default() };
        found.iter().filter(|f| !on.contains(&f.song)).filter(&mut enough).map(hit).collect()
    }
    /// The song that is on that the words looked at last (`sung`) are a line of
    pub fn sung_on(&self) -> Option<i64> {
        self.live.own
    }
    /// -> the songs found, and whether the words are a song's line (one that is on, too)
    fn look(&mut self, cur: &[String], now: f64, on: &[i64], had: &[i64], band: bool) -> (Vec<Found>, bool) {
        // (after the end of the sentence before: a line is often sung over two of them)
        let wm = self.opts.window_ms;
        let before: Vec<&String> = self.win.iter().filter(|x| now - x.t <= wm).flat_map(|x| x.words.iter()).collect();
        let cur = &cur[cur.len().saturating_sub(12)..];
        let words: Vec<String> = before[before.len().saturating_sub(16 - cur.len())..].iter().map(|x| (*x).clone()).chain(cur.iter().cloned()).collect();
        let from = words.len() - cur.len();
        let w: Vec<String> = words.iter().map(|x| soft(x)).collect();
        let wj = joins(&words);
        let mut live = std::mem::take(&mut self.live);
        live.shared.resize(self.index.n(), 0.0);
        let mut touched: Vec<u32> = Vec::new();
        for (i, t) in w.iter().enumerate() {
            if jlen(t) < 2 || w[..i].contains(t) {
                continue;
            }
            let Some(p) = self.index.post(t).filter(|p| p.len() <= 2500) else { continue };
            // (what was just said counts more: the sentence before may be of the song before)
            let f = jmin(6.0, self.index.idf(t)) as f32 * if w[from..].contains(t) { 1.0 } else { 0.5 };
            for &id in p {
                let x = &mut live.shared[id as usize];
                if *x == 0.0 {
                    touched.push(id);
                }
                *x += f;
            }
        }
        // the slides with the most of these words, and those with the most of the last five
        let by = |a: &u32, b: &u32| live.shared[*b as usize].total_cmp(&live.shared[*a as usize]).then(a.cmp(b));
        let mut top: Vec<u32> = touched.iter().copied().filter(|&id| live.shared[id as usize] >= 6.0).collect();
        if top.len() > 24 {
            top.select_nth_unstable_by(24, by);
            top.truncate(24);
        }
        let mut late: HashMap<u32, f32> = HashMap::new();
        for t in w[from.max(w.len().saturating_sub(5))..].iter().filter(|t| jlen(t) >= 2) {
            for &id in self.index.post(t).filter(|p| p.len() <= 600).unwrap_or(&[]) {
                *late.entry(id).or_insert(0.0) += jmin(6.0, self.index.idf(t)) as f32;
            }
        }
        let mut late: Vec<(u32, f32)> = late.into_iter().filter(|x| !top.contains(&x.0)).collect();
        late.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| by(&a.0, &b.0)));
        top.extend(late.into_iter().take(16).map(|x| x.0));
        // … and the likeliest ones of the songs that are on
        self.slides_of();
        for si in on {
            let ids = self.by_song.as_ref().and_then(|m| m.get(si)).map_or(&[][..], Vec::as_slice);
            let mut l: Vec<u32> = ids.iter().map(|&x| x as u32).filter(|x| live.shared[*x as usize] > 0.0 && !top.contains(x)).collect();
            l.sort_unstable_by(by);
            top.extend(l.into_iter().take(3));
        }
        let mut list: Vec<(Found, usize)> = Vec::new(); // (each song's best slide, and where in it the stretch begins)
        let mut own = Stretch::default();
        live.own = None;
        for &id in &top {
            let Some(&[song, slide, _]) = self.index.ids().get(id as usize) else { continue };
            let toks = self.index.toks(id as usize);
            let s = stretch(&w, &toks, &self.weights(&toks), from, &wj, &mut live.buf);
            if on.contains(&song) {
                if s.w > own.w {
                    own = s;
                    live.own = (s.n >= 4 && s.w >= 15.0).then_some(song);
                }
                continue;
            }
            let f = (Found { song, slide, n: s.n, w: s.w, looks: 1 }, s.v0);
            match list.iter_mut().find(|x| x.0.song == song) {
                Some(x) if f.0.w > x.0.w => *x = f,
                Some(_) => {}
                None => list.push(f),
            }
        }
        touched.iter().for_each(|&id| live.shared[id as usize] = 0.0);
        self.live = live;
        // (of songs with the same line, the one that had its card, then one that begins with it)
        let known = |x: &Found| had.iter().position(|s| *s == x.song).unwrap_or(usize::MAX);
        list.sort_by(|(a, i), (b, j)| b.w.total_cmp(&a.w).then(b.n.cmp(&a.n)).then(known(a).cmp(&known(b))).then((a.slide > 0).cmp(&(b.slide > 0))).then(i.cmp(j)).then(a.slide.cmp(&b.slide)).then(a.song.cmp(&b.song)));
        let best = list.first().map(|x| x.0);
        let line = self.live.own.is_some() || best.is_some_and(|b| b.n >= 4 && b.w >= 15.0);
        // three words or more of a title, from its start
        for i in 0..if band { cur.len().saturating_sub(2) } else { 0 } {
            let mut c = cur[i..].to_vec();
            let mut named = None;
            if let Some(x) = c[0].strip_prefix('و').filter(|x| jlen(x) >= 3).map(str::to_string) {
                let and = std::mem::replace(&mut c[0], x);
                named = self.begins(&c);
                if named.is_none() {
                    c[0] = and;
                }
            }
            let Some((h, n)) = named.or_else(|| self.begins(&c)).filter(|(h, n)| *n >= 3 && !on.contains(&h.song)) else { continue };
            let v = c[..n].iter().map(|x| jmin(6.0, self.index.idf(&soft(x)))).sum::<f64>();
            let again = |x: &(Found, usize)| x.0.w >= v - 0.1 && x.0.song != h.song && had.contains(&x.0.song);
            if v > own.w + 2.0 && best.is_none_or(|b| v >= b.w - 1.0 || b.song == h.song) && !list.iter().any(again) {
                return (vec![Found { song: h.song, slide: 0, n: n as i64, w: v, looks: 1 }], line);
            }
        }
        let Some(b) = best.filter(|b| b.w >= own.w + 5.0) else { return (Vec::new(), line) };
        if !band {
            let sure = b.n >= 5 && b.w >= 20.0 && list.get(1).is_none_or(|x| b.w - x.0.w >= 4.0);
            return (if sure { vec![Found { looks: 2, ..b }] } else { Vec::new() }, line);
        }
        if b.n < 4 || b.w < 15.0 {
            return (Vec::new(), line);
        }
        let same = |x: &&(Found, usize)| x.0.w >= b.w - 0.1 && x.0.n >= b.n;
        let most = if had.contains(&b.song) { 1 } else { 2 };
        (list.iter().take_while(same).take(most).map(|x| x.0).collect(), line)
    }
    /// each song's slides, by their numbers in the index
    fn slides_of(&mut self) {
        if self.by_song.is_none() {
            let mut m: HashMap<i64, Vec<usize>> = HashMap::new();
            for (id, x) in self.index.ids().iter().enumerate() {
                m.entry(x[0]).or_default().push(id);
            }
            self.by_song = Some(m);
        }
    }

    /// the weights of an item's words as SongLines lines them up: min(6, idf)
    fn weights(&self, toks: &[&str]) -> Vec<f64> {
        toks.iter().map(|t| jmin(6.0, self.index.idf(t))).collect()
    }

    /// A finished sentence while the band plays and no song is up (the console asks then): each song it is like (its best
    /// slide, by the rare words they share, in their order), added to what the sentences of the last minute said of that
    /// song (fading: half gone in 30 s). A card when one song has three sentences or more for it and is well ahead of the
    /// next. For hearing that gets few words of a line right, but of the same song again and again: on 6 Dec Google heard
    /// «يا يسوع يا غالي» as «يا غالي», «حققي لي امالي», «يا غالي على قلبي العالي», and the card came 98 s after the first
    /// words; this way 25 s (the 20 YouTube songs: the slowest card through Google 34 s, not 98; no wrong card more).
    pub fn evidence(&mut self, text: &str, now: f64) -> Option<SongHit> {
        let o = self.opts;
        let ev = self.ev.get_or_insert_with(Evidence::default);
        if let Some(t) = ev.t {
            let k = js_exp(-(now - t) / 1000.0 / o.ev_tau);
            ev.songs.retain(|_, e| {
                e.v *= k;
                e.v >= 0.5
            });
        }
        ev.t = Some(now);
        let words = qtokens(text);
        if words.len() < 2 || !self.index.ready() {
            return None;
        }
        let w: Vec<String> = words.iter().map(|x| soft(x)).collect();
        let wj = joins(&words);
        let mut score: IndexMap<u32, f64> = IndexMap::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for t in &w {
            if seen.contains(t.as_str()) || jlen(t) < 2 {
                continue;
            }
            seen.insert(t);
            let Some(p) = self.index.post(t) else { continue };
            if p.len() > 2500 {
                continue;
            }
            let f = js_log(self.index.n() as f64 / p.len() as f64);
            for &k in p {
                *score.entry(k).or_insert(0.0) += f;
            }
        }
        let mut cand: Vec<(u32, f64)> = score.into_iter().collect();
        cand.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut best: IndexMap<i64, (f64, i64)> = IndexMap::new();
        for &(id, _) in cand.iter().take(60) {
            let toks = self.index.toks(id as usize);
            let wv = self.weights(&toks);
            let a = align_words(&w, &toks, &wv, 0, &wj);
            if a.n < 2 || a.block < o.ev_block || (a.n as f64) / ((a.w1 - a.w0 + 1) as f64) < 0.5 {
                continue;
            }
            let Some(&[song, slide, _]) = self.index.ids().get(id as usize) else { continue };
            if best.get(&song).is_none_or(|b| a.score > b.0) {
                best.insert(song, (a.score, slide));
            }
        }
        let ev = self.ev.get_or_insert_with(Evidence::default);
        for (song, (sc, slide)) in best {
            let e = ev.songs.entry(song).or_insert(EvSong { v: 0.0, n: 0, slide });
            e.v += sc;
            e.n += 1;
            e.slide = slide;
        }
        let (mut s1, mut e1, mut e2): (i64, Option<EvSong>, f64) = (0, None, 0.0);
        for (&s, e) in &ev.songs {
            if e1.is_none_or(|x| e.v > x.v) {
                if let Some(x) = e1 {
                    e2 = e2.max(x.v);
                }
                s1 = s;
                e1 = Some(*e);
            } else {
                e2 = e2.max(e.v);
            }
        }
        let e1 = e1?;
        (e1.v >= o.ev_th && e1.n as f64 >= o.ev_min && e1.v >= o.ev_ratio * e2).then(|| SongHit {
            song: s1,
            slide: e1.slide,
            evidence: Some(to_fixed(e1.v, 1)),
            window: Some(true),
            ..Default::default()
        })
    }

    /// A finished sentence that is a song's title, word for word (a title is mostly its first line: «يغفر ذنبي»; 6 Dec,
    /// through Google, little more of that song was heard for three minutes). The console asks only while the band plays.
    pub fn title(&self, text: &str) -> Option<SongHit> {
        let w: Vec<String> = qtokens(text).iter().map(|x| soft(x)).collect();
        if w.len() < 2 {
            return None;
        }
        let list = self.titles.get(&w[0])?;
        list.iter().find(|(_, t)| *t == w).map(|(si, _)| SongHit { song: *si as i64, slide: 0, title: Some(true), ..Default::default() })
    }

    /// A finished sentence while the band plays, when the rest found no song: the sentences of the last 15 seconds put
    /// together and looked for as the search boxes do (FuzzyQuoteIndex.search: letters heard differently, words in another
    /// order). The user, 10 Dec 2026: «if there is music playing, it should string together the short sentences to find
    /// the song being sung». A card when one slide has 7 in 10 of the words or more, mostly in their order and spelt
    /// closely, and no other song's slide comes near. Two sentences or more: one alone, a verse said a little differently
    /// («توبه للرجل الذي لا يثق في مشوره الاشرار») looks like a song's line. (8 days of logs, 900 sentences: every song the
    /// rest found, this found too, and two more, «هو اللي بيدعي الغير موجود» and «أقوياء في المسيح» sung over and over;
    /// no wrong song.) now: the time heard() was given for the sentence. -> { song, slide, window, searched } or None
    pub fn searched(&self, now: f64) -> Option<SongHit> {
        let w: Vec<&Said> = self.win.iter().filter(|x| now - x.t <= self.opts.search_ms).collect();
        let all: Vec<&str> = w.iter().flat_map(|x| x.words.iter().map(String::as_str)).collect();
        let words = &all[all.len().saturating_sub(14)..];
        if w.len() < 2 || w.last().is_none_or(|x| x.t != now) || words.len() < 5 {
            return None;
        }
        let o = SearchOpts { limit: Some(12), typing: Some(false), all_up_to: Some(4), need_ratio: Some(0.7), ..Default::default() };
        let r = self.index.search(&words.join(" "), &o)?;
        let top = r.first()?;
        let good = |x: &SlideHit| x.of >= 4 && x.matched as f64 / x.of as f64 >= 0.7 && x.order >= 0.7 && x.sim >= 0.8;
        if !good(top) || r.iter().any(|x| x.id[0] != top.id[0] && x.matched + 1 >= top.matched && good(x)) {
            return None;
        }
        Some(SongHit { song: top.id[0], slide: top.id[1], window: Some(true), searched: Some(true), ..Default::default() })
    }

    /// A finished sentence, while the words of song si are on the screen: the slides of that song it is from, best first
    /// (none: not a line of it). Looked for before any other song: a line of the song being sung is not another song's
    /// (4 Dec: «اسمي مكتوب هناك», sung with «سوف ينتهي العذاب» up, was taken for a line of «أنا المؤمن أنا المفدي», whose
    /// card then went up). Each slide is lined up with the sentence itself, the line being sung now (the 20 s before it
    /// may be the slide before: the screen jumped to a chorus while a verse went on); a sentence of a word or two goes with
    /// those of the moment before it. Two words of a slide in their order are enough here, rare enough together (score:
    /// the words' rarity among all the songs' slides, as for the cards): one song's slides are looked at, not 11,000.
    pub fn follow(&mut self, text: &str, now: f64, si: i64) -> Vec<FollowHit> {
        let cur = qtokens(text);
        let fm = self.opts.follow_ms;
        self.fwin.retain(|x| x.si == si && now - x.t <= fm);
        if cur.is_empty() {
            return Vec::new();
        }
        self.fwin.push(Said { t: now, si, words: cur.clone() });
        let (mut words, mut from) = (cur.clone(), 0);
        if cur.len() < 3 {
            let all: Vec<String> = self.fwin.iter().flat_map(|x| x.words.iter().cloned()).collect();
            words = last_n(&all, 8);
            from = words.len() - cur.len();
        }
        self.slides_of();
        let w: Vec<String> = words.iter().map(|x| soft(x)).collect();
        let wj = joins(&words);
        let mut out = Vec::new();
        let ids: &[usize] = self.by_song.as_ref().and_then(|m| m.get(&si)).map_or(&[], Vec::as_slice);
        for &id in ids {
            let toks = self.index.toks(id);
            let wv = self.weights(&toks);
            let a = align_words(&w, &toks, &wv, from, &wj);
            if a.n < 2 || a.fresh < 1 || a.block < 2 || a.score < self.opts.follow_score {
                continue;
            }
            if (a.n as f64) / ((a.w1 - a.w0 + 1) as f64) < 0.5 {
                continue; // (the words matched are close together in what was sung)
            }
            // move: enough to take the screen there — three words of the slide in their order, half of what was sung or
            // more. (Two words in order are in one sentence of talk in fifty, for a song left up; three, with half the
            // sentence, in one in 1,400, the 3–4 Dec sessions held against 305 songs; of the lines sung, 39 of 48.)
            let src = self.index.ids().get(id).map_or(0, |x| x[1]);
            out.push(FollowHit { src, score: a.score, n: a.n, block: a.block, mv: a.block >= 3 && a.n as f64 / words.len() as f64 >= 0.5 });
        }
        out.sort_by(|x, y| y.score.total_cmp(&x.score));
        out
    }

    /// the words of a song's first slide (soft)
    fn opening(&mut self, si: i64) -> Vec<String> {
        if self.first_ids.is_none() {
            let mut m = HashMap::new();
            for (id, x) in self.index.ids().iter().enumerate() {
                if x[1] == 0 {
                    m.insert(x[0], id);
                }
            }
            self.first_ids = Some(m);
        }
        match self.first_ids.as_ref().and_then(|m| m.get(&si)) {
            Some(&id) => self.index.toks(id).into_iter().map(String::from).collect(),
            None => Vec::new(),
        }
    }

    /// A hymn announced or named: the words that follow («ترنيمة …»). The song whose title they begin with (the longest; a
    /// word of a long title may be heard differently), or one with a line they begin with: three words of it or more in
    /// order when it was announced or called «ترنيمة» (strong), four as for a line sung otherwise («موقع تسبيح. طب أجيب لك
    /// حاجة…» is talk). -> { song, slide, how: 'title' | 'line' } or None
    pub fn named<S: AsRef<str>>(&mut self, words: &[S], strong: bool) -> Option<SongHit> {
        // («محلى الإخوة» is «ما أحلى الإخوة»)
        let normed: Vec<String> = words.iter().map(|x| normalize(x.as_ref())).filter(|x| !x.is_empty()).collect();
        let mut w = spoken(&normed);
        let skip = w.iter().take_while(|x| is_filler(x)).count(); // («آآ تكفيني نعمتك»)
        w.drain(..skip);
        w.truncate(10);
        let s: Vec<String> = w.iter().map(|x| soft(x)).collect();
        if s.len() < 2 {
            return None;
        }
        let mut best: Option<(usize, usize)> = None;
        let list = self.titles.get(&s[0]).cloned().unwrap_or_default();
        for (si, t) in &list {
            if t.len() > s.len() {
                continue;
            }
            let m = (0..t.len()).filter(|&i| quote_eq(&s[i], &t[i])).count();
            if m < t.len() - usize::from(t.len() >= 4) {
                continue;
            }
            // two more words of the name said after the title, neither of them how its first line goes on: another song
            // that begins alike («أنا أكتر واحد» is not «أنا أكتر واحد محتاج لك», «قدوس قدوس» not «قدوس قدوس قدوس ها صوت
            // الملائكة»). (Not words of what is said next: «… وبعدها نصلي».)
            let mut after = Vec::new();
            for x in w.iter().skip(t.len()).take(2) {
                if x.starts_with('و') || is_connect(x) || is_after_cue(x) {
                    break;
                }
                after.push(soft(x));
            }
            if after.len() == 2 {
                let open = self.opening(*si as i64);
                let next = &open[t.len().min(open.len())..(t.len() + 3).min(open.len())];
                if !after.iter().any(|x| next.iter().any(|y| quote_eq(x, y))) {
                    continue;
                }
            }
            if best.is_none_or(|b| m > b.1) {
                best = Some((*si, m));
            }
        }
        if let Some((si, _)) = best {
            return Some(SongHit { song: si as i64, slide: 0, how: Some("title"), ..Default::default() });
        }
        let line = |q: &SlideMatch| SongHit { song: q.book, slide: q.chapter, how: Some("line"), ..Default::default() };
        let q = self.index.query(&w, 0, &Self::qo(3, 1));
        if let Some(q) = &q {
            let ge = |n: i64| q.block.is_some_and(|b| b >= n);
            let gef = |n: f64| q.block_w.is_some_and(|b| b >= n);
            if q.w0 == Some(0) && (if strong { ge(3) && gef(13.0) } else { ge(4) && gef(15.0) }) {
                return Some(line(q));
            }
            // … or a long stretch of a line a word or a few on, its first words heard differently (12 Dec at church: «آخر
            // ترنيمة دي، تعالوا نقف. | كلماتك يا سيدنا اتجسدت وجيت لينا نورك نور أراضينا» — «ليك المجد يا فادينا» sung, its first
            // line heard as «كلماتك يا سيدنا», then the next two word for word. The card looked YouTube up for what was heard;
            // the user: «it looked up what she said instead of getting the actual name from the database».)
            if strong && q.w0.is_some_and(|x| x > 0 && x <= 4) && ge(4) && gef(18.0) {
                return Some(line(q));
            }
        }
        if !strong {
            return None;
        }
        // asked for as a hymn, and its title heard a little differently (2 Dec: «ترنيمة وص البحر الهايش» for «وسط البحر
        // الهايج», nothing found): the title most of whose words are what was said
        if let Some((id, _)) = nearest_title(&w, &self.near_titles) {
            return Some(SongHit { song: id as i64, slide: 0, how: Some("title"), near: Some(true), ..Default::default() });
        }
        // … or its words run together, or split, another way, a letter or two heard differently (5 Dec: «يا محبوب ما تخافش»
        // for «يا محبوب ماتخاف شي», «تسبيح للرب هيعلى» for «تسبيح للرب يعلا»; the Lyrics search found them, the card did not)
        if let Some(j) = self.joined(&w) {
            return Some(SongHit { song: j as i64, slide: 0, how: Some("title"), near: Some(true), ..Default::default() });
        }
        // … or a line from inside the song, every word of it in its order, in one song only (8 Dec 2026: «ترنيمة يا أبانا حمدًا
        // ليك», the 4th line of «أضاءت علينا», found nothing: its common words weighed too little for the line match above)
        if w.len() >= 3 && w.iter().map(|x| jlen(x)).sum::<usize>() >= 10 {
            let o = SearchOpts { need: Some(w.len()), limit: Some(12), typing: Some(false), ..Default::default() };
            let r = self.index.search(&w.join(" "), &o)?;
            let whole = |x: &SlideHit| x.matched == x.of && x.order >= 0.99 && x.sim >= 0.85;
            if let Some(top) = r.first() {
                if whole(top) && !r.iter().any(|x| x.id[0] != top.id[0] && whole(x)) {
                    return Some(SongHit { song: top.id[0], slide: top.id[1], how: Some("line"), near: Some(true), ..Default::default() });
                }
            }
        }
        None
    }

    /// The song whose title these words are, or begin with, when no word for a hymn is there to say so: as
    /// `SongIndex::begins`, three words or more from its start, every one as it is written, or a title of two and no more.
    /// -> the song, and how many of the words are its title
    pub fn begins<S: AsRef<str>>(&self, words: &[S]) -> Option<(SongHit, usize)> {
        let normed: Vec<String> = words.iter().map(|x| normalize(x.as_ref())).filter(|x| !x.is_empty()).collect();
        let w = spoken(&normed);
        let s: Vec<String> = w.iter().map(|x| soft(x)).collect();
        let mut best: Option<(usize, bool, usize)> = None; // (words, all of the title, song)
        for (si, t) in self.titles.get(s.first()?)? {
            let n = t.iter().zip(&s).take_while(|(a, b)| quote_eq(a, b)).count();
            let whole = n == t.len();
            // (a title that goes on with other words than the ones said is another song's)
            if (whole || n == s.len()) && plain_name(&w[..n], whole && n == s.len()) && best.is_none_or(|b| (n, whole) > (b.0, b.1)) {
                best = Some((n, whole, *si));
            }
        }
        best.map(|(n, _, si)| (SongHit { song: si as i64, slide: 0, how: Some("title"), ..Default::default() }, n))
    }

    /// The title whose letters are what was said, run together: its first word the same, then at most one letter in six
    /// heard differently (the words said after the title not counted). -> its song, or None
    fn joined(&self, w: &[String]) -> Option<usize> {
        if w.len() < 2 {
            return None;
        }
        let s0 = soft(&w[0]);
        let said = u16s(&w.iter().map(|x| soft(x)).collect::<String>());
        let mut best: Option<(usize, f64, usize)> = None;
        for (k, list) in &self.titles {
            if !quote_eq(k, &s0) {
                continue;
            }
            for (si, t) in list {
                let tj = u16s(&t.concat());
                if tj.len() < 8 || said.len() + 2 < tj.len() {
                    continue;
                }
                let d = prefix_dist(&tj, &said[..(tj.len() + 2).min(said.len())]);
                let sim = 1.0 - d as f64 / tj.len() as f64;
                if sim >= 0.83 && best.is_none_or(|b| sim > b.1 || (sim == b.1 && tj.len() > b.2)) {
                    best = Some((*si, sim, tj.len()));
                }
            }
        }
        best.map(|b| b.0)
    }
    pub fn reset(&mut self) {
        self.win.clear();
    }
}
