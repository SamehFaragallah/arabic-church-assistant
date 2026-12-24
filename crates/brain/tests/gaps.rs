//! The six things the brain's first version could not be told (its NOTES.md, "Needs"), each through the console as the
//! program puts them together: the Bible given as soon as it is in, cards closed and Clear, "a reading from verse N"
//! shown by hand, the arrows pressed as Follow the song moves the slide, a hymn asked for on the phone, the song database
//! gone.
mod desk;
use aca_console::{BibleMsg, CardMsg, LiveMsg, Message};
use aca_director::PassageRange;
use desk::common::Checks;
use desk::*;
use serde_json::{Value, json};

const ROMANS_828: &str = "افتحوا معايا رسالة رومية الاصحاح الثامن العدد الثامن والعشرين";

fn verse_text(b: u8, c: i64, v: i64) -> String {
    aca_text::strip_tashkeel(WORLD.ar.verse(b as i64, c, v).unwrap_or(""))
}

#[test]
fn the_bible_given_as_soon_as_it_is_in() {
    let mut c = Checks::default();
    // the brain builds its own indexes from the Bible the console gives it (no indexes shared from elsewhere)
    let o = Opts { prebuilt: false, ..Opts::default() };
    let mut d = Desk::bare(&o);
    d.event("settings", desk_settings(json!({})));
    // the Bible is in; the console's own index (its search by words, the tolerant index) is not built yet
    let index = d.c.update(Message::Bible(BibleMsg::Loaded(Ok(WORLD.ar.clone()))));
    c.eq("the Bible to the brain as soon as it is in", d.calls(), vec!["bible alone".to_string()]);
    c.ok("… the status line waits for the quote search", d.probe()["status"].as_str().is_some_and(|s| s.contains("preparing quote search")));
    d.settle();
    c.ok("… and says when it is ready (the brain's index built in the background)", d.probe()["status"].as_str().is_some_and(|s| !s.contains("preparing quote search")));
    d.say(ROMANS_828, 2.0);
    c.eq("a reference said before the console's index is built: up by itself", d.last_label(), Some("Romans 8:28".to_string()));
    c.eq("… its card", d.cards().first().map(|x| (x.0.clone(), x.1.clone(), x.2.clone())), Some(("Romans 8:28".to_string(), "reference".to_string(), json!(true))));
    d.say(&verse_text(43, 3, 16), 3.0);
    c.ok("… a verse quoted word for word too", d.cards().iter().any(|x| x.0 == "John 3:16" && x.1 == "quote"));
    // the console's index built: given again, only the tolerant index is new (the brain then loads the English)
    stand::run(&mut d.c, index);
    d.settle();
    c.eq("then again with the console's index", d.calls().iter().filter(|x| x.starts_with("bible")).cloned().collect::<Vec<_>>(),
        vec!["bible alone".to_string(), "bible +index".to_string()]);
    c.eq("… the English quotes ready after it", d.brain().quotes_ready(), (true, true));
    let asked = d.st.gets("/api/bible/en");
    c.ok(&format!("… the English Bibles asked of the server ({})", asked.len()), asked.len() >= 4);
    c.done("the Bible given as soon as it is in");
}

