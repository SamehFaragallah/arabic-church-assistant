//! Reference parsing: book + chapter + verse patterns in both orders, misheard book names, and references with
//! no book named ("العدد ٢٨"). `find_refs` is the entry point.

use crate::books::*;
use crate::normalize::normalize;
use crate::numbers::{NumParse, lex, parse_number};
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RefKind {
    Reference,
    Context,
}

/// A reference found in a token list (`findRefs`): `{book|null, chapter|null, verse|null, verseEnd|null, start, end,
/// kind}` and the flags the JS sets only when they apply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ref {
    pub book: Option<u8>,
    pub chapter: Option<i64>,
    pub verse: Option<i64>,
    /// -1: to the end of the chapter
    pub verse_end: Option<i64>,
    pub start: usize,
    pub end: usize,
    pub kind: RefKind,
    /// a reading that starts at this verse
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<bool>,
    /// the verse must exist
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strict: Option<bool>,
    /// a guess: a card to check
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probable: Option<bool>,
    /// the book named for reading a few words before
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<bool>,
    /// where the reading on the screen ends
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_to: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub psalm_guess: Option<bool>,
    /// «لوقا 2 و10»: chapter and verse with «و» between them (two chapters, perhaps)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anded: Option<bool>,
}
impl Ref {
    fn new(book: Option<u8>, chapter: Option<i64>, verse: Option<i64>, verse_end: Option<i64>, start: usize, end: usize, kind: RefKind) -> Ref {
        Ref { book, chapter, verse, verse_end, start, end, kind, from: None, strict: None, probable: None, named: None, up_to: None, psalm_guess: None, anded: None }
    }
}

/// A book name found at a place in the tokens (matchBookAt / fuzzyBookAt / nearBookAt).
#[derive(Debug, Clone, Copy, Default)]
pub struct BookMatch {
    pub book: u8,
    pub start: usize,
    pub end: usize,
    pub fuzzy: bool,
    pub cued: bool,
    pub sure: bool,
    pub heard: bool,
    pub plain: bool,
    pub probable: bool,
}

/// What parseAfter / parseBefore / parseContextAt read.
#[derive(Debug, Clone, Default)]
struct Raw {
    chapter: Option<i64>,
    verse: Option<i64>,
    verse_end: Option<i64>,
    start: usize,
    end: usize,
    from: bool,
    strict: bool,
    guess: bool,
    up_to: bool,
    psalm: i64,
    unsure: bool,
    anded: bool,
}

/// A book's name with no place in it after it (`find_refs_said`)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BookNamed {
    pub book: u8,
    /// where its name begins and ends
    pub start: usize,
    pub end: usize,
    /// a word for a book right before it: «إنجيل يوحنا» (a bare «يعقوب» is often the man)
    pub cue: bool,
}

pub fn skip(t: &[String], mut j: usize, set: &[&str], max: usize) -> usize {
    let mut n = 0;
    while j < t.len() && has(set, &t[j]) && n < max {
        j += 1;
        n += 1;
    }
    j
}

pub fn ordinal_value(tok: &str) -> Option<i64> {
    if let Some(v) = ordinal_word(tok) {
        return Some(v);
    }
    match tok {
        "1" => Some(1),
        "2" => Some(2),
        "3" => Some(3),
        _ => None,
    }
}

/// The ordinal before a numbered book's name: "الرسالة الاولى الى اهل كورنثوس", "١ كورنثوس", "اول صموئيل"
/// (not across the word «إنجيل»: "… عدد ٣. إنجيل يوحنا" is the Gospel, not 3 John). -> (index, value)
fn ordinal_before(t: &[String], i: usize, min_idx: usize) -> Option<(usize, i64)> {
    let (mut j, mut steps, mut gospel) = (i as isize - 1, 0, false);
    while j >= min_idx as isize && steps < 5 && has(BEFORE_FILLER, ati(t, j)) {
        if matches!(ati(t, j), "انجيل" | "gospel") {
            gospel = true;
        }
        j -= 1;
        steps += 1;
    }
    if j >= min_idx as isize && !gospel { ordinal_value(ati(t, j)).map(|v| (j as usize, v)) } else { None }
}

/// Try to match a book name starting at i. min_idx = first index not yet consumed.
pub fn match_book_at(t: &[String], i: usize, min_idx: usize) -> Option<BookMatch> {
    let list = ALIASES.by_first.get(at(t, i))?;
    for al in list {
        if !al.toks.iter().enumerate().all(|(k, w)| at(t, i + k) == w) {
            continue;
        }
        let end = i + al.toks.len();
        let gi = match al.target {
            // English numbered aliases already include the digit ("1 john").
            Target::Book(book) => return Some(BookMatch { book, start: i, end, ..Default::default() }),
            Target::Numbered(gi) => gi,
        };
        let g = &NUMBERED[gi];
        // ordinal right after: "كورنثوس الاولى", "صموئيل الاول"
        if let Some(book) = ordinal_word(at(t, end)).and_then(|a| g.get(a)) {
            return Some(BookMatch { book, start: i, end: end + 1, ..Default::default() });
        }
        if let Some((j, ov)) = ordinal_before(t, i, min_idx) {
            let prev = ati(t, j as isize - 1);
            if let Some(book) = g.get(ov) {
                if !(!prev.is_empty() && (has(CH_KW, prev) || has(V_KW, prev))) {
                    return Some(BookMatch { book, start: j, end, ..Default::default() });
                }
            }
        }
        if g.fallback != 0 {
            return Some(BookMatch { book: g.fallback, start: i, end, ..Default::default() });
        }
        return None;
    }
    None
}

