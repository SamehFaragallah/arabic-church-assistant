//! aca-quotes: the quote rules, ported faithfully from the old app's `public/engine.js` (lines 841-1845): quote
//! indexes (`QuoteIndex`, word for word; `FuzzyQuoteIndex`, with words heard differently, and the search boxes' forgiving
//! search), the second look (`SecondLook`: which verse shares the most of the last words, whatever their order), the set
//! prayers (`Phrases`) and the `Detector` (what is being quoted or asked for, from the stream of heard
//! sentences). Deliberate differences from the JS: NOTES.md.

pub mod detector;
pub mod fuzzy;
pub mod index;
pub mod phrases;
pub mod second;
pub mod words;

pub use detector::{AlsoIn, Card, CardMatch, Ctx, Detector, DetectorOpts, EarlyCard, Found, Lang, Part, ShortRun, Source, Tuning, Undo};
pub use fuzzy::{FuzzyQuoteIndex, Heard, QueryOpts, SearchHit, SearchOpts, Told};
pub use index::{AtHand, More, QuoteIndex, QuoteMatch, STOP_LIMIT, Tokenizer, VerseRef};
pub use phrases::{LORDS_PRAYER, LORDS_PRAYER_BEFORE, PhraseDef, PhraseItem, PhraseOn, Phrases, Scan, default_phrases, default_phrases_json};
pub use second::{Held, Look, Looker, Place, Second, SecondLook, Sure};
pub use words::{
    Align, AlignOpts, EN_LITTLE, Idle, Similarity, align_weighted, align_words, en_tokens, fillers, idle_words, is_english, is_quote_intro, quote_eq, soft, soft_eq,
    js_log, spoken, str_hash, verse_similarity, without_note,
};
