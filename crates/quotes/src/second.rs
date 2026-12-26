//! A second look at the words said (26 Dec 2026, the user: "find the verse based on the context … limiting wrong verses", then
//! "Build the fixes"). The rules of `fuzzy` look for a stretch of a verse in its order; this one asks which verse of the whole
//! Bible shares the most of the last words, whatever their order, and how often preachers quote it. No AI: word stems, how rare
//! each is (BM25), and a count.
//!
//! What it is for:
//! - `best`: the verse these words are from, with how sure that is: a card to check when the other rules found nothing;
//! - `place`: where a verse found by the other rules stands among all verses: a doubtful card is held back when it stands low
//!   (`Held::doubtful`);
//! - `among`: the best of the verses that have a chapter and verse number, when the book's name was not understood.
//!
//! The numbers in `Sure` and `Held` were made on services of this church and tested on others (ten sessions, 8.7 hours, 487 verses
//! listed by hand; crates/quotes/NOTES.md, "26 Dec 2026"). Arabic only.

use crate::words::js_log;
use aca_text::{Bible, PlaceAlone, normalize};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// How many times each verse is quoted in 1,795 sermons (44,575 quotes, found in their captions by the verse's own words): for each
/// quoted verse, in order, how far it is from the one before (book * 65536 + chapter * 256 + verse) and the count, 7 bits a byte
static QUOTED: &[u8] = include_bytes!("quoted.bin");

/// what a verse is looked for in: the last words said, …
const LAST_WORDS: usize = 26;
/// … of the last while (ms)
const LAST_MS: f64 = 25000.0;
/// how sure `best` must be for a card. (On ten sessions it was not made on, 8.7 hours, 487 verses: 338 were found without it, and 69 cards
/// nobody asked for; with it, and doubtful cards held back, 354 and 50 at 0.71, 359 and 59 at 0.6, 363 and 71 at 0.5. The user: a verse
/// missed matters more than a card too many.)
const SURE: f64 = 0.6;
/// … and `among`: right in 98 of 100 of the places it was tried on
const PLACE_SURE: f64 = 0.8;
/// how long the words after a place are looked at for whose it is (ms)
const PLACE_MS: f64 = 30000.0;

const BEFORE: [&str; 12] = ["وال", "فال", "بال", "كال", "لل", "ال", "و", "ف", "ب", "ل", "ك", "ه"];
const AFTER: [&str; 20] =
    ["هما", "كما", "تين", "ات", "ون", "ين", "ها", "هم", "هن", "نا", "كم", "وا", "ان", "ته", "تك", "ه", "ي", "ك", "ت", "ا"];

/// A word without what is joined to it, one thing at each end («والمحبة» and «محبتي»: «محب»), three letters left at least
fn stem(w: &str) -> &str {
    let letters = |x: &str| x.chars().count();
    let w = BEFORE.iter().find_map(|p| w.strip_prefix(p).filter(|r| letters(r) >= 3)).unwrap_or(w);
    AFTER.iter().find_map(|s| w.strip_suffix(s).filter(|r| letters(r) >= 3)).unwrap_or(w)
}
/// the stems of a text, in order (words of one letter left out)
fn stems(text: &str) -> Vec<String> {
    let t = normalize(text).replace('ء', "");
    t.split(' ').filter(|w| w.chars().nth(1).is_some()).map(|w| stem(w).to_string()).collect()
}

/// How sure the second look is that these words are that verse, 0 to 1: a sum of twelve numbers about them, through a logistic curve
#[derive(Debug, Clone, Copy)]
pub struct Sure {
    w: [f64; 12],
    b: f64,
}
impl Sure {
    /// for `best`, made on the sermons of 5, 12 and 19 Dec 2026
    pub const VERSE: Sure = Sure { w: [1.27975, 1.85325, 0.75649, 0.0, 0.95467, -2.91304, -7.58075, 5.01922, -0.31443, 2.89657, 1.58523, 11.67129], b: -8.38136 };
    /// for `among`, made on 400 places said in sermons, the book's name taken out
    pub const PLACE: Sure = Sure { w: [-2.79419, 0.37453, -0.53063, 0.0, 1.85496, 3.14439, -7.324, 8.94721, 7.95955, -2.09287, 4.57036, 5.82031], b: -1.2743 };
    fn of(&self, x: &[f64; 12]) -> f64 {
        1.0 / (1.0 + (-(self.w.iter().zip(x).map(|(a, b)| a * b).sum::<f64>() + self.b)).exp())
    }
}