// A book name the speech engine spelled a little wrong: "يوحن", "كورينثوس", "ارميه", "يومية" (رومية).
// How much is believed depends on what is around it, so everyday words don't turn into references:
//   a book word before it ("سفر", "رسالة", "إنجيل")        -> a loose match is enough, then a chapter number
//   no book word, one letter out in a name of 5+ letters    -> the chapter word after it ("حبقوك الاصحاح 3"),
//                                                              or chapter and verse at once ("لحبقوك 3 17")
//   no book word, the same consonants only ("نحوم")         -> chapter and verse at once, and that verse must exist
// («شوية» is one letter from «الرؤية»: a 4-letter name, so it is not believed without a book word.)
struct FuzzyBook {
    toks: Vec<String>,
    target: Target,
    heard: bool,
    plain: bool,
}
// «مزمور» as the speech model on this PC often writes it; believed only with the psalm's number straight after.
// «جون» is "John" said the English way: with chapter and verse straight after ("جون 3:14") it is the Gospel for
// certain (the third value); with a chapter alone it is a guess like the others.
// «في فيلبي ٤ عدد ١» has been written «في ليبيا 4 عدد واحد»: with chapter and verse straight after, it is the letter.
// «فليمون ١: ٥» has been written «في لمون 1:5» (18 Nov 2026): the same way, only with chapter and verse straight after.
// «لوقا» has been written «لوكا 2 و10» and «لو جا واحد خمسة وتلاتين» (24 Dec 2026, children saying their verses; the second only makes
// a card: «لو جا» is "if he came").
// «مزمور» has been written «مضبوط» and «موضوع» (Dec 2026; the verse went up in the chapter that was open then): two words said every
// day, so only with the psalm's number and the verse both (`EVERY_DAY`).
const HEARD_AS: &[(&str, u8, bool)] = &[
    ("مضمون", 19, false),
    ("مضبوط", 19, true),
    ("موضوع", 19, true),
    ("جون", 43, true),
    ("ليبيا", 50, true),
    ("لمون", 57, true),
    ("لوكا", 42, true),
    ("لوجا", 42, false),
];
const EVERY_DAY: &[&str] = &["مضبوط", "موضوع"];
static FUZZY_BOOKS: LazyLock<Vec<FuzzyBook>> = LazyLock::new(|| {
    let mut v = Vec::new();
    let split = |a: &str| -> Vec<String> { normalize(a).split(' ').filter(|w| !w.is_empty()).map(String::from).collect() };
    for b in &BOOK_DEFS {
        let mut seen: Vec<String> = Vec::new();
        for a in b.ar_aliases.iter().chain(std::iter::once(&b.ar)) {
            let toks = split(a);
            if toks.is_empty() || seen.contains(&toks.join(" ")) {
                continue;
            }
            seen.push(toks.join(" "));
            if NUMBERED.iter().any(|g| g.map.contains(&b.num)) {
                continue; // via NUMBERED below
            }
            v.push(FuzzyBook { toks, target: Target::Book(b.num), heard: false, plain: false });
        }
    }
    for (gi, g) in NUMBERED.iter().enumerate() {
        for b in g.base {
            v.push(FuzzyBook { toks: normalize(b).split(' ').map(String::from).collect(), target: Target::Numbered(gi), heard: false, plain: false });
        }
    }
    for &(w, num, plain) in HEARD_AS {
        v.push(FuzzyBook { toks: vec![w.to_string()], target: Target::Book(num), heard: true, plain });
    }
    v
});

pub fn fuzzy_tok_eq(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (x, y) = (un_al(a), un_al(b));
    if x == y && jlen(x) >= 3 {
        return true;
    }
    if jlen(y) >= 4 && lev1(x, y) {
        return true;
    }
    let (sx, sy) = (skel(x), skel(y));
    jlen(&sy) >= 3 && (sx == sy || (jlen(&sy) >= 4 && lev1(&sx, &sy)))
}

#[derive(Clone, Copy)]
enum CueKind {
    Gospel,
    Epistle,
    Psalm,
    Book,
}

