//! The words of hymn titles and announcements (engine.js 1906-2126): words that describe a video rather than name it,
//! the words that announce a hymn, how well a spoken word matches a title word (`tok_sim`), lining a title up with what
//! was said (`align`), and whether a hymn was announced (`herald`, `herald_after`, `hymn_asked`, `says_hymn`).

use crate::lists;
use crate::types::HymnHit;
use aca_text::normalize;
use aca_text::util::{all_ar, dots, jlen, rest1, strip_al};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub(crate) type Set = HashSet<&'static str>;

thread_local! {
    static SKELS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}
/// aca_text's lev1 (edit distance at most 1, on UTF-16 units) without copying the words: on chars, which is the same
/// when no char is outside the BMP (else aca_text's)
pub(crate) fn lev1(a: &str, b: &str) -> bool {
    if a.chars().chain(b.chars()).any(|c| c as u32 > 0xFFFF) {
        return aca_text::util::lev1(a, b);
    }
    let (la, lb) = (a.chars().count(), b.chars().count());
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let (mut ia, mut ib) = (a.chars(), b.chars());
    let (mut ca, mut cb) = (ia.next(), ib.next());
    let (mut i, mut j, mut edits) = (0, 0, 0);
    while let (Some(x), Some(y)) = (ca, cb) {
        if x != y {
            edits += 1;
            if edits > 1 {
                return false;
            }
        }
        if x == y || la == lb {
            ca = ia.next();
            cb = ib.next();
            i += 1;
            j += 1;
        } else if la > lb {
            ca = ia.next();
            i += 1;
        } else {
            cb = ib.next();
            j += 1;
        }
    }
    edits + (la - i) + (lb - j) <= 1
}
/// aca_text's skel, kept for the words seen (as the JS's skelCache: the titles' words are asked again and again)
pub(crate) fn skel(w: &str) -> String {
    SKELS.with(|c| {
        if let Some(k) = c.borrow().get(w) {
            return k.clone();
        }
        let k = aca_text::util::skel(w);
        let mut m = c.borrow_mut();
        if m.len() > 20000 {
            m.clear();
        }
        m.insert(w.to_string(), k.clone());
        k
    })
}
fn set(w: &[&'static str]) -> Set {
    w.iter().copied().collect()
}
/// `new Set(list.map(skel))` as a list in its order (each once)
fn skels(w: &[&'static str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in w {
        let k = skel(x);
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

// Words that describe a video rather than name it; trimmed from the ends of title phrases.
pub(crate) static VIDEO_GENERIC: LazyLock<Set> = LazyLock::new(|| set(lists::VIDEO_GENERIC));
// Words that announce a song/video ("هنرنم ترنيمة …", "نشوف فيديو …"): needed before short titles.
static VIDEO_CUES: LazyLock<Set> = LazyLock::new(|| set(lists::VIDEO_CUES));
// "ياسيدي" / "يا سيدي", "يامفتاح" / "يا مفتاح": titles and speech engines write the vocative both ways
static NOT_YA: LazyLock<Set> = LazyLock::new(|| set(lists::NOT_YA));
// a cue word, also when misheard ("ترنيمي" for «ترنيمة»)
static CUE_SKELS: LazyLock<Vec<String>> = LazyLock::new(|| skels(lists::CUE_SKELS));
static CUE_LONG: LazyLock<Vec<String>> = LazyLock::new(|| CUE_SKELS.iter().filter(|k| jlen(k) >= 4).cloned().collect());
// we sing / we praise / (to the operator) play
static WE_SING: LazyLock<Set> = LazyLock::new(|| set(lists::WE_SING));
static WE_SING_SKELS: LazyLock<Vec<String>> = LazyLock::new(|| skels(lists::WE_SING_SKELS));
// "we" and "let us" beside a word for a hymn («نسمع ترنيمة», «تعالوا … الترنيمة دي», "let's … song")
pub(crate) static WE_OTHER: LazyLock<Set> = LazyLock::new(|| set(lists::WE_OTHER));
// a hymn, a song, a video ("sing" and "play" too: in English they need the "let's" as much as the noun does)
static SING_NOUN: LazyLock<Set> = LazyLock::new(|| set(lists::SING_NOUN));
// words that stand between the announcement and the title («الترنيمة اللي بتقول …», «نرنم مع بعض …», «نرنم للرب ونقول …»)
static CONNECT: LazyLock<Set> = LazyLock::new(|| set(lists::CONNECT));
// … of those, the ones that never begin a title: skipped when looking for where the title starts («يا» and «رب» begin a
// hundred titles, so they are not skipped there)
static AFTER_CUE: LazyLock<Set> = LazyLock::new(|| set(lists::AFTER_CUE));
// said to God, not to the congregation: «نسبح اسمك», «نرنم لك»
static TO_GOD: LazyLock<Set> = LazyLock::new(|| set(lists::TO_GOD));
// «ترنيمة» as the speech engines heard it in a family's test on 26 Nov: Soniox wrote «تقريباً» every time (nine times),
// the local model «ترميمت» and «الترميم». They are words of their own too, so a hymn's name has to follow them as it is
// written for them to count.
static HYMN_MISHEARD: LazyLock<Set> = LazyLock::new(|| set(lists::HYMN_MISHEARD));
// words every prayer is full of; a title made only of them can't be told apart from praying
pub(crate) static TITLE_COMMON: LazyLock<Set> = LazyLock::new(|| set(lists::TITLE_COMMON));
pub(crate) static HYMN_SKEL: LazyLock<String> = LazyLock::new(|| skel("ترنيمه"));

/// The words of a text as the rules take them: `normalize(text).split(' ').filter(Boolean)`
pub(crate) fn words_of(text: &str) -> Vec<String> {
    normalize(text).split(' ').filter(|w| !w.is_empty()).map(String::from).collect()
}
/// JS `t[i]` on a word list: "" past either end ("" stands for `undefined`: words are never empty)
pub(crate) fn at<S: AsRef<str>>(t: &[S], i: isize) -> &str {
    if i < 0 { "" } else { t.get(i as usize).map_or("", AsRef::as_ref) }
}

pub fn is_generic(w: &str) -> bool {
    VIDEO_GENERIC.contains(w) || (jlen(w) > 3 && (w.starts_with('و') || w.starts_with('ب')) && VIDEO_GENERIC.contains(rest1(w)))
}

/// "ياسيدي" / "يا سيدي": the vocative written on its word is split off (`/^يا[ء-ي]{2,}$/`, not «ياسمين», «ياسر» …)
pub fn split_ya<S: AsRef<str>>(toks: &[S]) -> Vec<String> {
    let mut out = Vec::with_capacity(toks.len() + 2);
    for w in toks {
        let w = w.as_ref();
        if let Some(r) = w.strip_prefix("يا") {
            if r.chars().count() >= 2 && all_ar(r) && !NOT_YA.contains(w) {
                out.push("يا".to_string());
                out.push(r.to_string());
                continue;
            }
        }
        out.push(w.to_string());
    }
    out
}

pub fn tok_eq(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (x, y) = (strip_al(a), strip_al(b));
    if x == y && jlen(x) >= 2 {
        return true;
    }
    jlen(x).min(jlen(y)) >= 4 && lev1(x, y) // عايز / عايزه
}

/// How well a spoken word matches a title word: 1 = same word, 0.8 = same skeleton ("تفوك" / «تفك»), 0.6 = skeletons
/// one letter apart ("اقدم" / «باقدم»), 0 = different.
pub fn tok_sim(a: &str, b: &str) -> f64 {
    if tok_eq(a, b) {
        return 1.0;
    }
    let (la, lb) = (jlen(a), jlen(b));
    // «رب» / «ربي», «قلب» / «قلبي»: the "my" at the end comes and goes when a title is said, and when it is heard
    if (a.strip_suffix('ي') == Some(b) || b.strip_suffix('ي') == Some(a)) && la.min(lb) >= 2 {
        return 0.8;
    }
    // «لهم» for «الهم»: the article's alef swallowed, as Soniox wrote it (26 Nov)
    if (b.strip_prefix('ا') == Some(a) || a.strip_prefix('ا') == Some(b))
        && (if la > lb { a } else { b }).starts_with("ال")
        && la.min(lb) >= 3
    {
        return 0.8;
    }
    let (x, y) = (skel(a), skel(b));
    if jlen(&x) < 3 || jlen(&y) < 3 {
        return 0.0;
    }
    if x == y {
        return 0.8;
    }
    if lev1(&x, &y) { 0.6 } else { 0.0 }
}

/// How many letters must change for a to become the beginning of b (b may go on after it). UTF-16 code units, as the JS.
pub(crate) fn prefix_dist(a: &[u16], b: &[u16]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev.into_iter().min().unwrap_or(0)
}
pub(crate) fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Lines up a title phrase p with spoken words w (in order, gaps allowed), scoring each word with tok_sim. Two title words
/// the speech engine wrote as one ("لايكون" for «لا يكون») or one title word it split in two still count.
/// Returns (score, number of spoken words used).
pub fn align<P: AsRef<str>, W: AsRef<str>>(p: &[P], w: &[W]) -> (f64, usize) {
    let (n, l) = (p.len(), w.len());
    const GAP: f64 = 0.25; // each extra spoken word inside the title costs a little
    let mut dp = vec![vec![0f64; l + 1]; n + 1];
    let wpair: Vec<String> = (0..l).map(|j| if j >= 1 { format!("{}{}", w[j - 1].as_ref(), w[j].as_ref()) } else { String::new() }).collect();
    for i in 1..=n {
        let ppair = if i >= 2 { format!("{}{}", p[i - 2].as_ref(), p[i - 1].as_ref()) } else { String::new() };
        for j in 1..=l {
            let mut v = dp[i - 1][j]
                .max(dp[i][j - 1] - if i < n { GAP } else { 0.0 })
                .max(dp[i - 1][j - 1] + tok_sim(p[i - 1].as_ref(), w[j - 1].as_ref()));
            if i >= 2 {
                let x = tok_sim(&ppair, w[j - 1].as_ref());
                if x != 0.0 {
                    v = v.max(dp[i - 2][j - 1] + 2.0 * x);
                }
            }
            if j >= 2 {
                let x = tok_sim(p[i - 1].as_ref(), &wpair[j - 1]);
                if x != 0.0 {
                    v = v.max(dp[i - 1][j - 2] + x);
                }
            }
            dp[i][j] = v;
        }
    }
    let best = dp[n][l];
    let mut used = l;
    while used > 0 && dp[n][used - 1] >= best - 1e-9 {
        used -= 1;
    }
    (best, used)
}

pub fn is_cue(w: &str) -> bool {
    if VIDEO_CUES.contains(w) || VIDEO_CUES.contains(strip_al(w)) {
        return true;
    }
    let s = skel(w);
    CUE_SKELS.contains(&s) || (jlen(w) >= 5 && all_ar(w) && s.contains("رنم") && CUE_LONG.iter().any(|k| lev1(&s, k)))
}

/// `w.replace(/^[وف](?=...)/, '')`
pub(crate) fn bare(w: &str) -> &str {
    match w.chars().next() {
        Some(c @ ('و' | 'ف')) if dots(&w[c.len_utf8()..], 3) => &w[c.len_utf8()..],
        _ => w,
    }
}
/// `w.replace(/^و(?=..)/, '')` (n = 2) / `(?=...)` (n = 3)
fn un_wa(w: &str, n: usize) -> &str {
    match w.strip_prefix('و') {
        Some(r) if dots(r, n) => r,
        _ => w,
    }
}
/// `k.replace(/^[بفل](?=...)/, '')`
pub(crate) fn un_bfl(k: &str) -> &str {
    match k.chars().next() {
        Some(c @ ('ب' | 'ف' | 'ل')) if dots(&k[c.len_utf8()..], 3) => &k[c.len_utf8()..],
        _ => k,
    }
}

pub fn is_we_sing(w: &str) -> bool {
    let k = bare(w);
    WE_SING.contains(k)
        || (jlen(k) >= 4 && all_ar(k) && !(k.starts_with("ال") || k.starts_with("لل")) && WE_SING_SKELS.contains(&skel(k)))
}
pub fn is_hymn_noun(w: &str) -> bool {
    let k = strip_al(w);
    let k2 = un_bfl(k);
    // («ترنيمت على ضرب الأوتار»: the ة said as ت before the name that follows it, and written so)
    let k3 = if all_ar(k2) && k2.chars().count() >= 5 && k2.ends_with('ت') {
        format!("{}ه", &k2[..k2.len() - 'ت'.len_utf8()])
    } else {
        String::new()
    };
    SING_NOUN.contains(k)
        || SING_NOUN.contains(k2)
        || (!k3.is_empty() && SING_NOUN.contains(k3.as_str()))
        || (all_ar(k) && k.chars().count() >= 5 && (skel(k) == *HYMN_SKEL || skel(k2) == *HYMN_SKEL)) // ("ترنيمي" for «ترنيمة»)
}
pub fn is_misheard_hymn(w: &str) -> bool {
    HYMN_MISHEARD.contains(w) || HYMN_MISHEARD.contains(un_wa(w, 3))
}
pub fn is_connect(w: &str) -> bool {
    CONNECT.contains(w) || CONNECT.contains(strip_al(w))
}
pub fn is_after_cue(w: &str) -> bool {
    AFTER_CUE.contains(w) || AFTER_CUE.contains(un_wa(w, 2))
}
/// «مرنم ترنيمة», «النم ترنيمي»: «نرنم» misheard, believed only right beside the word for a hymn
pub fn near_we_sing(w: &str) -> bool {
    let k = bare(w);
    let n = jlen(k);
    if !((3..=6).contains(&n) && all_ar(k)) {
        return false;
    }
    let s = skel(k);
    WE_SING_SKELS.iter().any(|x| lev1(&s, x))
}
/// `/^(ا{2,}|ا+م+|ام+|ه+م+)$/`: «آآ», «امم», «همم» said while thinking
pub(crate) fn is_hmm(w: &str) -> bool {
    let c: Vec<char> = w.chars().collect();
    let Some(&lead) = c.first() else { return false };
    if lead != 'ا' && lead != 'ه' {
        return false;
    }
    let a = c.iter().take_while(|&&x| x == lead).count();
    let rest = &c[a..];
    if rest.is_empty() {
        return lead == 'ا' && a >= 2;
    }
    rest.iter().all(|&x| x == 'م')
}

/// «الترنيمة اللي جاية»: the one that comes next (i: the word «جاية»)
pub(crate) fn is_next_one<S: AsRef<str>>(words: &[S], i: usize) -> bool {
    match at(words, i as isize) {
        "الجايه" | "القادمه" | "التاليه" => true,
        "جايه" => matches!(at(words, i as isize - 1), "اللي" | "الي"),
        _ => false,
    }
}
/// … to whom they are said, between the verb and them: «بتقول له», «هنقول للرب»
pub(crate) fn is_said_to(w: &str) -> bool {
    matches!(w, "له" | "لها" | "لك" | "ليك" | "ليه" | "لنا" | "لينا" | "للرب" | "لربنا" | "للمسيح" | "فيها" | "كده" | "كدا")
}
/// Where the words of a hymn begin after a verb that says them, and to whom, in the eight words from words[from]: «الترنيمة
/// اللي جاية بتقول له | تمر السنين» (19 Dec 2026 at church: it had no card). None: no such verb
pub(crate) fn said_from<S: AsRef<str>>(words: &[S], from: usize) -> Option<usize> {
    const SAYS: &[&str] = &[
        "بتقول", "تقول", "بيقول", "يقول", "بيقولوا", "يقولوا", "بتقولوا", "تقولوا", "نقول", "بنقول", "هنقول", "نقولوا", "بيقولو", "كلماتها", "كلامها", "اولها",
    ];
    let end = words.len().min(from + 8);
    let i = (from..end).find(|&i| SAYS.contains(&un_wa(words[i].as_ref(), 3)))?;
    Some((i + 1..words.len()).find(|&k| !is_said_to(words[k].as_ref()) && !is_hmm(words[k].as_ref())).unwrap_or(words.len()))
}

/// What announces the title that starts at words[s]? "invite": we are about to sing or hear it. "cue": a word for a hymn
/// or for singing is there, but not that. None: nothing. Looks back over the connecting words and up to two others.
pub fn herald<S: AsRef<str>>(words: &[S], s: usize) -> Option<&'static str> {
    let mut others = 0;
    let (mut i, mut n) = (s as isize - 1, 0);
    while i >= 0 && n < 10 {
        let w = words[i as usize].as_ref();
        if is_we_sing(w) {
            return Some(if TO_GOD.contains(at(words, i + 1)) { "cue" } else { "invite" });
        }
        if is_hymn_noun(w) {
            // "we" somewhere in the words before it («وخلينا نيجي كلنا كده بانكسار قدام الرب ونرنم مع بعض الترنيمة …»: the
            // «ونرنم» is often misheard, the «خلينا» ten words back is not), or «مع بعض» right before it
            if strip_al(w) != "ترانيم" && at(words, i - 2) == "مع" && matches!(at(words, i - 1), "بعض" | "بعضنا") {
                return Some("invite");
            }
            let (mut j, mut m) = (i - 1, 0);
            while j >= 0 && m < 11 {
                let x = words[j as usize].as_ref();
                if (is_we_sing(x) && !TO_GOD.contains(at(words, j + 1)))
                    || WE_OTHER.contains(bare(x))
                    || WE_OTHER.contains(x)
                    || (m < 2 && near_we_sing(x))
                {
                    return Some("invite");
                }
                j -= 1;
                m += 1;
            }
            return Some("cue");
        }
        if is_cue(w) {
            return Some("cue");
        }
        if !is_connect(w) {
            others += 1;
            if others > 2 {
                return None;
            }
        }
        i -= 1;
        n += 1;
    }
    None
}

/// A hymn is named or announced in these words («ترنيمة …», «نرنم …»): words of a verse in them are the hymn's name
/// («ترنيمة باركي يا نفسي الرب» is not Psalm 104:35 said, 26 Nov), so they do not go up as the verse while being said.
pub fn says_hymn(text: &str) -> bool {
    split_ya(&words_of(text)).iter().any(|w| is_hymn_noun(w) || is_we_sing(w))
}

/// A hymn asked for («ترنيمة …», «هنرنم …») in this sentence, or at the end of the one before (prev): the words after it as
/// they are, for the songs' titles (SongLines.named). SongIndex.process passes over a word for a hymn after the
/// announcement, and so missed a name that begins with one (5 Dec: «هنرنم ترنيمة.» then «تسبيح للرب هيعلى.», for «تسبيح
/// للرب يعلا»). -> { kind, heard, words, … } as SongIndex.process gives, with no videos; or None. (prev: "" for none)
pub fn hymn_asked(prev: &str, text: &str) -> Option<HymnHit> {
    let pw = split_ya(&words_of(prev));
    let mut words: Vec<String> = pw[pw.len().saturating_sub(3)..].to_vec();
    let from = words.len();
    words.extend(split_ya(&words_of(text)));
    for c in (0..words.len()).rev() {
        let k = un_bfl(strip_al(&words[c]));
        if !(skel(k) == *HYMN_SKEL || k == "ترنيمتنا" || is_we_sing(&words[c])) {
            continue; // (not «تسبيح»: it may be the name)
        }
        let mut q0 = c + 1;
        while q0 < words.len() && (is_hmm(&words[q0]) || skel(strip_al(&words[q0])) == *HYMN_SKEL) {
            q0 += 1;
        }
        let q: Vec<String> = words[q0..(q0 + 10).min(words.len())].to_vec();
        if q0 < from || q.len() < 2 {
            return None; // (its name all in the sentence before, or not said yet)
        }
        let kind = if herald(&words, q0) == Some("invite") { "invite" } else { "cue" };
        return Some(HymnHit {
            kind,
            heard: q[..q.len().min(5)].join(" "),
            matches: Vec::new(),
            close: false,
            named: true,
            titled: true,
            strong: true,
            repeat: false,
            words: q,
        });
    }
    None
}

/// … or the title comes first: «أجمل من كل الناس. آمين، تعالوا نقف ونرنم الترنيمة دي»
pub fn herald_after<S: AsRef<str>>(words: &[S], e: usize) -> Option<&'static str> {
    let mut we = false;
    let (mut i, mut n) = (e, 0);
    while i < words.len() && n < 8 {
        let w = words[i].as_ref();
        if is_we_sing(w) || WE_OTHER.contains(bare(w)) {
            we = true;
        }
        if we && is_hymn_noun(w) && matches!(at(words, i as isize + 1), "دي" | "ديه" | "ده" | "هذه") {
            return Some("invite");
        }
        i += 1;
        n += 1;
    }
    None
}

/// `normalize(text).split(' ').filter(Boolean)` (for the tests and the console)
pub fn words_of_text(text: &str) -> Vec<String> {
    words_of(text)
}

// ---- names with less to announce them, or none (24 Dec 2026 at church, the user: "there were a few times we tried getting
// a song and it did not understand it")

/// «نقول», «ونقول», «هنقول»: what follows may be a hymn's name («تعالوا نقول نعيد لك نحتفل بك»)
fn is_we_say(w: &str) -> bool {
    matches!(bare(w), "نقول" | "بنقول" | "هنقول" | "حنقول" | "نقولوا")
}
/// Are these words of a title enough to know it by, with no word for a hymn before them? Three or more, or the two that are
/// all of it and all that was said (`whole`), and two that are the song's own.
pub(crate) fn plain_name(said: &[String], whole: bool) -> bool {
    let own = said.iter().filter(|w| jlen(w) >= 3 && !TITLE_COMMON.contains(w.as_str()) && !TITLE_COMMON.contains(strip_al(w))).count();
    (said.len() >= 3 || (whole && said.len() == 2)) && own >= 2 && said.iter().map(|w| jlen(w)).sum::<usize>() >= 8
}
/// The words that may be a hymn's name although no word for a hymn is there: those after «نقول …» (true), and a short
/// sentence of its own (false: «في الليل الساكت والضلمة»)
pub fn names_in(text: &str) -> Vec<(bool, Vec<String>)> {
    let words = split_ya(&words_of(text));
    let greeting = |q: &[String]| at(q, 0) == "كل" && at(q, 1) == "سنه"; // («كل سنة وأنت طيب», the name of songs as well)
    let mut out = Vec::new();
    for i in 0..words.len() {
        if is_we_say(&words[i]) {
            let q: Vec<String> = words[i + 1..].iter().skip_while(|w| is_said_to(w) || is_hmm(w) || is_after_cue(w)).take(10).cloned().collect();
            if q.len() >= 2 && !greeting(&q) {
                out.push((true, q));
            }
        }
    }
    let own: Vec<String> = words.iter().skip_while(|w| is_hmm(w) || matches!(w.as_str(), "يعني" | "طب" | "طيب" | "اه")).cloned().collect();
    if (3..=8).contains(&own.len()) && !greeting(&own) {
        out.push((false, own));
    }
    out
}
/// Do the words from q0 on look like a name said after the word for a hymn at `cu`? Asked when no song has them: a real
/// announcement of a song that is not here keeps its card (YouTube is asked); talk has none. («من خلال الترنيمة لكن خلي الرب
/// …», «نعلي أصواتنا بالترنيم يعني مش مش المرنم بس», «تسبيحنا بنرفع ذبيحة للرب», «هنرنم ترنيمة ختامية ولا؟», all 24 Dec 2026.)
pub(crate) fn is_name_like(words: &[String], from: usize, cu: usize, q0: usize) -> bool {
    let k = un_bfl(strip_al(&words[cu]));
    // («تسبيح», «الترنيم», «فيديو»: praise, singing, a video, of no song in particular)
    let one = matches!(k, "ترنيمه" | "ترنيمتنا" | "ترنيمتي" | "ترنيمت" | "اغنيه" | "song" | "hymn") || is_we_sing(&words[cu]) || is_misheard_hymn(&words[cu]);
    // announced; or named with no more said than its name: «ترنيمة على حس حبك الأبدي.»
    one && !is_talk(&words[q0]) && (herald(words, q0) == Some("invite") || (cu < from + 3 && words.len() - q0 <= 7))
}
/// a word that goes on with the talk, after a word for a hymn, more likely than it begins a hymn's name
pub fn is_talk(w: &str) -> bool {
    const TALK: &[&str] = &[
        "لكن", "بس", "يعني", "ولا", "او", "ام", "عشان", "علشان", "لان", "لانه", "لانك", "لاننا", "اللي", "وقت", "رغم", "بعد", "قبل", "كل", "ختاميه", "ختامي", "جديده",
        "حلوه", "جميله", "رايعه", "الرايع", "الرايعه", "تانيه", "ثانيه", "اخيره", "الاخيره", "واحده", "سريع", "سريعه", "خلاص", "طبعا", "ايه", "فين", "مين",
    ];
    TALK.contains(&w) || (w.starts_with('و') && jlen(w) > 4)
}