#[test]
fn a_reading_from_verse_n_shown_by_hand() {
    let mut c = Checks::default();
    let mut d = Desk::new(json!({ "autoShow": false }));
    d.say("انجيل يوحنا الاصحاح 4", 6.0);
    d.say("هنقرا من عدد 3", 6.0);
    let card = d.probe()["cards"].as_array().and_then(|a| a.iter().find(|x| x["labelEn"] == "John 4:3").cloned()).unwrap_or(Value::Null);
    c.eq("«هنقرا من عدد 3», nothing up by itself: its card, a reading from there", (card["from"].clone(), d.shown().len()), (json!(true), 0));
    let id = card["id"].as_u64().unwrap_or(0);
    d.act(Message::Live(LiveMsg::CardShow(id)));
    c.eq("Show on that card: John 4:3 up", d.shown().last().map(|x| (x.1.clone(), x.2.clone())), Some(("John 4:3".to_string(), "card".to_string())));
    let end = WORLD.ar.verse_count(43, 4);
    c.eq("… a reading open to the chapter's end (Director.show with ref.from)", d.brain().director.as_ref().and_then(|x| x.passage),
        Some(PassageRange { book: 43, chapter: 4, start: 3, end, open: true }));
    // the same verse from a search (no "from"): one verse, no reading
    let mut s = Desk::new(json!({ "autoShow": false }));
    s.act(Message::Live(LiveMsg::Search("يوحنا ٤: ٣".into())));
    s.act(Message::Live(LiveMsg::SearchSend));
    c.eq("a search's John 4:3: up, no reading open", (s.last_label(), s.brain().director.as_ref().and_then(|x| x.passage)), (Some("John 4:3".to_string()), None));
    // the newest card (Enter, the phone's "show the newest") carries it too, as the page's showNewest(c)
    let mut n = Desk::new(json!({ "autoShow": false }));
    n.say("انجيل يوحنا الاصحاح 4", 6.0);
    n.say("هنقرا من عدد 3", 6.0);
    n.event("remote", json!({ "action": "show-latest" }));
    c.ok("the newest card shown from the phone: the reading is open too", n.brain().director.as_ref().and_then(|x| x.passage).is_some_and(|p| p.open && p.start == 3));
    c.ok("… the brain was asked with it", n.calls().iter().any(|x| x == "show John 4:3 phone from"));
    c.done("a reading from verse N shown by hand");
}

#[test]
fn cards_closed_and_cleared() {
    let mut c = Checks::default();
    // a hymn card (not in our playlists: the video database's videos by its name, its song's words)
    let mut d = Desk::songs(json!({}));
    d.say(ANNOUNCE, 2.0);
    let key = d.others().into_iter().find(|o| o.0 == "Hymn").map(|o| o.1).unwrap_or_default();
    c.ok(&format!("a hymn announced: its card ({key})"), key.starts_with("h:"));
    let id = d.other_id(&key).unwrap_or(0);
    d.act(Message::Cards(CardMsg::X(id)));
    // (under it is the card of the verse its name is, Psalm 103:1, since 23 Dec 2026)
    c.ok("closed with its ×: the brain is told, the verse's card at the top", d.calls().iter().any(|x| x == &format!("card_gone {key} top=c")));
    d.say(ANNOUNCE, 10.0);
    let again = d.other(&key).unwrap_or(Value::Null);
    c.eq("announced again (a repeat): a new card with all it had, not the closed one called back", (again["op"].clone(), again["heard"].is_string(), again["matches"].as_array().is_some_and(|m| !m.is_empty())),
        (json!("new"), true, true));
    // Clear under Detected: the same
    d.act(Message::Live(LiveMsg::ClearCards));
    c.ok("Clear: the brain is told", d.calls().iter().any(|x| x == "cards_cleared"));
    d.say(ANNOUNCE, 10.0);
    c.eq("announced again after Clear: a new card", d.other(&key).map(|v| v["op"].clone()), Some(json!("new")));
    // a song's card closed: sung again, no card comes back (the page's songCardAgain finds no card), and no new one
    // within ten minutes (one card a song)
    let mut s = Desk::songs(json!({}));
    s.band = Some(0.9);
    s.go(5.0);
    s.sing(BLESS, 1, 3);
    let lk = format!("l:{BLESS}");
    c.ok("a song sung with the band: its card", s.other(&lk).is_some_and(|v| v["op"] == "new" || v["op"] == "video"));
    s.say(ROMANS_828, 1.0);
    let id = s.other_id(&lk).unwrap_or(0);
    s.act(Message::Cards(CardMsg::X(id)));
    c.ok("closed with its ×: the brain is told (Romans 8:28's card at the top)", s.calls().iter().any(|x| x == &format!("card_gone {lk} top=c")));
    s.go(31.0);
    s.sing(BLESS, 3, 5);
    c.eq("sung again 31 s later: no card back", s.other(&lk), None);
    c.done("cards closed and cleared");
}