pub fn fuzzy_book_at(t: &[String], i: usize, min_idx: usize) -> Option<BookMatch> {
    let w = at(t, i);
    if w.is_empty() || jlen(w) < 3 || !all_ar(w) || has(NOT_BOOK, w) || lex(w).is_some() || has(CH_KW, w) || has(V_KW, w)
        || has(RANGE_KW, w) || has(FILLER, w) || has(BOOK_CUES, w) || has(END_WORDS, w) || ordinal_word(w).is_some()
    {
        return None;
    }
    let mut p = i as isize - 1;
    while p >= min_idx as isize && (has(FILLER, ati(t, p)) || ati(t, p) == "ال") {
        p -= 1;
    }
    let cue: Option<String> = if p >= min_idx as isize {
        let tp = ati(t, p);
        let u = un_al(tp);
        [tp.to_string(), u.to_string(), format!("ال{u}")].into_iter().find(|x| has(BOOK_CUES, x))
    } else {
        None
    };
    let cued = cue.is_some();
    // the word before says what kind of book it is: a misheard name must fit it
    let kind = cue.as_deref().and_then(|c| {
        if c.contains("انجيل") {
            Some(CueKind::Gospel)
        } else if c.contains("رسال") {
            Some(CueKind::Epistle)
        } else if c.contains("مزمور") {
            Some(CueKind::Psalm)
        } else if c.contains("سفر") || c.contains("نبو") {
            Some(CueKind::Book)
        } else {
            None
        }
    });
    let fits = |b: u8| match kind {
        None => true,
        Some(CueKind::Gospel) => (40..=43).contains(&b),
        Some(CueKind::Epistle) => (45..=65).contains(&b),
        Some(CueKind::Psalm) => b == 19,
        Some(CueKind::Book) => !(40..=43).contains(&b) && !(45..=65).contains(&b),
    };
    let mut best: Option<(&FuzzyBook, usize, (i64, i64, i64, i64), bool)> = None; // (fb, n, rank, sure)
    for fb in FUZZY_BOOKS.iter() {
        let n = fb.toks.len();
        let books = match fb.target {
            Target::Book(b) => vec![b],
            Target::Numbered(gi) => NUMBERED[gi].books(),
        };
        if !books.into_iter().any(fits) {
            continue;
        }
        let (mut ok, mut sure, mut same) = (true, !fb.heard, true); // sure: the letters fit; same: the consonants are the same
        for k in 0..n {
            let (a0, b) = (at(t, i + k), fb.toks[k].as_str());
            if a0.is_empty() {
                ok = false;
                break;
            }
            let a1 = bare_name(a0);
            if fb.heard {
                if a0 != b && a1 != b {
                    ok = false;
                }
                continue;
            }
            let a = if fuzzy_tok_eq(a0, b) {
                a0
            } else if fuzzy_tok_eq(a1, b) {
                a1
            } else {
                ok = false;
                break;
            };
            let (x, y) = (un_al(a), un_al(b));
            let sy = skel(y);
            let sk = jlen(&sy) >= 3 && skel(a1) == sy;
            if !sk && a != b {
                same = false;
            }
            if cued || a == b {
                continue;
            }
            if (jlen(y) >= 4 && x == y) || (jlen(y) >= 5 && lev1(x, y)) {
                continue;
            }
            if n == 1 && sk && jlen(a1).abs_diff(jlen(y)) <= 1 {
                sure = false;
                continue;
            }
            ok = false;
            break;
        }
        if !ok {
            continue;
        }
        // several names fit: the longest; then the one with the same consonants ("يوحان" is يوحنا, not يونان); then a
        // numbered book (it reads the «الأولى» after it); then the nearest spelling ("نحوم": ناحوم, not نحميا)
        let numbered = matches!(fb.target, Target::Numbered(_));
        let dist = edit_dist(bare_name(un_al(at(t, i))), un_al(&fb.toks[0])) as i64;
        let rank = (n as i64, i64::from(same), i64::from(numbered), -dist);
        if best.as_ref().is_none_or(|b| rank > b.2) {
            best = Some((fb, n, rank, sure));
        }
    }
    let Some((fb, n, _, sure)) = best else {
        // "الصومين الأول إصحاح ٣": sounds like one of the numbered books, then its number and the chapter word.
        // A guess: it makes a card to check, never goes on screen by itself.
        let ord = ordinal_word(at(t, i + 1))?;
        if cued || !is_chapter_word(at(t, i + 2)) || parse_number(t, skip(t, i + 3, FILLER, 1)).is_none() {
            return None;
        }
        let s = skel(bare_name(w));
        let s0 = s.encode_utf16().next();
        for g in &NUMBERED {
            let Some(book) = g.get(ord) else { continue };
            for b in g.base {
                let nb = normalize(b);
                let bt: Vec<&str> = nb.split(' ').collect();
                let sb = if bt.len() == 1 { skel(bt[0]) } else { String::new() };
                if jlen(&sb) >= 3 && s0 == sb.encode_utf16().next() && (s == sb || lev1(&s, &sb)) {
                    return Some(BookMatch { book, start: i, end: i + 2, cued: false, fuzzy: true, sure: true, probable: true, ..Default::default() });
                }
            }
        }
        return None;
    };
    let end = i + n;
    let res = |book: u8, start: usize, e: usize, c: bool| -> Option<BookMatch> {
        fits(book).then_some(BookMatch { book, start, end: e, cued: c, fuzzy: true, sure, heard: fb.heard, plain: fb.plain, probable: false })
    };
    let gi = match fb.target {
        Target::Book(b) => return res(b, i, end, cued),
        Target::Numbered(gi) => gi,
    };
    let g = &NUMBERED[gi];
    if let Some(book) = ordinal_word(at(t, end)).and_then(|a| g.get(a)) {
        return res(book, i, end + 1, cued);
    }
    if let Some((j, ov)) = ordinal_before(t, i, min_idx) {
        if let Some(book) = g.get(ov) {
            return res(book, j, end, true);
        }
    }
    if g.fallback != 0 {
        return res(g.fallback, i, end, cued);
    }
    None
}

/// "الأصحاح" as speech engines write it: "الإصحاحة", "اصحاحا", "الاصحاف", "الاسحاق"
const CH_SKEL: &str = "اسحح";
pub fn is_chapter_word(w: &str) -> bool {
    if w.is_empty() {
        return false;
    }
    if has(CH_KW, w) {
        return true;
    }
    if jlen(w) < 4 || !all_ar(w) {
        return false;
    }
    let x = un_al(w);
    if w == "الاصح" {
        return true; // «الأصحاح الرابع» said fast is written «الأصح رابع» (every caller wants a number after it)
    }
    if x == "اصحاح" || x == "اصحاحات" || x == "صفحه" || (jlen(x) >= 4 && lev1(x, "اصحاح")) {
        return true;
    }
    let s = skel(x);
    jlen(&s) >= 4 && (s == CH_SKEL || lev1(&s, CH_SKEL))
}
/// "العدد" as speech engines write it: "عدده", "اعدد", "العدده" (only used when a number follows)
pub fn is_verse_word_loose(w: &str) -> bool {
    if w.is_empty() || has(V_KW, w) {
        return !w.is_empty();
    }
    if jlen(w) > 7 || !all_ar(w) {
        return false;
    }
    let x = un_al(w);
    // .replace(/^[وبل](?=..)/, '')
    let x = match x.chars().next() {
        Some(c @ ('و' | 'ب' | 'ل')) if dots(&x[c.len_utf8()..], 2) => &x[c.len_utf8()..],
        _ => x,
    };
    // /^ا?عدد[اهو]?$/
    let x = x.strip_prefix('ا').unwrap_or(x);
    match x.strip_prefix("عدد") {
        Some(r) => r.is_empty() || matches!(r, "ا" | "ه" | "و"),
        None => false,
    }
}

