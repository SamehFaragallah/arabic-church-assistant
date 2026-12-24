//! aca-director: what goes on the screen by itself, ported faithfully from the old app's `public/engine.js` (lines
//! 3314-4181: the Director, and what the file gives the pages). Deliberate differences from the JS: NOTES.md.

pub mod align;
pub mod director;
pub mod engine;
pub mod slides;
pub mod types;

pub use align::{Seg, Weight, align_pairs, en_eq, ref_key, seg};
pub use director::{
    ChapterAt, Clock, Director, DirectorOpts, Eov, FinalOpts, Gone, InText, LangAt, LiveQ, Mine, PassageRange, ReadIn, RunsDone, Said, ShowAt,
    Track, Undone,
};
pub use slides::Slides;
pub use types::{Card, CardInfo, CardSource, Effect, Finished, Settings, ShowRef, Shown, Sighted};
