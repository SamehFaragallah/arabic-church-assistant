//! What building the indexes over whole Bibles costs, as the app builds them: the Arabic QuoteIndex and
//! FuzzyQuoteIndex over the Van Dyke, the English ones over the KJV, BSB, WEB and ASV together. Time, and memory held
//! after (and at the most while building), counted by the allocator. `cargo test ... --test build_cost -- --nocapture`

mod common;
use aca_quotes::*;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static NOW: AtomicIsize = AtomicIsize::new(0);
static PEAK: AtomicIsize = AtomicIsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        let n = NOW.fetch_add(l.size() as isize, Relaxed) + l.size() as isize;
        PEAK.fetch_max(n, Relaxed);
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        NOW.fetch_sub(l.size() as isize, Relaxed);
    }
}
#[global_allocator]
static A: Counting = Counting;

fn measure<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    let t = Instant::now();
    let x = f();
    let (held, peak) = (NOW.load(Relaxed) - before, PEAK.load(Relaxed) - before);
    eprintln!("{what}: {:?}, holds {:.1} MB (at most {:.1} MB while building)", t.elapsed(), held as f64 / 1e6, peak as f64 / 1e6);
    x
}

#[test]
fn build_cost() {
    let ar = bible("ar_vandyke.json");
    let en: Vec<_> = ["en_kjv.json", "en_bsb.json", "en_web.json", "en_asv.json"].iter().map(|f| bible(f)).collect();
    let qa = measure("Arabic QuoteIndex", || {
        let mut q = QuoteIndex::new(Tokenizer::Arabic);
        q.build(&[&ar]);
        q
    });
    let fa = measure("Arabic FuzzyQuoteIndex", || {
        let mut f = FuzzyQuoteIndex::new(Tokenizer::Arabic);
        f.build(&ar);
        f
    });
    let qe = measure("English QuoteIndex (4 translations)", || {
        let mut q = QuoteIndex::new(Tokenizer::English);
        q.build(&en.iter().collect::<Vec<_>>());
        q
    });
    let fe = measure("English FuzzyQuoteIndex (4 translations)", || {
        let mut f = FuzzyQuoteIndex::new(Tokenizer::English);
        f.build_from(en.iter().flat_map(|b| verses(b)));
        f
    });
    eprintln!("sizes: {} / {} trigrams; {} / {} items", qa.size(), qe.size(), fa.size(), fe.size());
    let words = aca_text::qtokens("زي ما بيقول الكتاب لأنه هكذا أحب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به");
    let t = Instant::now();
    for _ in 0..20 {
        assert!(fa.query(&words, 4, None, None).is_some());
    }
    eprintln!("a fuzzy query of {} words: {:?}", words.len(), t.elapsed() / 20);
    assert!(qa.ready() && fa.ready() && qe.ready() && fe.ready());
}
