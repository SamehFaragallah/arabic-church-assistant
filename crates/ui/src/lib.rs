//! What every native screen of Arabic Church Assistant shares: the `Para` text widget (Arabic laid out with
//! cosmic-text directly), the fonts and the old settings' names for them, the console's colours and styles, and the
//! app's words in English and Arabic.
pub mod fonts;
pub mod i18n;
pub mod para;
pub mod theme;

pub use para::{Align, Dir, Measure, Para, Span, para};
