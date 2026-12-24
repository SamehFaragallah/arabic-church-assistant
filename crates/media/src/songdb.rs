//! The video database: every title of whole playlists and channels (thousands of hymns), read from YouTube once and kept
//! in data\songs.json, so finding one takes no trip to YouTube. Nothing in it plays by itself: when a hymn is announced
//! that is not in the playlists, the console lists what the database has by that name, and the Videos tab searches it
//! as you type. A video's link is https://www.youtube.com/watch?v=<its id>.
//!   { given: [list ids], sources: [ { id, kind: 'playlist' | 'channel', url, title, fetchedAt, error, videos: [[id, title], …] } ] }
use crate::js::{self, truthy};
use crate::youtube::{self, YouTube};
use crate::{lock, obj, write_file};
use aca_host::{Host, Module, Request, Response};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Db {
    given: Vec<Value>,
    sources: Vec<Map<String, Value>>,
}

pub struct VideoDb {
    host: Arc<dyn Host>,
    pub youtube: YouTube,
    db: Mutex<Db>,
    file: PathBuf,
    given_file: PathBuf,
    changes: AtomicU64,
    /// the lists not read for two weeks are read again this long after the start (60 s: not in the way of starting up)
    pub refresh_after: Duration,
    /// new videos in the lists: looked for this long after the start (5 minutes), then every `check_every` (3 hours)
    pub check_first: Duration,
    pub check_every: Duration,
    stop: Mutex<Option<Sender<()>>>,
}

fn vid(v: &Value) -> Option<String> {
    v.get(0).map(js::string)
}

