//! The cards of the automatic part that are not verses (index.html 511-581's templates; app.js 500-626 addSongsCard /
//! songToHymnCard / hymnYoutube / hymnRow, 581-596 addVideoCard, 2499-2572 fillSongOpt / addSongCard): a video of our
//! playlists named or announced, a hymn announced that is not in them (its song's words, the video database's videos
//! by its name, YouTube's), a song's words heard (PowerPoint, its videos). The Brain gives each as JSON with `key` and
//! `op` (see aca-brain's hymns.rs): "new", "again" (back at the top), or a part of it filled in. The videos are rows: the
//! first few, then «Show all».
use crate::live::{card_box, card_top};
use crate::model::{Vid, s, truthy};
use crate::ui::*;
use crate::{Console, Message, Peek, Timer, View, VidMsg};
use aca_ui::i18n::t;
use aca_ui::theme::{self as th, Btn, Tone};
use aca_ui::{Dir, para};
use iced::widget::{button, column, container, row};
use iced::{Alignment, Color, Length, Padding, Task};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtherKind {
    /// a video of our playlists (addVideoCard)
    Video,
    /// a hymn announced or named (addSongsCard)
    Hymn,
    /// a song's words heard (addSongCard)
    Song,
}

/// a card that is not a verse: what the Brain said of it so far
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Other {
    pub id: u64,
    /// its place among the cards (a card back at the top gets a new one)
    pub top: u64,
    pub key: String,
    pub kind: OtherKind,
    pub data: Value,
    pub shown: bool,
    /// all its videos are listed, not the first few
    pub all: bool,
}
/// how many videos a card lists before «Show all»
const FEW: usize = 3;

#[derive(Debug, Clone)]
pub enum CardMsg {
    X(u64),
    Play(u64, Vid),
    /// Show all: every video of it
    All(u64),
    Open(String),
    /// PowerPoint: the song's words from its first slide
    PowerPoint(u64, i64),
    Lyrics(i64),
    Youtube(String),
}

/// a video from the cards' JSON
fn vid(v: &Value) -> Option<Vid> {
    Vid::from_json(v)
}

