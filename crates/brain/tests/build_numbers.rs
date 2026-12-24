//! How long what the brain builds at start takes, and the memory it keeps, on the real data in data/ (a counting
//! allocator: this file is its own test program). The console's own parts (the Bible read, the tolerant Arabic index,
//! the video database's index, the slides' index) are measured too, apart. Run with --nocapture to see the table.
mod common;
use aca_brain::{AutoBrain, Clock, Source};
use aca_console::Brain;
use aca_console::model::{Lyrics, Song, Vid};
use aca_quotes::{FuzzyQuoteIndex, Tokenizer};
use aca_songs::{SongIndex, Video};
use common::*;
use serde_json::{Value, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let c = CUR.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(c, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        CUR.fetch_sub(l.size(), Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, n) };
        if !q.is_null() {
            if n > l.size() {
                let c = CUR.fetch_add(n - l.size(), Relaxed) + n - l.size();
                PEAK.fetch_max(c, Relaxed);
            } else {
                CUR.fetch_sub(l.size() - n, Relaxed);
            }
        }
        q
    }
}
#[global_allocator]
static A: Counting = Counting;

fn mb(b: isize) -> f64 {
    b as f64 / 1048576.0
}
/// runs f, prints: what, seconds, MB kept, MB at the most above where it started
fn measure<T>(rows: &mut Vec<String>, what: &str, f: impl FnOnce() -> T) -> T {
    let c0 = CUR.load(Relaxed);
    PEAK.store(c0, Relaxed);
    let t0 = Instant::now();
    let x = f();
    let dt = t0.elapsed().as_secs_f64();
    let held = CUR.load(Relaxed) as isize - c0 as isize;
    let peak = PEAK.load(Relaxed) as isize - c0 as isize;
    rows.push(format!("| {what} | {dt:.2} s | {:.1} MB | {:.1} MB |", mb(held), mb(peak)));
    x
}

#[test]
fn build_time_and_memory() {
    let mut rows = vec!["| What | Time | Kept | At the most |".to_string(), "|---|---|---|---|".to_string()];
    let srv: Arc<dyn Source> = Arc::new(Srv::default());
    let mut held = Vec::new();
    for (file, name) in [("ar_vandyke.json", "Van Dyke with tashkeel"), ("ar_svd.json", "Van Dyke without tashkeel")] {
        let ar = measure(&mut rows, &format!("console: the Arabic Bible read ({name})"), || Arc::new(bible(file)));
        let fi = measure(&mut rows, "console: its tolerant index (FuzzyQuoteIndex)", || {
            let mut fi = FuzzyQuoteIndex::new(Tokenizer::Arabic);
            fi.build(&ar);
            Arc::new(fi)
        });
        let b = measure(&mut rows, "brain: bible() to settled (the Arabic quote index; the set prayers; 4 English Bibles read, their quote index and tolerant index)", || {
            let mut b = AutoBrain::with_clock(Some(srv.clone()), Clock::manual(1_000_000.0));
            b.settings(&desk_settings(json!({})));
            b.bible(ar.clone(), Some(fi.clone()));
            b.settle();
            b
        });
        assert_eq!(b.quotes_ready(), (true, true));
        held.push((ar, fi, b));
    }
    // the video database (the console's index for its searches; the brain's own copy for hearing hymns announced)
    let vids = measure(&mut rows, "console: the video database read (songs.json + songs-given.json)", || {
        let mut seen = std::collections::HashSet::new();
        let mut vids = Vec::new();
        for f in ["songs.json", "songs-given.json"] {
            let j: Value = serde_json::from_str(&std::fs::read_to_string(data(f)).unwrap_or_default()).unwrap_or(Value::Null);
            for src in j["sources"].as_array().into_iter().flatten() {
                for v in src["videos"].as_array().into_iter().flatten() {
                    let (Some(id), Some(t)) = (v[0].as_str(), v[1].as_str()) else { continue };
                    if seen.insert(id.to_string()) {
                        let mut x = Video::new(id, t);
                        x.extra.insert("playlist".into(), src["title"].clone());
                        vids.push(x);
                    }
                }
            }
        }
        vids
    });
    let n_vids = vids.len();
    let db = measure(&mut rows, &format!("console: the video database's SongIndex ({n_vids} titles)"), || Arc::new(SongIndex::new(vids.clone())));
    let b = &mut held[0].2;
    measure(&mut rows, "brain: video_db (its own SongIndex for process, built in the background)", || {
        b.video_db(db.clone());
        b.settle();
    });
    let ours: Vec<Vid> = vids.iter().take(300).map(|v| Vid { id: v.id.clone(), title: v.title.clone(), playlist: "ours".into(), ..Vid::default() }).collect();
    measure(&mut rows, "brain: playlists (300 videos: VideoMatcher + SongIndex)", || b.playlists(&ours));
    // the songs (lyrics.json, made from data/songs.db as the app makes it)
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("lyrics.json");
    if !out.exists() {
        if let Err(e) = aca_media::lyrics::import(std::path::Path::new(&data("songs.db")), &out) {
            panic!("songs.db: {e}");
        }
    }
    let (lyrics, passes) = measure(&mut rows, "console: lyrics.json read", || {
        let j: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap_or_default()).unwrap_or(Value::Null);
        let songs: Vec<Song> = j["songs"].as_array().map(|a| a.iter().filter_map(Song::from_json).collect()).unwrap_or_default();
        let by_id = songs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        (Arc::new(Lyrics { songs, by_id, text: Vec::new() }), j["passes"].clone())
    });
    let n_songs = lyrics.songs.len();
    let slides = measure(&mut rows, &format!("console: the slides' index ({n_songs} songs)"), || {
        let mut list: Vec<(i64, i64, i64, String)> = Vec::new();
        for (si, s) in lyrics.songs.iter().enumerate() {
            let mut k = 0;
            for v in &s.verses {
                for sl in &v.1 {
                    list.push((si as i64, k, 0, sl.iter().map(|l| aca_console::model::no_rep(l)).collect::<Vec<_>>().join(" ")));
                    k += 1;
                }
            }
        }
        let mut fi = FuzzyQuoteIndex::default();
        fi.build_from(list.iter().map(|(a, b, c, t)| (*a, *b, *c, t.as_str())));
        Arc::new(fi)
    });
    measure(&mut rows, "brain: lyrics() (SongLines over the titles, the song clock's patterns)", || b.lyrics(lyrics.clone(), slides.clone(), &passes));
    // a sentence through everything (videos, verses, songs)
    let mut t = 1_000_000.0;
    let line = "والان هنرنم مع بعض ترنيمة باركي يا نفسي الرب ولا تنسي كل حسناته";
    measure(&mut rows, "brain: 20 sentences through everything (hymns, verses, songs)", || {
        for i in 0..20 {
            t += 5000.0;
            let _ = b.final_text(if i % 2 == 0 { line } else { "لانه هكذا احب الله العالم حتى بذل ابنه الوحيد" }, false, Some(i as f64), t);
        }
    });
    eprintln!("\n{}\n", rows.join("\n"));
    drop(held);
}
