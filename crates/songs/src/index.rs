//! SongIndex (engine.js 2263-2425) and nearWord / nearestTitle (2438-2458).
//!
//! The video database: the titles of whole playlists and channels (thousands of hymns, data\songs.json). Too many to
//! listen for all the time, and nothing in it plays by itself. It is asked
//!   - when a hymn is announced or named («نرنم مع بعض ترنيمة …», «الترنيمة اللي بتقول …») and the service's own
//!     playlists do not have it: every song whose title begins with what was said, for a card to pick from;
//!   - when the operator types in the Videos tab's search box.

use crate::quote_words::{quote_eq, soft};
use crate::types::{HymnHit, TitleMatch, Video};
use crate::video::{Entry, build_entries, holds, now_or_clock};
use crate::words::{
    HYMN_SKEL, TITLE_COMMON, WE_OTHER, align, bare, herald, is_after_cue, is_connect, is_hmm, is_hymn_noun, is_misheard_hymn, is_name_like, is_next_one, is_said_to,
    is_we_sing, plain_name, prefix_dist, said_from, split_ya, tok_sim, u16s, un_bfl, words_of,
};
use aca_text::normalize;
use crate::words::{lev1, skel};
use aca_text::util::{jlen, strip_al};
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// A title heard a little differently: each word the same, near (one letter off: «الهايش», «الهايج»; the same sounds:
/// «وصف», «وسط»), or cut short («وص»).
pub(crate) fn near_word(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let (sa, sb) = (soft(a), soft(b));
    if !sa.is_empty() && !sb.is_empty() && quote_eq(&sa, &sb) {
        return 0.9;
    }
    if jlen(a) >= 4 && jlen(b) >= 4 && lev1(a, b) {
        return 0.8;
    }
    let (s, l) = if jlen(&sa) <= jlen(&sb) { (sa, sb) } else { (sb, sa) };
    if jlen(&s) >= 2 && l.starts_with(&s) && jlen(&l) - jlen(&s) <= 2 { 0.6 } else { 0.0 }
}
/// Three words or more, three quarters of it right, and at least a third of its words exactly (four letters or more of
/// them): the score of title t for the words w, or None
fn title_score(w: &[&str], t: &[String]) -> Option<f64> {
    if t.len() < 3 || t.len() > w.len() + 1 {
        return None;
    }
    let (mut sum, mut exact, mut letters) = (0f64, 0usize, 0usize);
    for (i, ti) in t.iter().enumerate() {
        let s = near_word(w.get(i).copied().unwrap_or(""), ti);
        sum += s;
        if s >= 0.9 {
            exact += 1;
            letters += jlen(ti);
        }
    }
    let score = sum / t.len() as f64;
    (score >= 0.75 && exact as f64 >= (t.len() as f64 / 3.0).ceil() && letters >= 4).then_some(score)
}
/// -> (id, score) of the best title, or None
pub(crate) fn nearest_title<S: AsRef<str>>(words: &[S], titles: &[(usize, Vec<String>)]) -> Option<(usize, f64)> {
    let w: Vec<&str> = words.iter().map(AsRef::as_ref).filter(|x| !x.is_empty()).collect();
    let mut best: Option<(usize, f64)> = None;
    for (id, t) in titles {
        if let Some(score) = title_score(&w, t) {
            if best.is_none_or(|b| score > b.1) {
                best = Some((*id, score));
            }
        }
    }
    best
}

/// `limit || d`
fn or(limit: Option<usize>, d: usize) -> usize {
    match limit {
        Some(l) if l > 0 => l,
        _ => d,
    }
}

/// what a word announces (`SongIndex::at_cue`): nothing, or it was answered already
enum AtCue {
    No,
    Used,
    Hymn(HymnHit),
}

pub struct SongIndex {
    /// videos: [{ id, title, source }]
    pub videos: Vec<Video>,
    /// each title's own words, without what many titles share
    pub entries: Vec<Entry>,
    norm: Vec<String>,
    /// the words of each song's own name
    own: Vec<Vec<String>>,
    near_list: OnceLock<Vec<(usize, Vec<String>)>>,
    tail: Vec<String>,
    base: usize,
    done: HashSet<usize>,
    recent: HashMap<String, f64>,
    /// what announces a hymn as the old app had it, for the tests that compare with it: no verb that says its words
    /// (`said_from`), a dozen videos at most
    pub old: bool,
}