/// A verse the second look has for the words
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Second {
    pub book: i64,
    pub chapter: i64,
    pub verse: i64,
    pub sure: f64,
    /// how many different words (stems) of the verse were said, the share of the verse they are (rare words weigh more), the longest
    /// run of them in a row, and what they weigh
    pub shared: i64,
    pub coverage: f64,
    pub run: i64,
    pub weight: f64,
}

/// Where a verse stands among all of them for the words: 1 is the first (it or a verse beside it), how far it is behind the first, its
/// score and what its words alone are worth
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub rank: usize,
    pub gap: f64,
    pub score: f64,
    pub words: f64,
}
impl Place {
    /// the better of two looks (a card is judged by the looks of the last second and a half)
    pub fn or(self, o: Place) -> Place {
        Place { rank: self.rank.min(o.rank), gap: self.gap.min(o.gap), score: self.score.max(o.score), words: self.words.max(o.words) }
    }
}

/// What a card says of its quote (CardMatch), for `doubtful`
#[derive(Debug, Clone, Copy, Default)]
pub struct Held {
    pub hits: i64,
    pub coverage: f64,
    pub fresh: i64,
    pub block: i64,
    pub block_w: f64,
    pub weight: f64,
    pub fuzzy: bool,
    pub live: bool,
    pub intro: bool,
    pub whole: bool,
}
impl Held {
    /// A card that would not go up by itself, and that the second look does not agree with: most likely talk that shares a few words
    /// with a verse. (497 cards of 15 sessions judged by hand, 107 of 205 cards of this kind wrong: 59 of those are held back, and 1 of
    /// the 98 right ones. Each session judged with numbers made on the others.)
    pub fn doubtful(&self, p: Place) -> bool {
        let on = |x: bool| f64::from(u8::from(x));
        let x = 0.12 * self.hits as f64 + 1.30768 * self.coverage - 0.24377 * self.fresh as f64 + 0.04655 * self.block as f64 + 0.15417 * self.block_w + 0.02043 * self.weight
            - 5.86622 * on(self.fuzzy)
            - 0.39757 * on(self.live)
            + 0.57662 * on(self.intro)
            + 2.14487 * on(self.whole)
            - 0.47384 * (p.rank as f64).ln()
            - 0.06628 * p.gap
            + 0.14258 * p.score
            - 0.2306 * p.words / 20.0
            + 4.02947;
        1.0 / (1.0 + (-x).exp()) < 0.2023
    }
}

/// The words of one look, against every verse
pub struct Look {
    /// the stems said, in order, as the index numbers them (None: in no verse)
    said: Vec<Option<u16>>,
    /// for each verse: what its shared words are worth, and with how often it is quoted, in standard deviations
    words: Vec<f32>,
    score: Vec<f32>,
    /// what the words said weigh, all of them
    weight: f64,
}

/// The index: which verses have which stems
pub struct SecondLook {
    /// book, chapter, verse
    ids: Vec<[u8; 3]>,
    /// where each chapter begins in `ids`
    chapters: HashMap<(u8, u8), u32>,
    stems: HashMap<String, u16>,
    idf: Vec<f64>,
    /// for each stem its verses, and what it is worth in each
    post_at: Vec<u32>,
    post: Vec<u16>,
    worth: Vec<f32>,
    /// each verse's stems in order
    text_at: Vec<u32>,
    text: Vec<u16>,
    /// what a verse's different stems weigh
    weights: Vec<f32>,
    /// half of how often it is quoted (logarithm, in standard deviations)
    quoted: Vec<f32>,
}

fn quoted_counts() -> HashMap<u32, u32> {
    let mut it = QUOTED.iter();
    let mut next = || -> Option<u32> {
        let (mut n, mut at) = (0u32, 0);
        loop {
            let b = *it.next()?;
            n |= u32::from(b & 127) << at;
            if b < 128 {
                return Some(n);
            }
            at += 7;
        }
    };
    let (mut out, mut key) = (HashMap::new(), 0);
    while let (Some(d), Some(n)) = (next(), next()) {
        key += d;
        out.insert(key, n);
    }
    out
}