impl Console {
    /// Act::VideoCard / SongsCard / SongCard: a card made, back at the top, or a part of it filled in
    pub(crate) fn other_card(&mut self, kind: OtherKind, v: Value) -> Task<Message> {
        let key = s(&v, "key").to_string();
        let op = s(&v, "op").to_string();
        let at = self.live.others.iter().position(|o| o.key == key);
        match (op.as_str(), at) {
            ("new", _) | ("again", None) => {
                if let Some(i) = at {
                    self.live.others.remove(i);
                }
                let id = self.next_id();
                // (a song's card beside a verse's, from the same words: the verse's says so in the corner, once)
                let beside = truthy(v.get("beside"));
                let title = match kind {
                    OtherKind::Video => v.get("video").map(|x| s(x, "title").to_string()).unwrap_or_default(),
                    OtherKind::Hymn => s(&v, "heard").to_string(),
                    OtherKind::Song => v.get("song").map(|x| s(x, "title").to_string()).unwrap_or_default(),
                };
                self.live.others.insert(0, Other { id, top: id, key, kind, data: v, shown: false, all: false });
                // (80 at most: those dropped are gone for the rules too)
                if self.live.others.len() > 80 {
                    let gone: Vec<String> = self.live.others.drain(80..).map(|o| o.key).collect();
                    let top = self.top_key();
                    for k in gone {
                        self.brain.card_gone(&k, top.as_deref());
                    }
                }
                if !beside {
                    self.card_fresh(id, title);
                }
            }
            ("again", Some(i)) => {
                let id = self.next_id();
                let o = &mut self.live.others[i];
                o.top = id;
                merge(&mut o.data, &v);
                let (cid, title) = (o.id, s(&o.data, "heard").to_string());
                self.card_fresh(cid, title);
            }
            (_, Some(i)) => {
                let o = &mut self.live.others[i];
                match op.as_str() {
                    "youtube" => {
                        let name = o.data.get("youtube").map(|y| s(y, "name").to_string()).unwrap_or_default();
                        let mut y = v.get("youtube").cloned().unwrap_or(Value::Null);
                        if s(&y, "name").is_empty() && y.is_object() {
                            y["name"] = json!(name);
                        }
                        o.data["youtube"] = y;
                    }
                    "no-video" => o.data["videoState"] = json!("none"),
                    "youtube-error" => o.data["videoState"] = json!("error"),
                    "not-asked" => o.data["videoState"] = json!("not asked"),
                    _ => merge(&mut o.data, &v),
                }
            }
            _ => {}
        }
        // (the pictures of those that are listed)
        let ids: Vec<String> = self.live.others.iter().flat_map(|o| card_videos(&o.data).into_iter().take(if o.all { usize::MAX } else { FEW + 1 })).map(|v| v.id).collect();
        self.want_thumbs(ids)
    }
    /// a card at the top: marked for a moment, counted on Live, peeked at from another view
    fn card_fresh(&mut self, id: u64, title: String) {
        self.live.fresh.insert(id, Instant::now() + Duration::from_secs(6));
        self.after(6000, Timer::Redraw);
        if self.view != View::Live {
            self.live_new += 1;
            let pid = self.next_id();
            self.peeks.push(Peek { id: pid, card: id, title, went_up: None, hovered: false });
            self.after(15000, Timer::PeekGone(pid));
            while self.peeks.len() > 3 {
                self.peeks.remove(0);
            }
        }
    }
    /// what a peek of a card that is not a verse offers (peekCard, app.js 1736-1775): the video the card chose (its
    /// picture and title; a song card still looking: what it says), and whether it is a song's card with its words (Video
    /// + PowerPoint) or a video's (Play). None for a verse card.
    pub(crate) fn peek_offer(&self, card: u64) -> Option<(Option<Vid>, String, Option<i64>, bool)> {
        let o = self.live.others.iter().find(|o| o.id == card)?;
        let v = card_videos(&o.data).into_iter().next();
        let title = match (&v, s(&o.data, "videoState")) {
            (Some(v), _) => v.title.clone(),
            (None, "none") => t("No video with the words and music found"),
            (None, "error") => t("YouTube could not be searched"),
            (None, "") if o.kind == OtherKind::Song => t("Looking for its video…"),
            _ => String::new(),
        };
        let sid = o.data.get("song").and_then(|x| x.get("id")).and_then(Value::as_i64);
        Some((v, title, sid, o.kind != OtherKind::Video))
    }
    /// a peek's button on a card that is not a verse: a song's PowerPoint, else its video
    pub(crate) fn other_main(&mut self, id: u64) -> Option<Task<Message>> {
        let o = self.live.others.iter().find(|o| o.id == id)?.clone();
        if let Some(sid) = o.data.get("song").and_then(|x| x.get("id")).and_then(Value::as_i64) {
            return Some(self.cards_update(CardMsg::PowerPoint(id, sid)));
        }
        let v = card_videos(&o.data).into_iter().next()?;
        Some(self.cards_update(CardMsg::Play(id, v)))
    }
    pub(crate) fn cards_update(&mut self, m: CardMsg) -> Task<Message> {
        match m {
            CardMsg::X(id) => {
                let key = self.live.others.iter().find(|o| o.id == id).map(|o| o.key.clone());
                self.live.others.retain(|o| o.id != id);
                if let Some(k) = key {
                    let top = self.top_key();
                    self.brain.card_gone(&k, top.as_deref());
                }
                Task::none()
            }
            CardMsg::Play(id, v) => {
                if let Some(o) = self.live.others.iter_mut().find(|o| o.id == id) {
                    o.shown = true;
                }
                self.peeks.retain(|p| p.card != id); // (its peek is gone once it is used)
                self.play_video(&v, None)
            }
            CardMsg::All(id) => {
                let Some(o) = self.live.others.iter_mut().find(|o| o.id == id) else { return Task::none() };
                o.all = true;
                let ids = card_videos(&o.data).into_iter().map(|v| v.id).collect();
                self.want_thumbs(ids)
            }
            CardMsg::Open(vid) => {
                let (sh, url) = (self.shell.clone(), crate::videos::watch_url(&vid));
                crate::net::bg(move || {
                    sh.open_external(&url);
                    Message::Noop
                })
            }
            CardMsg::PowerPoint(id, sid) => {
                if let Some(o) = self.live.others.iter_mut().find(|o| o.id == id) {
                    o.shown = true;
                }
                self.peeks.retain(|p| p.card != id);
                // (a song found by one of its verses still starts from its first slide: the user, 8 Dec 2026)
                self.show_slide_of(sid, 0, "card")
            }
            CardMsg::Lyrics(sid) => {
                let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.get(sid)).cloned() else { return Task::none() };
                let t = self.select_view(View::Lyrics);
                self.choose_song(&song, None);
                Task::batch([t, self.ly_scroll_found()])
            }
            CardMsg::Youtube(q) => self.open_hymn_search(&q),
        }
    }

    // ================================================================== the view
    pub(crate) fn other_view<'a>(&'a self, o: &'a Other) -> El<'a> {
        let id = o.id;
        let d = &o.data;
        let tone = if o.shown { Tone::FULL.fade(0.62, th::PANEL) } else { Tone::FULL };
        let (badge, square, line) = match o.kind {
            OtherKind::Video => ("Hymn", "video", Color { a: 0.5, ..th::CORAL }),
            OtherKind::Hymn => (if s(d, "badge").is_empty() { "Hymn announced" } else { s(d, "badge") }, "video", Color { a: 0.5, ..th::CORAL }),
            OtherKind::Song => ("Song heard", "song", Color { a: 0.55, ..th::TEAL }),
        };
        let time = d.get("time").and_then(Value::as_f64).map(crate::live::time_str).unwrap_or_default();
        let top = card_top(t(badge), th::badge_color(square), time, "", tone, Message::Cards(CardMsg::X(id)));
        let mut col = column![top].spacing(6);
        let grey = tone.c(th::MUTED);
        let note = move |x: &str| -> El<'a> { snug(muted(t(x)).color(grey).width(Length::Fill)) };
        let act = |label: &str, kind: Btn, m: Message| small(kind).tone(tone).of(&[Bit::T(label)], Some(m));
        let acts = |r: iced::widget::Row<'a, Message>| container(r.spacing(6)).padding(Padding { top: 2.0, ..Padding::ZERO });
        match o.kind {
            OtherKind::Video => {
                let v = d.get("video").and_then(vid).unwrap_or_default();
                let pic = button(thumb(self.vid.thumbs.get(&v.id), 112.0, 63.0, th::R, tone)).padding(0).style(|_, _| button::Style::default()).on_press(Message::Cards(CardMsg::Play(id, v.clone())));
                let mut said = column![para(v.title.clone()).font(plex_ar(600)).size(16.0).line_height(1.5).color(tone.c(th::TEXT)).dir(Dir::Auto).width(Length::Fill)];
                if !s(d, "note").is_empty() {
                    said = said.push(note(s(d, "note")));
                }
                col = col.push(row![pic, said].spacing(12));
                col = col.push(acts(row![
                    sp(),
                    act("Open on YouTube", Btn::Ghost, Message::Cards(CardMsg::Open(v.id.clone()))),
                    act("Play", Btn::Primary, Message::Cards(CardMsg::Play(id, v)))
                ]));
                col = col.extend(self.video_rows(o, rows_of(d, "matches"), tone));
            }
            OtherKind::Hymn => {
                if !s(d, "note").is_empty() {
                    col = col.push(note(s(d, "note")));
                }
                let song = d.get("song").filter(|x| x.is_object());
                if let Some(sg) = song {
                    col = col.push(container(song_opt(id, sg, false, tone)).padding(Padding { top: 2.0, bottom: 6.0, ..Padding::ZERO }));
                }
                col = col.extend(self.video_rows(o, rows_of(d, "matches"), tone));
                if let Some(y) = d.get("youtube").filter(|y| y.is_object()) {
                    let name = s(y, "name");
                    // (.sc-wait)
                    let wait = |x: String| -> El<'a> { container(note(&x)).padding([2, 4]).into() };
                    let mut c = column![].spacing(4);
                    match s(y, "state") {
                        "looking" => c = c.push(wait("Looking on YouTube…".into())),
                        "none" => c = c.push(wait(format!("YouTube has no video with the words and music for «{name}»."))),
                        "error" => c = c.push(wait("YouTube could not be searched.".into())),
                        _ => {
                            c = c.push(wait(either(format!("On YouTube, with the words and music («{name} كلمه ولحن»):"), format!("على يوتيوب، بالكلمات والموسيقى («{name} كلمه ولحن»):"))));
                            c = c.extend(self.video_rows(o, rows_of(y, "videos"), tone));
                        }
                    }
                    col = col.push(c);
                }
                let q = format!("{} كلمه ولحن", song.map(|x| s(x, "title")).unwrap_or(s(d, "heard")));
                let find = tip(act("Search YouTube for it", Btn::Ghost, Message::Cards(CardMsg::Youtube(q))), "Look for it on YouTube, with «كلمه ولحن» (Videos)");
                let mut r = row![sp(), find];
                if let Some(sid) = song.and_then(|x| x.get("id")).and_then(Value::as_i64) {
                    r = r.push(act("Open in Lyrics", Btn::Ghost, Message::Cards(CardMsg::Lyrics(sid))));
                }
                col = col.push(acts(r));
            }
            OtherKind::Song => {
                let sg = d.get("song").cloned().unwrap_or(Value::Null);
                let sid = sg.get("id").and_then(Value::as_i64).unwrap_or(0);
                let title = heavy(para(s(&sg, "title").to_string()).font(plex_ar(700)).size(19.0).line_height(1.4).color(tone.c(th::TEXT)).dir(Dir::Rtl).width(Length::Shrink));
                let meta = container(words(t(s(d, "meta")), th::SMALL, 400, grey)).padding(Padding { top: 6.5, ..Padding::ZERO });
                col = col.push(row![title, meta].spacing(10).wrap());
                if !s(d, "heard").is_empty() {
                    col = col.push(note(s(d, "heard")));
                }
                col = col.push(song_opt(id, &sg, true, tone));
                // its videos: ours, those in each key, the others, else YouTube's (once known)
                let list = card_videos(d);
                col = match (list.is_empty(), s(d, "videoState")) {
                    (false, _) => col.extend(self.video_rows(o, list, tone)),
                    (_, "none") => col.push(note("No video with the words and music found")),
                    (_, "error") => col.push(note("YouTube could not be searched")),
                    (_, "not asked") => col,
                    _ => col.push(note("Looking for its video…")),
                };
                col = col.push(acts(row![
                    sp(),
                    act("Other videos", Btn::Ghost, Message::Cards(CardMsg::Youtube(format!("{} كلمه ولحن", s(&sg, "title"))))),
                    act("Open in Lyrics", Btn::Ghost, Message::Cards(CardMsg::Lyrics(sid)))
                ]));
            }
        }
        // (.card.video-card, .song-card: their own line, also while new; the plain one once shown)
        card_box(col.into(), if o.shown { th::LINE } else { line }, None, tone)
    }
    /// a card's videos: the first few, all of them once asked for
    fn video_rows<'a>(&'a self, o: &'a Other, list: Vec<Vid>, tone: Tone) -> Option<El<'a>> {
        let n = list.len();
        let few = !o.all && n > FEW + 1;
        let mut c = iced::widget::Column::with_children(list.into_iter().take(if few { FEW } else { n }).map(|v| self.video_row(o.id, v, tone))).spacing(4);
        if few {
            c = c.push(small(Btn::Ghost).wide().tone(tone).of(&[Bit::T("Show all"), Bit::T(&format!("({n})"))], Some(Message::Cards(CardMsg::All(o.id)))));
        }
        (n > 0).then(|| c.into())
    }
    /// hymnRow: a video on a card: its picture and its whole title, which has all the room beside it; under the title, small,
    /// where it is from, + for our playlists when it is not in them, the plan, Play. (23 Dec 2026, the user: "the title gets
    /// a very narrow column and the 'our playlists' is huge. Make the title have much more room")
    fn video_row<'a>(&'a self, card: u64, v: Vid, tone: Tone) -> El<'a> {
        let title = para(v.title.clone()).font(plex_ar(500)).size(13.0).line_height(1.4).color(tone.c(th::TEXT)).dir(Dir::Auto).width(Length::Fill);
        let (ours, busy) = (self.vid.by_id.contains_key(&v.id) || self.vid.added.contains(&v.id), self.vid.adding.contains(&v.id));
        let from = if ours { t("Our playlists") } else if v.playlist.is_empty() { v.channel.clone() } else { v.playlist.clone() };
        let grey = tone.c(th::MUTED);
        let mut acts = row![clamp(from, 1, move |x| words(x, th::SMALL, 400, grey).width(Length::Fill))].spacing(4).align_y(Alignment::Center);
        if !ours {
            let add = icon_btn("plus", 28.0, th::SOFT, tone, (!busy).then(|| Message::Videos(VidMsg::Add(v.clone()))));
            acts = acts.push(tip(add, "Add it to our playlists, so it is listened for and plays when it is announced"));
        }
        let plan = icon_btn("list", 28.0, if self.vid.planned.contains(&v.id) { th::GOLD } else { th::SOFT }, tone, Some(Message::Videos(VidMsg::Plan(v.clone()))));
        acts = acts.push(tip(plan, "Add to the service plan"));
        let playing = self.scr.playing.as_deref() == Some(v.id.as_str());
        let pic = thumb(self.vid.thumbs.get(&v.id), 80.0, 45.0, 3.0, tone);
        acts = acts.push(small(Btn::Primary).tone(tone).of(&[Bit::T("Play")], Some(Message::Cards(CardMsg::Play(card, v)))));
        let r = row![pic, column![title, acts].spacing(3).width(Length::Fill)].spacing(9);
        // (.video-row: a fill under the mouse, a gold line while it plays)
        let line = if playing { tone.c(th::GOLD_LINE) } else { Color::TRANSPARENT };
        under_mouse(container(r).padding(6).width(Length::Fill).style(move |_| th::boxed(Color::TRANSPARENT, line, th::R)), tone.c(th::PANEL_2), th::R)
    }
}