#[derive(Debug, Clone, Copy)]
struct Range {
    value: i64,
    end: usize,
    consecutive_only: bool,
}
fn parse_range(t: &[String], k: usize) -> Option<Range> {
    if at(t, k) == "و" {
        // "عدد ١٦ و ١٧" -> 16-17 (only when the second number follows directly)
        let n = parse_number(t, k + 1)?;
        return Some(Range { value: n.value, end: n.end, consecutive_only: true });
    }
    if !has(RANGE_KW, at(t, k)) {
        return None;
    }
    let mut j = k + 1;
    if at(t, j) == "ال" {
        j += 1;
    }
    if has(END_WORDS, at(t, j)) {
        let mut end = j + 1;
        if has(CH_KW, at(t, end)) {
            end += 1;
        }
        return Some(Range { value: END, end, consecutive_only: false });
    }
    if has(V_KW, at(t, j)) {
        j += 1;
    }
    let n = parse_number(t, j)?;
    Some(Range { value: n.value, end: n.end, consecutive_only: false })
}
fn range_ok(rg: Option<&Range>, verse: i64) -> bool {
    match rg {
        None => false,
        Some(rg) if rg.value == END => true,
        Some(rg) if rg.consecutive_only => rg.value == verse + 1,
        Some(rg) => rg.value > verse,
    }
}

fn is_num_1_3(w: &str) -> bool {
    is_digits(w) && w.len() <= 3
}
// A book's name misheard by up to two letters, in the plain shape of a reference: «برانين 13 عدد 8» for «عبرانيين 13 عدد
// 8» (12 Dec 2026, through Sameh's AI Speech Model: verse 8 of the chapter named a minute before, John 7, went up in its
// place). Only a name of five letters or more, right before «<chapter> عدد <verse>», and only when that verse exists
// (strict). A guess: a card to check, never on the screen by itself.
pub fn near_book_at(t: &[String], i: usize, min_idx: usize) -> Option<BookMatch> {
    let w = at(t, i);
    if i < min_idx || w.is_empty() || !(jlen(w) >= 4 && all_ar(w)) || lex(w).is_some() || has(FILLER, w) || has(NOT_BOOK, w)
        || has(CH_KW, w) || has(V_KW, w) || !is_num_1_3(at(t, i + 1)) || !has(V_KW, at(t, i + 2)) || !is_num_1_3(at(t, i + 3))
    {
        return None;
    }
    let xs = [un_al(w), bare_name(un_al(w))]; // («برانين»: its «ب» is part of the name, not «بـ»)
    let mut best: Option<(u8, usize)> = None;
    for fb in FUZZY_BOOKS.iter() {
        let Target::Book(book) = fb.target else { continue };
        if fb.toks.len() != 1 || fb.heard {
            continue;
        }
        let y = un_al(&fb.toks[0]);
        if jlen(y) < 5 {
            continue;
        }
        let d = xs.iter().map(|x| edit_dist(x, y)).min().unwrap_or(usize::MAX);
        if d <= 2 && best.is_none_or(|b| d < b.1) {
            best = Some((book, d));
        }
    }
    best.map(|(book, _)| BookMatch { book, start: i, end: i + 1, cued: false, fuzzy: true, sure: true, probable: true, ..Default::default() })
}

fn num_raw(chapter: Option<i64>, n: NumParse, start: usize) -> Raw {
    Raw { chapter, verse: Some(n.value), end: n.end, start, ..Default::default() }
}

