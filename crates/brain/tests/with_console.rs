//! The console with the real brain (AutoBrain) on a stand-in server that echoes what goes up: every kind of card the
//! brain makes drawn from its own JSON, the operator's buttons (Show, Hold, Back, the Automatic boxes, the next verse),
//! the phone's verses carried out, and pictures of Live with real cards in English and Arabic (no window).
mod desk;
use aca_console::{CardMsg, FrameMsg, LiveMsg, Message, ScreenMsg};
use desk::common::Checks;
use desk::*;
use serde_json::{Value, json};

const ROMANS_828: &str = "افتحوا معايا رسالة رومية الاصحاح الثامن العدد الثامن والعشرين";
const JOHN_316: &str = "افتحوا معايا انجيل يوحنا الاصحاح الثالث العدد السادس عشر";
const QUOTE_316: &str = "لانه هكذا احب الله العالم حتى بذل ابنه الوحيد";

#[test]
fn verses_and_the_operators_buttons() {
    let mut c = Checks::default();
    let mut d = Desk::new(json!({}));
    // a reference said: its card, up by itself
    d.say(ROMANS_828, 2.0);
    c.eq("a reference: up by itself", d.shown().last().map(|x| (x.1.clone(), x.2.starts_with("auto"))), Some(("Romans 8:28".to_string(), true)));
    c.eq("… its card (went up)", d.cards().first().cloned(), Some(("Romans 8:28".to_string(), "reference".to_string(), json!(true))));
    c.eq("… the console's current verse", d.probe()["current"].clone(), json!("Romans 8:28"));
    c.ok("… in the service's record", d.posts("/api/card").iter().any(|b| b["labelEn"] == "Romans 8:28" && b["auto"] == true));
    // a verse quoted: its card
    d.say(QUOTE_316, 5.0);
    c.ok("a verse quoted: its card", d.cards().iter().any(|x| x.0 == "John 3:16" && x.1 == "quote"));
    // the next verse, said
    d.say("العدد اللي بعده", 3.0);
    c.eq("«العدد اللي بعده»: the next verse up", d.shown().last().map(|x| (x.1.clone(), x.2.clone())), Some(("John 3:17".to_string(), "spoken-next".to_string())));
    // → and ←: the verse after / before through the rules
    d.act(Message::Screen(ScreenMsg::Next));
    c.eq("→: John 3:18", d.shown().last().map(|x| (x.1.clone(), x.2.clone())), Some(("John 3:18".to_string(), "arrows".to_string())));
    // Show on a card
    let id = d.card_id("Romans 8:28").unwrap_or(0);
    d.act(Message::Live(LiveMsg::CardShow(id)));
    c.eq("Show on Romans 8:28's card: up", d.shown().last().map(|x| (x.1.clone(), x.2.clone())), Some(("Romans 8:28".to_string(), "card".to_string())));
    // Back: the verse before; the one taken off is not put straight back by the rules
    d.act(Message::Screen(ScreenMsg::Back));
    c.eq("Back: the verse before is up again", d.screen_now()["labelEn"].clone(), json!("John 3:18"));
    d.say(ROMANS_828, 3.0);
    c.eq("… Romans 8:28 said again a moment later: a card, not back up", d.screen_now()["labelEn"].clone(), json!("John 3:18"));
    // Hold: cards come, the screen stays, the card says why
    d.act(Message::Frame(FrameMsg::Hold(true)));
    c.eq("Hold on (the server's event): the console and the brain", (d.probe()["hold"].clone(), d.brain().director.as_ref().map(|x| x.hold)), (json!(true), Some(true)));
    let n = d.shown().len();
    d.say(JOHN_316, 70.0);
    c.eq("Hold: a reference said, nothing up", d.shown().len(), n);
    c.ok("… its card says it was held", d.probe()["cards"][0]["held"].is_string() && d.probe()["cards"][0]["auto"] == false);
    d.act(Message::Frame(FrameMsg::Hold(false)));
    d.say("افتحوا معايا انجيل متى الاصحاح الخامس العدد الثالث", 3.0);
    c.eq("Hold off: the next reference goes up", d.last_label(), Some("Matthew 5:3".to_string()));
    // the Automatic boxes, one by one
    let mut a = Desk::new(json!({}));
    a.act(Message::Frame(FrameMsg::Auto("autoShow", false)));
    a.say(ROMANS_828, 2.0);
    c.eq("References off: its card, not up", (a.cards().first().map(|x| x.0.clone()), a.shown().len()), (Some("Romans 8:28".to_string()), 0));
    a.act(Message::Frame(FrameMsg::Auto("autoShowQuotes", false)));
    a.say(QUOTE_316, 3.0);
    c.eq("Clear quotes off: its card, not up", (a.cards().first().map(|x| x.0.clone()), a.shown().len()), (Some("John 3:16".to_string()), 0));
    a.act(Message::Frame(FrameMsg::Auto("catchQuotes", false)));
    a.say("ليكن نور فكان نور ورأى الله النور انه حسن", 3.0);
    c.ok("Catch quotes off: no card for Genesis 1:3", !a.cards().iter().any(|x| x.0.starts_with("Genesis 1:")));
    a.act(Message::Frame(FrameMsg::Auto("autoShow", true)));
    a.say("افتحوا معايا انجيل لوقا الاصحاح الخامس عشر العدد الحادي عشر", 3.0);
    c.eq("References on again: up", a.last_label(), Some("Luke 15:11".to_string()));
    c.ok("the settings went to the server and came back to the brain", a.posts("/api/settings").len() >= 4 && !a.brain().director.as_ref().is_some_and(|x| x.detector.opts.quotes));
    c.done("verses and the operator's buttons");
}

