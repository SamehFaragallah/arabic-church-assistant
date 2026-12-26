//! Work the page did in the background (its awaits): the quote indexes, the set prayers, the English translations,
//! the video database's own index for hearing hymns announced, YouTube's videos for a hymn. Each runs on a thread of its
//! own; what it gives is taken in at the brain's next call (every call looks; the console calls `tick` every 250 ms).
use crate::source::{Source, uri_component};
use aca_console::model::truthy;
use aca_quotes::{FuzzyQuoteIndex, QuoteIndex, SecondLook, Tokenizer};
use aca_songs::SongIndex;
use aca_text::Bible;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

/// whose YouTube videos were asked for: a hymn card (its key and the search's number), or a song card (its song)
#[derive(Debug, Clone, PartialEq)]
pub enum Yt {
    Hymn { key: String, seq: u32 },
    Song { id: i64 },
}

pub enum Loaded {
    Quotes { era: u64, qi: Arc<QuoteIndex>, second: Option<Arc<SecondLook>> },
    Phrases { era: u64, list: Value },
    English { era: u64, qe: Arc<QuoteIndex>, fe: Arc<FuzzyQuoteIndex>, kept: Vec<Arc<Bible>>, asked: usize },
    Db { era: u64, idx: Box<SongIndex> },
    YouTube { to: Yt, res: Result<Vec<Value>, String> },
    /// (a job that panicked: nothing to take in)
    Failed,
}

/// the built-in translations, in the order they go into the index (BUILT_IN_EN)
pub const BUILT_IN_EN: [&str; 4] = ["kjv", "bsb", "web", "asv"];

/// qi.build(bible): the Arabic quote index; and the second look's
pub fn quotes(era: u64, ar: Arc<Bible>) -> Loaded {
    let mut qi = QuoteIndex::new(Tokenizer::Arabic);
    qi.build(&[&ar]);
    Loaded::Quotes { era, qi: Arc::new(qi), second: Some(Arc::new(SecondLook::new(&ar))) }
}

/// loadPhrases(): GET /api/phrases -> .phrases (nothing on a failure)
pub fn phrases(era: u64, src: Arc<dyn Source>) -> Loaded {
    match src.get("/api/phrases") {
        Ok(v) => Loaded::Phrases { era, list: v.get("phrases").cloned().unwrap_or(Value::Null) },
        Err(_) => Loaded::Phrases { era, list: Value::Null },
    }
}

/// loadEnglish (app.js 129-148): every built-in translation this PC has (the KJV in any case) into one English quote
/// index, and the tolerant one over the same verses
pub fn english(era: u64, src: Option<Arc<dyn Source>>, given: Option<Vec<Arc<Bible>>>) -> Loaded {
    let (kept, asked) = match given {
        Some(b) => {
            let n = b.len();
            (b, n.max(BUILT_IN_EN.len()))
        }
        None => {
            let have = src.as_ref().and_then(|s| s.get("/api/status").ok()).and_then(|v| v.get("english").cloned()).unwrap_or(json!({}));
            let versions: Vec<&str> = BUILT_IN_EN.iter().copied().filter(|v| truthy(have.get(*v)) || *v == "kjv").collect();
            let mut kept = Vec::new();
            for v in &versions {
                let Some(s) = src.as_ref() else { break };
                if let Ok(b) = s.get_bytes(&format!("/api/bible/en?v={v}")) {
                    if let Ok(b) = Bible::from_json(&String::from_utf8_lossy(&b)) {
                        kept.push(Arc::new(b));
                    }
                }
            }
            (kept, versions.len())
        }
    };
    let mut qe = QuoteIndex::new(Tokenizer::English);
    for b in &kept {
        qe.add_bible(b);
    }
    qe.set_ready(true);
    let mut fe = FuzzyQuoteIndex::new(Tokenizer::English);
    let mut list = Vec::new();
    for b in &kept {
        for bk in 1..=66 {
            for c in 1..=b.chapter_count(bk) {
                for v in 1..=b.verse_count(bk, c) {
                    list.push((bk, c, v, b.verse(bk, c, v).unwrap_or("")));
                }
            }
        }
    }
    fe.build_from(list);
    Loaded::English { era, qe: Arc::new(qe), fe: Arc::new(fe), kept, asked }
}

/// the video database's titles, indexed again for SongIndex.process (it keeps the sentences before)
pub fn db(era: u64, videos: Vec<aca_songs::Video>) -> Loaded {
    Loaded::Db { era, idx: Box::new(SongIndex::new(videos)) }
}

/// lyricsVideos(name) (app.js 622-626): YouTube's videos with the words and music, for the name and «كلمه ولحن», then
/// for the name alone. ours: the ids of our playlists and of the video database (isLyricsVideo)
pub fn youtube(to: Yt, src: Option<Arc<dyn Source>>, name: String, ours: Arc<HashSet<String>>) -> Loaded {
    let Some(src) = src else { return Loaded::YouTube { to, res: Err("no server".into()) } };
    let get = |q: &str| -> Result<Vec<Value>, String> {
        let r = src.get(&format!("/api/youtube/search?q={}", uri_component(q)))?;
        let list = r.get("videos").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(list
            .into_iter()
            .filter(|v| truthy(v.get("lyrics")) || v.get("id").and_then(Value::as_str).is_some_and(|id| ours.contains(id)))
            .collect())
    };
    let res = match get(&format!("{name} {}", crate::KALIMA)) {
        Ok(v) if !v.is_empty() => Ok(v),
        Ok(_) => get(&name),
        Err(e) => Err(e),
    };
    Loaded::YouTube { to, res }
}