/// chapter/verse after the book name. opts (a misheard name): the chapter word (or a book word before the name,
/// opts.cued) is required. said: see `find_refs_said`.
fn parse_after(t: &[String], j0: usize, book: u8, opts: Option<&BookMatch>, said: bool) -> Option<Raw> {
    let single = SINGLE_CHAPTER.contains(&book);
    let mut j = skip(t, j0, FILLER, 2);
    let (mut chap_kw, mut strict, mut guess) = (false, false, false);
    let fz = opts.filter(|o| o.fuzzy);
    if is_chapter_word(at(t, j)) {
        if fz.is_some_and(|o| !o.cued && !o.sure) {
            guess = true; // the same consonants and the chapter word: a guess
        }
        chap_kw = true;
        j = skip(t, j + 1, FILLER, 1);
        // («كورنثوس الثاني اصحاح اصحاح 8 عدد 9», 24 Dec 2026: the word said twice)
        while said && is_chapter_word(at(t, j)) {
            j = skip(t, j + 1, FILLER, 1);
        }
    } else if let Some(o) = fz.filter(|o| !o.cued) {
        // no book word before, no chapter word after: chapter and verse must follow at once ("لحبقوك 3 17",
        // "ليبيا 4 عدد واحد"), or, for a psalm, its number ("مزمون 46"). The caller then checks that the verse exists.
        let a = parse_number(t, j)?;
        let kv = skip(t, a.end, FILLER, 2);
        let and = said && at(t, a.end) == "و" && parse_number(t, a.end + 1).is_some_and(|n| n.value > a.value + 1); // («لوكا 2 و10»)
        // («عمال 412»: Acts 4:12, its chapter and verse written as one number. 26 Dec 2026)
        let joined = said && a.value >= 100 && is_digits(at(t, j));
        // («مضبوط 118 من عدد واحد» is a psalm; «موضوع 40:8» a guess: «موضوع 7 8 دقايق» has two numbers too; «موضوع 3», «مضبوط 100» are neither)
        let every_day = o.heard && has(EVERY_DAY, bare_name(at(t, o.start)));
        if every_day {
            let verse_word = has(V_KW, at(t, kv)) && parse_number(t, skip(t, kv + 1, FILLER, 1)).is_some();
            if !said || !(verse_word || parse_number(t, a.end).is_some()) {
                return None;
            }
            guess = !verse_word;
        } else if !(book == 19 || and || joined || parse_number(t, a.end).is_some() || (has(V_KW, at(t, kv)) && parse_number(t, skip(t, kv + 1, FILLER, 1)).is_some())) {
            return None;
        }
        if o.heard && !o.plain && a.value == 1 && book == 19 {
            return None; // «مضمون واحد» is said every day
        }
        strict = true;
    } else if has(V_KW, at(t, j)) && single {
        let n = parse_number(t, skip(t, j + 1, FILLER, 1))?;
        let mut r = num_raw(Some(1), n, 0);
        take_range(t, &mut r);
        return Some(r);
    } else if has(V_KW, at(t, j)) {
        // «يوحنا الآية 3:16», "John verse 3:16": the verse word said loosely before chapter and verse (both numbers needed;
        // else «الآية 3» was taken as verse 3 of the chapter on the screen)
        let a = parse_number(t, skip(t, j + 1, FILLER, 1))?;
        let b = parse_number(t, a.end)?;
        let mut r = num_raw(Some(a.value), b, 0);
        take_range(t, &mut r);
        return Some(r);
    }
    let n1 = parse_number(t, j)?;
    let mut r = Raw { chapter: Some(n1.value), end: n1.end, ..Default::default() };
    let k = n1.end;
    let k2 = skip(t, k, FILLER, 2);
    if has(V_KW, at(t, k2)) {
        if let Some(n2) = parse_number(t, skip(t, k2 + 1, FILLER, 1)) {
            r.verse = Some(n2.value);
            r.end = n2.end;
            if at(t, k2 - 1) == "من" {
                r.from = true;
            }
        }
    } else if let Some(n2) = parse_number(t, k) {
        // direct: "يوحنا 3 16", "رومية ثمانية ثمانية وعشرين"
        r.verse = Some(n2.value);
        r.end = n2.end;
    } else if at(t, k) == "من" || (at(t, k) == "و" && at(t, k + 1) == "من") {
        // "يوحنا واحد من واحد لغايه 24" / "يوحنا 3 من 16 الى 18" / "من الاول لغاية 10"
        let jj = if at(t, k) == "من" { k + 1 } else { k + 2 };
        if let Some(n3) = parse_number(t, jj) {
            r.verse = Some(n3.value);
            r.end = n3.end;
            r.from = true;
        }
    } else if let Some(n2) = (said && !chap_kw && book != 19 && at(t, k) == "و").then(|| parse_number(t, k + 1)).flatten().filter(|n| n.value > n1.value + 1 || n.value < n1.value) {
        // «لوقا واحد وواحد وتلاتين», «لوقا 2 و10» (24 Dec 2026, the children's verses: a card for the chapter only). Not «متى 5 و6»,
        // two chapters one after the other, nor the Psalms, whose numbers are all chapters.
        r.verse = Some(n2.value);
        r.end = n2.end;
        r.anded = true;
    } else if is_verse_word_loose(at(t, k2)) {
        // "العدد" misheard ("عدده", "اعدد") — believable only because a number follows straight away
        if let Some(n3) = parse_number(t, k2 + 1) {
            r.verse = Some(n3.value);
            r.end = n3.end;
        }
    }
    if r.verse.is_some() {
        take_range(t, &mut r);
    }
    if r.verse_end.is_some() {
        r.from = false; // ("من ٣ إلى ١٧" is a passage with an end; "من عدد ٣" alone a reading from there)
    }
    if single && !chap_kw && r.verse.is_none() {
        r.verse = r.chapter;
        r.chapter = Some(1);
    }
    r.strict = strict;
    r.guess = guess;
    Some(r)
}
// "... لعدد ٣٠": a range end. A range end smaller than the start ("من عدد ٢٨ لعدد ٣") was misheard —
// usually a tens word heard as a unit (تلاتين -> تلاتة) — so it becomes ٣٠, and its words are used up
// either way (they must not turn into a separate reference).
fn take_range(t: &[String], r: &mut Raw) {
    let Some(rg) = parse_range(t, r.end) else { return };
    let verse = r.verse.unwrap_or(0);
    if range_ok(Some(&rg), verse) {
        r.verse_end = Some(rg.value);
        r.end = rg.end;
        return;
    }
    if rg.consecutive_only || is_book_first_word(at(t, rg.end)) {
        return;
    }
    r.end = rg.end;
    if rg.value > 0 && rg.value < 10 && rg.value * 10 > verse {
        r.verse_end = Some(rg.value * 10);
    }
}

