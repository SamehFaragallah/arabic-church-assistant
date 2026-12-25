//! The rules of speech-to-text (the old engine's `asr.py`): what the model is asked for each sentence (Arabic, English,
//! or both when an interpreter is at work) and the clean-up of its answers. The decoding itself is the model's
//! ([`Decoder`]: `model::Model`). Python's `re` on str is Unicode: `\S`, `\W` and `split()` are matched as Python has them
//! (its whitespace is Unicode's plus U+001C to U+001F; its word letters are the categories L and N).
use std::sync::LazyLock;
use std::time::Instant;

use regex::Regex;

use crate::{RATE, py_split};

/// The model's side of a sentence: lang Some("ar"), Some("en"), or None (it finds the language itself) ->
/// (text, mean log-probability).
pub trait Decoder {
    fn decode(&mut self, audio: &[f32], lang: Option<&str>, beams: usize) -> Result<(String, f64), String>;
    /// the beam for a sentence's final text (1: greedy)
    fn beams(&self) -> usize {
        1
    }
    /// seconds of work for a second of sound, smoothed
    fn speed_mut(&mut self) -> &mut f64;
}

/// Phrases speech models invent on silence, music or applause (YouTube subtitles they were trained on).
pub const HALLUCINATIONS: &[&str] = &[
    "نانسي قنقر", "اشتركوا في القناة", "اشترك في القناة", "شكرا للمشاهدة", "شكراً للمشاهدة",
    "لا تنسوا الاشتراك", "ترجمة نانسي", "thank you for watching", "thanks for watching", "please subscribe",
    "like and subscribe", "subtitles by", "amara.org",
];

/// with an interpreter: how sure the model must be of an answer for it to be kept beside the other language's
pub const BOTH_MIN: f64 = -0.30;
/// asked for Arabic, the model is this unsure or worse: it may have been English
pub const UNSURE: f64 = -0.20;

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap_or_else(|e| panic!("bad built-in pattern {p}: {e}"))
}

/// the model's own marks for silence / noise / music ("@@@فراغ", "@@@ضوضاء") and for speech it could not make out
/// ("###", "غير_واضح")
pub static NONSPEECH: LazyLock<Regex> = LazyLock::new(|| re(r"@@@[^\s\x{1C}-\x{1F}]*|#{2,}|غير[_ ]واضح"));
/// letters of a script that is neither Arabic nor Latin (Japanese, Chinese, Korean, Greek, Cyrillic…), and the accented
/// Latin letters of the other languages Transcribe 2 knows: an answer in a language nobody in church speaks
pub static OTHER_SCRIPT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)[Ͱ-ϿЀ-ӿ぀-ヿ㐀-鿿가-힯àâçéèêëîïôûùüÿñãõąćęłńóśźżđơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹäöß]")
});
static REMARK: LazyLock<Regex> = LazyLock::new(|| re(r"^[(\[（][^()\[\]]*[)\]）][.!?]?$"));
/// "(Derrick) (Michael) (M", "(Carl) I see the", "(Com, C', C'": who speaks, as the model's English training text says it.
/// Nobody was speaking English: it writes so of music and noise (24 Dec 2026, ten sentences in an evening at church)
static SPEAKER: LazyLock<Regex> = LazyLock::new(|| re(r"\([A-Za-z][A-Za-z.,'’ ]{0,24}(?:\)|$)"));
static ALNUM: LazyLock<Regex> = LazyLock::new(|| re(r"[\p{L}\p{N}]"));

fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic()
}
fn is_arabic(c: char) -> bool {
    ('\u{600}'..='\u{6FF}').contains(&c)
}

pub fn latin_share(text: &str) -> f64 {
    let lat = text.chars().filter(|&c| is_latin(c)).count();
    let ar = text.chars().filter(|&c| is_arabic(c)).count();
    lat as f64 / (lat + ar).max(1) as f64
}

/// `[\u0621-\u064A]{2,}`: the Arabic words (letters only), as findall gives them.
fn ar_words(text: &str) -> Vec<usize> {
    let mut out = vec![];
    let mut run = 0usize;
    for c in text.chars().chain(std::iter::once('\0')) {
        if ('\u{621}'..='\u{64A}').contains(&c) {
            run += 1;
        } else {
            if run >= 2 {
                out.push(run);
            }
            run = 0;
        }
    }
    out
}

