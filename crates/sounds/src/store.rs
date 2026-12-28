//! The sounds kept on this computer: `data\sounds` holds a copy of each file, `sounds.json` what is said of them (their
//! names, their order, how each is played), `waves` the picture of each one's wave.
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// One sound of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub id: String,
    /// its file in the folder
    pub file: String,
    pub name: String,
    /// the whole file's length (s)
    pub length: f64,
    /// 0 to 200 (%)
    pub volume: f64,
    /// seconds; the second one also when it is stopped by hand
    pub fade_in: f64,
    pub fade_out: f64,
    pub repeat: bool,
    /// the part that is played (s); `to` 0: to its end
    pub from: f64,
    pub to: f64,
}
pub const LONGEST_FADE: f64 = 10.0;
/// the shortest part there can be (s)
pub const SHORTEST: f64 = 0.05;

impl Sound {
    pub fn new(id: String, file: String, name: String, length: f64) -> Sound {
        Sound { id, file, name, length, volume: 100.0, fade_in: 0.0, fade_out: 0.0, repeat: false, from: 0.0, to: 0.0 }
    }
    /// where the part ends (s)
    pub fn end(&self) -> f64 {
        if self.to > 0.0 { self.to.min(self.length) } else { self.length }
    }
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "file": self.file, "name": self.name, "length": thousandth(self.length), "volume": self.volume, "fadeIn": self.fade_in,
            "fadeOut": self.fade_out, "repeat": self.repeat, "from": thousandth(self.from), "to": thousandth(self.end()) })
    }
    pub fn from_json(v: &Value) -> Option<Sound> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let mut x = Sound::new(s("id"), s("file"), s("name"), v.get("length").and_then(Value::as_f64).unwrap_or(0.0));
        // (never a path elsewhere)
        if x.id.is_empty() || !plain(&x.id) || x.file.is_empty() || x.file.contains(['/', '\\', ':']) || x.file == ".." {
            return None;
        }
        x.change(v);
        Some(x)
    }
    /// What `v` says of it is so from now on (kept in its bounds); whether anything changed.
    pub fn change(&mut self, v: &Value) -> bool {
        let was = self.clone();
        let n = |k: &str, lo: f64, hi: f64| v.get(k).and_then(Value::as_f64).filter(|n| n.is_finite()).map(|n| n.clamp(lo, hi.max(lo)));
        if let Some(name) = v.get("name").and_then(Value::as_str) {
            self.name = name_of(name);
        }
        self.volume = n("volume", 0.0, 200.0).unwrap_or(self.volume);
        self.fade_in = n("fadeIn", 0.0, LONGEST_FADE).unwrap_or(self.fade_in);
        self.fade_out = n("fadeOut", 0.0, LONGEST_FADE).unwrap_or(self.fade_out);
        self.repeat = v.get("repeat").and_then(Value::as_bool).unwrap_or(self.repeat);
        // (the end first, then the start before it: what is said of both is never the wrong way round)
        let (from, to) = (n("from", 0.0, self.length), n("to", 0.0, self.length));
        if let Some(t) = to {
            // (at the end of the file: to its end, whatever its length is found to be)
            self.to = if t >= self.length - 0.0006 { 0.0 } else { t.max(if from.is_some() { 0.0 } else { self.from + SHORTEST }) };
        }
        if let Some(f) = from {
            self.from = f.min((self.end() - SHORTEST).max(0.0));
        }
        *self != was
    }
}
fn thousandth(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
fn plain(id: &str) -> bool {
    id.bytes().all(|b| b.is_ascii_alphanumeric())
}
/// a name as it is shown: one line, not empty, not endless
pub fn name_of(s: &str) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
    if s.is_empty() { "Sound".into() } else { s }
}

/// The whole list, and how the tab plays.
#[derive(Clone, Debug)]
pub struct List {
    pub sounds: Vec<Sound>,
    /// one at a time: the others stop when one starts
    pub solo: bool,
    /// a video on the screen is quieter while a sound plays
    pub duck: bool,
    /// 0 to 100 (%), of all of them
    pub volume: f64,
}
impl List {
    /// as `sounds.json` holds it
    pub fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        let mut o = Map::new();
        for (k, v) in [("solo", json!(self.solo)), ("duck", json!(self.duck)), ("volume", json!(self.volume)), ("sounds", self.sounds.iter().map(Sound::to_json).collect())] {
            o.insert(k.into(), v);
        }
        serde_json::to_vec_pretty(&Value::Object(o))
    }
}

