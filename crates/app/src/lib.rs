//! Arabic Church Assistant, the program that joins the parts (electron/main.js and the start of server.js): finds the
//! app's folder and the data folder, keeps one running copy for a data folder, starts the parts in the old order
//! (settings, the speech engine, media, net, the parts the server calls, then listening) and stops them cleanly.
//!
//! `Backend` is the app without its windows: `--headless` runs one until it is told to quit; the windowed program
//! (`desktop`: the console, the display, Settings of aca-shell) runs the same one.
pub mod backend;
pub mod desktop;
pub mod folders;
pub mod instance;
pub mod net;
pub mod quiet;
pub mod session;
pub mod signals;
pub mod terminal;
pub mod tv;
pub mod wiring;

pub use backend::{Backend, OFFLINE, OFFLINE_SONIOX, Options, READ_ONLY_NOTICE, Signal, SpeechChoice, Start, soniox_offline};
pub use folders::Folders;
pub use net::{Net, NetServices};
pub use terminal::Terminal;
