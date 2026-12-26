//! The song database's words. Tasbe7na's database comes with the app as data\songs.db (in the repository with their
//! permission, 29 November 2026, under the name they asked for); its songs are made into data\lyrics.json the first time
//! the app starts, and again whenever the file changes. A newer copy added in the Lyrics view (data\lyrics-source.sqlite)
//! is used instead. (engine\lyrics_import.py did the reading; here it is `import`, the same queries through rusqlite.)
//! And each song's slides as this church sings them (data\slide-passes.json).
use crate::js::{self, truthy};
use crate::{lock, write_file};
use aca_host::{Host, Module, Request, Response};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, UNIX_EPOCH};

/// 5: and where what is sung again begins and ends; 4: and each song's slides sung more than once, "passes"; 3: Arabic songs only; 2: Tasbe7na's kinds of parts; 1: chorus
/// or not
pub const LYRICS_FORMAT: i64 = 5;

/// What an import gives: songs, songs with passes, the file's size.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub count: usize,
    pub patterns: usize,
    pub bytes: u64,
}

/// Python's `" ".join(str(x).split())` (its whitespace: Rust's and U+001C to U+001F)
fn words(s: &str) -> String {
    s.split(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}
/// A place in a line (in UTF-16 units, as Tasbe7na counts), once its spaces are tidied: in letters.
fn tidy_place(line: &str, at: i64, tidy: &str) -> usize {
    let (mut n, mut head) = (0i64, String::new());
    for c in line.chars() {
        if n >= at {
            break;
        }
        n += c.len_utf16() as i64;
        head.push(c);
    }
    let all = tidy.chars().count();
    let before = words(&head).chars().count();
    // (a space before the place stays, when words follow it)
    (before + usize::from(before > 0 && before < all && head.ends_with(char::is_whitespace))).min(all)
}
/// Python's `str(x)` of a value from SQLite
fn py_str(v: ValueRef) -> String {
    match v {
        ValueRef::Null => "None".into(),
        ValueRef::Integer(i) => i.to_string(),
        ValueRef::Real(f) => if f.fract() == 0.0 && f.abs() < 1e16 { format!("{f:.1}") } else { f.to_string() },
        ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
        ValueRef::Blob(b) => format!("b'{}'", String::from_utf8_lossy(b)),
    }
}
fn py_truthy(v: ValueRef) -> bool {
    match v {
        ValueRef::Null => false,
        ValueRef::Integer(i) => i != 0,
        ValueRef::Real(f) => f != 0.0,
        ValueRef::Text(t) | ValueRef::Blob(t) => !t.is_empty(),
    }
}
/// A value as a key of a Python dict (1 and 1.0 are the same key)
fn key(v: ValueRef) -> String {
    match v {
        ValueRef::Null => "n".into(),
        ValueRef::Integer(i) => format!("i{i}"),
        ValueRef::Real(f) if f.fract() == 0.0 && f.abs() < 9e15 => format!("i{}", f as i64),
        ValueRef::Real(f) => format!("r{f}"),
        ValueRef::Text(t) => format!("t{}", String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => format!("b{}", String::from_utf8_lossy(b)),
    }
}
fn json_of(v: ValueRef) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) | ValueRef::Blob(t) => json!(String::from_utf8_lossy(t)),
    }
}

