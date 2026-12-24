//! Phrase boosting: a short list of phrases likely to be said now (a song's lines, the verses being read, names)
//! gives the decoder's candidates that spell one of them a small bonus, so unclear sound resolves to the known words.
//! Used with beam search (beam.rs keeps the candidates); a list is optional and can change while a session runs.
//!
//! Matching is on characters, not on a model's word pieces: any pieces that spell a phrase match it, for every model,
//! and spellings written either way are made one (أ إ آ ٱ as ا, ة as ه, ى as ي, ؤ as و, ئ as ي, no short vowels or
//! punctuation, Latin in lower case), the same folding the word-error scoring uses. Phrases match on whole words.
//!
//! The bonus is `bonus` per matched character. Once a match spans `min_words` whole words, the words matched so far keep
//! their bonus as each word ends; the part after the last kept word is taken back if the speaker goes another way
//! (so a near miss earns nothing, and a line sung differently near its end is not forced to the written one). With
//! `suffixes`, a match may start at any word of a phrase (a turn that begins in the middle of a song's line).
//!
//! Only pieces the model itself finds likely get the bonus: a piece whose log-probability is more than `floor` below
//! the best of its step follows the phrase without a bonus (so a list can choose between what the sound allows, and
//! cannot make the model write words that were not said, as after a sentence's sound has ended).

use std::collections::HashMap;

/// A character as phrases and pieces are compared; None for what is left out (short vowels, tatweel, punctuation).
pub fn fold(c: char) -> Option<char> {
    match c {
        '\u{2581}' | ' ' | '\t' | '\n' | '\r' | '\u{a0}' => Some(' '),
        'أ' | 'إ' | 'آ' | 'ٱ' => Some('ا'),
        'ة' => Some('ه'),
        'ى' => Some('ي'),
        'ؤ' => Some('و'),
        'ئ' => Some('ي'),
        '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' | '\u{06D6}'..='\u{06ED}' => None,
        '٠'..='٩' => char::from_digit(c as u32 - 0x0660, 10),
        '۰'..='۹' => char::from_digit(c as u32 - 0x06F0, 10),
        c if c.is_alphanumeric() => c.to_lowercase().next(),
        '\'' => Some('\''),
        _ => None,
    }
}

/// Folded text: one space between words, none at the ends.
pub fn fold_text(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if let Some(f) = fold(c) {
            if f == ' ' {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            } else {
                out.push(f);
            }
        }
    }
    out.trim_end().to_string()
}

struct Node {
    kids: Vec<(char, u32)>,
    fail: u32,
    /// characters from the root, the leading space included
    depth: u16,
    /// the words a match has completed here (reached by a space after at least one letter)
    words: u16,
    space: bool,
    end: bool,
    /// characters to the nearest end of a phrase from here
    to_end: u16,
}

/// The phrases as an automaton (Aho-Corasick over folded characters), with how the bonus is given.
pub struct Phrases {
    nodes: Vec<Node>,
    /// bonus per matched character (log-probability units)
    pub bonus: f32,
    /// pieces more than this below their step's best (log-probability) get no bonus
    pub floor: f32,
    pub min_words: u16,
    /// phrases given (before suffixes were added)
    pub count: usize,
    /// a fingerprint of the list and settings (to tell when a list really changed)
    pub key: u64,
}

/// Where a hypothesis stands in the phrases: the automaton node, the characters matched since the last kept word and
/// the bonus given for them (taken back if the match goes another way), and whether the last character was a space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub node: u32,
    pub since: u16,
    pub space: bool,
    pub pending: f32,
    /// with `once`: the phrases (their end nodes) that have earned their bonus in this sentence, newest last
    used: [u32; 8],
    nused: u8,
    once: bool,
}

impl State {
    fn used(&self, n: u32) -> bool {
        self.used[..self.nused as usize].contains(&n)
    }
    fn mark(&mut self, n: u32) {
        if (self.nused as usize) < self.used.len() {
            self.used[self.nused as usize] = n;
            self.nused += 1;
        } else {
            self.used.rotate_left(1);
            self.used[self.used.len() - 1] = n;
        }
    }
}

const ROOT: u32 = 0;
const SPACE: u32 = 1;

