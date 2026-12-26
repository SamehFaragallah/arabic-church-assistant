//! Live: what is said (the transcript, a box to type a sentence to test with) and what was found in it (the cards,
//! the search for a verse); the phone's commands (remote actions, spoken commands).
use crate::model::{self, Card, PlanItem, VRef, Vid, fmt_time, num, range_text, s, source_label};
use crate::ui::*;
use crate::{Console, Message, Peek, Timer, View, now_ms};
use aca_text::{normalize, parse_query, strip_tashkeel};
use aca_ui::i18n::t;
use aca_ui::{Held, Picking};
use aca_ui::theme::{self as th, Btn, Tone};
use iced::widget::{Space, button, column, container, row};
use iced::{Alignment, Color, Length, Padding, Task};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// a sentence heard, with what was found in it
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seg {
    /// its number in the transcript, for the words chosen in it
    pub id: u64,
    pub text: String,
    pub en: bool,
    pub found: Vec<Card>,
    pub videos: Vec<Vid>,
    /// (a test recording) its name, and where in it this was said, in seconds
    pub place: Option<(String, f64)>,
}

/// Words of the transcript chosen with the mouse, or being chosen: from one word to another, each (its sentence, its place in it)
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Chosen {
    from: (u64, usize),
    to: (u64, usize),
    /// the button is still down; some words are chosen (a click alone chooses none)
    held: bool,
    any: bool,
    /// where it was let go
    at: iced::Point,
    /// a sentence came meanwhile: the list stayed where it was
    behind: bool,
}

#[derive(Default)]
pub(crate) struct LiveUi {
    pub segs: VecDeque<Seg>,
    pub chosen: Option<Chosen>,
    /// the words being written, the number their sentence will have in the transcript (0: none begun; words chosen in it stay
    /// chosen when it is finished) and the engine's own number for it
    pub interim: String,
    pub writing: u64,
    pub writing_seg: Option<f64>,
    pub sim: String,
    pub search: String,
    /// the search's verses (and whether each was found spelt otherwise), and what was searched
    pub results: Option<(Vec<(VRef, bool)>, String)>,
    /// newest first (80 at most)
    pub cards: Vec<Card>,
    /// the hymn, song and video cards (cards.rs)
    pub others: Vec<crate::cards::Other>,
    pub fresh: HashMap<u64, Instant>,
}

#[derive(Debug, Clone)]
pub enum LiveMsg {
    /// a right-click on a sentence of the transcript: its words to the clipboard (the page let any text be selected)
    Copy(String),
    /// words of a sentence chosen with the mouse (24 Dec 2026, the user: "when highlighted, have the option to search that text
    /// or search YouTube videos with it"); the choice given up; what to do with them
    Pick(u64, Picking),
    PickNone,
    PickFind,
    PickVideos,
    PickCopy,
    ClearTranscript,
    ClearCards,
    Sim(String),
    SimSend,
    Search(String),
    SearchSend,
    SearchClose,
    SearchPick(usize),
    CardShow(u64),
    CardVerse(u64, i64),
    CardPlan(u64),
    CardNever(u64),
    CardX(u64),
    CardAlso(u64, usize),
    Hit(VRef),
    HitVideo(Vid),
}

pub(crate) fn plain(s: &str) -> String {
    strip_tashkeel(s)
}
pub(crate) fn time_str(ms: f64) -> String {
    // (toLocaleTimeString([], { hour: 'numeric', minute: '2-digit', second: '2-digit' }))
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(ms as i64) {
        chrono::LocalResult::Single(d) => d.format("%-I:%M:%S %p").to_string(),
        _ => String::new(),
    }
}
/// a card made by hand (a search, the Bible tab, the phone): { ...r, source, lang, time, label, labelEn }
pub(crate) fn hand_card(r: &VRef, source: &str, lang: &str) -> Card {
    let mut r = r.clone();
    r.lang = Some(lang.to_string());
    Card { label: r.label(), label_en: r.label_en(), r, source: source.into(), time: now_ms(), ..Card::default() }
}
/// /[a-z]/i.test(q) && !/[؀-ۿ]/.test(q)
pub(crate) fn typed_english(q: &str) -> bool {
    q.chars().any(|c| c.is_ascii_alphabetic()) && !q.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
}

/// The place in `now` of the word that was at `at` in `was`, the same sentence a moment later: where it was, or the nearest
/// place where the same word stands with the word before or after it, or the nearest where it stands.
fn same_word(was: &[&str], now: &[&str], at: usize) -> usize {
    let last = now.len().saturating_sub(1);
    let Some(w) = was.get(at) else { return at.min(last) };
    if now.get(at) == Some(w) {
        return at;
    }
    let near = |ok: &dyn Fn(usize) -> bool| (0..now.len()).filter(|&i| now[i] == *w && ok(i)).min_by_key(|i| i.abs_diff(at));
    let beside = |i: usize| (at > 0 && i > 0 && now[i - 1] == was[at - 1]) || (at + 1 < was.len() && now.get(i + 1) == Some(&was[at + 1]));
    near(&beside).or_else(|| near(&|_| true)).unwrap_or(at.min(last))
}