impl SongIndex {
    pub fn new(videos: Vec<Video>) -> SongIndex {
        let entries = build_entries(&videos);
        let norm = videos.iter().map(|v| normalize(&v.title)).collect();
        let own = entries
            .iter()
            .map(|e| {
                let mut seen: Vec<String> = Vec::new();
                for p in &e.phrases {
                    for w in &p.words {
                        if !seen.contains(w) {
                            seen.push(w.clone());
                        }
                    }
                }
                seen
            })
            .collect();
        SongIndex {
            videos,
            entries,
            norm,
            own,
            near_list: OnceLock::new(),
            tail: Vec::new(),
            base: 0,
            done: HashSet::new(),
            recent: HashMap::new(),
            old: false,
        }
    }
    pub fn size(&self) -> usize {
        self.videos.len()
    }
    fn video(&self, e: &Entry) -> Video {
        self.videos[e.video].clone()
    }

    /// A hymn asked for by a name heard a little differently, and nothing begins like it: the titles nearest to it
    /// (nearestTitle), best first. -> [{ video, score, said }]
    pub fn near_titles<S: AsRef<str>>(&self, q: &[S], limit: Option<usize>) -> Vec<TitleMatch> {
        let w: Vec<String> = split_ya(q).iter().map(|x| normalize(x)).filter(|x| !x.is_empty()).take(10).collect();
        // (built the first time it is needed)
        let list = self.near_list.get_or_init(|| {
            let mut l = Vec::new();
            for (k, e) in self.entries.iter().enumerate() {
                for p in &e.phrases {
                    let t: Vec<String> = p.words.iter().filter(|x| !x.is_empty()).cloned().collect();
                    if t.len() >= 3 {
                        l.push((k, t));
                    }
                }
            }
            l
        });
        let wr: Vec<&str> = w.iter().map(String::as_str).collect();
        let mut by: IndexMap<usize, f64> = IndexMap::new();
        for (k, t) in list {
            if let Some(score) = title_score(&wr, t) {
                if by.get(k).is_none_or(|&b| score > b) {
                    by.insert(*k, score);
                }
            }
        }
        let mut v: Vec<(usize, f64)> = by.into_iter().collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        let said = w.join(" ");
        v.into_iter()
            .take(or(limit, 8))
            .map(|(k, score)| TitleMatch { video: self.video(&self.entries[k]), score, said: said.clone(), whole: false })
            .collect()
    }