impl Phrases {
    /// None when the list has no words. `bonus` per character; `min_words`: words a match spans before its words keep
    /// their bonus (0: only a whole phrase keeps it); `suffixes`: matches may start at any word of a phrase.
    pub fn new<S: AsRef<str>>(list: &[S], bonus: f32, floor: f32, min_words: usize, suffixes: bool) -> Option<Phrases> {
        let mut pats: Vec<String> = vec![];
        let mut count = 0;
        for p in list {
            let f = fold_text(p.as_ref());
            if f.is_empty() {
                continue;
            }
            count += 1;
            let words: Vec<&str> = f.split(' ').collect();
            let starts = if suffixes { words.len() } else { 1 };
            for i in 0..starts {
                pats.push(format!(" {} ", words[i..].join(" ")));
            }
        }
        if pats.is_empty() || bonus <= 0.0 {
            return None;
        }
        pats.sort();
        pats.dedup();
        let mut nodes = vec![
            Node { kids: vec![(' ', SPACE)], fail: ROOT, depth: 0, words: 0, space: false, end: false, to_end: u16::MAX },
            Node { kids: vec![], fail: ROOT, depth: 1, words: 0, space: true, end: false, to_end: u16::MAX },
        ];
        for p in &pats {
            let mut n = SPACE;
            for c in p.chars().skip(1) {
                let next = nodes[n as usize].kids.iter().find(|k| k.0 == c).map(|k| k.1);
                n = match next {
                    Some(x) => x,
                    None => {
                        let parent = &nodes[n as usize];
                        let words = parent.words + (c == ' ' && !parent.space) as u16;
                        let id = nodes.len() as u32;
                        let depth = parent.depth.saturating_add(1);
                        nodes.push(Node { kids: vec![], fail: ROOT, depth, words, space: c == ' ', end: false, to_end: u16::MAX });
                        nodes[n as usize].kids.push((c, id));
                        id
                    }
                };
            }
            nodes[n as usize].end = true;
        }
        for n in nodes.iter_mut() {
            n.kids.sort_by_key(|k| k.0);
        }
        // (children come after their parents: one pass from the back gives every node its distance to an end)
        for i in (0..nodes.len()).rev() {
            let mut d = if nodes[i].end { 0 } else { u16::MAX };
            for &(_, k) in &nodes[i].kids {
                d = d.min(nodes[k as usize].to_end.saturating_add(1));
            }
            nodes[i].to_end = d;
        }
        // failure links, breadth first: the longest proper suffix of a node's text that starts a phrase
        let mut queue = std::collections::VecDeque::new();
        for &(_, k) in &nodes[ROOT as usize].kids.clone() {
            nodes[k as usize].fail = ROOT;
            queue.push_back(k);
        }
        while let Some(n) = queue.pop_front() {
            let kids = nodes[n as usize].kids.clone();
            for (c, k) in kids {
                let mut f = nodes[n as usize].fail;
                let target = loop {
                    if let Some(t) = goto(&nodes, f, c) {
                        if t != k {
                            break t;
                        }
                    }
                    if f == ROOT {
                        break ROOT;
                    }
                    f = nodes[f as usize].fail;
                };
                nodes[k as usize].fail = target;
                queue.push_back(k);
            }
        }
        let mut h: u64 = 0xcbf29ce484222325;
        for p in &pats {
            for b in p.bytes() {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
            h = (h ^ 0xff).wrapping_mul(0x100000001b3);
        }
        h ^= (bonus.to_bits() as u64) << 20 ^ (floor.to_bits() as u64) << 3 ^ (min_words as u64) << 8 ^ suffixes as u64;
        Some(Phrases { nodes, bonus, floor, min_words: min_words as u16, count, key: h })
    }

    /// The state at the start of a turn (as if after a space).
    pub fn start(&self) -> State {
        State { node: SPACE, since: 0, space: true, pending: 0.0, used: [0; 8], nused: 0, once: false }
    }

    /// The same, but each phrase earns its bonus once in the sentence (a sentence model, which writes until it
    /// decides to stop: otherwise repeating a boosted line over and over keeps earning, and it loops).
    pub fn start_once(&self) -> State {
        State { once: true, ..self.start() }
    }

    /// A phrase ended at node k: kept (and marked), or, said again in a sentence that earns each phrase once, taken
    /// back. Returns the change in bonus beyond what was already given.
    fn complete(&self, st: &mut State, k: u32) -> f32 {
        let nd = &self.nodes[k as usize];
        let back = if st.once && nd.end {
            if st.used(k) {
                st.pending
            } else {
                st.mark(k);
                0.0
            }
        } else {
            0.0
        };
        st.since = 0;
        st.pending = 0.0;
        -back
    }

    /// The bonus a piece earns as a share of the full one: 1 when its log-probability `lp` is within `floor` of its
    /// step's best `best`, else 0.
    pub fn gain(&self, lp: f32, best: f32) -> f32 {
        if lp >= best - self.floor { 1.0 } else { 0.0 }
    }

    fn keeps(&self, n: u32) -> bool {
        let nd = &self.nodes[n as usize];
        nd.end || (self.min_words > 0 && nd.space && nd.words >= self.min_words)
    }

    /// One character, earning `gain` of the bonus; returns the change in bonus.
    pub fn step_char(&self, st: &mut State, c: char, gain: f32) -> f32 {
        if c == ' ' && st.space {
            return 0.0;
        }
        st.space = c == ' ';
        if let Some(k) = goto(&self.nodes, st.node, c) {
            st.node = k;
            if k == SPACE {
                // (a match may start after this space: the space itself earns nothing)
                st.since = 0;
                st.pending = 0.0;
                return 0.0;
            }
            st.since += 1;
            let d = self.bonus * gain;
            st.pending += d;
            if self.keeps(k) {
                return d + self.complete(st, k);
            }
            return d;
        }
        // the match goes another way: the bonus since the last kept word is taken back, and the longest end of what
        // was said that starts a phrase is followed instead
        let before = st.pending;
        let mut f = self.nodes[st.node as usize].fail;
        let n2 = loop {
            if let Some(k) = goto(&self.nodes, f, c) {
                break Some(k);
            }
            if f == ROOT {
                break None;
            }
            f = self.nodes[f as usize].fail;
        };
        match n2 {
            Some(k) => {
                // the characters of the new match after the last kept word (kept ones are not given twice)
                let d2 = self.nodes[k as usize].depth;
                let since = if d2 <= st.since + 1 { d2 - 1 } else { st.since + 1 };
                let d = since as f32 * self.bonus * gain;
                st.node = k;
                st.since = since;
                st.pending = d;
                let c = if self.keeps(k) { self.complete(st, k) } else { 0.0 };
                d - before + c
            }
            None => {
                st.node = ROOT;
                st.since = 0;
                st.pending = 0.0;
                -before
            }
        }
    }

    /// The change in bonus for a piece's folded characters (the full bonus).
    pub fn step(&self, st: &mut State, chars: &[char]) -> f32 {
        self.step_gain(st, chars, 1.0)
    }

    /// The same, earning `gain` of the bonus.
    pub fn step_gain(&self, st: &mut State, chars: &[char], gain: f32) -> f32 {
        let mut d = 0.0;
        for &c in chars {
            d += self.step_char(st, c, gain);
        }
        d
    }

    /// What a hypothesis that ends here loses: the bonus of a match not ended (a phrase ended by the end of the turn
    /// keeps it).
    pub fn finish(&self, st: &State) -> f32 {
        let mut s = *st;
        let d = self.step_char(&mut s, ' ', 1.0);
        d - s.pending
    }

    /// At the end of a sentence: the bonus of a match not ended is taken back only when its phrase is at most `left`
    /// characters from its end (a line nearly sung is finished rather than left short); a match further from its end
    /// keeps its bonus (the sound ended in the middle of the line: nothing pushes the model to write the rest).
    pub fn finish_near(&self, st: &State, left: u16) -> f32 {
        if self.nodes[st.node as usize].to_end <= left { self.finish(st) } else { 0.0 }
    }

    /// Does the whole piece follow the phrases from this state (no break)? The pieces that do are the ones worth
    /// adding as candidates even when the model ranks them low.
    pub fn follows(&self, st: &State, chars: &[char]) -> bool {
        let mut s = *st;
        let mut any = false;
        for &c in chars {
            if c == ' ' && s.space {
                continue;
            }
            match goto(&self.nodes, s.node, c) {
                Some(k) => {
                    s.node = k;
                    s.space = c == ' ';
                    any = true;
                }
                None => return false,
            }
        }
        any
    }

    /// The characters that continue from a state (to find pieces worth trying).
    pub fn next_chars(&self, st: &State) -> Vec<char> {
        let mut v: Vec<char> = self.nodes[st.node as usize].kids.iter().map(|k| k.0).collect();
        if st.space {
            v.push(' ');
        }
        v
    }

    pub fn nodes(&self) -> usize {
        self.nodes.len()
    }
}

fn goto(nodes: &[Node], n: u32, c: char) -> Option<u32> {
    let kids = &nodes[n as usize].kids;
    if kids.len() <= 8 {
        kids.iter().find(|k| k.0 == c).map(|k| k.1)
    } else {
        kids.binary_search_by_key(&c, |k| k.0).ok().map(|i| kids[i].1)
    }
}

/// A model's pieces as folded characters, and the pieces by their first character.
pub struct Vocab {
    chars: Vec<Box<[char]>>,
    by_first: HashMap<char, Vec<u32>>,
}

impl Vocab {
    /// `text(i)`: the piece's text with "▁" for a space, or None for a piece that is not text (it then counts as a
    /// space: a language tag or <unk>), or Some("") for one that adds nothing (a byte piece).
    pub fn new(n: usize, text: impl Fn(usize) -> Option<String>) -> Vocab {
        let mut chars = Vec::with_capacity(n);
        let mut by_first: HashMap<char, Vec<u32>> = HashMap::new();
        for i in 0..n {
            let cs: Vec<char> = match text(i) {
                None => vec![' '],
                Some(t) => {
                    let mut v: Vec<char> = vec![];
                    for c in t.chars() {
                        if let Some(f) = fold(c) {
                            if !(f == ' ' && v.last() == Some(&' ')) {
                                v.push(f);
                            }
                        }
                    }
                    v
                }
            };
            if let Some(&f) = cs.first() {
                by_first.entry(f).or_default().push(i as u32);
                // (a piece that starts with a space is also tried after a space, where its space is passed over)
                if f == ' ' && cs.len() > 1 {
                    by_first.entry('\u{0}').or_default().push(i as u32);
                }
            }
            chars.push(cs.into_boxed_slice());
        }
        Vocab { chars, by_first }
    }