#[test]
fn the_phone_remote() {
    let mut c = Checks::default();
    let mut d = Desk::with(Opts { songs: true, ..Opts::default() });
    d.event("videos", our_playlists());
    let said = |d: &Desk, id: i64| d.posts("/api/remote/voice-result").into_iter().find(|r| r["id"] == id).map(|r| r["message"].as_str().unwrap_or("").to_string());
    // a reference spoken (or typed) on the phone: its card and up
    d.event("voice-command", json!({ "id": 1, "text": "يوحنا ٣ ١٦" }));
    c.eq("phone, «يوحنا ٣ ١٦»: up", d.shown().last().map(|x| (x.1.clone(), x.2.clone())), Some(("John 3:16".to_string(), "phone".to_string())));
    c.eq("… answered", said(&d, 1), Some("On screen: John 3:16".to_string()));
    d.event("voice-command", json!({ "id": 2, "text": "العدد اللي بعده" }));
    c.eq("phone, «العدد اللي بعده»: the next verse", (d.last_label(), said(&d, 2)), (Some("John 3:17".to_string()), Some("Next: John 3:17".to_string())));
    // the words of a verse: found by the brain's quote indexes
    d.event("voice-command", json!({ "id": 3, "text": "طوبى للمساكين بالروح لان لهم ملكوت السماوات" }));
    c.eq("phone, the words of a verse: up", (d.last_label(), said(&d, 3)), (Some("Matthew 5:3".to_string()), Some("On screen: Matthew 5:3".to_string())));
    c.ok("… its card", d.cards().iter().any(|x| x.0 == "Matthew 5:3" && x.1 == "quote"));
    // a chapter only: opened in the Bible tab
    d.event("voice-command", json!({ "id": 4, "text": "رومية ٨" }));
    c.eq("phone, a chapter: the Bible tab", (d.probe()["view"].clone(), said(&d, 4)), (json!("Bible"), Some("Opened Romans 8 in the Bible tab (say the verse too to show it).".to_string())));
    d.act(Message::Frame(FrameMsg::View(aca_console::View::Live)));
    // the phone's buttons
    d.event("remote", json!({ "action": "show-ref", "book": 45, "chapter": 8, "verse": 28 }));
    c.eq("phone, a verse chosen: up", d.shown().last().map(|x| (x.1.clone(), x.2.clone())), Some(("Romans 8:28".to_string(), "phone".to_string())));
    d.event("remote", json!({ "action": "next" }));
    c.eq("phone, next: the verse after", d.last_label(), Some("Romans 8:29".to_string()));
    // our playlists' video by its title: it plays, with its card
    d.event("voice-command", json!({ "id": 5, "text": "امكث معي يا سيدي" }));
    d.go(0.5);
    c.eq("phone, our video by its title: it plays", (d.screen_now()["type"].clone(), d.screen_now()["video"]["id"].clone()), (json!("video"), json!("QT4vbYcUCnA")));
    c.ok("… with its card", d.other("v:QT4vbYcUCnA").is_some_and(|v| v["note"].as_str().is_some_and(|n| n.starts_with("Heard: "))));
    c.done("the phone remote");
}