    /// The songs whose title begins with the words q (what was said after the announcement; the first one or two may be
    /// other words). Best first: the same hymn in other keys and versions, and hymns that begin alike, all come.
    /// close: one of the title's first three or more words may have been heard as another word («مستحق كل المادة» for
    /// «مستحق كل المجد»), when the first word is right. Asked for when nothing begins exactly like the words.
    pub fn lookup<S: AsRef<str>>(&self, q: &[S], limit: Option<usize>, close: bool) -> Vec<TitleMatch> {
        let q: Vec<String> = split_ya(q).into_iter().take(10).collect();
        let mut found: IndexMap<String, TitleMatch> = IndexMap::new();
        let mut off = 0;
        while off <= if close { 0 } else { 2 } && off + 2 <= q.len() {
            let w = &q[off..(off + 8).min(q.len())];
            for e in &self.entries {
                let (mut best, mut said, mut whole) = (0f64, String::new(), false);
                for p in &e.phrases {
                    let pw = &p.words;
                    let k = pw.len().min(w.len()).min(6);
                    if k < 2 {
                        continue;
                    }
                    // the title starts where the words start (two words written as one, or one as two, still count)
                    if !(tok_sim(&w[0], &pw[0]) != 0.0
                        || tok_sim(&w[0], &format!("{}{}", pw[0], pw[1])) != 0.0
                        || tok_sim(&format!("{}{}", w[0], w[1]), &pw[0]) != 0.0)
                    {
                        continue;
                    }
                    let (m, used) = align(&pw[..k], &w[..(k + 1).min(w.len())]);
                    let kf = k as f64;
                    let fails =
                        if close { !(k >= 3 && m >= kf - 1.0 - 1e-9 && tok_sim(&w[0], &pw[0]) == 1.0) } else { m < kf * 0.75 - 1e-9 };
                    if fails {
                        continue;
                    }
                    // … and holds a word that is the song's own («يا رب» begins a hundred titles)
                    let win = &w[..used.max(1).min(w.len())];
                    let first_at = |cw: &String| pw.iter().position(|x| x == cw).unwrap_or(usize::MAX);
                    let own = p.content.iter().filter(|cw| first_at(cw) < k);
                    if !own.into_iter().any(|cw| win.iter().any(|x| tok_sim(x, cw) >= 0.8 || holds(x, cw))) {
                        continue;
                    }
                    let plen = pw.len();
                    let score = m + if k == plen { 0.5 } else { 0.0 } + 0.3 * m / kf - 0.02 * (plen - k) as f64 - 0.4 * off as f64;
                    if score > best {
                        best = score;
                        said = win.join(" ");
                        whole = k == plen && m >= kf - 0.25;
                    }
                }
                let id = &self.videos[e.video].id;
                if best != 0.0 && !best.is_nan() && found.get(id).is_none_or(|had| best > had.score) {
                    found.insert(id.clone(), TitleMatch { video: self.video(e), score: best, said, whole });
                }
            }
            off += 1;
        }
        let mut out: Vec<TitleMatch> = found.into_values().collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        let top = out.first().map_or(0.0, |x| x.score);
        // (a shorter title that was said whole is the same hymn under a shorter name: «مالي سواك» beside «مالي سواك يا سيدي»)
        out.into_iter().filter(|x| x.whole || x.score >= f64::max(top - 1.3, top * 0.6)).take(or(limit, 12)).collect()
    }

    /// Titles that sound like the words when the words are run together: a word said once or twice where the title has it
    /// three times, two words heard as one or one as two, the end of a word cut off («قدوس قدوس هات صوت الملائ» and «قدوس،
    /// ها صوت الملائكة» for «قدوس قدوس قدوس هاصوت الملائكة»). The first word must be the title's; then most of the letters,
    /// in order, a word said again and again counted once. Best first.
    pub fn near<S: AsRef<str>>(&self, q: &[S], limit: Option<usize>, min: Option<f64>) -> Vec<TitleMatch> {
        let once = |ws: &[&str]| -> String {
            let mut s = String::new();
            for (i, w) in ws.iter().enumerate() {
                if i == 0 || *w != ws[i - 1] {
                    s.push_str(w);
                }
            }
            s
        };
        let qs: Vec<&str> = q.iter().map(AsRef::as_ref).collect();
        let said = u16s(&once(&qs[..qs.len().min(8)]));
        if said.len() < 10 {
            return Vec::new();
        }
        let min = match min {
            Some(m) if m != 0.0 && !m.is_nan() => m,
            _ => 0.7,
        };
        let said5 = qs[..qs.len().min(5)].join(" ");
        let mut out = Vec::new();
        for e in &self.entries {
            let mut best = 0f64;
            for p in &e.phrases {
                if p.words.is_empty() || tok_sim(qs[0], &p.words[0]) != 1.0 {
                    continue;
                }
                let pj = u16s(&once(&p.words.iter().map(String::as_str).collect::<Vec<&str>>()));
                let sim = 1.0 - prefix_dist(&said, &pj[..pj.len().min(said.len() + 8)]) as f64 / said.len() as f64;
                if sim > best {
                    best = sim;
                }
            }
            if best >= min {
                out.push(TitleMatch { video: self.video(e), score: 5.0 * best, said: said5.clone(), whole: false });
            }
        }
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out.truncate(or(limit, 6));
        out
    }

