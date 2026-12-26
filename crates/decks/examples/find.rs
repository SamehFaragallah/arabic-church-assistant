//! The search over this computer, timed: seconds to the first files, to the newest, to the end, and what it cost.
//!   cargo run --profile fast -p aca-decks --example find [-- <folder taken for a drive> ...]
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

fn main() {
    let folders: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let cache = std::env::temp_dir().join("aca-decks-find.json");
    let _ = std::fs::remove_file(&cache);
    let told = Arc::new(AtomicU32::new(0));
    let t2 = told.clone();
    let tell = Arc::new(move || {
        t2.fetch_add(1, Ordering::SeqCst);
    });
    let f = if folders.is_empty() { aca_decks::Finder::new(cache.clone(), tell) } else { aca_decks::Finder::new_in(folders, cache.clone(), tell) };
    let start = Instant::now();
    f.search(true);
    let (mut n, mut top) = (0, Vec::new());
    while f.searching() {
        std::thread::sleep(Duration::from_millis(20));
        let five: Vec<PathBuf> = f.newest(5).iter().map(|x| x.path.clone()).collect();
        if n == 0 && !five.is_empty() {
            println!("{:6.2} s  the first", start.elapsed().as_secs_f32());
        }
        if five != top {
            println!("{:6.2} s  the newest five changed", start.elapsed().as_secs_f32());
            top = five;
        }
        n = top.len();
    }
    let (secs, (folders, files)) = (start.elapsed().as_secs_f32(), f.looked());
    let t = Instant::now();
    let l = f.list();
    println!("{secs:6.2} s  the end: {} presentations, told {} times; {folders} folders, {files} files, {:.0} a second; the list in {:.1} ms", l.len(), told.load(Ordering::SeqCst), files as f32 / secs, t.elapsed().as_secs_f32() * 1000.0);
    cost(secs);
    if std::env::var_os("LIST").is_some() {
        for x in &l {
            println!("{}\t{}\t{}\t{}\t{}\t{}", x.modified, x.size, x.ext, if x.online { "online" } else { "here" }, x.drive, x.path.display());
        }
    }
    let _ = std::fs::remove_file(cache);
}
#[cfg(windows)]
fn cost(secs: f32) {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
    let [a, b, k, u] = &mut t;
    unsafe { GetProcessTimes(GetCurrentProcess(), a, b, k, u) };
    let s = |t: &FILETIME| (((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64) as f32 / 1e7;
    let all = s(k) + s(u);
    println!("{all:6.2} s  of the processor: {:.0} % of one core while it ran", all / secs * 100.0);
}
#[cfg(not(windows))]
fn cost(_: f32) {}
