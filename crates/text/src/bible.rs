//! The Bible (class `Bible`: verse lookup), labels (`refLabel`), the search box (`parseQuery`) and `isLongRef`.
//! The verses are kept in one string with offsets (a few hundred KB of offsets for the whole Bible), not a
//! string per verse.

use crate::books::BOOK_DEFS;
use crate::normalize::{VERSE_PATCHES, clean_verse, normalize, to_arabic_digits};
use crate::refs::find_refs;
use crate::tokenize::tokenize;
use crate::util::jlen;
use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug)]
pub enum BibleError {
    Json(String),
    /// "Bible data must have 66 books"
    Shape(&'static str),
}
impl fmt::Display for BibleError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            BibleError::Json(e) => write!(f, "Bible data: {e}"),
            BibleError::Shape(e) => f.write_str(e),
        }
    }
}
impl std::error::Error for BibleError {}

/// `{book, chapter, verse}` (Bible.next / Bible.prev)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersePos {
    pub book: u8,
    pub chapter: i64,
    pub verse: i64,
}

/// `{book, chapter, verse, verseEnd}`: what the search box gives (parseQuery), and what labels are made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Passage {
    pub book: u8,
    pub chapter: Option<i64>,
    pub verse: Option<i64>,
    pub verse_end: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Bible {
    text: String,
    /// start of each verse in `text`, and the end of the last
    verse_at: Vec<u32>,
    /// first verse of each chapter, and one past the last
    chapter_at: Vec<u32>,
    /// first chapter of each of the 66 books, and one past the last
    book_at: Vec<u32>,
    /// does this copy carry tashkeel? (a few verses sampled)
    pub has_tashkeel: bool,
}

#[derive(Default)]
struct Builder {
    text: String,
    verse_at: Vec<u32>,
    chapter_at: Vec<u32>,
    book_at: Vec<u32>,
    books: usize,
}
impl Builder {
    fn verse(&mut self, s: &str) {
        self.verse_at.push(self.text.len() as u32);
        self.text.push_str(&clean_verse(s));
    }
}

// Streaming the JSON straight into the compact form: [{abbrev, chapters: [[verse, ...], ...]}, ...] or
// [[[verse, ...], ...], ...] (`b.chapters || b`), the first 66 books.
struct Books<'a>(&'a mut Builder);
impl<'de> Visitor<'de> for Books<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of 66 books")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<(), A::Error> {
        while self.0.books < 66 {
            self.0.book_at.push(self.0.chapter_at.len() as u32);
            if s.next_element_seed(Book(&mut *self.0))?.is_none() {
                self.0.book_at.pop();
                break;
            }
            self.0.books += 1;
        }
        while s.next_element::<IgnoredAny>()?.is_some() {}
        Ok(())
    }
}
struct Book<'a>(&'a mut Builder);
impl<'de> DeserializeSeed<'de> for Book<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Book<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a book: {chapters: [...]} or a list of chapters")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, s: A) -> Result<(), A::Error> {
        Chapters(self.0).visit_seq(s)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<(), A::Error> {
        let mut found = false;
        while let Some(k) = m.next_key::<String>()? {
            if k == "chapters" && !found {
                m.next_value_seed(Chapters(&mut *self.0))?;
                found = true;
            } else {
                m.next_value::<IgnoredAny>()?;
            }
        }
        if found { Ok(()) } else { Err(de::Error::custom("a book without chapters")) }
    }
}
struct Chapters<'a>(&'a mut Builder);
impl<'de> DeserializeSeed<'de> for Chapters<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for Chapters<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of chapters")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<(), A::Error> {
        loop {
            self.0.chapter_at.push(self.0.verse_at.len() as u32);
            if s.next_element_seed(Chapter(&mut *self.0))?.is_none() {
                self.0.chapter_at.pop();
                return Ok(());
            }
        }
    }
}
struct Chapter<'a>(&'a mut Builder);
impl<'de> DeserializeSeed<'de> for Chapter<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for Chapter<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of verses")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<(), A::Error> {
        while let Some(VerseText(v)) = s.next_element()? {
            self.0.verse(&v);
        }
        Ok(())
    }
}
/// A verse as JS `String(s || '')` reads it (null, false and 0 are '').
struct VerseText(String);
impl<'de> Deserialize<'de> for VerseText {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = VerseText;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a verse")
            }
            fn visit_str<E>(self, s: &str) -> Result<VerseText, E> {
                Ok(VerseText(s.to_string()))
            }
            fn visit_string<E>(self, s: String) -> Result<VerseText, E> {
                Ok(VerseText(s))
            }
            fn visit_unit<E>(self) -> Result<VerseText, E> {
                Ok(VerseText(String::new()))
            }
            fn visit_none<E>(self) -> Result<VerseText, E> {
                Ok(VerseText(String::new()))
            }
            fn visit_bool<E>(self, b: bool) -> Result<VerseText, E> {
                Ok(VerseText(if b { "true".into() } else { String::new() }))
            }
            fn visit_i64<E>(self, n: i64) -> Result<VerseText, E> {
                Ok(VerseText(if n == 0 { String::new() } else { n.to_string() }))
            }
            fn visit_u64<E>(self, n: u64) -> Result<VerseText, E> {
                Ok(VerseText(if n == 0 { String::new() } else { n.to_string() }))
            }
            fn visit_f64<E>(self, n: f64) -> Result<VerseText, E> {
                Ok(VerseText(if n == 0.0 { String::new() } else { n.to_string() }))
            }
            // (an array or object as a verse: JS would write "1,2" or "[object Object]"; nothing here)
            fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<VerseText, A::Error> {
                while s.next_element::<IgnoredAny>()?.is_some() {}
                Ok(VerseText(String::new()))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<VerseText, A::Error> {
                while m.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(VerseText(String::new()))
            }
        }
        d.deserialize_any(V)
    }
}

