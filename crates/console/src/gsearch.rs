//! Search everything (the top bar): song lyrics, the Bible, our videos, YouTube. A reference goes straight to its verse.
//! A song's name finds its words (Lyrics), its video in our lists (the playlists and the video database) and YouTube's
//! version of it, looked for as «… كلمه ولحن». app.js 2612-2808 (gsSection, mineSearch, gsRow, gsMark, runSearch,
//! wireSearch); index.html 107-124.
use crate::live::{hand_card, plain};
use crate::model::{PlanItem, VRef, Vid, no_rep, slide_by_src, slide_name, song_slides, thousands};
use crate::ui::*;
use crate::{Console, Message, Timer, View};
use aca_quotes::{FuzzyQuoteIndex, SearchOpts, Tokenizer};
use aca_text::{normalize, parse_query};
use aca_ui::i18n::{is_rtl, t};
use aca_ui::para;
use aca_ui::theme::{self as th, Btn, Tone};
use iced::widget::{Space, button, column, container, mouse_area, row};
use iced::{Alignment, Color, Length, Padding, Task};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

const KALIMA: &str = "كلمه ولحن";

/// what a result does (Enter, a click, its button)
#[derive(Debug, Clone, PartialEq)]
pub enum GsAct {
    /// a verse: a card, and up
    Verse(VRef),
    /// a chapter in the Bible view
    Chapter(u8, i64),
    /// a song's words (its place in the list), from a slide
    Song(usize, usize),
    Play(Vid),
    /// More on YouTube: the Videos view searched
    Youtube(String),
}