    /// The words typed in the search box: every one of them must be in the title, as typed, or as a word of the song's
    /// own name that sounds the same («الفخار» / «الفخاري», «اتكالي» / «إتكالى»). Titles that begin with them first.
    pub fn search(&self, text: &str, limit: Option<usize>) -> Vec<&Video> {
        let q = words_of(text);
        if q.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<(usize, f64)> = Vec::new();
        for i in 0..self.videos.len() {
            let t = &self.norm[i];
            let mut score = 0f64;
            for w in &q {
                if let Some(b) = t.find(w.as_str()) {
                    score += 2.0 - f64::min(1.0, jlen(&t[..b]) as f64 / 80.0);
                    continue;
                }
                if jlen(w) >= 3 && self.own[i].iter().any(|x| tok_sim(x, w) >= 0.8) {
                    score += 1.0;
                    continue;
                }
                score = 0.0;
                break;
            }
            if score > 0.0 {
                out.push((i, score));
            }
        }
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out.into_iter().take(or(limit, 60)).map(|(i, _)| &self.videos[i]).collect()
    }

    /// What the word at `cu`, if it is a word for a hymn, announces in the words after it (`from`: where this sentence begins)
    fn at_cue(&self, words: &[String], from: usize, cu: usize) -> AtCue {
        let (old, most) = (self.old, if self.old { 12 } else { 40 });
        // (a cue further back than the end of the sentence before, only when all of the rest brings its name in)
        let brings = |c: usize| said_from(words, c + 1).is_some_and(|s| s >= from) && (c + 1..from).all(|i| is_after_cue(&words[i]) || is_next_one(words, i) || is_said_to(&words[i]));
        if cu + 4 < from && (old || !brings(cu)) {
            return AtCue::No;
        }
        let wc = words[cu].as_str();
        let weak = !(is_we_sing(wc) || is_hymn_noun(wc)); // («ترنيمة» misheard, perhaps)
        if weak && !is_misheard_hymn(wc) {
            return AtCue::No;
        }
        if self.done.contains(&(self.base + cu)) {
            return AtCue::Used;
        }
        let mut q0 = cu + 1;
        let mut next_one = false;
        while q0 < words.len() && {
            let x = words[q0].as_str();
            let coming = !old && is_next_one(words, q0);
            next_one |= coming;
            coming || is_after_cue(x) || is_we_sing(x) || is_hymn_noun(x) || is_misheard_hymn(x) || WE_OTHER.contains(bare(x)) || is_hmm(x)
        } {
            // («ترنيمة آآ تكفيني نعمتك»: the «آآ» said while thinking)
            // «مع» before anything but «بعض» / «كل»: who leads it, not what it is (28 Nov: «وهنرنم ترنيمة مع حبيبي أسامة»
            // was looked for as a hymn called «حبيبي أسامة»)
            let x = words[q0].as_str();
            let next = words.get(q0 + 1).map_or("", String::as_str);
            if (x == "مع" || x == "ومع") && !matches!(next, "بعض" | "بعضنا" | "بعضينا" | "كل" | "كلنا" | "الكل") {
                return AtCue::No;
            }
            q0 += 1;
        }
        let after = |q0: usize| words[q0.min(words.len())..(q0 + 10).min(words.len())].to_vec();
        let mut q: Vec<String> = after(q0);
        if q.len() < 2 || q0 + 2 <= from {
            return AtCue::No; // its title is not here yet, or it was all in the sentence before
        }
        // «طبقة …» is the key a hymn is played in, not its name (29 Nov: «ترنيمة.» then «طبقة واحدة، طبقة اتنين ولا إيه دي؟»
        // brought up «إسألوني عن يسوع l طبقة 1»). The videos in every key stay in the lists, with their whole titles.
        if q[0].starts_with("طبقه") {
            return AtCue::No;
        }
        if q.iter().take(3).any(|x| is_hymn_noun(x) || is_we_sing(x)) {
            return AtCue::No; // («نسبح مع بعض في الترنيمة دي»: no title there)
        }
        let mut matches = self.lookup(&q, Some(most), false);
        // (nothing begins like that: its name may come after a verb that says it)
        if let Some(s) = said_from(words, q0).filter(|&s| !old && matches.is_empty() && s + 2 <= words.len() && s + 2 > from) {
            q0 = s;
            q = after(q0);
            matches = self.lookup(&q, Some(most), false);
        }
        let mut close = false;
        if weak && matches.is_empty() {
            return AtCue::No;
        }
        // «ترنيمة» right before the words: they are a hymn's name, so a title they come near is worth showing (not after
        // «فيه ترنيمة بتقول …», where a hymn's line may be quoted)
        let mut titled = !weak && is_hymn_noun(&words[q0 - 1]);
        // (the titles that sound like the words run together: always offered)
        let near = if weak { Vec::new() } else { self.near(&q, Some(6), Some(if titled { 0.62 } else { 0.7 })) };
        if matches.is_empty() {
            matches = self.lookup(&q, Some(6), true);
            close = matches.len() + near.len() > 0;
        }
        let mut ids: HashSet<String> = HashSet::new();
        let mut all: Vec<TitleMatch> = matches.into_iter().chain(near).filter(|m| ids.insert(m.video.id.clone())).collect();
        all.sort_by(|a, b| b.score.total_cmp(&a.score));
        all.truncate(most);
        let kind = if next_one || herald(words, q0) == Some("invite") { "invite" } else { "cue" };
        let heard = if !all.is_empty() && !close { all[0].said.clone() } else { q[..q.len().min(5)].join(" ") };
        let k = un_bfl(strip_al(wc));
        let own = q
            .iter()
            .take(5)
            .filter(|x| {
                jlen(x) >= 3
                    && !TITLE_COMMON.contains(x.as_str())
                    && !TITLE_COMMON.contains(strip_al(x))
                    && !is_connect(x)
                    && !WE_OTHER.contains(bare(x))
            })
            .count();
        let hymn = skel(k) == *HYMN_SKEL;
        let mut named = kind == "invite" && own >= 2 && (hymn || matches!(k, "ترنيمه" | "ترنيمتنا" | "اغنيه" | "فيديو" | "song" | "hymn" | "video"));
        // strong: announced, or called «ترنيمة» right before its name (not «تسبيح», which is also Tasbe7na, said by name)
        let mut strong = kind == "invite" || (titled && (hymn || matches!(k, "ترنيمه" | "ترنيمتنا" | "اغنيه" | "song" | "hymn")));
        // (nothing by that name, and what follows is talk, not a name: no card)
        if !old && all.is_empty() && !is_name_like(words, from, cu, q0) {
            (named, titled, strong) = (false, false, false);
        }
        AtCue::Hymn(HymnHit { kind, heard, matches: all, close, named, titled, strong, repeat: false, words: q }) // (words: all that followed)
    }

