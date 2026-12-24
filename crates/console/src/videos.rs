//! Videos: YouTube, our playlists (their titles are listened for, and an announced hymn plays), the video database
//! (thousands of titles, searched, never played by themselves). app.js 349-379 (setLibrary), 444-490 (loadSongs,
//! renderSongSources, outsideRow), 597-781 (playVideo, renderPlaylists, setHymnScope, openHymnSearch, renderVideoList,
//! renderYt, videoTile, youtubeSearch, isLyricsVideo), 2838-2878 (the forms), 3110-3123 (findSongs); index.html 258-296.
//! YouTube's pictures come through the Shell (no network here).
use crate::model::{PlanItem, Vid, s, thousands, truthy};
use crate::ui::*;
use crate::{Console, Message, Shared, now_ms};
use aca_songs::SongIndex;
use aca_text::normalize;
use aca_ui::i18n::t;
use aca_ui::theme::{self as th, Btn, Tone};
use aca_ui::{Dir, para};
use iced::widget::{Space, button, column, container, image, row, stack};
use iced::{Alignment, Color, ContentFit, Length, Padding, Task};
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    #[default]
    Yt,
    Lists,
    Db,
}

/// the last YouTube search (ytLast), or where it is
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Yt {
    #[default]
    None,
    Searching,
    Failed(String),
    Done { q: String, videos: Vec<Vid>, corrected: Option<String>, others: bool },
}

#[derive(Default)]
pub(crate) struct VidUi {
    pub scope: Scope,
    /// our playlists' videos, each once (videosById), and the lists as the server gave them (videoLib.playlists)
    pub by_id: IndexMap<String, Vid>,
    pub lists: Vec<Value>,
    /// the video database: its lists, its index (songIndex), its videos' ids (songDbIds)
    pub sources: Vec<Value>,
    pub db: Option<Arc<SongIndex>>,
    pub db_ids: HashSet<String>,
    /// our playlists' index, for a song's own video (mineIndex)
    pub mine: Option<Arc<SongIndex>>,
    pub thumbs: HashMap<String, image::Handle>,
    pub asked: HashSet<String>,
    /// the search box, the lists' panel (Playlists and channels), the link box, what is being done
    pub input: String,
    pub lists_open: bool,
    pub db_open: bool,
    pub url: String,
    pub list_busy: bool,
    pub db_busy: bool,
    pub refreshing: HashSet<String>,
    pub yt: Yt,
    pub yt_seq: u64,
    /// titles of our playlists said a moment ago (mentioned): when
    pub mentioned: HashMap<String, f64>,
    /// tiles' buttons pressed: in the plan, added to our playlists, being added
    pub planned: HashSet<String>,
    pub added: HashSet<String>,
    pub adding: HashSet<String>,
}

#[derive(Debug, Clone)]
pub enum VidMsg {
    Scope(Scope),
    /// Playlists and channels
    Lists,
    Url(String),
    AddList,
    AddListDone(Result<Value, String>),
    AddDb,
    AddDbDone(Result<Value, String>),
    /// a playlist's ↻ and ✕ (its id, its title)
    Refresh(String),
    RefreshDone(Result<Value, String>),
    Remove(String, String),
    RemoveYes(String),
    /// the video database's lists: ↻ and ✕, and its summary opened or closed
    DbRefresh(String),
    DbRefreshDone(String, Result<Value, String>),
    DbRemove(String, String),
    DbRemoveYes(String),
    DbOpen,
    Input(String),
    Word(&'static str),
    /// the form: Search / Find (Enter)
    Go,
    YtDone(u64, String, Result<Value, String>),
    Others,
    Play(Vid),
    Plan(Vid),
    /// + our playlists on a tile
    Add(Vid),
    AddDone(String, Result<Value, String>),
    /// Open it on YouTube
    Open(String),
    /// Listen for our playlists' titles
    Detect(bool),
    Thumbs(Vec<(String, Option<(u32, u32, Vec<u8>)>)>),
    Songs(Result<Shared<(Vec<Value>, Arc<SongIndex>, HashSet<String>)>, String>),
}

/// a video's YouTube page
pub(crate) fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={}", crate::net::enc(id))
}