impl SecondLook {
    pub fn new(bible: &Bible) -> SecondLook {
        let (mut ids, mut chapters, mut names, mut text_at, mut text) = (Vec::new(), HashMap::new(), HashMap::<String, u16>::new(), vec![0u32], Vec::new());
        for b in 1..=66i64 {
            for c in 1..=bible.chapter_count(b) {
                chapters.insert((b as u8, c as u8), ids.len() as u32);
                for v in 1..=bible.verse_count(b, c) {
                    ids.push([b as u8, c as u8, v as u8]);
                    for s in stems(bible.verse(b, c, v).unwrap_or("")) {
                        let n = names.len() as u16;
                        text.push(*names.entry(s).or_insert(n));
                    }
                    text_at.push(text.len() as u32);
                }
            }
        }
        let (n, kinds) = (ids.len(), names.len());
        let of = |v: usize| &text[text_at[v] as usize..text_at[v + 1] as usize];
        // (each verse's different stems with how many times: sorted, so a stem's verses come in order)
        let mut pairs: Vec<(u16, u16, u16)> = Vec::with_capacity(text.len());
        for v in 0..n {
            let mut w = of(v).to_vec();
            w.sort_unstable();
            for same in w.chunk_by(|a, b| a == b) {
                pairs.push((same[0], v as u16, same.len() as u16));
            }
        }
        pairs.sort_unstable();
        let mut post_at = vec![0u32; kinds + 1];
        for p in &pairs {
            post_at[p.0 as usize + 1] += 1;
        }
        for k in 0..kinds {
            post_at[k + 1] += post_at[k];
        }
        let idf: Vec<f64> = (0..kinds).map(|k| f64::from(post_at[k + 1] - post_at[k])).map(|d| js_log(1.0 + (n as f64 - d + 0.5) / (d + 0.5))).collect();
        let mean = text.len() as f64 / n.max(1) as f64;
        // (BM25, k 1.2, b 0.6)
        let (mut post, mut worth) = (Vec::with_capacity(pairs.len()), Vec::with_capacity(pairs.len()));
        for &(s, v, c) in &pairs {
            let c = f64::from(c);
            post.push(v);
            worth.push((idf[s as usize] * c * 2.2 / (c + 1.2 * (0.4 + 0.6 * of(v as usize).len() as f64 / mean))) as f32);
        }
        let mut weights = vec![0f64; n];
        for &(s, v, _) in &pairs {
            weights[v as usize] += idf[s as usize];
        }
        let counts = quoted_counts();
        let q: Vec<f64> = ids.iter().map(|i| js_log(f64::from(counts.get(&(u32::from(i[0]) << 16 | u32::from(i[1]) << 8 | u32::from(i[2]))).copied().unwrap_or(0)) + 0.5)).collect();
        let m = q.iter().sum::<f64>() / n.max(1) as f64;
        let sd = (q.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / n.max(1) as f64).sqrt().max(1e-9);
        let quoted = q.iter().map(|x| ((x - m) / sd / 2.0) as f32).collect();
        let weights = weights.into_iter().map(|w| w as f32).collect();
        ids.shrink_to_fit();
        text.shrink_to_fit();
        SecondLook { ids, chapters, stems: names, idf, post_at, post, worth, text_at, text, weights, quoted }
    }
    fn text_of(&self, v: usize) -> &[u16] {
        &self.text[self.text_at[v] as usize..self.text_at[v + 1] as usize]
    }
    fn at(&self, book: i64, chapter: i64, verse: i64) -> Option<usize> {
        let first = *self.chapters.get(&(u8::try_from(book).ok()?, u8::try_from(chapter).ok()?))? as usize;
        let i = first + usize::try_from(verse).ok()?.checked_sub(1)?;
        self.ids.get(i).filter(|x| [i64::from(x[0]), i64::from(x[1]), i64::from(x[2])] == [book, chapter, verse]).map(|_| i)
    }
    /// is `b` the verse `a`, or one beside it?
    fn beside(&self, a: usize, b: usize) -> bool {
        a.abs_diff(b) <= 1 && self.ids[a][..2] == self.ids[b][..2]
    }

    /// The words, against every verse (about 0.1 ms)
    pub fn look(&self, text: &str) -> Look {
        let said: Vec<Option<u16>> = stems(text).iter().map(|s| self.stems.get(s).copied()).collect();
        let n = self.ids.len();
        let mut words = vec![0f32; n];
        let mut known: Vec<u16> = said.iter().flatten().copied().collect();
        known.sort_unstable();
        let mut weight = 0.0;
        for same in known.chunk_by(|a, b| a == b) {
            let s = same[0] as usize;
            weight += self.idf[s];
            // (a word said many times counts three times at most)
            let times = same.len().min(3) as f32;
            let its = self.post_at[s] as usize..self.post_at[s + 1] as usize;
            for (&v, &w) in self.post[its.clone()].iter().zip(&self.worth[its]) {
                words[v as usize] += times * w;
            }
        }
        let (sum, squares) = words.iter().fold((0f64, 0f64), |a, &x| (a.0 + f64::from(x), a.1 + f64::from(x) * f64::from(x)));
        let mean = sum / n.max(1) as f64;
        let sd = (squares / n.max(1) as f64 - mean * mean).max(0.0).sqrt().max(1e-6);
        let score = words.iter().zip(&self.quoted).map(|(&x, &q)| ((f64::from(x) - mean) / sd) as f32 + q).collect();
        Look { said, words, score, weight }
    }