/// A sentence of English and a sentence of Arabic in one text (a pastor and, straight after, his interpreter).
/// (Letters only: «فـو غـــد himself is with you» is not Arabic and English, it is English written badly.
///  And sentences: "For the Bid's, خلق Allah السماوات والأرض" changes script word by word, which is one Arabic
///  sentence written badly.)
pub fn two_languages(text: &str) -> bool {
    let ar = ar_words(text);
    let lat = text.chars().filter(|&c| is_latin(c)).count();
    if !(lat >= 12 && ar.len() >= 2 && ar.iter().sum::<usize>() >= 8) {
        return false;
    }
    let (mut runs, mut last) = (0, ' ');
    for w in py_split(text) {
        let (l, a) = (w.chars().any(is_latin), w.chars().any(is_arabic));
        if l && a {
            return false; // one word in both scripts
        }
        let k = if l { 'l' } else if a { 'a' } else { ' ' };
        if k != ' ' && k != last {
            runs += 1;
            last = k;
        }
    }
    runs <= 3
}

/// The model went round in circles: one phrase written over and over ("I'm not sure." eight times) is most of
/// the text. Such an answer is not what was said, however sure the model is of it.
pub fn looped(text: &str) -> bool {
    let w = py_split(text).len();
    w >= 8 && py_split(&clean_text(text)).len() * 2 <= w
}

/// `re.sub(r"(.)\1{3,}", r"\1", text)`: "يااااااا" -> "يا"
fn squeeze(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < cs.len() {
        let mut j = i + 1;
        while j < cs.len() && cs[j] == cs[i] && cs[i] != '\n' {
            j += 1;
        }
        if j - i >= 4 {
            out.push(cs[i]);
        } else {
            out.extend(&cs[i..j]);
        }
        i = j;
    }
    out
}

pub fn clean_text(text: &str) -> String {
    let t = NONSPEECH.replace_all(text, " ");
    let t = py_split(&t).join(" ");
    if t.is_empty() || REMARK.is_match(&t) {
        return String::new(); // "(تأتأة)", "(Where)": a remark, not speech
    }
    let t = if SPEAKER.is_match(&t) && (t.starts_with('(') || SPEAKER.find_iter(&t).count() > 1) {
        let rest = py_split(&SPEAKER.replace_all(&t, " ")).join(" ");
        if ar_words(&rest).is_empty() {
            return String::new();
        }
        rest
    } else {
        t
    };
    let low = t.to_lowercase();
    if HALLUCINATIONS.iter().any(|h| low.contains(h)) {
        return String::new();
    }
    let t = squeeze(&t);
    let words = py_split(&t);
    let mut out: Vec<&str> = vec![];
    let mut i = 0;
    while i < words.len() {
        // a phrase repeated 4+ times in a row is a loop (a whole sentence of 6+ words: 3 times)
        let mut done = false;
        for n in 1..=12usize {
            if i + n > words.len() {
                break;
            }
            let unit = &words[i..i + n];
            let mut reps = 1;
            while i + (reps + 1) * n <= words.len() && &words[i + reps * n..i + (reps + 1) * n] == unit {
                reps += 1;
            }
            if reps >= (if n < 6 { 4 } else { 3 }) {
                out.extend_from_slice(unit);
                i += reps * n;
                done = true;
                break;
            }
        }
        if !done {
            out.push(words[i]);
            i += 1;
        }
    }
    let t = out.join(" ");
    if !ALNUM.is_match(&t) {
        return String::new(); // nothing but marks
    }
    t
}

/// One sentence as kept: (text, "ar"|"en", score, seconds the model took).
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub text: String,
    pub lang: &'static str,
    pub score: f64,
    pub took: f64,
}