impl Bible {
    /// `new Bible(JSON.parse(text))` from the text of a Bible file (it may start with a BOM).
    pub fn from_json(json: &str) -> Result<Bible, BibleError> {
        let json = json.strip_prefix('\u{FEFF}').unwrap_or(json);
        let mut b = Builder::default();
        let mut de = serde_json::Deserializer::from_str(json);
        de.deserialize_seq(Books(&mut b)).map_err(|e| BibleError::Json(e.to_string()))?;
        de.end().map_err(|e| BibleError::Json(e.to_string()))?;
        Self::finish(b)
    }
    /// `new Bible(raw)` from books of chapters of verses.
    pub fn from_books<S: AsRef<str>>(books: &[Vec<Vec<S>>]) -> Result<Bible, BibleError> {
        let mut b = Builder::default();
        for book in books.iter().take(66) {
            b.book_at.push(b.chapter_at.len() as u32);
            for ch in book {
                b.chapter_at.push(b.verse_at.len() as u32);
                for v in ch {
                    b.verse(v.as_ref());
                }
            }
            b.books += 1;
        }
        Self::finish(b)
    }
    fn finish(mut b: Builder) -> Result<Bible, BibleError> {
        if b.books < 66 {
            return Err(BibleError::Shape("Bible data must have 66 books"));
        }
        b.verse_at.push(b.text.len() as u32);
        b.chapter_at.push(b.verse_at.len() as u32 - 1);
        b.book_at.push(b.chapter_at.len() as u32 - 1);
        let mut bible = Bible { text: b.text, verse_at: b.verse_at, chapter_at: b.chapter_at, book_at: b.book_at, has_tashkeel: false };
        for &((bk, c, v), text) in VERSE_PATCHES {
            if bible.verse(bk as i64, c, v).is_some_and(|s| jlen(&normalize(s)) < 3) {
                bible.set_verse(bk as i64, c, v, text);
            }
        }
        // does this copy carry tashkeel? (sample a few verses)
        let sample = [bible.verse(1, 1, 1), bible.verse(43, 3, 16), bible.verse(19, 23, 1)].map(|v| v.unwrap_or("")).join(" ");
        let marks = sample.chars().filter(|c| ('\u{64B}'..='\u{652}').contains(c)).count();
        let letters = sample.chars().filter(|&c| ('\u{621}'..='\u{64A}').contains(&c) || c == '\u{671}').count().max(1);
        bible.has_tashkeel = marks as f64 / letters as f64 > 0.2;
        bible.text.shrink_to_fit();
        Ok(bible)
    }

