//! Set prayers and formulas (engine.js 1391-1492; Settings -> Set prayers; kept in data/phrases.json). Words said in
//! every service are not a quotation: «باسم الآب والابن والروح القدس» is not Matthew 28:19, and the Lord's Prayer is not
//! Luke 11:2.
//!   ignore -> the phrase's words are left out when quotes are looked for
//!   card   -> a card for the phrase's verse, never on the screen by itself
//!   show   -> a card for the phrase's passage, on the screen like a clear quote (a church may want that for a prayer)
//! A phrase is known by its first five words (little words like «في» / "of" not counted), small spelling slips allowed
//! ("اروح القدس", "الروح القدوس"): all five, or four of them when the phrase then goes on as written.

use crate::words::{AlignOpts, align_words, en_tokens, soft};
use aca_text::util::dots;
use aca_text::{Bible, Passage, parse_query, qtokens};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

pub const LORDS_PRAYER: &str = "أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك لتكن مشيئتك كما في السماء كذلك على الأرض خبزنا كفافنا أعطنا اليوم \
واغفر لنا ذنوبنا كما نغفر نحن أيضا للمذنبين إلينا ولا تدخلنا في تجربة لكن نجنا من الشرير لأن لك الملك والقوة والمجد إلى الأبد آمين";
/// (as it was built in until 3.4.3, on the screen by itself: a list saved with it unchanged gets the one above instead)
pub const LORDS_PRAYER_BEFORE: &str = "أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك لتكن مشيئتك";

/// One phrase as Settings keeps it: { text, action: ignore | card | show, ref, off }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseDef {
    pub text: String,
    pub action: String,
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// `DEFAULT_PHRASES`
pub fn default_phrases() -> Vec<PhraseDef> {
    let p = |text: &str, action: &str, r: Option<&str>| PhraseDef { text: text.to_string(), action: action.to_string(), reference: r.map(str::to_string), off: false };
    vec![
        p("باسم الآب والابن والروح القدس الإله الواحد آمين", "ignore", None),
        p("المجد للآب والابن والروح القدس الآن وكل أوان وإلى دهر الداهرين آمين", "ignore", None),
        p("in the name of the Father and of the Son and of the Holy Spirit", "ignore", None),
        p("glory be to the Father and to the Son and to the Holy Spirit", "ignore", None),
        // (with the words said here too, «محبة الله الآب، شركة وعطية وموهبة الروح القدس تكون …»: without them the rest of
        // the blessing was left to be looked for as a quote, 5 Dec at church, and «وموهبة الروح القدس» is Hebrews 2:4's)
        p("نعمة ربنا يسوع المسيح ومحبة الله الآب وشركة وعطية وموهبة الروح القدس تكون مع جميعكم", "card", Some("2 Corinthians 13:14")),
        // the blessing's end as it is said here (5 Dec at church: «… تكون معكم وتدوم فيكم من الآن وإلى أباد الدهور وكل شعب
        // الرب قال آمين» made a card for Psalm 106:48, «… ويقول كل الشعب آمين», that only Hold kept off the screen)
        p("تكون معكم وتدوم فيكم من الآن وإلى أبد الدهور وكل شعب الرب قال آمين", "ignore", None),
        // The Lord's Prayer: a card for its passage, never on the screen by itself (29 Nov: "don't show it on the screen
        // because this can be distracting"). All of it, so that none of its words are taken for a quote of Matthew 6 while
        // it is being prayed (on 28 Nov «كما في السماء كذلك على الأرض» put 6:10 up, after the first words that were here).
        p(LORDS_PRAYER, "card", Some("Matthew 6:9-13")),
        p("قدوس قدوس قدوس رب الجنود مجده ملء كل الأرض", "card", Some("Isaiah 6:3")),
    ]
}
/// `DEFAULT_PHRASES` as the JSON list Settings keeps
pub fn default_phrases_json() -> Value {
    serde_json::to_value(default_phrases()).unwrap_or_else(|_| json!([]))
}

const PHRASE_STOP: &[&str] = &["من", "في", "علي", "الي", "عن", "مع", "ما", "لا", "يا", "و", "ان", "او", "the", "of", "and", "in", "to", "a", "an",
    "be", "is", "for", "with", "by", "at", "on", "as"];

/// A phrase as the scan knows it
#[derive(Debug, Clone, PartialEq)]
pub struct PhraseItem {
    pub en: bool,
    pub head: Vec<String>,
    pub tail: Vec<String>,
    pub all: Vec<String>,
    /// word -> its places in `all` (not the first)
    pub at: HashMap<String, Vec<usize>>,
    pub need: usize,
    /// "ignore" | "card" | "show"
    pub action: String,
    pub reference: Option<Passage>,
    pub text: String,
}

