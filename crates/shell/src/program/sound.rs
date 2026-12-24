//! The window that searches YouTube for a sound and takes it out of a video (23 Dec 2026; the Sounds tab's box): our page
//! `web/sound.html` in a web view of its own (crates/video/src/capture.rs), in the middle of the console's screen like
//! YouTube's sign-in. The page gives what a person keeps there to the program's server itself; the program hears from it
//! only that it is to be closed, or that YouTube wants a sign-in first.
use super::{App, Msg, icon, seq, smallest, video_muted};
use crate::desk::Cmd;
use crate::rules;
use aca_console::SoundAsk;
use aca_video::{Held, VideoEvent, VideoOptions};
use iced::window::{self, Id};
use iced::{Size, Task};

pub struct SoundWin {
    pub id: Id,
    /// the video, or the words to search for, it was opened with
    ask: SoundAsk,
    view: Option<Held>,
}

impl App {
    /// The window for this; the one that is there, with it.
    pub(super) fn open_sound(&mut self, ask: SoundAsk) -> Task<Msg> {
        if let Some(s) = &mut self.sound {
            let id = s.id;
            let again = s.ask != ask;
            s.ask = ask;
            let front = seq(vec![window::minimize(id, false), self.bring_forward(id)]);
            return if again { seq(vec![front, self.sound_page()]) } else { front };
        }
        let least = self.world(|w| smallest(w.console_screen(), rules::SOUND_MIN));
        let (id, open) = window::open(window::Settings {
            size: Size::new(rules::SOUND_SIZE.0 as f32, rules::SOUND_SIZE.1 as f32),
            min_size: Some(least),
            icon: icon(),
            ..window::Settings::default()
        });
        let what = if let SoundAsk::Video(v) = &ask { v } else { "a search" };
        self.note(&format!("The window for a sound from YouTube was opened ({what})."));
        self.sound = Some(SoundWin { id, ask, view: None });
        self.platform.edit_menu(true);
        open.map(Msg::SoundOpened)
    }
    pub(super) fn sound_opened(&mut self, id: Id) -> Task<Msg> {
        let page = self.sound_page();
        match self.world(|w| w.console_screen().map(|s| rules::middle(s, rules::SOUND_SIZE))) {
            Some(r) => seq(vec![self.place(id, r), page]),
            None => page,
        }
    }
    /// The page made in the window (in place of the one before it).
    fn sound_page(&mut self) -> Task<Msg> {
        let Some(s) = &mut self.sound else { return Task::none() };
        s.view = None;
        let (video, words) = match &s.ask {
            SoundAsk::Video(v) => (v.as_str(), ""),
            SoundAsk::Words(w) => ("", w.as_str()),
        };
        let mut o = VideoOptions::sound(&self.desk.base, &self.desk.data, video, words);
        o.offline = self.desk.offline;
        o.muted = self.check.is_some() || video_muted();
        let (id, tx) = (s.id, self.desk.tx.clone());
        window::run(id, move |w| {
            aca_video::open(w, o, move |e| {
                let _ = tx.unbounded_send(Cmd::SoundPage(e));
            })
            .map_err(|e| e.to_string())
        })
        .map(Msg::SoundView)
    }
    pub(super) fn sound_view(&mut self, r: Result<Held, String>) -> Task<Msg> {
        match (r, self.sound.as_mut()) {
            (Ok(h), Some(s)) => {
                s.view = Some(h);
                Task::none()
            }
            (Ok(_), None) => Task::none(),
            (Err(line), _) => self.sound_failed(&line),
        }
    }
    /// It cannot be shown: its window goes, and the console says why.
    fn sound_failed(&mut self, line: &str) -> Task<Msg> {
        self.note(&format!("The window for a sound from YouTube could not be shown: {line}"));
        let said = self.to_console(aca_console::Message::Frame(aca_console::FrameMsg::Fail(String::new(), line.to_string(), "sounds".into())));
        Task::batch([said, self.sound.as_ref().map_or(Task::none(), |s| window::close(s.id))])
    }
    pub(super) fn sound_event(&mut self, e: VideoEvent) -> Task<Msg> {
        match e {
            // (a person types and presses keys there)
            VideoEvent::Shown { .. } => {
                if let Some(v) = self.sound.as_ref().and_then(|s| s.view.as_ref()) {
                    v.with(|v| v.focus());
                }
                Task::none()
            }
            VideoEvent::Page(m) if m == "close" => self.sound.as_ref().map_or(Task::none(), |s| window::close(s.id)),
            VideoEvent::Page(m) if m == "sign-in" => self.command(Cmd::YoutubeAccount(true)),
            VideoEvent::Failed(e) => self.sound_failed(&e.to_string()),
            VideoEvent::Crashed(m) | VideoEvent::LoadFailed(m) => self.sound_failed(&m),
            _ => Task::none(),
        }
    }
    /// The sign-in is over: the video is asked for again.
    pub(super) fn sound_again(&self) {
        if let Some(v) = self.sound.as_ref().and_then(|s| s.view.as_ref()) {
            v.with(|v| v.eval("location.reload()", |_| {}));
        }
    }
}
