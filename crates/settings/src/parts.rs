//! The parts of the page, each as settings.html laid it out: the middle column's eight parts (built as groups of rows,
//! so the search can keep or hide each row) and the right column's four. Sizes are the old page's, measured in a browser
//! (22 Dec 2026).
use crate::logic::*;
use crate::snap::{Flex, MID, T, aspect, flow, grid, line};
use crate::style::*;
use crate::view::{
    Grp, Item, KEY_IDS, Look, PH_NEW_ID, Part, STT_KEY_ID, U, d_words, gnote, gnote_text, k, k_sized, list_pad, row_box, row_of, row_padded, row_wrap, seg,
    stack_of, typed_side,
};
use crate::{Message, Settings};
use aca_ui::Dir;
use aca_ui::fonts::{ARABIC_FONTS, DISPLAY_FONT_KEYS, NASKH};
use aca_ui::i18n::t;
use iced::widget::{Space, button, column, container, image, pick_list, row, scrollable, stack, text, text_editor, text_input};
use iced::{Background, Border, Color, Element, Length, Padding};
use serde_json::Value;

const SAMPLE: &str = "لِأَنَّهُ هَكَذَا أَحَبَّ ٱللَّهُ ٱلْعَالَمَ";
const SONIOX_URL: &str = "https://console.soniox.com/";
const ESV_URL: &str = "https://api.esv.org/";
const AB_URL: &str = "https://api.bible/";
const APP_URL: &str = "https://github.com/SamehFaragallah/arabic-church-assistant/releases/latest";

/// A screen in the "Show the display on" list.
#[derive(Debug, Clone, PartialEq)]
struct Choice {
    id: String,
    label: String,
}
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}
#[derive(Debug, Clone, PartialEq)]
struct Act(&'static str);
impl std::fmt::Display for Act {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&t(match self.0 {
            "card" => "Card only",
            "show" => "Show passage",
            _ => "Ignore",
        }))
    }
}

/// `.okchip`
fn okchip<'a>() -> Element<'a, Message> {
    container(row![icon_w("check", 13.0, GREEN, 2.6), tx("Saved on this PC", 12.5, GREEN, 500).shrink()].spacing(6).align_y(MID))
        .height(28.0)
        .center_y(28.0)
        .padding([0.0, 10.0])
        .style(fill(Color { a: 0.12, ..GREEN }, 14.0))
        .into()
}
/// `.keyhint`
fn keyhint<'a>(s: String) -> Element<'a, Message> {
    words(s, 12.0, MUTED, 400).shrink().into()
}
fn said_el<'a>(s: &crate::Said, lh: f32) -> Element<'a, Message> {
    let c = match s.kind {
        "ok" => GREEN,
        "bad" => RED_TEXT,
        _ => MUTED,
    };
    words(t(&s.text), 12.5, c, 400).line_height(lh).into()
}
/// `<code>` of a link: one line, cut with "…" at the end
fn code<'a>(s: &str) -> Element<'a, Message> {
    container(T::new(s, mono(400), 12.0, 30.0 / 12.0, SOFT).dir(Dir::Ltr).align(aca_ui::Align::Left).cut())
        .width(Length::Fill)
        .height(32.0)
        .padding(pad(0.0, 10.0, 0.0, 10.0))
        .style(boxed(FIELD, LINE, 7.0))
        .into()
}
/// Words that are a link (`<a>`): lighter under the pointer.
fn link<'a>(words: T, url: &str) -> Element<'a, Message> {
    button(words.hover(LINK_HOVER)).padding(0).style(bare_link(GOLD, LINK_HOVER)).on_press(Message::Link(url.to_string())).into()
}
/// `.keyform input` and its like: 34 high
fn field_input<'a>(placeholder: &str, value: &str, secure: bool, width: impl Into<Length>) -> text_input::TextInput<'a, Message> {
    text_input(&t(placeholder), value)
        .secure(secure)
        .size(13)
        .line_height(text::LineHeight::Relative(1.45))
        .font(ui(400))
        .padding(field_pad(34.0, 13.0, 9.0))
        .width(width)
        .style(field)
}
/// The ✕ at the end of a search box with something in it, `h` high (the browser's own of `type="search"`, which was blue):
/// over the box, `None` while there is nothing to clear.
pub(crate) fn clear_x<'a>(said: &str, h: f32, clear: Message) -> Option<Element<'a, Message>> {
    let sign = container(icon_hover("x", 12.0, MUTED, 2.6, TEXT)).center(Length::Fill);
    let b = button(sign).width(24.0).height(24.0).padding(0).style(bare_link(MUTED, TEXT)).on_press(clear);
    (!said.is_empty()).then(|| container(b).width(Length::Fill).center_y(h).align_x(iced::Alignment::End).padding(Padding { right: 6.0, ..Padding::ZERO }).into())
}
/// A button whose words begin with a sign ("＋ Add one", "↻ Refresh"), the sign drawn: the page's came from whatever font
/// the computer had.
fn btn_sign<'a>(label: &str, sign: char, icon_k: &str, size: f32, width: f32, small: bool, msg: Message) -> Element<'a, Message> {
    let label = t(label);
    let label = label.trim_start_matches(sign).trim();
    let back = crate::snap::rtl_line(label);
    let label = words(label, if small { 12.0 } else { 13.0 }, TEXT, 500).shrink();
    let sign = icon_w(icon_k, size, TEXT, width);
    let r = if back { row![label, sign] } else { row![sign, label] };
    button(container(r.spacing(3.2).align_y(MID)).center_y(Length::Fill))
        .height(if small { 28.0 } else { 32.0 })
        .padding(Padding::from([0.0, if small { 10.0 } else { 12.0 } + line(1.0)]))
        .style(bstyle(B::Normal))
        .on_press(msg)
        .into()
}
/// "✕", drawn (the page's came from the computer's own signs)
fn btn_x<'a>(msg: Message) -> Element<'a, Message> {
    button(container(icon_w("x", 13.5, SOFT, 1.9)).center(Length::Fill).padding(Padding { bottom: 1.0, ..Padding::ZERO })).width(29.8 + 2.0 * line(1.0)).height(28.0).padding(0).style(bstyle(B::Ghost)).on_press(msg).into()
}
/// `select`: 34 high, with the small arrow the browser drew at its end. With Arabic chosen its words stand at the end,
/// before the arrow.
fn select<'a, C: Clone + PartialEq + ToString + 'a>(all: Vec<C>, now: Option<C>, width: f32, msg: impl Fn(C) -> Message + 'a) -> Element<'a, Message> {
    let list = pick_list(all, now.clone(), msg)
        .width(width)
        .text_size(13)
        .text_line_height(text::LineHeight::Relative(1.45))
        .font(ui(400))
        .padding(Padding { left: 14.0 + line(1.0), right: 26.0, ..field_pad(34.0, 13.0, 0.0) })
        .handle(pick_list::Handle::None)
        // (its words are drawn over it, cut where the browser cut them)
        .style(|th, st| pick_list::Style { text_color: Color::TRANSPARENT, ..select_style(th, st) })
        .menu_style(menu_style);
    let said = now.map(|c| c.to_string()).unwrap_or_default();
    let words = container(words(said, 13.0, TEXT, 400).no_wrap()).height(34.0).center_y(34.0).clip(true);
    let arrow = container(icon_w("chev", 14.6, TEXT, 2.6)).height(34.0).center_y(34.0);
    let over = row![words.width(Length::Fill), arrow].spacing(10).padding(Padding { left: 14.0 + line(1.0), right: 1.0, ..Padding::ZERO });
    stack![list, over].width(width).height(34.0).into()
}
fn ss_head<'a>(icon_k: &str, title: &str, extra: Option<Element<'a, Message>>) -> Element<'a, Message> {
    let mut r = row![tile(icon_k, 30.0, 8.0, 16.0, false), tx(title, 15.5, TEXT, 600).shrink()].spacing(10).align_y(MID);
    if let Some(e) = extra {
        r = r.push(e);
    }
    r.into()
}
/// `.sd`
fn sd<'a>(s: &str) -> Element<'a, Message> {
    tx(s, 12.5, MUTED, 400).line_height(1.5).into()
}
/// `.sd.sm`
fn sd_small<'a>(s: &str) -> Element<'a, Message> {
    tx(s, 12.0, H3, 400).line_height(1.5).into()
}
/// Buttons side by side (`.bts`)
fn bts<'a>(list: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    flow(list.into_iter().map(|e| (Flex::Own, e)).collect(), 8.0, 8.0).align(iced::Alignment::Start).into()
}
/// The small squares transparency is shown with (`repeating-conic-gradient`): `a` at the top left, squares of `side`
/// points.
fn squares(w: u32, h: u32, side: u32, a: Color, b: Color) -> image::Handle {
    let (a, b) = (a.into_rgba8(), b.into_rgba8());
    let px = (0..h).flat_map(|y| (0..w).flat_map(move |x| if (x / side + y / side) % 2 == 0 { a } else { b })).collect::<Vec<u8>>();
    image::Handle::from_rgba(w, h, px)
}

impl Settings {
    pub(crate) fn parts_meta(&self) -> Vec<(&'static str, &'static str, String)> {
        vec![
            ("language", "lang", t("Language")),
            ("engine", "mic", t("Listening")),
            ("english", "book", t("English")),
            ("detection", "zap", t("Detection")),
            ("videos", "youtube", t("YouTube videos")),
            ("display", "monitor", t("Display")),
            ("screens", "cast", t("Display screen")),
            ("about", "info", t("About")),
        ]
    }

