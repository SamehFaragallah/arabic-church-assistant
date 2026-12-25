//! The photos people add with their phones, for each other (25 Dec 2026, the user: "so people can go to this QR code and
//! download images that other people uploaded, and view them. Give me the option to see all images and an option to view all
//! images from today or since the QR code was shown, this way people can see each other's images only"). Which ones is chosen
//! in the Images tab (the setting `picturesSeen`); the page is web/add.html, its own code the only key.
use crate::{Server, State, disk, images, js, lk};
use aca_host::{Request, Response};
use chrono::{Duration, Local, NaiveTime, TimeZone};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const FILE: &str = "pictures-shared.json";
/// the code shown again, or a photo added, this soon (ms) after the last one: the same gathering
const GATHERING: f64 = 3.0 * 3_600_000.0;

/// A picture that people see on their phones
pub(crate) struct Seen {
    name: String,
    turn: u8,
    /// what a phone asks for it by: it tells nothing of the picture
    k: String,
    added: f64,
    /// the phone it came from (a number the page made up)
    by: String,
}

#[derive(Default)]
pub struct Shared {
    /// from when on people's photos are everyone's to see, and whether the code was on the screen then (else only in the tab)
    since: f64,
    shown: bool,
    last: f64,
    /// the pictures that phones added by the page: their names -> [when (as `added` in the list), by which phone]
    phones: Map<String, Value>,
    /// the list as it was a moment ago, for all the phones that ask in the same second
    was: Option<(Instant, String, f64, Arc<Vec<Seen>>)>,
}
impl Shared {
    pub fn load(data: &Path) -> Shared {
        let v: Value = std::fs::read_to_string(data.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let phones = v.get("phones").and_then(Value::as_object).cloned().unwrap_or_default();
        Shared { since: n("since"), shown: v.get("shown") == Some(&json!(true)), last: n("last"), phones, was: None }
    }
    fn save(&self, data: &Path) {
        let v = json!({ "since": self.since, "shown": self.shown, "last": self.last, "phones": self.phones });
        let _ = std::fs::write(data.join(FILE), js::pretty(&v, 1));
    }
    /// the pictures changed: the next phone that asks gets a new list
    pub fn changed(&mut self) {
        self.was = None;
    }
}

/// When today began: at 4 in the morning, so that an evening that goes past midnight keeps its photos
fn day_start() -> f64 {
    let day = (Local::now() - Duration::hours(4)).date_naive();
    let four = NaiveTime::from_hms_opt(4, 0, 0).unwrap_or_default();
    Local.from_local_datetime(&day.and_time(four)).earliest().map_or(0.0, |t| t.timestamp_millis() as f64)
}

impl Server {
    /// What people see: "since" (what phones added since the code was shown), "today", "all", "none"
    fn see(st: &State) -> String {
        js::str_or(st.settings.get("picturesSeen"), "since")
    }
    pub(crate) fn see_any(&self) -> bool {
        Self::see(&lk(&self.st)) != "none"
    }
    /// The code is shown: on the screen (`everyone`), or only in the Images tab. From then on people see each other's photos;
    /// shown again in the same gathering, those from its beginning stay.
    pub(crate) fn code_shown(&self, everyone: bool) {
        let now = disk::now_ms() as f64;
        let mut st = lk(&self.st);
        let s = &mut st.shared;
        if now - s.last > GATHERING || (everyone && !s.shown) {
            (s.since, s.shown) = (now, everyone);
        }
        s.last = now;
        s.changed();
        s.save(&self.data_dir());
    }
    /// for the Images tab: since when (0: not yet), and whether the code was on the screen
    pub(crate) fn code_since(&self) -> (f64, bool) {
        let st = lk(&self.st);
        (st.shared.since, st.shared.shown)
    }
    /// A picture a phone added by the page: known by its name and time. -> its key
    pub(crate) fn from_phone(&self, name: &str, by: &str) -> String {
        let list = self.list_images();
        let added = |n: &str| list.iter().find(|i| i["name"] == n).and_then(|i| i["added"].as_f64());
        let Some(at) = added(name) else { return String::new() };
        let by: String = by.chars().filter(char::is_ascii_alphanumeric).take(40).collect();
        let mut st = lk(&self.st);
        let s = &mut st.shared;
        s.phones.retain(|n, _| added(n).is_some()); // (those that are gone)
        s.phones.insert(name.into(), json!([at, by]));
        s.last = disk::now_ms() as f64;
        s.changed();
        s.save(&self.data_dir());
        images::key_of(name, 0, at)
    }
    /// The pictures people see now, newest first
    fn seen(&self) -> (String, Arc<Vec<Seen>>) {
        let (see, from) = {
            let st = lk(&self.st);
            let see = Self::see(&st);
            let from = match see.as_str() {
                "all" => 0.0,
                "today" => day_start(),
                "since" if st.shared.since > 0.0 => st.shared.since,
                _ => f64::MAX,
            };
            // (a picture put into the folder by hand: seen two seconds later)
            if let Some((at, s, f, l)) = &st.shared.was {
                if at.elapsed().as_secs() < 2 && *s == see && *f == from {
                    return (see, l.clone());
                }
            }
            (see, from)
        };
        let list = if from == f64::MAX { Vec::new() } else { self.list_images() };
        let mut st = lk(&self.st);
        let phones = &st.shared.phones;
        let one = |i: &Value| {
            let (name, added) = (i["name"].as_str()?.to_string(), i["added"].as_f64()?);
            // (the same file still, not another by its name)
            let phone = phones.get(&name).and_then(Value::as_array).filter(|p| p.first().and_then(Value::as_f64) == Some(added));
            if added < from || (see == "since" && phone.is_none()) {
                return None;
            }
            let by = phone.and_then(|p| p.get(1)).and_then(Value::as_str).unwrap_or("").to_string();
            let turn = i.get("turn").and_then(Value::as_u64).map_or(0, |t| (t % 4) as u8);
            Some(Seen { k: images::key_of(&name, turn, added), name, turn, added, by })
        };
        let l: Arc<Vec<Seen>> = Arc::new(list.iter().filter_map(one).collect());
        st.shared.was = Some((Instant::now(), see.clone(), from, l.clone()));
        (see, l)
    }
    /// `GET /api/pictures/list?v=…&by=…`: `{ see, v, pictures: [[k, when, whether this phone (by) added it], …] }`, newest first;
    /// only `same` when nothing changed since `v`
    pub(crate) fn shared_list(&self, req: &Request) -> Response {
        let (see, l) = self.seen();
        let by = req.query("by").unwrap_or("");
        let pictures: Vec<Value> = l.iter().map(|p| json!([p.k, p.added, u8::from(!by.is_empty() && p.by == by)])).collect();
        let v = images::key_of(&format!("{see}{}", Value::from(pictures.clone())), 0, 0.0);
        if req.query("v") == Some(v.as_str()) {
            return Response::ok(&json!({ "ok": true, "see": see, "v": v, "same": true }));
        }
        Response::ok(&json!({ "ok": true, "see": see, "v": v, "pictures": pictures }))
    }
    /// `GET /api/pictures/one?k=…&s=small|large|file`: one of them: small for the list, as large as a phone's screen, or the
    /// picture itself, to keep (without what a phone writes in a photograph: where it was taken, when, by which phone)
    pub(crate) fn shared_picture(&self, req: &Request) -> Response {
        let gone = || Response::new(404, "text/plain", Vec::new());
        let k = req.query("k").unwrap_or("");
        let (_, l) = self.seen();
        let Some(p) = l.iter().find(|p| p.k == k) else { return gone() };
        let file = self.image_dir().join(&p.name);
        static ONE: Mutex<()> = Mutex::new(());
        let made = |s: &str, side, q| {
            let b = self.made(&format!("{s}|{k}"), &file, p.turn, (side, q), &ONE)?;
            Some(Response::new(200, "image/jpeg", b.as_ref().clone()).header("Cache-Control", "private, max-age=86400, immutable"))
        };
        match req.query("s") {
            Some("small") => made("small", 480, 72).unwrap_or_else(gone),
            Some("large") => made("large", 1440, 80).unwrap_or_else(gone),
            _ => {
                let (kind, b) = if p.turn == 0 {
                    (crate::routes::mime(&file), std::fs::read(&file).ok().map(|b| aca_picture::without_notes(&b)))
                } else {
                    let _one = lk(&ONE);
                    ("image/jpeg", aca_picture::open(&file, p.turn, None).and_then(|px| images::jpeg(px, 92)))
                };
                b.map_or_else(gone, |b| Response::new(200, kind, b).header("Content-Disposition", "attachment").header("Cache-Control", "private, max-age=600"))
            }
        }
    }
}