/// verse/chapter BEFORE the book: "العدد ١٦ من الاصحاح الثالث من انجيل يوحنا"
fn parse_before(t: &[String], book_start: usize, min_idx: usize, book: u8) -> Option<Raw> {
    let lo = (min_idx as isize).max(book_start as isize - 12);
    let reaches_book = |idx: usize| skip(t, idx, BEFORE_FILLER, 4) == book_start;
    let mut c = book_start as isize - 2;
    while c >= lo {
        let cu = c as usize;
        c -= 1;
        if !has(CH_KW, at(t, cu)) {
            continue;
        }
        // ("chapter 37 of Ezekiel", "the chapter of 37 Ezekiel")
        let Some(n) = parse_number(t, if at(t, cu + 1) == "of" { cu + 2 } else { cu + 1 }) else { continue };
        if !reaches_book(n.end) {
            continue;
        }
        let mut r = Raw { chapter: Some(n.value), start: cu, ..Default::default() };
        let mut v = cu as isize - 2;
        while v >= lo {
            let vu = v as usize;
            v -= 1;
            if !has(V_KW, at(t, vu)) {
                continue;
            }
            if let Some(n2) = parse_number(t, vu + 1) {
                if skip(t, n2.end, FILLER, 2) == cu {
                    r.verse = Some(n2.value);
                    r.start = vu;
                }
            }
            break;
        }
        return Some(r);
    }
    // «فصحى 14 من إنجيل يوحنا»: the chapter word misheard, but a number, «من», a word for a book and its name are a chapter of
    // it (19 Dec 2026 at church: John 14 was not known, and 14:9, said ten seconds later, came late). Not «عدد 14 من …»; and
    // not «واحد من إنجيل …», which may be one of anything.
    let mut b = book_start as isize - 1;
    let cue = |i: isize| has(BOOK_CUES, ati(t, i)) || has(BOOK_CUES, un_al(ati(t, i)));
    while b >= lo && !cue(b) && has(BEFORE_FILLER, ati(t, b)) {
        b -= 1;
    }
    if b > lo && cue(b) && ati(t, b - 1) == "من" {
        for s in (lo.max(b - 4)..b - 1).rev() {
            let Some(n) = parse_number(t, s as usize) else { continue };
            // (the whole of a number of two words, «خمسة وعشرين»)
            if n.end as isize != b - 1 || (s > lo && parse_number(t, s as usize - 1).is_some_and(|m| m.end == n.end)) {
                continue;
            }
            let before = ati(t, s - 1);
            if n.value >= 2 && !has(V_KW, before) && !is_verse_word_loose(before) && !has(RANGE_KW, before) {
                return Some(Raw { chapter: Some(n.value), start: s as usize, ..Default::default() });
            }
            break;
        }
    }
    if SINGLE_CHAPTER.contains(&book) {
        let mut v = book_start as isize - 2;
        while v >= lo {
            let vu = v as usize;
            v -= 1;
            if !has(V_KW, at(t, vu)) {
                continue;
            }
            if let Some(n) = parse_number(t, vu + 1) {
                if reaches_book(n.end) {
                    return Some(num_raw(Some(1), n, vu));
                }
            }
        }
    }
    None
}

/// Context-only references (no book named): "الاصحاح الخامس عدد ٣", "عدد ٢٨"
fn parse_context_at(t: &[String], i: usize, said: bool) -> Option<Raw> {
    let ti = at(t, i);
    if is_chapter_word(ti) && (has(CH_KW, ti) || is_digits(at(t, i + 1)) || lex(at(t, i + 1)).is_some()) {
        let n = parse_number(t, i + 1)?;
        let mut r = Raw { chapter: Some(n.value), start: i, end: n.end, ..Default::default() };
        let k = skip(t, n.end, FILLER, 2);
        if has(V_KW, at(t, k)) {
            if let Some(n2) = parse_number(t, k + 1) {
                r.verse = Some(n2.value);
                r.end = n2.end;
                take_range(t, &mut r); // («أصحاح 1، عدد 15 لغاية 20»)
            }
        }
        return if r.verse.is_some() { Some(r) } else { None }; // chapter alone is too vague without a book
    }
    if has(V_KW, ti) {
        let n = parse_number(t, i + 1)?;
        let mut r = num_raw(None, n, i);
        let rg = parse_range(t, n.end);
        let prev = ati(t, i as isize - 1);
        if let Some(rg) = rg.filter(|rg| range_ok(Some(rg), n.value)) {
            r.verse_end = Some(rg.value);
            r.end = rg.end;
        } else if prev == "من" {
            r.from = true; // "هنقرأ من عدد ٣": a reading that starts there
        } else if has(RANGE_KW, prev) && prev != "ل" {
            r.up_to = true; // «هنقرأ لغاية عدد 18»: where the reading on the screen ends
        }
        // «103 عدد 3» with no book named: only the Psalms have a chapter 103 (the word «مزمور» was missed)
        let before = if is_num_1_3(prev) { prev.parse::<i64>().unwrap_or(0) } else { 0 };
        let p2 = ati(t, i as isize - 2);
        // (… «118 من عدد واحد لعدد تسعة»)
        let from = if said && prev == "من" && is_num_1_3(p2) { p2.parse::<i64>().unwrap_or(0) } else { 0 };
        if before > 66 && before <= 150 {
            r.psalm = before;
            r.start = i - 1;
        } else if from > 66 && from <= 150 {
            r.psalm = from;
            r.start = i - 2;
        }
        // «… 13 عدد 8» after a word that is no book's name (a name misheard): chapter 13 of the book being read, and only a
        // card to check (12 Dec 2026: «برانين 13 عدد 8», Hebrews 13:8, put up verse 8 of the chapter named before, John 7:8).
        // (A number with no word before it, «4 عدد 6» in a psalm, is left alone, as are the verse before in a reading,
        // «عدد 15 عدد 16», and the end of a range.)
        else if (1..=66).contains(&before) && jlen(p2) >= 3 && all_ar(p2) && !has(V_KW, p2) && !has(CH_KW, p2) && !has(RANGE_KW, p2)
            && !has(FILLER, p2)
        {
            r.chapter = Some(before);
            r.start = i - 1;
            r.unsure = true;
        }
        return Some(r);
    }
    None
}

