//! Every hand action through update() against a stand-in server: the request is what the old script sent, and the
//! window changes as the page did. (The table is in NOTES.md.)
mod common;
use aca_console::*;
use common::*;
use iced::keyboard::{Key, Modifiers, key::Named};
use serde_json::{Value, json};

fn key(c: &mut Console, k: Key) {
    act(c, Message::Key(k, Modifiers::default(), false));
}
fn ch(s: &str) -> Key {
    Key::Character(s.into())
}
fn p(c: &Console) -> Value {
    c.probe()
}

#[test]
fn start_loads_and_listen_waits_for_the_bible() {
    let st = stand(no_extra());
    let c = console(&st);
    for g in ["/api/model", "/api/settings", "/api/status", "/api/bible/ar"] {
        assert_eq!(st.gets(g).len(), 1, "{g}");
    }
    assert_eq!(p(&c)["ready"], true);
    assert!(p(&c)["status"].as_str().unwrap_or("").starts_with("Speech: Arabic"), "{}", p(&c)["status"]);
}

#[test]
fn top_bar_listen_hold_language_input() {
    let st = stand(no_extra());
    let mut c = console(&st);
    act(&mut c, Message::Frame(FrameMsg::Listen));
    assert_eq!(st.posts("/api/listening"), vec![json!({ "on": true })]);
    assert_eq!(p(&c)["button"], "Wait");
    event(&mut c, "speech", json!({ "state": "ready", "listening": true, "device": "cpu" }));
    assert_eq!(p(&c)["button"], "On");
    assert!(p(&c)["status"].as_str().unwrap_or("").contains("processor · listening"));
    // L stops it
    key(&mut c, ch("l"));
    assert_eq!(st.posts("/api/listening").last(), Some(&json!({ "on": false })));
    // Hold: the request, and the server's word turns it on with its banner
    act(&mut c, Message::Frame(FrameMsg::Hold(true)));
    assert_eq!(st.posts("/api/hold"), vec![json!({ "on": true })]);
    event(&mut c, "hold", json!({ "on": true }));
    assert_eq!(p(&c)["hold"], true);
    assert!(c.banner_text().unwrap_or_default().starts_with("Hold is on."));
    key(&mut c, ch("h"));
    assert_eq!(st.posts("/api/hold").last(), Some(&json!({ "on": false })));
    event(&mut c, "hold", json!({ "on": false }));
    assert_eq!(c.banner_text(), None);
    // the language
    act(&mut c, Message::Frame(FrameMsg::Lang("auto".into())));
    assert_eq!(st.posts("/api/settings").last(), Some(&json!({ "listenLang": "auto" })));
    assert!(p(&c)["status"].as_str().unwrap_or("").starts_with("Speech: Arabic + English"));
    // the input menu asks for the devices; a choice goes to the engine
    act(&mut c, Message::Frame(FrameMsg::MenuToggle(Menu::Input)));
    assert_eq!(st.posts("/api/speech/devices"), vec![json!({})]);
    event(&mut c, "devices", json!({ "mics": [{ "name": "USB Mic", "default": true }], "speakers": [{ "name": "Speakers", "default": true }] }));
    assert_eq!(p(&c)["inputs"], json!(["mic:", "mic:USB Mic", "-", "loop:", "file"]));
    act(&mut c, Message::Frame(FrameMsg::Input("loop:".into())));
    assert_eq!(st.posts("/api/speech/input"), vec![json!({ "kind": "loopback", "name": "" })]);
    assert_eq!(p(&c)["menu"], Value::Null);
    // Automatic: a box is a setting
    act(&mut c, Message::Frame(FrameMsg::Auto("autoShow", true)));
    assert_eq!(st.posts("/api/settings").last(), Some(&json!({ "autoShow": true })));
    act(&mut c, Message::Frame(FrameMsg::Slide("songEarly", 2.5)));
    act(&mut c, Message::Frame(FrameMsg::SlideDone));
    assert_eq!(st.posts("/api/settings").last(), Some(&json!({ "songEarly": 2.5 })));
    // (how exact a quote must be: the setting that Settings has too)
    act(&mut c, Message::Frame(FrameMsg::Slide("quoteMatch", 4.0)));
    act(&mut c, Message::Frame(FrameMsg::SlideDone));
    assert_eq!(st.posts("/api/settings").last(), Some(&json!({ "quoteMatch": 4.0 })));
}

