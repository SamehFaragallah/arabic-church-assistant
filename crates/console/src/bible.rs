//! The Bible: loading it, the Bible tab (book → chapter → verse, a reference typed), and the service plan.
use crate::live::{hand_card, plain};
use crate::model::{self, PlanItem, VRef, ar_digits};
use crate::ui::*;
use crate::{Console, Message, View};
use aca_quotes::FuzzyQuoteIndex;
use aca_text::{BOOK_DEFS, Bible, normalize, parse_query, strip_tashkeel};
use aca_ui::i18n::{is_rtl, t};
use aca_ui::theme::{self as th, Btn, Tone};
use iced::widget::{Space, button, column, container, row, stack, text_editor};
use iced::{Alignment, Color, Length, Padding, Task};

/// A picture in the plan's rows is this wide (CSS px)
const PIC: f32 = 118.0;
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};

#[derive(Default)]
pub(crate) struct Picker {
    pub book: Option<u8>,
    pub chapter: Option<i64>,
    pub anchor: Option<i64>,
    pub filter: String,
    /// a reference typed: its verse marked and scrolled to
    pub found: Option<i64>,
}

pub(crate) struct PlanUi {
    pub items: Vec<PlanItem>,
    /// planPos: -1 before the first
    pub pos: i64,
    pub input: text_editor::Content,
}
impl Default for PlanUi {
    fn default() -> Self {
        PlanUi { items: Vec::new(), pos: -1, input: text_editor::Content::new() }
    }
}

#[derive(Debug, Clone)]
pub enum BibleMsg {
    Loaded(Result<Arc<Bible>, String>),
    Indexed(crate::Shared<FuzzyQuoteIndex>, Arc<Vec<(u8, i64, i64, String)>>),
    Filter(String),
    Enter,
    Home,
    Book(u8),
    Chapter(i64),
    Verse(i64),
    Find(VRef),
}

#[derive(Debug, Clone)]
pub enum PlanMsg {
    Input(text_editor::Action),
    Add,
    Next,
    Clear,
    ClearYes,
    Run(usize),
    Move(usize, i64),
    Remove(usize),
    Saved(Result<Value, String>),
}

/// "…3 16", "… 3 الي 5": the numbers at the end of a book's name typed
fn tail_numbers() -> &'static regex::Regex {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(\s*[0-9]+)+(\s+الي)?(\s*[0-9]+)*$").expect("regex"))
}

impl Console {
    // ------------------------------------------------------------------ loading (loadBibles, app.js 94-113)
    pub(crate) fn load_bibles(&mut self) -> Task<Message> {
        self.status = t("Loading the Bible…");
        let c = self.client.clone();
        crate::net::bg(move || {
            let r = match c.get_bytes("/api/bible/ar") {
                Ok(b) => Bible::from_json(&String::from_utf8_lossy(&b)).map(Arc::new).map_err(|e| format!("{e:?}")),
                Err(e) if e.starts_with("HTTP ") => Err("Could not load the Arabic Bible".into()),
                Err(e) => Err(e),
            };
            Message::Bible(BibleMsg::Loaded(r))
        })
    }