    pub fn chars(&self, t: u32) -> &[char] {
        self.chars.get(t as usize).map(|c| &c[..]).unwrap_or(&[])
    }

    /// Pieces that continue a match from this state.
    pub fn following(&self, ph: &Phrases, st: &State) -> Vec<u32> {
        let mut out = vec![];
        let mut seen = std::collections::HashSet::new();
        for c in ph.next_chars(st) {
            // after a space, the pieces that begin with one pass it over: those are listed under '\0'
            let key = if c == ' ' && st.space { '\u{0}' } else { c };
            if let Some(list) = self.by_first.get(&key) {
                for &t in list {
                    if ph.follows(st, self.chars(t)) && seen.insert(t) {
                        out.push(t);
                    }
                }
            }
        }
        out
    }
}

/// The pieces worth adding as candidates from a state, kept per state while a list is in use.
#[derive(Default)]
pub struct FollowCache {
    key: u64,
    map: HashMap<(u32, bool), std::sync::Arc<Vec<u32>>>,
}

impl FollowCache {
    pub fn get(&mut self, voc: &Vocab, ph: &Phrases, st: &State) -> std::sync::Arc<Vec<u32>> {
        if self.key != ph.key {
            self.map.clear();
            self.key = ph.key;
        }
        if self.map.len() > 4096 {
            self.map.clear();
        }
        self.map.entry((st.node, st.space)).or_insert_with(|| std::sync::Arc::new(voc.following(ph, st))).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(ph: &Phrases, st: &mut State, text: &str) -> f32 {
        let cs: Vec<char> = text.chars().filter_map(fold).collect();
        ph.step(st, &cs)
    }

    #[test]
    fn folding() {
        assert_eq!(fold_text("  أَنا  في الكنيسةِ، يا ربّ! "), "انا في الكنيسه يا رب");
        assert_eq!(fold_text("Hello, World"), "hello world");
    }

    #[test]
    fn whole_phrase_keeps_its_bonus() {
        let ph = Phrases::new(&["abc def"], 1.0, 10.0, 0, false).unwrap();
        let mut st = ph.start();
        let d = feed(&ph, &mut st, " abc def");
        assert_eq!(d, 7.0); // a b c ' ' d e f
        assert_eq!(st.since, 7);
        // the end of the turn completes it: kept
        assert_eq!(ph.finish(&st), 1.0);
        // a break before the end takes all of it back
        let mut st2 = ph.start();
        let d1 = feed(&ph, &mut st2, " abc de");
        let d2 = feed(&ph, &mut st2, "x");
        assert_eq!(d1 + d2, 0.0);
    }

    #[test]
    fn words_keep_their_bonus() {
        let ph = Phrases::new(&["aa bb cc dd"], 1.0, 10.0, 2, false).unwrap();
        let mut st = ph.start();
        let d = feed(&ph, &mut st, " aa bb cc zz");
        // "aa bb " kept at the second word's end (6), "cc " kept (3), then z breaks with nothing pending
        assert_eq!(d, 9.0);
        // one word alone is taken back
        let mut st = ph.start();
        let d = feed(&ph, &mut st, " aa zz");
        assert_eq!(d, 0.0);
    }

    #[test]
    fn suffixes_start_anywhere() {
        let ph = Phrases::new(&["aa bb cc dd"], 1.0, 10.0, 2, true).unwrap();
        let mut st = ph.start();
        let d = feed(&ph, &mut st, " xx cc dd yy");
        assert_eq!(d, 5.0 + 1.0); // "cc dd" then the space before yy completes the phrase
        let mut st = ph.start();
        assert_eq!(feed(&ph, &mut st, " bb cc"), 5.0);
    }

    #[test]
    fn whole_words_only() {
        let ph = Phrases::new(&["رب"], 1.0, 10.0, 0, false).unwrap();
        let mut st = ph.start();
        // inside another word: no match ("حرب")
        assert_eq!(feed(&ph, &mut st, " حرب "), 0.0);
        let mut st = ph.start();
        assert_eq!(feed(&ph, &mut st, " ربّ "), 3.0);
    }

    #[test]
    fn spellings_fold() {
        let ph = Phrases::new(&["أنت القدوس"], 1.0, 10.0, 0, false).unwrap();
        let mut st = ph.start();
        let d = feed(&ph, &mut st, " انت القدّوس.");
        assert_eq!(d + ph.finish(&st), 11.0);
    }

    #[test]
    fn repeated_start() {
        // "aa aa bb": the second "aa" restarts the match without losing it
        let ph = Phrases::new(&["aa bb"], 1.0, 10.0, 0, false).unwrap();
        let mut st = ph.start();
        let d = feed(&ph, &mut st, " aa aa bb");
        assert_eq!(d + ph.finish(&st), 6.0);
    }

    #[test]
    fn end_near_a_phrase_end() {
        let ph = Phrases::new(&["abc defgh"], 1.0, 100.0, 0, false).unwrap();
        let mut st = ph.start();
        ph.step(&mut st, &" abc defg".chars().collect::<Vec<_>>());
        // two characters from the end (h and the space): taken back with 2 or more allowed
        assert_eq!(ph.finish_near(&st, 2), -8.0);
        let mut st = ph.start();
        ph.step(&mut st, &" abc".chars().collect::<Vec<_>>());
        // far from the end: kept
        assert_eq!(ph.finish_near(&st, 2), 0.0);
    }

    #[test]
    fn once_a_sentence() {
        let ph = Phrases::new(&["aa bb"], 1.0, 100.0, 0, false).unwrap();
        // without: every time
        let mut st = ph.start();
        assert_eq!(feed(&ph, &mut st, " aa bb aa bb "), 12.0);
        // with: the second time earns nothing
        let mut st = ph.start_once();
        assert_eq!(feed(&ph, &mut st, " aa bb aa bb "), 6.0);
    }

    #[test]
    fn unlikely_pieces_earn_nothing() {
        let ph = Phrases::new(&["abc def"], 1.0, 5.0, 0, false).unwrap();
        assert_eq!(ph.gain(-3.0, -0.5), 1.0);
        assert_eq!(ph.gain(-9.0, -0.5), 0.0);
        let mut st = ph.start();
        let cs: Vec<char> = " abc".chars().collect();
        assert_eq!(ph.step_gain(&mut st, &cs, 0.0), 0.0);
        let cs: Vec<char> = " de".chars().collect();
        assert_eq!(ph.step_gain(&mut st, &cs, 1.0), 3.0);
        // a break takes back only what was given
        assert_eq!(ph.step_gain(&mut st, &['x'], 1.0), -3.0);
    }

    #[test]
    fn following_pieces() {
        let ph = Phrases::new(&["abc"], 1.0, 10.0, 0, false).unwrap();
        let pieces = ["\u{2581}ab", "c", "\u{2581}x", "ab", "\u{2581}abc", "\u{2581}"];
        let v = Vocab::new(pieces.len(), |i| Some(pieces[i].to_string()));
        let st = ph.start();
        let f = v.following(&ph, &st);
        assert!(f.contains(&0) && f.contains(&4) && f.contains(&3) && !f.contains(&2), "{f:?}");
    }
}