    pub(crate) fn parts(&self) -> Vec<Part<'_>> {
        vec![
            self.language(),
            self.listening(),
            self.english(),
            self.detection(),
            self.videos(),
            self.display(),
            self.screens(),
            self.about(),
        ]
    }

    fn language(&self) -> Part<'_> {
        let cur = str_or(&self.s, "uiLang", "en");
        let lang = row_of(
            k("Menus and help", &[], &["The app’s menus, buttons and help."], Look::TOP),
            seg(&[("en", "English"), ("ar", "العربية")], &cur, false, Message::UiLang),
            Look::TOP,
        );
        let tut = row_of(
            k("Tutorial", &[], &["What the app does and where to ask for help."], Look::TOP),
            btn("Show the tutorial again", B::Gold, false, None, Some(Message::Tutorial)),
            Look::TOP,
        );
        Part {
            key: "language",
            icon: "lang",
            title: "Language · اللغة",
            title_as_is: true,
            sub: "The app’s menus and help, and the tutorial.",
            groups: vec![Grp {
                id: None,
                title: "",
                items: vec![Item::Card(vec![
                    U::unit(format!("{} {} English العربية", t("Menus and help"), t("The app’s menus, buttons and help.")), lang),
                    U::unit(format!("{} {} {}", t("Tutorial"), t("What the app does and where to ask for help."), t("Show the tutorial again")), tut),
                ])],
            }],
        }
    }

    fn listening(&self) -> Part<'_> {
        let provider = str_of(self.s.get("speechProvider"));
        let mut groups = vec![self.engine_status()];

        // ---- speech recognition: the cards
        let pc = if self.mac { "On this Mac" } else { "On this PC" };
        let auto_desc = self.auto_note.clone().unwrap_or_else(|| {
            "Sameh's AI Speech Model on this computer, the default".to_string()
        });
        let cards = vec![
            self.engine_card("local", "chip", pc, None, "Sameh's AI Speech Model, trained on Arabic and English church sermons, Bible readings and worship, runs on most PCs of the last 10 years and on Macs (6 GB of memory). It comes with the app.", &["Free", "Offline"]),
            self.engine_card("auto", "auto", "Automatic", None, &auto_desc, &["Free"]),
            self.engine_card("soniox", "wave", "Soniox", Some("Hears best"), "Arabic and English, also mixed.", &["About $0.12 an hour", "Online"]),
        ];
        let mut items = vec![Item::Grid(cards)];
        if provider != "soniox" && provider != "local" {
            let note = container(
                row![
                    container(icon("mic", 15.0, ON_GOLD)).width(32.0).height(32.0).center(32.0).style(fill(GOLD, 16.0)),
                    column![
                        rich(
                            &[
                                ("Soniox understands Arabic and English at once", true, GOLD, 600),
                                (", needs the internet, and costs about 12 cents an hour.", true, TEXT, 400)
                            ],
                            13.5
                        )
                        .line_height(1.6)
                        .shrink(),
                        btn_wide(t("Need help setting up Soniox? Press here"), B::GoldOnNote, false, None, Some("arrow"), Length::Shrink, Some(Message::SonioxHelp))
                    ]
                    .spacing(10)
                    .width(Length::Fill)
                ]
                .spacing(14),
            )
            .padding(pad(14.0, 16.0, 14.0, 16.0))
            .width(Length::Fill)
            .style(boxed(GOLD_SOFT, GOLD_LINE, 10.0));
            items.push(Item::Note(
                format!("{} {} {}", t("Soniox understands Arabic and English at once"), t(", needs the internet, and costs about 12 cents an hour."), t("Need help setting up Soniox? Press here")),
                note.into(),
            ));
        }
        items.push(Item::Note(
            t("Soniox needs the internet. If it stops answering, the model on this PC takes over."),
            gnote_text("Soniox needs the internet. If it stops answering, the model on this PC takes over."),
        ));
        groups.push(Grp { id: Some("speech"), title: "Speech recognition", items });

        // ---- Soniox (its key)
        if provider == "soniox" {
            let mut rows = vec![self.stt_row()];
            rows.push(self.sw_row("speechHints", "Tell it the Bible book names and hymn titles", "It hears them better. About a third of a cent each time listening starts.", &[], false, &[]));
            rows.push(U::unit(
                format!("{} {} {}", t("Need help with Soniox?"), t("The steps, with pictures of Soniox’s site."), t("Open the steps")),
                row_of(k("Need help with Soniox?", &[], &["The steps, with pictures of Soniox’s site."], Look::TOP), btn("Open the steps", B::Gold, false, None, Some(Message::SonioxHelp)), Look::TOP),
            ));
            let mut items = vec![Item::Card(rows)];
            if !self.usage.is_empty() {
                items.push(Item::Note(t(&self.usage), gnote(&[(&self.usage, true, MUTED, 400)])));
            }
            groups.push(Grp { id: Some("sttBox"), title: "Soniox", items });
        }

        // ---- the speech model: its words-on-the-screen switch whenever the model on this computer listens
        if on_pc(&self.s, self.model.as_ref()) {
            groups.push(Grp {
                id: Some("modelGroup"),
                title: "Speech model",
                items: vec![Item::Card(vec![
                    self.sw_row("speechPhrases", "Listen for the words on the screen", "It hears the songs and verses shown better.", &[], false, &[]),
                    self.range_row("speechBoost", "How strongly", "", true, &["speechPhrases"]),
                ])],
            });
        }

        // ---- what to listen to
        groups.push(self.inputs());

        // ---- language and timing
        let lang = stack_of(
            k("Language", &[], &["Arabic + English catches English quotes without switching."], Look::TOP),
            seg(&[("auto", "Arabic + English"), ("ar", "Arabic only"), ("en", "English only")], &str_or(&self.s, "listenLang", "ar"), true, |v| {
                Message::Choose("listenLang", v)
            }),
        );
        let mut timing = vec![
            U::unit(format!("{} {} {} {} {}", t("Language"), t("Arabic + English catches English quotes without switching."), t("Arabic + English"), t("Arabic only"), t("English only")), lang),
            self.range_row("pause", "End of a sentence", "Shorter: verses appear sooner. Longer: fewer sentences cut by a breath.", false, &[]),
            self.range_row("sensitivity", "Voice sensitivity", "Higher if quiet speech is missed; lower if music is taken for speech.", false, &[]),
            self.sw_row("autoGain", "Microphone volume", "Make a quiet microphone louder, for listening and for the recording.", &[], false, &[]),
        ];
        // (22 Dec 2026, the user: the laptop's microphone cuts off some of the voice. Windows opens it without its own effects)
        if self.shell.platform() == "win32" {
            timing.push(self.sw_row("micRaw", "Skip the microphone's own noise removal", "Some laptops' noise removal cuts off parts of words.", &[], false, &[]));
            if self.no_raw() {
                let (title, how, open) = ("This microphone cannot skip it", "Turn its effects off in Windows instead.", "Open Windows' sound settings");
                timing.push(U::unit(
                    format!("{} {} {}", t(title), t(how), t(open)),
                    row_wrap(k(title, &[], &[how], Look::TOP), btn(open, B::Normal, true, None, Some(Message::SoundPanel)), Look::TOP),
                ));
            }
        }
        groups.push(Grp { id: None, title: "Language and timing", items: vec![Item::Card(timing)] });

        // ---- records
        let wk = weeks(&self.s);
        let look = Look::under(self.dim_of(&["recordService"]));
        let shown = self.weeks_edit.clone().unwrap_or_else(|| wk.to_string());
        let step_btn = |label: &'static str, m: Message| {
            button(container(words(label, 16.0, look.c(SOFT), 400).shrink()).center(30.0))
                .width(30.0)
                .height(30.0)
                .padding(0)
                .style(list_row(None, look.c(HOVER)))
                .on_press(m)
        };
        let stepper = row![
            container(
                row![
                    step_btn("−", Message::WeeksBy(-1)),
                    Element::from(
                        text_input("", &shown)
                            .on_input(Message::WeeksTyped)
                            .on_submit(Message::WeeksDone)
                            .width(34.0)
                            .size(13)
                            .line_height(text::LineHeight::Relative(1.45))
                            .font(ui(600))
                            .padding(0)
                            .align_x(MID)
                            .style(bare_field(look.c(MUTED)))
                    ),
                    step_btn("+", Message::WeeksBy(1)),
                ]
                .align_y(MID)
            )
            .height(32.0)
            .center_y(32.0)
            .padding(Padding::from([0.0, line(1.0)]))
            .clip(true)
            .style(boxed(look.c(FIELD), look.c(LINE_2), 7.0)),
            tx(weeks_unit(wk), 13.0, look.c(MUTED), 400).shrink()
        ]
        .spacing(10)
        .align_y(MID);
        let folders = bts(vec![
            btn("History", B::Normal, false, None, Some(Message::OpenFolder("history"))),
            btn("Logs", B::Normal, false, None, Some(Message::OpenFolder("logs"))),
            btn("Recordings", B::Normal, false, None, Some(Message::OpenFolder("recordings"))),
        ]);
        groups.push(Grp {
            id: Some("record"),
            title: "Records",
            items: vec![
                Item::Note(
                    t("Kept on this PC. Each service’s history (what was heard and shown) and the logs (60 days) are always kept."),
                    gnote_text("Kept on this PC. Each service’s history (what was heard and shown) and the logs (60 days) are always kept."),
                ),
                Item::Card(vec![
                    self.sw_row("recordService", "Record what is listened to", "About 11 MB an hour.", &[], false, &[]),
                    U::unit(format!("{} {}", t("Keep the recordings for"), t(weeks_unit(wk))), row_of(k("Keep the recordings for", &[], &[], look), stepper.into(), look)),
                    self.sw_row("sendReports", "Send statistics to help app development", "Helps the developer find what the app missed.", &[], false, &[]),
                    U::unit(format!("{} {} {} {}", t("Open a folder"), t("History"), t("Logs"), t("Recordings")), row_wrap(k("Open a folder", &[], &[], Look::TOP), folders, Look::TOP)),
                ]),
            ],
        });

        Part { key: "engine", icon: "mic", title: "Listening", title_as_is: false, sub: "How the app hears the service.", groups }
    }

    /// The speech engine's state, its buttons and its log (`.stat`)
    fn engine_status(&self) -> Grp<'_> {
        let st = &self.eng;
        let state = st.get("state").and_then(Value::as_str).unwrap_or("");
        let (dot_bg, dot) = match engine_dot(state) {
            "ok" => (Color { a: 0.12, ..GREEN }, GREEN),
            "busy" => (GOLD_SOFT, GOLD),
            "bad" => (RED_SOFT, RED),
            _ => (Color { a: 0.12, ..MUTED }, MUTED),
        };
        // (its dot, in a ring of the same colour: `box-shadow: 0 0 0 4px`)
        let ring = container(self::dot(9.0, dot)).width(17.0).height(17.0).center(17.0).style(fill(Color { a: if dot == MUTED { 0.18 } else { 0.2 }, ..dot }, 8.5));
        let pill = container(ring).width(32.0).height(32.0).center(32.0).style(fill(dot_bg, 16.0));
        let words_state = t(&engine_words(state));
        let detail = engine_detail(st);
        let title = rich(&[("Speech engine", true, TEXT, 600), (": ", false, TEXT, 600), (&words_state, false, TEXT, 600)], 14.0).line_height(1.45);
        let mut stt = column![title].spacing(2).width(Length::Fill);
        if !detail.is_empty() {
            // (all of it, on a second line when it needs one: the page cut it with "…")
            stt = stt.push(words(t(&detail), 12.5, MUTED, 400).line_height(1.5));
        }
        let restart_off = self.restart_until.is_some();
        let buttons = bts(vec![
            btn("Restart it", B::Normal, false, Some("restart"), (!restart_off).then_some(Message::EngRestart)),
            btn(if self.log_open { "Hide its log" } else { "Show its log" }, B::Normal, false, Some("log"), Some(Message::EngLog)),
        ]);
        let stat = container(flow(vec![(Flex::Own, pill.into()), (Flex::Grow(1.0, 200.0), stt.into()), (Flex::Own, buttons)], 14.0, 14.0))
            .padding(Padding { top: 12.0, right: 14.0, bottom: 12.0, left: 16.0 });
        let mut c = column![stat].spacing(6);
        let msg = engine_message(st);
        if !msg.is_empty() {
            c = c.push(container(words(t(&msg), 12.5, MUTED, 400).line_height(1.5)).padding(Padding { top: 0.0, right: 16.0, bottom: 12.0, left: 62.0 }));
        }
        if self.log_open {
            let log = scrollable(container(text(self.log.clone()).font(consolas(400)).size(12).line_height(1.5).color(LOG_TEXT)).padding(pad(10.0, 10.0, 10.0, 10.0)).width(Length::Fill))
                .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(15).scroller_width(9).spacing(0)))
                .anchor_bottom()
                .style(list_bars);
            c = c.push(
                container(container(log).max_height(260.0).width(Length::Fill).style(boxed(LOG_BG, LINE, 8.0)))
                    .padding(Padding { top: 0.0, right: 14.0, bottom: 14.0, left: 14.0 }),
            );
        }
        let text_all = format!("{} {} {} {} {}", t("Speech engine"), words_state, detail, t("Restart it"), t(if self.log_open { "Hide its log" } else { "Show its log" }));
        Grp { id: None, title: "", items: vec![Item::Card(vec![U::plain(text_all, c)])] }
    }

    #[allow(clippy::too_many_arguments)]
    fn engine_card(&self, v: &'static str, icon_k: &str, name: &str, badge_: Option<&str>, desc: &str, tags: &[&str]) -> U<'_> {
        let on = self.s.get("speechProvider").and_then(Value::as_str) == Some(v);
        let mut en: Vec<(Flex, Element<'_, Message>)> = vec![(Flex::Own, tx(name, 14.0, TEXT, 600).shrink().into())];
        if let Some(b) = badge_ {
            en.push((Flex::Own, badge(b)));
        }
        let et = tags.iter().map(|tg| (Flex::Own, pill(tx(tg, 11.0, SOFT, 400), 2.0, 8.0, 10.0))).collect();
        let mark: Element<'_, Message> = if on { icon_w("check", 11.0, ON_GOLD, 3.0) } else { Space::new().into() };
        let radio = container(mark)
            .width(18.0)
            .height(18.0)
            .center(18.0)
            .style(boxed_w(if on { GOLD } else { Color::TRANSPARENT }, if on { GOLD } else { hex(0x4a4f57) }, 1.5, 9.0));
        let body = row![
            tile(icon_k, 34.0, 9.0, 17.0, on),
            column![flow(en, 8.0, 8.0), tx(desc, 12.5, MUTED, 400).line_height(1.5), container(flow(et, 6.0, 6.0)).padding(Padding { top: 3.0, ..Padding::ZERO })]
                .spacing(4)
                .width(Length::Fill),
            radio
        ]
        .spacing(12);
        let el = button(body)
            .padding(pad(14.0, 14.0, 14.0, 15.0))
            .width(Length::Fill)
            .style(pick_card(on, 10.0, PANEL))
            .on_press(Message::Choose("speechProvider", v.to_string()));
        let mut text_all = format!("{} {} {}", t(name), t(desc), badge_.map(t).unwrap_or_default());
        for tg in tags {
            text_all += &format!(" {}", t(tg));
        }
        U::unit(text_all, el)
    }

    /// The Soniox key's row
    fn stt_row(&self) -> U<'_> {
        let set = truthy(self.s.get("sonioxKeySet"));
        let hint = str_of(self.s.get("sonioxKeyHint"));
        let editing = self.stt_editing;
        let mut kc = column![k("Soniox key", &[], &["It stays on this PC, and goes only to Soniox."], Look::TOP)].spacing(3).width(Length::Fill);
        if !(set && !editing) {
            let help = rich(
                &[
                    ("Make an account at", true, MUTED, 400),
                    (" ", false, MUTED, 400),
                    ("console.soniox.com", false, GOLD, 400),
                    (", add funds, then API Keys → create one and paste it here.", true, MUTED, 400),
                ],
                12.5,
            );
            kc = kc.push(link(help.line_height(1.55).link("console.soniox.com"), SONIOX_URL));
        }
        let ctl: Element<'_, Message> = if set && !editing {
            let mut r = vec![(Flex::Own, okchip())];
            if !hint.is_empty() {
                r.push((Flex::Own, keyhint(format!("(ends in …{hint})"))));
            }
            r.push((Flex::Own, btn("Change key", B::Normal, false, None, Some(Message::SttChange))));
            flow(r, 8.0, 8.0).into()
        } else {
            flow(
                vec![
                    (Flex::Own, Element::from(field_input("API key", &self.stt_key, true, 210.0).id(STT_KEY_ID).on_input(Message::SttKey).on_submit(Message::SttSave))),
                    (Flex::Own, btn("Save key", B::Primary, false, None, Some(Message::SttSave))),
                ],
                8.0,
                8.0,
            )
            .into()
        };
        let text_all = format!("{} {} {}", t("Soniox key"), t("It stays on this PC, and goes only to Soniox."), t("Saved on this PC"));
        U::unit(text_all, row_wrap(kc.into(), ctl, Look::TOP))
    }

    /// What to listen to: each microphone and the computer's own sound, the chosen one with its level
    fn inputs(&self) -> Grp<'_> {
        let kind = str_or(&self.s, "inputKind", "mic");
        let list = |k: &str| self.devices.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let (mics_l, spk_l) = (list("mics"), list("speakers"));
        let name_of = |x: &Value| str_of(x.get("name"));
        let def_mic = mics_l.iter().find(|m| truthy(m.get("default")));
        let def_spk = spk_l.iter().find(|m| truthy(m.get("default")));
        let mac = self.devices.get("os").and_then(Value::as_str) == Some("darwin");
        // (the whole line is looked up: «Everything this PC plays (…)» is in the list only with its name)
        let first = |s: &str, d: Option<&Value>| (String::new(), t(&format!("{s}{}", d.map(|m| format!(" ({})", name_of(m))).unwrap_or_default())));
        let mut mics: Vec<(String, String)> = vec![first(if mac { "The Mac's default microphone" } else { "Windows default microphone" }, def_mic)];
        mics.extend(mics_l.iter().map(|m| (name_of(m), name_of(m))));
        let mic_name = str_of(self.s.get("micName"));
        if !mic_name.is_empty() && !mics_l.iter().any(|m| name_of(m) == mic_name) {
            mics.push((mic_name.clone(), format!("{mic_name}{}", t(" (not connected right now)"))));
        }
        let mut spk: Vec<(String, String)> = vec![first("Everything this PC plays", def_spk)];
        spk.extend(spk_l.iter().filter(|x| !truthy(x.get("default"))).map(|x| (name_of(x), name_of(x))));
        let loopback_off = self.devices.get("loopback") == Some(&Value::Bool(false));
        // (while a phone is the microphone, none of this computer's own is)
        let phone_on = self.eng["input"]["kind"] == "phone";

        let mut lit = phone_on;
        let mut draw = |items: &[(String, String)], k: &'static str, key: &str| -> Element<'_, Message> {
            let chosen = str_of(self.s.get(key));
            let mut c = column![];
            for (i, (name, label)) in items.iter().enumerate() {
                let on = kind == k && chosen == *name && !phone_on;
                let meter_on = on && !lit;
                lit |= on;
                // (a name longer than its room takes two lines: it is what one chooses by)
                let r = row![radio(on), words(label.clone(), 13.5, TEXT, 500), self.meter(meter_on)].spacing(14).align_y(MID);
                // (each one's line lies on the last px of the one above; the first one's is not seen)
                c = c.push(hline(if i > 0 { ROW_LINE } else { Color::TRANSPARENT })).push(
                    button(r).padding(list_pad(12.0, 16.0, i + 1 == items.len())).width(Length::Fill).style(list_row(None, WHITE_025)).on_press(Message::Input(k.to_string(), name.clone())),
                );
            }
            c.into()
        };
        let mics_el = draw(&mics, "mic", "micName");
        let spk_el = draw(&spk, "loopback", "speakerName");
        let mhead = |s: &str| container(caps(s, 11.0, RAIL_H, 0.06)).padding(Padding { top: 10.0, right: 16.0, bottom: 6.0, left: 16.0 });
        let mut c = column![mhead("Microphones"), mics_el].spacing(5);
        c = c.push(column![Space::new().height(1.0), hline(ROW_LINE), mhead("A phone")]).push(self.phone_row(phone_on));
        if !loopback_off {
            c = c.push(column![Space::new().height(1.0), hline(ROW_LINE), mhead("This PC's sound — a video, Zoom, a stream")]).push(spk_el);
        }
        let mut text_all = format!("{} {} {} QR", t("Microphones"), mics.iter().map(|m| m.1.as_str()).collect::<Vec<_>>().join(" "), t("A phone's microphone"));
        if !loopback_off {
            text_all += &format!(" {} {}", t("This PC's sound — a video, Zoom, a stream"), spk.iter().map(|m| m.1.as_str()).collect::<Vec<_>>().join(" "));
        }
        let note_words = format!("{} {}", t("Speak and watch its bar move. Best: a feed from the sound desk. To test with a recording: the console's microphone menu →"), t("Test with a recording or video…"));
        Grp {
            id: None,
            title: "Listen to",
            items: vec![
                Item::Note(
                    note_words,
                    gnote(&[
                        ("Speak and watch its bar move. Best: a feed from the sound desk. To test with a recording: the console's microphone menu →", true, MUTED, 400),
                        (" ", false, MUTED, 400),
                        ("Test with a recording or video…", true, SOFT, 600),
                    ]),
                ),
                Item::Card(vec![U::plain(text_all, c)]),
            ],
        }
    }

    /// How loud the chosen input is: eight bars, green while someone speaks
    fn meter(&self, on: bool) -> Element<'_, Message> {
        let n = if on { (self.lvl * 8.0).round() as usize } else { 0 };
        let speech = self.level.1 > 0.5;
        let mut m = row![].spacing(3).align_y(iced::Alignment::End).height(18.0);
        for j in 0..8 {
            let c = if j < n { if speech { GREEN } else { hex(0x8a9099) } } else { LINE_2 };
            m = m.push(container(Space::new().width(4.0).height(4.0 + 2.0 * j as f32)).style(fill(c, 1.0)));
        }
        m.into()
    }
    /// A phone's microphone (26 Dec 2026, the user: "I need them to be able to have this option to use their phone as the
    /// microphone under mic settings too even if they have input devices"): pressed, the QR code of its page opens under it
    fn phone_row(&self, on: bool) -> Element<'_, Message> {
        const QR: f32 = 168.0;
        let p = &self.phone;
        let head = button(row![radio(on), words(t("A phone's microphone"), 13.5, TEXT, 500), self.meter(on)].spacing(14).align_y(MID))
            .padding(list_pad(12.0, 16.0, false))
            .width(Length::Fill)
            .style(list_row(None, WHITE_025))
            .on_press(Message::PhoneMic);
        if !p.open {
            return column![hline(Color::TRANSPARENT), head].into();
        }
        let failed = p.state == "error";
        let code: Element<'_, Message> = match p.qr.as_ref().filter(|q| p.state == "on" && q.0 == p.url) {
            Some((_, h)) => container(image(h.clone()).width(QR).height(QR).filter_method(image::FilterMethod::Nearest)).padding(8).style(fill(Color::WHITE, 8.0)).into(),
            None => container(icon_w("phone", 30.0, MUTED, 1.6)).center(QR + 16.0).style(boxed(FIELD, LINE_2, 8.0)).into(),
        };
        let (mark, now) = if on {
            (GREEN, "The phone is connected")
        } else if failed {
            (hex(0xe5484d), "No link. Is this computer on the internet?")
        } else if p.state == "on" {
            (GOLD, "Waiting for the phone")
        } else {
            (MUTED, "Making the link…")
        };
        let mut side = column![
            words(t("Scan it with the phone's camera, then press the button on the page that opens."), 13.5, TEXT, 500).line_height(1.5),
            row![dot(8.0, mark), words(t(now), 13.0, TEXT, 600).shrink()].spacing(8).align_y(MID),
        ]
        .spacing(12)
        .width(Length::Fill)
        .align_x(if aca_ui::i18n::is_rtl() { iced::Alignment::End } else { iced::Alignment::Start });
        if failed {
            side = side.push(btn("Try again", B::Normal, true, None, Some(Message::PhoneAgain)));
        } else if p.state == "starting" && p.message.starts_with("Cloudflare is slow") {
            side = side.push(sd(&p.message));
        }
        let body = container(row![code, side].spacing(18).align_y(MID)).padding(Padding { top: 4.0, right: 16.0, bottom: 16.0, left: 48.0 }).width(Length::Fill);
        column![hline(Color::TRANSPARENT), head, body].into()
    }

    fn english(&self) -> Part<'_> {
        let (_, cur_text) = en_current(&self.s, self.en_list.as_ref());
        let sel = button(
            container(row![words(cur_text.clone(), 13.0, TEXT, 400).cut(), icon_w(if self.en_open { "chevup" } else { "chev" }, 14.0, MUTED, 2.0)].spacing(10).align_y(MID))
                .center_y(Length::Fill),
        )
        .width(280.0)
        .height(34.0)
        .padding(pad(0.0, 10.0, 0.0, 12.0))
        .style({
            let open = self.en_open;
            move |_, _| button::Style {
                background: Some(Background::Color(FIELD)),
                text_color: TEXT,
                border: Border { color: if open { GOLD } else { LINE_2 }, width: line(1.0), radius: 7.0.into() },
                ..Default::default()
            }
        })
        .on_press(Message::EnPick);
        let rline = flow(
            vec![(Flex::Grow(1.0, 240.0), k("English on screen", &[], &["Under the Arabic. Its initials show after each verse."], Look::TOP)), (Flex::Own, sel.into())],
            18.0,
            18.0,
        );
        let mut col = column![rline].spacing(10);
        if self.en_open {
            col = col.push(self.en_panel());
        }
        let missing: Vec<String> = self
            .status
            .get("english")
            .and_then(Value::as_object)
            .map(|o| o.iter().filter(|(_, have)| !truthy(Some(have))).map(|(v, _)| v.to_uppercase()).collect())
            .unwrap_or_default();
        let built_in = if missing.is_empty() { String::new() } else { format!("Still downloading: {} (needs internet).", missing.join(", ")) };
        if !built_in.is_empty() {
            col = col.push(d_words(t(&built_in), MUTED));
        }
        let en_row = U::unit(
            format!("{} {} {} {}", t("English on screen"), t("Under the Arabic. Its initials show after each verse."), cur_text, t(&built_in)),
            row_box(col.into(), Look::TOP),
        );
        let quotes = self.sw_row("englishForEnglish", "English quotes", "Found in any translation, and shown as the Arabic verse with the English under it.", &[], false, &[]);
        let mut groups = vec![Grp { id: Some("enRow"), title: "", items: vec![Item::Card(vec![en_row, quotes])] }];

        // keys for more translations
        let ver = str_of(self.s.get("englishVersion"));
        let esv_shown = ver == "esv";
        let ab_shown = !(ver != "apibible" && truthy(self.s.get("apiBibleKeySet")));
        let mut keys = Vec::new();
        if esv_shown {
            keys.push(self.key_row(0));
        }
        if ab_shown {
            keys.push(self.key_row(1));
        }
        if !keys.is_empty() {
            groups.push(Grp { id: Some("keysGroup"), title: "Keys for more translations", items: vec![Item::Card(keys)] });
        }
        Part { key: "english", icon: "book", title: "English", title_as_is: false, sub: "The English under the Arabic, and English quotes.", groups }
    }

    /// The list of translations under the box (renderEnglishList)
    fn en_panel(&self) -> Element<'_, Message> {
        let search = field_input("Search: NIV, King James, New Living…", &self.en_search, false, Length::Fill)
            .id(crate::view::EN_SEARCH_ID)
            .on_input(Message::EnSearch)
            .padding(Padding { right: if self.en_search.is_empty() { 9.0 } else { 30.0 } + line(1.0), ..field_pad(34.0, 13.0, 9.0) })
            .on_submit(Message::EnEscape);
        let search = stack![Element::from(search)].push(clear_x(&self.en_search, 34.0, Message::EnSearch(String::new())));
        let mut list = column![];
        let mut note: Option<Element<'_, Message>> = None;
        match &self.en_list {
            None => {
                let msg = self.en_error.clone().unwrap_or_else(|| "Getting the list…".into());
                list = list.push(container(words(t(&msg), 12.0, MUTED, 400)).padding(12));
            }
            Some(l) => {
                let rows = en_rows(&self.s, l, &self.en_search);
                if rows.is_empty() {
                    list = list.push(container(words(t(&format!("No translation matches “{}”.", self.en_search.trim())), 12.0, MUTED, 400)).padding(12));
                }
                for (i, r) in rows.iter().enumerate() {
                    if i > 0 {
                        list = list.push(hline(LINE));
                    }
                    let tick = container(T::new(if r.on { "✓" } else { "" }, ui(600), 13.0, 1.45, GOLD).shrink()).width(16.0);
                    let abbr = words(r.abbr.clone(), 13.0, TEXT, 600).cut().width(74.0);
                    let wh = words(t(&r.where_), 11.5, if r.need { GOLD } else { MUTED }, 400).cut();
                    let body = row![tick, abbr, column![words(r.name.clone(), 13.0, TEXT, 400), wh].spacing(1).width(Length::Fill)].spacing(8).align_y(MID);
                    list = list.push(
                        button(body).padding([7.0, 12.0]).width(Length::Fill).style(list_row(r.on.then_some(GOLD_SOFT), WHITE_04)).on_press(Message::EnChoose(r.index)),
                    );
                }
                let n = en_note(l);
                note = Some(if self.en_asking {
                    d_words(t("Asking API.Bible…"), MUTED)
                } else {
                    let (said, error) = (t(&n.text), n.error.as_ref().map(|e| format!(" {}", t(e))).unwrap_or_default());
                    let mut parts: Vec<(&str, bool, Color, u16)> = vec![(&said, false, MUTED, 400)];
                    if !error.is_empty() {
                        parts.push((&error, false, RED_TEXT, 400));
                    }
                    if n.again {
                        parts.extend([(" ", false, MUTED, 400), ("Check again", true, GOLD, 400)]);
                        let words = rich(&parts, 12.5).line_height(1.55).link(&t("Check again")).hover(LINK_HOVER);
                        button(words).padding(0).width(Length::Fill).style(bare_link(GOLD, LINK_HOVER)).on_press(Message::EnRefresh).into()
                    } else {
                        rich(&parts, 12.5).line_height(1.55).into()
                    }
                });
            }
        }
        let list = scrollable(list)
            .id(crate::view::EN_LIST_ID)
            .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(15).scroller_width(9).spacing(0)))
            .style(list_bars);
        let list = container(list).padding(line(1.0)).max_height(320.0).width(Length::Fill).clip(true).style(boxed(FIELD, LINE, 8.0));
        let mut c = column![search, list].spacing(8);
        if let Some(n) = note {
            c = c.push(n);
        }
        c.into()
    }

    /// The ESV key (0) or the API.Bible key (1)
    fn key_row(&self, p: usize) -> U<'_> {
        let (label, set, hint, built_in) = if p == 0 {
            ("ESV key", truthy(self.s.get("esvKeySet")), str_of(self.s.get("esvKeyHint")), truthy(self.s.get("esvKeyBuiltIn")))
        } else {
            ("API.Bible key", truthy(self.s.get("apiBibleKeySet")), str_of(self.s.get("apiBibleKeyHint")), truthy(self.s.get("apiBibleKeyBuiltIn")))
        };
        let kb = &self.keys[p];
        let editing = kb.editing;
        let mut kc = column![k(label, &[], &[], Look::TOP)].spacing(3).width(Length::Fill);
        if !(set && !editing) {
            let help = if p == 0 {
                rich(
                    &[
                        ("Free for churches: make an account at", true, MUTED, 400),
                        (" ", false, MUTED, 400),
                        ("api.esv.org", false, GOLD, 400),
                        // (in Arabic the two English names stand in the line's own order, the first on the right)
                        (if aca_ui::i18n::is_rtl() { " \u{200f}← \u{200f}" } else { " → " }, false, MUTED, 400),
                        ("Create an API application", true, MUTED, 400),
                        (" → paste the key here.", true, MUTED, 400),
                    ],
                    12.5,
                )
            } else {
                rich(
                    &[
                        ("NIV, NKJV and others come from", true, MUTED, 400),
                        (" ", false, MUTED, 400),
                        ("API.Bible", false, GOLD, 400),
                        (": its free plan gives up to 3 of them. Add them to your API.Bible app and paste its key here.", true, MUTED, 400),
                    ],
                    12.5,
                )
            };
            kc = kc.push(link(help.line_height(1.55).link(if p == 0 { "api.esv.org" } else { "API.Bible" }), if p == 0 { ESV_URL } else { AB_URL }));
        }
        if !kb.status.text.is_empty() {
            kc = kc.push(said_el(&kb.status, 1.55));
        }
        let ctl: Element<'_, Message> = if set && !editing {
            let h = if built_in { t("(comes with the app)") } else if hint.is_empty() { String::new() } else { format!("(ends in …{hint})") };
            let mut r = vec![(Flex::Own, okchip())];
            if !h.is_empty() {
                r.push((Flex::Own, keyhint(h)));
            }
            r.push((Flex::Own, btn("Test", B::Normal, false, None, Some(Message::KeyTest(p)))));
            r.push((Flex::Own, btn("Change key", B::Normal, false, None, Some(Message::KeyChange(p)))));
            flow(r, 8.0, 8.0).into()
        } else {
            let ph = if set { "Paste the new key" } else if p == 0 { "ESV API key" } else { "API.Bible key" };
            let input = field_input(ph, &kb.input, true, 210.0).id(KEY_IDS[p]).on_input(move |v| Message::KeyInput(p, v)).on_submit(Message::KeySave(p));
            let mut r: Vec<(Flex, Element<'_, Message>)> = vec![(Flex::Own, Element::from(input)), (Flex::Own, btn("Save key", B::Primary, false, None, Some(Message::KeySave(p))))];
            if set {
                r.push((Flex::Own, btn("Cancel", B::Normal, false, None, Some(Message::KeyCancel(p)))));
            }
            flow(r, 8.0, 8.0).into()
        };
        let text_all = format!("{} {} {}", t(label), t(&kb.status.text), t("Saved on this PC"));
        U::unit(text_all, row_wrap(kc.into(), ctl, Look::TOP))
    }

    fn detection(&self) -> Part<'_> {
        let verses = Grp {
            id: None,
            title: "Verses",
            items: vec![Item::Card(vec![
                self.sw_row("autoShow", "Auto-show", "A reference that is said, like «يوحنا ٣: ١٦», goes up by itself.", &[], false, &[]),
                self.sw_row("readAlong", "Follow the reading", "The next verse goes up when it is read.", &[], false, &[]),
                self.sw_row("readEnd", "Move on as each verse ends", "In an announced passage, or after 3 verses in a row. It stops at the end of a chapter.", &[], true, &["readAlong"]),
                self.range_row("readLead", "How early", "0 waits for the last word; 1 s is about two words before it.", true, &["readAlong", "readEnd"]),
                self.sw_row("navFollow", "Follow “next verse”", "«العدد اللي بعده» or “next verse” moves to the next or the previous verse. A bare «اللي بعده» counts only during a reading.", &[], false, &[]),
            ])],
        };
        let songs = Grp {
            id: None,
            title: "Songs",
            items: vec![Item::Card(vec![
                self.sw_row("songFollow", "Follow the song", "While a song’s words are on the screen, the slide being sung goes up. Off: the slides move with ← → or a click.", &[("Off by default", "warn")], false, &[]),
                self.range_row("songEarly", "When the next slide goes up", "It keeps time with the music, even when the words are not heard.", true, &["songFollow"]),
            ])],
        };
        let mut q = vec![
            self.sw_row("catchQuotes", "Catch quotes", "A verse quoted without its reference makes a card.", &[], false, &[]),
            self.sw_row("autoShowQuotes", "Auto-show quotes", "A clear quote goes up by itself.", &[("Off by default", "warn")], true, &["catchQuotes"]),
            self.range_row("quoteMatch", "How exact a quote must be", "Loose: a few words of the verse. Exact: every word.", true, &["catchQuotes", "autoShowQuotes"]),
            self.sw_row("quoteLive", "Show a quote while it is still being said", "", &[], true, &["catchQuotes", "autoShowQuotes"]),
        ];
        let names = card_only_names(&self.s);
        if !names.is_empty() {
            let line = rich(
                &[
                    ("Card only", true, SOFT, 600),
                    (" (never on screen from a quote, set on their cards): ", true, MUTED, 400),
                    (&format!("{}.", names.join(", ")), false, MUTED, 400),
                ],
                12.5,
            )
            .line_height(1.55);
            q.push(U::unit(
                format!("{} {} {}", t("Card only"), names.join(" "), t("Clear this list")),
                row_wrap(line.into(), btn("Clear this list", B::Ghost, true, None, Some(Message::CardOnlyClear)), Look::TOP),
            ));
        }
        let quotes = Grp { id: None, title: "Quotes", items: vec![Item::Card(q)] };

        // set prayers
        let mut rows: Vec<U<'_>> = Vec::new();
        let last = self.phrases.len().saturating_sub(1);
        for (i, ph) in self.phrases.iter().enumerate() {
            let off = truthy(ph.get("off"));
            let action = str_or(ph, "action", "ignore");
            let act = match action.as_str() {
                "card" => Act("card"),
                "show" => Act("show"),
                _ => Act("ignore"),
            };
            let said = str_of(ph.get("text"));
            let mut ti = text_input(&t("The words, as they are said"), &said)
                .on_input(move |v| Message::PhText(i, v))
                .size(16)
                .line_height(text::LineHeight::Relative(1.45))
                .font(aca_ui::fonts::font(NASKH, 400))
                .padding(field_pad(34.0, 16.0, 9.0))
                .width(Length::Fill)
                .align_x(typed_side(&said));
            if i == last {
                ti = ti.id(PH_NEW_ID);
            }
            let c = if off { over(TEXT, 0.5, FIELD) } else { TEXT };
            // (one turned off is dimmed, but not while it is typed in)
            let ti = Element::from(ti.style(move |th, st| {
                let s = field(th, st);
                text_input::Style { value: if matches!(st, text_input::Status::Focused { .. }) { s.value } else { c }, ..s }
            }));
            // (the words have the line, or most of it in a wide window: 23 Dec 2026, only four or five of them were to be seen)
            let mut r: Vec<(Flex, Element<'_, Message>)> = vec![
                (Flex::Grow(3.0, 420.0), ti),
                (Flex::Own, select(vec![Act("ignore"), Act("card"), Act("show")], Some(act), 170.0, move |a: Act| Message::PhAction(i, a.0.to_string()))),
            ];
            if action != "ignore" {
                let verse = str_of(ph.get("ref"));
                r.push((
                    Flex::Grow(1.0, 130.0),
                    Element::from(field_input("Verse: Matthew 6:9-13", &verse, false, Length::Fill).align_x(typed_side(&verse)).on_input(move |v| Message::PhRef(i, v))),
                ));
            }
            r.push((Flex::Own, btn(if off { "Turn on" } else { "Turn off" }, B::Ghost, true, None, Some(Message::PhOff(i)))));
            r.push((Flex::Own, btn_x(Message::PhDel(i))));
            let el = row_padded(flow(r, 8.0, 8.0).into(), list_pad(10.0, 16.0, i == last), Look::TOP);
            rows.push(U::listed(format!("{} {} {} {}", t("Ignore"), t("Card only"), t("Show passage"), t(if off { "Turn on" } else { "Turn off" })), el, i));
        }
        let mut kc = column![k("Change the list", &[], &["Each is known by its first five words."], Look::TOP)].spacing(3).width(Length::Fill);
        if !self.phrase_status.is_empty() {
            kc = kc.push(d_words(t(&self.phrase_status), MUTED));
        }
        let mut buttons = vec![btn_sign("＋ Add one", '＋', "plus", 13.0, 2.8, false, Message::PhAdd), btn("Save", B::Primary, false, None, Some(Message::PhSave))];
        if self.phrases_custom {
            buttons.push(btn("Back to the built-in list", B::Ghost, false, None, Some(Message::PhReset)));
        }
        rows.push(U::unit(
            format!("{} {} {} {} {}", t("Change the list"), t("Each is known by its first five words."), t("＋ Add one"), t("Save"), t("Back to the built-in list")),
            row_wrap(kc.into(), bts(buttons), Look::TOP),
        ));
        let prayers = Grp {
            id: Some("phrases"),
            title: "Set prayers",
            items: vec![
                Item::Note(
                    t("Said every service, so they are not taken as quotes: «باسم الآب والابن والروح القدس» should not bring up Matthew 28:19."),
                    gnote_text("Said every service, so they are not taken as quotes: «باسم الآب والابن والروح القدس» should not bring up Matthew 28:19."),
                ),
                Item::Card(rows),
                Item::Note(
                    String::new(),
                    gnote(&[
                        ("Ignore", true, SOFT, 600),
                        (": not a quote.", true, MUTED, 400),
                        (" ", false, MUTED, 400),
                        ("Card only", true, SOFT, 600),
                        (": a card, never on screen by itself.", true, MUTED, 400),
                        (" ", false, MUTED, 400),
                        ("Show passage", true, SOFT, 600),
                        (": goes up like a clear quote.", true, MUTED, 400),
                    ]),
                ),
            ],
        };
        Part {
            key: "detection",
            icon: "zap",
            title: "Detection",
            title_as_is: false,
            sub: "What goes on the screen by itself, without a click.",
            groups: vec![verses, songs, quotes, prayers],
        }
    }

    fn videos(&self) -> Part<'_> {
        let mut rows: Vec<U<'_>> = Vec::new();
        let pls: Vec<Value> = self.playlists.get("playlists").and_then(Value::as_array).cloned().unwrap_or_default();
        if pls.is_empty() {
            rows.push(U::unit(t("No playlists yet."), row_box(d_words(t("No playlists yet."), MUTED), Look::TOP)));
        }
        for (i, p) in pls.iter().enumerate() {
            let id = str_of(p.get("id"));
            let title = str_of(p.get("title"));
            let mut parts = vec![(t(&playlist_line(p)), MUTED)];
            if truthy(p.get("error")) {
                parts.push((format!(" ⚠ {}", str_of(p.get("error"))), RED_TEXT));
            }
            let parts: Vec<(&str, bool, Color, u16)> = parts.iter().map(|(s, c)| (s.as_str(), false, *c, 400)).collect();
            let kc = column![words(title.clone(), 14.0, TEXT, 500).line_height(1.35).dir(Dir::Auto), rich(&parts, 12.5).line_height(1.55)].spacing(3).width(Length::Fill);
            let refreshing = self.pl_refreshing.contains(&id);
            let buttons = bts(vec![
                if refreshing {
                    btn("Refreshing…", B::Normal, true, None, Some(Message::PlRefresh(id.clone())))
                } else {
                    btn_sign("↻ Refresh", '↻', "again", 9.4, 2.7, true, Message::PlRefresh(id.clone()))
                },
                btn("Remove", B::Danger, true, None, Some(Message::PlRemove(id.clone(), title.clone()))),
            ]);
            let el = row_padded(flow(vec![(Flex::Grow(1.0, 240.0), kc.into()), (Flex::Own, buttons)], 18.0, 10.0).into(), list_pad(14.0, 16.0, i + 1 == pls.len()), Look::TOP);
            rows.push(U::listed(format!("{title} {} {} {}", t(&playlist_line(p)), t("↻ Refresh"), t("Remove")), el, i));
        }
        let add = flow(
            vec![
                (Flex::Own, Element::from(field_input("Paste a YouTube playlist (or single video) link", &self.pl_input, false, 210.0).on_input(Message::PlInput).on_submit(Message::PlAdd))),
                (Flex::Own, btn(if self.pl_adding { "Loading…" } else { "Add" }, B::Primary, false, None, (!self.pl_adding).then_some(Message::PlAdd))),
            ],
            8.0,
            8.0,
        );
        rows.push(U::unit(
            format!("{} {} {}", t("Add a playlist"), t("A YouTube playlist, or a single video. Saved on this PC."), t("Add")),
            row_wrap(k("Add a playlist", &[], &["A YouTube playlist, or a single video. Saved on this PC."], Look::TOP), add.into(), Look::TOP),
        ));
        let hymns = Grp {
            id: None,
            title: "Hymn titles",
            items: vec![Item::Card(vec![
                self.sw_row("videoDetect", "Detect titles", "When a title is said («هنرنم ترنيمة …»), its video is ready in the console.", &[], false, &[]),
                self.sw_row("videoAutoPlay", "Play automatically", "Only when singing is announced («خلونا نرنم …», “let's sing …”). Otherwise its card has a Play button.", &[], true, &["videoDetect"]),
                self.sw_row("videoPlayOnce", "Play each hymn by itself only once", "", &[], true, &["videoDetect", "videoAutoPlay"]),
            ])],
        };
        // (not in the old page, 22 Dec 2026: YouTube's own sign-in, in a window of the program)
        let account = Grp {
            id: None,
            title: "",
            items: vec![Item::Card(vec![U::unit(
                format!("{} {} {} {}", t("YouTube account"), t("Only if YouTube asks for it."), t("Sign in"), t("Sign out")),
                row_wrap(
                    k("YouTube account", &[], &["Only if YouTube asks for it."], Look::TOP),
                    bts(vec![
                        btn("Sign in", B::Normal, true, None, Some(Message::YoutubeAccount(true))),
                        btn("Sign out", B::Normal, true, None, Some(Message::YoutubeAccount(false))),
                    ]),
                    Look::TOP,
                ),
            )])],
        };
        Part {
            key: "videos",
            icon: "youtube",
            title: "YouTube videos",
            title_as_is: false,
            sub: "Hymn titles said in the service, and their videos.",
            groups: vec![Grp { id: None, title: "Playlists", items: vec![Item::Card(rows)] }, hymns, account],
        }
    }

    fn display(&self) -> Part<'_> {
        // the Arabic fonts, each with a sample (Amiri is not in this version: a saved Amiri shows as Noto Naskh)
        let font_now = str_or(&self.s, "font", "");
        let font_now = if font_now == "amiri" { "naskh".to_string() } else { font_now };
        let sample = if self.s.get("tashkeel") == Some(&Value::Bool(false)) { aca_text::strip_tashkeel(SAMPLE) } else { SAMPLE.to_string() };
        let mut tiles: Vec<Element<'_, Message>> = Vec::new();
        for key in DISPLAY_FONT_KEYS {
            let f = ARABIC_FONTS.iter().find(|f| f.key == key).copied().unwrap_or(ARABIC_FONTS[0]);
            let on = font_now == key;
            // (Jomhuria's letters are small in their size: as much larger as on the screen, in a line as high as the others')
            let big = f.scale.max(1.2) / 1.2;
            let shown = T::new(sample.clone(), aca_ui::fonts::font(f.family, 400), 22.0 * big, 1.75 / big, TEXT).dir(Dir::Rtl).cut();
            let body = column![
                words(f.label, 13.0, TEXT, 600),
                container(shown).padding([2.0, 0.0]),
                // (its lines are as tall as the button's own: 13 px at 1.45)
                tx(f.note, 11.5, MUTED, 400).line_height(13.0 * 1.45 / 11.5).align(aca_ui::Align::Left),
            ];
            tiles.push(
                button(body)
                    .padding(pad(10.0, 12.0, 10.0, 12.0))
                    .width(Length::Fill)
                    .style(pick_card(on, 9.0, FIELD))
                    .on_press(Message::Choose("font", key.to_string()))
                    .into(),
            );
        }
        // (Tasbe7na's look has its own font)
        let style = str_or(&self.s, "slideLook", "own");
        let own_font = if style == "tasbe7na" { "The slide style has its own font." } else { "" };
        let fonts = U::unit(
            format!("{} {} {}", t("Arabic font"), t(own_font), DISPLAY_FONT_KEYS.iter().map(|k| aca_ui::fonts::arabic_font(k).label).collect::<Vec<_>>().join(" ")),
            stack_of(k("Arabic font", &[], &[own_font], Look { sub: false, dim: !own_font.is_empty() }), grid(tiles, 180.0, 8.0).middle().into()),
        );
        let style = U::unit(
            format!("{} {} {} {}", t("Slide style"), t("How songs and verses look on the screen."), t("This app’s"), t("Tasbe7na’s")),
            row_wrap(
                k("Slide style", &[], &["How songs and verses look on the screen."], Look::TOP),
                seg(&[("own", "This app’s"), ("tasbe7na", "Tasbe7na’s")], &style, true, |v| Message::Choose("slideLook", v)),
                Look::TOP,
            ),
        );
        let tashkeel_note = if self.status.get("bibles").and_then(|b| b.get("ar")).and_then(Value::as_str) == Some("plain") {
            "The text with tashkeel is still downloading: the plain text is shown until then (restart the app with internet)."
        } else {
            ""
        };
        let tashkeel = {
            let on = is_on(&self.s, "tashkeel");
            let el = self.sw_box(k("Tashkeel", &[], &["The vowel marks over and under the letters.", tashkeel_note], Look::TOP), on, Look::TOP, Message::Toggle("tashkeel", !on));
            U::unit(format!("{} {} {}", t("Tashkeel"), t("The vowel marks over and under the letters."), t(tashkeel_note)), el)
        };
        let text = Grp {
            id: None,
            title: "Text",
            items: vec![Item::Card(vec![
                style,
                fonts,
                tashkeel,
                self.range_row("textSize", "Text size", "", false, &[]),
                self.range_row("textBold", "Boldness", "", false, &[]),
                self.range_row("lineSpacing", "Line spacing", "", false, &[]),
                self.sw_row("showSongName", "Song name under the words", "Off: the song’s words are larger.", &[], false, &[]),
                self.sw_row("showEnglish", "English underneath", "", &[], false, &[]),
            ])],
        };

        // look
        let layout = row_wrap(
            k("Layout", &[], &[], Look::TOP),
            seg(&[("full", "Full screen"), ("lower", "Lower third")], &str_of(self.s.get("layout")), true, |v| Message::Choose("layout", v)),
            Look::TOP,
        );
        let bg_now = str_of(self.s.get("background"));
        let mut sw: Vec<(Flex, Element<'_, Message>)> = Vec::new();
        for (v, name, c) in [
            ("dark", "Dark", Some(hex(0x16181c))),
            ("black", "Black", Some(Color::BLACK)),
            ("light", "Light", Some(hex(0xf3efe6))),
            ("transparent", "Transparent", None),
            ("green", "Green screen", Some(hex(0x00b140))),
        ] {
            let on = bg_now == v;
            // (the squares of 5 px that transparency is shown with, inside the edge)
            let face: Element<'_, Message> = match c {
                Some(_) => Space::new().into(),
                None => image(squares(88, 56, 10, hex(0x26292d), hex(0x3a3d42)))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(iced::ContentFit::Fill)
                    .filter_method(image::FilterMethod::Nearest)
                    .border_radius(5.0)
                    .into(),
            };
            let swc = container(face)
                .width(48.0)
                .height(32.0)
                .padding(line(2.0))
                .style(boxed_w(c.unwrap_or(hex(0x26292d)), if on { GOLD } else { LINE_2 }, 2.0, 7.0));
            let el = column![swc, tx(name, 11.0, if on { GOLD } else { MUTED }, 400).shrink().no_wrap()].spacing(6).align_x(MID);
            sw.push((Flex::Own, button(el).padding(0).style(bare).on_press(Message::Choose("background", v.to_string())).into()));
        }
        let look = Grp {
            id: None,
            title: "Look",
            items: vec![Item::Card(vec![
                U::unit(format!("{} {} {}", t("Layout"), t("Full screen"), t("Lower third")), layout),
                U::unit(
                    format!("{} {} {} {} {} {}", t("Background"), t("Dark"), t("Black"), t("Light"), t("Transparent"), t("Green screen")),
                    row_wrap(k("Background", &[], &[], Look::TOP), flow(sw, 10.0, 10.0).align(iced::Alignment::Start).into(), Look::TOP),
                ),
            ])],
        };

        // between verses
        let tr_now = str_or(&self.s, "transition", "rise");
        let effects = [("rise", "Fade + rise"), ("fade", "Fade"), ("slideup", "Slide up"), ("slide", "Slide sideways"), ("zoom", "Zoom"), ("none", "Instant (no animation)")];
        let chips = effects
            .iter()
            .map(|(v, label)| {
                let on = tr_now == *v;
                let words = tx(label, 13.0, if on { GOLD } else { SOFT }, if on { 600 } else { 500 }).shrink();
                let words = if on { words } else { words.hover(TEXT) };
                let b = button(words).padding(pad(6.0, 14.0, 6.0, 14.0)).style(chip_btn(on)).on_press(Message::Choose("transition", v.to_string()));
                (Flex::Own, b.into())
            })
            .collect();
        let effect = U::unit(
            format!("{} {} {}", t("Effect"), t("How one verse gives way to the next."), effects.iter().map(|e| t(e.1)).collect::<Vec<_>>().join(" ")),
            stack_of(k("Effect", &[], &["How one verse gives way to the next."], Look::TOP), flow(chips, 8.0, 8.0).into()),
        );
        let speed = {
            let look = Look { sub: false, dim: str_of(self.s.get("transition")) == "none" };
            let (v, w) = range_value(&self.s, "transitionMs");
            U::unit(format!("{} {}", t("Speed"), w), row_of(k("Speed", &[], &[], look), crate::view::rng("transitionMs", v, t(&w), look.dim), look))
        };
        let see = U::unit(
            format!("{} {} {}", t("See it"), t("Plays the change in the preview on the right."), t("▶ Try it in the preview")),
            row_wrap(k("See it", &[], &["Plays the change in the preview on the right."], Look::TOP), btn("▶ Try it in the preview", B::Normal, false, None, Some(Message::TransitionTry)), Look::TOP),
        );
        let between = Grp { id: None, title: "Between verses", items: vec![Item::Card(vec![effect, speed, see])] };
        Part {
            key: "display",
            icon: "monitor",
            title: "Display",
            title_as_is: false,
            sub: "How verses and songs look. The preview on the right follows each change.",
            groups: vec![text, look, between],
        }
    }

    fn screens(&self) -> Part<'_> {
        let mut rows = Vec::new();
        if self.shell.desktop() {
            let auto = Choice { id: String::new(), label: t("Automatic: the second screen (projector)") };
            let mut opts = vec![auto.clone()];
            opts.extend(self.displays.iter().map(|d| Choice { id: d.id.clone(), label: d.label.clone() }));
            let now = str_of(self.s.get("displayId"));
            let sel = opts.iter().find(|o| o.id == now).cloned().or(Some(auto));
            let pl = select(opts, sel, 260.0, |c: Choice| Message::DisplayId(c.id));
            rows.push(U::unit(
                format!("{} {} {}", t("Show the display on"), t("With one screen it opens as a window: maximize it for full screen, Esc to leave."), t("Automatic: the second screen (projector)")),
                row_wrap(k("Show the display on", &[], &["With one screen it opens as a window: maximize it for full screen, Esc to leave."], Look::TOP), pl, Look::TOP),
            ));
            rows.push(self.sw_row("displayAutoOpen", "Open the display when the app starts", "", &[], false, &[]));
        }
        rows.push(self.sw_row("showReference", "Reference after the verse", "«يوحنا ٣: ١٦» at the end of each verse.", &[], false, &[]));
        let cast_words = cast_wireless(self.shell.platform() == "darwin");
        let cast = Grp {
            id: Some("castGroup"),
            title: "Cast to a TV",
            items: vec![Item::Card(vec![
                U::unit(
                    format!("{} {} {}", t("Chromecast or a smart TV"), t("Opens the display in Chrome or Edge, which send it to a Chromecast or a TV on the same Wi-Fi. Keep that window open while it casts."), t("Cast the display")),
                    row_wrap(
                        k("Chromecast or a smart TV", &[], &["Opens the display in Chrome or Edge, which send it to a Chromecast or a TV on the same Wi-Fi. Keep that window open while it casts."], Look::TOP),
                        btn("Cast the display", B::Gold, false, Some("cast"), Some(Message::CastOpen)),
                        Look::TOP,
                    ),
                ),
                U::unit(
                    format!("{} {}", t("A TV that takes a screen without a cable"), t(cast_words)),
                    row_box(k("A TV that takes a screen without a cable", &[], &[cast_words], Look::TOP), Look::TOP),
                ),
            ])],
        };
        Part {
            key: "screens",
            icon: "cast",
            title: "Display screen",
            title_as_is: false,
            sub: "Where the display opens, and what it shows after a verse.",
            groups: vec![Grp { id: None, title: "", items: vec![Item::Card(rows)] }, cast],
        }
    }

    fn about(&self) -> Part<'_> {
        let mut kc = column![k("Arabic Church Assistant", &[], &[], Look::TOP)].spacing(3).width(Length::Fill);
        if !self.version.is_empty() {
            kc = kc.push(d_words(t(&format!("Version {}", self.version)), MUTED));
        }
        kc = kc.push(
            rich(&[("Made by", true, MUTED, 400), (" ", false, MUTED, 400), ("Sameh Welson Faragallah", true, SOFT, 600), (". Free to share with other churches.", true, MUTED, 400)], 12.5)
                .line_height(1.55),
        );
        let page = link(tx("The app’s page ↗", 13.0, GOLD, 600).shrink(), APP_URL);
        let about = flow(vec![(Flex::Own, logo(36.0)), (Flex::Grow(1.0, 240.0), kc.into()), (Flex::Own, page)], 18.0, 10.0);
        let mut groups = vec![Grp {
            id: None,
            title: "",
            items: vec![Item::Card(vec![U::unit(
                format!("{} {} {} {}", t("Arabic Church Assistant"), t("Made by"), t(". Free to share with other churches."), t("The app’s page ↗")),
                row_box(about.into(), Look::TOP),
            )])],
        }];
        let view = self.update.as_ref().map(update_view);
        if !matches!(view, Some(None)) {
            let v = view.flatten();
            let state_words = self.update_override.clone().or_else(|| v.as_ref().map(|v| v.text.clone())).unwrap_or_default();
            let mut kc = column![k("Check for updates", &[], &[], Look::TOP)].spacing(3).width(Length::Fill);
            if !state_words.is_empty() {
                kc = kc.push(d_words(t(&state_words), MUTED));
            }
            let mut buttons = vec![btn("Check now", B::Normal, false, None, (!self.update_checking).then_some(Message::UpdateCheck))];
            if let Some(r) = v.as_ref().and_then(|v| v.restart) {
                buttons.push(btn(r, B::Primary, false, None, Some(Message::UpdateRestart)));
            }
            if let Some(p) = v.as_ref().and_then(|v| v.page.clone()) {
                buttons.push(btn("Open the download page", B::Link, false, None, Some(Message::Link(p))));
            }
            groups.push(Grp {
                id: Some("updatesRow"),
                title: "Updates",
                items: vec![Item::Card(vec![
                    self.sw_row("autoUpdate", "Update by itself when a new version is out", "It downloads in the background, and goes in when the app is idle or at the next start.", &[], false, &[]),
                    U::unit(format!("{} {} {}", t("Check for updates"), t(&state_words), t("Check now")), row_wrap(kc.into(), bts(buttons), Look::TOP)),
                ])],
            });
        }
        Part { key: "about", icon: "info", title: "About", title_as_is: false, sub: "The version, updates, and who made the app.", groups }
    }

    // ---- the right column ----

    pub(crate) fn preview_part<'a>(&'a self, preview: Option<Element<'a, Message>>) -> Element<'a, Message> {
        let live = row![dot(7.0, GREEN), tx("Live", 12.0, MUTED, 400).shrink()].spacing(6).align_y(MID);
        let head = row![ss_head("eye", "Preview", None), Space::new().width(Length::Fill), live].align_y(MID);
        let lit = self.cur[0] == "display";
        let pv: Element<'a, Message> = match preview {
            Some(p) => p,
            None => container(tx("Display preview", 12.0, MUTED, 400).shrink()).center(Length::Fill).into(),
        };
        // (what is behind it when it is transparent: squares of 10 px)
        let behind: Element<'a, Message> = if str_of(self.s.get("background")) == "transparent" {
            image(squares(66, 38, 2, hex(0x2a2a2a), hex(0x222222)))
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(iced::ContentFit::Fill)
                .filter_method(image::FilterMethod::Nearest)
                .border_radius(6.0)
                .into()
        } else {
            container(Space::new()).width(Length::Fill).height(Length::Fill).style(fill(hex(0x222222), 6.0)).into()
        };
        let pbox = aspect(container(stack![behind, container(pv).width(Length::Fill).height(Length::Fill)]).clip(true), 16.0 / 9.0);
        let saved = row![
            words(t("✓ Saved."), 12.5, if self.saved_until.is_some() { GREEN } else { Color::TRANSPARENT }, 500).shrink(),
            tx("Every display changes as you go.", 12.5, MUTED, 400).shrink()
        ]
        .spacing(6)
        .padding([0.0, 2.0]);
        let card = container(column![pbox, saved].spacing(10))
            .padding(pad(10.0, 10.0, 10.0, 10.0))
            .width(Length::Fill)
            .style(boxed(PANEL, if lit { over(GOLD, 0.6, PANEL) } else { LINE }, 10.0));
        column![head, card].spacing(12).into()
    }

    pub(crate) fn feedback_part(&self) -> Element<'_, Message> {
        let mut c = column![sd("Something not working, or an idea that would help? It goes straight to the developer.")].spacing(10);
        if !self.fb_open {
            c = c.push(btn("Write to the developer", B::Gold, false, None, Some(Message::FbOpen)));
        } else {
            let kind = seg(&[("problem", "A problem"), ("idea", "An idea")], self.fb_kind, true, |v| Message::FbKind(if v == "idea" { "idea" } else { "problem" }));
            let ph = if self.fb_kind == "idea" { "What would help?" } else { "What happened? What was said, and what came up (or didn’t)?" };
            // (4 lines of 13 px at 1.5)
            let ed = text_editor(&self.fb_text)
                .placeholder(t(ph))
                .on_action(Message::FbText)
                .height(98.0)
                .size(13)
                .line_height(text::LineHeight::Relative(1.5))
                .font(ui(400))
                .padding(pad(9.0, 12.0, 9.0, 12.0))
                .style(editor_style);
            let email = field_input("Your email, for an answer", &self.fb_email, false, Length::Fill)
                .line_height(text::LineHeight::Relative(1.5))
                .padding(pad(6.0, 9.0, 6.0, 9.0))
                .on_input(Message::FbEmail)
                .on_submit(Message::FbSend);
            let foot = row![
                tx("The app's version and this PC's name go with it.", 12.0, MUTED, 400).line_height(1.5),
                btn("Cancel", B::Normal, false, None, Some(Message::FbCancel)),
                btn("Send", B::Primary, false, None, (!self.fb_sending).then_some(Message::FbSend)),
            ]
            .spacing(8)
            .align_y(MID);
            c = c.push(column![kind, Element::from(ed), Element::from(email), foot].spacing(10));
        }
        if !self.fb_status.text.is_empty() {
            c = c.push(said_el(&self.fb_status, 1.5));
        }
        let flash = self.fb_flash_until.is_some();
        let card = container(c).padding(pad(14.0, 14.0, 14.0, 14.0)).width(Length::Fill).style(boxed(PANEL, LINE, 10.0));
        // (`.fb.flash .scard { box-shadow: 0 0 0 2px }`: a gold ring round it for a moment)
        let card: Element<'_, Message> = if flash {
            let ring = container(Space::new()).width(Length::Fill).height(Length::Fill).style(boxed_w(Color::TRANSPARENT, GOLD, 2.0, 11.0));
            stack![card, ring].into()
        } else {
            card.into()
        };
        column![ss_head("bulb", "Ideas and problems", None), card].spacing(12).into()
    }

    pub(crate) fn remote_part(&self) -> Element<'_, Message> {
        let address = lan_remote(&self.status);
        let pin = if self.pin.is_empty() { "····".to_string() } else { self.pin.clone() };
        let f = consolas(600);
        let pin = T::new(pin, f, 15.0, aca_ui::fonts::normal_line_height(f), GOLD).spaced(0.3);
        // (the last letter's room too, as the browser had it)
        let pin_w = pin.natural().max(4.0 * 15.0 * 0.85);
        let pinbox = container(container(pin.shrink()).width(pin_w)).height(32.0).center_y(32.0).padding(pad(0.0, 14.0, 0.0, 14.0)).style(boxed(FIELD, LINE, 7.0));
        let mut top = column![sd("For whoever runs the screen: verses, songs, the next slide, videos and messages.")].spacing(12).padding(14);
        if self.status.is_null() {
            top = top.push(code("…"));
        } else if address.is_empty() {
            top = top.push(sd("This PC is not on a network right now."));
        } else {
            let mut scan = row![].spacing(14).align_y(MID);
            if let Some((_, qr)) = &self.lan_qr {
                scan = scan.push(qr_box(qr.clone()));
            }
            let what = column![tx("Scan it with a phone on the same Wi-Fi", 13.5, TEXT, 600), sd("The remote opens at once, with no PIN to type.")].spacing(6).width(Length::Fill);
            top = top.push(scan.push(what)).push(column![tx("Or open this address on the phone", 13.0, TEXT, 500), code(&address)].spacing(6));
            top = top.push(row![tx("and enter the PIN", 13.0, TEXT, 500), pinbox].spacing(10).align_y(MID));
        }
        let tv = self.tunnel.as_ref().map(tunnel_view);
        let (disabled, checked, mut note) = match &tv {
            Some(v) => (v.disabled, v.checked, v.note.clone()),
            None => (false, false, String::new()),
        };
        if self.tunnel_new_until.is_some() && tv.as_ref().is_some_and(|v| v.url.is_some()) {
            note = "This is the new link. The old one no longer works.".into();
        }
        let sw = switch(checked, disabled.then_some((0.5, PANEL)));
        let srow = button(
            row![
                k_sized("From any network", &[], &["For a phone on mobile data or another Wi-Fi. The link changes each time; no PIN needed."], Look::TOP, 13.5, 12.0),
                sw
            ]
            .spacing(12)
            .align_y(MID),
        )
        .padding([12.0, 14.0])
        .width(Length::Fill)
        .style(bare)
        .on_press_maybe((!disabled).then_some(Message::TunnelToggle(!checked)));
        let mut c = column![top, hline(ROW_LINE), srow];
        if !note.is_empty() {
            c = c.push(container(words(t(&note), 12.5, MUTED, 400).line_height(1.5)).padding(Padding { top: 0.0, right: 14.0, bottom: 12.0, left: 14.0 }));
        }
        if let (Some(url), Some((_, qr))) = (tv.as_ref().and_then(|v| v.url.clone()), &self.tunnel_qr) {
            let copied = self.tunnel_copied_until.is_some();
            let qside = column![
                sd("Scan it with the phone's camera."),
                code(&short_link(&url)),
                bts(vec![
                    btn(if copied { "Copied" } else { "Copy link" }, B::Normal, true, None, Some(Message::TunnelCopy)),
                    btn("New link", B::Normal, true, None, Some(Message::TunnelNew)),
                ])
            ]
            .spacing(8)
            .width(Length::Fill);
            let r = 10.0 - line(1.0);
            c = c.push(hline(ROW_LINE)).push(
                container(row![qr_box(qr.clone()), qside].spacing(14).align_y(MID)).padding(14).width(Length::Fill).style(move |_| container::Style {
                    background: Some(Background::Color(SUB_BG)),
                    border: Border { radius: iced::border::Radius { bottom_left: r, bottom_right: r, ..Default::default() }, ..Default::default() },
                    ..Default::default()
                }),
            );
        }
        let card = container(c).padding(line(1.0)).width(Length::Fill).style(card_box);
        column![ss_head("phone", "Phone remote", Some(tag("with a PIN", "", None))), card].spacing(12).into()
    }

    pub(crate) fn viewer_part(&self) -> Element<'_, Message> {
        let url = self.viewer_url();
        let mut qrrow = row![].spacing(14).align_y(MID);
        if let (false, Some((_, qr))) = (url.is_empty(), &self.viewer_qr) {
            qrrow = qrrow.push(qr_box(qr.clone()));
        }
        qrrow = qrrow.push(
            column![
                tx("Scan it to follow along", 13.5, TEXT, 600),
                sd("For anyone in church: what is on the screen and what is said, translated as it is said. It changes nothing.")
            ]
            .spacing(8)
            .width(Length::Fill),
        );
        let mut c = column![container(qrrow).padding(14)];
        if !url.is_empty() {
            let where_ = if self.web_viewer.is_empty() {
                "Works on the church Wi-Fi. Turn on \"From any network\" for a link that works anywhere."
            } else {
                "Works on any network while \"From any network\" is on."
            };
            let copied = self.viewer_copied_until.is_some();
            let shown = self.viewer_shown_until.is_some();
            let box_ = column![
                lhead("Its link", where_),
                row![code(&url), btn(if copied { "Copied" } else { "Copy link" }, B::Normal, false, None, Some(Message::ViewerCopy))].spacing(8).align_y(MID),
                btn(if shown { "It is on the screen" } else { "Show it on the screen" }, B::Gold, false, Some("monitor"), (!self.viewer_busy).then_some(Message::ViewerShow)),
                sd_small("A big code on the display, for anyone in church to scan. Also in the console: Images → Display links."),
            ]
            .spacing(10)
            .padding(14);
            c = c.push(hline(ROW_LINE)).push(box_);
        }
        let mut langs: Vec<(Flex, Element<'_, Message>)> =
            ["English", "Español", "Français", "Deutsch", "Português", "Русский", "中文", "한국어"].into_iter().map(|l| (Flex::Own, pill(words(l, 12.0, SOFT, 400), 3.0, 10.0, 14.0))).collect();
        langs.push((Flex::Own, pill(tx("+ 13 more", 12.0, MUTED, 400), 3.0, 10.0, 14.0)));
        c = c
            .push(hline(ROW_LINE))
            .push(column![lhead("Live translation in 21 languages", "Each phone picks its own."), flow(langs, 6.0, 6.0)].spacing(10).padding(14));
        let card = container(c).padding(line(1.0)).width(Length::Fill).style(card_box);
        column![ss_head("lang", "Viewer", Some(tag("no PIN", "good", None))), card].spacing(12).into()
    }
}

/// `.lhead`: a few words and what they mean, beside them when there is room, else on the next line
fn lhead<'a>(head: &str, said: &str) -> Element<'a, Message> {
    let said = tx(said, 12.5, MUTED, 400).line_height(1.5).shrink();
    flow(vec![(Flex::Own, tx(head, 13.0, TEXT, 500).shrink().into()), (Flex::Own, said.into())], 8.0, 4.0).into()
}

/// The mark of a list's row: a ring, gold with a dot when it is the one chosen
fn radio<'a>(on: bool) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if on { dot(8.0, GOLD) } else { Space::new().into() };
    container(mark).width(18.0).height(18.0).center(18.0).style(boxed_w(Color::TRANSPARENT, if on { GOLD } else { hex(0x4a4f57) }, 1.5, 9.0)).into()
}
/// `.qr`: a white square round the code, 76 px
fn qr_box<'a>(h: image::Handle) -> Element<'a, Message> {
    container(image(h).width(76.0).height(76.0).filter_method(image::FilterMethod::Nearest)).padding(6).style(fill(Color::WHITE, 8.0)).into()
}