    pub(crate) fn bible_update(&mut self, m: BibleMsg) -> Task<Message> {
        match m {
            BibleMsg::Loaded(Ok(b)) => {
                self.frame.tashkeel = b.has_tashkeel;
                self.bible = Some(b.clone());
                self.frame.ready = true;
                // (the page made its Detector and Director as soon as the Bible was in: references are found while the
                // indexes are being built)
                self.brain.bible(b.clone(), None);
                self.update_status_line();
                // the search by words: every verse normalized, and the index that forgives spelling
                let idx = crate::net::bg(move || {
                    let mut plain = Vec::new();
                    for bk in 1..=66u8 {
                        for c in 1..=b.chapter_count(bk as i64) {
                            for v in 1..=b.verse_count(bk as i64, c) {
                                plain.push((bk, c, v, format!(" {} ", normalize(b.verse(bk as i64, c, v).unwrap_or("")))));
                            }
                        }
                    }
                    let mut fi = FuzzyQuoteIndex::new(aca_quotes::Tokenizer::Arabic);
                    fi.build(&b);
                    Message::Bible(BibleMsg::Indexed(crate::Shared(Arc::new(fi)), Arc::new(plain)))
                });
                Task::batch([idx, self.load_display_english()])
            }
            BibleMsg::Loaded(Err(e)) => {
                self.error(e, "bible", None);
                self.status = t("Bible not loaded");
                Task::none()
            }
            BibleMsg::Indexed(crate::Shared(fi), plain) => {
                self.fuzzy = Some(fi.clone());
                self.plain = Some(plain);
                if let Some(b) = self.bible.clone() {
                    self.brain.bible(b, Some(fi));
                }
                self.update_status_line();
                Task::none()
            }
            BibleMsg::Filter(v) => {
                // (typing while a book is open goes back to the books: a reference or another book is being looked for)
                if self.picker.book.is_some() && !v.trim().is_empty() {
                    self.picker.book = None;
                    self.picker.chapter = None;
                    self.picker.anchor = None;
                }
                self.picker.filter = v;
                Task::none()
            }
            BibleMsg::Enter => {
                if self.picker.book.is_some() {
                    // (a reference opened a moment ago: Enter again shows its verse, as the page's marked row did)
                    return match self.picker.found {
                        Some(v) => self.bible_update(BibleMsg::Verse(v)),
                        None => Task::none(),
                    };
                }
                let (r, books) = self.picker_matches();
                if let Some(r) = r {
                    return self.picker_find(r);
                }
                let only: Vec<u8> = books.iter().flat_map(|(_, l)| l.iter().copied()).collect();
                if only.len() == 1 {
                    self.picker_go(Some(only[0]), None);
                    return scroll_top("picker");
                }
                Task::none()
            }
            BibleMsg::Home => {
                self.picker_go(None, None);
                scroll_top("picker")
            }
            BibleMsg::Book(b) => {
                self.picker_go(Some(b), None);
                scroll_top("picker")
            }
            BibleMsg::Chapter(c) => {
                self.picker_go(self.picker.book, Some(c));
                scroll_top("picker")
            }
            BibleMsg::Verse(v) => {
                let (Some(b), Some(c)) = (self.picker.book, self.picker.chapter) else { return Task::none() };
                if self.mods.shift() && self.picker.anchor.is_some_and(|a| a != v) {
                    let a = self.picker.anchor.unwrap_or(v);
                    self.picker.anchor = None;
                    self.picker_show(b, c, a.min(v), Some(a.max(v)))
                } else {
                    self.picker.anchor = Some(v);
                    self.picker_show(b, c, v, None)
                }
            }
            BibleMsg::Find(r) => self.picker_find(r),
        }
    }

