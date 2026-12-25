//! aca-songs: the song rules, ported faithfully from the old app's `public/engine.js` (lines 1906-3302): the hymn cues
//! (a song being announced), VideoMatcher (which video a title means), SongIndex (finding a song by its title or words),
//! SongLines (which slide of a song is being sung) and SongClock (when to change the slide by the music).
//! Deliberate differences from the JS: NOTES.md.

mod lists;
pub mod clock;
pub mod index;
pub mod lines;
pub mod quote_words;
pub mod title;
pub mod types;
pub mod util;
pub mod video;
pub mod words;

pub use clock::{ClockMove, ClockOpts, Passes, Slide, SongClock, SongPatterns, Tuning};
pub use index::SongIndex;
pub use lines::{FollowHit, LinesOpts, QueryOpts, SearchOpts, SlideHit, SlideIndex, SlideMatch, SongHit, SongLines};
pub use title::split_title;
pub use types::{HymnHit, TitleMatch, Video, VideoMatch};
pub use video::{Entry, Phrase, VideoMatcher, VideoOpts};
pub use words::{herald, herald_after, hymn_asked, is_talk, names_in, says_hymn, split_ya, tok_sim};
