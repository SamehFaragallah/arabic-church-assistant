//! aca-text: the text side of the verse rules, ported faithfully from the old app's `public/engine.js`
//! (lines 1-840, 1846-1910, 3305-3377): normalising Arabic, number words, book names, references, the Bible,
//! labels, spoken "next verse", the search box and language runs. Deliberate differences from the JS: NOTES.md.

pub mod bible;
pub mod books;
pub mod lang;
pub mod nav;
pub mod normalize;
pub mod numbers;
pub mod refs;
pub mod tokenize;
pub mod util;

pub use bible::{Bible, BibleError, Passage, VersePos, is_long_ref, parse_query, ref_label};
pub use books::{BOOK_DEFS, BookDef, NUMBERED, SINGLE_CHAPTER};
pub use lang::{en_common, lang_runs};
pub use nav::{NavDetail, NavDir, detect_bare_nav, detect_nav, detect_nav_detail};
pub use normalize::{VERSE_PATCHES, clean_verse, normalize, strip_tashkeel, to_arabic_digits};
pub use numbers::{NumParse, parse_number};
pub use refs::{BookNamed, PlaceAlone, Ref, RefKind, find_refs, find_refs_said, places_alone};
pub use tokenize::tokenize;
pub use util::{edit_dist, en_stem, lev_max, lev1, qtokens, skel};