#[test]
fn bible_tab_book_chapter_verse_and_passage() {
    let st = stand(no_extra());
    let mut c = console(&st);
    key(&mut c, ch("b"));
    assert_eq!(p(&c)["view"], "Bible");
    act(&mut c, Message::Bible(BibleMsg::Book(43)));
    act(&mut c, Message::Bible(BibleMsg::Chapter(3)));
    assert_eq!(p(&c)["picker"], json!({ "book": 43, "chapter": 3, "anchor": null, "found": null }));
    act(&mut c, Message::Bible(BibleMsg::Verse(16)));
    let show = st.posts("/api/show");
    assert_eq!(show.len(), 1);
    assert_eq!(show[0]["ref"], json!({ "book": 43, "chapter": 3, "verse": 16, "verseEnd": null, "lang": "ar" }));
    assert_eq!(show[0]["label"], "يوحنا ٣: ١٦");
    assert_eq!(show[0]["labelEn"], "John 3:16");
    assert_eq!(show[0]["why"], "picker");
    assert_eq!(show[0]["verses"][0]["n"], 16);
    assert!(aca_text::normalize(show[0]["verses"][0]["text"].as_str().unwrap_or("")).contains(&aca_text::normalize("هكذا أحب الله العالم")));
    assert_eq!(show[0]["en"][0]["text"].as_str().map(|t| t.starts_with("For God so loved")), Some(true));
    assert_eq!(p(&c)["cards"][0]["labelEn"], "John 3:16");
    assert_eq!(p(&c)["cards"][0]["source"], "manual");
    assert_eq!(p(&c)["current"], "John 3:16");
    // Shift+click: a passage from the verse clicked before
    act(&mut c, Message::Modifiers(Modifiers::SHIFT));
    act(&mut c, Message::Bible(BibleMsg::Verse(18)));
    act(&mut c, Message::Modifiers(Modifiers::default()));
    let show = st.posts("/api/show");
    assert_eq!(show[1]["ref"]["verse"], 16);
    assert_eq!(show[1]["ref"]["verseEnd"], 18);
    assert_eq!(show[1]["verses"].as_array().map(Vec::len), Some(3));
    assert_eq!(show[1]["labelEn"], "John 3:16-18");
    // more than three verses: one at a time (its first)
    act(&mut c, Message::Bible(BibleMsg::Verse(1)));
    act(&mut c, Message::Modifiers(Modifiers::SHIFT));
    act(&mut c, Message::Bible(BibleMsg::Verse(10)));
    let last = st.posts("/api/show").last().cloned().unwrap_or_default();
    assert_eq!((last["ref"]["verse"].clone(), last["ref"]["verseEnd"].clone()), (json!(1), Value::Null));
    assert_eq!(p(&c)["cards"][0]["verseEnd"], 10);
    // a reference typed: its chapter, the verse marked
    act(&mut c, Message::Bible(BibleMsg::Home));
    act(&mut c, Message::Bible(BibleMsg::Filter("رومية ٨: ٢٨".into())));
    act(&mut c, Message::Bible(BibleMsg::Enter));
    assert_eq!(p(&c)["picker"], json!({ "book": 45, "chapter": 8, "anchor": null, "found": 28 }));
    // a book's name alone: Enter opens it
    act(&mut c, Message::Bible(BibleMsg::Filter("Jude".into())));
    act(&mut c, Message::Bible(BibleMsg::Enter));
    assert_eq!(p(&c)["picker"]["book"], 65);
    assert_eq!(p(&c)["picker"]["chapter"], 1);
}

#[test]
fn arrows_back_clear_and_newest() {
    let st = stand(no_extra());
    let mut c = console(&st);
    act(&mut c, Message::Bible(BibleMsg::Book(43)));
    act(&mut c, Message::Bible(BibleMsg::Chapter(3)));
    act(&mut c, Message::Bible(BibleMsg::Verse(16)));
    key(&mut c, Key::Named(Named::ArrowRight));
    let last = st.posts("/api/show").last().cloned().unwrap_or_default();
    assert_eq!((last["ref"]["verse"].clone(), last["why"].clone()), (json!(17), json!("arrows")));
    act(&mut c, Message::Screen(ScreenMsg::Prev));
    assert_eq!(st.posts("/api/show").last().map(|x| x["ref"]["verse"].clone()), Some(json!(16)));
    key(&mut c, Key::Named(Named::Enter));
    let last = st.posts("/api/show").last().cloned().unwrap_or_default();
    assert_eq!((last["ref"]["verse"].clone(), last["why"].clone()), (json!(16), json!("newest")));
    key(&mut c, Key::Named(Named::Escape));
    assert_eq!(st.posts("/api/clear"), vec![json!({})]);
    key(&mut c, Key::Named(Named::Backspace));
    assert_eq!(st.posts("/api/back"), vec![json!({})]);
    assert_eq!(c.banner_text().as_deref(), Some("Nothing to go back to."));
    // a key taken by a text box does nothing more
    act(&mut c, Message::Key(Key::Named(Named::Escape), Modifiers::default(), true));
    assert_eq!(st.posts("/api/clear").len(), 1);
}

