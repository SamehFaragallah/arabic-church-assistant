//! Between the console's shapes (aca_console::model) and the rules' (aca-director, aca-quotes, aca-songs).
use aca_console::model::{Card as CCard, Song, VRef, Vid, no_rep, song_slides, truthy};
use aca_director::{Card as DCard, CardInfo, CardSource, ShowRef, Shown};
use aca_quotes::Lang;
use serde_json::{Value, json};

pub fn lang_of(l: Option<&str>) -> Option<Lang> {
    match l {
        Some("en") => Some(Lang::En),
        Some("ar") => Some(Lang::Ar),
        _ => None,
    }
}
pub fn lang_str(l: Option<Lang>) -> Option<String> {
    l.map(|l| if l == Lang::En { "en".to_string() } else { "ar".to_string() })
}

pub fn show_ref(r: &VRef) -> ShowRef {
    ShowRef { book: r.book, chapter: r.chapter, verse: r.verse, verse_end: r.verse_end, lang: lang_of(r.lang.as_deref()), from: r.from }
}
pub fn vref(s: &Shown) -> VRef {
    VRef { book: s.book, chapter: s.chapter, verse: Some(s.verse), verse_end: s.verse_end, lang: lang_str(s.lang), from: false }
}

/// a card of the rules as the console lists it (info: the Director's { partial, auto, held }; None for `found`)
pub fn console_card(c: &DCard, info: Option<&CardInfo>) -> CCard {
    // (a card of "a reading from verse N" keeps that on its reference: shown by hand, the reading is open to the chapter's end)
    let r = VRef { book: c.book, chapter: c.chapter, verse: c.verse, verse_end: c.verse_end, lang: lang_str(c.lang), from: c.from };
    CCard {
        id: 0,
        r,
        source: c.source.as_str().to_string(),
        probable: c.probable,
        label: c.label.clone(),
        label_en: c.label_en.clone(),
        time: c.time,
        also_in: c
            .also_in
            .iter()
            .flatten()
            .filter(|a| (1..=66).contains(&a.book))
            .map(|a| VRef::new(a.book as u8, a.chapter, Some(a.verse), None))
            .collect(),
        fuzzy: c.match_.as_ref().is_some_and(|m| m.fuzzy),
        auto: info.map(|i| i.auto),
        held: info.and_then(|i| i.held.clone()).filter(|h| !h.is_empty()),
        partial: info.is_some_and(|i| i.partial),
        match_info: c.match_.as_ref().and_then(|m| serde_json::to_value(m).ok()),
        shown: false,
        planned: false,
    }
}

/// a card of the console (a search, the Bible tab, the phone) as the Director notes it (only its place is read)
pub fn director_card(c: &CCard) -> DCard {
    let source = match c.source.as_str() {
        "context" => CardSource::Context,
        "quote" => CardSource::Quote,
        "phrase" => CardSource::Phrase,
        "next" => CardSource::Next,
        "prev" => CardSource::Prev,
        "read" => CardSource::Read,
        _ => CardSource::Reference,
    };
    DCard {
        id: None,
        key: None,
        source,
        book: c.r.book,
        chapter: c.r.chapter,
        verse: c.r.verse,
        verse_end: c.r.verse_end,
        label: c.label.clone(),
        label_en: c.label_en.clone(),
        text: None,
        time: c.time,
        probable: c.probable,
        from: c.r.from,
        lang: lang_of(c.r.lang.as_deref()),
        joined: false,
        card_only: false,
        phrase: None,
        again: false,
        grown: false,
        match_: None,
        also_in: None,
        undo: None,
        live: false,
    }
}

pub fn vid_json(v: &Vid) -> Value {
    json!({ "id": v.id, "title": v.title, "duration": v.duration, "channel": v.channel, "playlist": v.playlist, "lyrics": v.lyrics })
}
/// a video of the rules' answers with what our lists know of it
pub fn vid_of(v: &aca_songs::Video, ours: Option<&Vid>) -> Vid {
    match ours {
        Some(o) => o.clone(),
        None => {
            let x = Value::Object(v.extra.clone());
            Vid {
                id: v.id.clone(),
                title: v.title.clone(),
                duration: x.get("duration").and_then(Value::as_str).unwrap_or("").into(),
                channel: x.get("channel").and_then(Value::as_str).unwrap_or("").into(),
                playlist: x.get("playlist").and_then(Value::as_str).unwrap_or("").into(),
                lyrics: truthy(x.get("lyrics")),
            }
        }
    }
}
pub fn title_match_json(m: &aca_songs::TitleMatch) -> Value {
    let mut v = serde_json::to_value(&m.video).unwrap_or(Value::Null);
    if !v.is_object() {
        v = json!({ "id": m.video.id, "title": m.video.title });
    }
    json!({ "video": v, "score": m.score, "said": m.said, "whole": m.whole })
}

/// the slides of a song for the song clock (songSlides: lines, chorus, part)
pub fn clock_slides(s: &Song) -> Vec<aca_songs::Slide> {
    song_slides(s).into_iter().map(|x| aca_songs::Slide { lines: x.lines, chorus: x.chorus, part: Some(x.part as f64) }).collect()
}

/// fillSongOpt(opt, s, src): the slide heard (small), the song's name, where it is; PowerPoint starts at slide 1.
/// -> ({ id, title, author, src, at, slides, chorus, mini, sub }, chorus)
pub fn song_opt(s: &Song, src: i64) -> (Value, bool) {
    let slides = song_slides(s);
    let at = slides.iter().position(|sl| sl.src as i64 == src).unwrap_or(0);
    let sl = slides.get(at);
    let chorus = sl.is_some_and(|x| x.chorus);
    let mini: Vec<String> = sl.map(|x| x.lines.iter().map(|l| no_rep(l)).collect()).unwrap_or_default();
    let sub = if at > 0 || chorus {
        format!("Heard in {} · {} slides", if chorus { "the chorus".to_string() } else { format!("slide {}", at + 1) }, slides.len())
    } else {
        format!("From slide 1 · {} slides", slides.len())
    };
    (json!({ "id": s.id, "title": s.title, "author": s.author, "src": src, "at": at, "slides": slides.len(), "chorus": chorus, "mini": mini,
        "sub": sub }), chorus)
}

/// `heard.length > 90 ? heard.slice(0, 90) + '…' : heard` (by UTF-16 units, as the page)
pub fn clip90(heard: &str) -> String {
    let units: Vec<u16> = heard.encode_utf16().collect();
    if units.len() > 90 { format!("{}…", String::from_utf16_lossy(&units[..90])) } else { heard.to_string() }
}

/// JS `+v` (Number(v)) of a JSON value
pub fn js_num(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(v) => aca_director::types::js_number(v),
    }
}