    fn chapter_index(&self, b: i64, c: i64) -> Option<usize> {
        if !(1..=66).contains(&b) {
            return None;
        }
        let (s, e) = (self.book_at[b as usize - 1] as usize, self.book_at[b as usize] as usize);
        (c >= 1 && c as usize <= e - s).then(|| s + c as usize - 1)
    }
    fn verse_index(&self, b: i64, c: i64, v: i64) -> Option<usize> {
        let ci = self.chapter_index(b, c)?;
        let (s, e) = (self.chapter_at[ci] as usize, self.chapter_at[ci + 1] as usize);
        (v >= 1 && v as usize <= e - s).then(|| s + v as usize - 1)
    }
    pub fn chapter_count(&self, b: i64) -> i64 {
        if (1..=66).contains(&b) { (self.book_at[b as usize] - self.book_at[b as usize - 1]) as i64 } else { 0 }
    }
    pub fn verse_count(&self, b: i64, c: i64) -> i64 {
        self.chapter_index(b, c).map_or(0, |ci| (self.chapter_at[ci + 1] - self.chapter_at[ci]) as i64)
    }
    pub fn verse(&self, b: i64, c: i64, v: i64) -> Option<&str> {
        let vi = self.verse_index(b, c, v)?;
        Some(&self.text[self.verse_at[vi] as usize..self.verse_at[vi + 1] as usize])
    }
    /// Put other words in a verse (the JS tests plant verses: `bible.books[b - 1][c - 1][v - 1] = text`).
    /// false when there is no such verse.
    pub fn set_verse(&mut self, b: i64, c: i64, v: i64, text: &str) -> bool {
        let Some(vi) = self.verse_index(b, c, v) else { return false };
        let (s, e) = (self.verse_at[vi] as usize, self.verse_at[vi + 1] as usize);
        self.text.replace_range(s..e, text);
        let delta = text.len() as i64 - (e - s) as i64;
        for x in &mut self.verse_at[vi + 1..] {
            *x = (*x as i64 + delta) as u32;
        }
        true
    }
    /// `valid(b, c, v)`: the chapter exists, and the verse when one is given.
    pub fn valid(&self, b: i64, c: Option<i64>, v: Option<i64>) -> bool {
        let Some(c) = c else { return false };
        c >= 1 && c <= self.chapter_count(b) && v.is_none_or(|v| v >= 1 && v <= self.verse_count(b, c))
    }
    pub fn next(&self, b: u8, c: i64, v: i64) -> Option<VersePos> {
        if v < self.verse_count(b as i64, c) {
            return Some(VersePos { book: b, chapter: c, verse: v + 1 });
        }
        if c < self.chapter_count(b as i64) {
            return Some(VersePos { book: b, chapter: c + 1, verse: 1 });
        }
        if b < 66 {
            return Some(VersePos { book: b + 1, chapter: 1, verse: 1 });
        }
        None
    }
    pub fn prev(&self, b: u8, c: i64, v: i64) -> Option<VersePos> {
        if v > 1 {
            return Some(VersePos { book: b, chapter: c, verse: v - 1 });
        }
        if c > 1 {
            return Some(VersePos { book: b, chapter: c - 1, verse: self.verse_count(b as i64, c - 1) });
        }
        if b > 1 {
            let pc = self.chapter_count(b as i64 - 1);
            return Some(VersePos { book: b - 1, chapter: pc, verse: self.verse_count(b as i64 - 1, pc) });
        }
        None
    }
}

/// "John 3:16-18" (en) or «يوحنا ٣: ١٦-١٨» (Arabic digits unless western_digits). A psalm with a verse is «مزمور».
/// (A book outside 1-66 gives "": the JS throws.)
pub fn ref_label(r: &Passage, en: bool, western_digits: bool) -> String {
    let Some(book) = (r.book as usize).checked_sub(1).and_then(|i| BOOK_DEFS.get(i)) else { return String::new() };
    let js = |n: Option<i64>| n.map_or_else(|| "null".to_string(), |n| n.to_string()); // (`${null}`)
    let end = |d: &dyn Fn(Option<i64>) -> String| match r.verse_end {
        Some(e) if e != 0 => format!("-{}", d(Some(e))),
        _ => String::new(),
    };
    if en {
        let mut s = format!("{} {}", book.en, js(r.chapter));
        if r.verse.is_some() {
            s += &format!(":{}{}", js(r.verse), end(&js));
        }
        return s;
    }
    let d = |n: Option<i64>| if western_digits { js(n) } else { to_arabic_digits(js(n)) };
    let name = if r.book == 19 && r.verse.is_some() { "مزمور" } else { book.ar };
    let mut s = format!("{name} {}", d(r.chapter));
    if r.verse.is_some() {
        s += &format!(": {}{}", d(r.verse), end(&d));
    }
    s
}

/// Manual search box: "يوحنا 3 16", "John 3:16", "1 cor 13 4-7"
pub fn parse_query(text: &str, bible: Option<&Bible>) -> Option<Passage> {
    let r = find_refs(&tokenize(text)).into_iter().find(|r| r.book.is_some())?;
    let book = r.book?;
    if bible.is_some_and(|b| !b.valid(book as i64, r.chapter, None)) {
        return None;
    }
    let mut verse_end = r.verse_end;
    if verse_end == Some(-1) {
        verse_end = match bible {
            Some(b) if r.verse.is_some() => Some(b.verse_count(book as i64, r.chapter.unwrap_or(0))),
            _ => None,
        };
    }
    Some(Passage { book, chapter: r.chapter, verse: r.verse, verse_end })
}

/// more than 3 verses: one at a time
pub fn is_long_ref(verse: Option<i64>, verse_end: Option<i64>) -> bool {
    verse_end.is_some_and(|e| e - verse.unwrap_or(0) + 1 > 3)
}