/// mode: "ar" (Arabic, English quotes still come out in English), "en", or "auto".
/// The model writes the language it is asked for. Asked for Arabic when English was spoken it usually writes the
/// English anyway, but sometimes a few Arabic words it is unsure of («ما قمنا به يبدو» for "What he started, he will
/// continue"). So in "auto" it is asked for English too whenever its Arabic answer is English, or unsure, and the
/// surer answer is kept.
/// both: an interpreter is at work. The pastor's English and the interpreter's Arabic then run into each other and
/// even overlap, so it is always asked for both, and when the answers are an English sentence and an Arabic one, both
/// are kept (English first: "He needs us to cooperate with him. يريدنا أن نتعاون معه"). An answer it is unsure of is
/// left out: asked for a language nobody spoke, it makes up a translation, and is unsure of it. An English answer that
/// is not what was said never replaces the Arabic one, and is never put beside it: a loop, or one with fewer than half
/// the Arabic answer's words ("What is this?" for a sound of four seconds). Nor are two sentences kept where the sound
/// is too short to hold them both (a short sentence, and the model's own translation of it).
pub fn transcribe<D: Decoder + ?Sized>(d: &mut D, audio: &[f32], mode: &str, final_: bool, both: bool) -> Result<Heard, String> {
    let t0 = Instant::now();
    let beams = if final_ { d.beams() } else { 1 };
    let mut lang: &'static str = if mode == "en" { "en" } else { "ar" };
    let n = audio.len();
    let rate = RATE as f64;
    // (since 3.4.26, from the AI model test copy) the church model learned interpreted services as they are, the
    // English and its Arabic in one answer when it is asked for no language: with an interpreter at work it is asked
    // that way first, and its answer is kept when it holds both languages (else the two answers below, as before)
    if both && n >= RATE * 2 {
        let (text, score) = d.decode(audio, None, beams)?;
        let lat = latin_share(&text);
        if !OTHER_SCRIPT.is_match(&text) && (two_languages(&text) || (0.15..=0.85).contains(&lat)) && !looped(&text) {
            let lang = if lat > 0.5 { "en" } else { "ar" };
            return Ok(Heard { text: clean_text(&text), lang, score, took: t0.elapsed().as_secs_f64() });
        }
    }
    let mut auto = mode == "auto";
    let (mut text, mut score);
    if auto && !both && n >= RATE * 4 {
        // 4 s or more: it finds the language itself (Cohere's advice for Transcribe 2; the same or better on mixed and
        // dialect speech). An answer in a language nobody in church speaks is asked again in Arabic. (Shorter sounds go
        // the Arabic model's way below: left to itself, it wrote «حاضر يا فندم» as Japanese.)
        (text, score) = d.decode(audio, None, beams)?;
        if OTHER_SCRIPT.is_match(&text) {
            (text, score) = d.decode(audio, Some("ar"), beams)?;
        }
        auto = false;
    } else {
        (text, score) = d.decode(audio, Some(lang), beams)?;
    }
    if auto && lang == "ar" && n as f64 > rate * 0.6 && (both || latin_share(&text) > 0.5 || score < UNSURE) {
        let (t2, s2) = d.decode(audio, Some("en"), beams)?;
        let (a_en, e_en) = (latin_share(&text) > 0.5, latin_share(&t2) > 0.5);
        let (a_two, e_two) = (two_languages(&text), two_languages(&t2));
        let dur = n as f64 / rate;
        let (wa, we) = (py_split(&clean_text(&text)).len(), py_split(&clean_text(&t2)).len());
        // an English answer that is not what was said: a loop, or far too little beside the Arabic answer
        let bad_e = (looped(&t2) && !looped(&text)) || (e_en && !a_en && we * 2 < wa);
        if both && (a_two || e_two) {
            if e_two && !bad_e && (!a_two || s2 >= score) {
                (text, score) = (t2, s2); // the model wrote both by itself
            }
        } else if both && e_en && !a_en {
            let keep_e = s2 >= BOTH_MIN && we >= 3 && !bad_e;
            let keep_a = score >= BOTH_MIN && wa >= 2;
            // (is there room in the sound for both sentences? about 3 English or 2.3 Arabic words a second)
            let room = dur >= 2.5 || we as f64 / 3.0 + wa as f64 / 2.3 <= dur * 1.15;
            if keep_e && keep_a && room {
                text = format!("{} {}", clean_text(&t2), clean_text(&text));
                score = if s2 < score { s2 } else { score };
            } else if keep_e && keep_a {
                if s2 > score {
                    (text, score) = (t2, s2); // one sentence, written twice: the surer answer
                }
            } else if (keep_e || s2 >= score + 0.1) && !bad_e {
                (text, score) = (t2, s2);
            }
        } else if e_en && !bad_e && ((a_en && s2 >= score - 0.02) || (!a_en && s2 >= score + 0.1)) {
            (text, score) = (t2, s2); // English: written the English way
        }
    }
    if latin_share(&text) > 0.5 {
        lang = "en";
    }
    let took = t0.elapsed().as_secs_f64();
    let per = took / (n as f64 / rate).max(0.5);
    let sp = d.speed_mut();
    *sp = if *sp != 0.0 { 0.8 * *sp + 0.2 * per } else { per };
    Ok(Heard { text: clean_text(&text), lang, score, took })
}
