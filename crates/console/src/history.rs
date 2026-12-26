//! History: what went on the screen in a service (data\history\<day>.jsonl), each once with a click to put it back, all of
//! it in its order (folded), and the transcript; kept up to date while today is open. app.js 1166-1283 (WHY, histRow,
//! historyLive, loadHistory), 2892-2895 (the day, Save as text…, Open folder); index.html 371-381.
use crate::bible::group;
use crate::live::time_str;
use crate::model::{VRef, Vid, fnum, num, s};
use crate::ui::*;
use crate::{Console, Message, Timer, View};
use aca_ui::para;
use aca_ui::theme::{self as th, Btn, Tone};
use iced::widget::{button, column, container, row};
use iced::{Alignment, Color, Length, Padding, Task};
use indexmap::IndexMap;
use serde_json::{Value, json};

/// a day in the list: its date and its words ("Sun, Dec 21, 2026 · 5 shown")
#[derive(Debug, Clone, PartialEq)]
pub struct DayOpt {
    pub day: String,
    pub label: String,
}
impl std::fmt::Display for DayOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // (« 5 shown» in the language chosen; the date as it is)
        match self.label.rsplit_once(" · ") {
            Some((day, n)) => write!(f, "{day} · {}", aca_ui::i18n::t(n)),
            None => f.write_str(&self.label),
        }
    }
}

#[derive(Default)]
pub(crate) struct HistUi {
    /// histToday, the days, the day open
    pub today: String,
    pub days: Vec<DayOpt>,
    pub day: String,
    /// what went up, once each (newest first, with how many times), and all of it in its order (a song once a run)
    pub items: Vec<(Value, usize)>,
    pub runs: Vec<Value>,
    pub heard: Vec<Value>,
    pub all_open: bool,
    pub error: Option<String>,
    pub loaded: bool,
}

#[derive(Debug, Clone)]
pub enum HistMsg {
    /// /api/history and the day's rows (/api/history/day?d=)
    Loaded(Result<(Value, String, Value), String>),
    Day(DayOpt),
    Export,
    Saved(bool, String),
    Folder,
    /// a row clicked: its line of the history
    Row(Value),
    AllOpen,
}

/// why something went on the screen (the server keeps it with each row)
pub(crate) fn why_text(w: &str) -> Option<&'static str> {
    Some(match w {
        "auto-reference" => "by itself: reference heard",
        "auto-context" => "by itself: verse number heard",
        "auto-quote" => "by itself: quote heard",
        "auto-quote+" => "by itself: quote heard (with the verses before it)",
        "auto-phrase" => "by itself: set prayer",
        "auto-next" | "spoken-next" => "by itself: “next verse” said",
        "auto-prev" | "spoken-prev" => "by itself: “previous verse” said",
        "read-along" | "read-on" => "by itself: followed the reading",
        "end-of-verse" => "by itself: followed the reading (verse ended)",
        "reading-stopped" => "by itself: the reading stopped, back one verse",
        "chapter-opening" => "by itself: chapter announced, opening words heard",
        "card" => "operator: a card",
        "picker" => "operator: Bible tab",
        "search" => "operator: search",
        "plan" => "operator: plan",
        "phone" => "phone remote",
        "arrows" => "operator: next / previous",
        "newest" => "operator: Enter",
        "transcript" => "operator: transcript",
        "history" => "operator: history",
        "operator" | "console" => "operator",
        "back" => "Back",
        "video-ended" => "the video ended",
        "auto-video" => "by itself: its title was said",
        _ => return None,
    })
}
/// keyOf: the same thing gone up again (a verse, a song, a video, a picture, a link, a message)
fn key_of(x: &Value) -> String {
    match s(x, "type") {
        "shown" => match x.get("ref").filter(|r| r.is_object()) {
            Some(r) => {
                let v = r.get("verse").map(|v| v.to_string()).unwrap_or_default();
                let e = r.get("verseEnd").filter(|e| !e.is_null() && *e != &json!(0)).map(|e| e.to_string()).unwrap_or_else(|| v.clone());
                format!("v:{}:{}:{v}-{e}", r.get("book").map(|b| b.to_string()).unwrap_or_default(), r.get("chapter").map(|c| c.to_string()).unwrap_or_default())
            }
            None => format!("v:{}", s(x, "label")),
        },
        "song" => format!("s:{}", x.get("id").map(|i| i.to_string()).unwrap_or_default()),
        "video" => format!("y:{}", s(x, "id")),
        "image" => format!("i:{}", s(x, "name")),
        "deck" => format!("d:{}", s(x, "path")),
        "link" => format!("l:{}", s(x, "kind")),
        "message" => format!("m:{}|{}", s(x, "title"), s(x, "text")),
        _ => String::new(),
    }
}
/// the day's date as the page wrote it ("Sun, Dec 21, 2026")
fn day_label(day: &str) -> String {
    match chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
        Ok(d) => d.format("%a, %b %-d, %Y").to_string(),
        Err(_) => day.to_string(),
    }
}
/// histRow's words: (the main, what it is and how it went up)
fn row_words(x: &Value, n: usize, in_order: bool) -> (String, String) {
    let why = why_text(s(x, "why")).map(|w| format!(" · {w}")).unwrap_or_default();
    let (main, sub) = match s(x, "type") {
        "shown" => (s(x, "label").to_string(), format!("{}{why}", s(x, "labelEn"))),
        "clear" => ("— screen cleared".to_string(), why_text(s(x, "why")).unwrap_or("").to_string()),
        "video" => (s(x, "title").to_string(), format!("Hymn{why}")),
        "song" => {
            let sl: Vec<i64> = if in_order { x.get("slides").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| num(Some(v))).collect()).unwrap_or_default() } else { vec![] };
            let part = match (sl.iter().min(), sl.iter().max()) {
                (Some(a), Some(b)) if sl.len() > 1 => format!(" · slides {} to {}", a + 1, b + 1),
                (Some(a), _) => format!(" · slide {}", a + 1),
                _ => String::new(),
            };
            (s(x, "title").to_string(), format!("Song{part}{why}"))
        }
        "link" => (
            match s(x, "kind") {
                "viewer" => "Viewer: follow along on a phone",
                "pictures" => "Everyone’s photos",
                k => k,
            }
            .to_string(),
            "QR code on the screen".to_string(),
        ),
        "image" => (s(x, "name").to_string(), format!("Picture{why}")),
        "deck" => (s(x, "name").to_string(), format!("PowerPoint · slide {}{why}", num(x.get("i")).unwrap_or(0) + 1)),
        // (the page's <small> ran the lines together: white-space normal)
        _ => (format!("Message: {}", s(x, "title")), s(x, "text").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect()),
    };
    (main, if n > 1 { format!("{sub} · {n} times") } else { sub })
}

