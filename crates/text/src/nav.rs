//! Spoken navigation: "العدد اللي بعده" / "الآية التالية" -> next, "العدد اللي قبله" -> prev.
//! Needs a verse word (عدد / آية) so ordinary "اللي بعده" in a sentence doesn't trigger it.

use crate::normalize::{S, normalize, re};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NavDir {
    Next,
    Prev,
}
/// `{dir, bare}`: bare when only "اللي بعده" / "اللي قبله" (or the one word) was said
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavDetail {
    pub dir: NavDir,
    pub bare: bool,
}
/// `{dir, at}` of detectBareNav: at is the index of the word «اللي»
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BareNav {
    pub dir: NavDir,
    pub at: usize,
}

const NAV_VERSE: &str = "[وفب]?(?:لل|ل)?(?:العدد|عدد|الايه|الاعداد|اعداد|الايات)";
// (`(?=\s|$)` of the JS is matched here instead of looked at: only where a match starts is used.)
fn nav(words: &str, en: &str) -> Regex {
    let rel = format!("(?:{S}+(?:اللي|الي|الذي|التي|اللى|لي|الل))?");
    re(&format!("(?:^|{S}){NAV_VERSE}{rel}{S}+(?:{words})(?:{S}|$)|{en}"))
}
static NAV_NEXT: LazyLock<Regex> = LazyLock::new(|| {
    nav("بعده|بعدها|بعديه|بعديها|بعد كده|بعد كدا|بعد ده|التالي|التاليه|الجاي|الجايه|اللي جاي",
        r"(?-u:\b)(next|following) verse(?-u:\b)|(?-u:\b)verse after (that|this)(?-u:\b)")
});
static NAV_PREV: LazyLock<Regex> = LazyLock::new(|| {
    nav("قبله|قبلها|قبليه|قبليها|قبل كده|قبل كدا|السابق|السابقه|فات|اللي فات|الي فات",
        r"(?-u:\b)(previous|preceding) verse(?-u:\b)|(?-u:\b)verse before (that|this)(?-u:\b)")
});
static ONE_NEXT: LazyLock<Regex> = LazyLock::new(|| re("^(?:التالي|التاليه|next|next one)$"));
static ONE_PREV: LazyLock<Regex> = LazyLock::new(|| re("^(?:السابق|السابقه|previous|previous one)$"));
static HEARD_NEXT: LazyLock<Regex> = LazyLock::new(|| {
    re("^(?:the )?next (?:verses|words?|first|birth|purse|worse|nurse)$|^nexus(?: (?:1|one|1 st|first))?$\
        |^(?:ال)?اكس بوكس$|^نكست(?: ?(?:فيرس|فرس|فيرز|بيرس))?$|^نكس ?(?:بر|فيرس|فرس|فيرز|بيرس)$|^نيكست(?: ?فيرس)?$")
});
static QUESTION: LazyLock<Regex> =
    LazyLock::new(|| re(&format!("(?:[وفب]?ال{{1,2}}[يى]|و?لل[يى]){S}+(?:بعد|قبل)(?:ه|ها|يه|يها){S}*[؟?]")));

// "اللي بعده" / "اللي قبله" on their own. Everyday speech uses them too ("اليوم اللي بعده" = the
// next day, "واللي بعده جه" = the one after him came), so they only count when they end the
// sentence or come before a reading word ("اللي بعده بيقول"), and not after an ordinary noun.
const NAV_BARE_REL: &[&str] = &["اللي", "الي", "واللي", "والي", "فاللي", "فالي", "للي", "وللي"];
const NAV_BARE_NEXT: &[&str] = &["بعده", "بعدها", "بعديه", "بعديها"];
const NAV_BARE_PREV: &[&str] = &["قبله", "قبلها", "قبليه", "قبليها"];
const NAV_READ_NOUNS: &[&str] = &["العدد", "الايه", "الاعداد", "الايات", "الكلام", "الجزء", "المقطع", "السطر", "الشاهد"];
const NAV_READ_AFTER: &[&str] = &["بيقول", "يقول", "بتقول", "تقول", "بيكمل", "كمان", "برضه", "برضو", "بقي", "ايضا", "يا", "علي", "نقراه", "نقراها"];
const NAV_NARRATIVE: &[&str] = &["جه", "جاء", "جا", "جت", "جات", "قال", "قالت", "كان", "كانت", "عمل", "عملت", "راح", "راحت", "مات", "ماتت",
    "ملك", "حكم", "دخل", "خرج", "طلع", "نزل", "اتكلم", "اتولد", "اتولدت", "جاب", "شاف", "عاش", "بقي_"];