#[test]
fn search_box_reference_and_words() {
    let st = stand(no_extra());
    let mut c = console(&st);
    act(&mut c, Message::Live(LiveMsg::Search("John 3:16".into())));
    act(&mut c, Message::Live(LiveMsg::SearchSend));
    let s = st.posts("/api/show");
    assert_eq!(s[0]["ref"]["lang"], "en");
    assert_eq!(s[0]["forceEnglish"], true);
    assert_eq!(s[0]["why"], "search");
    act(&mut c, Message::Live(LiveMsg::Search("يوحنا ٣".into())));
    act(&mut c, Message::Live(LiveMsg::SearchSend));
    assert_eq!(st.posts("/api/show").len(), 1, "a chapter makes a card only");
    assert_eq!(p(&c)["cards"][0]["verse"], Value::Null);
    act(&mut c, Message::Live(LiveMsg::Search("هكذا أحب الله العالم".into())));
    act(&mut c, Message::Live(LiveMsg::SearchSend));
    let res = p(&c)["results"].clone();
    assert!(res.as_array().is_some_and(|a| a.iter().any(|x| x == "John 3:16")), "{res}");
    act(&mut c, Message::Live(LiveMsg::SearchPick(0)));
    assert_eq!(st.posts("/api/show").last().map(|x| x["why"].clone()), Some(json!("search")));
    // a word spelt otherwise still finds it (the forgiving index)
    act(&mut c, Message::Live(LiveMsg::Search("هكزا احب الله العالم".into())));
    act(&mut c, Message::Live(LiveMsg::SearchSend));
    let res = p(&c)["results"].clone();
    assert!(res.as_array().is_some_and(|a| a.iter().any(|x| x == "John 3:16 ≈")), "{res}");
    // the card's own buttons
    act(&mut c, Message::Live(LiveMsg::ClearCards));
    assert_eq!(st.posts("/api/found/clear"), vec![json!({})]);
    assert_eq!(p(&c)["cards"], json!([]));
}

#[test]
fn plan_add_run_next_move_clear() {
    let st = stand(no_extra());
    let mut c = console(&st);
    act(&mut c, Message::Plan(PlanMsg::Input(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
        std::sync::Arc::new("يوحنا ٣: ١٦\nرومية ٨: ٢٨-٣٠; Psalm 23\nnot a thing".into()),
    )))));
    act(&mut c, Message::Plan(PlanMsg::Add));
    let saved = st.posts("/api/plan");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["items"].as_array().map(Vec::len), Some(3));
    assert_eq!(saved[0]["items"][1], json!({ "kind": "verse", "book": 45, "chapter": 8, "verse": 28, "verseEnd": 30, "label": "رومية ٨: ٢٨-٣٠", "labelEn": "Romans 8:28-30" }));
    assert_eq!(saved[0]["items"][2]["verse"], Value::Null);
    assert!(c.banner_text().unwrap_or_default().starts_with("Couldn't understand: not a thing"));
    assert_eq!(p(&c)["plan"], json!(["43:3:16-0", "45:8:28-30", "19:23:0-0"]));
    key(&mut c, ch("n"));
    assert_eq!(st.posts("/api/show").last().map(|x| (x["labelEn"].clone(), x["why"].clone())), Some((json!("John 3:16"), json!("plan"))));
    assert_eq!(p(&c)["planPos"], 0);
    act(&mut c, Message::Plan(PlanMsg::Next));
    assert_eq!(st.posts("/api/show").last().map(|x| x["labelEn"].clone()), Some(json!("Romans 8:28-30")));
    // a chapter opens in the Bible tab
    act(&mut c, Message::Plan(PlanMsg::Run(2)));
    assert_eq!(p(&c)["view"], "Bible");
    assert_eq!(p(&c)["picker"]["book"], 19);
    act(&mut c, Message::Plan(PlanMsg::Move(2, -1)));
    assert_eq!(st.posts("/api/plan").last().map(|x| x["items"][1]["book"].clone()), Some(json!(19)));
    act(&mut c, Message::Plan(PlanMsg::Remove(0)));
    assert_eq!(st.posts("/api/plan").last().map(|x| x["items"].as_array().map(Vec::len)), Some(Some(2)));
    act(&mut c, Message::Plan(PlanMsg::Clear));
    assert_eq!(p(&c)["confirm"], "Remove everything from the plan?");
    act(&mut c, Message::Frame(FrameMsg::Confirm(true)));
    assert_eq!(st.posts("/api/plan").last(), Some(&json!({ "items": [] })));
    // the server's plan event
    event(&mut c, "plan", json!({ "items": [{ "kind": "video", "id": "abc", "title": "ترنيمة" }] }));
    assert_eq!(p(&c)["plan"], json!(["v:abc"]));
}

