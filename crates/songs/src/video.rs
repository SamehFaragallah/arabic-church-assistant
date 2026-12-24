//! VideoMatcher (engine.js 2153-2254): notices when the speaker says the title of a video in the service's playlists.

use crate::title::split_title;
use crate::types::{Video, VideoMatch};
use crate::words::{HYMN_SKEL, TITLE_COMMON, align, herald, herald_after, is_generic, split_ya, tok_sim, words_of};
use aca_text::normalize;
use crate::words::skel;
use aca_text::util::{is_js_space, jlen, strip_al};
use indexmap::{IndexMap, IndexSet};
use std::collections::{HashMap, HashSet};

/// A name a title holds, as words (the vocative split off), with the words that make it this title's own
#[derive(Debug, Clone, PartialEq)]
pub struct Phrase {
    pub words: Vec<String>,
    /// as written in the title, for the "Heard: …" note
    pub text: String,
    /// the words that make this title itself: «يا رب يا واحة» is «واحة», not «يا رب»
    pub content: Vec<String>,
}
/// A video's names (video: its place in the list)
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub video: usize,
    pub phrases: Vec<Phrase>,
}

/// `/^طبقه(\s|\d|$)/`: «طبقة 1» is the key it is played in, not a name
fn is_key_part(part: &str) -> bool {
    match part.strip_prefix("طبقه") {
        Some(r) => r.chars().next().is_none_or(|c| is_js_space(c) || c.is_ascii_digit()),
        None => false,
    }
}

/// Each title's own names, without what many titles in the list share (the VideoMatcher constructor)
pub(crate) fn build_entries(videos: &[Video]) -> Vec<Entry> {
    // boilerplate: title parts / words shared by many titles in the list ("توزيع بولس باسيلى")
    let parts: Vec<Vec<String>> = videos
        .iter()
        .map(|v| split_title(&v.title).iter().map(|p| normalize(p)).filter(|p| !p.is_empty()).collect())
        .collect();
    let mut part_count: IndexMap<&str, usize> = IndexMap::new();
    let mut later_count: HashMap<&str, usize> = HashMap::new();
    let mut word_count: HashMap<String, usize> = HashMap::new();
    for ps in &parts {
        for p in ps.iter().map(String::as_str).collect::<IndexSet<&str>>() {
            *part_count.entry(p).or_insert(0) += 1;
        }
        for p in ps.iter().skip(1).map(String::as_str).collect::<IndexSet<&str>>() {
            *later_count.entry(p).or_insert(0) += 1;
        }
        let joined = ps.join(" ");
        for w in joined.split(' ').collect::<HashSet<&str>>() {
            *word_count.entry(w.to_string()).or_insert(0) += 1;
        }
    }
    let n = videos.len();
    // ... and singer / team / album names that follow the song's name in 3 or more titles ("ترنيمة … - الحياة الأفضل"):
    // saying them can't tell which video is meant
    let boiler: HashSet<&str> = part_count
        .iter()
        .filter(|&(p, &c)| {
            (n >= 3 && c as f64 >= f64::max(3.0, n as f64 * 0.25)) || later_count.get(p).copied().unwrap_or(0) >= 3
        })
        .map(|(p, _)| *p)
        .collect();
    // (also misspelled in titles: "ترنمية")
    let common_word = |w: &str| {
        is_generic(w) || skel(w) == *HYMN_SKEL || (n >= 4 && word_count.get(w).copied().unwrap_or(0) as f64 >= n as f64 * 0.6)
    };
    parts
        .iter()
        .enumerate()
        .map(|(i, ps)| {
            let mut phrases = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            for part in ps {
                if boiler.contains(part.as_str()) || is_key_part(part) {
                    continue;
                }
                let toks: Vec<&str> = part.split(' ').filter(|w| !w.is_empty()).collect();
                let (mut a, mut b) = (0, toks.len());
                while a < b && common_word(toks[a]) {
                    a += 1;
                }
                while a < b && common_word(toks[b - 1]) {
                    b -= 1;
                }
                let toks = &toks[a..b];
                let key = toks.join(" ");
                if toks.is_empty() || seen.contains(&key) {
                    continue;
                }
                if jlen(&key) - key.matches(' ').count() < 4 {
                    continue;
                }
                seen.insert(key.clone());
                let words = split_ya(toks);
                let content =
                    words.iter().filter(|w| !TITLE_COMMON.contains(strip_al(w)) && !TITLE_COMMON.contains(w.as_str())).cloned().collect();
                phrases.push(Phrase { words, text: key, content });
            }
            Entry { video: i, phrases }
        })
        .collect()
}

/// `(cw.length >= 3 && w.length > cw.length && (w.endsWith(cw) || w.startsWith(cw)))`: «لايكون» = «لا يكون»
pub(crate) fn holds(w: &str, cw: &str) -> bool {
    let lc = jlen(cw);
    lc >= 3 && jlen(w) > lc && (w.ends_with(cw) || w.starts_with(cw))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoOpts {
    /// a video said again within this many ms comes back with repeat: true
    pub dedup_ms: f64,
    /// words of the sentences before kept, for a title said across two
    pub tail_tokens: usize,
}
impl Default for VideoOpts {
    fn default() -> Self {
        VideoOpts { dedup_ms: 5.0 * 60.0 * 1000.0, tail_tokens: 24 }
    }
}

/// Milliseconds since 1970 (the JS `Date.now()`, for a `now` of 0)
pub(crate) fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}
/// JS `now = now || Date.now()`
pub(crate) fn now_or_clock(now: f64) -> f64 {
    if now == 0.0 || now.is_nan() { now_ms() } else { now }
}