impl Console {
    // ------------------------------------------------------------------ our playlists (setLibrary, app.js 369-379)
    pub(crate) fn set_library(&mut self, d: &Value) -> Task<Message> {
        self.vid.lists = d.get("playlists").and_then(Value::as_array).cloned().unwrap_or_default();
        self.vid.by_id = IndexMap::new();
        for p in &self.vid.lists {
            for v in p.get("videos").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
                let Some(mut x) = Vid::from_json(v) else { continue };
                if self.vid.by_id.contains_key(&x.id) {
                    continue;
                }
                if x.playlist.is_empty() {
                    x.playlist = s(p, "title").to_string();
                }
                self.vid.by_id.insert(x.id.clone(), x);
            }
        }
        // (a playlist read again: its ↻ back)
        self.vid.refreshing.retain(|k| k.starts_with("db:"));
        let all: Vec<Vid> = self.vid.by_id.values().cloned().collect();
        self.brain.playlists(&all);
        // (a song's video looked for by its title: songVideo)
        self.vid.mine = (!all.is_empty()).then(|| Arc::new(SongIndex::new(all.iter().map(Vid::song_video).collect())));
        self.vid_thumbs_for_view()
    }

    // ------------------------------------------------------------------ the video database (loadSongs, app.js 446-457)
    pub(crate) fn load_songs(&mut self) -> Task<Message> {
        let c = self.client.clone();
        crate::net::bg(move || {
            let r = c.get("/api/songs").map(|r| {
                let sources = r.get("sources").and_then(Value::as_array).cloned().unwrap_or_default();
                let mut ids = HashSet::new();
                let vids: Vec<aca_songs::Video> = r
                    .get("videos")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| {
                                let id = x.get(0).and_then(Value::as_str)?;
                                let mut v = aca_songs::Video::new(id, x.get(1).and_then(Value::as_str).unwrap_or(""));
                                let si = x.get(2).and_then(Value::as_u64).unwrap_or(u64::MAX) as usize;
                                v.extra.insert("playlist".into(), json!(sources.get(si).map(|p| s(p, "title")).unwrap_or("")));
                                ids.insert(id.to_string());
                                Some(v)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Shared(Arc::new((sources, Arc::new(SongIndex::new(vids)), ids)))
            });
            Message::Videos(VidMsg::Songs(r))
        })
    }

    /// YouTube's pictures of these videos, through the Shell (eight to a thread)
    pub(crate) fn want_thumbs(&mut self, ids: Vec<String>) -> Task<Message> {
        let ids: Vec<String> = ids.into_iter().filter(|id| !id.is_empty() && self.vid.asked.insert(id.clone())).collect();
        let tasks: Vec<Task<Message>> = ids
            .chunks(8)
            .map(|ch| {
                let (sh, ch) = (self.shell.clone(), ch.to_vec());
                crate::net::bg(move || {
                    Message::Videos(VidMsg::Thumbs(
                        ch.into_iter()
                            .map(|id| {
                                // (decoded here: the picture is drawn as it is, with no loading of its own)
                                let px = sh.video_thumb(&id).and_then(|b| ::image::load_from_memory(&b).ok()).map(|i| {
                                    let i = i.to_rgba8();
                                    (i.width(), i.height(), i.into_raw())
                                });
                                (id, px)
                            })
                            .collect(),
                    ))
                })
            })
            .collect();
        Task::batch(tasks)
    }
    pub(crate) fn want_thumb(&mut self, id: &str) -> Task<Message> {
        self.want_thumbs(vec![id.to_string()])
    }
    /// the pictures of what the Videos view shows now
    fn vid_thumbs_for_view(&mut self) -> Task<Message> {
        let ids: Vec<String> = self.vid_shown().into_iter().map(|(v, _)| v.id).collect();
        self.want_thumbs(ids)
    }

    /// findSongs (app.js 3112-3121): a hymn asked for by its title (from the phone): the video database's titles that
    /// begin with the words, or sound like them, best first; failing that, the titles that hold all the words.
    pub(crate) fn find_songs(&self, text: &str) -> Vec<Vid> {
        let Some(db) = self.vid.db.as_ref() else { return vec![] };
        let n = normalize(text);
        let words: Vec<&str> = n.split(' ').filter(|w| !w.is_empty()).collect();
        if words.len() < 2 {
            return vec![];
        }
        let mut found = db.lookup(&words, Some(8), false);
        if found.is_empty() {
            found = db.lookup(&words, Some(6), true);
        }
        let mut ids = HashSet::new();
        let mut all: Vec<(aca_songs::Video, f64)> =
            found.into_iter().chain(db.near(&words, Some(6), None)).filter(|m| ids.insert(m.video.id.clone())).map(|m| (m.video, m.score)).collect();
        all.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        if all.is_empty() {
            all = db.search(text, Some(6)).into_iter().map(|v| (v.clone(), 0.0)).collect();
        }
        all.into_iter().take(6).map(|(v, _)| Vid::from_song_video(&v)).collect()
    }

    /// openHymnSearch: Videos, YouTube, searched for q
    pub(crate) fn open_hymn_search(&mut self, q: &str) -> Task<Message> {
        let t = self.select_view(crate::View::Hymns);
        self.vid.input = q.to_string();
        Task::batch([t, self.youtube_search(q.to_string())])
    }
    fn youtube_search(&mut self, q: String) -> Task<Message> {
        self.vid.scope = Scope::Yt;
        self.vid.yt = Yt::Searching;
        self.vid.yt_seq += 1;
        let seq = self.vid.yt_seq;
        let path = format!("/api/youtube/search?q={}", crate::net::enc(&q));
        self.get(&path, move |r| Message::Videos(VidMsg::YtDone(seq, q, r)))
    }
    /// a video with the words and the music to sing with (the server tells by its title and channel), or one of ours (our
    /// playlists and the video database hold only such videos)
    pub(crate) fn is_lyrics_video(&self, v: &Vid) -> bool {
        v.lyrics || self.vid.by_id.contains_key(&v.id) || self.vid.db_ids.contains(&v.id)
    }
    fn recently_mentioned(&self, id: &str) -> bool {
        self.vid.mentioned.get(id).is_some_and(|t| now_ms() - t < 10.0 * 60.0 * 1000.0)
    }
    /// "Just mentioned": titles of our playlists said a moment ago (8 at most, newest first)
    fn vid_mentioned(&self) -> Vec<Vid> {
        let mut m: Vec<&Vid> = self.vid.by_id.values().filter(|v| self.recently_mentioned(&v.id)).collect();
        m.sort_by(|a, b| {
            let (x, y) = (self.vid.mentioned.get(&a.id).copied().unwrap_or(0.0), self.vid.mentioned.get(&b.id).copied().unwrap_or(0.0));
            y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal)
        });
        m.into_iter().take(8).cloned().collect()
    }
    /// the tiles the view shows below "Just mentioned", each with whether it is outside our playlists
    fn vid_shown(&self) -> Vec<(Vid, bool)> {
        let mut out: Vec<(Vid, bool)> = Vec::new();
        let f = normalize(self.vid.input.trim());
        match self.vid.scope {
            Scope::Yt => {
                if let Yt::Done { videos, others, .. } = &self.vid.yt {
                    for v in videos.iter().filter(|v| self.is_lyrics_video(v)) {
                        out.push((v.clone(), !self.vid.by_id.contains_key(&v.id)));
                    }
                    if *others {
                        for v in videos.iter().filter(|v| !self.is_lyrics_video(v)) {
                            out.push((v.clone(), !self.vid.by_id.contains_key(&v.id)));
                        }
                    }
                }
            }
            Scope::Lists => {
                for v in self.vid.by_id.values().filter(|v| f.is_empty() || normalize(&v.title).contains(&f)).take(400) {
                    out.push((v.clone(), false));
                }
            }
            Scope::Db => {
                if let Some(db) = self.vid.db.as_ref().filter(|_| !f.is_empty()) {
                    for v in db.search(self.vid.input.trim(), Some(120)) {
                        let x = Vid::from_song_video(v);
                        let outside = !self.vid.by_id.contains_key(&x.id);
                        out.push((x, outside));
                    }
                }
            }
        }
        out.extend(self.vid_mentioned().into_iter().map(|v| (v, false)));
        out
    }
    /// titles of our playlists said (handleVideos' mentioned.set)
    pub(crate) fn vid_heard(&mut self, ids: &[String]) -> Task<Message> {
        let now = now_ms();
        for id in ids {
            self.vid.mentioned.insert(id.clone(), now);
        }
        self.want_thumbs(ids.to_vec())
    }

    pub(crate) fn vid_update(&mut self, m: VidMsg) -> Task<Message> {
        match m {
            VidMsg::Scope(sc) => {
                self.vid.scope = sc;
                self.vid_thumbs_for_view()
            }
            VidMsg::Lists => {
                self.vid.lists_open = !self.vid.lists_open;
                Task::none()
            }
            VidMsg::Url(v) => {
                self.vid.url = v;
                Task::none()
            }
            VidMsg::AddList => {
                let url = self.vid.url.trim().to_string();
                if url.is_empty() || self.vid.list_busy {
                    return Task::none();
                }
                self.vid.list_busy = true;
                self.post("/api/videos/add", json!({ "url": url }), |r| Message::Videos(VidMsg::AddListDone(r)))
            }
            VidMsg::AddListDone(r) => {
                self.vid.list_busy = false;
                match r {
                    Ok(r) => {
                        self.vid.url.clear();
                        let p = r.get("playlist").cloned().unwrap_or(Value::Null);
                        let (partial, partial_ar) = if truthy(p.get("partial")) { (" (YouTube only gave the newest 15.)", " (أعطى يوتيوب أحدث ١٥ فقط.)") } else { ("", "") };
                        let count = p.get("count").map(|c| c.to_string()).unwrap_or_else(|| "0".into());
                        self.info(either(format!("Added “{}”: {count} videos.{partial}", s(&p, "title")), format!("أُضيفت «{}» وفيها {}.{partial_ar}", s(&p, "title"), how_many(count.parse().unwrap_or(0), None))), "videos", Some(7000));
                    }
                    Err(e) => self.error(e, "videos", None),
                }
                Task::none()
            }
            VidMsg::AddDb => {
                let url = self.vid.url.trim().to_string();
                if url.is_empty() {
                    self.info("Paste the link of a YouTube playlist or channel first.", "videos", Some(5000));
                    return Task::none();
                }
                if self.vid.db_busy {
                    return Task::none();
                }
                self.vid.db_busy = true;
                self.post("/api/songs/add", json!({ "url": url }), |r| Message::Videos(VidMsg::AddDbDone(r)))
            }
            VidMsg::AddDbDone(r) => {
                self.vid.db_busy = false;
                match r {
                    Ok(r) => {
                        self.vid.url.clear();
                        let src = r.get("source").cloned().unwrap_or(Value::Null);
                        let count = src.get("count").map(|c| c.to_string()).unwrap_or_else(|| "0".into());
                        self.info(either(format!("Added “{}” to the video database: {count} videos.", s(&src, "title")), format!("أُضيفت «{}» إلى قاعدة بيانات الفيديوهات وفيها {}.", s(&src, "title"), how_many(count.parse().unwrap_or(0), None))), "videos", Some(7000));
                    }
                    Err(e) => self.error(e, "videos", None),
                }
                Task::none()
            }
            VidMsg::Refresh(id) => {
                // (its ↻ shows … until the lists come again)
                self.vid.refreshing.insert(id);
                self.post("/api/videos/refresh", Value::Null, |r| Message::Videos(VidMsg::RefreshDone(r)))
            }
            VidMsg::RefreshDone(r) => {
                if let Err(e) = r {
                    self.error(e, "videos", None);
                }
                Task::none()
            }
            VidMsg::Remove(id, title) => {
                self.frame.confirm = Some((either(format!("Remove the playlist “{title}”?"), format!("هل تريد حذف القائمة «{title}»؟")), Box::new(Message::Videos(VidMsg::RemoveYes(id)))));
                Task::none()
            }
            VidMsg::RemoveYes(id) => self.quiet("/api/videos/remove", json!({ "id": id })),
            VidMsg::DbRefresh(id) => {
                self.vid.refreshing.insert(format!("db:{id}"));
                let i2 = id.clone();
                self.post("/api/songs/refresh", json!({ "id": id }), move |r| Message::Videos(VidMsg::DbRefreshDone(i2, r)))
            }
            VidMsg::DbRefreshDone(id, r) => {
                self.vid.refreshing.remove(&format!("db:{id}"));
                if let Err(e) = r {
                    self.error(e, "videos", None);
                }
                Task::none()
            }
            VidMsg::DbRemove(id, title) => {
                self.frame.confirm = Some((either(format!("Take “{title}” out of the video database?"), format!("هل تريد إزالة «{title}» من قاعدة بيانات الفيديوهات؟")), Box::new(Message::Videos(VidMsg::DbRemoveYes(id)))));
                Task::none()
            }
            VidMsg::DbRemoveYes(id) => self.quiet("/api/songs/remove", json!({ "id": id })),
            VidMsg::DbOpen => {
                self.vid.db_open = !self.vid.db_open;
                Task::none()
            }
            VidMsg::Input(v) => {
                self.vid.input = v;
                // (our playlists and the video database as it is typed; YouTube when asked)
                if self.vid.scope != Scope::Yt { self.vid_thumbs_for_view() } else { Task::none() }
            }
            VidMsg::Word(w) => {
                // (put in at the end: the box keeps no cursor to put it at)
                let cur = self.vid.input.trim_end().to_string();
                self.vid.input = if cur.is_empty() { format!("{w} ") } else { format!("{cur} {w} ") };
                if self.vid.scope != Scope::Yt { self.vid_thumbs_for_view() } else { Task::none() }
            }
            VidMsg::Go => {
                let q = self.vid.input.trim().to_string();
                if self.vid.scope != Scope::Yt {
                    self.vid_thumbs_for_view()
                } else if !q.is_empty() {
                    self.youtube_search(q)
                } else {
                    Task::none()
                }
            }
            VidMsg::YtDone(seq, q, r) => {
                if seq != self.vid.yt_seq {
                    return Task::none();
                }
                self.vid.yt = match r {
                    Ok(r) => Yt::Done {
                        q,
                        videos: r.get("videos").and_then(Value::as_array).map(|a| a.iter().filter_map(Vid::from_json).collect()).unwrap_or_default(),
                        corrected: r.get("corrected").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string),
                        others: false,
                    },
                    Err(e) => Yt::Failed(e),
                };
                self.vid_thumbs_for_view()
            }
            VidMsg::Others => {
                if let Yt::Done { others, .. } = &mut self.vid.yt {
                    *others = !*others;
                }
                self.vid_thumbs_for_view()
            }
            VidMsg::Play(v) => self.play_video(&v, None),
            VidMsg::Plan(v) => {
                self.vid.planned.insert(v.id.clone());
                self.add_plan_items(vec![PlanItem::Video { id: v.id, title: v.title }])
            }
            VidMsg::Add(v) => {
                self.vid.adding.insert(v.id.clone());
                let id = v.id.clone();
                self.post("/api/videos/add", json!({ "url": format!("https://www.youtube.com/watch?v={}", v.id) }), move |r| Message::Videos(VidMsg::AddDone(id, r)))
            }
            VidMsg::AddDone(id, r) => {
                self.vid.adding.remove(&id);
                match r {
                    Ok(_) => {
                        self.vid.added.insert(id);
                    }
                    Err(e) => self.error(e, "videos", Some(6000)),
                }
                Task::none()
            }
            VidMsg::Open(id) => {
                let sh = self.shell.clone();
                let url = watch_url(&id);
                crate::net::bg(move || {
                    sh.open_external(&url);
                    Message::Noop
                })
            }
            VidMsg::Detect(on) => self.save_settings(json!({ "videoDetect": on })),
            VidMsg::Thumbs(list) => {
                for (id, b) in list {
                    if let Some((w, h, px)) = b {
                        self.vid.thumbs.insert(id, image::Handle::from_rgba(w, h, px));
                    }
                }
                Task::none()
            }
            VidMsg::Songs(Ok(Shared(x))) => {
                let (sources, index, ids) = (x.0.clone(), x.1.clone(), x.2.clone());
                self.vid.sources = sources;
                let idx = index;
                self.vid.db = Some(idx.clone());
                self.vid.db_ids = ids;
                self.brain.video_db(idx);
                self.vid.refreshing.retain(|k| !k.starts_with("db:"));
                self.vid_thumbs_for_view()
            }
            // (the lists stay as they were)
            VidMsg::Songs(Err(_)) => Task::none(),
        }
    }

    /// the tab's state in short (Console::probe)
    pub(crate) fn vid_probe(&self) -> Value {
        let yt = match &self.vid.yt {
            Yt::None => json!(null),
            Yt::Searching => json!("searching"),
            Yt::Failed(e) => json!({ "error": e }),
            Yt::Done { q, videos, corrected, others } => json!({ "q": q, "n": videos.len(), "corrected": corrected, "others": others }),
        };
        json!({ "scope": format!("{:?}", self.vid.scope), "lists": self.vid.by_id.len(), "db": self.vid.db.as_ref().map(|d| d.size()).unwrap_or(0),
            "sources": self.vid.sources.len(), "yt": yt, "input": self.vid.input, "head": self.vid_head(),
            "tiles": self.vid_shown().iter().map(|(v, o)| format!("{}{}", v.id, if *o { "+" } else { "" })).collect::<Vec<_>>(),
            "mentioned": self.vid_mentioned().iter().map(|v| v.id.clone()).collect::<Vec<_>>(),
            "thumbs": self.vid.thumbs.len(), "busy": [self.vid.list_busy, self.vid.db_busy] })
    }

    // ================================================================== the view (index.html 258-296)
    pub(crate) fn videos_view(&self) -> El<'_> {
        let vm = |m: VidMsg| Message::Videos(m);
        // .choose: a list's name, and how many it holds, dimmed
        let scope = |label: &str, n: String, sc: Scope| -> (El<'_>, bool, Message) {
            let on = self.vid.scope == sc;
            let mut r: Vec<El> = vec![words(t(label), th::SMALL, if on { 600 } else { 400 }, if on { th::TEXT } else { th::SOFT }).into()];
            if !n.is_empty() {
                r.push(muted(n).into());
            }
            if aca_ui::i18n::is_rtl() {
                r.reverse();
            }
            (row(r).spacing(3).into(), on, vm(VidMsg::Scope(sc)))
        };
        let lists_n = if self.vid.by_id.is_empty() { String::new() } else { self.vid.by_id.len().to_string() };
        let db_n = self.vid.db.as_ref().map(|d| d.size()).filter(|&n| n > 0).map(thousands).unwrap_or_default();
        let left: Vec<El> = vec![
            words(t("Videos"), 15.0, 600, th::TEXT).into(),
            chooser(vec![scope("YouTube", String::new(), Scope::Yt), scope("Our playlists", lists_n, Scope::Lists), scope("Video database", db_n, Scope::Db)], false),
        ];
        let right: Vec<El> = vec![
            tip(check_inline(self.sb_not_false("videoDetect"), "Listen for our playlists' titles", |on| Message::Videos(VidMsg::Detect(on))), "Notice when a title from our playlists is said"),
            ibtn("plus", "Playlists and channels", Btn::Normal, true, Some(vm(VidMsg::Lists))),
        ];
        let mut body = column![];
        if self.vid.lists_open {
            body = body.push(at_most(0.42, self.vid_lists()));
        }
        body = body.push(self.vid_form());
        let ment = self.vid_mentioned();
        if !ment.is_empty() {
            // .video-mentioned
            let tiles: Vec<(Vid, bool)> = ment.into_iter().map(|v| (v, false)).collect();
            let grid = container(scroll(self.tile_grid(tiles, true))).max_height(220);
            let boxed = container(column![words(t("Just mentioned"), th::SMALL, 600, th::GOLD), grid].spacing(8))
                .padding(Padding { top: 11.0, right: 13.0, bottom: 13.0, left: 13.0 })
                .width(Length::Fill)
                .style(|_| th::boxed(Color { a: 0.06, ..th::GOLD }, th::GOLD_LINE, th::R));
            body = body.push(container(boxed).padding(Padding { top: 0.0, right: 16.0, bottom: 12.0, left: 16.0 }));
        }
        let results = scroll(container(self.vid_results()).padding(Padding { top: 0.0, right: 16.0, bottom: 16.0, left: 16.0 }).width(Length::Fill)).height(Length::Fill);
        body = body.push(results);
        panel_of(column![head_wrap(left, right, th::PANEL_HEAD_H), body].into())
    }
    /// .hymn-lists: Playlists and channels: the link box, our playlists, the video database's lists
    fn vid_lists(&self) -> El<'_> {
        let vm = |m: VidMsg| Some(Message::Videos(m));
        let form = row![
            field_h("Paste a YouTube playlist, video or channel link", &self.vid.url, |v| Message::Videos(VidMsg::Url(v)), 32.0).on_submit(Message::Videos(VidMsg::AddList)),
            tip(
                tbtn(if self.vid.list_busy { "Loading…" } else { "Add to our playlists" }, Btn::Normal, true, (!self.vid.list_busy).then_some(Message::Videos(VidMsg::AddList))),
                "Its titles are listened for, and a hymn plays when it is announced"
            ),
            tip(
                tbtn(if self.vid.db_busy { "Reading the list…" } else { "Add to the video database" }, Btn::Ghost, true, (!self.vid.db_busy).then_some(Message::Videos(VidMsg::AddDb))),
                "Searched when a hymn is not in our playlists. Never plays by itself."
            ),
        ]
        .spacing(8);
        let mut rows = column![].spacing(4);
        for p in &self.vid.lists {
            let id = s(p, "id").to_string();
            let n = p.get("videos").and_then(Value::as_array).map_or(0, Vec::len);
            let what = how_many(n as u64, truthy(p.get("partial")).then_some((" (YouTube gave the newest 15 only)", " (أعطى يوتيوب أحدث ١٥ فقط)")));
            let re = if self.vid.refreshing.contains(&id) { "…" } else { "↻" };
            rows = rows.push(list_row(s(p, "title"), what, s(p, "error"), re, "Remove this playlist", vm(VidMsg::Refresh(id.clone())), vm(VidMsg::Remove(id.clone(), s(p, "title").into()))));
        }
        let mut c = column![form].spacing(10);
        if !self.vid.lists.is_empty() {
            c = c.push(rows);
        }
        if !self.vid.sources.is_empty() {
            let n = self.vid.db.as_ref().map(|d| d.size()).unwrap_or(0);
            let k = self.vid.sources.len();
            let sum = format!(
                "Video database: {} hymns from {k} {}. Searched when an announced hymn is not in your playlists, and by the box below.",
                thousands(n),
                if k == 1 { "list" } else { "lists" }
            );
            let mut db = column![summary(&sum, self.vid.db_open, th::SMALL, 400, (th::MUTED, th::TEXT), Message::Videos(VidMsg::DbOpen))];
            if self.vid.db_open {
                let mut rows = column![].spacing(4).padding(Padding { top: 6.0, right: 0.0, bottom: 0.0, left: 14.0 });
                for p in &self.vid.sources {
                    let id = s(p, "id").to_string();
                    let count = p.get("count").and_then(Value::as_u64).unwrap_or(0);
                    let what = how_many(count, (s(p, "kind") == "channel").then_some((" (a channel)", " (قناة)")));
                    let re = if self.vid.refreshing.contains(&format!("db:{id}")) { "…" } else { "↻" };
                    rows = rows.push(list_row(s(p, "title"), what, s(p, "error"), re, "Take this list out of the video database", vm(VidMsg::DbRefresh(id.clone())), vm(VidMsg::DbRemove(id.clone(), s(p, "title").into()))));
                }
                db = db.push(rows);
            }
            c = c.push(db);
        }
        let inner = scroll(container(c).padding([12, 16]).width(Length::Fill));
        column![container(inner).width(Length::Fill).style(|_| container::background(Color::from_rgb8(0x12, 0x13, 0x16))), rule_in(th::LINE)].into()
    }
    /// the search form (.hymn-search): the box with + ترنيمه / + كلمه ولحن, and Search (Find)
    fn vid_form(&self) -> El<'_> {
        let hint = match self.vid.scope {
            Scope::Yt => "Search YouTube: a hymn's name, ترنيمة…",
            Scope::Lists => "Search our playlists…",
            Scope::Db => "Search the video database…",
        };
        // .yt-words button
        let word = |w: &'static str| -> El<'_> {
            let one = |over: bool| -> El<'_> {
                let ink = if over { th::TEXT } else { th::SOFT };
                let bg = if over { th::HOVER } else { th::RAISED };
                button(container(para(format!("+ {w}")).font(plex_ar(400)).size(13.0).color(ink).dir(ui_dir()).width(Length::Shrink)).height(Length::Fill).align_y(Alignment::Center))
                    .height(30)
                    .padding([0, 11])
                    .style(move |_, _| th::plain_button(bg, th::LINE_2, 3.0, ink))
                    .on_press(Message::Videos(VidMsg::Word(w)))
                    .into()
            };
            hover(one(false), one(true))
        };
        let typed = bare(hint, &self.vid.input, |v| Message::Videos(VidMsg::Input(v))).on_submit(Message::Videos(VidMsg::Go)).font(plex_ar(400)).size(16.0);
        let find = search_box(vec![icon("search", 15.0, th::MUTED), typed.into(), row![word("ترنيمه"), word("كلمه ولحن")].spacing(6).into()], 44.0);
        let go = big(Btn::Primary).h(44.0).px(20.0).of(&[Bit::T(if self.vid.scope == Scope::Yt { "Search" } else { "Find" })], Some(Message::Videos(VidMsg::Go)));
        container(row![find, go].spacing(8)).padding(Padding { top: 14.0, right: 16.0, bottom: 10.0, left: 16.0 }).into()
    }
    /// the line over the tiles (a tile-head), or None
    fn vid_head(&self) -> Option<String> {
        let q = self.vid.input.trim();
        let f = normalize(q);
        match self.vid.scope {
            Scope::Yt => match &self.vid.yt {
                Yt::Done { q, videos, corrected, .. } => {
                    let lyr = videos.iter().filter(|v| self.is_lyrics_video(v)).count();
                    let mut h = format!("{lyr} with the words and music for “{}”", corrected.as_deref().unwrap_or(q));
                    if corrected.is_some() {
                        h.push_str(&either(format!(" (YouTube had nothing for “{q}” and searched this instead)"), format!(" (لم يجد يوتيوب شيئًا عن «{q}» فبحث عن هذا)")));
                    }
                    Some(h)
                }
                _ => None,
            },
            Scope::Lists => {
                let all = self.vid.by_id.len();
                if all == 0 {
                    return None;
                }
                Some(if f.is_empty() {
                    format!("All {all} in our playlists")
                } else {
                    let n = self.vid.by_id.values().filter(|v| normalize(&v.title).contains(&f)).count();
                    format!("{n} of the {all} in our playlists match “{q}”")
                })
            }
            Scope::Db => {
                let db = self.vid.db.as_ref().filter(|d| d.size() > 0)?;
                if f.is_empty() {
                    return None;
                }
                let n = db.search(q, Some(120)).len();
                Some(format!("{n}{} in the video database for “{q}”", if n == 120 { "+" } else { "" }))
            }
        }
    }
    /// what was found (renderVideoList, renderYt)
    fn vid_results(&self) -> El<'_> {
        let mut c = column![].spacing(10);
        if let Some(h) = self.vid_head() {
            c = c.push(snug(note(&h)));
        }
        let f = normalize(self.vid.input.trim());
        let n_ment = self.vid_mentioned().len();
        let mut shown = self.vid_shown();
        shown.truncate(shown.len().saturating_sub(n_ment));
        // (.tile-area .empty: 20 px above and under)
        let said = |parts: &[(&str, bool)]| -> El<'_> { container(rich(parts, th::FONT_SIZE, th::MUTED)).padding([20, 2]).width(Length::Fill).into() };
        match self.vid.scope {
            Scope::Yt => match &self.vid.yt {
                Yt::None => {
                    return said(&[
                        ("Search YouTube for a hymn: the results fill this space.", false),
                        (" ", false),
                        ("+ ترنيمه", true),
                        (" and ", false),
                        ("+ كلمه ولحن", true),
                        (" add those words to the search.", false),
                    ]);
                }
                Yt::Searching => return said(&[("Searching YouTube…", false)]),
                Yt::Failed(e) => return said(&[(&format!("YouTube search didn't work: {e}"), false)]),
                Yt::Done { videos, others, .. } => {
                    if videos.is_empty() {
                        return c.push(said(&[("Nothing found.", false)])).into();
                    }
                    let lyr: Vec<(Vid, bool)> = shown.iter().filter(|(v, _)| self.is_lyrics_video(v)).cloned().collect();
                    let other: Vec<(Vid, bool)> = shown.iter().filter(|(v, _)| !self.is_lyrics_video(v)).cloned().collect();
                    let n_other = videos.iter().filter(|v| !self.is_lyrics_video(v)).count();
                    if lyr.is_empty() {
                        c = c.push(said(&[
                            ("None of what YouTube found has the words and music (كلمة ولحن, موسيقى, كلمات…). Add", false),
                            (" ", false),
                            ("كلمه ولحن", true),
                            (" ", false),
                            ("to the search, or look at the other videos below.", false),
                        ]));
                    }
                    c = c.push(self.tile_grid(lyr, false));
                    if n_other > 0 {
                        let label = if *others {
                            either(format!("Hide the {n_other} other videos"), format!("أخفِ الفيديوهات الأخرى ({n_other})"))
                        } else {
                            either(
                                format!("Show {n_other} other {} (singers' recordings: not words and music)", if n_other == 1 { "video" } else { "videos" }),
                                format!("اعرض الفيديوهات الأخرى ({n_other}): تسجيلات للمرنمين، لا كلمات وموسيقى"),
                            )
                        };
                        c = c.push(tbtn(&label, Btn::Ghost, true, Some(Message::Videos(VidMsg::Others))));
                        if *others {
                            c = c.push(self.tile_grid(other, false));
                        }
                    }
                }
            },
            Scope::Lists => {
                if self.vid.by_id.is_empty() {
                    return said(&[
                        ("No playlists yet. Press", false),
                        (" ", false),
                        ("Playlists and channels", true),
                        (" ", false),
                        ("above and paste a YouTube playlist link. Its titles are saved on this PC, and when one of them is said it comes up under Live.", false),
                    ]);
                }
                if shown.is_empty() {
                    return c.push(said(&[("No title in our playlists matches that. Look in the video database or on YouTube.", false)])).into();
                }
                c = c.push(self.tile_grid(shown, false));
            }
            Scope::Db => {
                let n = self.vid.db.as_ref().map(|d| d.size()).unwrap_or(0);
                if n == 0 {
                    return said(&[
                        ("The video database is empty. Press", false),
                        (" ", false),
                        ("Playlists and channels", true),
                        (" ", false),
                        ("above, paste the link of a YouTube playlist or channel and choose", false),
                        (" ", false),
                        ("Add to the video database", true),
                        (": its titles are kept here to search, and nothing in it plays by itself.", false),
                    ]);
                }
                if f.is_empty() {
                    return said(&[(&format!("Type a hymn's name above to search the {} titles in the video database.", thousands(n)), false)]);
                }
                if shown.is_empty() {
                    return c.push(said(&[("Nothing in the video database begins like that.", false)])).into();
                }
                c = c.push(self.tile_grid(shown, false));
            }
        }
        c.into()
    }
    /// .tile-grid: columns of 210 px at least, 16 px between the rows and 14 between the columns
    pub(crate) fn tile_grid(&self, tiles: Vec<(Vid, bool)>, recent: bool) -> El<'_> {
        auto_grid(tiles.iter().map(|(v, outside)| self.video_tile(v, *outside, recent || self.recently_mentioned(&v.id))).collect(), 210.0, [14.0, 16.0])
    }
    /// .tile (videoTile): its picture (click: play it on screen) with its length and "On screen", its title, and buttons
    fn video_tile(&self, v: &Vid, outside: bool, recent: bool) -> El<'_> {
        let playing = self.scr.playing.as_deref() == Some(v.id.as_str());
        let pic: El = match self.vid.thumbs.get(&v.id) {
            Some(h) => image(h.clone()).width(Length::Fill).height(Length::Fill).content_fit(ContentFit::Cover).border_radius(th::R).into(),
            None => Space::new().width(Length::Fill).height(Length::Fill).into(),
        };
        let mut layers: Vec<El> = vec![pic];
        if !v.duration.is_empty() {
            let d = chip(&v.duration, 500, Color::from_rgb8(0xf1, 0xf2, 0xf4), Color { a: 0.8, ..Color::BLACK }, [1.0, 5.0]);
            layers.push(container(d).width(Length::Fill).height(Length::Fill).align_x(Alignment::End).align_y(Alignment::End).padding(6).into());
        }
        if playing {
            layers.push(container(chip("On screen", 700, th::ON_GOLD, th::GOLD, [2.0, 7.0])).padding(6).into());
        }
        let pic = container(stack(layers)).width(Length::Fill).height(Length::Fill).style(|_| th::boxed(Color::BLACK, Color::TRANSPARENT, th::R));
        let pic = button(aspect(16.0 / 9.0, pic)).width(Length::Fill).padding(0).style(|_, _| button::Style::default()).on_press(Message::Videos(VidMsg::Play(v.clone())));
        let title = container(clamp(v.title.clone(), 2, |x| para(x).font(plex_ar(500)).size(14.0).line_height(1.5).color(th::TEXT).width(Length::Fill))).height(42);
        let d = [if recent { t("mentioned just now") } else { String::new() }, if v.channel.is_empty() { v.playlist.clone() } else { v.channel.clone() }]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let ib = |ic: &'static str, on: bool, said: &str, m: Option<Message>| tip(icon_btn(ic, 28.0, if on { th::GOLD } else { th::SOFT }, Tone::FULL, m), said);
        let mut foot = row![clamp(d, 1, |x| muted(x).dir(Dir::Auto).width(Length::Fill))].spacing(6).align_y(Alignment::Center);
        let planned = self.vid.planned.contains(&v.id);
        foot = foot.push(ib("list", planned, if planned { "In the plan" } else { "Add it to the service plan" }, Some(Message::Videos(VidMsg::Plan(v.clone())))));
        if outside {
            let added = self.vid.added.contains(&v.id);
            let off = self.vid.adding.contains(&v.id) || added;
            let said = if added { "In our playlists" } else { "Add it to our playlists, so it is listened for and plays when it is announced" };
            foot = foot.push(ib("plus", added, said, (!off).then(|| Message::Videos(VidMsg::Add(v.clone())))));
        }
        foot = foot.push(ib("external", false, "Open it on YouTube", Some(Message::Videos(VidMsg::Open(v.id.clone())))));
        foot = foot.push(tip(small(Btn::Strong).px(9.0).of(&[Bit::T("Play")], Some(Message::Videos(VidMsg::Play(v.clone())))), "Play it on screen"));
        let line = if recent && !playing {
            Color { a: 0.55, ..th::CORAL }
        } else if playing {
            th::GOLD
        } else {
            Color::TRANSPARENT
        };
        let bg = if playing { Color { a: 0.06, ..th::GOLD } } else { Color::TRANSPARENT };
        let tile = container(column![tip(pic, "Play it on screen"), title, foot].spacing(7)).padding(7).width(Length::Fill).style(move |_| th::boxed(bg, line, th::RADIUS));
        if playing { tile.into() } else { under_mouse(tile, crate::lyrics::TILE_OVER, th::RADIUS) }
    }
}

