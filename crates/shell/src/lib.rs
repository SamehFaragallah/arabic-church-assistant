//! The windows of Arabic Church Assistant (the old electron/main.js + preload.js): one process, one iced daemon with
//! the console, Settings, the display on the projector, the screens' numbers, the tray.
//!
//! `run(Options)` blocks until the app quits. The screen rules are plain functions (`rules`); what they need of the
//! system is behind `platform::Platform` (Windows, a Mac, a fake for tests).
mod check;
pub mod desk;
pub mod graphics;
pub mod graphics_check;
pub mod live;
pub mod platform;
pub mod program;
pub mod rules;
pub mod shown;
pub mod tv;

pub use desk::Cmd;
pub use program::{App, Command, Msg, Options, run};
