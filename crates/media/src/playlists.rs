//! The church's YouTube playlists: titles are read from YouTube (no API key needed) and kept in data\videos.json,
//! `{ playlists: [ { id, url, title, fetchedAt, partial, error, videos: [{ id, title, duration }] } ] }`; single videos
//! go into the list "singles".
use crate::js::{self, truthy};
use crate::youtube::{self, YouTube};
use crate::{lock, obj, write_file};
use aca_host::{Host, Module, Request, Response};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct Playlists {
    host: Arc<dyn Host>,
    pub youtube: YouTube,
    lib: Mutex<Value>,
    file: PathBuf,
}

fn playlists_mut(lib: &mut Value) -> &mut Vec<Value> {
    if !lib.get("playlists").is_some_and(Value::is_array) {
        lib["playlists"] = json!([]);
    }
    match lib.get_mut("playlists") {
        Some(Value::Array(a)) => a,
        _ => unreachable!("made an array just above"),
    }
}
fn same_id(p: &Value, id: &str) -> bool {
    p.get("id").and_then(Value::as_str) == Some(id)
}

impl Playlists {
    pub fn new(host: Arc<dyn Host>) -> Self {
        let file = host.data().join("videos.json");
        let mut lib = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({ "playlists": [] }));
        playlists_mut(&mut lib);
        Playlists { host, youtube: YouTube::default(), lib: Mutex::new(lib), file }
    }

    /// What the consoles get (`GET /api/videos`, the `videos` event).
    pub fn public_library(&self) -> Value {
        let lib = lock(&self.lib);
        let lists: Vec<Value> = lib["playlists"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|p| {
                        obj([
                            ("id", p.get("id").cloned()),
                            ("url", p.get("url").cloned()),
                            ("title", p.get("title").cloned()),
                            ("fetchedAt", p.get("fetchedAt").cloned()),
                            ("partial", Some(Value::Bool(js::truthy_at(p, "partial")))),
                            ("error", Some(p.get("error").filter(|e| truthy(e)).cloned().unwrap_or_else(|| json!("")))),
                            ("videos", Some(p.get("videos").filter(|v| truthy(v)).cloned().unwrap_or_else(|| json!([])))),
                        ])
                    })
                    .collect()
            })
            .unwrap_or_default();
        json!({ "playlists": lists })
    }

    /// Every video of the playlists, for the phone's Videos list: `{ id, title, duration }`.
    pub fn phone_videos(&self) -> Vec<Value> {
        let lib = self.public_library();
        let mut out = Vec::new();
        for p in lib["playlists"].as_array().into_iter().flatten() {
            if let Some(Value::Array(vs)) = p.get("videos") {
                for v in vs {
                    let duration = v.get("duration").filter(|d| truthy(d)).cloned().unwrap_or_else(|| json!(""));
                    out.push(obj([("id", v.get("id").cloned()), ("title", v.get("title").cloned()), ("duration", Some(duration))]));
                }
            }
        }
        out
    }

    /// Adds a playlist (read whole from YouTube) or a single video (to "singles") by its link; not saved yet. -> the
    /// playlist it went into.
    pub fn add(&self, url: Option<&Value>) -> Result<Value, String> {
        let url = js::string_or_empty(url);
        let url = js::trim(&url).to_string();
        if let Some(list_id) = youtube::playlist_id_from(&url) {
            let pl = self.youtube.fetch_playlist(&list_id, 0)?;
            let videos: Vec<Value> = pl.videos.iter().map(youtube::Video::to_json).collect();
            let entry = json!({ "id": list_id, "url": url, "title": pl.title, "fetchedAt": js::now_ms(), "partial": pl.partial, "videos": videos });
            let mut lib = lock(&self.lib);
            let lists = playlists_mut(&mut lib);
            match lists.iter().position(|p| same_id(p, &list_id)) {
                Some(i) => lists[i] = entry.clone(),
                None => lists.push(entry.clone()),
            }
            return Ok(entry);
        }
        let Some(vid) = youtube::video_id_from(&url) else {
            return Err(if youtube::channel_link_from(&url).is_some() {
                "That is a channel. Your playlists take a playlist or a video: for every video of a channel, use “Add to the video database” (Videos → Playlists and channels)."
            } else {
                "That isn't a YouTube playlist or video link. Copy the link from the address bar or the Share button."
            }
            .into());
        };
        let v = self.youtube.fetch_video_title(&vid)?;
        let mut lib = lock(&self.lib);
        let lists = playlists_mut(&mut lib);
        let i = match lists.iter().position(|p| same_id(p, "singles")) {
            Some(i) => i,
            None => {
                lists.push(json!({ "id": "singles", "url": "singles", "title": "Single videos", "fetchedAt": js::now_ms(), "videos": [] }));
                lists.len() - 1
            }
        };
        let singles = &mut lists[i];
        if !singles.get("videos").is_some_and(Value::is_array) {
            singles["videos"] = json!([]);
        }
        if let Some(Value::Array(vs)) = singles.get_mut("videos") {
            if !vs.iter().any(|x| x.get("id").and_then(Value::as_str) == Some(v.id.as_str())) {
                vs.push(v.to_json());
            }
        }
        singles["fetchedAt"] = json!(js::now_ms());
        Ok(singles.clone())
    }

    /// Adds, saves, puts the playlists in the settings and tells the consoles (`POST /api/videos/add`).
    pub fn add_and_save(&self, url: Option<&Value>) -> Result<Value, String> {
        let entry = self.add(url)?;
        self.saved();
        Ok(entry)
    }

    /// A video from the phone (its id), into "singles".
    pub fn add_video(&self, id: &str) -> Result<(), String> {
        self.add_and_save(Some(&json!(format!("https://www.youtube.com/watch?v={id}")))).map(|_| ())
    }

    /// Takes a playlist out (`POST /api/videos/remove`).
    pub fn remove(&self, id: Option<&Value>) {
        {
            let mut lib = lock(&self.lib);
            playlists_mut(&mut lib).retain(|p| p.get("id") != id);
        }
        self.saved();
    }

    fn saved(&self) {
        self.save();
        self.sync_setting();
        self.host.broadcast("videos", &self.public_library());
    }

    pub fn save(&self) {
        let text = js::pretty1(&lock(&self.lib));
        if let Err(e) = write_file(&self.file, text.as_bytes()) {
            self.host.log_line("app", &format!("Could not write videos.json: {e}"));
        }
    }

    /// The playlists' links in the settings (`playlists`), as the old `syncPlaylistSetting`.
    pub fn sync_setting(&self) {
        let urls: Vec<Value> = lock(&self.lib)["playlists"]
            .as_array()
            .map(|a| a.iter().filter(|p| !same_id(p, "singles")).map(|p| p.get("url").cloned().unwrap_or(Value::Null)).collect())
            .unwrap_or_default();
        self.host.change_settings(json!({ "playlists": urls }));
    }

    /// Reads the playlists again: all of them, or only those not read for 12 hours (when the app starts); and adds those
    /// whose links were typed into settings.json by hand.
    pub fn refresh(&self, only_stale: bool) {
        let now = js::now_ms() as f64;
        let ids: Vec<Value> = lock(&self.lib)["playlists"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|p| !same_id(p, "singles"))
                    .filter(|p| !only_stale || now - p.get("fetchedAt").filter(|x| truthy(x)).map_or(0.0, js::number) >= 12.0 * 3600.0 * 1000.0)
                    .map(|p| p.get("id").cloned().unwrap_or(Value::Null))
                    .collect()
            })
            .unwrap_or_default();
        let mut changed = false;
        for id in ids {
            let got = self.youtube.fetch_playlist(&js::string(&id), 0);
            let mut lib = lock(&self.lib);
            if let Some(p) = playlists_mut(&mut lib).iter_mut().find(|p| p.get("id") == Some(&id)) {
                match got {
                    Ok(pl) => {
                        let videos: Vec<Value> = pl.videos.iter().map(youtube::Video::to_json).collect();
                        p["title"] = json!(pl.title);
                        p["videos"] = json!(videos);
                        p["fetchedAt"] = json!(js::now_ms());
                        p["partial"] = json!(pl.partial);
                        p["error"] = json!("");
                    }
                    Err(e) => p["error"] = json!(e),
                }
            }
            changed = true;
        }
        // links typed into settings.json by hand
        if let Value::Array(urls) = self.host.setting("playlists") {
            for url in &urls {
                let Some(id) = youtube::playlist_id_from(&js::string(url)) else { continue };
                if lock(&self.lib)["playlists"].as_array().is_some_and(|a| a.iter().any(|p| same_id(p, &id))) {
                    continue;
                }
                match self.add(Some(url)) {
                    Ok(_) => changed = true,
                    Err(e) => self.host.log_line("app", js::trim(&format!("Could not load playlist {}: {e}", js::string(url)))),
                }
            }
        }
        if changed {
            self.save();
            self.host.broadcast("videos", &self.public_library());
        }
    }

    /// YouTube's search (`GET /api/youtube/search`, the phone's YouTube tab).
    pub fn search(&self, q: &str) -> Result<youtube::Search, String> {
        self.youtube.search(q)
    }

    /// The phone's song search: your playlists first (titles holding the words, at most 30), then what `more` finds in
    /// the video database (the song index's search, 40 at most), each video once.
    pub fn find_songs(&self, q: &str, more: &dyn Fn(&str, usize) -> Vec<(String, String)>) -> Vec<Value> {
        let q = js::slice16(js::trim(q), 100);
        let nq = aca_text::normalize(&q);
        if nq.is_empty() {
            return Vec::new();
        }
        let mut mine: Vec<Value> = Vec::new();
        for p in lock(&self.lib)["playlists"].as_array().into_iter().flatten() {
            for v in p.get("videos").and_then(Value::as_array).into_iter().flatten() {
                let title = v.get("title").map(js::string).unwrap_or_else(|| "undefined".into());
                if aca_text::normalize(&title).contains(&nq) && !mine.iter().any(|x| x.get("id") == v.get("id")) {
                    let duration = v.get("duration").filter(|d| truthy(d)).cloned().unwrap_or_else(|| json!(""));
                    mine.push(obj([
                        ("id", v.get("id").cloned()),
                        ("title", v.get("title").cloned()),
                        ("duration", Some(duration)),
                        ("mine", Some(Value::Bool(true))),
                    ]));
                }
            }
        }
        let extra: Vec<Value> = more(&q, 40)
            .into_iter()
            .filter(|(id, _)| !mine.iter().any(|x| x.get("id").and_then(Value::as_str) == Some(id.as_str())))
            .map(|(id, title)| json!({ "id": id, "title": title }))
            .collect();
        mine.truncate(30);
        mine.extend(extra);
        mine
    }
}

