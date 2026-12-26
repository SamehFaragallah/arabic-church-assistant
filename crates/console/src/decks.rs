//! PowerPoint (26 Dec 2026, the user: "I want a powerpoint tab in the left side. This should have a column on the left for files.
//! It should search the entire computer and show the most recent 5 powerpoint slides ... Add a way to show more ... Clicking on
//! it should open in a middle column its contents and the user can press on each slide to make it live. Do this in a very
//! optimized way"): the presentations found on this computer and its other drives (/api/decks, server/src/decks.rs), one of
//! them open, and its slides. A slide's picture is made when it comes into sight, a few at a time, and the last ones kept.
use crate::model::{PlanItem, fnum, num, s, truthy};
use crate::ui::*;
use crate::{Console, Message, Timer, View};
use aca_ui::i18n::{is_rtl, t};
use aca_ui::theme::{self as th, Btn, Tone};
use iced::widget::{Space, button, column, container, image, row, stack};
use iced::{Alignment, Color, ContentFit, Length, Padding, Task};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

/// The newest ones shown at first, and how many more each time
const FEW: usize = 5;
const MORE: usize = 25;
/// Slides' pictures kept (their bytes, the last ones), and how many are made at a time
const KEPT: usize = 128 << 20;
const AT_ONCE: usize = 4;
/// Slides side by side (26 Dec 2026, the user: "Increase the size of the projector slides in the middle column"): as many as
/// are this wide (CSS px), two in a small window, until − and + chose another number; the space between them
const WIDE: f32 = 520.0;
const MOST: usize = 8;
const GAP: f32 = 12.0;

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct File {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub modified: f64,
    pub online: bool,
    /// "E: · SANDISK" when it is not on the computer's own drive, and the folder it is in
    pub drive: String,
    pub folder: String,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Open {
    pub path: String,
    pub name: String,
    /// its slides' width over their height
    pub shape: f32,
    /// (its words, left out when the presentation is shown)
    pub slides: Vec<(String, bool)>,
}
/// The slide on the screen: its file and name, which one (from 0) of how many; and those left out when it is shown
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct DeckOn {
    pub path: String,
    pub name: String,
    pub i: usize,
    pub n: usize,
    pub hidden: Vec<usize>,
}
impl DeckOn {
    pub fn from_json(d: &Value) -> Option<DeckOn> {
        let path = s(d, "path").to_string();
        let hidden = d.get("hidden").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).map(|i| i as usize).collect()).unwrap_or_default();
        (!path.is_empty()).then(|| DeckOn { path, name: s(d, "name").into(), i: num(d.get("i")).unwrap_or(0).max(0) as usize, n: num(d.get("n")).unwrap_or(0).max(0) as usize, hidden })
    }
    /// the slide after `from` (d: 1) or before it (-1), those left out passed over
    pub fn beside(&self, from: usize, d: i64) -> Option<usize> {
        let mut i = from as i64 + d;
        while (0..self.n as i64).contains(&i) && self.hidden.contains(&(i as usize)) {
            i += d;
        }
        (0..self.n as i64).contains(&i).then_some(i as usize)
    }
}
type Key = (String, usize);
/// A slide's picture and how many points it is wide
pub(crate) struct Pic {
    pub w: u32,
    pub bytes: usize,
    pub img: image::Handle,
}

#[derive(Default)]
pub(crate) struct DeckUi {
    pub files: Vec<File>,
    /// how many are asked for; there are more; how many have the words searched for
    pub n: usize,
    pub more: bool,
    pub found: Option<i64>,
    pub query: String,
    /// the drives are being gone over, and how many files were seen
    pub searching: bool,
    pub seen: i64,
    /// the list was asked for, and is to be asked for again when it comes
    pub asking: bool,
    pub again: bool,
    pub open: Option<Open>,
    /// being opened; one that could not be: its path and why
    pub opening: Option<String>,
    pub trouble: Option<(String, String)>,
    pub on: Option<DeckOn>,
    /// pressed, on its way to the screen
    pub going: Option<Key>,
    /// the slides' pictures, the oldest first in `kept`; those to be made and how wide, the last asked for first; those being
    /// made; and how often they were thrown away (a presentation saved again)
    pub pics: HashMap<Key, Pic>,
    pub kept: VecDeque<Key>,
    pub wanted: Vec<(Key, u32)>,
    pub making: HashMap<Key, u32>,
    pub anew: u32,
}