    /// pickerGo(book, chapter): a single-chapter book opens at its chapter
    pub(crate) fn picker_go(&mut self, book: Option<u8>, chapter: Option<i64>) {
        self.picker.book = book;
        self.picker.chapter = chapter.or_else(|| book.filter(|&b| self.bible.as_ref().is_some_and(|bi| bi.chapter_count(b as i64) == 1)).map(|_| 1));
        self.picker.anchor = None;
        self.picker.found = None;
    }
    /// a reference typed in the Bible tab: its chapter, with the verse marked, scrolled to and ready
    fn picker_find(&mut self, r: VRef) -> Task<Message> {
        self.picker.filter.clear();
        self.picker_go(Some(r.book), Some(r.chapter));
        self.picker.found = r.verse;
        match (r.verse, self.bible.as_ref()) {
            (Some(_), Some(_)) => show_item("picker", "found", true),
            _ => scroll_top("picker"),
        }
    }
    /// pickerShow: a verse or a passage from the Bible tab: a card, and up
    fn picker_show(&mut self, book: u8, chapter: i64, verse: i64, verse_end: Option<i64>) -> Task<Message> {
        let r = VRef::new(book, chapter, Some(verse), verse_end.filter(|&e| e > verse));
        let c = hand_card(&r, "manual", "ar");
        let rr = c.r.clone();
        let t = self.add_card(c);
        Task::batch([t, self.show(&rr, "picker")])
    }
    /// the books typed (renderPicker without a book): a reference, and the books by name
    fn picker_matches(&self) -> (Option<VRef>, Vec<(&'static str, Vec<u8>)>) {
        let Some(bible) = self.bible.as_ref() else { return (None, vec![]) };
        let raw = &self.picker.filter;
        let has_digit = raw.chars().any(|c| c.is_ascii_digit() || ('٠'..='٩').contains(&c));
        let p = if has_digit { parse_query(raw, Some(bible)) } else { None };
        let r = p
            .filter(|p| bible.valid(p.book as i64, p.chapter, Some(p.verse.unwrap_or(1))))
            .map(|p| VRef::new(p.book, p.chapter.unwrap_or(1), p.verse, p.verse_end));
        let f = tail_numbers().replace(&normalize(raw), "").trim().to_string();
        let mut groups = Vec::new();
        for (title, from, to) in [("العهد القديم · Old Testament", 1u8, 39u8), ("العهد الجديد · New Testament", 40, 66)] {
            let list: Vec<u8> = (from..=to)
                .filter(|&n| {
                    let d = &BOOK_DEFS[n as usize - 1];
                    f.is_empty() || normalize(d.ar).contains(&f) || normalize(d.en).contains(&f)
                })
                .collect();
            if !list.is_empty() {
                groups.push((title, list));
            }
        }
        (r, groups)
    }

    // ------------------------------------------------------------------ the plan (app.js 1102-1180)
    pub(crate) fn set_plan(&mut self, d: &Value) {
        self.plan.items = d.get("items").and_then(Value::as_array).map(|a| a.iter().filter_map(PlanItem::from_json).collect()).unwrap_or_default();
        self.schedule_next();
    }
    fn save_plan(&mut self, items: Vec<PlanItem>) -> Task<Message> {
        let body = json!({ "items": items.iter().map(PlanItem::to_json).collect::<Vec<_>>() });
        self.post("/api/plan", body, |r| Message::Plan(PlanMsg::Saved(r)))
    }
    pub(crate) fn add_plan_items(&mut self, items: Vec<PlanItem>) -> Task<Message> {
        let keys: Vec<String> = self.plan.items.iter().map(PlanItem::key).collect();
        let mut all = self.plan.items.clone();
        all.extend(items.into_iter().filter(|it| !keys.contains(&it.key())));
        self.save_plan(all)
    }
    /// parsePlanLines: a reference, else part of a video title from our playlists; what was not understood comes back
    fn parse_plan_lines(&self, text: &str) -> (Vec<PlanItem>, Vec<String>) {
        let (mut items, mut bad) = (Vec::new(), Vec::new());
        for line in text.split(['\n', '؛', ';']) {
            let l = line.trim();
            if l.is_empty() {
                continue;
            }
            if let Some(b) = self.bible.as_ref() {
                if let Some(p) = parse_query(l, Some(b)) {
                    let mut r = VRef::new(p.book, p.chapter.unwrap_or(1), p.verse, p.verse_end);
                    if r.verse.is_some() && !b.valid(r.book as i64, Some(r.chapter), r.verse) {
                        r.verse = None;
                        r.verse_end = None;
                    }
                    items.push(PlanItem::Verse { label: r.label(), label_en: r.label_en(), r });
                    continue;
                }
            }
            let n = normalize(l);
            if n.chars().count() >= 4 {
                if let Some(v) = self.vid.by_id.values().find(|v| normalize(&v.title).contains(&n)) {
                    items.push(PlanItem::Video { id: v.id.clone(), title: v.title.clone() });
                    continue;
                }
            }
            bad.push(l.to_string());
        }
        (items, bad)
    }
    /// runPlanItem(i)
    pub(crate) fn run_plan_item(&mut self, i: usize) -> Task<Message> {
        let Some(it) = self.plan.items.get(i).cloned() else { return Task::none() };
        self.plan.pos = i as i64;
        self.schedule_next();
        match it {
            PlanItem::Video { id, title } => {
                let v = self.vid.by_id.get(&id).cloned().unwrap_or(model::Vid { id, title, ..model::Vid::default() });
                self.play_video(&v, None)
            }
            // (its words, from its first slide, as the search's "Show the words")
            PlanItem::Song { id, .. } => {
                let Some(song) = self.ly.lyrics.as_ref().and_then(|l| l.get(id)).cloned() else { return Task::none() };
                let v = self.select_view(View::Lyrics);
                self.choose_song(&song, None);
                let slides = model::song_slides(&song);
                Task::batch([v, self.post_slide(&song, &slides, 0, "plan")])
            }
            PlanItem::Deck { path, i, .. } => self.show_deck_slide(path, i, "plan"),
            PlanItem::Verse { r, .. } if r.verse.is_none() => {
                self.picker_go(Some(r.book), Some(r.chapter));
                self.select_view(View::Bible)
            }
            PlanItem::Verse { r, .. } => self.show(&VRef { lang: None, ..r }, "plan"),
        }
    }
    /// Pictures of what is in the plan (26 Dec 2026, the user: "if a video is saved, make it show the video thumbnail and name. If
    /// it is a slide, show the slide preview for it"), while the tab is in view: a verse and a song's first slide drawn as the
    /// screen draws them, a presentation's slide, a video's own picture.
    pub(crate) fn plan_pictures(&mut self) -> Task<Message> {
        if self.view != crate::View::Plan {
            return Task::none();
        }
        let items = self.plan.items.clone();
        let mut small = Vec::new();
        for it in &items {
            let state = match it {
                PlanItem::Verse { r, .. } if r.verse.is_some() => self.verse_state(r),
                PlanItem::Song { id, .. } => self.ly.lyrics.as_ref().and_then(|l| l.get(*id)).and_then(|s| {
                    let slides = model::song_slides(s);
                    let sl = slides.first()?;
                    Some(json!({ "type": "lyrics", "song": { "id": s.id, "title": s.title, "slide": 0, "total": slides.len(),
                        "tag": if sl.chorus { "القرار" } else { "" }, "look": model::slide_look(s, sl), "lines": sl.lines } }))
                }),
                _ => None,
            };
            small.extend(state.map(|s| (it.key(), s)));
        }
        let sv = self.settings_value();
        self.preview.small(&small, &sv);
        let videos = items.iter().filter_map(|it| if let PlanItem::Video { id, .. } = it { Some(id.clone()) } else { None }).collect();
        let mut t = vec![self.want_thumbs(videos)];
        for it in &items {
            if let PlanItem::Deck { path, i, .. } = it {
                t.push(self.want_slide(path, *i, PIC, false));
            }
        }
        Task::batch(t)
    }
    fn plan_pic(&self, it: &PlanItem) -> El<'_> {
        let h = (PIC * 9.0 / 16.0).round();
        let pic: El = match it {
            PlanItem::Video { id, .. } => match self.vid.thumbs.get(id) {
                Some(x) => iced::widget::image(x.clone()).width(PIC).height(h).content_fit(iced::ContentFit::Cover).into(),
                None => container(icon("video", 20.0, th::MUTED)).center_x(PIC).center_y(h).into(),
            },
            PlanItem::Deck { path, i, .. } => self.deck_pic(path, *i, PIC),
            _ => match self.preview.small_view(&it.key(), PIC) {
                Some(e) => e.map(|_| Message::Noop),
                None => container(icon(if matches!(it, PlanItem::Song { .. }) { "lyrics" } else { "book" }, 20.0, th::MUTED)).center_x(PIC).center_y(h).into(),
            },
        };
        container(container(pic).width(PIC).height(h).clip(true)).padding(1).style(|_| th::boxed(Color::BLACK, th::LINE_2, 5.0)).into()
    }
    /// markPlan: the plan's place follows the verse up
    pub(crate) fn mark_plan(&mut self) {
        let Some(cur) = self.current.clone() else { return };
        let i = self.plan.items.iter().position(|it| match it {
            PlanItem::Verse { r, .. } => r.verse.is_some() && r.covers(cur.book, cur.chapter, cur.verse.unwrap_or(0)),
            _ => false,
        });
        if let Some(i) = i.map(|i| i as i64).filter(|&i| i != self.plan.pos) {
            self.plan.pos = i;
            self.schedule_next();
        }
    }

