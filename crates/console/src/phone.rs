//! A phone as the microphone (26 Dec 2026, the user: "If a computer does not have any input methods at all, show a popup at the
//! start saying This computer does not have a microphone. Scan this QR code to use your phone's microphone"): the dialog with
//! the QR code of the phone's page (web/mic.html), opened from "Listen to", or by itself where there is no microphone. It
//! closes by itself once a phone is there.
use crate::model::{s, truthy};
use crate::ui::*;
use crate::{Console, FrameMsg, Message, Timer};
use aca_ui::Align;
use aca_ui::i18n::t;
use aca_ui::theme::{self as th, Btn};
use iced::widget::{column, container, mouse_area, opaque, row};
use iced::{Alignment, Color, Element, Length, Padding, Task};
use serde_json::{Value, json};

type El<'a> = Element<'a, Message>;

/// the input's name (as the engine calls it)
pub(crate) const NAME: &str = "A phone's microphone";
const NO_MIC: &str = "This computer does not have a microphone. Scan this QR code to use your phone's microphone.";
const SCAN: &str = "Scan this QR code to use your phone's microphone.";
const QR: f32 = 232.0;

#[derive(Debug, Clone)]
pub enum PhoneMsg {
    /// from "Listen to", or the banner that no sound comes from the phone
    Open,
    /// its page's link (/api/mic/link)
    Link(Value),
    Again,
    Close,
    /// this computer's own sound instead
    OwnSound,
}

#[derive(Default)]
pub(crate) struct PhoneUi {
    /// the dialog is open; by itself, as there is no microphone
    pub open: Option<bool>,
    /// it was closed without a phone: not by itself again until the program is started again
    not_now: bool,
    /// its page's link: the tunnel's state, what it says, the address
    link: (String, String, String),
    /// a phone came while it is open: said for a moment, then it closes; one is the microphone already
    here: bool,
    there: bool,
    /// it gives nothing but silence, and that is said
    muted: bool,
}

impl Console {
    /// The devices, the settings or the engine's state came: on a computer without any microphone the dialog opens by itself,
    /// once the welcome was read; and closes when one is plugged in.
    pub(crate) fn no_microphone(&mut self) -> Task<Message> {
        let none = self.no_mic();
        if !none && self.phone.open == Some(true) && !self.phone.here {
            self.phone.open = None;
        }
        if !none || self.phone.not_now || self.phone.open.is_some() || !self.sb("welcomeSeen") { Task::none() } else { self.phone_open(true) }
    }
    /// A microphone is what it should listen to, and there is none. (Not when the computer's own sound was chosen, a recording is
    /// tested, or a phone is there; nor before the list was read: there is no system named in it.)
    fn no_mic(&self) -> bool {
        let d = &self.frame.devices;
        let none = d.get("os").is_some_and(Value::is_string) && s(d, "error").is_empty() && d.get("mics").and_then(Value::as_array).is_some_and(|m| m.is_empty());
        none && self.frame.speech.get("input").map(|i| s(i, "kind")) == Some("mic") && self.ss("inputKind") != "loopback"
    }
    /// Listening is turned on, and there is nothing to listen with: a phone, also after "Not now"
    pub(crate) fn listen_with_what(&mut self) -> Task<Message> {
        if self.no_mic() && self.phone.open.is_none() { self.phone_open(true) } else { Task::none() }
    }
    fn phone_open(&mut self, by_itself: bool) -> Task<Message> {
        (self.phone.open, self.phone.here) = (Some(by_itself), false);
        self.frame.menu = None;
        self.post("/api/mic/link", json!({ "action": "open" }), said)
    }
    /// The tunnel changed: the link again, while the dialog is open
    pub(crate) fn load_phone_link(&self) -> Task<Message> {
        if self.phone.open.is_some() { self.get("/api/mic/link", said) } else { Task::none() }
    }
    /// A phone is the microphone now (or is no longer)
    pub(crate) fn on_phone(&mut self, d: &Value) -> Task<Message> {
        // (muted: the phone gives its page nothing but silence, or sound again)
        if let Some(m) = d.get("muted") {
            self.phone.muted = truthy(Some(m));
            if !self.phone.muted {
                self.clear_banner(Some("phoneMuted"));
                return Task::none();
            }
            let (what, then) = if truthy(d.get("off")) {
                ("The phone's screen is off, and its microphone with it.", " Turn it on again. The phone's page can make the screen black instead.")
            } else {
                ("The phone's microphone gives no sound.", " It may be turned off in the phone's settings, or in use by another app.")
            };
            self.banner(vec![(what.into(), true), (then.into(), false)], false, Some("phoneMuted"), None, None);
            return Task::none();
        }
        self.phone.muted = false;
        self.clear_banner(Some("phoneMuted"));
        let there = truthy(d.get("phone"));
        (self.phone.here, self.phone.there) = (there, there);
        if there {
            self.after(1600, Timer::PhoneHere);
        } else {
            self.cancel(Timer::PhoneHere);
        }
        Task::none()
    }
    /// Nothing is heard from the phone: said for as long as it lasts
    pub(crate) fn phone_silent(&mut self) {
        if self.phone.muted {
            return;
        }
        let what = vec![("No sound is coming from the phone.".into(), true), (" Is its page still open? Listening carries on by itself when the sound is back.".into(), false)];
        self.banner(what, false, Some("silent"), None, Some(("Show the QR code".into(), Message::Phone(PhoneMsg::Open))));
    }