#[test]
fn the_arrows_as_follow_the_song_moves() {
    let mut c = Checks::default();
    let mut d = Desk::songs(json!({ "songFollow": true }));
    d.event("remote", json!({ "action": "show-song", "id": BLESS }));
    c.eq("the song up from the phone (slide 1)", d.slides().last().cloned(), Some((BLESS, 0, "phone".to_string())));
    d.band = Some(0.9);
    d.go(4.0);
    // its slides sung, line by line, until Follow the song moves it on
    let s = SONGS.lyrics.get(BLESS).cloned().unwrap_or_default();
    let slides = aca_console::model::song_slides(&s);
    let n0 = d.slides().len();
    'sung: for sl in slides.iter().take(3) {
        for l in &sl.lines {
            let line = aca_console::model::no_rep(l);
            let w: Vec<&str> = line.split(' ').collect();
            for i in 1..=w.len() {
                d.hear(&w[..i].join(" "), 0.25);
                if d.slides().len() > n0 {
                    break 'sung;
                }
            }
            d.say(&line, 0.5);
            if d.slides().len() > n0 {
                break 'sung;
            }
        }
    }
    let moved = d.slides().last().cloned();
    c.ok(&format!("Follow the song moved it on by itself ({moved:?})"), moved.as_ref().is_some_and(|m| m.0 == BLESS && (m.2 == "sung" || m.2 == "song-clock")));
    let at = moved.as_ref().map(|m| m.1).unwrap_or(0);
    // the person at the computer presses → as it moves (within 2 s): one move, not two
    let n1 = d.slides().len();
    d.event("remote", json!({ "action": "next" }));
    c.eq("→ pressed as it moved: no second move", (d.slides().len(), d.probe()["lyOn"]["slide"].as_i64()), (n1, Some(at)));
    d.event("remote", json!({ "action": "next" }));
    c.eq("→ pressed again: it moves", d.slides().last().map(|m| (m.1, m.2.clone())), Some((at + 1, "phone".to_string())));
    c.done("the arrows as Follow the song moves");
}

#[test]
fn a_hymn_asked_for_on_the_phone() {
    let mut c = Checks::default();
    let mut d = Desk::songs(json!({}));
    d.event("voice-command", json!({ "id": 7, "text": "باركي يا نفسي الرب ولا تنسي كل حسناته" }));
    let hymn = d.others().into_iter().find(|o| o.0 == "Hymn");
    c.ok("a hymn by its title on the phone: its card here", hymn.is_some());
    let h = hymn.map(|o| o.2).unwrap_or(Value::Null);
    c.eq("… as the phone's ('phone'), with the video database's videos and its song's words", (h["how"].clone(), h["matches"].as_array().map(|m| !m.is_empty()), h["song"]["id"].clone()),
        (json!("phone"), Some(true), json!(BLESS)));
    let found = d.posts("/api/found/song");
    c.ok("… in the phone's Found list with its words", found.last().is_some_and(|b| b["how"] == "phone" && b["lyric"]["id"] == BLESS));
    c.ok("… the log", d.posts("/api/hymn").iter().any(|b| b["how"] == "phone"));
    let res = d.posts("/api/remote/voice-result");
    c.ok(&format!("… the phone is answered ({:?})", res.last().map(|r| r["message"].clone())),
        res.last().is_some_and(|r| r["id"] == 7 && r["songs"].as_array().is_some_and(|a| !a.is_empty()) && r["message"].as_str().is_some_and(|m| m.starts_with("Found"))));
    c.ok("… nothing put up by itself", d.shown().is_empty());
    c.done("a hymn asked for on the phone");
}

#[test]
fn the_song_database_gone() {
    let mut c = Checks::default();
    let mut d = Desk::songs(json!({}));
    c.ok("the songs in", d.brain().lyrics_ready());
    d.srv.lock().map(|mut s| s.songs_gone = true).unwrap_or(());
    d.event("lyrics", Value::Null);
    c.ok("the database gone: the brain is told", d.calls().iter().any(|x| x == "lyrics_gone"));
    c.ok("… it has no songs", !d.brain().lyrics_ready());
    d.band = Some(0.9);
    d.go(5.0);
    d.sing(BLESS, 1, 3);
    c.eq("a song sung with the band: no card (no songs to know it by)", d.other(&format!("l:{BLESS}")), None);
    c.done("the song database gone");
}