/// every kind of card the brain makes, drawn from its JSON; the service as it goes: our hymn named (it plays), a song
/// sung with the band (its card, its video), a hymn announced that is not ours (the video database's, its song), verses
fn service(ui: &'static str) -> Desk {
    let mut d = Desk::with(Opts { songs: true, ui, ..Opts::default() });
    d.event("videos", json!({ "playlists": [{ "id": "p1", "url": "https://www.youtube.com/playlist?list=PL1", "title": "Our hymns", "videos": [
        { "id": "QT4vbYcUCnA", "title": "امكث معي يا سيدي- ترانيم كلمة ولحن", "duration": "4:02", "channel": "ترانيم" }] }] }));
    d.event("speech", json!({ "state": "ready", "listening": true, "device": "cpu", "model": "Sameh's AI Speech Model", "inputState": { "name": "Microphone (USB Audio)", "kind": "mic" } }));
    d.say("والان هنرنم مع بعض ترنيمة امكث معي يا سيدي", 2.0);
    d.act(Message::Screen(ScreenMsg::Clear));
    d.band = Some(0.9);
    d.go(5.0);
    d.sing(BLESS, 1, 3);
    d.band = None;
    d.go(5.0);
    d.say(ROMANS_828, 2.0);
    d.say(QUOTE_316, 4.0);
    d.say("والان هنرنم ترنيمة عابرين دايسين كل الصعوبات", 4.0);
    d
}

#[test]
fn every_kind_of_card() {
    let mut c = Checks::default();
    let mut d = service("en");
    let o = d.others();
    let kinds: Vec<(String, String)> = o.iter().map(|x| (x.0.clone(), x.1.clone())).collect();
    eprintln!("the other cards, newest first: {kinds:?}");
    let v = d.other("v:QT4vbYcUCnA").unwrap_or(Value::Null);
    c.ok("our hymn named: its video card (title, note)", v["video"]["title"].as_str().is_some_and(|t| t.starts_with("امكث معي")) && v["note"].as_str().is_some_and(|n| n.contains("Heard")));
    c.ok("… it played by itself", d.posts("/api/video").iter().any(|b| b["id"] == "QT4vbYcUCnA" && b["why"] == "auto-video"));
    let s = d.other(&format!("l:{BLESS}")).unwrap_or(Value::Null);
    c.ok("a song sung with the band: its card (its words heard, the slide)", s["song"]["id"] == BLESS && s["heard"].as_str().is_some_and(|h| h.starts_with("Heard")) && s["song"]["mini"].as_array().is_some_and(|m| !m.is_empty()));
    c.ok("… its video filled in (the video database)", s["video"]["id"].as_str().is_some_and(|x| !x.is_empty()));
    let h = o.iter().find(|x| x.0 == "Hymn").map(|x| x.2.clone()).unwrap_or(Value::Null);
    c.ok(&format!("a hymn not ours announced: its card ({})", h["heard"]), h["badge"] == "Hymn announced" && h["note"].as_str().is_some_and(|n| n.contains("not in your playlists")));
    c.ok("… the video database's videos on it", h["matches"].as_array().is_some_and(|m| !m.is_empty()));
    c.ok("… its song's words filled in", h["song"]["id"] == 644);
    c.ok("verse cards: the reference and the quote", d.cards().iter().any(|x| x.0 == "Romans 8:28") && d.cards().iter().any(|x| x.0 == "John 3:16" && x.1 == "quote"));
    // the song heard again 30 s and more later, under newer cards: its card back at the top
    let top0 = o.first().map(|x| x.1.clone());
    d.band = Some(0.9);
    d.go(31.0);
    d.sing(BLESS, 3, 5);
    let o2 = d.others();
    c.ok(&format!("the song heard again under newer cards ({top0:?} at the top): its card back at the top"), o2.first().is_some_and(|x| x.1 == format!("l:{BLESS}")) && top0.as_deref() != Some(&format!("l:{BLESS}")));
    c.ok("… saying it was heard again", o2.first().is_some_and(|x| x.2["heard"].as_str().is_some_and(|h| h.starts_with("Heard again"))));
    c.ok("… the log says again", d.posts("/api/card").iter().any(|b| b["again"] == true));
    // a card's buttons: the song's PowerPoint, the video's Play
    let id = d.other_id(&format!("l:{BLESS}")).unwrap_or(0);
    d.act(Message::Cards(CardMsg::PowerPoint(id, BLESS)));
    c.eq("PowerPoint on the song's card: its first slide up", d.slides().last().cloned(), Some((BLESS, 0, "card".to_string())));
    shot(&d.c, "live-real-en");
    let mut a = service("ar");
    a.event("settings", json!({ "uiLang": "ar" }));
    shot(&a.c, "live-real-ar");
    c.done("every kind of card");
}