    /// Feed finished sentences. When a hymn is announced or named in this one, gives
    ///   { kind: 'invite' | 'cue', heard: the words after the announcement, matches: [{ video, score, said }], repeat,
    ///     close: nothing begins exactly like that, these are the nearest (a word of the title was heard differently),
    ///     named: it was called a hymn («ترنيمة …») and we were invited to sing it, and words of its own followed,
    ///     titled: the word for a hymn came right before them («ترنيمة باركي يا نفسي الرب»): they are its name }
    /// (matches may be empty: nothing in the database begins like that; when it was "named", a search elsewhere is
    ///  worth offering). Otherwise None. now: ms (0: the clock's).
    pub fn process(&mut self, text: &str, now: f64) -> Option<HymnHit> {
        let now = now_or_clock(now);
        let (words, from) = self.with_tail(text);
        // the last word that announces a hymn: in this sentence, or at the very end of the one before («… ونرنم الترنيمة دي»),
        // or further back in it when all of the rest brings its name in («الترنيمة اللي جاية بتقول له.» «تمر السنين …»)
        let mut res: Option<HymnHit> = None;
        for cu in (from.saturating_sub(8)..words.len()).rev() {
            match self.at_cue(&words, from, cu) {
                AtCue::No => {}
                AtCue::Used => break,
                AtCue::Hymn(mut h) => {
                    self.done.insert(self.base + cu);
                    let key = if h.matches.is_empty() { h.heard.clone() } else { h.matches[0].video.id.clone() };
                    let last = self.recent.get(&key).copied();
                    self.recent.insert(key, now);
                    h.repeat = matches!(last, Some(l) if l != 0.0 && now - l < 5.0 * 60.0 * 1000.0);
                    res = Some(h);
                    break;
                }
            }
        }
        self.keep_tail(words);
        res
    }
    /// Every hymn these words announce or name, the last word for one first. (24 Dec 2026 at church: «نفتكر ميلاد يسوع في
    /// الترنيمة بتقول في الليل الساكت والضلمة كان هو النور، مش دي، دي مش في الترنيمة، بس هو كان النور»: only the words after the
    /// last «الترنيمة» were looked at, and the hymn she wanted had no card.) Nothing is changed: `said` takes a finished
    /// sentence in.
    pub fn asked(&self, text: &str) -> Vec<HymnHit> {
        let (words, from) = self.with_tail(text);
        let mut out = Vec::new();
        for cu in (from.saturating_sub(8)..words.len()).rev() {
            match self.at_cue(&words, from, cu) {
                AtCue::No => {}
                AtCue::Used => break,
                AtCue::Hymn(h) => out.push(h),
            }
        }
        out
    }
    /// … a finished sentence that was looked at with `asked`: its words may bring in what the next one says, and the words
    /// for a hymn that had their answer in it are used up
    pub fn said(&mut self, text: &str) {
        let (words, from) = self.with_tail(text);
        let used: Vec<usize> = (from.saturating_sub(8)..words.len()).filter(|&cu| matches!(self.at_cue(&words, from, cu), AtCue::Hymn(_))).collect();
        self.done.extend(used.into_iter().map(|cu| self.base + cu));
        self.keep_tail(words);
    }
    /// the words kept of the sentences before, and these; where these begin
    fn with_tail(&self, text: &str) -> (Vec<String>, usize) {
        let mut words = self.tail.clone();
        let from = words.len();
        words.extend(split_ya(&words_of(text)));
        (words, from)
    }
    fn keep_tail(&mut self, words: Vec<String>) {
        let keep = 24;
        let drop = words.len().saturating_sub(keep);
        self.tail = words[drop..].to_vec();
        self.base += drop;
        if self.done.len() > 200 {
            let base = self.base;
            self.done.retain(|&x| x >= base);
        }
    }
    /// The songs these words name with nothing to announce them, so only plainly: three words or more from the start of
    /// the title as they are in it, or a title of two that is all that was said, two of them the song's own («يا رب» begins a
    /// hundred). Best first; score: how many words. (In 1,800 hours of sermons and talk «نقول» was said in 4,994 sentences: 155
    /// had a title after it, half of them two words of talk, «نقول حاجات كتير», «يمكن يكون», when two were enough anywhere.)
    pub fn begins<S: AsRef<str>>(&self, words: &[S]) -> Vec<TitleMatch> {
        let q = split_ya(words);
        let mut found: IndexMap<String, TitleMatch> = IndexMap::new();
        for e in &self.entries {
            let best = e.phrases.iter().filter_map(|p| {
                let n = p.words.iter().zip(&q).take_while(|(a, b)| tok_sim(a, b) >= 0.8).count();
                plain_name(&q[..n], n == q.len() && n == p.words.len()).then_some((n, n == p.words.len()))
            });
            if let Some((n, whole)) = best.max() {
                let m = TitleMatch { video: self.video(e), score: n as f64, said: q[..n].join(" "), whole };
                found.entry(m.video.id.clone()).or_insert(m);
            }
        }
        let mut out: Vec<TitleMatch> = found.into_values().collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        let top = out.first().map_or(0.0, |x| x.score);
        out.retain(|x| x.score >= top || x.whole);
        out
    }
    pub fn reset(&mut self) {
        self.tail.clear();
        self.base = 0;
        self.done.clear();
        self.recent.clear();
    }
}