impl VideoDb {
    pub fn new(host: Arc<dyn Host>) -> Self {
        let file = host.data().join("songs.json");
        let mut db = Db::default();
        if let Some(Value::Object(mut j)) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{FEFF}')).ok()) {
            if let Some(Value::Array(s)) = j.remove("sources") {
                db.sources = s.into_iter().map(|x| if let Value::Object(m) = x { m } else { Map::new() }).collect();
                if let Some(Value::Array(g)) = j.remove("given") {
                    db.given = g;
                }
            }
        }
        VideoDb {
            given_file: host.root().join("data").join("songs-given.json"),
            host,
            youtube: YouTube::default(),
            db: Mutex::new(db),
            file,
            changes: AtomicU64::new(0),
            refresh_after: Duration::from_secs(60),
            check_first: Duration::from_secs(5 * 60),
            check_every: Duration::from_secs(3 * 3600),
            stop: Mutex::new(None),
        }
    }

    /// What the console gets: each video once (the first list that has it), with which list it came from.
    pub fn public_songs(&self) -> Value {
        let db = lock(&self.db);
        let sources: Vec<Value> = db
            .sources
            .iter()
            .map(|x| {
                obj([
                    ("id", x.get("id").cloned()),
                    ("kind", x.get("kind").cloned()),
                    ("url", x.get("url").cloned()),
                    ("title", x.get("title").cloned()),
                    ("fetchedAt", x.get("fetchedAt").cloned()),
                    ("error", Some(x.get("error").filter(|e| truthy(e)).cloned().unwrap_or_else(|| json!("")))),
                    ("count", Some(json!(x.get("videos").and_then(Value::as_array).map_or(0, Vec::len)))),
                ])
            })
            .collect();
        let videos: Vec<Value> = self.videos_locked(&db).into_iter().map(|(id, t, i)| json!([id, t, i])).collect();
        json!({ "sources": sources, "videos": videos })
    }
    /// Each video once: (id, title, which list), for the song index's search as you type.
    pub fn videos(&self) -> Vec<(Value, Value, usize)> {
        self.videos_locked(&lock(&self.db))
    }
    fn videos_locked(&self, db: &Db) -> Vec<(Value, Value, usize)> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (i, src) in db.sources.iter().enumerate() {
            for v in src.get("videos").and_then(Value::as_array).into_iter().flatten() {
                let id = v.get(0).cloned().unwrap_or(Value::Null);
                if seen.insert(id.to_string()) {
                    out.push((id, v.get(1).cloned().unwrap_or(Value::Null), i));
                }
            }
        }
        out
    }
    /// Counts the changes (a song index made from `videos()` is made again when it moves on).
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }
    fn changed(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
        let count = self.videos().len();
        self.host.broadcast("songs", &json!({ "at": js::now_ms(), "count": count }));
    }

    /// data\songs.json, a video a line: the file can be read, searched and compared by eye.
    pub fn save(&self) {
        let text = {
            let db = lock(&self.db);
            let one = |x: &Map<String, Value>| {
                let head = obj([
                    ("id", x.get("id").cloned()),
                    ("kind", x.get("kind").cloned()),
                    ("url", x.get("url").cloned()),
                    ("title", x.get("title").cloned()),
                    ("fetchedAt", x.get("fetchedAt").cloned()),
                    ("error", Some(x.get("error").filter(|e| truthy(e)).cloned().unwrap_or_else(|| json!("")))),
                ])
                .to_string();
                let vids: Vec<String> = x.get("videos").filter(|v| truthy(v)).and_then(Value::as_array).into_iter().flatten().map(Value::to_string).collect();
                format!("{},\"videos\":[\n{}\n]}}", &head[..head.len() - 1], vids.join(",\n"))
            };
            let sources: Vec<String> = db.sources.iter().map(one).collect();
            format!("{{\"given\":{},\"sources\":[\n{}\n]}}\n", Value::from(db.given.clone()), sources.join(",\n"))
        };
        if let Err(e) = write_file(&self.file, text.as_bytes()) {
            self.host.log_line("app", &format!("Video database: could not write songs.json: {e}"));
        }
    }

    /// A playlist or a channel read whole from YouTube.
    pub fn read_source(&self, url: &str) -> Result<Map<String, Value>, String> {
        let url = js::trim(url).to_string();
        let list_id = youtube::playlist_id_from(&url);
        let channel = if list_id.is_some() { None } else { youtube::channel_link_from(&url) };
        if list_id.is_none() && channel.is_none() {
            return Err("That isn't a YouTube playlist or channel link. Copy the link of a playlist, or of a channel's page (youtube.com/@name).".into());
        }
        let ch = match &channel {
            Some(link) => Some(self.youtube.channel_uploads(link)?),
            None => None,
        };
        let id = ch.as_ref().map(|c| c.0.clone()).or(list_id).unwrap_or_default();
        let pl = self.youtube.fetch_playlist(&id, 120)?;
        if pl.partial {
            return Err("YouTube only gave the newest 15 videos of that list just now. Try again in a minute.".into());
        }
        let title = match &ch {
            Some((_, t)) if !t.is_empty() => t.clone(),
            _ => pl.title.clone(),
        };
        let videos: Vec<Value> = pl.videos.iter().map(|v| json!([v.id, v.title])).collect();
        let kind = if ch.is_some() { "channel" } else { "playlist" };
        let v = json!({ "id": id, "kind": kind, "url": channel.unwrap_or(url), "title": js::trim(&title), "fetchedAt": js::now_ms(), "error": "", "videos": videos });
        Ok(if let Value::Object(m) = v { m } else { Map::new() })
    }

    /// Adds (or reads again) a playlist or channel (`POST /api/songs/add`).
    pub fn add_source(&self, url: &str) -> Result<Map<String, Value>, String> {
        let entry = self.read_source(url)?;
        {
            let mut db = lock(&self.db);
            match db.sources.iter().position(|x| x.get("id") == entry.get("id")) {
                Some(i) => db.sources[i] = entry.clone(),
                None => db.sources.push(entry.clone()),
            }
        }
        self.save();
        self.changed();
        Ok(entry)
    }

    pub fn remove_source(&self, id: Option<&Value>) {
        lock(&self.db).sources.retain(|x| x.get("id") != id);
        self.save();
        self.changed();
    }

    /// The lists every video database is given, read from YouTube once and shipped with the app in data\songs-given.json
    /// (29 Nov 2026), so no PC has to read them itself: Boles Basely's music, nearly every hymn in every key (طبقة 1، 2، 3:
    /// «تكفيني نعمتك» was not in the database, which had only his 330 "traditional and old" ones), and «ترانيم كلمة ولحن»'s
    /// words and music. When the app starts, each goes into a database that lacks it; one the operator takes out is not
    /// put back (songs.json remembers what was given). Like every list, they are read again from YouTube after two weeks.
    pub fn add_given_sources(&self) {
        let Some(lists) = std::fs::read_to_string(&self.given_file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{FEFF}')).ok())
            .and_then(|j| j.get("sources").and_then(Value::as_array).cloned())
        else {
            return;
        };
        let mut changed = false;
        {
            let mut db = lock(&self.db);
            for src in lists {
                let Value::Object(src) = src else { continue };
                let id = src.get("id").cloned().unwrap_or(Value::Null);
                if db.given.contains(&id) {
                    continue;
                }
                if !db.sources.iter().any(|x| x.get("id") == Some(&id)) {
                    let n = src.get("videos").and_then(Value::as_array).map_or(0, Vec::len);
                    let title = src.get("title").map(js::string).unwrap_or_else(|| "undefined".into());
                    self.host.log_line("app", &format!("Video database: added {title} ({n} videos)"));
                    db.sources.push(src);
                }
                db.given.push(id);
                changed = true;
            }
        }
        if changed {
            self.save();
        }
    }

    /// New videos in the lists, looked for every three hours while the app is open (the user, 13 Dec 2026: «periodically
    /// check these youtube channels for new videos added», Taraoke.j, Boles Basely and Word & Melody): YouTube's feed of
    /// each list, its newest 15 videos, one small request a list. What is new goes at the top of its list. (Each list is
    /// still read again whole every two weeks, `refresh`, for anything the feed did not show.)
    pub fn check_new(&self) -> usize {
        let ids: Vec<Value> = lock(&self.db).sources.iter().map(|s| s.get("id").cloned().unwrap_or(Value::Null)).collect();
        let mut added = 0;
        for id in ids {
            let Ok(res) = self.youtube.feed(&js::string(&id)) else { continue }; // (the next time)
            if !res.ok() {
                continue;
            }
            let xml = res.text();
            let mut db = lock(&self.db);
            let Some(src) = db.sources.iter_mut().find(|s| s.get("id") == Some(&id)) else { continue };
            let mut have: HashSet<String> = src.get("videos").and_then(Value::as_array).into_iter().flatten().filter_map(vid).collect();
            let mut fresh = Vec::new();
            for (vid, title) in youtube::feed_entries(&xml) {
                if have.insert(vid.clone()) {
                    fresh.push(json!([vid, youtube::xml_text(&title)]));
                }
            }
            if fresh.is_empty() {
                continue;
            }
            added += fresh.len();
            let names: Vec<String> = fresh.iter().take(3).map(|v| js::string(&v[1])).collect();
            let more = if fresh.len() > 3 { "; …" } else { "" };
            let title = src.get("title").map(js::string).unwrap_or_else(|| "undefined".into());
            self.host.log_line("app", &format!("Video database: {} new in {title} ({}{more})", fresh.len(), names.join("; ")));
            let old = src.get("videos").filter(|v| truthy(v)).and_then(Value::as_array).cloned().unwrap_or_default();
            fresh.extend(old);
            src.insert("videos".into(), Value::Array(fresh));
        }
        if added > 0 {
            self.save();
            self.changed();
        }
        added
    }

    /// Reads the lists again: all of them (asked for; or only `id`), or only those not read for two weeks (the start).
    pub fn refresh(&self, only_stale: bool, id: Option<&str>) {
        let now = js::now_ms() as f64;
        let todo: Vec<(Value, String)> = lock(&self.db)
            .sources
            .iter()
            .filter(|s| id.is_none_or(|id| s.get("id").and_then(Value::as_str) == Some(id)))
            .filter(|s| !only_stale || now - s.get("fetchedAt").filter(|x| truthy(x)).map_or(0.0, js::number) >= 14.0 * 24.0 * 3600.0 * 1000.0)
            .map(|s| (s.get("id").cloned().unwrap_or(Value::Null), js::string_or_empty(s.get("url"))))
            .collect();
        let mut changed = false;
        for (sid, url) in todo {
            let got = self.read_source(&url);
            let mut db = lock(&self.db);
            if let Some(src) = db.sources.iter_mut().find(|s| s.get("id") == Some(&sid)) {
                match got {
                    // (a list that came back much shorter was cut off on the way: the titles there are kept)
                    Ok(e) => {
                        let had = src.get("videos").filter(|v| truthy(v)).and_then(Value::as_array).map_or(0, Vec::len);
                        if e.get("videos").and_then(Value::as_array).map_or(0, Vec::len) as f64 >= had as f64 * 0.8 {
                            for (k, v) in e {
                                src.insert(k, v);
                            }
                        } else {
                            src.insert("error".into(), json!("YouTube gave only part of the list; kept the titles from before"));
                        }
                    }
                    Err(e) => {
                        src.insert("error".into(), json!(e));
                    }
                }
            }
            changed = true;
        }
        if changed {
            self.save();
            self.changed();
        }
    }

    fn timers(self: Arc<Self>, rx: Receiver<()>) {
        // (as the old setTimeout / setTimeout / setInterval, all counted from the start)
        let t0 = Instant::now();
        let wait_until = |t: Instant| matches!(rx.recv_timeout(t.saturating_duration_since(Instant::now())), Err(RecvTimeoutError::Timeout));
        if !wait_until(t0 + self.refresh_after) {
            return;
        }
        self.refresh(true, None);
        if !wait_until(t0 + self.check_first) {
            return;
        }
        self.check_new();
        for k in 1u32.. {
            if !wait_until(t0 + self.check_every * k) {
                return;
            }
            self.check_new();
        }
    }

    /// At the start: the given lists, then (on a thread of their own) the stale lists after `refresh_after` and new videos
    /// after `check_first` and every `check_every`, until `stop`.
    pub fn start_timers(self: &Arc<Self>) {
        self.add_given_sources();
        let (tx, rx) = channel();
        *lock(&self.stop) = Some(tx);
        let me = self.clone();
        std::thread::spawn(move || me.timers(rx));
    }
    pub fn stop_timers(&self) {
        if let Some(tx) = lock(&self.stop).take() {
            let _ = tx.send(());
        }
    }
}

impl Module for VideoDb {
    fn name(&self) -> &'static str {
        "video database"
    }
    fn handle(&self, req: &Request) -> Option<Response> {
        Some(match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/songs") => Response::ok(&self.public_songs()),
            ("POST", "/api/songs/add") => match self.add_source(&js::string_or_empty(req.json().get("url"))) {
                Ok(e) => {
                    let count = e.get("videos").and_then(Value::as_array).map_or(0, Vec::len);
                    Response::ok(&json!({ "ok": true, "source": { "id": e.get("id"), "kind": e.get("kind"), "title": e.get("title"), "count": count } }))
                }
                Err(e) => Response::error(400, &e),
            },
            ("POST", "/api/songs/remove") => {
                self.remove_source(req.json().get("id"));
                Response::ok(&json!({ "ok": true }))
            }
            ("POST", "/api/songs/refresh") => {
                let b = req.json();
                let id = b.get("id").filter(|v| truthy(v)).map(js::string);
                self.refresh(false, id.as_deref());
                Response::ok(&json!({ "ok": true, "sources": self.public_songs()["sources"] }))
            }
            _ => return None,
        })
    }
    fn stop(&self) {
        self.stop_timers();
    }
}