/// Reads a Tasbe7na song database (opened read-only) and writes the words of its songs as JSON, a slide at a time, the
/// way the database divides them. Nothing else is taken from it (its Bible chapters are left out: the app has its own).
/// Only its songs in Arabic are taken.
/// The JSON: {"format": 5, "source", "imported" (ms), "count", "songs": [[id, title, author, [[kind, [[line, ...], ...]], ...], marks]],
/// "passes": {song id: [[slide number in the song, [times in a row it was sung, each time it came, ...]], ...]}}
/// Each song's parts, slides and lines are in the database's own order (their ids). A part's kind is Tasbe7na's: 0 verse,
/// 1 chorus, 2 bridge, 3 translation, 4 other, null when the song does not say. A line sung more than once ends with " ×N"
/// (N times). (Format 1 had only 1 for the chorus and 0 for everything else.) `marks` (left out when there are none): where
/// what is sung again begins and ends, [[slide number in the song, line, letter, times], ...], times 0 where it begins.
pub fn import(src: &Path, out: &Path) -> Result<Imported, String> {
    let read = |e: rusqlite::Error| format!("That file could not be read as a song database: {e}");
    let db = Connection::open_with_flags(src, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(read)?;
    // (each query's rows, as Python's db.execute gives them)
    let rows = |sql: &str, n: usize| -> Result<Vec<Vec<rusqlite::types::Value>>, String> {
        let mut st = db.prepare(sql).map_err(read)?;
        let mut q = st.query([]).map_err(read)?;
        let mut out = Vec::new();
        while let Some(r) = q.next().map_err(read)? {
            out.push((0..n).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>().map_err(read)?);
        }
        Ok(out)
    };
    let tables: HashSet<String> = rows("select name from sqlite_master where type='table'", 1)?.iter().map(|x| py_str(r(&x[0]))).collect();
    if !["songs", "verses", "slides", "segments"].iter().all(|t| tables.contains(*t)) {
        return Err("This is not a Tasbe7na song database: it has no songs, verses, slides and segments.".into());
    }
    let mut authors: HashMap<String, Value> = HashMap::new();
    if tables.contains("song_authors") && tables.contains("authors") {
        for x in rows("select sa.song, a.ar_name from song_authors sa join authors a on a.id = sa.author", 2)? {
            if py_truthy(r(&x[1])) && py_str(r(&x[1])) != "مجهول" {
                authors.entry(key(r(&x[0]))).or_insert_with(|| json_of(r(&x[1])));
            }
        }
    }
    // a stretch of lines sung more than once: its last line says how many times
    let mut repeat: HashMap<String, i64> = HashMap::new();
    // where it begins and ends, by the line: (the place in it, times; 0: it begins)
    let mut places: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
    if tables.contains("repetitions") && rows("pragma table_info(repetitions)", 2)?.iter().any(|x| py_str(r(&x[1])) == "closing_position") {
        let int = |v: ValueRef| match v { ValueRef::Integer(i) => i, _ => 0 };
        for x in rows("select start_segment, opening_position, end_segment, closing_position, repetitions from repetitions order by id", 5)? {
            if int(r(&x[4])) > 1 {
                places.entry(key(r(&x[0]))).or_default().push((int(r(&x[1])), 0));
                places.entry(key(r(&x[2]))).or_default().push((int(r(&x[3])), int(r(&x[4]))));
            }
        }
    }
    if tables.contains("repetitions") {
        for x in rows("select end_segment, repetitions from repetitions", 2)? {
            let times = match r(&x[1]) { ValueRef::Integer(i) => i, ValueRef::Real(f) => f as i64, _ => 0 };
            let e = repeat.entry(key(r(&x[0]))).or_insert(0);
            *e = times.max(*e);
        }
    }
    let mut lines: HashMap<String, Vec<String>> = HashMap::new();
    let mut marks: HashMap<String, Vec<(usize, usize, i64)>> = HashMap::new();
    for x in rows("select id, slide, content from segments order by id", 3)? {
        let text = words(&if py_truthy(r(&x[2])) { py_str(r(&x[2])) } else { String::new() });
        if !text.is_empty() {
            let times = repeat.get(&key(r(&x[0]))).copied().unwrap_or(0);
            let n = lines.get(&key(r(&x[1]))).map_or(0, Vec::len);
            for &(at, times) in places.get(&key(r(&x[0]))).map(Vec::as_slice).unwrap_or(&[]) {
                marks.entry(key(r(&x[1]))).or_default().push((n, tidy_place(&py_str(r(&x[2])), at, &text), times));
            }
            lines.entry(key(r(&x[1]))).or_default().push(if times > 1 { format!("{text} ×{times}") } else { text });
        }
    }
    let (mut slides, mut slide_ids): (HashMap<String, Vec<Value>>, HashMap<String, Vec<String>>) = Default::default();
    for x in rows("select id, verse from slides order by id", 2)? {
        let s = key(r(&x[0]));
        if let Some(l) = lines.get(&s) {
            slides.entry(key(r(&x[1]))).or_default().push(json!(l));
            slide_ids.entry(key(r(&x[1]))).or_default().push(s);
        }
    }
    let (mut verses, mut item_slides): (HashMap<String, Vec<Value>>, HashMap<String, Vec<String>>) = Default::default();
    for x in rows("select id, item_id, type from verses order by id", 3)? {
        let v = key(r(&x[0]));
        if let Some(sl) = slides.get(&v) {
            let kind = match r(&x[2]) { ValueRef::Integer(k) if (0..=4).contains(&k) => json!(k), _ => Value::Null };
            verses.entry(key(r(&x[1]))).or_default().push(json!([kind, sl]));
            item_slides.entry(key(r(&x[1]))).or_default().extend(slide_ids.get(&v).cloned().unwrap_or_default());
        }
    }
    // how many times in a row each slide is sung, each time it comes (the table aca_slide_passes, added to data\songs.db on
    // 11 Dec 2026 from 372 YouTube performances of 223 songs): by the song, the slide's number in it (counted over its
    // parts, as here) and the times ("2,2,1"), for the console's song follower (VE.SongClock.patterns)
    let mut sung: HashMap<String, Vec<i64>> = HashMap::new();
    if tables.contains("aca_slide_passes") {
        for x in rows("select slide, passes from aca_slide_passes", 2)? {
            let list = py_str(r(&x[1]))
                .split(',')
                .map(|p| p.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)))
                .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .filter_map(|p| p.parse().ok())
                .collect();
            sung.insert(key(r(&x[0])), list);
        }
    }
    // Arabic songs only (Tasbe7na has a few in English, Turkish and Kurmanji): a newer copy of their file added in the
    // Lyrics view is taken as data\songs.db is (its Bible and other languages were removed, 29 November 2026)
    let mut arabic: Option<String> = None;
    if tables.contains("languages") && rows("pragma table_info(songs)", 2)?.iter().any(|x| py_str(r(&x[1])) == "language") {
        arabic = rows("select id from languages where en_name = 'Arabic'", 1)?.first().map(|x| key(r(&x[0])));
    }
    let lang_col = if arabic.is_some() { "language" } else { "null" };
    let (mut songs, mut passes) = (Vec::new(), Map::new());
    for x in rows(&format!("select id, item_id, title, {lang_col} from songs order by id"), 4)? {
        let item = key(r(&x[1]));
        let Some(parts) = verses.get(&item) else { continue };
        if arabic.as_ref().is_some_and(|a| *a != key(r(&x[3]))) {
            continue;
        }
        let sid = key(r(&x[0]));
        let mut song = vec![json_of(r(&x[0])), json!(words(&py_str(r(&x[2])))), authors.get(&sid).cloned().unwrap_or(json!("")), json!(parts)];
        let again: Vec<Value> = item_slides.get(&item).into_iter().flatten().enumerate()
            .flat_map(|(k, s)| marks.get(s).into_iter().flatten().map(move |(line, at, times)| json!([k, line, at, times]))).collect();
        if !again.is_empty() {
            song.push(Value::Array(again));
        }
        songs.push(Value::Array(song));
        let got: Vec<Value> = item_slides.get(&item).into_iter().flatten().enumerate()
            .filter_map(|(k, s)| sung.get(s).filter(|l| !l.is_empty()).map(|l| json!([k, l]))).collect();
        if !got.is_empty() {
            passes.insert(py_str(r(&x[0])), Value::Array(got));
        }
    }
    if songs.is_empty() {
        return Err("No songs with words were found in that database.".into());
    }
    let (count, patterns) = (songs.len(), passes.len());
    let source = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let data = json!({ "format": LYRICS_FORMAT, "source": source, "imported": js::now_ms(), "count": count, "songs": songs, "passes": passes });
    write_file(out, data.to_string().as_bytes()).map_err(|e| e.to_string())?;
    Ok(Imported { count, patterns, bytes: std::fs::metadata(out).map_or(0, |m| m.len()) })
}

