//! Lyrics: the song database (Tasbe7na's, data\lyrics.json), found by a song's name or words (forgiving spelling and
//! word order), shown a slide at a time in the order sung (app.js 2196-2254 loadLyrics, 2284-2446 lyText / renderLyrics /
//! songSearch / chooseSong / renderSongSlides / showSlide / stepSlide, 2575-2608 importLyrics / wireLyrics; index.html
//! 226-252). The slides' and titles' indexes are built off the interface thread and handed to the Brain (SongLines).
use crate::model::{Lyrics, Slide, Song, no_rep, rep_of, s, slide_by_src, song_slides, thousands, truthy};
use crate::ui::*;
use crate::{Console, Message, Shared, Timer, View};
use aca_quotes::{FuzzyQuoteIndex, SearchOpts, Tokenizer};
use aca_text::normalize;
use aca_ui::i18n::t;
use aca_ui::theme::{self as th, Btn};
use aca_ui::{Align, Dir, Span, fonts, para};
use iced::widget::{Row, Space, button, column, container, row, stack};
use iced::{Alignment, Color, Length, Padding, Task};
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// the song chosen (lySel): its slides in the order sung, and the slide a search found its words in (its place in the
/// database)
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LySel {
    pub id: i64,
    pub slides: Vec<Slide>,
    pub found: Option<usize>,
}

/// a slide put up by Follow the song (autoStep): the arrows pressed as it is made are that same move
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AutoStep {
    pub id: i64,
    pub from: Option<usize>,
    pub to: usize,
    pub at: Instant,
}

pub(crate) struct LyUi {
    pub lyrics: Option<Arc<Lyrics>>,
    /// every slide's words (lyIndex) and every song's name (lyTitles), forgiving spelling
    pub index: Option<Arc<FuzzyQuoteIndex>>,
    pub titles: Option<Arc<FuzzyQuoteIndex>>,
    /// lyrics.json's passes (the song clock's patterns), for the Brain once the slides' index is in
    pub passes: Value,
    /// one load at a time (lyLoading, lyAgain, lyFails); gen: the songs the indexes being built are of
    pub loading: bool,
    pub again: bool,
    pub fails: u32,
    pub load_no: u64,
    /// what the status said (#lyImport, #lyImportText, #lyImportBtn, #lySearchBox, #lyReplace hidden or not)
    pub import_hidden: bool,
    pub import_text_hidden: bool,
    pub import_btn_hidden: bool,
    pub import_btn_off: bool,
    pub import_note: String,
    pub search_hidden: bool,
    pub replace_hidden: bool,
    /// "2,458 songs"
    pub count: String,
    pub search: String,
    /// the line over the results (#lySum)
    pub sum: String,
    /// the same in Arabic (empty: the table of words has it)
    pub sum_ar: String,
    /// the results: (the song's place in the list, the slide with the words: its place in the database, -1 by its name)
    pub rows: Vec<(usize, i64)>,
    pub sel: Option<LySel>,
    pub auto_step: Option<AutoStep>,
    /// the slides' list: how far it is scrolled and how tall it shows (for scrolling a slide into view)
    pub scroll_y: f32,
    pub view_h: f32,
}
impl Default for LyUi {
    fn default() -> Self {
        LyUi {
            lyrics: None,
            index: None,
            titles: None,
            passes: Value::Null,
            loading: false,
            again: false,
            fails: 0,
            load_no: 0,
            import_hidden: true,
            import_text_hidden: false,
            import_btn_hidden: false,
            import_btn_off: false,
            import_note: String::new(),
            search_hidden: false,
            replace_hidden: true,
            count: String::new(),
            search: String::new(),
            sum: String::new(),
            sum_ar: String::new(),
            rows: Vec::new(),
            sel: None,
            auto_step: None,
            scroll_y: 0.0,
            view_h: 520.0,
        }
    }
}

#[derive(Debug, Clone)]
pub enum LyMsg {
    /// /api/lyrics/status
    Status(Result<Value, String>),
    /// /api/lyrics read and made ready (the songs, lyrics.json's passes)
    Loaded(Result<Shared<Lyrics>, String>, Value),
    /// the slides' and titles' indexes of the songs of load `gen`
    Indexed(u64, Shared<FuzzyQuoteIndex>, Shared<FuzzyQuoteIndex>),
    /// /api/song-passes: this church's own singing
    ChurchPasses(Value),
    /// the search box (renderLyrics 180 ms after the last key)
    Search(String),
    /// a result: the song's place in the list and the slide found (-1: by its name)
    Choose(usize, i64),
    /// a slide of the song chosen clicked
    Slide(usize),
    /// Show from the start
    Start,
    /// YouTube: كلمه ولحن
    Youtube,
    /// Song database… / Choose the song database…
    Import,
    ImportPicked(Option<PathBuf>),
    Imported(Result<Value, String>),
    ShowFailed(String),
    Scrolled(f32, f32),
}