#[derive(Debug, Clone)]
pub enum DeckMsg {
    List(Result<Value, String>),
    Query(String),
    More,
    /// every drive gone over again
    Search,
    Open(String),
    Opened(String, Result<Value, String>),
    /// a slide came into sight, or is shown larger or smaller: how wide (CSS px); it went out of sight before its picture was made
    Want(String, usize, f32),
    Unwant(String, usize),
    Drawn(String, usize, Option<(u32, u32, Vec<u8>)>),
    Show(String, usize),
    Shown(Option<String>),
    /// into the plan, or out of it
    Plan(String, usize),
    /// the whole presentation of the slide on the screen
    All,
    /// so many slides side by side
    Across(usize),
}

impl Console {
    /// The list asked for, unless it is on its way.
    pub(crate) fn load_decks(&mut self) -> Task<Message> {
        if self.decks.asking {
            self.decks.again = true;
            return Task::none();
        }
        self.decks.asking = true;
        let n = self.decks.n.max(FEW);
        self.decks.n = n;
        self.get(&format!("/api/decks?n={n}&q={}", crate::net::enc(&self.decks.query)), |r| Message::Decks(DeckMsg::List(r)))
    }
    /// The tab in view: the list, and every few seconds again (a flash drive put in, or taken out).
    pub(crate) fn decks_in_view(&mut self) -> Task<Message> {
        if self.view != View::Decks {
            return Task::none();
        }
        self.after(3000, Timer::Decks);
        self.load_decks()
    }
    /// a presentation dropped on the window
    pub(crate) fn deck_dropped(&mut self, path: String) -> Task<Message> {
        let v = self.select_view(View::Decks);
        Task::batch([v, self.decks_update(DeckMsg::Open(path))])
    }
    /// A slide's picture for a place so wide (CSS px), made unless it is there or on its way. `own`: it is that place's own (in
    /// the list), so one much larger than the place is made anew too: made small by the window, its letters would flicker.
    pub(crate) fn want_slide(&mut self, path: &str, i: usize, w: f32, own: bool) -> Task<Message> {
        let k = (path.to_string(), i);
        let w = (w * self.px).round().clamp(120.0, 1920.0) as u32;
        let fits = |have: u32| have * 10 >= w * 9 && !(own && have > w * 2);
        if self.decks.making.get(&k).or(self.decks.pics.get(&k).map(|p| &p.w)).is_some_and(|h| fits(*h)) {
            return Task::none();
        }
        self.decks.wanted.retain(|x| x.0 != k);
        self.decks.wanted.push((k, w));
        self.make_slides()
    }
    fn make_slides(&mut self) -> Task<Message> {
        let mut out = Vec::new();
        while self.decks.making.len() < AT_ONCE {
            // (one that is being made in another size waits for it)
            let Some(at) = self.decks.wanted.iter().rposition(|x| !self.decks.making.contains_key(&x.0)) else { break };
            let (k, w) = self.decks.wanted.remove(at);
            self.decks.making.insert(k.clone(), w);
            let c = self.client.clone();
            out.push(crate::net::bg(move || {
                let got = c.get_bytes(&format!("/api/decks/slide?path={}&i={}&w={w}", crate::net::enc(&k.0), k.1)).ok();
                let px = got.filter(|b| b.len() > 8).map(|b| {
                    let at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
                    (at(0), at(4), b[8..].to_vec())
                });
                Message::Decks(DeckMsg::Drawn(k.0, k.1, px.filter(|(w, h, b)| b.len() == *w as usize * *h as usize * 4)))
            }));
        }
        Task::batch(out)
    }
    /// How many slides stand side by side in a list so wide
    fn deck_across(&self, w: f32) -> usize {
        match num(self.settings.get("deckAcross")) {
            Some(n) if n > 0 => (n as usize).min(MOST),
            _ => (((w + GAP) / (WIDE + GAP)) as usize).clamp(if w < 400.0 { 1 } else { 2 }, MOST),
        }
    }
    pub(crate) fn show_deck_slide(&mut self, path: String, i: usize, why: &str) -> Task<Message> {
        self.decks.going = Some((path.clone(), i));
        self.post("/api/decks/show", json!({ "path": path, "i": i, "why": why }), |r| Message::Decks(DeckMsg::Shown(r.err())))
    }
    /// the arrows, a clicker, the phone: the presentation on the screen a slide on or back
    pub(crate) fn step_deck(&mut self, d: i64, by: &str) -> Task<Message> {
        let Some(on) = self.decks.on.clone() else { return Task::none() };
        // (pressed again before the last one is up: on from that one)
        let from = self.decks.going.as_ref().filter(|g| g.0 == on.path).map_or(on.i, |g| g.1);
        match on.beside(from, d) {
            Some(i) => self.show_deck_slide(on.path, i, by),
            None => Task::none(),
        }
    }

