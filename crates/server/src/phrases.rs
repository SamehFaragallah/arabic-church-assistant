//! Listening for the words on the screen (server.js 503-567; Settings, on by default since 3.4.30; from the AI model
//! test copy, 19-20 Dec 2026): the model on this computer is told the lines likely to be said now and prefers them when
//! they are said. The lines: every slide of the song on the screen and of the one shown before it (none on the screen:
//! the last two shown in the last 2 hours), which the engine uses only while singing is heard; and the verses shown in
//! the last 10 minutes with the next five, in pieces of 12 words, always. (The test copy's measures, the v2 blend: song
//! videos 19.3 -> 7.9 % word errors with the song's lines, Bible readings 0.8 -> 0.6 %; a song's lines left on over a
//! sermon pulled its words, hence songs only while singing.)
use crate::{ShownSong, js};
use aca_text::Bible;
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// The tashkeel marks taken out (`/[\u064B-\u0652]/g`, and `\u0670` with `alef`)
pub fn strip_marks(s: &str, alef: bool) -> String {
    s.chars().filter(|&c| !(('\u{064B}'..='\u{0652}').contains(&c) || (alef && c == '\u{0670}'))).collect()
}

/// A line of a slide without its "×2" (sung twice)
pub fn without_times(s: &str) -> String {
    static TIMES: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"{S}*×[0-9]+{S}*$", S = js::S)).expect("regex"));
    js::trim(&TIMES.replace(s, "")).to_string()
}

/// The key a song's id is kept under (a number and the same digits in a string are two songs, as in a JS Map).
pub fn song_key(id: &Value) -> String {
    js::stringify(id)
}

/// `rememberSong(id, title, lines)`: the songs shown lately (the 20 newest), every line (from the console)
pub fn remember_song(songs: &mut IndexMap<String, ShownSong>, id: Option<&Value>, lines: Option<&Value>, now: u64) {
    let mut clean: Vec<String> = Vec::new();
    if let Some(Value::Array(a)) = lines {
        for l in a {
            let c = without_times(&js::string(Some(l)));
            if !c.is_empty() && !clean.contains(&c) {
                clean.push(c);
            }
        }
    }
    clean.truncate(300);
    let Some(id) = id.filter(|i| js::truthy(Some(i))) else { return };
    if clean.is_empty() {
        return;
    }
    let k = song_key(id);
    songs.shift_remove(&k);
    songs.insert(k, ShownSong { lines: clean, t: now });
    while songs.len() > 20 {
        songs.shift_remove_index(0);
    }
}

/// `versePieces(sc)`: the verses on the screen and the five after them (from the Arabic Bible the phone's picker
/// reads), in pieces of 12 words
pub fn verse_pieces(sc: &Value, listen_lang: &str, bible: Option<&Bible>) -> Vec<String> {
    let empty = Value::Object(Default::default());
    let r = sc.get("ref").filter(|r| js::truthy(Some(r))).unwrap_or(&empty);
    let verses: &[Value] = sc.get("verses").and_then(Value::as_array).map_or(&[], |v| v.as_slice());
    let mut texts: Vec<String> = verses.iter().map(|v| js::str_or(v.get("text"), "")).collect();
    let max_n = verses.iter().fold(0.0_f64, |m, v| {
        let n = js::number(v.get("n"));
        m.max(if n.is_nan() || n == 0.0 { 0.0 } else { n })
    });
    let or = |a: f64, b: f64| if a.is_nan() || a == 0.0 { b } else { a };
    let last = or(max_n, or(js::number(r.get("verseEnd")), or(js::number(r.get("verse")), 0.0)));
    if let Some(b) = bible {
        let (book, chap) = (r.get("book").filter(|x| !x.is_null()), r.get("chapter").filter(|x| !x.is_null()));
        if let (Some(book), Some(chap)) = (book, chap) {
            let (bk, ch) = (js::number(Some(book)), js::number(Some(chap)));
            let whole = |f: f64| f.is_finite() && f == f.trunc();
            if last != 0.0 && whole(last) && whole(bk) && whole(ch) {
                for v in (last as i64 + 1)..=(last as i64 + 5) {
                    match b.verse(bk as i64, ch as i64, v) {
                        Some(t) => texts.push(t.to_string()),
                        None => break,
                    }
                }
            }
        }
    }
    let pieces = |text: &str| -> Vec<String> {
        let s = strip_marks(text, true);
        js::words(&s).chunks(12).map(|c| c.join(" ")).collect()
    };
    let mut out = pieces(&texts.join(" "));
    // (its English on the screen too, when the service may be in English)
    if listen_lang != "ar" {
        if let Some(en) = sc.get("en").and_then(Value::as_array) {
            out.extend(pieces(&en.iter().map(|v| js::str_or(v.get("text"), "")).collect::<Vec<_>>().join(" ")));
        }
    }
    out
}