impl Console {
    // ------------------------------------------------------------------ the transcript (app.js 196-254)
    pub(crate) fn handle_final(&mut self, text: &str, lang: Option<String>, late: bool, seg: Option<f64>, place: Option<(String, f64)>) -> Task<Message> {
        let text = text.trim().to_string();
        if text.is_empty() || self.bible.is_none() {
            return Task::none();
        }
        // (a sentence typed, or one whose words came after the next one had begun: that one goes on being written)
        let writing = if seg == self.live.writing_seg { std::mem::take(&mut self.live.writing) } else { 0 };
        if writing != 0 {
            let was = std::mem::take(&mut self.live.interim);
            self.follow_choice(writing, &was, &text);
        }
        if writing != 0 || seg.zip(self.live.writing_seg).is_some_and(|(this, old)| this > old) {
            self.live.interim.clear();
            (self.live.writing, self.live.writing_seg) = (0, None);
        }
        let heard = self.brain.final_text(&text, late, seg, now_ms());
        let en = match lang.as_deref() {
            Some(l) => l == "en",
            None => aca_quotes::words::is_english(&text),
        };
        // (our playlists' titles said: "Just mentioned" in Videos)
        let named: Vec<String> = heard.videos.iter().map(|v| v.id.clone()).collect();
        let m = if named.is_empty() { Task::none() } else { self.vid_heard(&named) };
        let id = if writing != 0 { writing } else { self.next_id() };
        self.live.segs.push_back(Seg { id, text, en, found: heard.found, videos: heard.videos, place });
        while self.live.segs.len() > 400 {
            self.live.segs.pop_front();
        }
        let t = self.acts(heard.acts);
        // (words are chosen in it: it stays where it is until they are used or let go)
        if let Some(c) = &mut self.live.chosen {
            c.behind = true;
            return Task::batch([t, m]);
        }
        Task::batch([t, m, scroll_end("transcript")])
    }
    /// The words chosen in the sentence at `i`: the first and the last of them
    fn chosen_in(&self, i: usize) -> Option<(usize, usize)> {
        let c = self.live.chosen.filter(|c| c.any)?;
        // (a sentence that has gone off the top of the list: from the first one there is; the one being written: after the last)
        let at = |id: u64| self.live.segs.iter().position(|s| s.id == id).or_else(|| (id == self.live.writing && !self.live.interim.is_empty()).then_some(self.live.segs.len()));
        let (mut a, mut z) = ((at(c.from.0), c.from.1), (at(c.to.0), c.to.1));
        if a.0.is_none() && z.0.is_none() {
            return None;
        }
        if a > z {
            std::mem::swap(&mut a, &mut z);
        }
        let ((from, w0), (to, w1)) = ((a.0.unwrap_or(0), if a.0.is_none() { 0 } else { a.1 }), (z.0?, z.1));
        (i >= from && i <= to).then(|| (if i == from { w0 } else { 0 }, if i == to { w1 } else { usize::MAX }))
    }
    pub(crate) fn chosen_text(&self) -> String {
        let mut out: Vec<&str> = Vec::new();
        for (i, text) in self.live.segs.iter().map(|s| &s.text).chain([&self.live.interim]).enumerate() {
            if let Some((a, z)) = self.chosen_in(i) {
                out.extend(text.split_whitespace().enumerate().filter(|(k, _)| *k >= a && *k <= z).map(|(_, w)| w));
            }
        }
        out.join(" ")
    }
    /// the choice given up; the list goes on with what was said meanwhile
    pub(crate) fn pick_none(&mut self) -> Task<Message> {
        match self.live.chosen.take() {
            Some(c) if c.behind => scroll_end("transcript"),
            _ => Task::none(),
        }
    }
    fn picked(&mut self, id: u64, p: Picking) -> Task<Message> {
        match p {
            Picking::From { word, words, clicks } => {
                let behind = self.live.chosen.is_some_and(|c| c.behind);
                let (a, z) = if clicks == 3 { (0, words.saturating_sub(1)) } else { (word, word) };
                self.live.chosen = Some(Chosen { from: (id, a), to: (id, z), held: true, any: clicks > 1, at: crate::widgets::mouse_at(), behind });
            }
            Picking::To { word } => {
                if let Some(c) = self.live.chosen.as_mut().filter(|c| c.held) {
                    (c.to, c.any) = ((id, word), true);
                }
            }
            Picking::LetGo => match &mut self.live.chosen {
                Some(c) if c.any => (c.held, c.at) = (false, crate::widgets::mouse_at()),
                _ => return self.pick_none(),
            },
        }
        Task::none()
    }
    /// Words chosen in the sentence being written: they stay the same words when it is written otherwise
    fn follow_choice(&mut self, id: u64, was: &str, now: &str) {
        let Some(c) = &mut self.live.chosen else { return };
        let (was, now): (Vec<&str>, Vec<&str>) = (was.split_whitespace().collect(), now.split_whitespace().collect());
        for end in [&mut c.from, &mut c.to] {
            if end.0 == id {
                end.1 = same_word(&was, &now, end.1);
            }
        }
    }
    pub(crate) fn handle_interim(&mut self, text: &str, seg: Option<f64>) -> Task<Message> {
        if self.live.writing == 0 || seg != self.live.writing_seg {
            // (another sentence: what was chosen in one that came to nothing goes with it)
            let id = self.next_id();
            let gone = std::mem::replace(&mut self.live.writing, id);
            if self.live.chosen.is_some_and(|c| gone != 0 && (c.from.0 == gone || c.to.0 == gone)) {
                self.live.chosen = None;
            }
            self.live.writing_seg = seg;
        } else if !text.is_empty() {
            let was = std::mem::take(&mut self.live.interim);
            self.follow_choice(self.live.writing, &was, text);
        }
        self.live.interim = text.to_string();
        if self.bible.is_none() || text.is_empty() {
            return Task::none();
        }
        let acts = self.brain.interim(text, seg, now_ms());
        self.acts(acts)
    }

    // ------------------------------------------------------------------ cards (app.js 255-347)
    /// addCard(c, info): at the top of Detected; a card the rules made (info.auto set) goes in the service's record
    pub(crate) fn add_card(&mut self, mut c: Card) -> Task<Message> {
        self.brain.note_card(&c);
        c.id = self.next_id();
        let id = c.id;
        let mut t = Task::none();
        if let Some(auto) = c.auto {
            let m = c.match_info.clone();
            let mut body = json!({ "label": c.label, "labelEn": c.label_en,
                "ref": { "book": c.r.book, "chapter": c.r.chapter, "verse": c.r.verse, "verseEnd": c.r.verse_end },
                "source": c.source, "auto": auto, "partial": c.partial, "probable": c.probable });
            if let Some(h) = &c.held {
                body["held"] = json!(h);
            }
            if let Some(m) = m {
                body["match"] = json!({ "hits": m.get("hits"), "fuzzy": model::truthy(m.get("fuzzy")), "fresh": m.get("fresh"), "block": m.get("block"), "coverage": m.get("coverage") });
                if model::truthy(m.get("second")) {
                    body["match"]["second"] = json!(true); // (found by the second look: for the log)
                }
            }
            t = self.quiet("/api/card", body);
        }
        if self.view != View::Live {
            self.live_new += 1;
            let pid = self.next_id();
            self.peeks.push(Peek { id: pid, card: id, title: c.label.clone(), went_up: c.auto, hovered: false });
            self.after(15000, Timer::PeekGone(pid));
            while self.peeks.len() > 3 {
                self.peeks.remove(0);
            }
        }
        self.live.cards.insert(0, c);
        self.live.cards.truncate(80);
        self.live.fresh.insert(id, Instant::now() + Duration::from_secs(6));
        self.after(6000, Timer::Redraw);
        t
    }
    fn card(&self, id: u64) -> Option<&Card> {
        self.live.cards.iter().find(|c| c.id == id)
    }
    /// the key of the card at the top of Detected (cardsEl.firstElementChild): "c" a verse card, else the card's own key
    pub(crate) fn top_key(&self) -> Option<String> {
        let v = self.live.cards.iter().map(|c| c.id).max();
        let o = self.live.others.iter().max_by_key(|o| o.top);
        match (v, o) {
            (Some(v), Some(o)) if o.top > v => Some(o.key.clone()),
            (Some(_), _) => Some("c".into()),
            (None, Some(o)) => Some(o.key.clone()),
            (None, None) => None,
        }
    }
    /// inPlan(c)
    pub(crate) fn in_plan(&self, c: &VRef) -> bool {
        self.plan.items.iter().any(|it| match it {
            PlanItem::Verse { r, .. } => {
                r.book == c.book && r.chapter == c.chapter && (r.verse.is_none() || c.verse.is_none() || r.covers(c.book, c.chapter, c.verse.unwrap_or(0)))
            }
            _ => false,
        })
    }

