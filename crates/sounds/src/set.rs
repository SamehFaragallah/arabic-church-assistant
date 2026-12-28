//! All the sounds in one file, to be taken to another computer or kept (28 Dec 2026, the user: "give us a button to export
//! and import all of these sounds at once, with all of their settings"): a zip file with each sound's own file and the
//! list as `data\sounds\sounds.json` holds it. Unpacked (a Mac's browser does that by itself) its folder is taken as well.
//!
//! Taken in, a sound that is here already is not there twice; what is here is never deleted, and changed only when the
//! operator says so (`settle`).
use crate::read::NOT_A_SOUND;
use crate::store::{KINDS, Sound, kind};
use crate::{GONE, Sounds, lk, why};
use aca_zip::{Source, Writer, Zip, sum_of};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, ErrorKind};
use std::path::{Path, PathBuf};

/// the list, beside the sounds
pub const LIST: &str = "sounds.json";
const NOT_A_SET: &str = "That file has no sounds of this app in it. Choose one that was made with Export.";
const DAMAGED: &str = "It is damaged.";

/// Where the sounds come from.
enum From {
    /// the file, and the folder in it they are in ("" or one with a / at its end)
    Zip(Zip, String),
    Folder(PathBuf),
}
impl From {
    fn open(p: &Path) -> Result<(From, Value), String> {
        let list = |b: Option<Vec<u8>>| b.and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(|v| v["sounds"].is_array()).ok_or_else(|| NOT_A_SET.to_string());
        // (the folder itself, or the list in it)
        let folder = if p.is_dir() { Some(p) } else { p.parent().filter(|_| kind(p) == "json") };
        if let Some(d) = folder {
            let v = list(std::fs::read(d.join(LIST)).ok())?;
            return Ok((From::Folder(d.into()), v));
        }
        let z = Zip::open(Source::open(p).map_err(why)?).ok_or(NOT_A_SET)?;
        // (packed again by hand they may be in a folder; a Mac puts shadows of them into another, "__MACOSX")
        let i = (0..z.len()).filter(|&i| z.name(i).rsplit('/').next() == Some(LIST) && z.size(i) < 1 << 24).min_by_key(|&i| z.name(i).len()).ok_or(NOT_A_SET)?;
        let v = list(z.read(i))?;
        let at = z.name(i).trim_end_matches(LIST).to_string();
        Ok((From::Zip(z, at), v))
    }
    /// A file's size and sum.
    fn what(&self, file: &str) -> Result<(u64, u32), String> {
        match self {
            From::Zip(z, at) => z.find(&format!("{at}{file}")).map(|i| (z.size(i), z.sum(i))).ok_or_else(|| MISSING.to_string()),
            From::Folder(d) => sum_of(&d.join(file)).map_err(|e| if e.kind() == ErrorKind::NotFound { MISSING.into() } else { why(e) }),
        }
    }
    fn copy(&self, file: &str, to: &Path) -> Result<(), String> {
        match self {
            From::Zip(z, at) => {
                let i = z.find(&format!("{at}{file}")).ok_or(MISSING)?;
                let r = File::create(to).and_then(|f| z.copy(i, &mut BufWriter::new(f)));
                r.map_err(|e| if matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::UnexpectedEof) { DAMAGED.into() } else { why(e) })
            }
            From::Folder(d) => std::fs::copy(d.join(file), to).map(|_| ()).map_err(why),
        }
    }
}
const MISSING: &str = "Its file is not there.";

/// how one is played, all of it
fn same(a: &Sound, b: &Sound) -> bool {
    a.name == b.name && a.repeat == b.repeat && [(a.volume, b.volume), (a.fade_in, b.fade_in), (a.fade_out, b.fade_out), (a.from, b.from), (a.end(), b.end())].iter().all(|x| (x.0 - x.1).abs() < 0.0011)
}