/// What `phraseList()` gives
#[derive(Debug, Default, PartialEq)]
pub struct PhraseList {
    pub verses: Vec<String>,
    pub songs: Vec<String>,
    pub n_songs: usize,
}

/// `phraseList()`. `shown_verses`: the verses on the screen last, and when (kept between calls).
pub fn phrase_list(now: u64, screen: &Value, shown_verses: &mut Option<(Value, u64)>, songs: &IndexMap<String, ShownSong>, listen_lang: &str,
    bible: Option<&Bible>) -> PhraseList {
    let mut seen: std::collections::HashSet<String> = Default::default();
    let mut take = |lines: &[String], out: &mut Vec<String>| {
        for l in lines {
            let k = js::trim(l).to_string();
            if !k.is_empty() && seen.insert(k.clone()) {
                out.push(k);
            }
        }
    };
    let ty = screen.get("type").and_then(Value::as_str).unwrap_or("");
    if ty == "show" && screen.get("verses").and_then(Value::as_array).is_some_and(|v| !v.is_empty()) {
        *shown_verses = Some((screen.clone(), now));
    }
    let (mut verses, mut song_lines) = (Vec::new(), Vec::new());
    if let Some((sc, t)) = shown_verses {
        if now.saturating_sub(*t) < 10 * 60_000 {
            take(&verse_pieces(sc, listen_lang, bible), &mut verses);
        }
    }
    // newest first; the song on the screen before them
    let mut list: Vec<(&String, &ShownSong)> = songs.iter().filter(|(_, s)| now.saturating_sub(s.t) < 2 * 3_600_000).collect();
    list.reverse();
    if ty == "lyrics" {
        if let Some(id) = screen.get("song").and_then(|s| s.get("id")) {
            if let Some((k, s)) = songs.get_key_value(&song_key(id)) {
                list.insert(0, (k, s));
            }
        }
    }
    let mut done: Vec<&String> = Vec::new();
    for (id, s) in list {
        if done.contains(&id) {
            continue;
        }
        if done.len() >= 2 {
            break;
        }
        done.push(id);
        take(&s.lines, &mut song_lines);
    }
    verses.truncate(200);
    let room = 400 - verses.len().min(200);
    song_lines.truncate(room);
    PhraseList { verses, songs: song_lines, n_songs: done.len() }
}

impl crate::Server {
    /// `sendPhrases()`: the lines to the engine when they changed, and a line in the log
    pub(crate) fn send_phrases(&self, st: &mut crate::State) {
        let p = if st.settings.not_false("speechPhrases") {
            let bible = self.remote_bible();
            let screen = Value::Object(st.screen.clone());
            let lang = st.settings.str("listenLang").to_string();
            phrase_list(crate::disk::now_ms(), &screen, &mut st.shown_verses, &st.shown_songs, &lang, bible.as_deref())
        } else {
            PhraseList::default()
        };
        let key = format!("{}\n--\n{}", p.verses.join("\n"), p.songs.join("\n"));
        if st.phrases_sent.as_deref() == Some(key.as_str()) {
            return;
        }
        st.phrases_sent = Some(key);
        let mut parts = Vec::new();
        if !p.songs.is_empty() {
            let of = if p.n_songs == 1 { "the song".to_string() } else { format!("{} songs", p.n_songs) };
            parts.push(format!("{} lines of {of} (while singing is heard)", p.songs.len()));
        }
        if !p.verses.is_empty() {
            parts.push(format!("{} pieces of the verses on the screen and the next ones", p.verses.len()));
        }
        self.log_line("speech", &if parts.is_empty() { "No lines to listen out for".to_string() } else { format!("Listening out for {}", parts.join(" and ")) });
        self.speech_engine().set_phrases(p.songs, p.verses);
    }
}