    pub(crate) fn decks_update(&mut self, m: DeckMsg) -> Task<Message> {
        match m {
            DeckMsg::List(r) => {
                self.decks.asking = false;
                if let Ok(v) = r {
                    let was = self.decks.files.clone();
                    let d = &mut self.decks;
                    d.files = v.get("files").and_then(Value::as_array).map(|a| a.iter().map(|f| File { path: s(f, "path").into(), name: s(f, "name").into(), ext: s(f, "ext").into(),
                        modified: fnum(f.get("modified")).unwrap_or(0.0), online: truthy(f.get("online")), drive: s(f, "drive").into(), folder: s(f, "folder").into() }).collect()).unwrap_or_default();
                    d.more = truthy(v.get("more"));
                    d.found = num(v.get("found"));
                    d.searching = truthy(v.get("searching"));
                    d.seen = num(v.get("seen")).unwrap_or(0);
                    // (the open one saved again meanwhile: opened again, its slides made anew)
                    let saved = |l: &[File], p: &str| l.iter().find(|f| f.path == p).map(|f| f.modified);
                    if let Some(p) = d.open.as_ref().map(|o| o.path.clone()) {
                        if let (Some(a), Some(b)) = (saved(&was, &p), saved(&d.files, &p)) {
                            if a != b {
                                d.pics.retain(|k, _| k.0 != p);
                                d.kept.retain(|k| k.0 != p);
                                d.anew += 1;
                                return self.open_deck(p);
                            }
                        }
                    }
                }
                if std::mem::take(&mut self.decks.again) { self.load_decks() } else { Task::none() }
            }
            DeckMsg::Query(q) => {
                self.decks.query = q;
                self.decks.n = if self.decks.query.trim().is_empty() { FEW } else { MORE };
                self.load_decks()
            }
            DeckMsg::More => {
                self.decks.n += MORE;
                self.load_decks()
            }
            DeckMsg::Search => {
                self.decks.searching = true;
                let c = self.client.clone();
                let n = self.decks.n.max(FEW);
                let q = crate::net::enc(&self.decks.query);
                crate::net::bg(move || {
                    let _ = c.post("/api/decks/search", &json!({}));
                    Message::Decks(DeckMsg::List(c.get(&format!("/api/decks?n={n}&q={q}"))))
                })
            }
            DeckMsg::Open(p) => {
                if self.decks.open.as_ref().is_some_and(|o| o.path == p) && self.decks.opening.is_none() {
                    return Task::none();
                }
                self.open_deck(p)
            }
            DeckMsg::Opened(p, r) => {
                // (another one was pressed meanwhile)
                if self.decks.opening.as_ref() != Some(&p) {
                    return Task::none();
                }
                self.decks.opening = None;
                match r {
                    Ok(v) => {
                        let (w, h) = (fnum(v.get("w")).unwrap_or(16.0), fnum(v.get("h")).unwrap_or(9.0));
                        let slides = v.get("slides").and_then(Value::as_array).map(|a| a.iter().map(|x| (s(x, "text").to_string(), truthy(x.get("hidden")))).collect()).unwrap_or_default();
                        let same = self.decks.open.as_ref().is_some_and(|o| o.path == p);
                        self.decks.open = Some(Open { path: p, name: s(&v, "name").into(), shape: (w / h.max(1.0)).clamp(0.3, 5.0) as f32, slides });
                        self.decks.wanted.clear();
                        let at = match (&self.decks.on, &self.decks.open) {
                            (Some(on), Some(o)) if on.path == o.path => return self.show_deck_cell(),
                            _ if same => return Task::none(),
                            _ => iced::widget::scrollable::RelativeOffset::START,
                        };
                        iced::widget::operation::snap_to(iced::widget::Id::new("deckSlides"), at)
                    }
                    Err(e) => {
                        self.decks.trouble = Some((p, e));
                        self.decks.open = None;
                        Task::none()
                    }
                }
            }
            DeckMsg::Want(p, i, w) => self.want_slide(&p, i, w, true),
            DeckMsg::Unwant(p, i) => {
                self.decks.wanted.retain(|(k, _)| !(k.0 == p && k.1 == i));
                Task::none()
            }
            DeckMsg::Drawn(p, i, px) => {
                let k = (p, i);
                self.decks.making.remove(&k);
                if let Some((w, h, b)) = px {
                    let d = &mut self.decks;
                    d.pics.insert(k.clone(), Pic { w, bytes: b.len(), img: image::Handle::from_rgba(w, h, b) });
                    d.kept.retain(|x| *x != k);
                    d.kept.push_back(k);
                    let mut all: usize = d.pics.values().map(|p| p.bytes).sum();
                    while all > KEPT && d.kept.len() > 1 {
                        let old = d.kept.pop_front().and_then(|o| d.pics.remove(&o));
                        all -= old.map_or(0, |p| p.bytes);
                    }
                }
                self.make_slides()
            }
            DeckMsg::Show(p, i) => self.show_deck_slide(p, i, "operator"),
            DeckMsg::Shown(e) => {
                self.decks.going = None;
                if let Some(e) = e {
                    self.info(aca_client::said(&e).unwrap_or(&e).to_string(), "deck", Some(8000));
                }
                Task::none()
            }
            DeckMsg::Plan(path, i) => {
                let (name, n) = match (&self.decks.open, &self.decks.on) {
                    (Some(o), _) if o.path == path => (o.name.clone(), o.slides.len()),
                    (_, Some(o)) if o.path == path => (o.name.clone(), o.n),
                    _ => return Task::none(),
                };
                let it = PlanItem::Deck { path, i, n, name };
                match self.plan.items.iter().position(|x| x.key() == it.key()) {
                    Some(at) => self.plan_update(crate::PlanMsg::Remove(at)),
                    None => self.add_plan_items(vec![it]),
                }
            }
            DeckMsg::Across(n) => self.save_settings(json!({ "deckAcross": n.clamp(1, MOST) })),
            DeckMsg::All => {
                let Some(on) = self.decks.on.clone() else { return Task::none() };
                let v = self.select_view(View::Decks);
                let o = if self.decks.open.as_ref().is_some_and(|o| o.path == on.path) { self.show_deck_cell() } else { self.open_deck(on.path) };
                Task::batch([v, o])
            }
        }
    }
    fn open_deck(&mut self, p: String) -> Task<Message> {
        self.decks.opening = Some(p.clone());
        self.decks.trouble = None;
        self.get(&format!("/api/decks/open?path={}", crate::net::enc(&p)), move |r| Message::Decks(DeckMsg::Opened(p, r)))
    }
    /// The slide on the screen brought into the list's view.
    pub(crate) fn show_deck_cell(&self) -> Task<Message> {
        if self.view == View::Decks { show_item("deckSlides", "deckOn", true) } else { Task::none() }
    }
    /// the tab's state in short (Console::probe)
    pub(crate) fn decks_probe(&self) -> Value {
        let d = &self.decks;
        json!({ "files": d.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), "n": d.n, "more": d.more, "found": d.found, "searching": d.searching,
            "open": d.open.as_ref().map(|o| json!([o.name, o.slides.len()])), "opening": d.opening, "trouble": d.trouble.as_ref().map(|x| x.1.clone()),
            "on": d.on.as_ref().map(|o| json!([o.name, o.i, o.n])), "pics": d.pics.len(), "going": d.going.as_ref().map(|g| g.1) })
    }

    // ================================================================== the view
    pub(crate) fn decks_view(&self) -> El<'_> {
        iced::widget::Row::with_children([
            container(self.deck_files()).width(318).height(Length::Fill).into(),
            container(self.deck_slides()).width(Length::Fill).height(Length::Fill).into(),
        ])
        .spacing(12)
        .height(Length::Fill)
        .into()
    }
    fn deck_files(&self) -> El<'_> {
        let d = &self.decks;
        let dm = |m: DeckMsg| Some(Message::Decks(m));
        let again = tip(icon_btn("restart", 30.0, th::SOFT, Tone::FULL, (!d.searching).then_some(Message::Decks(DeckMsg::Search))), "Search this computer and its drives again");
        let find = search_box(vec![icon("search", 15.0, th::MUTED), bare("Find a presentation", &d.query, |v| Message::Decks(DeckMsg::Query(v))).into()], 36.0);
        let mut list = column![].spacing(2);
        if d.files.is_empty() && !d.asking {
            list = list.push(empty(if d.searching { "Searching this computer…" } else if d.query.trim().is_empty() { "No presentations were found on this computer." } else { "No presentation has that." }));
        }
        for f in &d.files {
            list = list.push(self.deck_file(f));
        }
        if d.more {
            list = list.push(container(tbtn("Show more", Btn::Ghost, true, dm(DeckMsg::More))).center_x(Length::Fill).padding([6, 0]));
        }
        let said = match (d.searching, d.found) {
            (true, _) => either(format!("Searching this computer… {} files", crate::model::thousands(d.seen.max(0) as usize)), format!("يجري البحث في هذا الجهاز… \u{2066}{}\u{2069} ملف", crate::model::thousands(d.seen.max(0) as usize))),
            (_, Some(n)) => either(format!("{} found", crate::model::thousands(n.max(0) as usize)), format!("عدد النتائج: \u{2066}{}\u{2069}", crate::model::thousands(n.max(0) as usize))),
            _ => t("The newest on this computer and its drives"),
        };
        let body = column![
            container(column![find, container(clamp(said, 1, |x| muted(x).width(Length::Fill))).padding([0, 2])].spacing(8)).padding(Padding { top: 12.0, right: 12.0, bottom: 4.0, left: 12.0 }),
            scroll(container(list).padding(Padding { top: 4.0, right: 8.0, bottom: 10.0, left: 8.0 })).height(Length::Fill)
        ];
        panel(vec![h2("PowerPoint").into(), sp(), again], body.into())
    }
    fn deck_file<'a>(&'a self, f: &'a File) -> El<'a> {
        let on = self.decks.open.as_ref().map(|o| &o.path).or(self.decks.opening.as_ref()) == Some(&f.path) && self.decks.opening.as_ref().is_none_or(|p| *p == f.path);
        let live = self.decks.on.as_ref().is_some_and(|o| o.path == f.path);
        let place = if !f.drive.is_empty() { f.drive.clone() } else if f.online { t("In the cloud") } else { f.folder.clone() };
        let sub = [day_of(f.modified), f.ext.to_uppercase(), place].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        let ink = if on { th::GOLD } else { th::TEXT };
        let mut line = row![].spacing(8).align_y(Alignment::Center);
        if live {
            line = line.push(dot(th::RED, 6.0, 6.0, 3.0));
        }
        line = line.push(container(clamp(f.name.trim().to_string(), 2, move |x| words(x, 14.0, 600, ink).font(plex_ar(600)).dir(aca_ui::Dir::Auto).align(start_side()).line_height(1.35).width(Length::Fill))).width(Length::Fill));
        let inner = column![line, clamp(sub, 1, |x| words(x, 11.5, 400, th::MUTED).align(start_side()).width(Length::Fill))].spacing(3);
        button(inner)
            .width(Length::Fill)
            .padding([9, 10])
            .style(move |_, st| {
                let over = matches!(st, button::Status::Hovered | button::Status::Pressed);
                th::plain_button(if on { th::GOLD_SOFT } else if over { th::RAISED } else { Color::TRANSPARENT }, if on { th::GOLD_LINE } else { Color::TRANSPARENT }, th::R, th::TEXT)
            })
            .on_press(Message::Decks(DeckMsg::Open(f.path.clone())))
            .into()
    }
    fn deck_slides(&self) -> El<'_> {
        let d = &self.decks;
        let middle = |e: El<'static>| -> El<'_> { container(container(e).max_width(420)).center(Length::Fill).padding(20).into() };
        if let Some(p) = &d.opening {
            let name = d.files.iter().find(|f| f.path == *p).map(|f| f.name.clone()).unwrap_or_default();
            return panel(vec![container(clamp(name, 1, |x| words(x, th::FONT_SIZE, 600, th::TEXT).dir(aca_ui::Dir::Auto))).into()], middle(muted(t("Opening…")).into()));
        }
        if let Some((p, why)) = &d.trouble {
            let name = d.files.iter().find(|f| f.path == *p).map(|f| f.name.clone()).unwrap_or_default();
            return panel(vec![container(clamp(name, 1, |x| words(x, th::FONT_SIZE, 600, th::TEXT).dir(aca_ui::Dir::Auto))).into()], middle(note(why).align(aca_ui::Align::Center).into()));
        }
        let Some(o) = &d.open else {
            return panel(vec![h2("Slides").into()], middle(note("Press a presentation to see its slides. Press a slide to put it on the screen.").align(aca_ui::Align::Center).into()));
        };
        iced::widget::responsive(move |size| self.deck_list(o, size.width)).into()
    }
    /// The open presentation in a column so wide
    fn deck_list<'a>(&'a self, o: &'a Open, wide: f32) -> El<'a> {
        // (without the column's edges and the space round its slides)
        let n = self.deck_across(wide - 2.0 - 2.0 * GAP);
        let size = |to: usize, ic: &'static str, says: &str| tip(icon_btn(ic, 30.0, th::SOFT, Tone::FULL, (1..=MOST).contains(&to).then_some(Message::Decks(DeckMsg::Across(to)))), says);
        let count = if o.slides.len() == 1 { t("1 slide") } else { either(format!("{} slides", o.slides.len()), format!("عدد الشرائح: \u{2066}{}\u{2069}", o.slides.len())) };
        let cells: Vec<El> = (0..o.slides.len()).map(|i| self.deck_cell(o, i)).collect();
        let body = scroll(container(grid_of(cells, n, [GAP, GAP])).padding(GAP)).id(iced::widget::Id::new("deckSlides")).height(Length::Fill);
        let name = container(clamp(o.name.clone(), 1, |x| words(x, th::FONT_SIZE, 600, th::TEXT).font(plex_ar(600)).dir(aca_ui::Dir::Auto))).max_width((wide - 220.0).clamp(80.0, 520.0));
        panel(vec![name.into(), dim(count), sp(), size(n + 1, "minus", "Smaller slides"), size(n - 1, "plus", "Larger slides")], body.into())
    }
    fn deck_cell<'a>(&'a self, o: &'a Open, i: usize) -> El<'a> {
        let k = (o.path.clone(), i);
        let up = self.decks.on.as_ref().is_some_and(|x| x.path == o.path && x.i == i);
        let going = self.decks.going.as_ref() == Some(&k);
        let hidden = o.slides.get(i).is_some_and(|x| x.1);
        let pic: El = match self.decks.pics.get(&k) {
            Some(p) => image(p.img.clone()).width(Length::Fill).height(Length::Fill).content_fit(ContentFit::Contain).opacity(if hidden { 0.45_f32 } else { 1.0 }).into(),
            None => Space::new().width(Length::Fill).height(Length::Fill).into(),
        };
        // (made when it comes into sight or is about to, and made again when the slides are larger or smaller)
        let (p, q) = (o.path.clone(), o.path.clone());
        let want = move |s: iced::Size| Message::Decks(DeckMsg::Want(p.clone(), i, s.width));
        let pic = iced::widget::sensor(pic).key((o.path.clone(), i, self.decks.anew)).anticipate(500.0).on_show(want.clone()).on_resize(want).on_hide(Message::Decks(DeckMsg::Unwant(q, i)));
        let edge = if up { th::RED } else if going { th::GOLD } else { th::LINE_2 };
        let over_edge = if up { th::RED } else { th::GOLD_LINE };
        let face = aspect(o.shape, container(pic).padding(2).width(Length::Fill).height(Length::Fill));
        let b = button(face).width(Length::Fill).padding(0).style(move |_, st| {
            let over = matches!(st, button::Status::Hovered | button::Status::Pressed);
            let mut s = th::plain_button(Color::from_rgb8(0x0b, 0x0c, 0x0e), if over { over_edge } else { edge }, th::R, th::TEXT);
            s.border.width = if up || going { 2.0 } else { 1.0 };
            s
        });
        let b = b.on_press(Message::Decks(DeckMsg::Show(o.path.clone(), i)));
        // its number, and whether it is up; the plus: into the plan
        let small = |x: String, bg: Color, ink: Color| -> El<'a> { container(words(x, 11.0, 600, ink)).padding([1, 6]).style(move |_| th::boxed(bg, Color::TRANSPARENT, 4.0)).into() };
        let dark = Color::from_rgba8(12, 13, 15, 0.78);
        let mut foot = row![small((i + 1).to_string(), dark, th::TEXT)].spacing(5).align_y(Alignment::Center);
        if up {
            foot = foot.push(small(t("On screen"), th::RED, Color::WHITE));
        }
        if hidden {
            foot = foot.push(small(t("Hidden slide"), dark, th::SOFT));
        }
        // (its plus, under the mouse; it stays while the slide is in the plan)
        let there = self.plan.items.iter().any(|x| matches!(x, PlanItem::Deck { path, i: j, .. } if *path == o.path && *j == i));
        let plus = tip(
            button(container(icon(if there { "tick" } else { "plus" }, 14.0, if there { th::GOLD } else { th::TEXT })).center(Length::Fill)).width(26).height(26).padding(0)
                .style(move |_, st| th::plain_button(if matches!(st, button::Status::Hovered) { Color::from_rgb8(0x2a, 0x2c, 0x31) } else { dark }, th::LINE_2, 6.0, th::TEXT))
                .on_press(Message::Decks(DeckMsg::Plan(o.path.clone(), i))),
            if there { "Take it out of the plan" } else { "Add to the plan" },
        );
        let corner = |e: El<'a>, x: Alignment, y: Alignment| container(e).width(Length::Fill).height(Length::Fill).align_x(x).align_y(y).padding(7);
        let (start, end) = if is_rtl() { (Alignment::End, Alignment::Start) } else { (Alignment::Start, Alignment::End) };
        let plus: El = if there { plus } else { hover(Space::new().width(26).height(26), plus) };
        let cell = aspect(o.shape, stack![b, corner(foot.into(), start, Alignment::End), corner(plus, end, Alignment::Start)]);
        if up { container(cell).id(iced::widget::Id::new("deckOn")).into() } else { cell }
    }
    /// A slide of a presentation as the plan's rows show it: its picture once it is made.
    pub(crate) fn deck_pic<'a>(&self, path: &str, i: usize, w: f32) -> El<'a> {
        let h = (w * 9.0 / 16.0).round();
        let pic: El<'a> = match self.decks.pics.get(&(path.to_string(), i)) {
            Some(p) => image(p.img.clone()).width(w).height(h).content_fit(ContentFit::Contain).into(),
            None => Space::new().width(w).height(h).into(),
        };
        container(pic).style(|_| container::background(Color::BLACK)).into()
    }
}

/// (a name in Arabic beside its details in English, or the other way round: both begin where the window's lines begin)
pub(crate) fn start_side() -> aca_ui::Align {
    if is_rtl() { aca_ui::Align::Right } else { aca_ui::Align::Left }
}
/// When a file was last changed: the time today, else the day
fn day_of(ms: f64) -> String {
    use chrono::TimeZone;
    let chrono::LocalResult::Single(d) = chrono::Local.timestamp_millis_opt(ms as i64) else { return String::new() };
    let days = (chrono::Local::now().date_naive() - d.date_naive()).num_days();
    match days {
        0 => either(d.format("Today, %-I:%M %p").to_string(), format!("اليوم، \u{2066}{}\u{2069}", d.format("%-I:%M %p"))),
        1 => either(d.format("Yesterday, %-I:%M %p").to_string(), format!("أمس، \u{2066}{}\u{2069}", d.format("%-I:%M %p"))),
        _ => either(d.format("%b %-d, %Y").to_string(), d.format("%-d/%-m/%Y").to_string()),
    }
}