/// "15 videos (a channel)", in Arabic too; more: what is said after it, in both
fn how_many(n: u64, more: Option<(&str, &str)>) -> String {
    let (en, ar) = more.unwrap_or_default();
    if !aca_ui::i18n::is_rtl() {
        return format!("{n} videos{en}");
    }
    let said = match (n, n % 100) {
        (0, _) => "لا فيديوهات".into(),
        (1, _) => "فيديو واحد".into(),
        (2, _) => "فيديوهان".into(),
        (_, 3..=10) => format!("{n} فيديوهات"),
        _ => format!("{n} فيديو"),
    };
    format!("{said}{ar}")
}
/// .playlist-row: a list's title, how many it holds, its error, ↻ and ✕
fn list_row<'a>(title: &str, what: String, err: &str, re: &str, rm_said: &str, on_re: Option<Message>, on_rm: Option<Message>) -> El<'a> {
    let small = |label: &str, said: &str, m: Option<Message>| -> El<'a> {
        let one = |over: bool| -> El<'a> {
            let (ink, line) = if over { (th::TEXT, Color::from_rgb8(0x3a, 0x3e, 0x45)) } else { (th::MUTED, th::LINE_2) };
            button(muted(label.to_string()).color(ink)).padding([2, 9]).style(move |_, _| th::plain_button(Color::TRANSPARENT, line, 3.0, ink)).on_press_maybe(m.clone()).into()
        };
        tip(hover(one(false), one(true)), said)
    };
    let name = container(clamp(title, 1, |x| words(x, th::SMALL, 500, th::TEXT).dir(Dir::Auto))).max_width(480);
    let mut r = row![name, muted(what)].spacing(8).align_y(Alignment::Center);
    if !err.is_empty() {
        r = r.push(row![container(icon("warn", 11.0, th::RED_TEXT)).padding(Padding { top: 3.0, ..Padding::ZERO }), words(err.to_string(), th::SMALL, 400, th::RED_TEXT).width(Length::Fill)].spacing(3).width(Length::Fill));
    }
    r.push(small(re, "Read the list again from YouTube", on_re)).push(small("✕", rm_said, on_rm)).padding([3, 0]).into()
}