/// lyText: a song's words, normalized
pub(crate) fn ly_text(s: &Song) -> String {
    normalize(&s.verses.iter().map(|v| v.1.iter().map(|l| l.iter().map(|x| no_rep(x)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" "))
}
/// a slide's words, normalized, without their « ×N»
fn slide_words(sl: &[String]) -> String {
    normalize(&sl.iter().map(|x| no_rep(x)).collect::<Vec<_>>().join(" "))
}
/// the first slide whose words hold f (normalized) just as typed: its place, or -1 (exactSlide)
pub(crate) fn exact_slide(s: &Song, f: &str) -> i64 {
    let mut k = 0;
    for v in &s.verses {
        for sl in &v.1 {
            if slide_words(sl).contains(f) {
                return k;
            }
            k += 1;
        }
    }
    -1
}
/// /api/lyrics's songs, ready to search
pub(crate) fn lyrics_from(j: &Value) -> Lyrics {
    let songs: Vec<Song> = j.get("songs").and_then(Value::as_array).map(|a| a.iter().filter_map(Song::from_json).collect()).unwrap_or_default();
    let by_id = songs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    let text = songs.iter().map(ly_text).collect();
    Lyrics { songs, by_id, text }
}
/// a slide's place in the list (its lines at 18 px × 1.85, the tag beside them, padding and border), to scroll to it
fn slide_tops(slides: &[Slide]) -> Vec<(f32, f32)> {
    let mut y = 12.0;
    slides
        .iter()
        .map(|sl| {
            let h = 26.0 + (sl.lines.len().max(1) as f32 * 18.0 * 1.85).max(if sl.tag.is_empty() { 16.0 } else { 42.0 });
            let at = (y, h);
            y += h + 8.0;
            at
        })
        .collect()
}

impl Console {
    // ------------------------------------------------------------------ loading (loadLyrics, app.js 2204-2255)
    pub(crate) fn load_lyrics(&mut self) -> Task<Message> {
        if self.ly.loading {
            self.ly.again = true;
            return Task::none();
        }
        self.ly.loading = true;
        self.cancel(Timer::LyRetry);
        self.get("/api/lyrics/status", |r| Message::Lyrics(LyMsg::Status(r)))
    }
    /// the end of a load: another asked for meanwhile goes now
    fn ly_done(&mut self) -> Task<Message> {
        self.ly.loading = false;
        if self.ly.again {
            self.ly.again = false;
            return self.load_lyrics();
        }
        Task::none()
    }
    fn ly_status(&mut self, st: Value) -> Task<Message> {
        let (importing, have) = (truthy(st.get("importing")), truthy(st.get("have")));
        // (being made ready: asked again until they are)
        if importing {
            self.after(2000, Timer::LyRetry);
        }
        // a newer copy being added: the songs as they are until it is ready
        if importing && have && self.ly.lyrics.is_some() {
            return self.ly_done();
        }
        let busy = importing;
        self.ly.import_hidden = have;
        self.ly.import_text_hidden = busy;
        self.ly.import_btn_hidden = busy;
        if busy {
            self.ly.import_note = "Getting the songs ready: a few seconds…".into();
        } else if !have {
            let e = s(&st, "error");
            self.ly.import_note = if e.is_empty() { String::new() } else { either(format!("The song database could not be read: {e}"), format!("تعذّرت قراءة قاعدة بيانات الترانيم: {e}")) };
        }
        self.ly.search_hidden = !have;
        self.ly.replace_hidden = !have;
        if !have {
            self.ly.lyrics = None;
            self.ly.index = None;
            self.ly.titles = None;
            self.brain.lyrics_gone();
            self.ly.count.clear();
            self.render_lyrics();
            return self.ly_done();
        }
        let c = self.client.clone();
        crate::net::bg(move || {
            let r = c.get_bytes("/api/lyrics").and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()));
            match r {
                Ok(j) => {
                    let passes = j.get("passes").cloned().filter(|p| p.is_object()).unwrap_or_else(|| json!({}));
                    Message::Lyrics(LyMsg::Loaded(Ok(Shared(Arc::new(lyrics_from(&j)))), passes))
                }
                Err(e) => Message::Lyrics(LyMsg::Loaded(Err(e), Value::Null)),
            }
        })
    }
    fn ly_loaded(&mut self, ly: Arc<Lyrics>, passes: Value) -> Task<Message> {
        self.ly.lyrics = Some(ly.clone());
        // (the indexes were of the songs before: made again below)
        self.ly.index = None;
        self.ly.titles = None;
        self.ly.fails = 0;
        self.ly.load_no += 1;
        self.ly.count = format!("{} songs", thousands(ly.songs.len()));
        self.ly.passes = passes;
        let church = self.get("/api/song-passes", |r| match r {
            Ok(p) => Message::Lyrics(LyMsg::ChurchPasses(p)),
            Err(_) => Message::Noop,
        });
        self.render_lyrics();
        // every slide's words, to notice a song being sung, and the songs' names for the search boxes (a few seconds)
        let g = self.ly.load_no;
        let build = crate::net::bg(move || {
            let mut list: Vec<(i64, i64, i64, String)> = Vec::new();
            for (si, s) in ly.songs.iter().enumerate() {
                let mut k = 0;
                for v in &s.verses {
                    for sl in &v.1 {
                        list.push((si as i64, k, 0, sl.iter().map(|x| no_rep(x)).collect::<Vec<_>>().join(" ")));
                        k += 1;
                    }
                }
            }
            let mut fi = FuzzyQuoteIndex::new(Tokenizer::Arabic);
            fi.build_from(list.iter().map(|(a, b, c, t)| (*a, *b, *c, t.as_str())));
            let mut ti = FuzzyQuoteIndex::new(Tokenizer::Arabic);
            ti.build_from(ly.songs.iter().enumerate().map(|(si, s)| (si as i64, -1, 0, s.title.as_str())));
            Message::Lyrics(LyMsg::Indexed(g, Shared(Arc::new(fi)), Shared(Arc::new(ti))))
        });
        Task::batch([church, build])
    }

    pub(crate) fn ly_update(&mut self, m: LyMsg) -> Task<Message> {
        match m {
            LyMsg::Status(Err(_)) => {
                if self.ly.lyrics.is_none() {
                    self.after(3000, Timer::LyRetry);
                }
                self.ly_done()
            }
            LyMsg::Status(Ok(st)) => self.ly_status(st),
            LyMsg::Loaded(Ok(Shared(ly)), passes) => self.ly_loaded(ly, passes),
            LyMsg::Loaded(Err(e), _) => {
                self.error(either(format!("The song database could not be read: {e}"), format!("تعذّرت قراءة قاعدة بيانات الترانيم: {e}")), "lyrics", Some(8000));
                if self.ly.lyrics.is_none() {
                    self.ly.fails += 1;
                    if self.ly.fails <= 5 {
                        self.after(5000, Timer::LyRetry);
                    }
                }
                self.ly_done()
            }
            LyMsg::Indexed(g, Shared(fi), Shared(ti)) => {
                if g == self.ly.load_no {
                    if let Some(ly) = self.ly.lyrics.clone() {
                        self.ly.index = Some(fi.clone());
                        self.ly.titles = Some(ti);
                        let passes = self.ly.passes.clone();
                        self.brain.lyrics(ly, fi, &passes);
                        if self.view == View::Lyrics && !self.ly.search.trim().is_empty() {
                            self.render_lyrics();
                        }
                    }
                }
                self.ly_done()
            }
            LyMsg::ChurchPasses(p) => {
                self.brain.church_passes(&p);
                Task::none()
            }
            LyMsg::Search(v) => {
                self.ly.search = v;
                self.after(180, Timer::LySearch);
                Task::none()
            }
            LyMsg::Choose(si, src) => {
                let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.songs.get(si)).cloned() else { return Task::none() };
                self.choose_song(&song, usize::try_from(src).ok());
                self.ly_scroll_found()
            }
            LyMsg::Slide(i) => {
                let Some(sel) = self.ly.sel.clone() else { return Task::none() };
                let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.get(sel.id)).cloned() else { return Task::none() };
                self.post_slide(&song, &sel.slides, i, "operator")
            }
            LyMsg::Start => {
                let Some(sel) = self.ly.sel.clone() else { return Task::none() };
                let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.get(sel.id)).cloned() else { return Task::none() };
                self.post_slide(&song, &sel.slides, 0, "operator")
            }
            LyMsg::Youtube => {
                let title = self.ly.sel.as_ref().and_then(|x| self.ly.lyrics.as_ref().and_then(|l| l.get(x.id))).map(|s| s.title.clone());
                match title {
                    Some(title) => self.open_hymn_search(&format!("{title} كلمه ولحن")),
                    None => Task::none(),
                }
            }
            LyMsg::Import => {
                let sh = self.shell.clone();
                crate::net::bg(move || Message::Lyrics(LyMsg::ImportPicked(sh.pick_song_db())))
            }
            LyMsg::ImportPicked(None) => Task::none(),
            LyMsg::ImportPicked(Some(p)) => {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                self.ly.import_hidden = false;
                let mb = (size as f64 / 1e6).round() as i64;
                self.ly.import_note = either(format!("Adding “{name}” ({mb} MB): this takes a few seconds…"), format!("جارٍ إضافة «{name}» ({mb} ميجابايت)، ويستغرق ذلك بضع ثوانٍ…"));
                self.ly.import_btn_off = true;
                let base = self.client.base().to_string();
                crate::net::bg(move || {
                    let r = std::fs::read(&p)
                        .map_err(|e| e.to_string())
                        .and_then(|bytes| crate::net::upload(&base, "/api/lyrics/import", &name, "application/octet-stream", &bytes));
                    Message::Lyrics(LyMsg::Imported(r))
                })
            }
            LyMsg::Imported(r) => {
                self.ly.import_btn_off = false;
                match r {
                    Ok(j) => {
                        self.ly.import_note.clear();
                        let n = crate::model::num(j.get("count")).unwrap_or(0).max(0) as usize;
                        self.info(format!("Added the song database: {} songs.", thousands(n)), "lyrics", Some(6000));
                    }
                    Err(e) => self.ly.import_note = either(format!("It could not be added: {e}"), format!("تعذّرت الإضافة: {e}")),
                }
                Task::none()
            }
            LyMsg::ShowFailed(e) => {
                self.error(e, "lyrics", Some(5000));
                Task::none()
            }
            LyMsg::Scrolled(y, h) => {
                self.ly.scroll_y = y;
                if h > 0.0 {
                    self.ly.view_h = h;
                }
                Task::none()
            }
        }
    }

    // ------------------------------------------------------------------ the search (renderLyrics, songSearch: app.js 2290-2353)
    pub(crate) fn render_lyrics(&mut self) {
        self.ly.rows.clear();
        let Some(ly) = self.ly.lyrics.clone() else {
            self.ly.sum.clear();
            return;
        };
        let q = self.ly.search.trim().to_string();
        let f = normalize(&q);
        if f.is_empty() {
            self.ly.rows = (0..ly.songs.len().min(80)).map(|i| (i, -1)).collect();
            self.ly.sum = "Type a song's name or a few of its words.".into();
            self.ly.sum_ar.clear();
            return;
        }
        let flen = f.encode_utf16().count();
        let by_name: Vec<usize> = (0..ly.songs.len()).filter(|&i| ly.songs[i].key.contains(&f)).collect();
        let seen: std::collections::HashSet<i64> = by_name.iter().map(|&i| ly.songs[i].id).collect();
        let mut by_words: Vec<usize> = Vec::new();
        if flen >= 3 {
            for (i, s) in ly.songs.iter().enumerate() {
                if !seen.contains(&s.id) && ly.text.get(i).is_some_and(|t| t.contains(&f)) {
                    by_words.push(i);
                    if by_words.len() >= 150 {
                        break;
                    }
                }
            }
        }
        let list: Vec<usize> = by_name.iter().chain(by_words.iter()).copied().take(220).collect();
        // spelt otherwise, or the words in another order (a letter missed, swapped or wrong, «هعدي» for «هاعدي», «ص» for
        // «س»): the slides with words near the ones typed (the user, 8 Dec: «يا ابانا حمدن ليك حبتا في» found nothing)
        let have: std::collections::HashSet<i64> = list.iter().map(|&i| ly.songs[i].id).collect();
        let close: Vec<(usize, i64)> =
            if flen >= 3 { self.song_search(&q, 40).into_iter().filter(|x| !have.contains(&ly.songs[x.0].id)).collect() } else { vec![] };
        let n = list.len();
        let mut sum = if n > 0 {
            format!(
                "{} with «{q}» in the name{}",
                by_name.len(),
                if by_words.is_empty() { String::new() } else { format!(", {}{} in the words", by_words.len(), if by_words.len() >= 150 { "+" } else { "" }) }
            )
        } else {
            format!("No song has «{q}» just as typed")
        };
        if !close.is_empty() {
            sum.push_str(&format!("{} {} close to it{}", if n > 0 { ";" } else { ":" }, close.len(), if n > 0 { " below" } else { "" }));
        } else if n == 0 {
            sum.push_str(" in its name or words.");
        }
        self.ly.sum = sum;
        // (the same in Arabic: «8 in the name, 13 in the words, 23 close to it», which no table of words could hold)
        let near = |lead: &str, tail: &str| if close.is_empty() { String::new() } else { format!("{lead}{} قريبة منها{tail}", close.len()) };
        self.ly.sum_ar = if n > 0 {
            let words = if by_words.is_empty() { String::new() } else { format!("، و{}{} في الكلمات", by_words.len(), if by_words.len() >= 150 { "+" } else { "" }) };
            format!("«{q}»: {} في الاسم{words}{}", by_name.len(), near("، و", " أدناه"))
        } else {
            format!("لا توجد ترنيمة فيها «{q}» بهذه الكتابة{}", if close.is_empty() { ".".into() } else { near("، و", "") })
        };
        // (each row: the slide with the words, else its first lines)
        self.ly.rows = list.iter().map(|&i| (i, if seen.contains(&ly.songs[i].id) { -1 } else { exact_slide(&ly.songs[i], &f) })).chain(close).collect();
    }
    /// The song search, forgiving spelling and word order (8 Dec 2026, the user: «more lenient searching», «ص» for «س», «ك»
    /// for «ق», «ز» for «ذ», «ط» for «ت», words in another order; and a search for words of a slide should show that slide,
    /// not the song's first lines): every slide's words and every song's name through the index's forgiving search. A
    /// song's best place: its name, or the slide with the most of the words, in the order typed; the words just as typed
    /// in a slide count most. -> [(the song's place in the list, the slide's place in the database or -1)] best first
    pub(crate) fn song_search(&self, q: &str, limit: usize) -> Vec<(usize, i64)> {
        let (Some(ly), Some(idx)) = (self.ly.lyrics.as_ref(), self.ly.index.as_ref()) else { return vec![] };
        if !idx.ready() {
            return vec![];
        }
        let f = normalize(q);
        let flen = f.encode_utf16().count();
        let mut by: IndexMap<i64, (i64, f64)> = IndexMap::new();
        let mut put = |si: i64, src: i64, score: f64| {
            if by.get(&si).is_none_or(|o| score > o.1) {
                by.insert(si, (src, score));
            }
        };
        let score = |r: &aca_quotes::SearchHit| (r.matched as f64 / r.of as f64) * 10.0 + r.order + r.sim;
        if let Some(ti) = self.ly.titles.as_ref().filter(|t| t.ready()) {
            for r in ti.search(q, &SearchOpts { limit: Some(60), ..SearchOpts::default() }) {
                put(r.id[0], -1, score(&r) + 0.5);
            }
        }
        for r in idx.search(q, &SearchOpts { limit: Some(300), ..SearchOpts::default() }) {
            let Some(s) = usize::try_from(r.id[0]).ok().and_then(|i| ly.songs.get(i)) else { continue };
            let sl = usize::try_from(r.id[1]).ok().and_then(|k| slide_by_src(s, k));
            let exact = flen >= 4 && sl.is_some_and(|sl| slide_words(sl).contains(&f));
            put(r.id[0], r.id[1], score(&r) + if exact { 3.0 } else { 0.0 });
        }
        let mut all: Vec<(i64, i64, f64)> = by.into_iter().map(|(si, (src, sc))| (si, src, sc)).collect();
        // (a stable sort, as the page's)
        all.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        all.into_iter().filter_map(|(si, src, _)| usize::try_from(si).ok().filter(|&i| i < ly.songs.len()).map(|i| (i, src))).take(limit).collect()
    }

    // ------------------------------------------------------------------ a song (chooseSong, showSlide, stepSlide: app.js 2357-2424)
    /// found: the slide a search found the words in (its place in the database): marked in the list, and scrolled to
    pub(crate) fn choose_song(&mut self, s: &Song, found: Option<usize>) {
        self.ly.sel = Some(LySel { id: s.id, slides: song_slides(s), found });
    }
    /// after chooseSong: the list at its top, or the slide found in the middle
    pub(crate) fn ly_scroll_found(&self) -> Task<Message> {
        let at = self.ly.sel.as_ref().and_then(|sel| sel.found.and_then(|f| sel.slides.iter().position(|sl| sl.src == f)));
        match at {
            Some(i) => self.scroll_to_slide(i),
            None => crate::bible::scroll_top("lySlides"),
        }
    }
    /// a slide of the song chosen in the middle of its list (scrollIntoView({ block: 'center' }))
    pub(crate) fn scroll_to_slide(&self, i: usize) -> Task<Message> {
        let Some(sel) = self.ly.sel.as_ref() else { return Task::none() };
        let Some((top, h)) = slide_tops(&sel.slides).get(i).copied() else { return Task::none() };
        let y = (top + h / 2.0 - self.ly.view_h / 2.0).max(0.0);
        iced::widget::operation::scroll_to(iced::widget::Id::new("lySlides"), iced::widget::scrollable::AbsoluteOffset { x: 0.0, y })
    }
    /// the slide on the screen brought into the list's view if it is out of it (renderSongSlides, block: 'nearest')
    pub(crate) fn ly_follow_screen(&self) -> Task<Message> {
        let (Some(sel), Some(on)) = (self.ly.sel.as_ref(), self.scr.ly_on.as_ref()) else { return Task::none() };
        if sel.id != on.id || self.view != View::Lyrics {
            return Task::none();
        }
        let Some((top, h)) = slide_tops(&sel.slides).get(on.slide).copied() else { return Task::none() };
        let (y0, vh) = (self.ly.scroll_y, self.ly.view_h);
        let y = if top < y0 {
            top
        } else if top + h > y0 + vh {
            top + h - vh
        } else {
            return Task::none();
        };
        iced::widget::operation::scroll_to(iced::widget::Id::new("lySlides"), iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: y.max(0.0) })
    }
    pub(crate) fn slides_for(&self, s: &Song) -> Vec<Slide> {
        song_slides(s)
    }
    /// showSlide: a slide up. (next: the slide after it, which the phone shows under its picture of the screen and
    /// translates ahead; all: every line of the song, for the model on this computer to listen out for)
    pub(crate) fn post_slide(&self, song: &Song, slides: &[Slide], i: usize, why: &str) -> Task<Message> {
        let Some(sl) = slides.get(i) else { return Task::none() };
        let body = json!({ "id": song.id, "title": song.title, "slide": i, "total": slides.len(), "lines": sl.lines,
            "next": slides.get(i + 1).map(|x| x.lines.clone()).unwrap_or_default(),
            "all": slides.iter().flat_map(|x| x.lines.iter().cloned()).collect::<Vec<String>>(),
            "tag": if sl.chorus { "القرار" } else { "" }, "look": crate::model::slide_look(song, sl), "why": why });
        self.post("/api/lyrics/show", body, |r| match r {
            Err(e) => Message::Lyrics(LyMsg::ShowFailed(e)),
            Ok(_) => Message::Noop,
        })
    }
    /// a song's slide up by the song's id ('phone', 'history', 'card'; Follow the song's 'song-clock' and 'sung' are
    /// clockShow's: that move is kept for the arrows pressed as it is made)
    pub(crate) fn show_slide_of(&mut self, id: i64, slide: usize, why: &str) -> Task<Message> {
        let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.get(id)).cloned() else { return Task::none() };
        if why == "song-clock" || why == "sung" {
            let from = self.scr.ly_on.as_ref().filter(|o| o.id == id).map(|o| o.slide);
            self.ly.auto_step = Some(AutoStep { id, from, to: slide, at: Instant::now() });
        }
        let slides = song_slides(&song);
        self.post_slide(&song, &slides, slide, why)
    }
    /// stepSlide: the song on the screen a slide on or back
    pub(crate) fn step_slide(&mut self, d: i64, by: &str) -> Task<Message> {
        let Some(on) = self.scr.ly_on.clone() else { return Task::none() };
        let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.get(on.id)).cloned() else { return Task::none() };
        // The arrows (or the phone's) pressed as Follow the song moved the slide the same way, the person at the computer
        // and the app moving on together (the user, 5 Dec): one move, not two. Pressed again, it moves.
        if let Some(a) = self.ly.auto_step.clone() {
            if a.id == song.id && a.at.elapsed() < Duration::from_millis(2000) && a.from.is_some_and(|f| a.to as i64 - f as i64 == d) {
                self.ly.auto_step = None;
                if on.slide == a.to {
                    return Task::none();
                }
            }
        }
        let slides = song_slides(&song);
        let i = (on.slide as i64 + d).min(slides.len() as i64 - 1).max(0) as usize;
        if i != on.slide { self.post_slide(&song, &slides, i, by) } else { Task::none() }
    }

    /// the tab's state in short (Console::probe)
    pub(crate) fn ly_probe(&self) -> Value {
        let ly = self.ly.lyrics.as_ref();
        let rows: Vec<Value> = self.ly.rows.iter().filter_map(|&(si, src)| ly.and_then(|l| l.songs.get(si)).map(|s| json!([s.id, src]))).collect();
        json!({ "count": self.ly.count, "sum": self.ly.sum, "rows": rows, "indexed": self.ly.index.is_some(),
            "sel": self.ly.sel.as_ref().map(|x| json!({ "id": x.id, "slides": x.slides.len(), "found": x.found })),
            "import": { "hidden": self.ly.import_hidden, "note": self.ly.import_note, "button": !self.ly.import_btn_hidden && !self.ly.import_btn_off },
            "search": !self.ly.search_hidden, "replace": !self.ly.replace_hidden })
    }

    // ================================================================== the view (index.html 226-252)
    pub(crate) fn lyrics_view(&self) -> El<'_> {
        Row::with_children([
            container(self.ly_find()).width(Length::FillPortion(1)).height(Length::Fill).into(),
            container(self.ly_song()).width(Length::FillPortion(1)).height(Length::Fill).into(),
        ])
        .spacing(12)
        .height(Length::Fill)
        .into()
    }
    fn ly_find(&self) -> El<'_> {
        let mut top: Vec<El> = vec![h2("Lyrics").into(), dim(t(&self.ly.count)), sp()];
        if !self.ly.replace_hidden {
            top.push(tip(tbtn("Song database…", Btn::Ghost, true, Some(Message::Lyrics(LyMsg::Import))), "Add a newer copy of the song database"));
        }
        let mut body = column![];
        if !self.ly.import_hidden {
            // .ly-import
            let mut c = column![].spacing(10);
            if !self.ly.import_text_hidden {
                let code = |x: &str| -> El<'_> { container(words(x.to_string(), 12.0, 400, th::SOFT)).padding([1, 5]).style(|_| th::boxed(th::PANEL_2, Color::TRANSPARENT, 3.0)).into() };
                let say = |x: &str| -> El<'_> { words(t(x), 13.0, 400, th::SOFT).into() };
                c = c.push(flow(vec![say("Add the song database:"), code("songs.db"), say(", or a newer"), code("tasbe7na_db_….sqlite"), say("file.")], aca_ui::i18n::is_rtl(), [4.0, 4.0]));
            }
            if !self.ly.import_btn_hidden {
                c = c.push(tbtn("Choose the song database…", Btn::Primary, false, (!self.ly.import_btn_off).then_some(Message::Lyrics(LyMsg::Import))));
            }
            if !self.ly.import_note.is_empty() {
                c = c.push(container(note(&self.ly.import_note)).padding([6, 0]));
            }
            body = body.push(container(c).padding(14).width(Length::Fill)).push(rule_in(th::LINE));
        }
        if !self.ly.search_hidden {
            let find = search_box(vec![icon("search", 15.0, th::MUTED), bare("A song's name or words: اشتياق", &self.ly.search, |v| Message::Lyrics(LyMsg::Search(v))).into()], 36.0);
            body = body.push(container(find).padding(Padding { top: 12.0, right: 12.0, bottom: 4.0, left: 12.0 }));
        }
        if !self.ly.sum.is_empty() {
            let said = if aca_ui::i18n::is_rtl() && !self.ly.sum_ar.is_empty() { &self.ly.sum_ar } else { &self.ly.sum };
            body = body.push(container(snug(note(said))).padding(Padding { top: 2.0, right: 14.0, bottom: 8.0, left: 14.0 }));
        }
        let mut list = column![].spacing(4);
        if let Some(ly) = self.ly.lyrics.as_ref() {
            let sel = self.ly.sel.as_ref().map(|x| x.id);
            for &(si, src) in &self.ly.rows {
                let Some(song) = ly.songs.get(si) else { continue };
                let first = usize::try_from(src).ok().and_then(|k| slide_by_src(song, k)).or_else(|| song.verses.first().and_then(|v| v.1.first()));
                let sub = first.map(|l| l.iter().take(2).map(|x| no_rep(x)).collect::<Vec<_>>().join(" · ")).unwrap_or_default();
                let on = sel == Some(song.id);
                // .ly-row: the song's name and the words found
                list = list.push(
                    button(
                        column![
                            para(song.title.clone()).font(plex_ar(600)).size(16.0).line_height(1.5).color(th::TEXT).dir(Dir::Rtl).width(Length::Fill),
                            clamp(sub, 1, |x| para(x).font(ar_font(400)).size(14.0).line_height(1.6).color(th::MUTED).dir(Dir::Rtl).width(Length::Fill)),
                        ]
                        .spacing(2),
                    )
                    .width(Length::Fill)
                    .padding([10, 13])
                    .style(move |_, st| {
                        let over = matches!(st, button::Status::Hovered | button::Status::Pressed);
                        let bg = if on { Color { a: 0.07, ..th::GOLD } } else if over { TILE_OVER } else { Color::TRANSPARENT };
                        th::plain_button(bg, if on { th::GOLD } else { Color::TRANSPARENT }, th::R, th::TEXT)
                    })
                    .on_press(Message::Lyrics(LyMsg::Choose(si, src))),
                );
            }
        }
        body = body.push(scroll(container(list).padding(Padding { top: 0.0, right: 8.0, bottom: 8.0, left: 8.0 })).height(Length::Fill));
        panel(top, body.into())
    }
    fn ly_song(&self) -> El<'_> {
        let song = self.ly.sel.as_ref().and_then(|x| self.ly.lyrics.as_ref().and_then(|l| l.get(x.id)));
        let big = |x: String| para(x).font(plex_ar(700)).size(18.0).line_height(1.4).color(th::TEXT).width(Length::Shrink);
        let mut title = column![clamp(song.map_or_else(|| t("No song chosen"), |s| s.title.clone()), 1, big)];
        if let (Some(s), Some(sel)) = (song, self.ly.sel.as_ref()) {
            let verses = s.verses.iter().filter(|v| !matches!(v.0, Some(1) | Some(2) | Some(4))).count();
            let chorus = s.verses.iter().any(|v| v.0 == Some(1));
            let meta: Vec<String> = [
                s.author.clone(),
                format!("{verses} {}{}", if verses == 1 { "verse" } else { "verses" }, if chorus { " and a chorus" } else { "" }),
                format!("{} slides", sel.slides.len()),
            ]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect();
            title = title.push(muted(t(&meta.join(" · "))));
        }
        let on = song.is_some();
        let ends = vec![
            tip(tbtn("YouTube: كلمه ولحن", Btn::Normal, true, on.then_some(Message::Lyrics(LyMsg::Youtube))), "Find it on YouTube by its name and «كلمه ولحن»"),
            tbtn("Show from the start", Btn::Primary, true, on.then_some(Message::Lyrics(LyMsg::Start))),
        ];
        let mut slides = column![].spacing(8);
        if self.ly.sel.is_none() {
            // (index.html 248: p.empty, with ← → as keys)
            let mut said = each_word("Choose a song on the left, then click a slide to show it.", 13.0, 400, th::MUTED);
            said.extend([gap(4.0), kbd("←"), gap(4.0), kbd("→"), gap(4.0)]);
            said.extend(each_word("move between slides.", 13.0, 400, th::MUTED));
            slides = slides.push(container(flow(said, aca_ui::i18n::is_rtl(), [0.0, 0.0])).padding([12, 2]));
        }
        if let Some(sel) = self.ly.sel.as_ref() {
            let up = self.scr.ly_on.as_ref().filter(|o| o.id == sel.id).map(|o| o.slide);
            for (i, sl) in sel.slides.iter().enumerate() {
                slides = slides.push(slide_view(i, sl, up == Some(i), sel.found.is_some_and(|f| f == sl.src)));
            }
        }
        let body = scroll(container(slides).padding(12).width(Length::Fill))
            .id(iced::widget::Id::new("lySlides"))
            .on_scroll(|v| Message::Lyrics(LyMsg::Scrolled(v.absolute_offset().y, v.bounds().height)))
            .height(Length::Fill);
        panel_of(column![head_wrap(vec![title.into()], ends, 56.0), body].into())
    }
}