#[test]
fn server_events_change_the_window() {
    let st = stand(no_extra());
    let mut c = console(&st);
    event(&mut c, "screen", json!({ "type": "show", "ref": { "book": 1, "chapter": 1, "verse": 1 }, "label": "تكوين ١: ١", "labelEn": "Genesis 1:1" }));
    assert_eq!(p(&c)["pill"], "Genesis 1:1");
    assert_eq!(p(&c)["current"], "Genesis 1:1");
    timers(&mut c);
    assert_eq!(p(&c)["next"]["key"], "Next (→)");
    event(&mut c, "screen", json!({ "type": "message", "title": "إعلانات", "text": "x" }));
    assert_eq!(p(&c)["pill"], "Message · إعلانات");
    event(&mut c, "screen", json!({ "type": "clear" }));
    assert_eq!(p(&c)["pill"], "Nothing showing");
    event(&mut c, "notice", json!({ "message": "Updated to 3.4.30", "key": "update" }));
    assert_eq!(c.banner_text().as_deref(), Some("Updated to 3.4.30"));
    event(&mut c, "notice", json!({ "clear": true, "key": "update" }));
    assert_eq!(c.banner_text(), None);
    event(&mut c, "speech", json!({ "state": "error", "message": "the model did not load" }));
    assert_eq!(c.banner_text().as_deref(), Some("Speech engine: the model did not load "));
    event(&mut c, "speech", json!({ "state": "ready", "listening": true, "inputState": { "name": "Desk", "silent": true } }));
    assert!(c.banner_text().unwrap_or_default().starts_with("No sound is coming from “Desk”."));
    event(&mut c, "settings", json!({ "listenLang": "en" }));
    assert!(p(&c)["status"].as_str().unwrap_or("").starts_with("Speech: English"));
    event(&mut c, "transcript", json!({ "text": "يقول الكتاب", "final": false }));
    assert_eq!(p(&c)["interim"], "يقول الكتاب");
    event(&mut c, "transcript", json!({ "text": "يقول الكتاب في يوحنا", "final": true, "ms": 900 }));
    assert_eq!(p(&c)["segs"], json!(["يقول الكتاب في يوحنا"]));
    assert_eq!(p(&c)["interim"], "");
    event(&mut c, "file", json!({ "state": "playing", "name": "service.mp3", "t": 30, "dur": 120 }));
    assert_eq!(p(&c)["file"], true);
    act(&mut c, Message::Frame(FrameMsg::TestPause));
    assert_eq!(st.posts("/api/speech/file"), vec![json!({ "action": "pause" })]);
    act(&mut c, Message::Frame(FrameMsg::TestSeek(50.0)));
    act(&mut c, Message::Frame(FrameMsg::TestSeekDone));
    assert_eq!(st.posts("/api/speech/file").last(), Some(&json!({ "action": "seek", "t": 60.0 })));
    event(&mut c, "file", json!({ "state": "ended" }));
    assert_eq!(p(&c)["file"], false);
    event(&mut c, "error", Value::Null);
    assert!(c.banner_text().unwrap_or_default().starts_with("Lost the connection"));
    event(&mut c, "open", Value::Null);
    assert_eq!(c.banner_text(), None);
}

