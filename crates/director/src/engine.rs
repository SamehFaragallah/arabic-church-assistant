//! What engine.js gives the pages (its `return { ... }`), in one place, under the Rust names: normalize, tokenize,
//! parseNumber, findRefs, parseQuery, detectNav, detectNavDetail, refLabel, toArabicDigits, qtokens, spoken, levMax,
//! stripTashkeel, enTokens, isEnglish, Bible, QuoteIndex, FuzzyQuoteIndex, verseSimilarity, alignWords, soft, Detector,
//! Director, Phrases, DEFAULT_PHRASES (default_phrases), LORDS_PRAYER_BEFORE, isLongRef, langRuns, VideoMatcher,
//! SongIndex, SongLines, SongClock, hymnAsked, splitTitle, BOOKS (BOOK_DEFS), version (VERSION).

pub use crate::director::Director;
pub use aca_quotes::{
    Detector, FuzzyQuoteIndex, LORDS_PRAYER_BEFORE, Phrases, QuoteIndex, align_words, default_phrases, en_tokens, is_english, soft, spoken,
    verse_similarity,
};
pub use aca_songs::{SongClock, SongIndex, SongLines, VideoMatcher, hymn_asked, split_title};
pub use aca_text::{
    BOOK_DEFS, Bible, detect_nav, detect_nav_detail, find_refs, is_long_ref, lang_runs, lev_max, normalize, parse_number, parse_query, qtokens,
    ref_label, strip_tashkeel, to_arabic_digits, tokenize,
};

/// engine.js's `version`: the old app's version these rules are ported from
pub const VERSION: &str = "3.4.29";