/// a result's line (gsRow)
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GsRow {
    pub main: String,
    pub sub: String,
    pub sub_ar: bool,
    pub verse: bool,
    pub note: String,
    pub thumb: Option<String>,
    pub strong: bool,
    pub label: &'static str,
    pub act: GsAct,
    pub extra: Option<(&'static str, GsAct)>,
}

/// a column's parts in order: a section's head (title, colour, its note), a row (its place in the list), words
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum GsPart {
    Sec(&'static str, Color, String),
    Row(usize),
    Empty(String),
}

#[derive(Default)]
pub(crate) struct GsUi {
    pub open: bool,
    pub query: String,
    /// the query searched, the two columns, the rows (left's then right's, as the page lists them), the one marked
    pub q: String,
    pub left: Vec<GsPart>,
    pub right: Vec<GsPart>,
    pub rows: Vec<GsRow>,
    pub pos: Option<usize>,
    pub counts: Vec<String>,
    pub seq: u64,
    /// YouTube, a moment after the typing stops: what is searched, and our videos already listed
    pub yq: Option<String>,
    pub ids: HashSet<String>,
    /// our playlists' titles, forgiving spelling (mineIx), and what they were made of
    pub mine: Option<(String, Arc<FuzzyQuoteIndex>, Vec<Vid>)>,
}

#[derive(Debug, Clone)]
pub enum GsMsg {
    /// a click in the box while its results are closed and it holds words: open them again (the page's focus handler)
    Reopen,
    Input(String),
    Enter,
    Close,
    Move(i32),
    Mark(usize),
    /// a row (or its second button)
    Go(usize, bool),
    /// a row's + (24 Dec 2026, the user: "In the search bar, add an «add to plan» button. Make it small"): into the service
    /// plan, or out of it again; the results stay open
    Plan(usize),
    Yt(u64, String, Result<Value, String>),
}

impl Console {
    /// the tabs' state in short (Console::probe)
    pub(crate) fn probe_tabs(&self) -> Value {
        json!({ "lyrics": self.ly_probe(), "videos": self.vid_probe(), "images": self.img_probe(), "history": self.hist_probe(), "search": self.gs_probe() })
    }
    fn gs_probe(&self) -> Value {
        let col = |c: &[GsPart]| -> Vec<String> {
            c.iter()
                .map(|p| match p {
                    GsPart::Sec(t, _, n) => format!("# {t} | {n}"),
                    GsPart::Row(i) => self.gs.rows.get(*i).map(|r| format!("{} | {} | {}{}", r.main, r.sub, r.label, r.extra.as_ref().map(|e| format!(" + {}", e.0)).unwrap_or_default())).unwrap_or_default(),
                    GsPart::Empty(s) => format!("({s})"),
                })
                .collect()
        };
        json!({ "open": self.gs.open, "q": self.gs.q, "left": col(&self.gs.left), "right": col(&self.gs.right), "pos": self.gs.pos, "counts": self.gs.counts.join(" · ") })
    }
    /// Ctrl+K or /: to the search (open again with what it had)
    pub(crate) fn gs_focus(&mut self) -> Task<Message> {
        let id = iced::widget::Id::new("gsInput");
        let mut t = vec![iced::widget::operation::focus(id.clone()), iced::widget::operation::select_all(id)];
        if !self.gs.query.trim().is_empty() {
            self.gs.open = true;
            if self.gs.rows.is_empty() {
                t.push(self.run_search());
            }
        }
        Task::batch(t)
    }
    pub(crate) fn gs_update(&mut self, m: GsMsg) -> Task<Message> {
        match m {
            GsMsg::Input(v) => {
                self.gs.query = v;
                self.after(140, Timer::GsRun);
                Task::none()
            }
            GsMsg::Enter => {
                self.cancel(Timer::GsRun);
                let mut t = Task::none();
                if self.gs.rows.is_empty() || self.gs.q != self.gs.query.trim() {
                    t = self.run_search();
                }
                let i = self.gs.pos.unwrap_or(0);
                if i < self.gs.rows.len() { Task::batch([t, self.gs_go(i, false)]) } else { t }
            }
            GsMsg::Close => {
                self.gs.open = false;
                Task::none()
            }
            GsMsg::Reopen => self.gs_focus(),
            GsMsg::Move(d) => {
                if !self.gs.rows.is_empty() {
                    let n = self.gs.rows.len() as i64;
                    let at = self.gs.pos.map_or(-1, |p| p as i64);
                    self.gs.pos = Some((at + d as i64).clamp(0, n - 1) as usize);
                }
                Task::none()
            }
            GsMsg::Mark(i) => {
                self.gs.pos = Some(i);
                Task::none()
            }
            GsMsg::Go(i, extra) => self.gs_go(i, extra),
            GsMsg::Plan(i) => {
                let Some(it) = self.gs.rows.get(i).and_then(|r| self.gs_plan_item(r)) else { return Task::none() };
                match self.plan.items.iter().position(|x| x.key() == it.key()) {
                    Some(at) => self.plan_update(crate::PlanMsg::Remove(at)),
                    None => self.add_plan_items(vec![it]),
                }
            }
            GsMsg::Yt(seq, yq, r) => {
                if seq != self.gs.seq {
                    return Task::none();
                }
                // (the "Looking on YouTube…" line goes; the section's note says what was searched)
                self.gs.right.retain(|p| !matches!(p, GsPart::Empty(_)));
                match r {
                    Ok(r) => {
                        // (the videos with the words and music only: a singer's own recordings are in the Videos view, asked for)
                        let vids: Vec<Vid> = r
                            .get("videos")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Vid::from_json).filter(|v| !self.gs.ids.contains(&v.id) && self.is_lyrics_video(v)).take(4).collect())
                            .unwrap_or_default();
                        if let Some(c) = r.get("corrected").and_then(Value::as_str).filter(|c| !c.is_empty()) {
                            let note = format!("searched as «{c}» (YouTube had nothing for «{yq}»)");
                            for p in self.gs.right.iter_mut() {
                                if let GsPart::Sec("YOUTUBE", _, n) = p {
                                    *n = note.clone();
                                }
                            }
                        }
                        if vids.is_empty() {
                            self.gs.right.push(GsPart::Empty("No video with the words and music on YouTube.".into()));
                        }
                        let ids: Vec<String> = vids.iter().map(|v| v.id.clone()).collect();
                        for v in vids {
                            let sub = [v.channel.clone(), v.duration.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
                            self.gs_push(false, GsRow { main: v.title.clone(), sub, sub_ar: false, verse: false, note: String::new(), thumb: Some(v.id.clone()), strong: true, label: "Play", act: GsAct::Play(v), extra: None });
                        }
                        self.gs_push(false, GsRow {
                            main: "More on YouTube".into(),
                            sub: format!("All the results for «{yq}», in the Videos view"),
                            sub_ar: false,
                            verse: false,
                            note: String::new(),
                            thumb: None,
                            strong: false,
                            label: "Open",
                            act: GsAct::Youtube(yq),
                            extra: None,
                        });
                        if self.gs.pos.is_none() {
                            self.gs.pos = Some(0);
                        }
                        self.want_thumbs(ids)
                    }
                    Err(e) => {
                        self.gs.right.push(GsPart::Empty(format!("YouTube could not be searched: {e}")));
                        Task::none()
                    }
                }
            }
        }
    }
    /// a row to a column (gsRow): the list of rows is the left column's, then the right's
    fn gs_push(&mut self, left: bool, r: GsRow) {
        let i = if left { self.gs.left.iter().filter(|p| matches!(p, GsPart::Row(_))).count() } else { self.gs.rows.len() };
        if left {
            // (the right column's rows come after the left's: their places move up one)
            for p in self.gs.right.iter_mut() {
                if let GsPart::Row(k) = p {
                    *k += 1;
                }
            }
        }
        self.gs.rows.insert(i, r);
        if left { self.gs.left.push(GsPart::Row(i)) } else { self.gs.right.push(GsPart::Row(i)) }
    }
    /// a result as an item of the service plan
    fn gs_plan_item(&self, r: &GsRow) -> Option<PlanItem> {
        let verse = |r: VRef| PlanItem::Verse { label: r.label(), label_en: r.label_en(), r };
        match &r.act {
            GsAct::Verse(v) => Some(verse(VRef { lang: None, ..v.clone() })),
            GsAct::Chapter(b, c) => Some(verse(VRef::new(*b, *c, None, None))),
            GsAct::Song(si, _) => self.ly.lyrics.as_ref()?.songs.get(*si).map(|s| PlanItem::Song { id: s.id, title: s.title.clone() }),
            GsAct::Play(v) => Some(PlanItem::Video { id: v.id.clone(), title: v.title.clone() }),
            GsAct::Youtube(_) => None,
        }
    }
    /// a result chosen: the list closes, and it does what it does
    fn gs_go(&mut self, i: usize, extra: bool) -> Task<Message> {
        let Some(r) = self.gs.rows.get(i).cloned() else { return Task::none() };
        self.gs.open = false;
        let act = if extra { r.extra.map(|e| e.1) } else { Some(r.act) };
        let unfocus = iced::widget::operation::focus::<Message>(iced::widget::Id::new("gsNone"));
        let t = match act {
            Some(GsAct::Verse(r)) => {
                let lang = r.lang.clone().unwrap_or_else(|| "ar".into());
                let c = hand_card(&VRef { lang: None, ..r }, "manual", &lang);
                let rr = c.r.clone();
                let a = self.add_card(c);
                Task::batch([a, self.show(&rr, "search")])
            }
            Some(GsAct::Chapter(b, c)) => {
                self.picker_go(Some(b), Some(c));
                self.select_view(View::Bible)
            }
            Some(GsAct::Song(si, at)) => {
                let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.songs.get(si)).cloned() else { return Task::none() };
                let v = self.select_view(View::Lyrics);
                // (opened from here, no slide is marked as found: the user, 9 Dec 2026, «I don't want this»)
                self.choose_song(&song, None);
                let slides = song_slides(&song);
                Task::batch([v, self.ly_scroll_found(), self.post_slide(&song, &slides, at, "search")])
            }
            Some(GsAct::Play(v)) => self.play_video(&v, None),
            Some(GsAct::Youtube(q)) => self.open_hymn_search(&q),
            None => Task::none(),
        };
        Task::batch([unfocus, t])
    }
    /// our playlists' videos whose titles have the words spelt a little otherwise, or in another order (8 Dec 2026)
    fn mine_search(&mut self, q: &str) -> Vec<Vid> {
        let vids: Vec<Vid> = self.vid.by_id.values().cloned().collect();
        if vids.is_empty() {
            return vec![];
        }
        let key = format!("{}:{}", vids.len(), vids[0].id);
        if self.gs.mine.as_ref().is_none_or(|m| m.0 != key) {
            let mut ix = FuzzyQuoteIndex::new(Tokenizer::Arabic);
            ix.build_from(vids.iter().enumerate().map(|(i, v)| (i as i64, 0, 0, v.title.as_str())));
            self.gs.mine = Some((key, Arc::new(ix), vids));
        }
        let Some((_, ix, vids)) = self.gs.mine.as_ref() else { return vec![] };
        if !ix.ready() {
            return vec![];
        }
        ix.search(q, &SearchOpts { limit: Some(4), ..SearchOpts::default() }).into_iter().filter_map(|r| usize::try_from(r.id[0]).ok().and_then(|i| vids.get(i)).cloned()).collect()
    }

    /// runSearch: everything for what is typed
    pub(crate) fn run_search(&mut self) -> Task<Message> {
        let q = self.gs.query.trim().to_string();
        self.gs.seq += 1;
        self.cancel(Timer::GsYt);
        if q.is_empty() {
            self.gs.open = false;
            return Task::none();
        }
        self.gs.open = true;
        let f = normalize(&q);
        let flen = f.encode_utf16().count();
        self.gs.q = q.clone();
        self.gs.left.clear();
        self.gs.right.clear();
        self.gs.rows.clear();
        self.gs.pos = None;
        self.gs.yq = None;
        let mut counts: Vec<String> = Vec::new();
        // a reference: its verse, or its chapter in the Bible view
        let bible = self.bible.clone();
        let rf = bible.as_ref().and_then(|b| parse_query(&q, Some(b)).map(|p| (p, b.clone())));
        let rf = rf.filter(|(p, b)| b.valid(p.book as i64, Some(p.chapter.unwrap_or(1)), Some(p.verse.unwrap_or(1))));
        let is_ref = rf.is_some();
        if let Some((p, b)) = rf {
            self.gs.left.push(GsPart::Sec("BIBLE", th::GOLD, "Enter shows it".into()));
            let en = aca_quotes::words::is_english(&q);
            let ch = p.chapter.unwrap_or(1);
            match p.verse {
                Some(v) => {
                    let e = p.verse_end.filter(|&e| b.valid(p.book as i64, Some(ch), Some(e)));
                    let mut c = VRef::new(p.book, ch, Some(v), e);
                    let sub = plain(b.verse(p.book as i64, ch, v).unwrap_or(""));
                    let main = format!("{} · {}", c.label(), c.label_en());
                    c.lang = Some(if en { "en" } else { "ar" }.into());
                    self.gs_push(true, GsRow { main, sub, sub_ar: true, verse: false, note: String::new(), thumb: None, strong: true, label: "Show", act: GsAct::Verse(c), extra: None });
                }
                None => {
                    let c = VRef::new(p.book, ch, None, None);
                    let main = format!("{} · {}", c.label(), c.label_en());
                    self.gs_push(true, GsRow { main, sub: "Open the chapter in the Bible view".into(), sub_ar: false, verse: false, note: String::new(), thumb: None, strong: false, label: "Open", act: GsAct::Chapter(p.book, ch), extra: None });
                }
            }
            counts.push(if p.verse.is_some() { "a verse".into() } else { "a chapter".into() });
        }
        // song lyrics: by name first, then by words (just as typed, then spelt otherwise or in another order). A song found
        // by the words of one of its slides shows that slide (the user, 8 Dec: «make it show what it found in that slide,
        // instead of just the name of the song and the first verse in it»). It goes up from its first slide (as
        // PowerPoint does on a card); This slide puts up the one with the words.
        if let Some(ly) = self.ly.lyrics.clone().filter(|_| flen >= 2) {
            let mut list: Vec<(usize, i64)> = (0..ly.songs.len()).filter(|&i| ly.songs[i].key.contains(&f)).take(5).map(|i| (i, -1)).collect();
            let mut seen: HashSet<i64> = list.iter().map(|x| ly.songs[x.0].id).collect();
            if list.len() < 5 && flen >= 3 {
                for (i, s) in ly.songs.iter().enumerate() {
                    if list.len() >= 5 {
                        break;
                    }
                    if !seen.contains(&s.id) && ly.text.get(i).is_some_and(|t| t.contains(&f)) {
                        list.push((i, crate::lyrics::exact_slide(s, &f)));
                        seen.insert(s.id);
                    }
                }
                if list.len() < 5 {
                    for x in self.song_search(&q, 10) {
                        if list.len() >= 5 {
                            break;
                        }
                        if seen.insert(ly.songs[x.0].id) {
                            list.push(x);
                        }
                    }
                }
            }
            if !list.is_empty() {
                self.gs.left.push(GsPart::Sec("SONG LYRICS", th::TEAL, "Enter shows the words".into()));
                for &(si, src) in &list {
                    let s = &ly.songs[si];
                    let slides = song_slides(s);
                    let at = usize::try_from(src).ok().map(|k| slides.iter().position(|sl| sl.src == k).unwrap_or(0)).unwrap_or(0);
                    let first = usize::try_from(src).ok().and_then(|k| slide_by_src(s, k)).or_else(|| s.verses.first().and_then(|v| v.1.first()));
                    let lines = first.map(|l| l.iter().take(2).map(|x| no_rep(x)).collect::<Vec<_>>().join(" · ")).unwrap_or_default();
                    let note = if at > 0 { slide_name(slides.get(at), at, slides.len()) } else { String::new() };
                    self.gs_push(true, GsRow {
                        main: s.title.clone(),
                        sub: lines,
                        sub_ar: true,
                        verse: false,
                        note,
                        thumb: None,
                        strong: true,
                        label: "Show the words",
                        act: GsAct::Song(si, 0),
                        extra: (at > 0).then_some(("This slide", GsAct::Song(si, at))),
                    });
                }
                counts.push(format!("{} {}", list.len(), if list.len() == 1 { "song" } else { "songs" }));
            }
        }
        // verses with the words (when it is not a reference)
        if !is_ref && self.bible.is_some() && flen >= 3 {
            let vs: Vec<(VRef, bool)> = self.find_by_words(&q).into_iter().take(3).collect();
            if !vs.is_empty() {
                self.gs.left.push(GsPart::Sec("BIBLE", th::GOLD, String::new()));
                for (r, fuzzy) in &vs {
                    let en = r.lang.as_deref() == Some("en");
                    let vtx = |b: &Option<Arc<aca_text::Bible>>| b.as_ref().and_then(|b| b.verse(r.book as i64, r.chapter, r.verse.unwrap_or(0))).unwrap_or("").to_string();
                    let txt = if en && self.bible_en.is_some() { vtx(&self.bible_en) } else { plain(&vtx(&self.bible)) };
                    let sub = format!("{} · {}{}", r.label(), r.label_en(), if *fuzzy { " ≈" } else { "" });
                    let mut c = VRef::new(r.book, r.chapter, r.verse, None);
                    c.lang = r.lang.clone();
                    self.gs_push(true, GsRow { main: txt, sub, sub_ar: false, verse: true, note: String::new(), thumb: None, strong: false, label: "Show", act: GsAct::Verse(c), extra: None });
                }
                counts.push(format!("{} {}", vs.len(), if vs.len() == 1 { "verse" } else { "verses" }));
            }
        }
        if self.gs.left.is_empty() {
            self.gs.left.push(GsPart::Empty("No song or verse has that.".into()));
        }
        // our videos: the playlists, then the video database (thousands of titles saved from YouTube)
        let mut mine: Vec<Vid> = if flen >= 2 { self.vid.by_id.values().filter(|v| normalize(&v.title).contains(&f)).cloned().collect() } else { vec![] };
        let mut ids: HashSet<String> = mine.iter().map(|v| v.id.clone()).collect();
        if mine.len() < 4 && flen >= 3 {
            for v in self.mine_search(&q) {
                if ids.insert(v.id.clone()) {
                    mine.push(v);
                }
            }
        }
        let db_n = self.vid.db.as_ref().map(|d| d.size()).unwrap_or(0);
        let more: Vec<Vid> = match self.vid.db.as_ref().filter(|_| flen >= 2) {
            Some(db) => db.search(&q, Some(8)).into_iter().map(Vid::from_song_video).filter(|v| ids.insert(v.id.clone())).collect(),
            None => vec![],
        };
        let ours: Vec<Vid> = mine.into_iter().chain(more).take(4).collect();
        if !ours.is_empty() {
            let note = format!("our playlists{}", if db_n > 0 { format!(" and {} saved titles", thousands(db_n)) } else { String::new() });
            self.gs.right.push(GsPart::Sec("OUR VIDEOS", th::CORAL, note));
            for v in &ours {
                let sub = if self.vid.by_id.contains_key(&v.id) { if v.playlist.is_empty() { "Our playlists".to_string() } else { v.playlist.clone() } } else { "Video database".into() };
                self.gs_push(false, GsRow { main: v.title.clone(), sub, sub_ar: false, verse: false, note: String::new(), thumb: Some(v.id.clone()), strong: true, label: "Play", act: GsAct::Play(v.clone()), extra: None });
            }
            counts.push(format!("{} of our videos", ours.len()));
        }
        self.gs.ids = ids;
        let thumbs: Vec<String> = ours.iter().map(|v| v.id.clone()).collect();
        // YouTube, a moment after the typing stops: a song's name with «كلمه ولحن» added
        if !is_ref {
            let yq = if normalize(&q).contains(&normalize(KALIMA)) { q.clone() } else { format!("{q} {KALIMA}") };
            self.gs.right.push(GsPart::Sec("YOUTUBE", th::RED, format!("searched as «{yq}»")));
            self.gs.right.push(GsPart::Empty("Looking on YouTube…".into()));
            counts.push("YouTube".into());
            self.gs.yq = Some(yq);
            self.after(450, Timer::GsYt);
        }
        if self.gs.right.is_empty() {
            self.gs.right.push(GsPart::Empty("No video matches that.".into()));
        }
        self.gs.counts = counts;
        if !self.gs.rows.is_empty() {
            self.gs.pos = Some(0);
        }
        self.want_thumbs(thumbs)
    }
    pub(crate) fn gs_youtube(&mut self) -> Task<Message> {
        let Some(yq) = self.gs.yq.clone() else { return Task::none() };
        let seq = self.gs.seq;
        let path = format!("/api/youtube/search?q={}", crate::net::enc(&yq));
        self.get(&path, move |r| Message::Search(GsMsg::Yt(seq, yq, r)))
    }

    // ================================================================== the view (index.html 107-124)
    /// .gs-box: the box in the top bar (720 px at most, in the middle of its place)
    pub(crate) fn gs_box(&self) -> El<'_> {
        let typed = bare("Search songs, the Bible and YouTube", &self.gs.query, |v| Message::Search(GsMsg::Input(v)))
            .id(iced::widget::Id::new("gsInput"))
            .on_submit(Message::Search(GsMsg::Enter))
            .font(plex_ar(400))
            .size(15.0);
        let b = search_box(vec![icon("search", 15.0, th::MUTED), typed.into(), tip(kbd("/"), "Ctrl+K or / from anywhere")], 34.0);
        // (iced's text box says nothing when it is clicked: while the results are closed and the box holds words, a
        // click lands on this layer over it, which opens them again and puts the cursor in the box, as Ctrl+K does)
        // (always the same two layers, so the box keeps its focus when the layer comes and goes while typing)
        let over: El = if !self.gs.open && !self.gs.query.trim().is_empty() {
            iced::widget::mouse_area(Space::new().width(Length::Fill).height(34))
                .on_press(Message::Search(GsMsg::Reopen))
                .interaction(iced::mouse::Interaction::Text)
                .into()
        } else {
            Space::new().width(0).height(0).into()
        };
        let s = container(iced::widget::stack![b, over]).max_width(720).width(Length::Fill);
        container(s).width(Length::Fill).center_x(Length::Fill).into()
    }
    /// .gs-drop: the results, under the bar, in the middle of the window
    pub(crate) fn gs_drop(&self) -> El<'_> {
        // («نتائج» at the right of the words searched for)
        let mut what: Vec<El> = vec![muted(t("Results for")).into(), words(format!("«{}»", self.gs.q), 13.0, 500, th::TEXT).font(plex_ar(500)).into()];
        if is_rtl() {
            what.reverse();
        }
        let head = container(row![row(what).spacing(3.2).align_y(Alignment::Center), sp(), muted(t(&self.gs.counts.join(" · ")))].align_y(Alignment::Center)).padding([10, 14]);
        let col = |parts: &[GsPart]| -> El<'_> {
            let mut c = column![].spacing(2).padding(Padding { top: 4.0, right: 8.0, bottom: 10.0, left: 8.0 });
            for p in parts {
                c = c.push(match p {
                    // .gs-sec: a group's name, a square of its colour before it
                    GsPart::Sec(title, color, note) => container(
                        row![dot(*color, 8.0, 8.0, 2.0), words(t(title), th::TINY, 600, th::MUTED), sp(), container(clamp(t(note), 1, |x| words(x, th::TINY, 500, th::MUTED))).max_width(300)]
                            .spacing(8)
                            .align_y(Alignment::Center),
                    )
                    .padding(Padding { top: 10.0, right: 8.0, bottom: 4.0, left: 8.0 })
                    .into(),
                    GsPart::Row(i) => self.gs_row(*i),
                    GsPart::Empty(s) => container(note(s)).padding(8).into(),
                });
            }
            c.width(Length::Fill).into()
        };
        // (the line between the two columns is as tall as the taller one)
        let cols = row![
            container(col(&self.gs.left)).width(Length::FillPortion(23)),
            container(Space::new()).width(1).height(Length::Fill).style(|_| container::background(th::LINE_2)),
            container(col(&self.gs.right)).width(Length::FillPortion(20)),
        ]
        .height(Length::Shrink);
        // .gs-foot
        let small = |x: &str| words(t(x), 11.5, 400, th::MUTED);
        let key = |keys: &[&str], what: &str| -> El<'_> {
            let mut parts: Vec<El> = keys.iter().map(|k| kbd(k)).collect();
            parts.push(small(what).into());
            if is_rtl() {
                parts.reverse();
            }
            row(parts).spacing(4).align_y(Alignment::Center).into()
        };
        let foot = container(
            row![
                key(&["↑", "↓"], "move"),
                key(&["Enter"], "show or play"),
                key(&["Esc"], "close"),
                sp(),
                small("A reference like «يوحنا ٣ ١٦» or «John 3:16» goes straight to the verse"),
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        )
        .padding([9, 14]);
        let list = at_rest(column![head, rule_in(th::LINE_2)], scroll(cols), column![rule_in(th::LINE_2), foot]);
        let drop = container(list).padding(1).max_width(1000).style(|_| th::floating(th::RAISED, th::LINE_2, th::RADIUS, th::shadow(18.0, 48.0, 0.55)));
        // (keeps a click inside from closing it)
        let drop = crate::cover::cover(mouse_area(drop).on_press(Message::Noop));
        container(drop).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).padding(Padding { top: 54.0, right: 12.0, bottom: 16.0, left: 12.0 }).into()
    }
    fn gs_row(&self, i: usize) -> El<'_> {
        let Some(r) = self.gs.rows.get(i) else { return Space::new().into() };
        let on = self.gs.pos == Some(i);
        let mut line = row![].spacing(10).align_y(Alignment::Center);
        if let Some(id) = &r.thumb {
            line = line.push(thumb(self.vid.thumbs.get(id), 96.0, 54.0, 3.0, Tone::FULL));
        }
        let main: El = if r.verse {
            clamp(r.main.clone(), 1, |x| para(x).font(ar_font(400)).size(15.0).line_height(1.7).color(th::TEXT).width(Length::Fill))
        } else {
            clamp(t(&r.main), 1, |x| para(x).font(plex_ar(600)).size(15.0).line_height(1.45).color(th::TEXT).width(Length::Fill))
        };
        let mut m = column![main];
        if !r.sub.is_empty() {
            m = m.push(if r.sub_ar {
                clamp(r.sub.clone(), 1, |x| para(x).font(ar_font(400)).size(13.0).line_height(1.6).color(th::MUTED).width(Length::Fill))
            } else {
                clamp(t(&r.sub), 1, |x| muted(x).dir(aca_ui::Dir::Auto).width(Length::Fill))
            });
        }
        if !r.note.is_empty() {
            m = m.push(words(t(&r.note), th::TINY, 400, Color::from_rgb8(0x8f, 0xd3, 0xc4)).width(Length::Fill));
        }
        line = line.push(m.width(Length::Fill));
        if let Some((label, _)) = &r.extra {
            line = line.push(tbtn(label, Btn::Ghost, true, Some(Message::Search(GsMsg::Go(i, true)))));
        }
        if let Some(it) = self.gs_plan_item(r) {
            let there = self.plan.items.iter().any(|x| x.key() == it.key());
            let b = icon_btn(if there { "tick" } else { "plus" }, 28.0, if there { th::GOLD } else { th::SOFT }, Tone::FULL, Some(Message::Search(GsMsg::Plan(i))));
            line = line.push(tip(b, if there { "In the plan: press to take it out" } else { "Add to the service plan" }));
        }
        line = line.push(tbtn(r.label, if r.strong { Btn::Strong } else { Btn::Normal }, true, Some(Message::Search(GsMsg::Go(i, false)))));
        let b = button(line)
            .width(Length::Fill)
            .padding([8, 9])
            .style(move |_, _| {
                let (bg, line) = if on { (Color { a: 0.09, ..th::GOLD }, Color { a: 0.4, ..th::GOLD }) } else { (Color::TRANSPARENT, Color::TRANSPARENT) };
                th::plain_button(bg, line, th::R, th::TEXT)
            })
            .on_press(Message::Search(GsMsg::Go(i, false)));
        mouse_area(b).on_enter(Message::Search(GsMsg::Mark(i))).into()
    }
}