#[test]
fn the_phone_remote_and_spoken_commands() {
    let st = stand(no_extra());
    let mut c = console(&st);
    act(&mut c, Message::Frame(FrameMsg::View(View::Images)));
    event(&mut c, "remote", json!({ "action": "show-ref", "book": 43, "chapter": 3, "verse": 16 }));
    assert_eq!(st.posts("/api/show").last().map(|x| x["why"].clone()), Some(json!("phone")));
    assert_eq!(p(&c)["liveNew"], 1);
    assert_eq!(p(&c)["peeks"], 1);
    event(&mut c, "remote", json!({ "action": "next" }));
    assert_eq!(st.posts("/api/show").last().map(|x| x["labelEn"].clone()), Some(json!("John 3:17")));
    event(&mut c, "voice-command", json!({ "id": 7, "text": "رومية ٨ ٢٨" }));
    assert_eq!(st.posts("/api/show").last().map(|x| x["labelEn"].clone()), Some(json!("Romans 8:28")));
    assert_eq!(st.posts("/api/remote/voice-result").last(), Some(&json!({ "id": 7, "message": "On screen: Romans 8:28", "songs": null, "verse": null })));
    event(&mut c, "voice-command", json!({ "id": 8, "text": "blah" }));
    assert_eq!(st.posts("/api/remote/voice-result").last().map(|x| x["message"].clone()), Some(json!("Didn't understand “blah”.")));
    act(&mut c, Message::Frame(FrameMsg::View(View::Live)));
    assert_eq!(p(&c)["liveNew"], 0);
    assert_eq!(p(&c)["peeks"], 0);
}

#[test]
fn on_screen_column_video_message_links() {
    let st = stand(no_extra());
    let mut c = console(&st);
    event(&mut c, "screen", json!({ "type": "video", "video": { "id": "vid1", "title": "ترنيمة" }, "volume": 80 }));
    assert_eq!(p(&c)["playing"], "vid1");
    act(&mut c, Message::Screen(ScreenMsg::VidPause));
    act(&mut c, Message::Screen(ScreenMsg::VidPause));
    act(&mut c, Message::Screen(ScreenMsg::VidBack));
    act(&mut c, Message::Screen(ScreenMsg::VidFwd));
    act(&mut c, Message::Screen(ScreenMsg::VidMute));
    act(&mut c, Message::Screen(ScreenMsg::VidPos(42.0)));
    act(&mut c, Message::Screen(ScreenMsg::VidPosDone));
    act(&mut c, Message::Screen(ScreenMsg::VidVol(55.0)));
    act(&mut c, Message::Screen(ScreenMsg::VidVolDone));
    act(&mut c, Message::Screen(ScreenMsg::VidRestart));
    act(&mut c, Message::Screen(ScreenMsg::VidStop));
    let v: Vec<Value> = st.posts("/api/video");
    assert_eq!(
        v,
        vec![
            json!({ "action": "pause" }),
            json!({ "action": "resume" }),
            json!({ "action": "skip", "by": -10 }),
            json!({ "action": "skip", "by": 10 }),
            json!({ "action": "mute", "muted": true }),
            json!({ "action": "seek", "t": 42.0 }),
            json!({ "action": "volume", "volume": 55.0 }),
            json!({ "action": "restart" }),
            json!({ "action": "stop" }),
        ]
    );
    event(&mut c, "video-status", json!({ "id": "vid1", "state": "playing", "time": 12.4, "duration": 300, "volume": 70 }));
    assert_eq!(p(&c)["playing"], "vid1");
    event(&mut c, "video-status", json!({ "id": "vid1", "state": "error", "message": "It is private" }));
    assert_eq!(c.banner_text().as_deref(), Some("It is private"));
    act(&mut c, Message::Screen(ScreenMsg::MsgTitle("إعلانات".into())));
    act(&mut c, Message::Screen(ScreenMsg::MsgText(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(std::sync::Arc::new("صلاة الساعة ٧".into()))))));
    act(&mut c, Message::Screen(ScreenMsg::MsgShow));
    assert_eq!(st.posts("/api/message"), vec![json!({ "title": "إعلانات", "text": "صلاة الساعة ٧" })]);
    act(&mut c, Message::Screen(ScreenMsg::VlShow));
    assert_eq!(st.posts("/api/links/show"), vec![json!({ "kind": "viewer" })]);
    act(&mut c, Message::Screen(ScreenMsg::Sect(2)));
    assert_eq!(st.gets("/api/links").len(), 1);
}
