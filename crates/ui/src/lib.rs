//! What every native screen of Arabic Church Assistant shares: the `Para` text widget (Arabic laid out with
//! cosmic-text directly), the fonts and the old settings' names for them, the console's colours and styles, and the
//! app's words in English and Arabic.
/// The program's logo for small places, up to about 48 pixels (`tools/logo.py` draws it, and every icon file).
pub const LOGO: &[u8] = include_bytes!("../assets/logo-small.svg");

pub mod fonts;
pub mod i18n;
pub mod para;
pub mod theme;

pub use para::{Align, Dir, Held, Measure, Para, Picking, Span, para, pick};