    /// The verse these words are most likely from, and how sure that is
    pub fn best(&self, l: &Look) -> Option<Second> {
        let top = (0..self.ids.len()).max_by(|&a, &b| l.score[a].total_cmp(&l.score[b]).then(b.cmp(&a)))?;
        let next = l.score.iter().enumerate().filter(|(i, _)| !self.beside(top, *i)).map(|x| *x.1).fold(f32::MIN, f32::max);
        Some(self.second(l, top, next, Sure::VERSE))
    }
    /// … among the verses that have this chapter and verse: a place whose book was not understood. (None: no book has it)
    pub fn among(&self, l: &Look, chapter: i64, verse: i64) -> Option<Second> {
        let mut all: Vec<usize> = (1..=66).filter_map(|b| self.at(b, chapter, verse)).collect();
        all.sort_by(|&a, &b| l.score[b].total_cmp(&l.score[a]));
        let (&top, next) = (all.first()?, all.get(1).or(all.first())?);
        let mut s = self.second(l, top, l.score[*next], Sure::PLACE);
        if all.len() == 1 {
            s.sure = 1.0; // (one book alone has it: Psalm 118)
        }
        Some(s)
    }
    /// Where this verse stands (it or the one before or after it: a card may be a verse off)
    pub fn place(&self, l: &Look, book: i64, chapter: i64, verse: i64) -> Option<Place> {
        let v = self.at(book, chapter, verse)?;
        let near = v.saturating_sub(1)..=(v + 1).min(self.ids.len() - 1);
        let near = near.filter(|&i| self.beside(v, i));
        let (mut score, mut words) = (f32::MIN, 0f32);
        for i in near {
            (score, words) = (score.max(l.score[i]), words.max(l.words[i]));
        }
        let top = l.score.iter().copied().fold(f32::MIN, f32::max);
        Some(Place { rank: 1 + l.score.iter().filter(|&&x| x > score).count(), gap: f64::from(top - score), score: f64::from(score), words: f64::from(words) })
    }

    fn second(&self, l: &Look, v: usize, next: f32, sure: Sure) -> Second {
        let verse = self.text_of(v);
        let mut shared: Vec<u16> = l.said.iter().flatten().copied().filter(|s| verse.contains(s)).collect();
        shared.sort_unstable();
        shared.dedup();
        let weight: f64 = shared.iter().map(|&s| self.idf[s as usize]).sum();
        let (order, run) = in_order(&l.said, verse);
        let (top, gap, words) = (f64::from(l.score[v]), f64::from(l.score[v] - next), f64::from(l.words[v]));
        let coverage = weight / f64::from(self.weights[v]).max(1e-6);
        let x = [
            top / 10.0,
            gap / 5.0,
            words / 40.0,
            0.0,
            f64::from(self.quoted[v]) * 2.0 / 3.0,
            top.min(15.0) * gap.min(8.0) / 60.0,
            shared.len() as f64 / 8.0,
            coverage,
            weight / if l.weight > 0.0 { l.weight } else { 1.0 },
            order as f64 / 8.0,
            run as f64 / 5.0,
            weight / 40.0,
        ];
        let [book, chapter, n] = self.ids[v];
        Second { book: book.into(), chapter: chapter.into(), verse: n.into(), sure: sure.of(&x), shared: shared.len() as i64, coverage, run: run as i64, weight }
    }
    /// Memory held, in bytes (an estimate: arrays and the stems)
    pub fn heap_bytes(&self) -> usize {
        self.ids.capacity() * 3
            + self.chapters.capacity() * 8
            + self.stems.capacity() * (24 + 2 + 8)
            + self.stems.keys().map(String::capacity).sum::<usize>()
            + self.idf.capacity() * 8
            + (self.post_at.capacity() + self.text_at.capacity() + self.weights.capacity() + self.quoted.capacity()) * 4
            + self.worth.capacity() * 4
            + (self.post.capacity() + self.text.capacity()) * 2
    }
}

