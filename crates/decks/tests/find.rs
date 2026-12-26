//! The search, in made-up folders taken for drives: what is found and what is not, the newest first, what goes, a drive
//! that is put in and pulled out, what is remembered for the next start.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use aca_decks::Finder;

/// A folder of its own for one test, gone after it.
struct Place(PathBuf);
impl Place {
    fn new(name: &str) -> Place {
        // (not under the temporary folder's own path: that is inside AppData, which the search leaves out only by name
        // below a folder it reads, so it does no harm here)
        let p = std::env::temp_dir().join(format!("aca-decks-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Place(p)
    }
    /// A file so many days old.
    fn file(&self, at: &str, days: u64) -> PathBuf {
        let p = self.0.join(at);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, vec![7u8; 40_000]).unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() - Duration::from_secs(days * 86_400)).unwrap();
        p
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        // (a search that is just ending writes its list once more, and makes the folder for it again)
        for _ in 0..40 {
            let _ = fs::remove_dir_all(&self.0);
            std::thread::sleep(Duration::from_millis(10));
            if !self.0.exists() {
                break;
            }
        }
    }
}
fn finder(p: &Place, drives: &[&str]) -> (Arc<Finder>, Arc<AtomicUsize>) {
    let told = Arc::new(AtomicUsize::new(0));
    let t = told.clone();
    let f = Finder::new_in(drives.iter().map(|d| p.0.join(d)).collect(), p.0.join("found.json"), Arc::new(move || {
        t.fetch_add(1, Ordering::SeqCst);
    }));
    (f, told)
}
fn done(f: &Finder) {
    let start = Instant::now();
    while f.searching() {
        assert!(start.elapsed() < Duration::from_secs(20), "the search does not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn names(f: &Finder) -> Vec<String> {
    f.list().iter().map(|x| format!("{}.{}", x.name, x.ext)).collect()
}

#[test]
fn every_kind_newest_first_and_nothing_else() {
    let p = Place::new("kinds");
    p.file("pc/Desktop/Sunday.pptx", 2);
    p.file("pc/Documents/a/b/c/d/e/f/g/Deep.PPT", 9);
    p.file("pc/Church/عظة الأحد.pps", 1);
    p.file("pc/Church/Songs.odp", 3);
    p.file("pc/Church/Easter.key", 4);
    p.file("pc/Church/Template.potx", 5);
    // not presentations, though they could look like one
    p.file("pc/Church/~$Sunday.pptx", 0);
    p.file("pc/Church/._Sunday.pptx", 0);
    p.file("pc/Church/notes.docx", 0);
    p.file("pc/Church/pptx", 0);
    p.file("pc/site/locale/ar/messages.pot", 0);
    p.file("pc/x/node_modules/y/Demo.pptx", 0);
    p.file("pc/x/.git/Old.pptx", 0);
    fs::write(p.0.join("pc/Church/server.key"), vec![1u8; 1700]).unwrap();
    fs::write(p.0.join("pc/Church/Empty.pptx"), b"").unwrap();
    let (f, told) = finder(&p, &["pc"]);
    assert!(f.list().is_empty() && !f.searching(), "it searches nothing by itself");
    f.search(false);
    assert!(f.searching());
    done(&f);
    assert_eq!(names(&f), ["عظة الأحد.pps", "Sunday.pptx", "Songs.odp", "Easter.key", "Template.potx", "Deep.ppt"]);
    assert_eq!(f.newest(2).len(), 2);
    assert!(told.load(Ordering::SeqCst) >= 1);
    let first = &f.list()[0];
    assert!(first.size == 40_000 && !first.online && first.drive.is_empty() && first.path.is_absolute());
    let days = (SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as u64 - first.modified) as f64 / 86_400_000.0;
    assert!((days - 1.0).abs() < 0.01, "{days} days old");
}

#[test]
fn what_is_gone_leaves_the_list_and_the_next_start_remembers() {
    let p = Place::new("gone");
    let a = p.file("pc/A.pptx", 1);
    let b = p.file("pc/B.pptx", 2);
    let (f, _) = finder(&p, &["pc"]);
    f.search(false);
    done(&f);
    assert_eq!(names(&f), ["A.pptx", "B.pptx"]);
    fs::remove_file(&a).unwrap();
    // (what it saw itself is believed for a few seconds: another start asks the disk)
    let (g, told) = finder(&p, &["pc"]);
    assert_eq!(names(&g), ["B.pptx"], "remembered, but for the one that is gone");
    p.file("pc/C.pptx", 0);
    // searched within the hour: nothing is gone over again, unless it is asked to
    g.search(false);
    done(&g);
    assert_eq!(names(&g), ["B.pptx"]);
    assert_eq!(g.looked().0, 0);
    g.search(true);
    done(&g);
    assert_eq!(names(&g), ["C.pptx", "B.pptx"]);
    assert!(told.load(Ordering::SeqCst) >= 2);
    assert!(b.exists());
}

#[test]
fn a_stick_put_in_and_pulled_out() {
    let p = Place::new("stick");
    p.file("pc/Home.pptx", 5);
    let (f, told) = finder(&p, &["pc", "SANDISK"]);
    f.search(false);
    done(&f);
    assert_eq!(names(&f), ["Home.pptx"]);
    let _ = f.drives_changed();
    assert!(!f.drives_changed(), "nothing came or went");
    let looked = f.looked().0;
    // put in: gone over by itself, and only it
    p.file("SANDISK/church/Sunday.pptx", 1);
    let (began, before) = (Instant::now(), told.load(Ordering::SeqCst));
    while !f.drives_changed() {
        assert!(began.elapsed() < Duration::from_secs(10));
    }
    while names(&f).len() < 2 {
        assert!(began.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    done(&f);
    assert_eq!(names(&f), ["Sunday.pptx", "Home.pptx"]);
    let l = f.list();
    assert_eq!((l[0].drive.as_str(), l[1].drive.as_str()), ("SANDISK", ""));
    assert_eq!(f.looked().0 - looked, 2, "the stick's two folders, not the computer's");
    assert!(told.load(Ordering::SeqCst) > before);
    // pulled out: its files leave the list at once
    fs::rename(p.0.join("SANDISK"), p.0.join("elsewhere")).unwrap();
    let before = told.load(Ordering::SeqCst);
    while !f.drives_changed() {
        assert!(began.elapsed() < Duration::from_secs(20));
    }
    assert_eq!(names(&f), ["Home.pptx"]);
    done(&f);
    std::thread::sleep(Duration::from_millis(50));
    assert!(told.load(Ordering::SeqCst) > before, "whoever shows the list is told");
    // and in again, within the hour: gone over again all the same
    fs::rename(p.0.join("elsewhere"), p.0.join("SANDISK")).unwrap();
    while names(&f).len() < 2 {
        assert!(began.elapsed() < Duration::from_secs(30));
        let _ = f.drives_changed();
    }
    done(&f);
}

#[test]
fn a_broken_list_is_only_forgotten() {
    let p = Place::new("broken");
    p.file("pc/A.pptx", 1);
    fs::write(p.0.join("found.json"), b"{\"drives\":[{\"id\"").unwrap();
    let (f, _) = finder(&p, &["pc"]);
    assert!(f.list().is_empty());
    f.search(false);
    done(&f);
    assert_eq!(names(&f), ["A.pptx"]);
    assert!(Path::new(&p.0.join("found.json")).exists());
}