/// Find references in a token array (sorted by start).
pub fn find_refs(t: &[String]) -> Vec<Ref> {
    find(t, false).0
}
/// … as people say them (24 Dec 2026, the Christmas Eve service): a word said twice («اصحاح اصحاح 8»), «و» between chapter and
/// verse, and a book's name, then what it does, then the chapter («ميخا بيتكلم في اصحاح خمسة وعدد اثنين»: Isaiah 5:2 went up, the
/// book on the screen). And the books named with no place in them.
pub fn find_refs_said(t: &[String]) -> (Vec<Ref>, Vec<BookNamed>) {
    find(t, true)
}
/// what a book does, between its name and the chapter
fn says(w: &str) -> bool {
    const SAYS: &[&str] = &[
        "بيتكلم", "يتكلم", "اتكلم", "تكلم", "بيقول", "يقول", "قال", "بيقولنا", "كتب", "يكتب", "بيكتب", "بيعلمنا", "يعلمنا", "بيوضح", "بيشرح", "بيكلمنا", "كلمنا", "اتنبا",
        "بيتنبا", "تنبا", "ذكر", "بيذكر", "اتقال", "عن", "لنا", "لينا", "لكم", "النبي", "الرسول", "البشير", "الانجيلي", "كمان", "برضه", "برده", "كده", "الكلام", "ده", "دي",
    ];
    has(SAYS, w) || has(FILLER, w)
}
fn find(t: &[String], said: bool) -> (Vec<Ref>, Vec<BookNamed>) {
    let mut refs: Vec<Ref> = Vec::new();
    let mut names: Vec<BookNamed> = Vec::new();
    let mut consumed = 0usize;
    let mut occupied: Vec<(usize, usize)> = Vec::new();
    let mut named: Vec<BookMatch> = Vec::new(); // books named for reading with no chapter after them (READ_CUES)
    let mut i = 0usize;
    while i < t.len() {
        if i < consumed {
            i += 1;
            continue;
        }
        let m = match_book_at(t, i, consumed).or_else(|| fuzzy_book_at(t, i, consumed)).or_else(|| near_book_at(t, i, consumed));
        let Some(m) = m else {
            // a name the speech model wrote as two words, the second a scrap of one or two letters («غلط يا خمسة واحد» for
            // «غلاطية ٥: ١»: the model on an Intel laptop, 1 Dec 2026): read as one word, with the same rule as a misheard
            // name (chapter and verse straight after, and that verse must exist)
            let (a, b) = (at(t, i), at(t, i + 1));
            if !(jlen(a) >= 3 && all_ar(a) || said && a == "لو" && b == "جا") || !((1..=2).contains(&jlen(b)) && all_ar(b)) {
                i += 1;
                continue;
            }
            let mut j: Vec<String> = t[..i].to_vec();
            j.push(format!("{a}{b}"));
            j.extend_from_slice(&t[i + 2..]);
            let m2 = fuzzy_book_at(&j, i, consumed);
            let r2 = match &m2 {
                Some(m2) if m2.end == i + 1 && !m2.cued => parse_after(&j, m2.end, m2.book, Some(m2), said),
                _ => None,
            };
            match (m2, r2) {
                (Some(m2), Some(r2)) if r2.strict && r2.verse.is_some() => {
                    let mut rf = Ref::new(Some(m2.book), r2.chapter, r2.verse, r2.verse_end, i, r2.end + 1, RefKind::Reference);
                    rf.strict = Some(true);
                    if m2.heard && !m2.plain {
                        rf.probable = Some(true);
                    }
                    refs.push(rf);
                    consumed = r2.end + 1;
                    occupied.push((i, r2.end + 1));
                    i = r2.end + 1;
                }
                _ => i += 1,
            }
            continue;
        };
        let en_risky = EN_RISKY.contains(&m.book) && at(t, m.start).starts_with(|c: char| c.is_ascii_lowercase());
        let mut r = parse_after(t, m.end, m.book, if m.fuzzy { Some(&m) } else { None }, said);
        if r.as_ref().is_some_and(|r| en_risky && r.verse.is_none()) {
            r = None;
        }
        if r.as_ref().is_some_and(|r| r.strict && r.verse.is_none() && m.book != 19 && !(said && r.chapter.is_some_and(|c| c >= 100))) {
            r = None;
        }
        if let Some(r) = r {
            let mut rf = Ref::new(Some(m.book), r.chapter, r.verse, r.verse_end, m.start, r.end, RefKind::Reference);
            if r.from && r.verse.is_some() {
                rf.from = Some(true); // (a reading that starts at this verse)
            }
            if r.strict {
                rf.strict = Some(true); // (the verse must exist)
            }
            if r.anded {
                rf.anded = Some(true);
            }
            if m.probable || (m.heard && !(m.plain && r.verse.is_some())) || r.guess || (r.strict && r.verse.is_none()) {
                rf.probable = Some(true); // (a guess: a card to check)
            }
            refs.push(rf);
            consumed = r.end;
            occupied.push((m.start, r.end));
            i = r.end;
            continue;
        }
        let b = if m.fuzzy { None } else { parse_before(t, m.start, consumed, m.book) };
        if let Some(b) = b {
            refs.push(Ref::new(Some(m.book), b.chapter, b.verse, None, b.start, m.end, RefKind::Reference));
            consumed = m.end;
            occupied.push((b.start, m.end));
            i = m.end;
            continue;
        }
        if !m.fuzzy && !m.probable && !en_risky
            && t[m.start.saturating_sub(3)..m.start].iter().any(|w| has(READ_CUES, w) || has(BOOK_CUES, w))
        {
            named.push(m);
        }
        if !m.fuzzy && !m.probable && !en_risky {
            let cue = |w: &String| has(BOOK_CUES, w) || w.strip_prefix('و').is_some_and(|w| has(BOOK_CUES, w));
            names.push(BookNamed { book: m.book, start: m.start, end: m.end, cue: t[m.start.saturating_sub(3)..m.start].iter().any(cue) });
        }
        i = m.end;
    }
    // context refs in the gaps
    let in_occ = |occupied: &[(usize, usize)], s: usize, e: usize| occupied.iter().any(|&(a, b)| s < b && e > a);
    let mut i = 0usize;
    while i < t.len() {
        let Some(r) = parse_context_at(t, i, said).filter(|r| !in_occ(&occupied, r.start, r.end)) else {
            i += 1;
            continue;
        };
        let mut rf = Ref::new(None, r.chapter, r.verse, r.verse_end, r.start, r.end, RefKind::Context);
        // the book named for reading a few words before («هنقرأ تكوين. من. عدد 2 لغاية 3»): that book, not the screen's
        let nb = if r.psalm != 0 {
            None
        } else {
            named.iter().rfind(|m| m.end <= r.start && r.start - m.end <= 4 && !in_occ(&occupied, m.end, r.start)).map(|m| m.book).or_else(|| {
                // (the chapter said too: «ميخا. بيتكلم في اصحاح خمسه وعدد اثنين»)
                let near = |m: &&BookNamed| said && r.chapter.is_some() && !r.unsure && m.end <= r.start && r.start - m.end <= 6 && t[m.end..r.start].iter().all(|w| says(w));
                names.iter().rev().find(near).map(|m| m.book)
            })
        };
        if let Some(nb) = nb {
            rf.book = Some(nb);
            rf.kind = RefKind::Reference;
            rf.named = Some(true);
        }
        if r.from {
            rf.from = Some(true);
        }
        if r.up_to && nb.is_none() {
            rf.up_to = Some(true);
        }
        if r.unsure && nb.is_none() {
            rf.probable = Some(true);
        }
        // (a guess: a card to check, unless the Psalms are what is being read: see Detector._accept)
        if r.psalm != 0 {
            rf.book = Some(19);
            rf.chapter = Some(r.psalm);
            rf.kind = RefKind::Reference;
            rf.strict = Some(true);
            rf.psalm_guess = Some(true);
            rf.from = Some(false);
        }
        refs.push(rf);
        occupied.push((r.start, r.end));
        i = r.end;
    }
    refs.sort_by_key(|r| r.start); // (stable, as JS sort)
    (refs, names)
}