    pub(crate) fn phone_update(&mut self, m: PhoneMsg) -> Task<Message> {
        match m {
            PhoneMsg::Open => self.phone_open(false),
            PhoneMsg::Again => self.phone_open(self.phone.open == Some(true)),
            PhoneMsg::Link(l) => {
                self.qr_for(s(&l, "url"));
                self.phone.link = (s(&l, "state").into(), s(&l, "message").into(), s(&l, "url").into());
                self.phone.there = truthy(l.get("phone"));
                if self.phone.there && self.phone.open == Some(true) && !self.phone.here { self.on_phone(&json!({ "phone": true })) } else { Task::none() }
            }
            PhoneMsg::Close => {
                self.phone.not_now |= self.phone.open == Some(true);
                self.phone.open = None;
                Task::none()
            }
            PhoneMsg::OwnSound => {
                self.phone.open = None;
                self.frame_update(FrameMsg::Input("loop:".into()))
            }
        }
    }

    pub(crate) fn phone_probe(&self) -> Value {
        json!({ "open": self.phone.open, "here": self.phone.here, "state": self.phone.link.0, "url": self.phone.link.2 })
    }

    /// The dialog over everything: what to do, the code (its place held while the link is made), what is happening
    pub(crate) fn phone_dialog(&self) -> El<'_> {
        let (by_itself, here) = (self.phone.open == Some(true), self.phone.here);
        let (state, message, url) = &self.phone.link;
        let failed = state == "error";
        let code: El = match self.scr.qr.get(url).filter(|_| state == "on") {
            Some(d) => qr(d, QR),
            None => {
                let said = if failed { "This needs the internet: a phone gives its microphone only to a secure page (https)." } else if message.starts_with("Getting cloudflared") || message.starts_with(crate::images::SLOW) { message.as_str() } else { "Making the link. It can take half a minute…" };
                let c = column![icon("phone", 34.0, th::MUTED), words(t(said), 13.0, 400, th::SOFT).line_height(1.5).align(Align::Center).width(Length::Fill)].spacing(14).align_x(Alignment::Center);
                container(c).padding(18).center(QR).style(|_| th::boxed(th::FIELD, th::LINE_2, 6.0)).into()
            }
        };
        let (mark, now) = if here {
            (th::GREEN, "The phone is connected")
        } else if failed {
            (th::RED, "No link. Is this computer on the internet?")
        } else if self.phone.there {
            (th::GREEN, "A phone is the microphone now")
        } else if state == "on" {
            (th::GOLD, "Waiting for the phone")
        } else {
            (th::MUTED, "Making the link…")
        };
        let mut now: Vec<El> = vec![dot(mark, 8.0, 8.0, 4.0), words(t(now), 13.0, 600, if here { th::GREEN } else { th::TEXT }).into()];
        if failed {
            now.push(link("Try again", 13.0, Message::Phone(PhoneMsg::Again)));
        }
        let title = heavy(words(t(if by_itself { NO_MIC } else { SCAN }), 15.5, 650, th::TEXT).line_height(1.4).width(Length::Fill));
        // (a Mac cannot listen to its own sound)
        let own = by_itself && self.frame.devices.get("loopback") != Some(&Value::Bool(false));
        let mut foot = row![].spacing(12).align_y(Alignment::Center);
        if own {
            foot = foot.push(link("Use this computer's own sound instead", 12.5, Message::Phone(PhoneMsg::OwnSound)));
        }
        foot = foot.push(sp()).push(big(Btn::Normal).h(34.0).px(16.0).of(&[Bit::T(if by_itself { "Not now" } else { "Close" })], Some(Message::Phone(PhoneMsg::Close))));
        let col = column![
            container(title).padding(Padding { top: 24.0, right: 22.0, bottom: 0.0, left: 22.0 }),
            container(code).center_x(Length::Fill).padding(Padding { top: 18.0, bottom: 14.0, ..Padding::ZERO }),
            container(row(now).spacing(8).align_y(Alignment::Center)).center_x(Length::Fill),
            container(foot).padding(Padding { top: 20.0, right: 22.0, bottom: 20.0, left: 22.0 }),
        ];
        let boxed = container(col).width(440).padding(1).style(|_| th::floating(th::PANEL, th::LINE_2, 14.0, th::shadow(24.0, 64.0, 0.55)));
        let back = container(opaque(boxed)).width(Length::Fill).height(Length::Fill).center(Length::Fill).style(|_| container::background(Color::from_rgba8(5, 6, 8, 0.6)));
        crate::cover::cover(opaque(mouse_area(back)))
    }
}

fn said(r: Result<Value, String>) -> Message {
    Message::Phone(PhoneMsg::Link(r.unwrap_or_else(|_| json!({ "state": "error" }))))
}