impl Module for Playlists {
    fn name(&self) -> &'static str {
        "playlists"
    }

    fn handle(&self, req: &Request) -> Option<Response> {
        Some(match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/videos") => Response::ok(&self.public_library()),
            ("POST", "/api/videos/add") => match self.add_and_save(req.json().get("url")) {
                Ok(e) => {
                    let count = e.get("videos").and_then(Value::as_array).map_or(0, Vec::len);
                    let playlist = json!({ "id": e.get("id"), "title": e.get("title"), "count": count, "partial": js::truthy_at(&e, "partial") });
                    Response::ok(&json!({ "ok": true, "playlist": playlist }))
                }
                Err(e) => Response::error(400, &e),
            },
            ("POST", "/api/videos/remove") => {
                self.remove(req.json().get("id"));
                Response::ok(&json!({ "ok": true }))
            }
            ("POST", "/api/videos/refresh") => {
                self.refresh(false);
                Response::ok(&self.public_library())
            }
            ("GET", "/api/youtube/search") => {
                let q = js::slice16(js::trim(req.query("q").unwrap_or("")), 200);
                if q.is_empty() {
                    return Some(Response::error(400, "Type something to search for."));
                }
                match self.search(&q) {
                    Ok(r) => Response::ok(&r.to_json()),
                    Err(e) => Response::error(502, &format!("YouTube could not be searched ({e}). Is this PC online?")),
                }
            }
            _ => return None,
        })
    }

    fn start(&self) {}
}