// "لما اقول اللي بعده بيجي اللي بعده": someone is describing what the screen does, not asking for it
const NAV_COMES: &[&str] = &["بيجي", "بييجي", "ييجي", "يجي", "هييجي", "هيجي", "بيجيب", "يجيب", "هيجيب", "بيظهر", "يظهر", "هيظهر", "بيطلع", "يطلع", "هيطلع"];
// "مش في اللي بعديها": it is not in the one after it
const NAV_NOT: &[&str] = &["مش", "ومش", "مو", "ليس", "وليس"];

pub fn detect_bare_nav(text: &str) -> Option<BareNav> {
    let n = normalize(text);
    let w: Vec<&str> = n.split(' ').filter(|x| !x.is_empty()).collect();
    let g = |i: isize| -> &str { if i < 0 { "" } else { w.get(i as usize).copied().unwrap_or("") } };
    let mut res = None;
    for i in 0..w.len().saturating_sub(1) {
        if !NAV_BARE_REL.contains(&w[i]) {
            continue;
        }
        let dir = if NAV_BARE_NEXT.contains(&w[i + 1]) {
            NavDir::Next
        } else if NAV_BARE_PREV.contains(&w[i + 1]) {
            NavDir::Prev
        } else {
            continue;
        };
        let b0 = g(i as isize - 1);
        let before = match b0.chars().next() {
            Some(c @ ('و' | 'ف' | 'ب')) if b0[c.len_utf8()..].starts_with("ال") => &b0[c.len_utf8()..],
            _ => b0,
        };
        let after = g(i as isize + 2);
        if before.starts_with("ال") && !NAV_READ_NOUNS.contains(&before) {
            continue; // "(و)اليوم اللي بعده"
        }
        if NAV_COMES.contains(&b0) {
            continue; // "بيجي اللي بعده"
        }
        if NAV_NOT.contains(&b0) || NAV_NOT.contains(&g(i as isize - 2)) {
            continue; // "مش (في) اللي بعده"
        }
        if !after.is_empty() && NAV_NARRATIVE.contains(&after) {
            continue; // "واللي بعده جه"
        }
        if !after.is_empty() && !NAV_READ_AFTER.contains(&after) {
            continue; // must end the sentence or go on reading
        }
        res = Some(BareNav { dir, at: i });
    }
    res
}

pub fn detect_nav_detail(text: &str) -> Option<NavDetail> {
    let n = normalize(text);
    let mn = NAV_NEXT.find(&n).map(|m| m.start());
    let mp = NAV_PREV.find(&n).map(|m| m.start());
    if mn.is_some() || mp.is_some() {
        let dir = match (mn, mp) {
            (_, None) => NavDir::Next,
            (None, _) => NavDir::Prev,
            (Some(a), Some(b)) => if a > b { NavDir::Next } else { NavDir::Prev }, // whichever was said last
        };
        return Some(NavDetail { dir, bare: false });
    }
    // the one word, and nothing else: "Next." / «التالي» ("Next verse." after an Arabic verse is often written «التالي»)
    if ONE_NEXT.is_match(&n) {
        return Some(NavDetail { dir: NavDir::Next, bare: true });
    }
    if ONE_PREV.is_match(&n) {
        return Some(NavDetail { dir: NavDir::Prev, bare: true });
    }
    // what Google writes for "next verse" when it mishears it, as all that was said: "next word", "Nexus 1", «اكس بوكس», «نكسبر»
    if HEARD_NEXT.is_match(&n) {
        return Some(NavDetail { dir: NavDir::Next, bare: true });
    }
    let b = detect_bare_nav(text)?;
    // «واللي بعدها؟» as a question is asked of the people listening (what comes next in a list, who reads on), not of
    // the screen; a reading that goes on is followed anyway
    if QUESTION.is_match(text) {
        return None;
    }
    Some(NavDetail { dir: b.dir, bare: true })
}

pub fn detect_nav(text: &str) -> Option<NavDir> {
    detect_nav_detail(text).map(|d| d.dir)
}
