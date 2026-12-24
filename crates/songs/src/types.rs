//! What the song rules give: the same fields (and JSON names) as the JS objects the old console and pages used.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A video: { id, title, … } (its playlist, source and whatever else it came with, kept as they are)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Video {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Video {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Video {
        Video { id: id.into(), title: title.into(), extra: Map::new() }
    }
}

/// VideoMatcher.match / process: a video whose title was said. `repeat` only from process (said again within minutes).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VideoMatch {
    pub video: Video,
    pub score: f64,
    /// the title phrase as written in the title, for the "Heard: …" note
    pub phrase: String,
    pub start: usize,
    pub end: usize,
    pub cued: bool,
    pub invited: bool,
    /// safe to play by itself: we were invited to sing or hear it, and its title was heard clearly
    pub sure: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<bool>,
}

/// A song of the video database found by what was said: SongIndex.lookup / near / nearTitles
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TitleMatch {
    pub video: Video,
    pub score: f64,
    pub said: String,
    pub whole: bool,
}

/// A hymn announced or named (SongIndex.process, hymnAsked):
/// kind: "invite" | "cue"; heard: the words after the announcement; matches (may be empty); close: nothing begins exactly
/// like that, these are the nearest; named: called a hymn and we were invited to sing it, words of its own followed;
/// titled: the word for a hymn came right before them; strong; repeat (within 5 minutes); words: all that followed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HymnHit {
    pub kind: &'static str,
    pub heard: String,
    pub matches: Vec<TitleMatch>,
    pub close: bool,
    pub named: bool,
    pub titled: bool,
    pub strong: bool,
    pub repeat: bool,
    pub words: Vec<String>,
}