/// .so-opt: the song's words heard: its slide, small, as the display would show it; beside it its name (unless the card has
/// it), where it is, and under them PowerPoint, so that the name has the room (at 1180 px it had two letters)
fn song_opt<'a>(card: u64, sg: &Value, named: bool, tone: Tone) -> El<'a> {
    let mini: Vec<String> = sg.get("mini").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let sid = sg.get("id").and_then(Value::as_i64).unwrap_or(0);
    let ink = tone.c(th::TEXT);
    // (two lines in a narrow window, where one would end after two words)
    let name = clamp(s(sg, "title"), 2, move |x| para(x).font(plex_ar(600)).size(15.0).line_height(1.4).color(ink).dir(Dir::Rtl).width(Length::Fill));
    let show = small(Btn::Primary).tone(tone).of(&[Bit::T("PowerPoint")], truthy(sg.get("id")).then_some(Message::Cards(CardMsg::PowerPoint(card, sid))));
    let grey = tone.c(th::MUTED);
    let sub = clamp(t(s(sg, "sub")), 2, move |x| muted(x).color(grey).width(Length::Fill));
    let said = column![].extend((!named).then_some(name)).push(sub).push(row![sp(), tip(show, "Its words on the screen, a slide at a time")]).spacing(4).width(Length::Fill);
    opt_box(row![mini_slide(&mini, tone), said].spacing(12).align_y(Alignment::Center).into(), tone)
}