/// How many of the words said are the verse's in its order, others between them or not; and the longest run of them in a row
fn in_order(said: &[Option<u16>], verse: &[u16]) -> (usize, usize) {
    let (mut common, mut runs, mut longest) = (vec![0usize; verse.len() + 1], vec![0usize; verse.len() + 1], 0);
    for s in said {
        let (mut left, mut diagonal, mut before) = (0, 0, 0);
        for (j, v) in verse.iter().enumerate() {
            let same = s.as_ref() == Some(v);
            let up = common[j + 1];
            left = if same { diagonal + 1 } else { up.max(left) };
            diagonal = up;
            common[j + 1] = left;
            let was = runs[j + 1];
            runs[j + 1] = if same { before + 1 } else { 0 };
            before = was;
            longest = longest.max(runs[j + 1]);
        }
    }
    (common[verse.len()], longest)
}

/// The second look as a service goes: the last words said, the verses suggested, the places whose book was not understood.
pub struct Looker {
    pub index: Option<Arc<SecondLook>>,
    /// how sure it must be of a verse for a card (`SURE`)
    pub sure: f64,
    /// the last finished sentences, and when
    said: VecDeque<(f64, Vec<String>)>,
    /// the last looks: when, and the last words then
    looks: VecDeque<(f64, String)>,
    /// when each verse was last what the words were from, sure enough
    last: HashMap<(i64, i64, i64), f64>,
    places: Vec<(PlaceAlone, f64)>,
}
impl Default for Looker {
    fn default() -> Self {
        Looker { index: None, sure: SURE, said: VecDeque::new(), looks: VecDeque::new(), last: HashMap::new(), places: Vec::new() }
    }
}
impl Looker {
    pub fn reset(&mut self) {
        *self = Looker { index: self.index.take(), sure: self.sure, ..Looker::default() };
    }
    /// These words are being said, or were said just now
    pub fn hear(&mut self, text: &str, now: f64) {
        if self.index.is_none() {
            return;
        }
        let before = self.said.iter().filter(|x| now - x.0 < LAST_MS).flat_map(|x| x.1.iter().map(String::as_str));
        let words: Vec<&str> = before.chain(text.split_whitespace()).collect();
        let words = words[words.len().saturating_sub(LAST_WORDS)..].join(" ");
        self.looks.push_back((now, words));
        if self.looks.len() > 6 {
            self.looks.pop_front();
        }
    }
    /// … and the sentence is finished
    pub fn finished(&mut self, text: &str, now: f64) {
        if self.index.is_none() {
            return;
        }
        self.said.push_back((now, text.split_whitespace().map(str::to_string).collect()));
        if self.said.len() > 6 {
            self.said.pop_front();
        }
    }
    fn look(&self) -> Option<(&SecondLook, Look)> {
        let index = self.index.as_deref()?;
        let words = &self.looks.back()?.1;
        (words.split(' ').count() >= 3).then(|| (index, index.look(words)))
    }
    /// What these words are from: a verse, sure enough, with three different words of it at least, that was not it already in the last
    /// minute; and the verse of a place whose book was not understood
    pub fn see(&mut self, now: f64) -> (Option<Second>, Option<(Second, PlaceAlone)>) {
        self.places.retain(|p| now - p.1 <= PLACE_MS);
        let Some((index, l)) = self.look() else { return (None, None) };
        let verse = index.best(&l).filter(|s| s.sure >= self.sure && s.shared >= 3);
        let of = |p: &(PlaceAlone, f64)| index.among(&l, p.0.chapter, p.0.verse).filter(|s| s.sure >= 1.0 || (s.sure >= PLACE_SURE && s.shared >= 2)).map(|s| (s, p.0));
        let place = self.places.iter().find_map(of);
        if let Some((_, p)) = place {
            self.places.retain(|x| (x.0.chapter, x.0.verse) != (p.chapter, p.verse));
        }
        let verse = verse.filter(|s| self.last.insert((s.book, s.chapter, s.verse), now).is_none_or(|t| now - t >= 60000.0));
        (verse, place)
    }
    /// A place said with no book that was understood
    pub fn place(&mut self, p: PlaceAlone, now: f64) {
        match self.places.iter_mut().find(|x| (x.0.chapter, x.0.verse) == (p.chapter, p.verse)) {
            Some(x) => x.0 = p,
            None => {
                self.places.push((p, now));
                if self.places.len() > 3 {
                    self.places.remove(0);
                }
            }
        }
    }
    /// Would the second look rather hold this verse's card back? (By the looks of the last second and a half; without an index it says no.)
    pub fn doubts(&self, held: &Held, verse: (i64, i64, i64), now: f64) -> bool {
        let Some(index) = self.index.as_deref() else { return false };
        let looks = self.looks.iter().filter(|x| now - x.0 <= 1500.0);
        let places = looks.filter_map(|x| index.place(&index.look(&x.1), verse.0, verse.1, verse.2));
        places.reduce(Place::or).is_some_and(|p| held.doubtful(p))
    }
}