pub struct VideoMatcher {
    pub opts: VideoOpts,
    /// videos: [{id, title, playlist}]
    pub videos: Vec<Video>,
    pub entries: Vec<Entry>,
    tail: Vec<String>,
    recent: HashMap<String, f64>,
}

impl VideoMatcher {
    pub fn new(videos: Vec<Video>, opts: Option<VideoOpts>) -> VideoMatcher {
        let entries = build_entries(&videos);
        VideoMatcher { opts: opts.unwrap_or_default(), videos, entries, tail: Vec::new(), recent: HashMap::new() }
    }
    /// Strong phrases match on their own; short or common ones need a cue word just before them.
    /// ("ربنا موجود", "يا رب ارحم" are everyday phrases; "انا عايز اشكرك" is clearly a title)
    pub fn needs_cue<S: AsRef<str>>(p: &[S]) -> bool {
        p.len() <= 2 || p.iter().map(|w| jlen(w.as_ref())).sum::<usize>() < 10
    }
    /// `match(words, from)` (a keyword in Rust): the videos whose titles are said in words, the best first; a title must
    /// end after `from` (the words before were handled earlier).
    pub fn match_words(&self, words: &[String], from: usize) -> Vec<VideoMatch> {
        let mut out: Vec<VideoMatch> = Vec::new();
        let pairs: Vec<String> = (0..words.len()).map(|i| format!("{}{}", words[i], words.get(i + 1).map_or("", String::as_str))).collect();
        for e in &self.entries {
            let mut best: Option<VideoMatch> = None;
            for p in &e.phrases {
                let pw = &p.words;
                let n = pw.len();
                let p01 = if n >= 2 { Some(format!("{}{}", pw[0], pw[1])) } else { None };
                for s in 0..words.len() {
                    let w0 = words[s].as_str();
                    if !(tok_sim(w0, &pw[0]) != 0.0
                        || p01.as_deref().is_some_and(|x| tok_sim(w0, x) != 0.0)
                        || (s + 1 < words.len() && tok_sim(&pairs[s], &pw[0]) != 0.0)
                        || (n >= 4 && tok_sim(w0, &pw[1]) != 0.0))
                    {
                        continue;
                    }
                    let how = herald(words, s);
                    let cued = how.is_some();
                    if !cued && VideoMatcher::needs_cue(pw) {
                        continue;
                    }
                    let (m, used) = align(pw, &words[s..(s + n + 2).min(words.len())]);
                    let win = &words[s..(s + used.max(1)).min(words.len())];
                    if !p.content.is_empty()
                        && !p.content.iter().all(|cw| win.iter().any(|w| tok_sim(w, cw) >= 0.8 || holds(w, cw)))
                    {
                        continue;
                    }
                    // announced titles may be misheard a little; unannounced ones must be said (almost) exactly
                    let nf = n as f64;
                    let need = if n >= 4 { (nf * 0.75).ceil() } else { nf * if cued { 0.75 } else { 0.9 } };
                    if m < need - 1e-9 {
                        continue;
                    }
                    let end = s + used;
                    if end <= from {
                        continue; // already handled earlier
                    }
                    let q = f64::min(1.0, m / nf);
                    let score = q + nf * 0.08 + if cued { 0.1 } else { 0.0 };
                    // "sure" = safe to play by itself: we were invited to sing or hear it, and its title was heard clearly
                    let invited = how == Some("invite") || herald_after(words, end) == Some("invite");
                    if best.as_ref().is_none_or(|b| score > b.score) {
                        best = Some(VideoMatch {
                            video: self.videos[e.video].clone(),
                            score,
                            phrase: p.text.clone(),
                            start: s,
                            end,
                            cued,
                            invited,
                            sure: invited && q >= 0.85,
                            repeat: None,
                        });
                    }
                }
            }
            if let Some(b) = best {
                out.push(b);
            }
        }
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out
    }
    /// Feed finished sentences; returns the videos mentioned. A video already mentioned in the last few minutes comes back
    /// with repeat: true (highlight its card again, don't add or play it again). now: ms (0: the clock's).
    pub fn process(&mut self, text: &str, now: f64) -> Vec<VideoMatch> {
        let now = now_or_clock(now);
        let toks = split_ya(&words_of(text));
        let mut words = std::mem::take(&mut self.tail);
        let from = words.len();
        words.extend(toks);
        let found = self.match_words(&words, from);
        self.tail = words[words.len().saturating_sub(self.opts.tail_tokens)..].to_vec();
        // several videos matched the same words: keep only the best one
        let mut kept: Vec<VideoMatch> = if found.len() > 1 {
            let (top, phrase) = (found[0].score, found[0].phrase.clone());
            found.into_iter().enumerate().filter(|(i, f)| *i == 0 || (f.score >= top - 0.001 && f.phrase != phrase)).map(|(_, f)| f).collect()
        } else {
            found
        };
        for f in kept.iter_mut() {
            let last = self.recent.get(&f.video.id).copied();
            f.repeat = Some(matches!(last, Some(l) if l != 0.0 && now - l < self.opts.dedup_ms));
            self.recent.insert(f.video.id.clone(), now);
        }
        kept
    }
    pub fn reset(&mut self) {
        self.tail.clear();
        self.recent.clear();
    }
    pub fn phrases_for(&self, id: &str) -> Vec<String> {
        self.entries
            .iter()
            .find(|e| self.videos[e.video].id == id)
            .map_or_else(Vec::new, |e| e.phrases.iter().map(|p| p.text.clone()).collect())
    }
}