    // ------------------------------------------------------------------ the search for a verse (app.js 887-963)
    /// findByWords: the verses with every word typed, then spelt a little otherwise or in another order, then the closest
    pub(crate) fn find_by_words(&self, q: &str) -> Vec<(VRef, bool)> {
        if self.bible.is_none() {
            return vec![];
        }
        let english = typed_english(q);
        let words: Vec<String> = if english {
            q.to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c.is_whitespace() { c } else { ' ' })
                .collect::<String>()
                .split_whitespace()
                .filter(|w| w.chars().count() > 1)
                .map(str::to_string)
                .collect()
        } else {
            normalize(q).split(' ').filter(|w| w.chars().count() > 1).map(str::to_string).collect()
        };
        if words.is_empty() {
            return vec![];
        }
        let mut out: Vec<(VRef, bool)> = Vec::new();
        if english {
            let Some(en) = self.bible_en.as_ref() else { return out };
            'books: for b in 1..=66u8 {
                for c in 1..=en.chapter_count(b as i64) {
                    for v in 1..=en.verse_count(b as i64, c) {
                        let l = en.verse(b as i64, c, v).unwrap_or("").to_lowercase();
                        if words.iter().all(|w| l.contains(w.as_str())) {
                            out.push((VRef::new(b, c, Some(v), None).lang("en"), false));
                            if out.len() >= 40 {
                                break 'books;
                            }
                        }
                    }
                }
            }
            return out;
        }
        if let Some(plain) = self.plain.as_ref() {
            for (b, c, v, tx) in plain.iter() {
                if words.iter().all(|w| tx.contains(w.as_str())) {
                    out.push((VRef::new(*b, *c, Some(*v), None).lang("ar"), false));
                    if out.len() >= 40 {
                        break;
                    }
                }
            }
        }
        // then the verses with the words spelt a little otherwise («ص» for «س», «ق» for «ك» …), or in another order (8 Dec 2026)
        if let Some(fi) = self.fuzzy.as_ref() {
            if out.len() < 40 {
                let have: std::collections::HashSet<(u8, i64, i64)> = out.iter().map(|(r, _)| (r.book, r.chapter, r.verse.unwrap_or(0))).collect();
                // (every word up to four, else four in five; and some of them in the order typed: a few common words
                // scattered over a verse are not it, «يا ابانا حمدن ليك» brought up Philemon 1:19)
                let o = aca_quotes::SearchOpts { limit: Some(40), all_up_to: Some(4), need_ratio: Some(0.8), ..Default::default() };
                for r in fi.search(q, &o) {
                    let [b, c, v] = r.id;
                    if have.contains(&(b as u8, c, v)) || (r.of > 2 && r.order < 0.3) || !(1..=66).contains(&b) {
                        continue;
                    }
                    out.push((VRef::new(b as u8, c, Some(v), None).lang("ar"), true));
                    if out.len() >= 40 {
                        break;
                    }
                }
            }
            if out.is_empty() {
                if let Some(m) = fi.query(&aca_text::qtokens(q), 0, None, None) {
                    if (1..=66).contains(&m.book) {
                        out.push((VRef::new(m.book as u8, m.chapter, Some(m.verse), None).lang("ar"), true));
                    }
                }
            }
        }
        out
    }
    /// the search box under Detected: a reference shows it; words list the verses that have them
    fn search_send(&mut self) -> Task<Message> {
        let Some(bible) = self.bible.clone() else { return Task::none() };
        let q = self.live.search.trim().to_string();
        if q.is_empty() {
            return Task::none();
        }
        let Some(p) = parse_query(&q, Some(&bible)) else {
            let list = self.find_by_words(&q);
            self.live.results = Some((list, q));
            return Task::none();
        };
        self.live.results = None;
        let mut r = VRef::new(p.book, p.chapter.unwrap_or(1), p.verse, p.verse_end);
        if r.verse.is_some() && !bible.valid(r.book as i64, Some(r.chapter), r.verse) {
            r.verse = None;
            r.verse_end = None;
        }
        let c = hand_card(&r, "manual", if typed_english(&q) { "en" } else { "ar" });
        let rr = c.r.clone();
        let mut t = vec![self.add_card(c)];
        if rr.verse.is_some() {
            t.push(self.show(&rr, "search"));
        }
        self.live.search.clear();
        Task::batch(t)
    }

    // ------------------------------------------------------------------ the phone (app.js 3049-3123)
    pub(crate) fn on_remote(&mut self, d: &Value) -> Task<Message> {
        let a = s(d, "action");
        let idx = num(d.get("index"));
        match a {
            "next" | "prev" => {
                let dir = if a == "next" { 1 } else { -1 };
                if self.scr.ly_on.is_some() { self.step_slide(dir, "phone") } else if self.decks.on.is_some() { self.step_deck(dir, "phone") } else { self.step(dir, "phone") }
            }
            "show-latest" => self.show_newest("phone"),
            "plan-next" => self.plan_update(crate::PlanMsg::Next),
            "show-song" => match num(d.get("id")) {
                Some(id) => self.show_slide_of(id, 0, "phone"),
                None => Task::none(),
            },
            "slide" => match (self.scr.ly_on.clone(), idx) {
                (Some(on), Some(i)) if i >= 0 => self.show_slide_of(on.id, i as usize, "phone"),
                (None, Some(i)) if i >= 0 && self.decks.on.is_some() => {
                    let path = self.decks.on.as_ref().map(|o| o.path.clone()).unwrap_or_default();
                    self.show_deck_slide(path, i as usize, "phone")
                }
                _ => Task::none(),
            },
            "plan-go" => match idx {
                Some(i) if i >= 0 => self.run_plan_item(i as usize),
                _ => Task::none(),
            },
            "show-ref" => {
                let Some(b) = self.bible.clone() else { return Task::none() };
                let (book, ch, v) = (num(d.get("book")).unwrap_or(0), num(d.get("chapter")), num(d.get("verse")));
                if !(1..=66).contains(&book) || !b.valid(book, ch, v) || v.is_none() {
                    return Task::none();
                }
                let e = num(d.get("verseEnd")).filter(|&e| b.valid(book, ch, Some(e)));
                let c = hand_card(&VRef::new(book as u8, ch.unwrap_or(1), v, e), "manual", "ar");
                let r = c.r.clone();
                let t = self.add_card(c);
                Task::batch([t, self.show(&r, "phone")])
            }
            _ => Task::none(),
        }
    }
    /// spoken commands from the phone remote (runVoiceCommand): "next verse", a reference, a hymn, the words of a verse
    pub(crate) fn run_voice_command(&mut self, cmd: &Value) -> Task<Message> {
        let text = s(cmd, "text").trim().to_string();
        let mut message = format!("Didn't understand “{text}”.");
        let (mut songs, mut verse) = (Value::Null, Value::Null);
        self.info(either(format!("📱 Remote: “{text}”"), format!("📱 الريموت: «{text}»")), "voice", Some(6000));
        let mut tasks = vec![];
        let mut done = false;
        if let Some(nav) = aca_text::detect_nav_detail(&text) {
            if self.current.is_some() {
                let next = matches!(nav.dir, aca_text::NavDir::Next);
                tasks.push(self.step(if next { 1 } else { -1 }, "phone"));
                message = format!("{}{}", if next { "Next: " } else { "Back one: " }, self.current.as_ref().map(|c| c.label_en()).unwrap_or_default());
                done = true;
            }
        }
        if !done {
            if let Some(b) = self.bible.clone() {
                if let Some(p) = parse_query(&text, Some(&b)) {
                    let mut r = VRef::new(p.book, p.chapter.unwrap_or(1), p.verse, p.verse_end);
                    if r.verse.is_some() && !b.valid(r.book as i64, Some(r.chapter), r.verse) {
                        r.verse = None;
                        r.verse_end = None;
                    }
                    let c = hand_card(&r, "manual", if aca_quotes::words::is_english(&text) { "en" } else { "ar" });
                    let (rr, en) = (c.r.clone(), c.label_en.clone());
                    tasks.push(self.add_card(c));
                    if rr.verse.is_some() {
                        tasks.push(self.show(&rr, "phone"));
                        message = format!("On screen: {en}");
                    } else {
                        self.picker_go(Some(rr.book), Some(rr.chapter));
                        tasks.push(self.select_view(View::Bible));
                        message = format!("Opened {en} in the Bible tab (say the verse too to show it).");
                    }
                    done = true;
                }
            }
        }
        if !done {
            if let Some(v) = self.brain.voice_video(&text) {
                tasks.push(self.play_video(&v, None));
                message = format!("Playing: {}", v.title);
                done = true;
            }
        }
        let q = if done { None } else { self.brain.voice_verse(&text) };
        let found = if done { vec![] } else { self.find_songs(&text) };
        if !found.is_empty() {
            let list: Vec<Value> = found.iter().map(|v| json!({ "id": v.id, "title": v.title })).collect();
            songs = Value::Array(list.clone());
            // a hymn by its title: the phone lists the matches and one is chosen there (as on a card here)
            let acts = self.brain.voice_hymn(&text, &found);
            tasks.push(self.acts(acts));
            tasks.push(self.quiet("/api/hymn", json!({ "heard": text, "how": "phone", "found": found.len(), "title": found[0].title, "songs": list })));
            message = if found.len() == 1 {
                "Found in the video database: press ▶ to play it.".into()
            } else {
                format!("Found {} in the video database: press ▶ on the one you want.", found.len())
            };
            if let Some(q) = &q {
                verse = json!({ "book": q.book, "chapter": q.chapter, "verse": q.verse, "label": q.label(), "labelEn": q.label_en() });
            }
        } else if let Some(q) = q {
            let c = hand_card(&VRef::new(q.book, q.chapter, q.verse, None), "quote", "ar");
            let (rr, en) = (c.r.clone(), c.label_en.clone());
            tasks.push(self.add_card(c));
            tasks.push(self.show(&rr, "phone"));
            message = format!("On screen: {en}");
        }
        tasks.push(self.quiet("/api/remote/voice-result", json!({ "id": cmd.get("id"), "message": message, "songs": songs, "verse": verse })));
        Task::batch(tasks)
    }

    pub(crate) fn live_update(&mut self, m: LiveMsg) -> Task<Message> {
        use LiveMsg as L;
        match m {
            L::ClearTranscript => {
                self.live.segs.clear();
                self.live.chosen = None;
                self.live.interim.clear();
                (self.live.writing, self.live.writing_seg) = (0, None);
                self.brain.reset();
                Task::none()
            }
            L::ClearCards => {
                self.live.cards.clear();
                self.live.others.clear();
                self.live.results = None;
                self.brain.cards_cleared();
                self.quiet("/api/found/clear", Value::Null)
            }
            L::Sim(v) => {
                self.live.sim = v;
                Task::none()
            }
            L::SimSend => {
                let v = std::mem::take(&mut self.live.sim);
                self.handle_final(&v, None, false, None, None)
            }
            L::Search(v) => {
                self.live.search = v;
                Task::none()
            }
            L::SearchSend => self.search_send(),
            L::SearchClose => {
                self.live.results = None;
                Task::none()
            }
            L::SearchPick(i) => {
                let Some((r, _)) = self.live.results.as_ref().and_then(|(l, _)| l.get(i)).cloned() else { return Task::none() };
                let lang = r.lang.clone().unwrap_or_else(|| "ar".into());
                let c = hand_card(&VRef::new(r.book, r.chapter, r.verse, None), "manual", &lang);
                let rr = c.r.clone();
                let t = self.add_card(c);
                Task::batch([t, self.show(&rr, "search")])
            }
            L::CardShow(id) => {
                let Some(c) = self.card(id).cloned() else { return self.other_main(id).unwrap_or_else(Task::none) };
                let r = if c.r.verse.is_some() { c.r.clone() } else { VRef { verse: Some(1), verse_end: None, from: false, ..c.r.clone() } };
                self.show(&r, "card")
            }
            L::CardVerse(id, v) => {
                let Some(c) = self.card(id).cloned() else { return Task::none() };
                self.show(&VRef { verse: Some(v), verse_end: None, from: false, ..c.r }, "card")
            }
            L::CardPlan(id) => {
                let Some(c) = self.live.cards.iter_mut().find(|c| c.id == id) else { return Task::none() };
                c.planned = true;
                let item = PlanItem::Verse { r: VRef { lang: None, from: false, ..c.r.clone() }, label: c.label.clone(), label_en: c.label_en.clone() };
                self.add_plan_items(vec![item])
            }
            L::CardNever(id) => {
                let Some(c) = self.card(id) else { return Task::none() };
                let key = format!("{}:{}:{}", c.r.book, c.r.chapter, c.r.verse.unwrap_or(0));
                let list: Vec<Value> = self.settings.get("cardOnly").and_then(Value::as_array).cloned().unwrap_or_default();
                let mut out: Vec<Value> = list.iter().filter(|k| k.as_str() != Some(key.as_str())).cloned().collect();
                if out.len() == list.len() {
                    out.push(json!(key));
                }
                self.save_settings(json!({ "cardOnly": out }))
            }
            L::CardX(id) => {
                self.live.cards.retain(|c| c.id != id);
                let top = self.top_key();
                self.brain.card_gone("c", top.as_deref());
                Task::none()
            }
            L::CardAlso(id, i) => {
                let Some(r) = self.card(id).and_then(|c| c.also_in.get(i)).cloned() else { return Task::none() };
                self.show(&r, "card")
            }
            L::Hit(r) => {
                if r.verse.is_some() {
                    self.show(&r, "transcript")
                } else {
                    Task::none()
                }
            }
            L::HitVideo(v) => self.play_video(&v, None),
            L::Pick(id, p) => self.picked(id, p),
            L::PickNone => self.pick_none(),
            L::PickCopy => {
                let text = self.chosen_text();
                let t = self.pick_none();
                Task::batch([t, self.live_update(L::Copy(text))])
            }
            L::PickFind | L::PickVideos => {
                // (as many words as a search can use)
                let text = self.chosen_text().split(' ').take(25).collect::<Vec<_>>().join(" ");
                let t = self.pick_none();
                if matches!(m, L::PickVideos) {
                    return Task::batch([t, self.open_hymn_search(&text)]);
                }
                self.gs.query = text;
                self.gs.rows.clear();
                Task::batch([t, self.gs_focus()])
            }
            L::Copy(text) => {
                self.info("Copied", "copy", Some(2000));
                iced::clipboard::write(text)
            }
        }
    }

    // ================================================================== the view
    pub(crate) fn live_view(&self) -> El<'_> {
        side_by_side(vec![self.transcript_panel(), self.detected_panel()])
    }

    fn transcript_panel(&self) -> El<'_> {
        let mut c = column![].spacing(8);
        if self.live.segs.is_empty() && self.live.interim.is_empty() {
            // (the transcript runs from the right, its two hints too)
            let hint = |parts: &[(&str, bool)]| -> El<'_> {
                container(rich(parts, th::FONT_SIZE, th::MUTED).line_height(1.6).align(aca_ui::Align::Right)).padding([12, 2]).into()
            };
            c = column![
                hint(&[("Press ", false), ("Start listening", true), (". What is said shows here.", false)]),
                hint(&[("To test: the microphone menu → ", false), ("Test with a recording or video…", true), (", drop a recording on this window, or type a sentence below.", false)]),
            ];
        }
        for (i, sg) in self.live.segs.iter().enumerate() {
            let chosen = self.chosen_in(i);
            let copy = if chosen.is_some() { LiveMsg::PickCopy } else { LiveMsg::Copy(sg.text.clone()) };
            let said = iced::widget::mouse_area(self.seg_view(sg, chosen)).on_right_press(Message::Live(copy));
            c = c.push(match &sg.place {
                None => El::from(said),
                // (a test recording: where in it this was said; a press plays it again from there)
                Some((name, at)) => {
                    let at_ = fmt_time(*at);
                    let one = |ink: Color| row![icon("play", 9.0, ink), words(at_.clone(), th::SMALL, 400, ink)].spacing(5).align_y(Alignment::Center);
                    let b = button(hover(one(th::MUTED), one(th::GOLD))).padding(Padding { top: 11.0, ..Padding::ZERO }).style(|_, _| iced::widget::button::Style::default());
                    let b = tip(b.on_press(Message::Frame(crate::FrameMsg::TestAt(name.clone(), *at))), "Play from here");
                    row![container(b).width(if *at >= 3600.0 { 66.0 } else { 52.0 }), container(said).width(Length::Fill)].spacing(6).into()
                }
            });
        }
        // (the words being written can be chosen too; 26 Dec 2026, the user: "allow me to select text as it is being written")
        if !self.live.interim.is_empty() {
            let chosen = self.chosen_in(self.live.segs.len());
            let copy = if chosen.is_some() { LiveMsg::PickCopy } else { LiveMsg::Copy(self.live.interim.clone()) };
            let said = self.words_of(self.live.writing, chosen, arabic(self.live.interim.clone(), 20.0).line_height(1.9).color(INTERIM));
            c = c.push(iced::widget::mouse_area(said).on_right_press(Message::Live(copy)));
        }
        let typed = field_h("اكتب جملة للتجربة · type a sentence to test", &self.live.sim, |v| Message::Live(LiveMsg::Sim(v)), 32.0)
            .on_submit(Message::Live(LiveMsg::SimSend))
            .align_x(iced::alignment::Horizontal::Right);
        // what to do with the words chosen, beside the mouse; a click beside the words gives them up
        let list = scroll(container(c).padding([14, 18]).width(Length::Fill)).id(iced::widget::Id::new("transcript")).height(Length::Fill);
        let list: El = if self.live.chosen.is_some() { iced::widget::mouse_area(list).on_press(Message::Live(LiveMsg::PickNone)).into() } else { iced::widget::mouse_area(list).into() };
        let done = self.live.chosen.filter(|c| c.any && !c.held);
        let what = done.map(|_| -> El<'_> {
            let b = |ic: &'static str, label: &str, m: LiveMsg| ibtn(ic, label, Btn::Ghost, true, Some(Message::Live(m)));
            container(row![b("search", "Search", LiveMsg::PickFind), b("video", "YouTube", LiveMsg::PickVideos), b("file", "Copy", LiveMsg::PickCopy)].spacing(2))
                .padding(4)
                .style(|_| th::floating(th::RAISED, th::STRONG_LINE, th::R, th::shadow(8.0, 24.0, 0.5)))
                .into()
        });
        let body = column![
            beside_mouse(list, what, done.map_or(iced::Point::ORIGIN, |c| c.at)),
            rule(),
            container(row![icon("keyboard", 15.0, th::MUTED), typed, tbtn("Send", Btn::Normal, true, Some(Message::Live(LiveMsg::SimSend)))].spacing(8).align_y(Alignment::Center))
                .padding([10, 12]),
        ];
        let chip: El = if self.frame.chip.is_empty() {
            gap(0.0)
        } else {
            let said = match (self.frame.last_latency.is_some(), s(&self.frame.speech, "device") == "cloud") {
                (false, _) => "The speech engine",
                (true, true) => "How long after the last pause its sentence arrived",
                (true, false) => "How long the speech model took for the last sentence",
            };
            tip(words(t(&self.frame.chip), th::SMALL, 400, th::GREEN), said)
        };
        let status = clamp(t(&self.status), 1, |x| muted(x).align(aca_ui::Align::Left).width(Length::Fill));
        panel(vec![h2("Transcript").into(), chip, tip(status, &self.status), gap(0.0), tbtn("Clear", Btn::Ghost, true, Some(Message::Live(LiveMsg::ClearTranscript)))], body.into())
    }
    /// A sentence's words, which the mouse can choose
    fn words_of<'a>(&self, id: u64, chosen: Option<(usize, usize)>, p: aca_ui::Para) -> El<'a> {
        let held = match self.live.chosen {
            Some(c) if c.held && c.from.0 == id => Held::Here,
            Some(c) if c.held => Held::Elsewhere,
            _ => Held::No,
        };
        aca_ui::pick(p, chosen, held, Color { a: 0.3, ..th::GOLD }, move |x| Message::Live(LiveMsg::Pick(id, x))).into()
    }
    /// .seg: a sentence, with a box after it for each verse (gold) and each of our videos (coral) found in it
    fn seg_view<'a>(&'a self, sg: &'a Seg, chosen: Option<(usize, usize)>) -> El<'a> {
        let words_of = |p: aca_ui::Para| self.words_of(sg.id, chosen, p);
        let chip = |label: String, ink: Color, m: Message, said: String| -> El<'a> {
            let (bg, line) = (Color { a: 0.1, ..ink }, Color { a: if ink == th::GOLD { 0.42 } else { 0.45 }, ..ink });
            let b = button(words(label, 13.0, 600, ink).font(plex_ar(600)).line_height(1.6)).padding([2, 8]).style(move |_, _| th::plain_button(bg, line, 3.0, ink)).on_press(m);
            tip(b, &said)
        };
        let mut chips: Vec<El<'a>> = sg.found.iter().map(|f| chip(f.label.clone(), th::GOLD, Message::Live(LiveMsg::Hit(f.r.clone())), format!("Show {}", f.label_en))).collect();
        chips.extend(sg.videos.iter().map(|v| chip(format!("▶ {}", v.title), th::CORAL, Message::Live(LiveMsg::HitVideo(v.clone())), "Play this video on screen".into())));
        let rtl = !sg.en && starts_rtl(&sg.text);
        if sg.en {
            sentence(&sg.text, |x| words(x, 16.0, 400, TRANSCRIPT).dir(aca_ui::Dir::Ltr).line_height(1.9).width(Length::Fill), false, 1.5, chips, words_of)
        } else {
            sentence(&sg.text, |x| arabic(x, 20.0).line_height(1.9).color(TRANSCRIPT), rtl, 3.5, chips, words_of)
        }
    }

    fn detected_panel(&self) -> El<'_> {
        let find = search_box(
            vec![
                icon("search", 15.0, th::MUTED),
                bare("Find a verse: يوحنا ٣ ١٦ · John 3:16 · or its words", &self.live.search, |v| Message::Live(LiveMsg::Search(v))).on_submit(Message::Live(LiveMsg::SearchSend)).into(),
                kbd("/"),
            ],
            36.0,
        );
        let mut top = column![container(find).padding(Padding { top: 12.0, right: 12.0, bottom: 4.0, left: 12.0 })];
        if let Some((list, q)) = &self.live.results {
            top = top.push(at_most(0.5, container(self.results_view(list, q)).padding(Padding { top: 0.0, right: 12.0, bottom: 8.0, left: 12.0 })));
        }
        let mut c = column![].spacing(8);
        if self.live.cards.is_empty() && self.live.others.is_empty() {
            c = c.push(empty_rich(&[("Verses and hymns show up here as they are said. ", false), ("Show", true), (" or ", false), ("Play", true), (" puts one on screen.", false)]));
            let mark = |c: Color| dot(c, 4.0, 14.0, 2.0);
            // (.legend: what a card's coloured start means)
            c = c.push(
                container(row![mark(th::GREEN), muted(t("Went on screen by itself")), gap(4.0), mark(th::ORANGE), muted(t("Not on screen"))].spacing(6).align_y(Alignment::Center))
                    .padding(Padding { right: 2.0, bottom: 12.0, left: 2.0, ..Padding::ZERO }),
            );
        }
        // the verse cards and the others, newest at the top (a card back at the top goes by when it came back)
        let mut all: Vec<(u64, El)> = self.live.cards.iter().map(|card| (card.id, self.card_view(card))).collect();
        all.extend(self.live.others.iter().map(|o| (o.top, self.other_view(o))));
        all.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, e) in all {
            c = c.push(e);
        }
        let cards = scroll(container(c).padding(Padding { top: 8.0, right: 12.0, bottom: 12.0, left: 12.0 })).height(Length::Fill);
        panel(vec![h2("Detected").into(), sp(), tbtn("Clear", Btn::Ghost, true, Some(Message::Live(LiveMsg::ClearCards)))], column![top, cards].into())
    }

    /// .search-results: the verses with the words typed
    fn results_view<'a>(&'a self, list: &'a [(VRef, bool)], q: &'a str) -> El<'a> {
        let n = list.len();
        let head = match n {
            0 => either(format!("No verse has all of “{q}”."), format!("لا توجد آية فيها كل «{q}».")),
            1 => either(format!("1 verse with “{q}”"), format!("آية واحدة فيها «{q}»")),
            2 => either(format!("2 verses with “{q}”"), format!("آيتان فيهما «{q}»")),
            3..=10 => either(format!("{n} verses with “{q}”"), format!("{n} آيات فيها «{q}»")),
            11..=39 => either(format!("{n} verses with “{q}”"), format!("{n} آية فيها «{q}»")),
            _ => either(format!("40+ verses with “{q}”"), format!("أكثر من 40 آية فيها «{q}»")),
        };
        let head = container(row![muted(t(&head)).width(Length::Fill), tbtn("Close", Btn::Ghost, true, Some(Message::Live(LiveMsg::SearchClose)))].spacing(8).align_y(Alignment::Center)).padding([6, 10]);
        let mut c = column![];
        for (i, (r, fuzzy)) in list.iter().enumerate() {
            let en = r.lang.as_deref() == Some("en");
            let txt = if en {
                self.bible_en.as_ref().and_then(|b| b.verse(r.book as i64, r.chapter, r.verse.unwrap_or(0))).unwrap_or("").to_string()
            } else {
                self.bible.as_ref().and_then(|b| b.verse(r.book as i64, r.chapter, r.verse.unwrap_or(0))).map(plain).unwrap_or_default()
            };
            let label = format!("{}{}", if en { r.label_en() } else { r.label() }, if *fuzzy { " ≈" } else { "" });
            let said = snug(if en { raw(txt).font(serif()).size(14.0).line_height(1.5).width(Length::Fill) } else { arabic(txt, 16.0).line_height(1.7) });
            c = c.push(
                button(column![snug(words(label, 13.0, 600, th::GOLD).width(Length::Fill)), said])
                    .width(Length::Fill)
                    .padding([8, 10])
                    .style(|_, st| th::plain_button(if matches!(st, button::Status::Hovered | button::Status::Pressed) { th::GOLD_SOFT } else { Color::TRANSPARENT }, Color::TRANSPARENT, 0.0, th::TEXT))
                    .on_press(Message::Live(LiveMsg::SearchPick(i))),
            );
            c = c.push(rule_in(th::LINE));
        }
        container(column![head, rule_in(th::LINE), scroll(c)]).padding(1).width(Length::Fill).style(|_| th::boxed(th::RAISED, th::LINE_2, th::R)).into()
    }

    /// .card: a verse found
    fn card_view<'a>(&'a self, c: &'a Card) -> El<'a> {
        let Some(bible) = self.bible.as_ref() else { return Space::new().into() };
        let id = c.id;
        let lm = |m: LiveMsg| Some(Message::Live(m));
        // (.card.shown { opacity: .62 })
        let tone = if c.shown { Tone::FULL.fade(0.62, th::PANEL) } else { Tone::FULL };
        // (one string, translated whole as the page's i18n did: part by part between the « · »)
        let badge = t(&format!(
            "{}{}{}{}",
            source_label(&c.source),
            if c.probable { " · not sure" } else { "" },
            if c.r.lang.as_deref() == Some("en") { " · English" } else { "" },
            if self.in_plan(&c.r) { " · in the plan" } else { "" }
        ));
        let why = match (c.auto, &c.held) {
            (Some(true), _) => "Went on screen by itself".to_string(),
            (Some(false), Some(h)) => format!("Not on screen: {h}"),
            (Some(false), None) => "Not on screen".into(),
            (None, _) => String::new(),
        };
        let top = card_top(badge, th::badge_color(&c.source), time_str(c.time), &why, tone, Message::Live(LiveMsg::CardX(id)));
        // (the reference in the text's colour, its English beside it on the same line)
        let label = button(heavy(aca_ui::para(c.label.clone()).font(plex_ar(700)).size(19.0).line_height(1.4).color(tone.c(th::TEXT)).dir(aca_ui::Dir::Rtl).width(Length::Shrink)))
            .height(19.0 * 1.4)
            .padding(0)
            .style(|_, _| button::Style::default())
            .on_press(Message::Live(LiveMsg::CardShow(id)));
        let en = container(words(c.label_en.clone(), th::SMALL, 400, tone.c(th::MUTED))).padding(Padding { top: 6.5, ..Padding::ZERO });
        let mut col = column![top, row![label, en].spacing(10).wrap()].spacing(6);
        let (text, note, show_label): (String, String, String) = if let Some(v) = c.r.verse {
            if c.r.is_long() {
                (
                    format!("{} …", plain(bible.verse(c.r.book as i64, c.r.chapter, v).unwrap_or(""))),
                    format!("{} verses, one at a time (→)", c.r.end() - v + 1),
                    format!("Show verse {v}"),
                )
            } else {
                (range_text(&c.r, bible).iter().map(|(_, t)| plain(t)).collect::<Vec<_>>().join(" "), String::new(), "Show".into())
            }
        } else {
            ("اختر العدد · pick the verse".into(), String::new(), "Show verse 1".into())
        };
        col = col.push(snug(arabic(text, 17.0).line_height(1.8).color(tone.c(Color::from_rgb8(0xd5, 0xd8, 0xdc)))));
        if c.r.verse.is_some() && (c.r.lang.as_deref() == Some("en") || self.sb("showEnglish")) {
            let r0 = if c.r.is_long() { VRef { verse_end: None, ..c.r.clone() } } else { c.r.clone() };
            if let Some(en) = self.bible_en.as_ref() {
                let tx = range_text(&r0, en).iter().map(|(_, t)| t.clone()).collect::<Vec<_>>().join(" ");
                let dimmed = c.r.lang.as_deref() != Some("en");
                let (size, ink) = if dimmed { (13.0, th::MUTED) } else { (15.0, Color::from_rgb8(0xcf, 0xc9, 0xbd)) };
                col = col.push(snug(raw(format!("{tx} · {}", self.bible_en_version.to_uppercase())).font(serif()).size(size).line_height(1.6).color(tone.c(ink)).width(Length::Fill)));
            }
        }
        let grey = tone.c(th::MUTED);
        let note = if c.probable { "Not sure of the place".to_string() } else { note };
        if !note.is_empty() {
            col = col.push(snug(muted(t(&note)).color(grey).width(Length::Fill)));
        }
        if !c.also_in.is_empty() {
            let mut r = iced::widget::Row::new().spacing(6).align_y(Alignment::Center).push(muted(t(if c.fuzzy { "Or perhaps:" } else { "Same words also in:" })).color(grey));
            for (i, a) in c.also_in.iter().enumerate() {
                r = r.push(tip(small_choice(a.label(), None, tone, Message::Live(LiveMsg::CardAlso(id, i))), &a.label_en()));
            }
            col = col.push(r.wrap());
        }
        if c.r.verse.is_none() {
            let n = bible.verse_count(c.r.book as i64, c.r.chapter);
            let nums = (1..=n).map(|v| small_choice(v.to_string(), Some((34.0, 28.0)), tone, Message::Live(LiveMsg::CardVerse(id, v))));
            col = col.push(iced::widget::Row::with_children(nums).spacing(4).wrap());
        }
        let mut acts = row![sp()].spacing(6);
        let act = |label: &str, kind: Btn, m: LiveMsg| small(kind).tone(tone).of(&[Bit::T(label)], lm(m));
        if c.source == "quote" && c.r.verse.is_some() {
            let key = format!("{}:{}:{}", c.r.book, c.r.chapter, c.r.verse.unwrap_or(0));
            let on = self.settings.get("cardOnly").and_then(Value::as_array).is_some_and(|l| l.iter().any(|k| k.as_str() == Some(key.as_str())));
            let b = act(if on { "✓ Card only" } else { "Card only" }, if on { Btn::GhostOn } else { Btn::Ghost }, LiveMsg::CardNever(id));
            acts = acts.push(tip(b, "Never put this verse up by itself when it is quoted"));
        }
        acts = acts.push(tip(act(if c.planned { "✓ In plan" } else { "Add to plan" }, Btn::Ghost, LiveMsg::CardPlan(id)), "Add to the service plan"));
        acts = acts.push(act(&show_label, Btn::Primary, LiveMsg::CardShow(id)));
        col = col.push(container(acts).padding(Padding { top: 2.0, ..Padding::ZERO }));
        let fresh = self.live.fresh.get(&id).is_some_and(|t| *t > Instant::now());
        let edge = c.auto.map(|up| if up { th::GREEN } else { th::ORANGE });
        let card = card_box(col.into(), if fresh { th::GOLD } else { th::LINE }, edge, tone);
        // (a right-click copies the reference and the verse's words: the page let them be selected and copied)
        let words = range_text(&c.r, bible).iter().map(|(_, t)| plain(t)).collect::<Vec<_>>().join(" ");
        let copy = if words.is_empty() { format!("{} · {}", c.label, c.label_en) } else { format!("{} ({}) {}", c.label, c.label_en, words) };
        iced::widget::mouse_area(card).on_right_press(Message::Live(LiveMsg::Copy(copy))).into()
    }
}

