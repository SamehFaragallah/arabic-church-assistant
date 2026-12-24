//! The songs' slides index for SongLines (aca-songs' `SlideIndex`): the old app's FuzzyQuoteIndex (aca-quotes) built over
//! every slide as [song, slide, 0, words], as the console builds it (`lyIndex`).

use aca_quotes::FuzzyQuoteIndex;
use aca_songs::{QueryOpts, SearchOpts, SlideHit, SlideIndex, SlideMatch};
use std::sync::Arc;

/// A FuzzyQuoteIndex as the songs' slides index (`new SongLines(fi, titles)` takes it as it is)
#[derive(Clone)]
pub struct Slides(pub Arc<FuzzyQuoteIndex>);

impl Slides {
    /// Every slide of the songs as [song, slide, 0, words], built as the console builds it (`fi.buildFrom(list)`)
    pub fn build<'a, I: IntoIterator<Item = (i64, i64, i64, &'a str)>>(list: I) -> Slides {
        let mut fi = FuzzyQuoteIndex::default();
        fi.build_from(list);
        Slides(Arc::new(fi))
    }
}

impl SlideIndex for Slides {
    fn ready(&self) -> bool {
        self.0.ready()
    }
    fn n(&self) -> usize {
        self.0.n()
    }
    fn ids(&self) -> &[[i64; 3]] {
        self.0.ids()
    }
    fn toks(&self, id: usize) -> Vec<&str> {
        if id < self.0.size() { self.0.toks(id) } else { Vec::new() }
    }
    fn idf(&self, t: &str) -> f64 {
        self.0.idf(t)
    }
    fn post(&self, t: &str) -> Option<&[u32]> {
        self.0.post_of(t)
    }
    fn query(&self, words: &[String], new_from: usize, o: &QueryOpts) -> Option<SlideMatch> {
        let o = aca_quotes::QueryOpts { min_words: o.min_words, min_fresh: o.min_fresh, min_score: o.min_score };
        self.0
            .query(words, new_from, None, Some(&o))
            .map(|m| SlideMatch { book: m.book, chapter: m.chapter, hits: m.hits, block: m.block, block_w: m.block_w, w0: m.w0 })
    }
    fn search(&self, text: &str, o: &SearchOpts) -> Option<Vec<SlideHit>> {
        let o = aca_quotes::SearchOpts { limit: o.limit, need: o.need, need_ratio: o.need_ratio, all_up_to: o.all_up_to, typing: o.typing, pool: o.pool };
        Some(self.0.search(text, &o).into_iter().map(|h| SlideHit { id: h.id, matched: h.matched, of: h.of, sim: h.sim, order: h.order }).collect())
    }
}
