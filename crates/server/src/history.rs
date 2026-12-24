//! History: every service is kept in data\history\<date>.jsonl (what was heard, shown and played). server.js 612-678.
use crate::{Server, disk, js};
use serde_json::{Value, json};
use std::collections::HashSet;

fn day_ok(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// who or what put something on the screen, in words (the console's History tab has the same list)
fn why_text(w: &str) -> Option<&'static str> {
    Some(match w {
        "auto-reference" => "by itself: reference heard",
        "auto-context" => "by itself: verse number heard",
        "auto-quote" => "by itself: quote heard",
        "auto-quote+" => "by itself: quote heard, with the verses before it",
        "auto-phrase" => "by itself: set prayer",
        "auto-next" => "by itself: \"next verse\" said",
        "auto-prev" => "by itself: \"previous verse\" said",
        "spoken-next" => "by itself: \"next verse\" said",
        "spoken-prev" => "by itself: \"previous verse\" said",
        "read-along" => "by itself: followed the reading",
        "read-on" => "by itself: followed the reading",
        "end-of-verse" => "by itself: followed the reading (verse ended)",
        "reading-stopped" => "by itself: the reading stopped, back one verse",
        "chapter-opening" => "by itself: chapter announced, opening words heard",
        "card" => "operator: a card",
        "picker" => "operator: Bible tab",
        "search" => "operator: search",
        "plan" => "operator: plan",
        "phone" => "phone remote",
        "arrows" => "operator: next / previous",
        "newest" => "operator: Enter",
        "transcript" => "operator: transcript",
        "history" => "operator: history",
        "operator" => "operator",
        "back" => "Back",
        "video-ended" => "the video ended",
        "auto-video" => "by itself: its title was said",
        _ => return None,
    })
}

impl Server {
    fn history_dir(&self) -> std::path::PathBuf {
        self.data_dir().join("history")
    }
    /// `historyDays()`: newest first, with how many verses were shown and sentences heard
    pub fn history_days(&self) -> Value {
        self.flush();
        let Ok(rd) = std::fs::read_dir(self.history_dir()) else { return json!([]) };
        let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|f| f.len() == 16 && f.ends_with(".jsonl") && day_ok(&f[..10])).collect();
        names.sort();
        names.reverse();
        let mut out = Vec::new();
        for f in names {
            let Ok(txt) = std::fs::read_to_string(self.history_dir().join(&f)) else { return json!([]) };
            let (mut shown, mut heard) = (0, 0);
            for l in txt.split('\n').filter(|l| !l.is_empty()) {
                if l.contains("\"type\":\"shown\"") {
                    shown += 1;
                } else if l.contains("\"type\":\"heard\"") {
                    heard += 1;
                }
            }
            out.push(json!({ "day": &f[..10], "shown": shown, "heard": heard }));
        }
        Value::Array(out)
    }
    /// `historyDay(day)`: the day's lines (those that can be read)
    pub fn history_day(&self, day: &str) -> Vec<Value> {
        if !day_ok(day) {
            return Vec::new();
        }
        self.flush();
        let Ok(txt) = std::fs::read_to_string(self.history_dir().join(format!("{day}.jsonl"))) else { return Vec::new() };
        txt.split('\n').filter(|l| !l.is_empty()).filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| js::truthy(Some(v))).collect()
    }
    /// `historyText(day)`: the day as text (History → Export)
    pub fn history_text(&self, day: &str) -> String {
        let rows = self.history_day(day);
        let s = |r: &Value, k: &str| js::str_or(r.get(k), "");
        let ty = |r: &Value| r.get("type").and_then(Value::as_str).unwrap_or("").to_string();
        let t = |r: &Value| r.get("t").and_then(Value::as_f64).unwrap_or(0.0) as u64;
        let mut out = vec![format!("Arabic Church Assistant — service of {day}"), String::new()];
        let shown: Vec<&Value> = rows.iter().filter(|r| ty(r) == "shown").collect();
        if !shown.is_empty() {
            out.push("Verses shown on screen:".into());
            let mut seen = HashSet::new();
            for r in shown {
                let k = if js::truthy(r.get("labelEn")) { js::string(r.get("labelEn")) } else { js::string(r.get("label")) };
                if !seen.insert(k) {
                    continue;
                }
                out.push(format!("  {}  {}  {}", disk::clock(t(r), false), s(r, "labelEn"), s(r, "label")));
            }
            out.push(String::new());
        }
        let vids: Vec<&Value> = rows.iter().filter(|r| ty(r) == "video").collect();
        if !vids.is_empty() {
            out.push("Videos played:".into());
            for r in vids {
                out.push(format!("  {}  {}", disk::clock(t(r), false), js::string(r.get("title"))));
            }
            out.push(String::new());
        }
        // everything that happened on the screen, in order, to the second, and who or what did it
        const SCREEN: [&str; 11] = ["shown", "message", "video", "clear", "hold-on", "hold-off", "listen-on", "listen-off", "start", "record-on", "record-off"];
        let screen_rows: Vec<&Value> = rows.iter().filter(|r| SCREEN.contains(&ty(r).as_str())).collect();
        if !screen_rows.is_empty() {
            out.push("Screen log:".into());
            for r in screen_rows {
                let k = ty(r);
                let what = match k.as_str() {
                    "shown" => format!("{}  {}", s(r, "labelEn"), s(r, "label")),
                    "message" => format!("message: {}", if js::truthy(r.get("title")) { js::string(r.get("title")) } else { js::slice(&s(r, "text"), 60) }),
                    "video" => format!("video: {}", js::string(r.get("title"))),
                    "clear" => "screen cleared".into(),
                    "start" => format!("Arabic Church Assistant {} started", s(r, "version")),
                    "record-on" => format!("sound recording started: {}", js::string(r.get("file"))),
                    "record-off" => format!("sound recording stopped: {}", js::string(r.get("file"))),
                    _ => k.replacen('-', " ", 1),
                };
                let why = if js::truthy(r.get("why")) { js::string(r.get("why")) } else { s(r, "by") };
                let why = if why.is_empty() { String::new() } else { format!("   [{}]", why_text(&why).map_or(why.clone(), str::to_string)) };
                out.push(format!("  {}  {what}{why}", disk::clock(t(r), true)));
            }
            out.push(String::new());
        }
        // each sentence with the second it was heard and, when the service was recorded, where it is in the recording
        out.push("Transcript:".into());
        let mmss = |x: f64| format!("{}:{:02}", (x / 60.0).floor() as i64, (x % 60.0).floor() as i64);
        for r in &rows {
            if ty(r) == "heard" {
                let rec = if js::truthy(r.get("rec")) { format!(", {} at {}", js::string(r.get("rec")), mmss(js::number(r.get("at")))) } else { String::new() };
                out.push(format!("[{}{rec}] {}", disk::clock(t(r), true), js::string(r.get("text"))));
            }
        }
        out.join("\r\n")
    }
}