/// a phrase begun a moment ago and not said to its end ({ it, done: how much of its rest was said })
#[derive(Debug, Clone)]
pub struct PhraseOn {
    pub it: Arc<PhraseItem>,
    pub done: usize,
}

/// What `scan` gives: keep (one true/false per word), hits (the phrases found), cont (a phrase that may go on in the next
/// words)
#[derive(Debug, Clone, Default)]
pub struct Scan {
    pub keep: Vec<bool>,
    pub hits: Vec<Arc<PhraseItem>>,
    pub cont: Option<PhraseOn>,
}

#[derive(Debug, Clone, Default)]
pub struct Phrases {
    pub items: Vec<Arc<PhraseItem>>,
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A `ref` given as an object ({book, chapter, verse, verseEnd}), as a list saved by hand may have it. (Only numbers are
/// taken: the JS would take anything there.)
fn ref_object(v: &Value) -> Option<Passage> {
    let n = |k: &str| v.get(k).and_then(Value::as_f64).filter(|x| x.fract() == 0.0).map(|x| x as i64);
    let book = n("book").filter(|b| (1..=66).contains(b))? as u8;
    Some(Passage { book, chapter: n("chapter"), verse: n("verse"), verse_end: n("verseEnd") })
}

impl Phrases {
    /// `new Phrases(list, bible)`: the list as Settings keeps it (JSON); phrases turned off, without text or with fewer
    /// than three words that count are left out, and a card or show phrase whose passage is not in this Bible.
    pub fn new(list: &Value, bible: Option<&Bible>) -> Phrases {
        let mut items = Vec::new();
        for p in list.as_array().map(Vec::as_slice).unwrap_or(&[]) {
            if !p.is_object() || truthy(p.get("off")) {
                continue;
            }
            let Some(text) = p.get("text").and_then(Value::as_str) else { continue };
            let en = !text.chars().any(|c| ('\u{600}'..='\u{6FF}').contains(&c));
            let toks: Vec<String> = Self::content(&if en { en_tokens(text) } else { qtokens(text) }, en).into_iter().map(|x| x.0).collect();
            if toks.len() < 3 {
                continue;
            }
            let action = match p.get("action").and_then(Value::as_str) {
                Some(a @ ("show" | "card")) => a.to_string(),
                _ => "ignore".to_string(),
            };
            let mut reference = None;
            if action != "ignore" {
                let r = match p.get("ref") {
                    Some(Value::String(s)) => parse_query(s, bible),
                    Some(o @ Value::Object(_)) => ref_object(o),
                    _ => None,
                };
                let Some(r) = r else { continue };
                if r.verse.is_none() || bible.is_some_and(|b| !b.valid(r.book as i64, r.chapter, r.verse)) {
                    continue;
                }
                reference = Some(r);
            }
            let head: Vec<String> = toks.iter().take(5).cloned().collect();
            let mut at: HashMap<String, Vec<usize>> = HashMap::new();
            for (k, t) in toks.iter().enumerate() {
                if k != 0 {
                    at.entry(t.clone()).or_default().push(k);
                }
            }
            let need = 3.max(head.len() as i64 - 1) as usize;
            items.push(Arc::new(PhraseItem {
                en,
                tail: toks[head.len()..].to_vec(),
                head,
                all: toks,
                at,
                need,
                action,
                reference,
                text: text.to_string(),
            }));
        }
        Phrases { items }
    }
    /// the words that count, each with its place in the list it came from
    fn content<S: AsRef<str>>(words: &[S], en: bool) -> Vec<(String, usize)> {
        let mut out = Vec::new();
        for (i, w) in words.iter().enumerate() {
            let w = w.as_ref();
            if PHRASE_STOP.contains(&w) {
                continue;
            }
            let k = if en {
                w.to_string()
            } else {
                // w.replace(/^[وف](?=.{3})/, '')
                let w2 = match w.chars().next() {
                    Some(c @ ('و' | 'ف')) if dots(&w[c.len_utf8()..], 3) => &w[c.len_utf8()..],
                    _ => w,
                };
                soft(w2)
            };
            if !k.is_empty() {
                out.push((k, i));
            }
        }
        out
    }
    /// words: what was just said (qtokens, or enTokens for English). on: a phrase begun a moment ago and not said to its
    /// end; from: where the words just said begin in `words`.
    pub fn scan<S: AsRef<str>>(&self, words: &[S], en: bool, on: Option<&PhraseOn>, from: usize) -> Scan {
        let mut keep = vec![true; words.len()];
        let mut hits: Vec<Arc<PhraseItem>> = Vec::new();
        let mut cont: Option<PhraseOn> = None;
        if !self.items.iter().any(|it| it.en == en) {
            return Scan { keep, hits, cont };
        }
        let c = Self::content(words, en);
        let cw: Vec<&str> = c.iter().map(|x| x.0.as_str()).collect();
        let one = |_: &str| 1.0;
        let plain = AlignOpts::default();
        let dense = |n: i64, w0: i64, w1: i64| n as f64 / (w1 - w0 + 1) as f64;
        // A phrase begun a moment ago goes on in these words: the rest of it is not a quote either. (A prayer said together
        // pauses at every line, and Soniox and the model on this PC end a sentence there: «خبزنا كفافنا …» is then a
        // sentence of its own after «أبانا الذي في السماوات …», and alone it is Matthew 6:11.)
        if let Some(on) = on {
            if on.it.en == en && on.done < on.it.tail.len() {
                let f = c.iter().position(|x| x.1 >= from);
                let rest = &on.it.tail[on.done..];
                if let Some(f) = f {
                    let e = (f + rest.len() + 2).min(c.len());
                    let b = align_words(&cw[f..e], rest, &one, 0, None, &plain);
                    if b.n >= 2.min(rest.len() as i64) && b.w0 <= 1 && dense(b.n, b.w0, b.w1) >= 0.6 {
                        for k in c[f].1..=c[f + b.w1 as usize].1 {
                            keep[k] = false;
                        }
                        cont = Some(PhraseOn { it: on.it.clone(), done: on.done + b.v1 as usize + 1 });
                    }
                }
            }
        }
        for it in &self.items {
            if it.en != en {
                continue;
            }
            let mut p = 0;
            while p + it.need <= c.len() {
                if !keep[c[p].1] {
                    p += 1;
                    continue;
                }
                let e = (p + it.head.len() + 2).min(c.len());
                let a = align_words(&cw[p..e], &it.head, &one, 0, None, &plain);
                if a.n < it.need as i64 || a.w0 != 0 {
                    p += 1;
                    continue;
                }
                let (mut last, mut more, mut reach) = (p + a.w1 as usize, 0i64, 0usize);
                if !it.tail.is_empty() {
                    // the rest of the phrase, as far as it was said
                    let (s, e) = ((last + 1).min(c.len()), (last + 1 + it.tail.len() + 2).min(c.len()));
                    let b = align_words(&cw[s..e], &it.tail, &one, 0, None, &plain);
                    if b.n != 0 && b.w0 <= 1 && dense(b.n, b.w0, b.w1) >= 0.6 {
                        last += 1 + b.w1 as usize;
                        more = b.n;
                        reach = b.v1 as usize + 1;
                    }
                }
                // one of the five was missed: then the phrase must go on as written («نعمة ربنا يسوع المسيح» alone is not
                // the benediction)
                if (a.n as usize) < it.head.len() && !it.tail.is_empty() && more < 2.min(it.tail.len() as i64) {
                    p += 1;
                    continue;
                }
                for k in c[p].1..=c[last].1 {
                    keep[k] = false;
                }
                hits.push(it.clone());
                if reach < it.tail.len() {
                    cont = Some(PhraseOn { it: it.clone(), done: reach }); // (more of it may come in the next sentence)
                }
                p = last + 1;
            }
            // … or heard only from a later line on: five of its words in a row, as written, and then as much of the rest as
            // was said. (5 Dec at church the Lord's Prayer said together was heard from «خبزنا كفافنا» on, the
            // congregation's «أبانا الذي في السماوات …» lost in the voices: Matthew 6:11-13 made quote cards that only Hold
            // kept down.)
            let mut p = 0;
            while p + 5 <= c.len() {
                if !keep[c[p].1] {
                    p += 1;
                    continue;
                }
                let mut next = p + 1;
                for &st in it.at.get(&c[p].0).map(Vec::as_slice).unwrap_or(&[]) {
                    if st + 5 > it.all.len() {
                        continue;
                    }
                    let a = align_words(&cw[p..(p + 7).min(c.len())], &it.all[st..st + 5], &one, 0, None, &plain);
                    if a.n < 5 || a.w0 != 0 {
                        continue;
                    }
                    let (mut last, mut reach) = (p + a.w1 as usize, st + 5);
                    let (s, e) = ((last + 1).min(c.len()), (last + 1 + it.all.len() - reach + 2).min(c.len()));
                    if s < e && reach < it.all.len() {
                        let b = align_words(&cw[s..e], &it.all[reach..], &one, 0, None, &plain);
                        if b.n != 0 && b.w0 <= 1 && dense(b.n, b.w0, b.w1) >= 0.6 {
                            last += 1 + b.w1 as usize;
                            reach += b.v1 as usize + 1;
                        }
                    }
                    for k in c[p].1..=c[last].1 {
                        keep[k] = false;
                    }
                    hits.push(it.clone());
                    if reach < it.all.len() {
                        cont = Some(PhraseOn { it: it.clone(), done: reach.saturating_sub(it.head.len()) });
                    }
                    next = last + 1;
                    break;
                }
                p = next;
            }
        }
        Scan { keep, hits, cont }
    }
}