/// `size-mtime` of a file (the old fileSig: whether the songs were made from this very file)
pub fn file_sig(f: &Path) -> Option<String> {
    let m = std::fs::metadata(f).ok()?;
    let ms = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos() as f64 / 1e6;
    Some(format!("{}-{}", m.len(), ms.round() as i64))
}

pub struct Lyrics {
    host: Arc<dyn Host>,
    me: Weak<Lyrics>,
    importing: AtomicBool,
    error: Mutex<Option<String>>,
    passes: Mutex<Option<Value>>,
    saves: AtomicU64,
    /// the last change written (`saves` then)
    saved: AtomicU64,
    /// the song passes are written a second after the last change (whole and then renamed: never half a file)
    pub save_after: Duration,
    /// Tasbe7na's songs are made ready this long after the start (3 s)
    pub ensure_after: Duration,
}

impl Lyrics {
    pub fn new(host: Arc<dyn Host>) -> Arc<Self> {
        Self::with(host, Duration::from_secs(1), Duration::from_secs(3))
    }
    pub fn with(host: Arc<dyn Host>, save_after: Duration, ensure_after: Duration) -> Arc<Self> {
        Arc::new_cyclic(|me| Lyrics {
            host,
            me: me.clone(),
            importing: AtomicBool::new(false),
            error: Mutex::new(None),
            passes: Mutex::new(None),
            saves: AtomicU64::new(0),
            saved: AtomicU64::new(0),
            save_after,
            ensure_after,
        })
    }
    fn file(&self, name: &str) -> PathBuf {
        self.host.data().join(name)
    }
    /// data\lyrics.json
    pub fn lyrics_file(&self) -> PathBuf {
        self.file("lyrics.json")
    }
    pub fn info(&self) -> Value {
        match std::fs::read_to_string(self.file("lyrics-info.json")).ok().and_then(|t| serde_json::from_str(&t).ok()) {
            Some(v) => v,
            None if self.lyrics_file().exists() => json!({ "count": null }),
            None => Value::Null,
        }
    }
    /// `GET /api/lyrics/status`
    pub fn status(&self) -> Value {
        json!({ "have": self.lyrics_file().exists(), "info": self.info(), "importing": self.importing.load(Ordering::SeqCst), "error": *lock(&self.error) })
    }