impl Sounds {
    /// Every sound and how it is played into one file there. How many they are.
    pub fn export(&self, to: &Path) -> Result<usize, String> {
        // (a page may ask for nothing else to be written)
        if kind(to) != "zip" {
            return Err("Its name has to end in .zip.".into());
        }
        let mut list = lk(&self.st).list.clone();
        list.sounds.retain(|s| self.store.path(s).is_file());
        if list.sounds.is_empty() {
            return Err(GONE.into());
        }
        // (made beside it and put in its place whole: a disk that fills up costs nobody the last one. A Mac lets the app write
        // where the person pointed in its panel, and would ask about another file in their Downloads or on their Desktop)
        let part = if cfg!(target_os = "macos") { to.to_path_buf() } else { to.with_added_extension("part") };
        let make = || -> std::io::Result<()> {
            let mut z = Writer::new(BufWriter::new(File::create(&part)?), now());
            for s in &list.sounds {
                z.add(&s.file, &mut File::open(self.store.path(s))?)?;
            }
            z.add(LIST, &mut list.to_json()?.as_slice())?;
            z.finish()?.into_inner().map_err(|e| e.into_error())?.sync_all()?;
            std::fs::rename(&part, to)
        };
        make().map_err(|e| {
            let _ = std::fs::remove_file(&part);
            match e.kind() {
                ErrorKind::FileTooLarge => "The sounds are over 4 GB together: one file cannot hold them.".into(),
                ErrorKind::PermissionDenied => "Nothing can be written there. Choose another folder.".into(),
                _ => why(e),
            }
        })?;
        let n = list.sounds.len();
        self.host.log_line("sound", &format!("Exported: {n} sounds, {:.1} MB.", std::fs::metadata(to).map_or(0, |m| m.len()) as f64 / 1e6));
        Ok(n)
    }

    /// The sounds of such a file added after those that are here, in their order and as they are played there. `other`:
    /// the names of those that are here already but are played another way; with `settle` they are played as the file says.
    pub fn import(&self, from: &Path, settle: bool) -> Result<Value, String> {
        // (the same file dropped twice: the second time all of it is here)
        let _one = lk(&self.importing);
        let (set, v) = From::open(from)?;
        let theirs: Vec<Sound> = v["sounds"].as_array().into_iter().flatten().filter_map(Sound::from_json).collect();
        let here = lk(&self.st).list.sounds.clone();
        // which of ours is each of theirs (the same file; one that is there twice may be played in two ways): first those
        // that are the same in everything, then those of the same name, then those that were given another one
        let mut sums: HashMap<&str, Option<(u64, u32)>> = HashMap::new();
        let what: Vec<Result<(u64, u32), String>> = theirs.iter().map(|t| set.what(&t.file)).collect();
        let mut ours: Vec<Option<&Sound>> = vec![None; theirs.len()];
        for look in 0..3 {
            for (i, t) in theirs.iter().enumerate() {
                let Ok(w) = &what[i] else { continue };
                if ours[i].is_some() {
                    continue;
                }
                let found = here.iter().find(|h| {
                    let alike = [same(h, t), h.name == t.name, true][look];
                    alike && !ours.iter().flatten().any(|o| o.id == h.id) && {
                        let p = self.store.path(h);
                        // (another size: not read for it)
                        std::fs::metadata(&p).is_ok_and(|m| m.len() == w.0) && *sums.entry(h.id.as_str()).or_insert_with(|| sum_of(&p).ok()) == Some(*w)
                    }
                });
                ours[i] = found;
            }
        }
        let (mut added, mut there, mut set_to, mut other, mut failed) = (0, 0, 0, vec![], vec![]);
        for ((t, w), o) in theirs.iter().zip(what).zip(ours) {
            match o {
                Some(o) if same(o, t) => there += 1,
                Some(o) if settle => {
                    let mut v = t.to_json();
                    v["id"] = json!(o.id);
                    match self.change(&v) {
                        Ok(()) => set_to += 1,
                        Err(e) => failed.push(json!({ "name": t.name, "error": e })),
                    }
                }
                Some(_) => other.push(t.name.clone()),
                None => {
                    let kind = kind(Path::new(&t.file));
                    let r = w.and_then(|w| if KINDS.contains(&kind.as_str()) { Ok(w) } else { Err(NOT_A_SOUND.into()) }).and_then(|_| {
                        self.add(&t.name, Some(t), |stem| {
                            let to = stem.with_added_extension(&kind);
                            set.copy(&t.file, &to).map(|_| to)
                        })
                    });
                    match r {
                        Ok(_) => added += 1,
                        Err(e) => failed.push(json!({ "name": t.name, "error": e })),
                    }
                }
            }
        }
        // (the first sounds of this computer: the tab plays as it did there, too)
        if here.is_empty() && added > 0 {
            self.options(&v)?;
        }
        self.host.log_line("sound", &format!("Imported: {added} sounds; {there} were here already, {set_to} are played as the file says now, {} are played another way here, {} could not be.", other.len(), failed.len()));
        Ok(json!({ "added": added, "there": there, "set": set_to, "other": other, "failed": failed }))
    }
}

/// this computer's time: year, month, day, hour, minute, second
fn now() -> [u32; 6] {
    use chrono::{Datelike, Timelike};
    let t = chrono::Local::now();
    [t.year().max(1980) as u32, t.month(), t.day(), t.hour(), t.minute(), t.second()]
}