/// .ly-row:hover, .tile:hover, .img-tile:hover
pub(crate) const TILE_OVER: Color = Color::from_rgb8(0x17, 0x18, 0x1c);

/// .ly-slide: its lines (« ×N» in gold), its tag and number beside them; .on with "On screen", .found, .chorus
fn slide_view<'a>(i: usize, sl: &Slide, on: bool, found: bool) -> El<'a> {
    let chorus = sl.chorus;
    let ink = if chorus { Color::from_rgb8(0xd5, 0xe8, 0xe3) } else { th::TEXT };
    let mut lines = column![].width(Length::Fill);
    for l in &sl.lines {
        let p = match rep_of(l) {
            Some((at, n)) => aca_ui::Para::rich(vec![Span::new(&l[..at]), Span::new(format!("\u{2002}\u{200e}×{n}")).font(fonts::font(fonts::PLEX, 600)).scale(12.0 / 18.0).color(th::GOLD)]),
            None => para(l.clone()),
        };
        lines = lines.push(p.font(ar_font(400)).size(18.0).line_height(1.85).color(ink).dir(Dir::Rtl).align(Align::Center).width(Length::Fill));
    }
    let mut tag = column![].spacing(4).align_x(Alignment::Center).width(40);
    if !sl.tag.is_empty() {
        let (bg, fg) = if chorus { (Color { a: 0.16, ..th::TEAL }, Color::from_rgb8(0x8f, 0xd3, 0xc4)) } else { (th::STRONG, th::SOFT) };
        let name = heavy(para(sl.tag.clone()).font(plex_ar(700)).size(12.0).line_height(22.0 / 12.0).color(fg).width(Length::Shrink));
        tag = tag.push(container(at_least(14.0, name)).height(22).padding([0, 4]).style(move |_| th::boxed(bg, Color::TRANSPARENT, 3.0)));
    }
    tag = tag.push(words((i + 1).to_string(), th::TINY, 400, th::MUTED));
    let b = button(row![lines, tag].spacing(8).align_y(Alignment::Center))
        .width(Length::Fill)
        .padding(Padding { top: 13.0, right: 11.0, bottom: 13.0, left: 15.0 })
        .style(move |_, st| {
            let over = matches!(st, button::Status::Hovered | button::Status::Pressed);
            let (line, bg) = if on {
                (th::GOLD, Color { a: 0.07, ..th::GOLD })
            } else if found {
                (th::TEAL, th::RAISED)
            } else if over {
                (th::LINE_2, Color::from_rgb8(0x1a, 0x1c, 0x20))
            } else {
                (th::LINE, th::RAISED)
            };
            th::plain_button(bg, line, th::RADIUS, th::TEXT)
        })
        .on_press(Message::Lyrics(LyMsg::Slide(i)));
    let mut layers: Vec<El<'a>> = vec![b.into()];
    if found && !on {
        // (box-shadow: inset 3px 0 0 #5fb3a1)
        layers.push(container(container(Space::new()).width(3).height(Length::Fill).style(|_| container::background(th::TEAL))).padding(1).height(Length::Fill).into());
    }
    if on {
        layers.push(container(chip("On screen", 700, th::ON_GOLD, th::GOLD, [2.0, 7.0])).padding(Padding { top: 11.0, right: 0.0, bottom: 0.0, left: 11.0 }).into());
    }
    stack(layers).width(Length::Fill).into()
}