    /// Makes data\lyrics.json from a song database -> its info, or why it could not be read.
    pub fn import_from(&self, src: &Path, name: &str) -> Result<Value, String> {
        if self.importing.swap(true, Ordering::SeqCst) {
            return Err("A song database is being added already.".into());
        }
        self.host.broadcast("lyrics", &json!({ "importing": true }));
        let got = import(src, &self.lyrics_file());
        self.importing.store(false, Ordering::SeqCst);
        match got {
            Err(why) => {
                self.host.log_line("app", &format!("Song database not added: {why}"));
                *lock(&self.error) = Some(why.clone());
                self.host.broadcast("lyrics", &json!({ "failed": why }));
                Err(why)
            }
            Ok(r) => {
                *lock(&self.error) = None;
                let info = json!({ "count": r.count, "source": name, "imported": js::now_ms(), "sig": file_sig(src), "v": LYRICS_FORMAT });
                let _ = std::fs::write(self.file("lyrics-info.json"), info.to_string()); // (the count is shown from the file itself then)
                self.host.log_line("app", &format!("Song database added: {name}, {} songs", r.count));
                self.host.broadcast("lyrics", &info);
                Ok(info)
            }
        }
    }

    /// At the start: the songs from the copy added here, else from data\songs.db, made ready unless they already are
    /// (from that very file, in this format).
    pub fn ensure(&self) {
        let (source, bundled) = (self.file("lyrics-source.sqlite"), self.host.root().join("data").join("songs.db"));
        let src = if source.exists() { source } else if bundled.exists() { bundled.clone() } else { return };
        if self.importing.load(Ordering::SeqCst) {
            return;
        }
        let info = self.info();
        let sig = file_sig(&src);
        if self.lyrics_file().exists() && info.get("v") == Some(&json!(LYRICS_FORMAT)) && sig.is_some() && info.get("sig").and_then(Value::as_str) == sig.as_deref() {
            return;
        }
        let name = if src == bundled {
            "songs.db".to_string()
        } else {
            info.get("source").filter(|s| truthy(s)).map(js::string).unwrap_or_else(|| src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        };
        let _ = self.import_from(&src, &name);
    }

    /// Each song's slides as this church sings them: `{ songs: { id: { title, slides: { key: [times] } } }, updated }`
    pub fn song_passes(&self) -> Value {
        let mut p = lock(&self.passes);
        if p.is_none() {
            *p = std::fs::read_to_string(self.file("slide-passes.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
        }
        if !p.as_ref().is_some_and(|v| v.get("songs").is_some_and(|s| s.is_object())) {
            *p = Some(json!({ "songs": {} }));
        }
        let mut v = p.clone().unwrap_or_else(|| json!({ "songs": {} }));
        js::js_order(&mut v);
        v
    }
    /// A slide a person moved on from, with the times its words were heard in a row (`POST /api/song-passes`).
    pub fn learn(&self, b: &Value) -> Result<(), String> {
        let (id, passes) = (js::number_at(b, "song"), js::number_at(b, "passes"));
        let key = js::slice16(&js::string_or_empty(b.get("key")), 600);
        let int = |x: f64| x.is_finite() && x.fract() == 0.0;
        if !int(id) || !int(passes) || !(1.0..=6.0).contains(&passes) || key.is_empty() || matches!(key.as_str(), "__proto__" | "constructor" | "prototype") {
            return Err("Not a slide.".into());
        }
        self.song_passes();
        let title = {
            let mut g = lock(&self.passes);
            let Some(all) = g.as_mut() else { return Err("Not a slide.".into()) };
            let songs = all["songs"].as_object_mut().ok_or("Not a slide.")?;
            let s = songs.entry(js::num_str(id)).or_insert_with(|| json!({ "title": js::slice16(&js::string_or_empty(b.get("title")), 120), "slides": {} }));
            if !s.get("slides").is_some_and(Value::is_object) {
                s["slides"] = json!({});
            }
            let list = s["slides"].as_object_mut().ok_or("Not a slide.")?.entry(key).or_insert_with(|| json!([]));
            if !list.is_array() {
                *list = json!([]);
            }
            if let Value::Array(l) = list {
                l.push(json!(passes as i64));
                if l.len() > 20 {
                    l.drain(..l.len() - 20); // (the last 20 times: how the church sings it now)
                }
            }
            let title = s.get("title").filter(|t| truthy(t)).map(js::string);
            all["updated"] = json!(js::now_ms());
            title
        };
        self.save_passes_soon();
        let slide = Some(js::number_at(b, "slide")).filter(|x| *x != 0.0 && !x.is_nan()).unwrap_or(0.0) + 1.0;
        let heard = Some(js::number_at(b, "words")).filter(|x| *x != 0.0 && !x.is_nan()).unwrap_or(0.0);
        let p = passes as i64;
        self.host.log_line("song", &format!("learnt: {}, slide {} sung {p} time{} in a row ({} words heard)",
            title.unwrap_or_else(|| format!("song {}", js::num_str(id))), js::num_str(slide), if p == 1 { "" } else { "s" }, js::num_str(heard)));
        Ok(())
    }
    fn save_passes_soon(&self) {
        let n = self.saves.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(me) = self.me.upgrade() else { return };
        std::thread::spawn(move || {
            std::thread::sleep(me.save_after);
            if me.saves.load(Ordering::SeqCst) == n {
                me.write_passes(n);
            }
        });
    }
    fn write_passes(&self, n: u64) {
        if self.saved.swap(n, Ordering::SeqCst) != n {
            let _ = write_file(&self.file("slide-passes.json"), self.song_passes().to_string().as_bytes());
        }
    }
    /// The song passes written now if a change is still waiting (as the app closes).
    pub fn flush(&self) {
        self.write_passes(self.saves.load(Ordering::SeqCst));
    }
}

impl Module for Lyrics {
    fn name(&self) -> &'static str {
        "lyrics"
    }
    fn handle(&self, req: &Request) -> Option<Response> {
        Some(match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/song-passes") => Response::ok(&self.song_passes()),
            ("POST", "/api/song-passes") => match self.learn(&req.json()) {
                Ok(()) => Response::ok(&json!({ "ok": true })),
                Err(e) => Response::error(400, &e),
            },
            ("GET", "/api/lyrics/status") => Response::ok(&self.status()),
            ("GET", "/api/lyrics") => {
                if self.lyrics_file().exists() {
                    Response::file(self.lyrics_file(), "application/json; charset=utf-8").header("Cache-Control", "no-cache")
                } else {
                    Response::error(404, "No song database has been added yet.")
                }
            }
            ("POST", "/api/lyrics/import") => {
                if self.importing.load(Ordering::SeqCst) {
                    return Some(Response::error(409, "A song database is being added already."));
                }
                if req.body.len() as f64 > 800e6 {
                    return Some(Response::error(413, "That file is too large to be a song database."));
                }
                let raw = js::slice16(&percent_decode(req.header("x-file-name").unwrap_or("songs.sqlite")), usize::MAX);
                let name = js::slice16(raw.rsplit(['/', '\\']).next().unwrap_or(""), 120);
                let src = self.file("lyrics-source.sqlite");
                if let Err(e) = write_file(&src, &req.body) {
                    return Some(Response::error(500, &e.to_string()));
                }
                match self.import_from(&src, &name) {
                    Ok(info) => Response::ok(&info),
                    Err(why) => Response::error(400, &why),
                }
            }
            _ => return None,
        })
    }
    /// Tasbe7na's songs, the first time: a few seconds after the start.
    fn start(&self) {
        if let Some(me) = self.me.upgrade() {
            std::thread::spawn(move || {
                std::thread::sleep(me.ensure_after);
                me.ensure();
            });
        }
    }
}

fn r(v: &rusqlite::types::Value) -> ValueRef<'_> {
    ValueRef::from(v)
}

/// `decodeURIComponent`, kept as it is where it is not well formed
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 3 <= b.len() {
            if let Some(x) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}