/// what was heard (#e3e5e8), and the words still being said
const TRANSCRIPT: Color = Color::from_rgb8(0xe3, 0xe5, 0xe8);
const INTERIM: Color = Color::from_rgb8(0x7e, 0x84, 0x8d);

/// .card-top: the kind (a small square of its colour, its words), the time, the ×
pub(crate) fn card_top<'a>(badge: String, square: Color, time: String, why: &str, tone: Tone, on_x: Message) -> El<'a> {
    let grey = tone.c(th::MUTED);
    let kind = row![dot(tone.c(square), 8.0, 8.0, 2.0), clamp(badge, 1, move |x| words(x, th::SMALL, 500, grey))].spacing(6).align_y(Alignment::Center);
    // (« · » before the time; in Arabic the line runs from the right, so it stands at its other end)
    let time = t(&time);
    let time = if starts_rtl(&time) { row![muted(time).color(grey), muted("·").color(grey)] } else { row![muted("·").color(grey), muted(time).color(grey)].spacing(8) };
    head_line(tip(kind, why), time, x_btn(tone, on_x), 8.0)
}
/// .card: its line (gold while it is new), and green or orange at its start when the rules made it
pub(crate) fn card_box<'a>(body: El<'a>, line: Color, edge: Option<Color>, tone: Tone) -> El<'a> {
    match edge {
        Some(e) => started(body, Padding { top: 12.0, right: 14.0, bottom: 12.0, left: 14.0 }, line, e, th::RAISED, tone),
        None => {
            let (bg, line) = (tone.c(th::RAISED), tone.c(line));
            container(body).padding([13, 15]).width(Length::Fill).style(move |_| th::boxed(bg, line, th::RADIUS)).into()
        }
    }
}
/// a small choice on a card (.card-also button, .verse-grid button): gold under the mouse
pub(crate) fn small_choice<'a>(label: String, size: Option<(f32, f32)>, tone: Tone, m: Message) -> El<'a> {
    let one = |over: bool| -> El<'a> {
        let ink = tone.c(if over { th::GOLD } else { th::TEXT });
        let (bg, line) = (tone.c(th::PANEL), tone.c(if over { th::GOLD } else { th::LINE_2 }));
        let w = words(label.clone(), th::SMALL, 400, ink);
        let b = match size {
            Some((w0, h0)) => button(container(w).center_x(Length::Fill).center_y(Length::Fill)).width(w0).height(h0).padding(0),
            None => button(w).padding([3, 9]),
        };
        b.style(move |_, _| th::plain_button(bg, line, 3.0, ink)).on_press(m.clone()).into()
    };
    hover(one(false), one(true))
}
/// two panels side by side, the same width (.view > .panel { flex: 1 1 0 })
fn side_by_side(panels: Vec<El<'_>>) -> El<'_> {
    iced::widget::Row::with_children(panels.into_iter().map(|p| container(p).width(Length::FillPortion(1)).height(Length::Fill).into())).spacing(12).height(Length::Fill).into()
}

/// scrolled to its end (a transcript that was at its end stays there)
pub(crate) fn scroll_end(id: &'static str) -> Task<Message> {
    iced::widget::operation::snap_to_end(iced::widget::Id::new(id))
}
