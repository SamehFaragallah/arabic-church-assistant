//! Stage 5: what building the indexes costs (time, and the heap they keep), and how long a sentence takes. Prints the
//! numbers (`cargo test --profile fast -p aca-songs --test build_numbers -- --nocapture`).
mod common;
use aca_songs::{SongIndex, Video, VideoMatcher};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

#[test]
fn build_time_and_memory() {
    let d = common::load("videos.json");
    let videos: Vec<Video> = serde_json::from_value(d["videos"].clone()).expect("videos");
    let mb = |b: isize| b as f64 / 1e6;
    for times in [1usize, 4] {
        // (4: the list four times over, each title with another id: a database of ~10,000 songs)
        let list: Vec<Video> = (0..times).flat_map(|r| videos.iter().map(move |v| Video { id: format!("{}-{r}", v.id), ..v.clone() })).collect();
        let n = list.len();
        let before = LIVE.load(Ordering::Relaxed);
        let t = Instant::now();
        let si = SongIndex::new(list);
        let took = t.elapsed();
        let kept = LIVE.load(Ordering::Relaxed) - before;
        eprintln!("SongIndex over {n} titles: built in {took:?}, keeps {:.1} MB", mb(kept));
        let mut si = si;
        let says = ["خلونا نرنم مع بعض ترنيمة مالي سواك يا سيدي", "يلا نرنم ترنيمة تفوك الأسر", "النهارده هنتكلم عن النعمة", "ترنيمة باركي يا نفس الراب"];
        let t = Instant::now();
        for (i, x) in says.iter().cycle().take(40).enumerate() {
            si.process(x, 1000.0 + i as f64 * 400000.0);
        }
        eprintln!("  process: {:?} a sentence; search: {:?}", t.elapsed() / 40, {
            let t = Instant::now();
            si.search("مالي سواك", None);
            t.elapsed()
        });
    }
    let before = LIVE.load(Ordering::Relaxed);
    let t = Instant::now();
    let vm = VideoMatcher::new(videos[..300].to_vec(), None);
    eprintln!("VideoMatcher over 300 titles: built in {:?}, keeps {:.1} MB", t.elapsed(), mb(LIVE.load(Ordering::Relaxed) - before));
    let mut vm = vm;
    let t = Instant::now();
    for i in 0..40 {
        vm.process("خلونا نرنم مع بعض ترنيمة باقدم نفسي ذبيحة يا رب", 1000.0 + i as f64);
    }
    eprintln!("  process: {:?} a sentence", t.elapsed() / 40);
}