impl Console {
    /// loadHistory(day): the days, and the day asked for (else the one open, else today)
    pub(crate) fn load_history(&mut self, day: Option<String>, _live: bool) -> Task<Message> {
        let want = day.or_else(|| (!self.hist.day.is_empty()).then(|| self.hist.day.clone()));
        let c = self.client.clone();
        crate::net::bg(move || {
            let r = c.get("/api/history").and_then(|h| {
                let today = s(&h, "today").to_string();
                let days: Vec<String> = h.get("days").and_then(Value::as_array).map(|a| a.iter().map(|d| s(d, "day").to_string()).collect()).unwrap_or_default();
                let want = want.unwrap_or_else(|| today.clone());
                let pick = if days.contains(&want) || want == today { want } else { days.first().cloned().unwrap_or(today) };
                let d = c.get(&format!("/api/history/day?d={}", crate::net::enc(&pick)))?;
                Ok((h, pick, d))
            });
            Message::History(HistMsg::Loaded(r))
        })
    }
    /// historyLive: the History tab open on today is kept up to date as things go up
    pub(crate) fn history_live(&mut self) {
        if self.view != View::History || self.hist.day != self.hist.today {
            return;
        }
        self.after(700, Timer::HistLive);
    }
    fn hist_loaded(&mut self, h: Value, day: String, d: Value) {
        self.hist.today = s(&h, "today").to_string();
        let mut days: Vec<(String, i64)> = h.get("days").and_then(Value::as_array).map(|a| a.iter().map(|x| (s(x, "day").to_string(), num(x.get("shown")).unwrap_or(0))).collect()).unwrap_or_default();
        if !days.iter().any(|x| x.0 == self.hist.today) {
            days.insert(0, (self.hist.today.clone(), 0));
        }
        self.hist.days = days.iter().map(|(dd, n)| DayOpt { day: dd.clone(), label: format!("{} · {n} shown", day_label(dd)) }).collect();
        self.hist.day = day;
        let rows = d.get("rows").and_then(Value::as_array).cloned().unwrap_or_default();
        let shown: Vec<&Value> = rows.iter().filter(|x| matches!(s(x, "type"), "shown" | "video" | "message" | "clear" | "image" | "deck" | "song" | "link")).collect();
        // Everything that went up, once each, newest first, to put back with a click (the user, 8 Dec 2026: «history tab
        // should show a full list of songs and things the user pressed on, in case they want to go back to it during this
        // session»)
        let mut once: IndexMap<String, (Value, usize)> = IndexMap::new();
        for x in &shown {
            let k = key_of(x);
            if k.is_empty() {
                continue;
            }
            match once.get_mut(&k) {
                Some(o) => {
                    o.1 += 1;
                    o.0 = (*x).clone();
                }
                None => {
                    once.insert(k, ((*x).clone(), 1));
                }
            }
        }
        let mut items: Vec<(Value, usize)> = once.into_values().collect();
        items.sort_by(|a, b| fnum(b.0.get("t")).unwrap_or(0.0).partial_cmp(&fnum(a.0.get("t")).unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
        self.hist.items = items;
        // and all of it in its order (a song once for each run of its slides)
        let mut runs: Vec<Value> = Vec::new();
        for x in &shown {
            if s(x, "type") == "song" {
                if let Some(r) = runs.last_mut().filter(|r| s(r, "type") == "song" && r.get("id") == x.get("id")) {
                    if let Some(Value::Array(sl)) = r.get_mut("slides") {
                        sl.push(x.get("slide").cloned().unwrap_or(Value::Null));
                    }
                    continue;
                }
                let mut y = (*x).clone();
                y["slides"] = json!([x.get("slide").cloned().unwrap_or(Value::Null)]);
                runs.push(y);
            } else {
                runs.push((*x).clone());
            }
        }
        self.hist.runs = runs;
        let heard: Vec<Value> = rows.iter().filter(|x| s(x, "type") == "heard").cloned().collect();
        self.hist.heard = heard[heard.len().saturating_sub(600)..].to_vec();
        self.hist.error = None;
        self.hist.loaded = true;
    }

    pub(crate) fn hist_update(&mut self, m: HistMsg) -> Task<Message> {
        match m {
            HistMsg::Loaded(Ok((h, day, d))) => {
                self.hist_loaded(h, day, d);
                Task::none()
            }
            HistMsg::Loaded(Err(e)) => {
                self.hist.error = Some(e);
                Task::none()
            }
            HistMsg::Day(d) => self.load_history(Some(d.day), false),
            HistMsg::Export => {
                let d = self.hist.day.clone();
                if d.is_empty() {
                    return Task::none();
                }
                let (c, sh) = (self.client.clone(), self.shell.clone());
                crate::net::bg(move || {
                    let name = format!("Arabic Church Assistant {d}.txt");
                    let ok = c.get_bytes(&format!("/api/history/export?d={}", crate::net::enc(&d))).map(|b| sh.save_file(&name, &b)).unwrap_or(false);
                    Message::History(HistMsg::Saved(ok, name))
                })
            }
            HistMsg::Saved(_, _) => Task::none(),
            HistMsg::Folder => {
                let sh = self.shell.clone();
                crate::net::bg(move || {
                    sh.open_folder("history");
                    Message::Noop
                })
            }
            HistMsg::Row(x) => match s(&x, "type") {
                "shown" => match x.get("ref").and_then(VRef::from_json) {
                    Some(r) => self.show(&r, "history"),
                    None => Task::none(),
                },
                "clear" => Task::none(),
                "video" => self.play_video(&Vid { id: s(&x, "id").into(), title: s(&x, "title").into(), ..Vid::default() }, None),
                "song" => match num(x.get("id")) {
                    Some(id) => self.show_slide_of(id, 0, "history"),
                    None => Task::none(),
                },
                "link" => self.show_link(s(&x, "kind")),
                "image" if !s(&x, "name").is_empty() => self.send_image(s(&x, "name"), (1.0, 0.5, 0.5), false),
                "image" => Task::none(),
                "deck" => self.show_deck_slide(s(&x, "path").into(), num(x.get("i")).unwrap_or(0).max(0) as usize, "history"),
                _ => self.or_lost("/api/message", json!({ "title": x.get("title"), "text": x.get("text") })),
            },
            HistMsg::AllOpen => {
                self.hist.all_open = !self.hist.all_open;
                Task::none()
            }
        }
    }

    /// the tab's state in short (Console::probe)
    pub(crate) fn hist_probe(&self) -> Value {
        json!({ "today": self.hist.today, "day": self.hist.day, "days": self.hist.days.iter().map(|d| d.label.clone()).collect::<Vec<_>>(),
            "items": self.hist.items.iter().map(|(x, n)| { let (a, b) = row_words(x, *n, false); format!("{a} | {b}") }).collect::<Vec<_>>(),
            "runs": self.hist.runs.iter().map(|x| { let (a, b) = row_words(x, 1, true); format!("{a} | {b}") }).collect::<Vec<_>>(),
            "heard": self.hist.heard.len(), "error": self.hist.error })
    }

    // ================================================================== the view (index.html 371-381)
    pub(crate) fn history_view(&self) -> El<'_> {
        let sel = self.hist.days.iter().find(|d| d.day == self.hist.day).cloned();
        let head = container(
            row![
                select(self.hist.days.clone(), sel, |d| Message::History(HistMsg::Day(d)), 220.0, th::FONT_SIZE),
                tip(tbtn("Save as text…", Btn::Normal, true, (!self.hist.day.is_empty()).then_some(Message::History(HistMsg::Export))), "Save this service's verses and transcript as a text file"),
                tip(tbtn("Open folder", Btn::Ghost, true, Some(Message::History(HistMsg::Folder))), "Open the folder with all the services"),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([10, 14]);
        let mut body = column![];
        if let Some(e) = &self.hist.error {
            body = body.push(empty(&either(format!("Could not read the history: {e}"), format!("تعذّرت قراءة السجل: {e}"))));
        } else if self.hist.loaded {
            body = body.push(group(&format!("Went on the screen ({})", self.hist.items.len())));
            if self.hist.items.is_empty() {
                body = body.push(empty("Nothing was put on screen yet."));
            } else {
                body = body.push(container(snug(note("The newest first, each once. Click one to put it back on the screen."))).padding(Padding { bottom: 6.0, ..Padding::ZERO }));
            }
            for (x, n) in &self.hist.items {
                body = body.push(hist_row(x, *n, false));
            }
            if !self.hist.runs.is_empty() {
                // .hist-all: folded until asked for
                let said = format!("In the order it went up ({})", self.hist.runs.len());
                body = body.push(container(rule_in(th::LINE)).padding(Padding { top: 14.0, ..Padding::ZERO }));
                body = body.push(container(summary(&said, self.hist.all_open, 13.0, 600, (th::SOFT, th::SOFT), Message::History(HistMsg::AllOpen))).padding([10, 0]));
                if self.hist.all_open {
                    for x in &self.hist.runs {
                        body = body.push(hist_row(x, 1, true));
                    }
                }
            }
            body = body.push(group(&format!("Transcript ({} sentences)", self.hist.heard.len())));
            let said = self.hist.heard.iter().map(|x| para(s(x, "text").to_string()).font(ar_font(400)).size(15.0).line_height(1.7).color(th::TEXT).width(Length::Fill).into());
            body = body.push(iced::widget::Column::with_children(said).spacing(4).padding([4, 0]));
        }
        let body = scroll(container(body).padding(Padding { top: 4.0, right: 12.0, bottom: 12.0, left: 12.0 }).width(Length::Fill)).height(Length::Fill);
        panel(vec![h2("History").into()], column![head, rule_in(th::LINE), body].into())
    }
}

/// .hist-row: when, what, how; a click puts it back on the screen (a cleared screen is not a button)
fn hist_row<'a>(x: &Value, n: usize, in_order: bool) -> El<'a> {
    let (main, sub) = row_words(x, n, in_order);
    let time = aca_ui::i18n::t(&fnum(x.get("t")).map(time_str).unwrap_or_default());
    let clear = s(x, "type") == "clear";
    let tone = if clear { Tone::FULL.fade(0.6, th::PANEL) } else { Tone::FULL };
    let (ink, grey) = (tone.c(th::TEXT), tone.c(th::MUTED));
    // (one line of text: the Naskh name sets it, the small words stand on it; `small` is five sixths of the page's 13 px)
    let on_line = |e: El<'a>, top: f32| container(e).padding(Padding { top, ..Padding::ZERO });
    let r = row![
        on_line(muted(time).color(grey).width(86).align(aca_ui::Align::Left).into(), 4.5),
        container(clamp(aca_ui::i18n::t(&main), 1, move |t| para(t).font(ar_font(600)).size(16.0).line_height(27.0 / 16.0).color(ink).width(Length::Shrink))).max_width(520),
        on_line(clamp(aca_ui::i18n::t(&sub), 1, move |t| words(t, 10.8, 400, grey).dir(aca_ui::Dir::Auto).align(aca_ui::Align::Left).width(Length::Fill)), 5.5).width(Length::Fill),
    ]
    .spacing(10);
    let said = match s(x, "type") {
        "clear" => "",
        "song" => "Put it back on the screen, from its first slide",
        "image" => "Put it back on the screen, whole",
        _ => "Put it back on the screen",
    };
    let b = button(r)
        .width(Length::Fill)
        .padding([6, 4])
        .style(|_, st| th::plain_button(if matches!(st, button::Status::Hovered | button::Status::Pressed) { th::GOLD_SOFT } else { Color::TRANSPARENT }, Color::TRANSPARENT, 0.0, th::TEXT))
        .on_press_maybe((!clear).then(|| Message::History(HistMsg::Row(x.clone()))));
    column![tip(b, said), rule_in(tone.c(th::LINE))].into()
}