    pub(crate) fn plan_update(&mut self, m: PlanMsg) -> Task<Message> {
        match m {
            PlanMsg::Input(a) => {
                self.plan.input.perform(a);
                Task::none()
            }
            PlanMsg::Add => {
                let (items, bad) = self.parse_plan_lines(&self.plan.input.text());
                let t = if items.is_empty() { Task::none() } else { self.add_plan_items(items) };
                self.plan.input = text_editor::Content::with_text(&bad.join("\n"));
                if !bad.is_empty() {
                    self.info(
                        either(
                            format!("Couldn't understand: {} — write a reference like “يوحنا ٣: ١٦” or “John 3:16”, or part of a video title.", bad.join(" · ")),
                            format!("لم يُفهم: {}. اكتب شاهدًا مثل «يوحنا ٣: ١٦» أو «John 3:16»، أو جزءًا من اسم فيديو.", bad.join(" · ")),
                        ),
                        "plan",
                        Some(9000),
                    );
                }
                t
            }
            PlanMsg::Next => {
                let n = self.plan.items.len() as i64;
                if n == 0 {
                    return Task::none();
                }
                self.run_plan_item((self.plan.pos + 1).min(n - 1).max(0) as usize)
            }
            PlanMsg::Clear => {
                if !self.plan.items.is_empty() {
                    self.frame.confirm = Some(("Remove everything from the plan?".into(), Box::new(Message::Plan(PlanMsg::ClearYes))));
                }
                Task::none()
            }
            PlanMsg::ClearYes => {
                self.plan.pos = -1;
                self.save_plan(vec![])
            }
            PlanMsg::Run(i) => self.run_plan_item(i),
            PlanMsg::Move(i, d) => {
                let mut a = self.plan.items.clone();
                let j = i as i64 + d;
                if i >= a.len() || j < 0 || j as usize >= a.len() {
                    return Task::none();
                }
                let x = a.remove(i);
                a.insert(j as usize, x);
                self.save_plan(a)
            }
            PlanMsg::Remove(i) => {
                let a = self.plan.items.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, x)| x.clone()).collect();
                self.save_plan(a)
            }
            PlanMsg::Saved(Ok(v)) => {
                self.set_plan(&v);
                Task::none()
            }
            PlanMsg::Saved(Err(e)) => {
                self.error(either(format!("Could not save the plan: {e}"), format!("تعذّر حفظ الترتيب: {e}")), "plan", None);
                Task::none()
            }
        }
    }

    // ================================================================== the views
    pub(crate) fn bible_view(&self) -> El<'_> {
        let Some(bible) = self.bible.as_ref() else {
            return panel(vec![h2("Bible").into()], container(empty("The Bible is still loading…")).padding([4, 12]).into());
        };
        // .picker-crumbs: the way here, each part a button but the last, « › » between them
        let crumb = |label: String, first: bool, on: Option<BibleMsg>| -> El<'_> {
            let mut r = row![].align_y(Alignment::Center);
            if !first {
                r = r.push(container(words("›", 14.0, 400, th::MUTED).line_height(1.3)).padding(Padding { right: 8.0, ..Padding::ZERO }));
            }
            let here = on.is_none();
            r = r.push(words(label, 14.0, 600, if here { th::TEXT } else { th::GOLD }).line_height(1.5));
            button(r)
                .padding([2, 4])
                .style(move |_, st| th::plain_button(if !here && matches!(st, button::Status::Hovered | button::Status::Pressed) { th::GOLD_SOFT } else { Color::TRANSPARENT }, Color::TRANSPARENT, 3.0, th::GOLD))
                .on_press_maybe(on.map(Message::Bible))
                .into()
        };
        let mut crumbs = row![crumb("📖 الكتاب المقدس".into(), true, self.picker.book.map(|_| BibleMsg::Home))].spacing(4).align_y(Alignment::Center);
        if let Some(b) = self.picker.book {
            let d = &BOOK_DEFS[b as usize - 1];
            let many = bible.chapter_count(b as i64) > 1;
            crumbs = crumbs.push(crumb(format!("{} · {}", d.ar, d.en), false, (self.picker.chapter.is_some() && many).then_some(BibleMsg::Book(b))));
            if let Some(c) = self.picker.chapter.filter(|_| many) {
                crumbs = crumbs.push(crumb(format!("{}{}", if b == 19 { "مزمور " } else { "أصحاح " }, ar_digits(c)), false, None));
            }
        }
        let filter = field("A book or a verse… يوحنا ٣: ١٦ · John 3:16", &self.picker.filter, |v| Message::Bible(BibleMsg::Filter(v))).on_submit(Message::Bible(BibleMsg::Enter));
        let head = container(column![crumbs, filter].spacing(8)).padding([10, 12]);
        let list: El = match (self.picker.book, self.picker.chapter) {
            (None, _) => self.picker_books(),
            (Some(b), None) => {
                // .picker-nums
                let nums = (1..=bible.chapter_count(b as i64)).map(|c| {
                    let on = self.current.as_ref().is_some_and(|r| r.book == b && r.chapter == c);
                    button(words(c.to_string(), 14.0, 600, th::TEXT).line_height(if is_rtl() { 21.0 } else { 18.0 } / 14.0).align(aca_ui::Align::Center).width(Length::Fill)).width(Length::Fill).padding([10, 0]).style(pick_style(on, th::RAISED, th::LINE)).on_press(Message::Bible(BibleMsg::Chapter(c))).into()
                });
                container(auto_grid(nums.collect(), 46.0, [6.0, 6.0])).padding(Padding { top: 10.0, ..Padding::ZERO }).into()
            }
            (Some(b), Some(c)) => self.picker_verses(bible, b, c),
        };
        let body = scroll(container(list).padding(Padding { top: 4.0, right: 12.0, bottom: 12.0, left: 12.0 }).width(Length::Fill)).id(iced::widget::Id::new("picker")).height(Length::Fill);
        panel(vec![h2("Bible").into()], column![head, rule_in(th::LINE), body].into())
    }

    fn picker_books(&self) -> El<'_> {
        let (r, groups) = self.picker_matches();
        let cur_book = self.current.as_ref().map(|c| c.book);
        let mut c = column![];
        if let Some(r) = &r {
            // .pick-go: a reference typed
            let small = format!(
                "{} · {}",
                r.label_en(),
                t(if r.verse.is_some() { "Enter opens it, the verse ready to show" } else { "Enter opens the chapter" })
            );
            let go = button(column![snug(aca_ui::para(r.label()).font(ar_font(600)).size(17.0).line_height(1.5).color(th::GOLD).width(Length::Shrink)), snug(words(small, th::SMALL, 400, th::SOFT))].spacing(2))
                .width(Length::Fill)
                .padding([10, 13])
                .style(|_, st| th::plain_button(th::GOLD_SOFT, if matches!(st, button::Status::Hovered | button::Status::Pressed) { th::GOLD } else { th::GOLD_LINE }, th::R, th::GOLD))
                .on_press(Message::Bible(BibleMsg::Find(r.clone())));
            // (12 px to what is under it: a group's own 12, or here when there is none)
            c = c.push(go);
        }
        for (title, list) in &groups {
            c = c.push(group(title));
            let books = list.iter().map(|&n| {
                let d = &BOOK_DEFS[n as usize - 1];
                let mid = aca_ui::Align::Center;
                // .pick-book: its Arabic name over its English one
                button(column![snug(arabic(d.ar, 15.0).font(ar_font(600)).line_height(1.5).align(mid)), snug(words(d.en, th::TINY, 400, th::MUTED).align(mid).width(Length::Fill))].spacing(1))
                    .width(Length::Fill)
                    .padding([8, 5])
                    .style(pick_style(cur_book == Some(n), th::RAISED, th::LINE))
                    .on_press(Message::Bible(BibleMsg::Book(n)))
                    .into()
            });
            c = c.push(auto_grid(books.collect(), 120.0, [6.0, 6.0]));
        }
        if groups.is_empty() && r.is_none() {
            c = c.push(empty("No book by that name."));
        }
        c.into()
    }

    fn picker_verses<'a>(&'a self, bible: &'a Bible, b: u8, ch: i64) -> El<'a> {
        let said = match self.picker.anchor {
            Some(a) => format!("Shift+click another verse to show {a} to it."),
            None => "Click a verse to show it. Shift+click a second verse for a passage.".into(),
        };
        let mut c = column![container(snug(note(&said))).padding([8, 2])];
        for v in 1..=bible.verse_count(b as i64, ch) {
            let on = self.current.as_ref().is_some_and(|r| r.covers(b, ch, v));
            let anchor = self.picker.anchor == Some(v);
            let found = self.picker.found == Some(v);
            // .pick-verse: from the right, its number (34 px), then its words
            let txt = snug(arabic(strip_tashkeel(bible.verse(b as i64, ch, v).unwrap_or("")), 17.0).line_height(1.75));
            let n = container(words(ar_digits(v), 14.0, 600, th::GOLD).font(plex_ar(600)).line_height(1.3).align(aca_ui::Align::Center).width(34)).padding(Padding { top: 4.5, ..Padding::ZERO });
            let line = if anchor {
                Color::TRANSPARENT
            } else if on || found {
                th::GOLD
            } else {
                Color::TRANSPARENT
            };
            let b = button(row![txt, n].spacing(8))
                .width(Length::Fill)
                .padding([8, 9])
                .style(pick_style(false, if on { th::GOLD_SOFT } else { Color::TRANSPARENT }, line))
                .on_press(Message::Bible(BibleMsg::Verse(v)));
            let mut e: El = b.into();
            if anchor {
                // (border-style: dashed: the verse a passage would begin at)
                e = stack![e, Dashed { fill: Color::TRANSPARENT, line: if found { th::GOLD } else { th::GOLD_LINE }, radius: th::R }].into();
            }
            if found {
                // (box-shadow: inset -3px 0 0 gold)
                let bar = container(container(Space::new()).width(3).height(Length::Fill).style(|_| container::background(th::GOLD))).width(Length::Fill).height(Length::Fill).align_x(Alignment::End).padding(1);
                e = stack![e, bar].into();
            }
            let e = container(e).padding(Padding { bottom: 4.0, ..Padding::ZERO });
            c = c.push(if found { e.id(iced::widget::Id::new("found")) } else { e });
        }
        let total = bible.chapter_count(b as i64);
        let mut nav = row![].spacing(8);
        if ch > 1 {
            nav = nav.push(tbtn(&either(format!("◀ Chapter {}", ch - 1), format!("◀ الأصحاح {}", ch - 1)), Btn::Normal, true, Some(Message::Bible(BibleMsg::Chapter(ch - 1)))));
            nav = nav.push(sp());
        }
        if ch < total {
            nav = nav.push(tbtn(&either(format!("Chapter {} ▶", ch + 1), format!("الأصحاح {} ▶", ch + 1)), Btn::Normal, true, Some(Message::Bible(BibleMsg::Chapter(ch + 1)))));
        }
        c.push(container(nav).padding(Padding { top: 10.0, ..Padding::ZERO })).into()
    }

    pub(crate) fn plan_view(&self) -> El<'_> {
        // (the page's sentence, with « Next in plan » bold and the N key drawn in it: word by word, so it breaks as words do)
        let mut said: Vec<El> = Vec::new();
        let mut say = |x: &str, w: u16| said.extend(each_word(x, th::SMALL, w, th::MUTED));
        say("List the service's verses and hymns. Click one to show it; ", 400);
        say("Next in plan", 700);
        say(" (", 400);
        said.push(kbd("N"));
        said.extend(each_word(") goes down the list.", th::SMALL, 400, th::MUTED));
        let head = column![
            container(flow(said, is_rtl(), [0.0, 0.0])).padding([6, 0]),
            area(&self.plan.input, "One per line: يوحنا ٣: ١٦ · رومية ٨: ٢٨-٣٠ · John 14:6 · or a hymn title", |a| Message::Plan(PlanMsg::Input(a))),
            container(
                row![
                    tbtn("Add to plan", Btn::Primary, true, Some(Message::Plan(PlanMsg::Add))),
                    tbtn("Next in plan", Btn::Normal, true, Some(Message::Plan(PlanMsg::Next))),
                    tbtn("Clear the plan", Btn::Ghost, true, Some(Message::Plan(PlanMsg::Clear))),
                ]
                .spacing(8)
            )
            .padding(Padding { top: 14.0, ..Padding::ZERO }),
        ];
        let mut list = column![].spacing(6);
        if self.plan.items.is_empty() {
            list = list.push(empty_rich(&[("No plan yet. Type or paste references above, or press ", false), ("Add to plan", true), (" on any card.", false)]));
        }
        let n = self.plan.items.len();
        for (i, it) in self.plan.items.iter().enumerate() {
            let (main, sub, go) = match it {
                PlanItem::Video { title, .. } => (title.clone(), t("Hymn"), "Play"),
                PlanItem::Song { title, .. } => (title.clone(), t("Song lyrics"), "Show"),
                PlanItem::Deck { name, i, n, .. } => (name.clone(), t(&format!("PowerPoint · slide {} of {n}", i + 1)), "Show"),
                PlanItem::Verse { r, label, label_en } => {
                    let tx = self.bible.as_ref().filter(|_| r.verse.is_some()).and_then(|b| b.verse(r.book as i64, r.chapter, r.verse.unwrap_or(0))).map(plain).unwrap_or_default();
                    let short: String = tx.chars().take(80).collect();
                    let more = if tx.chars().count() > 80 { "…" } else { "" };
                    (label.clone(), format!("{label_en}{}", if tx.is_empty() { String::new() } else { format!(" — {short}{more}") }), "Show")
                }
            };
            let on = i as i64 == self.plan.pos;
            let ib = |ic: &'static str, said: &str, enabled: bool, m: PlanMsg| tip(icon_btn(ic, 35.0, th::SOFT, Tone::FULL, enabled.then_some(Message::Plan(m))), said);
            // .plan-row: its number, how it looks, what it is, up, down, out, Show
            let r = row![
                muted((i + 1).to_string()).align(aca_ui::Align::Center).width(26),
                self.plan_pic(it),
                column![aca_ui::para(main.trim().to_string()).font(ar_font(600)).size(17.0).line_height(1.5).color(th::TEXT).align(crate::decks::start_side()).width(Length::Fill), clamp(sub, 1, |x| muted(x).dir(aca_ui::Dir::Auto).width(Length::Fill))].width(Length::Fill),
                ib("up", "Move up", i > 0, PlanMsg::Move(i, -1)),
                ib("down", "Move down", i + 1 < n, PlanMsg::Move(i, 1)),
                ib("x", "Remove", true, PlanMsg::Remove(i)),
                tbtn(go, Btn::Primary, true, Some(Message::Plan(PlanMsg::Run(i)))),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            list = list.push(container(r).padding(9).width(Length::Fill).style(move |_| th::boxed(th::RAISED, if on { th::GOLD } else { th::LINE }, th::R)));
        }
        let body = column![
            container(head).padding(Padding { top: 8.0, right: 14.0, bottom: 10.0, left: 14.0 }),
            rule_in(th::LINE),
            scroll(container(list).padding([8, 12]).width(Length::Fill)).height(Length::Fill)
        ];
        panel(vec![h2("Plan").into()], body.into())
    }
}

/// .pick-book, .picker-nums button, .pick-verse: gold when it is what is up, a gold line under the mouse
fn pick_style(on: bool, bg: Color, line: Color) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, st| {
        let over = matches!(st, button::Status::Hovered | button::Status::Pressed);
        let line = if on { th::GOLD } else if over && line != th::GOLD { th::GOLD_LINE } else { line };
        th::plain_button(if on { th::GOLD_SOFT } else { bg }, line, th::R, th::TEXT)
    }
}
/// .picker-group: the name of a group of rows
pub(crate) fn group<'a>(s: &str) -> El<'a> {
    // (line-height: normal, which is taller in the Arabic font)
    let h = if has_arabic(&t(s)) { 18.0 } else { 15.0 };
    container(words(t(s), th::SMALL, 600, th::MUTED).line_height(h / th::SMALL).width(Length::Fill)).padding(Padding { top: 12.0, right: 2.0, bottom: 8.0, left: 2.0 }).into()
}

/// a scrollable back to its top
pub(crate) fn scroll_top(id: &'static str) -> Task<Message> {
    iced::widget::operation::snap_to(iced::widget::Id::new(id), iced::widget::scrollable::RelativeOffset::START)
}