pub struct Store {
    pub dir: PathBuf,
}
/// the files the folder may hold (what `clip` keeps or makes)
pub const KINDS: [&str; 7] = ["mp3", "wav", "flac", "ogg", "oga", "opus", "m4a"];
pub fn kind(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

impl Store {
    pub fn new(data: &Path) -> Store {
        Store { dir: data.join("sounds") }
    }
    fn json(&self) -> PathBuf {
        self.dir.join("sounds.json")
    }
    pub fn path(&self, s: &Sound) -> PathBuf {
        self.dir.join(&s.file)
    }
    pub fn wave(&self, id: &str) -> PathBuf {
        self.dir.join("waves").join(id)
    }
    /// where a new file is made before it is put among the others
    pub fn work(&self) -> PathBuf {
        self.dir.join("adding")
    }

    /// The list as it is kept. A file put into the folder by hand is in it too (after the others), one that is gone is not;
    /// a `sounds.json` that cannot be read is kept beside as it is, and the list made from the files. Also whether that
    /// must be written, and what to say of it in the log.
    pub fn load(&self) -> (List, bool, Vec<String>) {
        let (mut said, mut write) = (vec![], false);
        // (the program ended while a file was being added)
        let _ = std::fs::remove_dir_all(self.work());
        let read = std::fs::read(self.json()).ok();
        let v: Value = match read.as_deref().map(serde_json::from_slice::<Value>) {
            Some(Ok(v)) if v.is_object() => v,
            Some(_) => {
                let _ = std::fs::copy(self.json(), self.dir.join("sounds.broken.json"));
                said.push("sounds.json could not be read: the list is made again from the files (the original is kept as sounds.broken.json).".into());
                write = true;
                Value::Null
            }
            None => Value::Null,
        };
        let mut sounds: Vec<Sound> = Vec::new();
        for s in v.get("sounds").and_then(Value::as_array).into_iter().flatten().filter_map(Sound::from_json) {
            if sounds.iter().any(|x| x.id == s.id || x.file == s.file) {
                continue;
            }
            if self.path(&s).is_file() {
                sounds.push(s);
            } else {
                said.push(format!("“{}” is not in the list any more: its file {} is gone.", s.name, s.file));
                write = true;
            }
        }
        let mut more: Vec<String> = std::fs::read_dir(&self.dir)
            .map(|d| d.flatten().filter(|e| e.path().is_file() && KINDS.contains(&kind(&e.path()).as_str())).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        more.retain(|f| !sounds.iter().any(|s| s.file == *f));
        more.sort();
        for f in more {
            let name = name_of(Path::new(&f).file_stem().and_then(|s| s.to_str()).unwrap_or(&f));
            sounds.push(Sound::new(self.new_id(&sounds), f, name, 0.0));
            write = true;
        }
        let b = |k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
        let volume = v.get("volume").and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(100.0, |v| v.clamp(0.0, 100.0));
        (List { sounds, solo: b("solo", true), duck: b("duck", false), volume }, write, said)
    }
    /// Written whole, then put in place.
    pub fn save(&self, l: &List) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("sounds.json.tmp");
        let r = std::fs::write(&tmp, l.to_json()?).and_then(|_| std::fs::rename(&tmp, self.json()));
        r.inspect_err(|_| _ = std::fs::remove_file(&tmp))
    }
    pub fn new_id(&self, sounds: &[Sound]) -> String {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64);
        (0u64..).map(|k| format!("s{:x}", t + k)).find(|id| !sounds.iter().any(|s| s.id == *id)).unwrap_or_default()
    }
    /// A place in the folder for a file of this name, without its ending: the letters a file's name may have, and a number
    /// after it when one of that name is there already.
    pub fn stem_for(&self, name: &str) -> PathBuf {
        let clean: String = name.chars().map(|c| if c.is_alphanumeric() || "_-. ()'’،,&+".contains(c) || ('\u{0600}'..='\u{06FF}').contains(&c) { c } else { '_' }).take(80).collect();
        // (Windows drops a dot or a space at the end, and keeps some names for itself)
        let clean = clean.trim_matches([' ', '.']).to_string();
        let low = clean.to_lowercase();
        let own = ["con", "prn", "aux", "nul"].contains(&low.as_str()) || (low.len() == 4 && (low.starts_with("com") || low.starts_with("lpt")));
        let clean = if clean.is_empty() || own { format!("Sound {clean}").trim().to_string() } else { clean };
        let taken = |s: &str| KINDS.iter().any(|k| self.dir.join(format!("{s}.{k}")).exists());
        let mut s = clean.clone();
        let mut k = 2;
        while taken(&s) {
            s = format!("{clean} ({k})");
            k += 1;
        }
        self.dir.join(s)
    }
}
