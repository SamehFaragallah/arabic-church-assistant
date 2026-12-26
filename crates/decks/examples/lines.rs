//! How many lines break where PowerPoint's do. The other side comes from PowerPoint itself (a line for each box: file, slide,
//! and its lines, \t between them, \r and \v as | at their ends):
//!   cargo run --profile fast -p aca-decks --example lines -- <that list> <folder of the files>
//! Only counts are shown, and the slides where something differs (SHOW=1: the lines too).
use std::collections::BTreeMap;
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let list = std::fs::read_to_string(&a[0]).expect("the list");
    let show = std::env::var_os("SHOW").is_some();
    let mut files: BTreeMap<&str, Vec<(usize, Vec<String>)>> = BTreeMap::new();
    let plain = |s: &str| s.trim_end_matches('|').trim_end().replace(['\u{200e}', '\u{200f}'], "").replace('\t', " ");
    for l in list.trim_start_matches('\u{feff}').lines() {
        let mut p = l.split('\t');
        let (Some(f), Some(n)) = (p.next(), p.next().and_then(|n| n.parse::<usize>().ok())) else { continue };
        files.entry(f).or_default().push((n - 1, p.map(plain).collect()));
    }
    let (mut boxes, mut lines, mut wrong, mut bad, mut lost) = (0, 0, 0, 0, 0);
    let mut worst: Vec<(usize, String)> = Vec::new();
    for (f, all) in files {
        let Ok(d) = aca_decks::Deck::open(&Path::new(&a[1]).join(f)) else { continue };
        let mut here = 0;
        for (n, theirs) in &all {
            let whole = |l: &[String]| l.concat().chars().filter(|c| !c.is_whitespace()).collect::<String>();
            let ours: Vec<Vec<String>> = d.lines(*n).into_iter().map(|b| b.iter().map(|l| plain(l)).collect()).collect();
            let full = |l: &[String]| l.iter().filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>();
            let t = full(theirs);
            // (two boxes can say the same: the one that is most alike)
            let alike = ours.iter().filter(|b| whole(b) == whole(theirs)).map(|b| full(b)).map(|o| (t.iter().filter(|l| !o.contains(l)).count(), o));
            let Some((off, o)) = alike.min_by_key(|a| a.0) else {
                lost += 1;
                continue;
            };
            boxes += 1;
            lines += t.len();
            wrong += off;
            if off > 0 {
                bad += 1;
                here += off;
                println!("{f} slide {}: {off} of {} lines (we have {})", n + 1, t.len(), o.len());
                if show {
                    println!("  PowerPoint: {t:?}\n  ours:       {o:?}");
                }
            }
        }
        if here > 0 {
            worst.push((here, f.to_string()));
        }
    }
    println!("{boxes} boxes, {lines} lines; {wrong} lines in {bad} boxes, in {} files, break differently; {lost} boxes not found on our side", worst.len());
}