/// the boxes on a song's card (.so-opt)
fn opt_box(body: El<'_>, tone: Tone) -> El<'_> {
    let (bg, line) = (tone.c(th::PANEL), tone.c(th::LINE));
    container(body).padding(9).width(Length::Fill).style(move |_| th::boxed(bg, line, th::R)).into()
}

/// the videos in one of a card's lists: matches [{ video, … }], videos [{ id, … }]
fn rows_of(d: &Value, list: &str) -> Vec<Vid> {
    d.get(list).and_then(Value::as_array).into_iter().flatten().filter_map(|x| vid(x.get("video").unwrap_or(x))).collect()
}
/// the videos a card offers (its own, its rows, YouTube's), each once, the one its Play means first
fn card_videos(d: &Value) -> Vec<Vid> {
    let mut out: Vec<Vid> = d.get("video").and_then(vid).into_iter().collect();
    let more = [rows_of(d, "videos"), rows_of(d, "matches"), d.get("youtube").map(|y| rows_of(y, "videos")).unwrap_or_default()];
    for v in more.into_iter().flatten() {
        if !out.iter().any(|x| x.id == v.id) {
            out.push(v);
        }
    }
    out
}

/// a part of a card filled in: its fields over the old ones (key and op aside)
fn merge(a: &mut Value, b: &Value) {
    if let (Some(a), Some(b)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in b {
            if k != "key" && k != "op" && !(k == "matches" && v.as_array().is_some_and(Vec::is_empty) && a.contains_key("matches")) {
                a.insert(k.clone(), v.clone());
            }
        }
    }
}