/// A chapter and verse said with no book's name that was understood («اصحاح 34 عدد 6», «12 وعدد واحد», «1:8»). Whose they are, the
/// words said with them may tell (aca-quotes' `SecondLook::among`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaceAlone {
    pub chapter: i64,
    pub verse: i64,
    pub verse_end: Option<i64>,
    /// where its words end
    pub end: usize,
}
/// «الساعة 9:30», «9:30 صباحا»
const TIME_WORDS: &[&str] = &[
    "الساعه", "ساعه", "الساعات", "ساعات", "صباحا", "مساء", "الصبح", "بالليل", "الليل", "الظهر", "الضهر", "العصر", "المغرب", "دقيقه", "دقايق", "دقائق", "ثانيه", "ثواني", "am", "pm", "clock",
];
/// The places alone in these words. refs: the references found in them (`find_refs_said`); text: the words as they were written, for «1:8»
/// and «27/7».
pub fn places_alone(t: &[String], refs: &[Ref], text: &str) -> Vec<PlaceAlone> {
    let taken = |s: usize, e: usize| refs.iter().any(|r| r.book.is_some() && s < r.end && e > r.start);
    let ok = |c: i64, v: i64| (1..=150).contains(&c) && (1..=176).contains(&v);
    let place = |chapter: i64, verse: i64, end: usize| {
        let rg = parse_range(t, end).filter(|rg| rg.value > verse && !rg.consecutive_only);
        PlaceAlone { chapter, verse, verse_end: rg.map(|x| x.value), end: rg.map_or(end, |x| x.end) }
    };
    let pairs = written_pairs(text);
    let mut out: Vec<PlaceAlone> = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let (at0, before) = (i, ati(t, i as isize - 1));
        i += 1;
        // (not the verse before in a reading, «عدد 15 عدد 16», nor a range's end)
        if has(V_KW, before) || has(RANGE_KW, before) {
            continue;
        }
        let Some(a) = parse_number(t, at0) else { continue };
        let k = skip(t, a.end, FILLER, 2);
        let v = skip(t, k, V_KW, 2);
        let with_word = (v > k).then(|| parse_number(t, skip(t, v, FILLER, 1))).flatten();
        let written = is_digits(at(t, at0)) && is_digits(at(t, at0 + 1)) && pairs.iter().any(|p| p.0 == a.value && at(t, at0 + 1).parse() == Ok(p.1));
        let timed = || (at0.saturating_sub(3)..(at0 + 5).min(t.len())).any(|x| has(TIME_WORDS, &t[x]));
        let b = match (with_word, written) {
            (Some(b), _) => b,
            (None, true) if !timed() => NumParse { end: at0 + 2, ..parse_number(t, at0 + 1).unwrap_or(a) },
            // («الاصحاح السابع ايه 37»: «ايه» was taken for "what")
            (None, false) if is_chapter_word(before) => match parse_number(t, a.end) {
                Some(b) => b,
                None => continue,
            },
            _ => continue,
        };
        if ok(a.value, b.value) && !taken(at0, b.end) {
            let p = place(a.value, b.value, b.end);
            i = p.end.max(i);
            out.push(p);
        }
    }
    out
}
/// two numbers written with a colon or a stroke between them: «7:14», «27 / 7»
fn written_pairs(text: &str) -> Vec<(i64, i64)> {
    let c: Vec<char> = text
        .chars()
        .map(|c| match c {
            '٠'..='٩' => char::from(b'0' + (c as u32 - 0x660) as u8),
            '：' | '/' => ':',
            c => c,
        })
        .collect();
    let number = |mut i: usize| {
        let from = i;
        while i < c.len() && c[i].is_ascii_digit() {
            i += 1;
        }
        (i > from && i - from <= 3).then(|| (c[from..i].iter().collect::<String>().parse::<i64>().unwrap_or(0), i))
    };
    let blank = |mut i: usize| {
        while i < c.len() && c[i] == ' ' {
            i += 1;
        }
        i
    };
    let mut out = Vec::new();
    for i in (0..c.len()).filter(|&i| c[i].is_ascii_digit() && (i == 0 || !c[i - 1].is_ascii_digit())) {
        let Some((a, e)) = number(i) else { continue };
        let e = blank(e);
        if c.get(e) == Some(&':') {
            if let Some((b, _)) = number(blank(e + 1)) {
                out.push((a, b));
            }
        }
    }
    out
}
