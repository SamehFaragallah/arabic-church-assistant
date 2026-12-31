//! The hand-driven tabs (Lyrics, Videos, Images, History, the top bar's search) and the cards of the automatic part,
//! through update() against a stand-in server: each request is what the old script sent. (The table is in NOTES.md.)
mod common;
use aca_console::*;
use common::*;
use iced::keyboard::{Key, Modifiers, key::Named};
use serde_json::{Value, json};
use std::sync::Arc;

fn key(c: &mut Console, k: Key) {
    act(c, Message::Key(k, Modifiers::default(), false));
}
fn p(c: &Console) -> Value {
    c.probe()
}
fn tab(c: &Console, t: &str) -> Value {
    c.probe()["tabs"][t].clone()
}
fn last(st: &Stand, path: &str) -> Value {
    st.posts(path).last().cloned().unwrap_or(Value::Null)
}
fn router(f: impl Fn(&str, &str, &Value) -> Option<Answer> + Send + Sync + 'static) -> Router {
    Arc::new(f)
}
fn scratch(name: &str) -> std::path::PathBuf {
    let d = root().join("target").join("rel").join("console-scratch");
    let _ = std::fs::create_dir_all(&d);
    d.join(name)
}

#[test]
fn lyrics_search_choose_show_and_step() {
    let st = stand(no_extra());
    let brain = TestBrain::default();
    let (next, log) = (brain.next.clone(), brain.log.clone());
    let mut c = console_with(&st, Arc::new(NoShell), Box::new(brain));
    // loaded at the start: the status, the songs, this church's passes; the slides' index to the Brain
    for g in ["/api/lyrics/status", "/api/lyrics", "/api/song-passes"] {
        assert_eq!(st.gets(g).len(), 1, "{g}");
    }
    let ly = tab(&c, "lyrics");
    assert_eq!(ly["count"], "3 songs");
    assert_eq!(ly["indexed"], true);
    assert_eq!(ly["rows"], json!([[101, -1], [102, -1], [103, -1]]));
    assert_eq!(ly["search"], true);
    assert_eq!(ly["replace"], true);
    assert_eq!(ly["import"]["hidden"], true);
    assert!(brain_log(&log).contains(&"lyrics 3 8".to_string()), "{:?}", brain_log(&log));
    assert!(brain_log(&log).contains(&"church".to_string()));
    // by its name (180 ms after the last key)
    act(&mut c, Message::Lyrics(LyMsg::Search("اشتياق".into())));
    assert_eq!(tab(&c, "lyrics")["rows"].as_array().map(Vec::len), Some(3), "not before the timer");
    timers(&mut c);
    // (and a slide spelt close to it below: «مشيئتك»)
    assert_eq!(tab(&c, "lyrics")["rows"], json!([[101, -1], [102, 1]]));
    assert_eq!(tab(&c, "lyrics")["sum"], "1 with «اشتياق» in the name; 1 close to it below");
    // by its words: the slide with them
    act(&mut c, Message::Lyrics(LyMsg::Search("ليأت ملكوتك".into())));
    timers(&mut c);
    assert_eq!(tab(&c, "lyrics")["rows"], json!([[102, 1]]));
    assert_eq!(tab(&c, "lyrics")["sum"], "0 with «ليأت ملكوتك» in the name, 1 in the words");
    // spelt otherwise: close to it (the forgiving search)
    act(&mut c, Message::Lyrics(LyMsg::Search("حدرتك احيا".into())));
    timers(&mut c);
    let ly = tab(&c, "lyrics");
    assert_eq!(ly["rows"][0], json!([101, 1]), "{ly}");
    assert_eq!(ly["sum"], format!("No song has «حدرتك احيا» just as typed: {} close to it", ly["rows"].as_array().map(Vec::len).unwrap_or(0)));
    // chosen: its slides in the order sung (the chorus after each verse), the slide found marked
    act(&mut c, Message::Lyrics(LyMsg::Choose(0, 1)));
    assert_eq!(tab(&c, "lyrics")["sel"], json!({ "id": 101, "slides": 5, "found": 1 }));
    act(&mut c, Message::Lyrics(LyMsg::Slide(2)));
    let all = ["اشتياق قلبي أن أراك", "يا يسوع المسيح", "في حضرتك أحيا ×2", "هللويا هللويا", "لك المجد ×2", "أنت الراعي الصالح", "تقود خطواتي", "هللويا هللويا", "لك المجد ×2"];
    assert_eq!(
        last(&st, "/api/lyrics/show"),
        json!({ "id": 101, "title": "اشتياق قلبي", "slide": 2, "total": 5, "lines": ["هللويا هللويا", "لك المجد ×2"],
            "next": ["أنت الراعي الصالح", "تقود خطواتي"], "all": all, "tag": "القرار", "why": "operator", "look": { "lead": "ق", "chorus": true, "marks": [] } })
    );
    act(&mut c, Message::Lyrics(LyMsg::Start));
    let l = last(&st, "/api/lyrics/show");
    assert_eq!((l["slide"].clone(), l["tag"].clone(), l["why"].clone()), (json!(0), json!(""), json!("operator")));
    // the song on the screen: ← → move its slides, and so does the phone
    let up = |c: &mut Console, i: usize| event(c, "screen", json!({ "type": "lyrics", "song": { "id": 101, "title": "اشتياق قلبي", "slide": i, "total": 5, "lines": [] } }));
    up(&mut c, 2);
    key(&mut c, Key::Named(Named::ArrowRight));
    let l = last(&st, "/api/lyrics/show");
    assert_eq!((l["slide"].clone(), l["why"].clone()), (json!(3), json!("arrows")));
    key(&mut c, Key::Named(Named::ArrowUp));
    assert_eq!(last(&st, "/api/lyrics/show")["slide"], 1);
    act(&mut c, Message::Screen(ScreenMsg::LyNext));
    assert_eq!(last(&st, "/api/lyrics/show")["slide"], 3);
    event(&mut c, "remote", json!({ "action": "next" }));
    let l = last(&st, "/api/lyrics/show");
    assert_eq!((l["slide"].clone(), l["why"].clone()), (json!(3), json!("phone")));
    event(&mut c, "remote", json!({ "action": "slide", "index": 4 }));
    assert_eq!(last(&st, "/api/lyrics/show")["slide"], 4);
    event(&mut c, "remote", json!({ "action": "show-song", "id": 103 }));
    let l = last(&st, "/api/lyrics/show");
    assert_eq!((l["id"].clone(), l["slide"].clone(), l["total"].clone(), l["why"].clone()), (json!(103), json!(0), json!(2), json!("phone")));
    // at the end the arrow does nothing
    up(&mut c, 4);
    let n = st.posts("/api/lyrics/show").len();
    key(&mut c, Key::Named(Named::ArrowRight));
    assert_eq!(st.posts("/api/lyrics/show").len(), n);
    // Follow the song moved it on: → pressed as it moved is the same move, pressed again it moves
    up(&mut c, 2);
    if let Ok(mut q) = next.lock() {
        q.push(Act::Slide { song: 101, slide: 3, why: "song-clock".into() });
    }
    act(&mut c, Message::Live(LiveMsg::Sim("في حضرتك أحيا".into())));
    act(&mut c, Message::Live(LiveMsg::SimSend));
    let l = last(&st, "/api/lyrics/show");
    assert_eq!((l["slide"].clone(), l["why"].clone()), (json!(3), json!("song-clock")));
    up(&mut c, 3);
    let n = st.posts("/api/lyrics/show").len();
    key(&mut c, Key::Named(Named::ArrowRight));
    assert_eq!(st.posts("/api/lyrics/show").len(), n, "one move, not two");
    key(&mut c, Key::Named(Named::ArrowRight));
    assert_eq!(last(&st, "/api/lyrics/show")["slide"], 4);
    // See all the slides: Lyrics, that song
    act(&mut c, Message::Lyrics(LyMsg::Choose(1, -1)));
    act(&mut c, Message::Screen(ScreenMsg::LyAll));
    assert_eq!(p(&c)["view"], "Lyrics");
    assert_eq!(tab(&c, "lyrics")["sel"]["id"], 101);
    // a refused slide: the server's words in the banner
    let st2 = stand(router(|m, u, _| (m == "POST" && u == "/api/lyrics/show").then(|| Answer::Json(400, json!({ "error": "No song." })))));
    let mut c2 = console(&st2);
    act(&mut c2, Message::Lyrics(LyMsg::Choose(2, -1)));
    act(&mut c2, Message::Lyrics(LyMsg::Start));
    assert_eq!(c2.banner_text().as_deref(), Some("No song."));
}

#[test]
fn lyrics_no_database_and_adding_one() {
    let st = stand(router(|m, u, _| match (m, u) {
        ("GET", "/api/lyrics/status") => Some(Answer::Json(200, json!({ "have": false, "importing": false, "error": "file is not a database" }))),
        ("POST", "/api/lyrics/import") => Some(Answer::Json(200, json!({ "count": 2458, "source": "songs.db" }))),
        _ => None,
    }));
    let shell = Arc::new(TestShell::default());
    let db = scratch("songs.db");
    std::fs::write(&db, b"SQLite format 3\0 (a stand-in)").expect("written");
    if let Ok(mut x) = shell.song_db.lock() {
        *x = Some(db);
    }
    let mut c = console_with(&st, shell.clone(), Box::new(NoBrain));
    assert_eq!(st.gets("/api/lyrics").len(), 0);
    let ly = tab(&c, "lyrics");
    assert_eq!(ly["import"], json!({ "hidden": false, "note": "The song database could not be read: file is not a database", "button": true }));
    assert_eq!((ly["search"].clone(), ly["replace"].clone(), ly["count"].clone()), (json!(false), json!(false), json!("")));
    act(&mut c, Message::Lyrics(LyMsg::Import));
    assert_eq!(st.file_names(), vec![("/api/lyrics/import".to_string(), "songs.db".to_string())]);
    assert_eq!(st.posts("/api/lyrics/import").len(), 1);
    assert_eq!(c.banner_text().as_deref(), Some("Added the song database: 2,458 songs."));
    assert_eq!(tab(&c, "lyrics")["import"]["note"], "");
    // being made ready: said, and asked again every 2 seconds
    let st3 = stand(router(|m, u, _| (m == "GET" && u == "/api/lyrics/status").then(|| Answer::Json(200, json!({ "have": false, "importing": true })))));
    let mut c3 = console(&st3);
    assert_eq!(tab(&c3, "lyrics")["import"]["note"], "Getting the songs ready: a few seconds…");
    assert_eq!(tab(&c3, "lyrics")["import"]["button"], false);
    timers(&mut c3);
    assert_eq!(st3.gets("/api/lyrics/status").len(), 2);
    // the server's word that they are ready loads them again
    let st4 = stand(no_extra());
    let mut c4 = console(&st4);
    event(&mut c4, "lyrics", json!({ "count": 3 }));
    assert_eq!(st4.gets("/api/lyrics").len(), 2);
}

#[test]
fn videos_youtube_lists_database_and_tiles() {
    let st = stand(router(|m, u, b| {
        let path = u.split('?').next().unwrap_or("");
        match (m, path) {
            ("GET", "/api/youtube/search") => Some(Answer::Json(200, json!({ "videos": [
                { "id": "y1", "title": "ترنيمة اشتياق قلبي - كلمات", "channel": "Taraoke.j", "duration": "4:12", "lyrics": true },
                { "id": "y2", "title": "اشتياق قلبي - حفل", "channel": "فريق التسبيح", "duration": "6:30", "lyrics": false },
                { "id": "v1", "title": "ترنيمة أبانا الذي في السموات", "channel": "كنيسة الرجاء", "duration": "4:05" }
            ], "corrected": null }))),
            ("POST", "/api/videos/add") => Some(Answer::Json(200, json!({ "playlist": { "title": "ترانيم الميلاد", "count": 12, "partial": b.get("url").and_then(Value::as_str).is_some_and(|x| x.contains("channel")) } }))),
            ("POST", "/api/songs/add") => Some(Answer::Json(200, json!({ "source": { "title": "Taraoke.j", "count": 812 } }))),
            _ => None,
        }
    }));
    let shell = Arc::new(TestShell::default());
    let brain = TestBrain::default();
    let log = brain.log.clone();
    let mut c = console_with(&st, shell.clone(), Box::new(brain));
    assert_eq!(st.gets("/api/songs").len(), 1);
    assert!(brain_log(&log).contains(&"video_db".to_string()));
    event(&mut c, "videos", library_fixture());
    assert!(brain_log(&log).contains(&"playlists 2".to_string()));
    let v = tab(&c, "videos");
    assert_eq!((v["lists"].clone(), v["db"].clone(), v["sources"].clone(), v["scope"].clone()), (json!(2), json!(3), json!(1), json!("Yt")));
    // YouTube: searched when asked (Enter), the videos with the words and music first, ours not "outside"
    act(&mut c, Message::Frame(FrameMsg::View(View::Hymns)));
    act(&mut c, Message::Videos(VidMsg::Input("ترنيمة اشتياق".into())));
    assert_eq!(st.gets("/api/youtube/search").len(), 0);
    act(&mut c, Message::Videos(VidMsg::Go));
    assert_eq!(st.gets("/api/youtube/search"), vec![format!("/api/youtube/search?q={}", "%D8%AA%D8%B1%D9%86%D9%8A%D9%85%D8%A9%20%D8%A7%D8%B4%D8%AA%D9%8A%D8%A7%D9%82")]);
    let v = tab(&c, "videos");
    assert_eq!(v["head"], "2 with the words and music for “ترنيمة اشتياق”");
    assert_eq!(v["tiles"], json!(["y1+", "v1"]));
    assert!(v["thumbs"].as_u64().unwrap_or(0) >= 2, "{v}");
    act(&mut c, Message::Videos(VidMsg::Others));
    assert_eq!(tab(&c, "videos")["tiles"], json!(["y1+", "v1", "y2+"]));
    // a tile's buttons
    let y1 = Vid { id: "y1".into(), title: "ترنيمة اشتياق قلبي - كلمات".into(), ..Vid::default() };
    act(&mut c, Message::Videos(VidMsg::Play(y1.clone())));
    assert_eq!(last(&st, "/api/video"), json!({ "action": "play", "id": "y1", "title": "ترنيمة اشتياق قلبي - كلمات" }));
    assert!(shell.did().contains(&"display".to_string()), "the display opened to play it");
    act(&mut c, Message::Videos(VidMsg::Plan(y1.clone())));
    assert_eq!(last(&st, "/api/plan")["items"], json!([{ "kind": "video", "id": "y1", "title": "ترنيمة اشتياق قلبي - كلمات" }]));
    act(&mut c, Message::Videos(VidMsg::Add(y1.clone())));
    assert_eq!(last(&st, "/api/videos/add"), json!({ "url": "https://www.youtube.com/watch?v=y1" }));
    act(&mut c, Message::Videos(VidMsg::Open("y1".into())));
    assert!(shell.did().contains(&"external https://www.youtube.com/watch?v=y1".to_string()));
    // our playlists: as it is typed
    act(&mut c, Message::Videos(VidMsg::Scope(VidScope::Lists)));
    act(&mut c, Message::Videos(VidMsg::Input("".into())));
    assert_eq!(tab(&c, "videos")["head"], "All 2 in our playlists");
    act(&mut c, Message::Videos(VidMsg::Input("أبانا".into())));
    let v = tab(&c, "videos");
    assert_eq!((v["head"].clone(), v["tiles"].clone()), (json!("1 of the 2 in our playlists match “أبانا”"), json!(["v1"])));
    // the video database: its titles, as typed
    act(&mut c, Message::Videos(VidMsg::Scope(VidScope::Db)));
    act(&mut c, Message::Videos(VidMsg::Input("".into())));
    assert_eq!(tab(&c, "videos")["tiles"], json!([]));
    act(&mut c, Message::Videos(VidMsg::Word("ترنيمه")));
    assert_eq!(tab(&c, "videos")["input"], "ترنيمه ");
    act(&mut c, Message::Videos(VidMsg::Input("ربي يسوع".into())));
    let v = tab(&c, "videos");
    assert!(v["tiles"].as_array().is_some_and(|t| t.contains(&json!("tk2+"))), "{v}");
    // Playlists and channels: a list added to our playlists and to the video database, read again, taken out
    act(&mut c, Message::Videos(VidMsg::Lists));
    act(&mut c, Message::Videos(VidMsg::AddDb));
    assert_eq!(c.banner_text().as_deref(), Some("Paste the link of a YouTube playlist or channel first."));
    act(&mut c, Message::Videos(VidMsg::Url("https://www.youtube.com/playlist?list=PL2".into())));
    act(&mut c, Message::Videos(VidMsg::AddList));
    assert_eq!(last(&st, "/api/videos/add"), json!({ "url": "https://www.youtube.com/playlist?list=PL2" }));
    assert_eq!(c.banner_text().as_deref(), Some("Added “ترانيم الميلاد”: 12 videos."));
    act(&mut c, Message::Videos(VidMsg::Url("https://www.youtube.com/@taraokej".into())));
    act(&mut c, Message::Videos(VidMsg::AddDb));
    assert_eq!(last(&st, "/api/songs/add"), json!({ "url": "https://www.youtube.com/@taraokej" }));
    assert_eq!(c.banner_text().as_deref(), Some("Added “Taraoke.j” to the video database: 812 videos."));
    act(&mut c, Message::Videos(VidMsg::Refresh("p1".into())));
    assert_eq!(st.posts("/api/videos/refresh"), vec![json!({})]);
    act(&mut c, Message::Videos(VidMsg::Remove("p1".into(), "ترانيم الأحد".into())));
    assert_eq!(p(&c)["confirm"], "Remove the playlist “ترانيم الأحد”?");
    act(&mut c, Message::Frame(FrameMsg::Confirm(true)));
    assert_eq!(st.posts("/api/videos/remove"), vec![json!({ "id": "p1" })]);
    act(&mut c, Message::Videos(VidMsg::DbRefresh("s1".into())));
    assert_eq!(st.posts("/api/songs/refresh"), vec![json!({ "id": "s1" })]);
    act(&mut c, Message::Videos(VidMsg::DbRemove("s1".into(), "Taraoke.j".into())));
    act(&mut c, Message::Frame(FrameMsg::Confirm(true)));
    assert_eq!(st.posts("/api/songs/remove"), vec![json!({ "id": "s1" })]);
    act(&mut c, Message::Videos(VidMsg::Detect(false)));
    assert_eq!(last(&st, "/api/settings"), json!({ "videoDetect": false }));
    // the 'songs' event loads the database again
    event(&mut c, "songs", json!({}));
    assert_eq!(st.gets("/api/songs").len(), 2);
    // Lyrics → YouTube: كلمه ولحن opens Videos with that search
    act(&mut c, Message::Lyrics(LyMsg::Choose(0, -1)));
    act(&mut c, Message::Lyrics(LyMsg::Youtube));
    assert_eq!(p(&c)["view"], "Hymns");
    assert_eq!(tab(&c, "videos")["input"], "اشتياق قلبي كلمه ولحن");
    assert_eq!(tab(&c, "videos")["scope"], "Yt");
    assert_eq!(st.gets("/api/youtube/search").len(), 2);
    // a hymn asked for on the phone by its title: the video database's (findSongs)
    event(&mut c, "voice-command", json!({ "id": "c1", "text": "ربي يسوع" }));
    let r = last(&st, "/api/remote/voice-result");
    assert_eq!(r["message"], "Found in the video database: press ▶ to play it.", "{r}");
    assert_eq!(r["songs"][0]["id"], "tk2");
    assert_eq!(last(&st, "/api/hymn")["how"], "phone");
    // a title of our playlists heard: "Just mentioned"
    let _ = Modifiers::default();
}

#[test]
fn images_pick_frame_crop_add_delete() {
    let st = stand(router(|m, u, _| {
        let path = u.split('?').next().unwrap_or("");
        match (m, path) {
            ("GET", "/api/images") => Some(Answer::Json(200, json!({ "images": [{ "name": "cross.jpg" }, { "name": "verse.png" }] }))),
            ("GET", "/images/verse.png") => Some(Answer::Bytes(png(1600, 900, 7))),
            ("GET", p) if p.starts_with("/images/") => Some(Answer::Bytes(png(600, 800, 99))),
            ("GET", "/api/links") => Some(Answer::Json(200, json!({ "links": [{ "kind": "viewer", "url": "http://192.168.1.20:5050/viewer", "web": false }] }))),
            ("POST", "/api/images") => Some(Answer::Json(200, json!({ "name": "added.png" }))),
            _ => None,
        }
    }));
    let shell = Arc::new(TestShell::default());
    let mut c = console_with(&st, shell.clone(), Box::new(NoBrain));
    assert_eq!(tab(&c, "images")["count"], 2);
    assert_eq!(tab(&c, "images")["thumbs"], 0, "(not made before the tab is opened)");
    // the tab: the viewer's QR code among the pictures, and the page that adds pictures, its link opened
    act(&mut c, Message::Frame(FrameMsg::View(View::Images)));
    assert_eq!(st.posts("/api/pictures/link"), vec![json!({ "action": "open" })]);
    let i = tab(&c, "images");
    assert_eq!((i["phone"].clone(), i["links"].clone(), i["thumbs"].clone()), (json!("https://quiet-river.trycloudflare.com/add#abc"), json!(1), json!(2)));
    act(&mut c, Message::Images(ImgMsg::LinkShow("viewer".into())));
    assert_eq!(last(&st, "/api/links/show"), json!({ "kind": "viewer" }));
    // a picture pressed goes up whole, and is chosen
    act(&mut c, Message::Images(ImgMsg::Pick("verse.png".into())));
    assert_eq!(last(&st, "/api/image"), json!({ "name": "verse.png", "zoom": 1.0, "x": 0.5, "y": 0.5 }));
    assert_eq!(tab(&c, "images")["loaded"], json!([1600, 900]));
    // up on the screen: the frame is followed (zoomed, dragged)
    event(&mut c, "screen", json!({ "type": "image", "image": { "name": "verse.png", "zoom": 1, "x": 0.5, "y": 0.5 } }));
    act(&mut c, Message::Images(ImgMsg::Zoom(250.0)));
    assert_eq!(last(&st, "/api/image"), json!({ "name": "verse.png", "zoom": 2.5, "x": 0.5, "y": 0.5, "moved": true }));
    let n = st.posts("/api/image").len();
    act(&mut c, Message::Images(ImgMsg::Zoom(260.0)));
    assert_eq!(st.posts("/api/image").len(), n, "a few times a second at most");
    act(&mut c, Message::Images(ImgMsg::Zoom(250.0)));
    act(&mut c, Message::Images(ImgMsg::ZoomDone));
    assert_eq!(last(&st, "/api/image")["zoom"], 2.5);
    act(&mut c, Message::Images(ImgMsg::DragStart(100.0, 100.0)));
    act(&mut c, Message::Images(ImgMsg::DragEnd));
    act(&mut c, Message::Images(ImgMsg::DragStart(100.0, 100.0)));
    act(&mut c, Message::Images(ImgMsg::Drag(150.0, 100.0, 0.5)));
    act(&mut c, Message::Images(ImgMsg::DragEnd));
    assert_eq!(last(&st, "/api/image"), json!({ "name": "verse.png", "zoom": 2.5, "x": 0.5625, "y": 0.5, "moved": true }));
    // past the edge: kept where the picture still fills the screen (640 of 1600 shows: 0.8 at most)
    act(&mut c, Message::Images(ImgMsg::DragStart(0.0, 0.0)));
    act(&mut c, Message::Images(ImgMsg::Drag(900.0, 0.0, 0.5)));
    act(&mut c, Message::Images(ImgMsg::DragEnd));
    assert_eq!(last(&st, "/api/image")["x"], 0.8);
    act(&mut c, Message::Images(ImgMsg::Whole));
    assert_eq!(last(&st, "/api/image"), json!({ "name": "verse.png", "zoom": 1.0, "x": 0.5, "y": 0.5, "moved": true }));
    act(&mut c, Message::Images(ImgMsg::Part));
    assert_eq!(last(&st, "/api/image")["zoom"], 2.0);
    act(&mut c, Message::Images(ImgMsg::Show));
    assert_eq!(last(&st, "/api/image"), json!({ "name": "verse.png", "zoom": 2.0, "x": 0.5, "y": 0.5 }));
    // the keys and the controls under the preview act on the picture on the screen
    event(&mut c, "screen", json!({ "type": "image", "image": { "name": "verse.png", "zoom": 2, "x": 0.5, "y": 0.5 } }));
    key(&mut c, Key::Character("+".into()));
    assert_eq!(last(&st, "/api/image")["zoom"], 2.5);
    key(&mut c, Key::Named(Named::ArrowRight));
    assert_eq!(last(&st, "/api/image")["x"], 0.56);
    act(&mut c, Message::Screen(ScreenMsg::ImgAll));
    assert_eq!(last(&st, "/api/image"), json!({ "name": "verse.png", "zoom": 1.0, "x": 0.5, "y": 0.5, "moved": true }));
    // Crop: the part in the frame, a new picture of its own
    act(&mut c, Message::Images(ImgMsg::Zoom(300.0)));
    let gets = st.gets("/api/images").len();
    act(&mut c, Message::Images(ImgMsg::Crop));
    assert!(st.file_names().contains(&("/api/images".to_string(), "verse (crop).png".to_string())), "{:?}", st.file_names());
    assert_eq!(c.banner_text().as_deref(), Some("The part is saved as a new picture: “added.png”"));
    assert_eq!(tab(&c, "images")["fresh"], "added.png");
    assert_eq!(st.gets("/api/images").len(), gets + 1);
    // delete, after asking
    act(&mut c, Message::Images(ImgMsg::Delete("verse.png".into())));
    assert_eq!(p(&c)["confirm"], "Delete “verse.png” from the pictures on this PC?\n\nIt is on the screen now and will be taken off.");
    act(&mut c, Message::Frame(FrameMsg::Confirm(true)));
    assert_eq!(st.posts("/api/images/remove"), vec![json!({ "name": "verse.png" })]);
    // added: chosen files (pictures only), pasted
    let pic = scratch("church.png");
    std::fs::write(&pic, png(40, 30, 3)).expect("written");
    let txt = scratch("notes.txt");
    std::fs::write(&txt, "x").expect("written");
    act(&mut c, Message::Images(ImgMsg::Files(vec![txt.clone()])));
    assert_eq!(c.banner_text().as_deref(), Some("Only pictures can be added here: PNG, JPG, GIF, WebP or BMP."));
    if let Ok(mut x) = shell.images.lock() {
        *x = vec![pic, txt];
    }
    act(&mut c, Message::Images(ImgMsg::Upload));
    assert!(st.file_names().contains(&("/api/images".to_string(), "church.png".to_string())));
    assert_eq!(tab(&c, "images")["sel"], "added.png");
    if let Ok(mut x) = shell.clipboard.lock() {
        *x = Some(("image.png".into(), png(20, 20, 1)));
    }
    act(&mut c, Message::Key(Key::Character("v".into()), Modifiers::CTRL, false));
    let names = st.file_names();
    let pasted = names.last().map(|x| x.1.clone()).unwrap_or_default();
    assert!(pasted.starts_with("Pasted ") && pasted.ends_with(".png") && pasted.contains('.'), "{pasted}");
}

/// 24 Dec 2026, the user: "the main screen does not show it until I let go. I want the main screen to also show as I move
/// it live": the program's own display is told with every move, the server a few times a second.
#[test]
fn a_picture_moved_by_a_hand_is_followed() {
    let st = stand(router(|m, u, _| match (m, u) {
        ("GET", "/api/images") => Some(Answer::Json(200, json!({ "images": [{ "name": "verse.png" }, { "name": "b.png" }] }))),
        ("GET", p) if p.starts_with("/images/") => Some(Answer::Bytes(png(1600, 900, 7))),
        _ => None,
    }));
    let mut c = console(&st);
    act(&mut c, Message::Frame(FrameMsg::View(View::Images)));
    act(&mut c, Message::Images(ImgMsg::Pick("verse.png".into())));
    act(&mut c, Message::Images(ImgMsg::Part));
    assert_eq!(c.take_framing(), None, "not on the screen");
    event(&mut c, "screen", json!({ "type": "image", "image": { "name": "verse.png", "zoom": 2, "x": 0.5, "y": 0.5 } }));
    act(&mut c, Message::Images(ImgMsg::DragStart(100.0, 100.0)));
    let n = st.posts("/api/image").len();
    for i in 1..=20 {
        act(&mut c, Message::Images(ImgMsg::Drag(100.0 + i as f32, 100.0, 0.5)));
        let f = c.take_framing().expect("told at once");
        assert!((f.x - (0.5 + i as f64 * 2.0 / 1600.0)).abs() < 1e-6 && (f.zoom, f.y, f.turn, f.held) == (2.0, 0.5, 0, true), "{f:?}");
    }
    let told = st.posts("/api/image").len() - n;
    assert!((1..20).contains(&told), "the server {told} times");
    act(&mut c, Message::Images(ImgMsg::DragEnd));
    assert!(c.take_framing().is_some_and(|f| !f.held));
    assert_eq!(last(&st, "/api/image")["x"], json!(0.525));
    // what the server says of it is a step behind meanwhile: the frame stays where the hand put it
    event(&mut c, "screen", json!({ "type": "image", "image": { "name": "verse.png", "zoom": 2, "x": 0.51, "y": 0.5 } }));
    assert_eq!(tab(&c, "images")["frame"], json!([2.0, 0.525, 0.5]));
    // a button: it glides there
    act(&mut c, Message::Images(ImgMsg::ZoomIn));
    assert!(c.take_framing().is_some_and(|f| !f.held && f.zoom == 2.5));
    // another picture chosen: the one on the screen is left alone
    act(&mut c, Message::Images(ImgMsg::Pick("b.png".into())));
    act(&mut c, Message::Images(ImgMsg::Zoom(300.0)));
    assert_eq!(c.take_framing(), None);
}

/// A verse that comes up by itself while the picture on the screen is being moved stays there: the frame that was still to be
/// sent is not (24 Dec 2026: the picture came back over it within a tenth of a second).
#[test]
fn a_verse_over_a_moved_picture_stays() {
    let st = stand(router(|m, u, _| match (m, u) {
        ("GET", "/api/images") => Some(Answer::Json(200, json!({ "images": [{ "name": "verse.png" }] }))),
        ("GET", p) if p.starts_with("/images/") => Some(Answer::Bytes(png(1600, 900, 7))),
        _ => None,
    }));
    let mut c = console(&st);
    act(&mut c, Message::Frame(FrameMsg::View(View::Images)));
    act(&mut c, Message::Images(ImgMsg::Pick("verse.png".into())));
    event(&mut c, "screen", json!({ "type": "image", "image": { "name": "verse.png", "zoom": 1, "x": 0.5, "y": 0.5 } }));
    act(&mut c, Message::Images(ImgMsg::Zoom(210.0)));
    let n = st.posts("/api/image").len();
    act(&mut c, Message::Images(ImgMsg::Zoom(220.0)));
    assert_eq!(st.posts("/api/image").len(), n, "its frame waits a tenth of a second");
    event(&mut c, "screen", json!({ "type": "show", "ref": { "book": 43, "chapter": 3, "verse": 16 }, "labelEn": "John 3:16" }));
    act(&mut c, Message::Images(ImgMsg::Zoom(230.0)));
    act(&mut c, Message::Tick(std::time::Instant::now() + std::time::Duration::from_millis(200)));
    act(&mut c, Message::Images(ImgMsg::ZoomDone));
    assert_eq!(st.posts("/api/image").len(), n, "the verse is on the screen now");
    // (one that was on its way already: the server is told what it is, and leaves the verse)
    assert_eq!(st.posts("/api/image")[n - 1]["moved"], json!(true));
}

/// The frames go to the server one after the other: the last one is the one it is left with, however slow it answers.
#[test]
fn the_last_frame_is_the_one_that_stays() {
    use iced::futures::StreamExt;
    let st = stand(router(|m, u, _| match (m, u) {
        ("GET", "/api/images") => Some(Answer::Json(200, json!({ "images": [{ "name": "verse.png" }] }))),
        ("GET", p) if p.starts_with("/images/") => Some(Answer::Bytes(png(1600, 900, 7))),
        _ => None,
    }));
    let mut c = console(&st);
    act(&mut c, Message::Frame(FrameMsg::View(View::Images)));
    act(&mut c, Message::Images(ImgMsg::Pick("verse.png".into())));
    event(&mut c, "screen", json!({ "type": "image", "image": { "name": "verse.png", "zoom": 2, "x": 0.5, "y": 0.5 } }));
    act(&mut c, Message::Images(ImgMsg::Zoom(200.0)));
    act(&mut c, Message::Images(ImgMsg::ZoomDone));
    let n = st.posts("/api/image").len();
    // (each step's request left on its way: its answer has not come back yet)
    let mut away = Vec::new();
    for z in [210.0, 220.0, 230.0] {
        std::thread::sleep(std::time::Duration::from_millis(110));
        away.push(c.update(Message::Images(ImgMsg::Zoom(z))));
    }
    away.push(c.update(Message::Images(ImgMsg::ZoomDone)));
    let answers: Vec<Message> = away.into_iter().filter_map(iced_runtime::task::into_stream).flat_map(|s| {
        iced::futures::executor::block_on(s.filter_map(|a| async move { if let iced_runtime::Action::Output(m) = a { Some(m) } else { None } }).collect::<Vec<_>>())
    }).collect();
    assert_eq!(st.posts("/api/image").len(), n + 1, "one on its way at a time");
    answers.into_iter().for_each(|m| act(&mut c, m));
    let zooms: Vec<Value> = st.posts("/api/image")[n..].iter().map(|p| p["zoom"].clone()).collect();
    assert_eq!(zooms, [json!(2.1), json!(2.3)]);
}

/// Rotate (24 Dec 2026): the picture, its tile, the part that shows, Crop, and the picture on the screen.
#[test]
fn a_picture_is_turned() {
    let st = stand(router(|m, u, _| match (m, u) {
        ("GET", "/api/images") => Some(Answer::Json(200, json!({ "images": [{ "name": "a.png" }, { "name": "side.png", "turn": 3 }] }))),
        ("GET", "/images/a.png") => Some(Answer::Bytes(png(1600, 900, 7))),
        ("GET", p) if p.starts_with("/images/") => Some(Answer::Bytes(png(600, 800, 99))),
        ("POST", "/api/images") => Some(Answer::Json(200, json!({ "name": "part.png" }))),
        _ => None,
    }));
    let mut c = console(&st);
    act(&mut c, Message::Frame(FrameMsg::View(View::Images)));
    assert_eq!(tab(&c, "images")["turns"], json!({ "side.png": 3 }));
    act(&mut c, Message::Images(ImgMsg::Turn)); // (none chosen: nothing)
    act(&mut c, Message::Images(ImgMsg::Pick("side.png".into())));
    let i = tab(&c, "images");
    assert_eq!((i["loaded"].clone(), i["turn"].clone()), (json!([800, 600]), json!(3)));
    act(&mut c, Message::Images(ImgMsg::Pick("a.png".into())));
    event(&mut c, "screen", json!({ "type": "image", "image": { "name": "a.png", "zoom": 1, "x": 0.5, "y": 0.5 } }));
    act(&mut c, Message::Images(ImgMsg::Zoom(200.0)));
    act(&mut c, Message::Images(ImgMsg::DragStart(0.0, 0.0)));
    act(&mut c, Message::Images(ImgMsg::Drag(80.0, -45.0, 0.5))); // (160 of 1600 to the right, 90 of 900 up)
    act(&mut c, Message::Images(ImgMsg::DragEnd));
    assert_eq!(tab(&c, "images")["frame"], json!([2.0, 0.6, 0.4]));
    // a quarter to the right: what was at 0.6 across and 0.4 down is at 0.6 across (1 - 0.4) and 0.6 down
    act(&mut c, Message::Images(ImgMsg::Turn));
    let i = tab(&c, "images");
    assert_eq!((i["loaded"].clone(), i["turn"].clone(), i["turns"].clone()), (json!([900, 1600]), json!(1), json!({ "a.png": 1, "side.png": 3 })));
    // (the 900 across all show at this zoom: the middle)
    assert_eq!(last(&st, "/api/images/turn"), json!({ "name": "a.png", "turn": 1, "zoom": 2.0, "x": 0.5, "y": 0.6 }));
    let f = c.take_framing().expect("on the screen at once");
    assert_eq!((f.turn, f.zoom, f.x, f.y), (1, 2.0, 0.5, 0.6));
    // Crop takes the part that is seen, turned: 900 across, 800 down (half of its 1600)
    act(&mut c, Message::Images(ImgMsg::Crop));
    let part = st.bodies("/api/images").pop().expect("sent");
    let part = image::load_from_memory(&part).expect("a picture");
    assert_eq!((part.width(), part.height()), (900, 800));
    // three more: as it was
    for t in [2, 3, 0] {
        act(&mut c, Message::Images(ImgMsg::Turn));
        assert_eq!(last(&st, "/api/images/turn")["turn"], json!(t));
    }
    assert_eq!(tab(&c, "images")["loaded"], json!([1600, 900]));
    // turned in another window: followed, and not sent back
    let n = st.posts("/api/images/turn").len();
    std::thread::sleep(std::time::Duration::from_millis(650));
    event(&mut c, "images", json!({ "images": [{ "name": "a.png", "turn": 1 }, { "name": "side.png" }] }));
    let i = tab(&c, "images");
    assert_eq!((i["loaded"].clone(), i["turns"].clone()), (json!([900, 1600]), json!({ "a.png": 1 })));
    assert_eq!(st.posts("/api/images/turn").len(), n);
}

/// The QR code beside the drop zone: the temporary tunnel's once it is open, the church network's when there is none.
#[test]
fn the_link_that_adds_pictures() {
    let now = Arc::new(std::sync::Mutex::new(json!({ "state": "starting", "message": "", "url": "", "lan": "http://192.168.1.20:5050/add" })));
    let n2 = now.clone();
    let st = stand(router(move |_, u, _| (u == "/api/pictures/link").then(|| Answer::Json(200, n2.lock().map(|v| v.clone()).unwrap_or_default()))));
    let mut c = console(&st);
    let code = |c: &Console| tab(c, "images")["phone"].clone();
    let is = |s: &str, url: &str, lan: &str| if let Ok(mut n) = now.lock() { *n = json!({ "state": s, "message": "", "url": url, "lan": lan }) };
    assert_eq!(st.posts("/api/pictures/link").len(), 0, "not before the tab is opened");
    act(&mut c, Message::Frame(FrameMsg::View(View::Images)));
    assert_eq!((code(&c), st.posts("/api/pictures/link").len()), (json!(""), 1));
    // Cloudflare takes its time: the one for this network until then
    if let Ok(mut n) = now.lock() {
        n["message"] = json!("Cloudflare is slow to open new links right now. It can take some minutes. The code comes by itself.");
    }
    event(&mut c, "tunnel", json!({ "state": "starting", "message": "" }));
    assert_eq!(code(&c), json!("http://192.168.1.20:5050/add"));
    // it opened: told by the server's event, asked for without opening it again
    is("on", "https://quiet-river.trycloudflare.com/add#abc", "http://192.168.1.20:5050/add");
    event(&mut c, "tunnel", json!({ "state": "on", "message": "" }));
    assert_eq!((code(&c), st.posts("/api/pictures/link").len()), (json!("https://quiet-river.trycloudflare.com/add#abc"), 1));
    // no internet: the one for this network, and "Try again"
    is("error", "", "http://192.168.1.20:5050/add");
    event(&mut c, "tunnel", json!({ "state": "error", "message": "x" }));
    assert_eq!(code(&c), json!("http://192.168.1.20:5050/add"));
    act(&mut c, Message::Images(ImgMsg::PhoneAgain));
    assert_eq!(st.posts("/api/pictures/link").len(), 2);
    is("error", "", "");
    event(&mut c, "tunnel", json!({ "state": "error", "message": "x" }));
    assert_eq!(code(&c), json!(""));
}

#[test]
fn image_helpers_as_the_page() {
    use aca_console::images_math::*;
    assert_eq!(img_region(1.0, 1600.0, 900.0), (1600.0, 900.0));
    assert_eq!(img_region(2.5, 1600.0, 900.0), (640.0, 360.0));
    // a tall picture: its width shows whole at zoom 1, its height in part
    assert_eq!(fit_framing((1.0, 0.1, 0.9), 600.0, 800.0), (1.0, 0.5, 0.5));
    assert_eq!(fit_framing((9.0, 0.0, 1.0), 1600.0, 900.0).0, 6.0);
    assert_eq!(crop_name("verse.png", false), "verse (crop).png");
    assert_eq!(crop_name("verse (crop).jpg", true), "verse (crop).jpg");
    assert_eq!(crop_name("a.b (crop) (2).jpeg", true), "a.b (crop).jpg");
    assert_eq!(crop_name("noext", false), "noext (crop).png");
}

#[test]
fn history_days_rows_and_putting_back() {
    let st = stand(router(|m, u, _| history_router(m, u.split('?').next().unwrap_or(""))));
    let shell = Arc::new(TestShell::default());
    let mut c = console_with(&st, shell.clone(), Box::new(NoBrain));
    act(&mut c, Message::Frame(FrameMsg::View(View::History)));
    assert_eq!(st.gets("/api/history/day"), vec!["/api/history/day?d=2026-12-21".to_string()]);
    let h = tab(&c, "history");
    assert_eq!(h["days"], json!(["Mon, Dec 21, 2026 · 0 shown", "Sun, Dec 20, 2026 · 3 shown"]));
    assert_eq!(
        h["items"],
        json!([
            "Viewer: follow along on a phone | QR code on the screen",
            "Message: أهلاً بكم | نرحب بكم في كنيسة الرجاء",
            "cross.jpg | Picture · operator",
            "يوحنا ٣: ١٦ | John 3:16 · operator: a card · 2 times",
            "ترنيمة أبانا الذي في السموات | Hymn · by itself: its title was said",
            "اشتياق قلبي | Song · operator: next / previous · 2 times"
        ])
    );
    assert_eq!(h["runs"][0], "يوحنا ٣: ١٦ | John 3:16 · by itself: reference heard");
    assert_eq!(h["runs"][1], "اشتياق قلبي | Song · slides 1 to 2 · operator");
    assert_eq!(h["runs"][3], "— screen cleared | operator");
    assert_eq!((h["runs"].as_array().map(Vec::len), h["heard"].clone()), (Some(8), json!(2)));
    // a click puts it back
    let rows = history_rows()["rows"].as_array().cloned().unwrap_or_default();
    let row = |i: usize| Message::History(HistMsg::Row(rows[i].clone()));
    act(&mut c, row(1));
    let s0 = last(&st, "/api/show");
    assert_eq!((s0["ref"]["verse"].clone(), s0["why"].clone()), (json!(16), json!("history")));
    act(&mut c, row(3));
    let l = last(&st, "/api/lyrics/show");
    assert_eq!((l["id"].clone(), l["slide"].clone(), l["why"].clone()), (json!(101), json!(0), json!("history")));
    act(&mut c, row(4));
    assert_eq!(last(&st, "/api/video"), json!({ "action": "play", "id": "v1", "title": "ترنيمة أبانا الذي في السموات" }));
    act(&mut c, row(7));
    assert_eq!(last(&st, "/api/image"), json!({ "name": "cross.jpg", "zoom": 1.0, "x": 0.5, "y": 0.5 }));
    act(&mut c, row(8));
    assert_eq!(last(&st, "/api/message"), json!({ "title": "أهلاً بكم", "text": "نرحب بكم في كنيسة الرجاء" }));
    act(&mut c, row(9));
    assert_eq!(last(&st, "/api/links/show"), json!({ "kind": "viewer" }));
    // another day; Save as text…; Open folder
    let d = tab(&c, "history");
    let _ = d;
    act(&mut c, Message::History(HistMsg::Day(DayOpt { day: "2026-12-20".into(), label: String::new() })));
    assert_eq!(st.gets("/api/history/day").last().cloned().unwrap_or_default(), "/api/history/day?d=2026-12-20");
    assert_eq!(tab(&c, "history")["day"], "2026-12-20");
    act(&mut c, Message::History(HistMsg::Export));
    assert_eq!(st.gets("/api/history/export").last().cloned().unwrap_or_default(), "/api/history/export?d=2026-12-20");
    assert!(shell.did().iter().any(|x| x.starts_with("saved Arabic Church Assistant 2026-12-20.txt ")), "{:?}", shell.did());
    act(&mut c, Message::History(HistMsg::Folder));
    assert!(shell.did().contains(&"folder history".to_string()));
    // today open: kept up to date as things go up
    act(&mut c, Message::History(HistMsg::Day(DayOpt { day: "2026-12-21".into(), label: String::new() })));
    let n = st.gets("/api/history").len();
    event(&mut c, "screen", json!({ "type": "show", "ref": { "book": 43, "chapter": 3, "verse": 17 }, "label": "يوحنا ٣: ١٧", "labelEn": "John 3:17" }));
    timers(&mut c);
    assert_eq!(st.gets("/api/history").len(), n + 1);
}

#[test]
fn top_search_references_songs_videos_youtube() {
    let st = stand(router(|m, u, _| {
        let path = u.split('?').next().unwrap_or("");
        match (m, path) {
            ("GET", "/api/youtube/search") => Some(Answer::Json(200, json!({ "videos": [
                { "id": "y1", "title": "اشتياق قلبي | كلمه ولحن", "channel": "Taraoke.j", "duration": "4:12", "lyrics": true },
                { "id": "y2", "title": "اشتياق قلبي - حفل", "channel": "فريق التسبيح", "lyrics": false }
            ], "corrected": null }))),
            _ => None,
        }
    }));
    let mut c = console(&st);
    event(&mut c, "videos", library_fixture());
    // a reference: its verse, Enter shows it (a card too); no YouTube for it
    act(&mut c, Message::Search(GsMsg::Input("يوحنا ٣ ١٦".into())));
    assert_eq!(tab(&c, "search")["open"], false, "not before the timer");
    timers(&mut c);
    let s = tab(&c, "search");
    assert_eq!(s["open"], true);
    assert_eq!(s["left"][0], "# BIBLE | Enter shows it");
    assert!(s["left"][1].as_str().unwrap_or("").starts_with("يوحنا ٣: ١٦ · John 3:16 | "), "{s}");
    assert_eq!((s["right"].clone(), s["counts"].clone()), (json!(["(No video matches that.)"]), json!("a verse")));
    act(&mut c, Message::Search(GsMsg::Enter));
    let l = last(&st, "/api/show");
    assert_eq!((l["ref"]["verse"].clone(), l["why"].clone()), (json!(16), json!("search")));
    assert_eq!(p(&c)["cards"][0]["labelEn"], "John 3:16");
    assert_eq!(tab(&c, "search")["open"], false);
    // a chapter: opened in the Bible view
    act(&mut c, Message::Search(GsMsg::Input("John 3".into())));
    timers(&mut c);
    assert_eq!(tab(&c, "search")["left"][1], "يوحنا ٣ · John 3 | Open the chapter in the Bible view | Open");
    act(&mut c, Message::Search(GsMsg::Enter));
    assert_eq!(p(&c)["view"], "Bible");
    assert_eq!((p(&c)["picker"]["book"].clone(), p(&c)["picker"]["chapter"].clone()), (json!(43), json!(3)));
    // a song's name: its words, our videos, and YouTube a moment later with «كلمه ولحن»
    act(&mut c, Message::Search(GsMsg::Input("اشتياق".into())));
    act(&mut c, Message::Tick(std::time::Instant::now() + std::time::Duration::from_millis(200)));
    let s = tab(&c, "search");
    assert_eq!(s["left"][0], "# SONG LYRICS | Enter shows the words");
    assert_eq!(s["left"][1], "اشتياق قلبي | اشتياق قلبي أن أراك · يا يسوع المسيح | Show the words");
    assert!(s["right"].as_array().is_some_and(|r| r.contains(&json!("# YOUTUBE | searched as «اشتياق كلمه ولحن»")) && r.contains(&json!("(Looking on YouTube…)"))), "{s}");
    assert!(s["right"].as_array().is_some_and(|r| r.iter().any(|x| x.as_str().is_some_and(|x| x.starts_with("ترنيمة اشتياق قلبي - كلمات | Video database | Play")))), "{s}");
    assert_eq!(st.gets("/api/youtube/search").len(), 0);
    timers(&mut c);
    assert_eq!(st.gets("/api/youtube/search"), vec![format!("/api/youtube/search?q={}", aca_console_enc("اشتياق كلمه ولحن"))]);
    let s = tab(&c, "search");
    let right: Vec<String> = s["right"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    assert!(right.contains(&"اشتياق قلبي | كلمه ولحن | Taraoke.j · 4:12 | Play".to_string()), "{right:?}");
    assert!(!right.iter().any(|x| x.contains("حفل")), "a singer's own recording is not offered here");
    assert!(right.last().is_some_and(|x| x.starts_with("More on YouTube | All the results for «اشتياق كلمه ولحن», in the Videos view | Open")));
    // ↓ and Enter: the second row (the song spelt close to it, from the slide with the words: This slide)
    act(&mut c, Message::Search(GsMsg::Move(1)));
    assert_eq!(tab(&c, "search")["pos"], 1);
    let second = tab(&c, "search")["left"][2].as_str().unwrap_or("").to_string();
    assert!(second.ends_with("| Show the words + This slide"), "{second}");
    act(&mut c, Message::Search(GsMsg::Go(1, true)));
    assert_eq!(p(&c)["view"], "Lyrics");
    let l = last(&st, "/api/lyrics/show");
    assert_eq!((l["id"].clone(), l["slide"].clone(), l["why"].clone()), (json!(102), json!(1), json!("search")));
    // More on YouTube: the Videos view, searched
    act(&mut c, Message::Search(GsMsg::Input("اشتياق".into())));
    timers(&mut c);
    timers(&mut c);
    let s = tab(&c, "search");
    let is_row = |x: &Value| x.as_str().is_some_and(|x| !x.starts_with('#') && !x.starts_with('('));
    let rows = ["left", "right"].iter().map(|k| s[*k].as_array().map(|a| a.iter().filter(|x| is_row(x)).count()).unwrap_or(0)).sum::<usize>();
    act(&mut c, Message::Search(GsMsg::Go(rows - 1, false)));
    assert_eq!(p(&c)["view"], "Hymns");
    assert_eq!(tab(&c, "videos")["input"], "اشتياق كلمه ولحن");
    // Esc closes it; Ctrl+K opens it again with what it had
    act(&mut c, Message::Search(GsMsg::Input("ربي".into())));
    timers(&mut c);
    assert_eq!(tab(&c, "search")["open"], true);
    key(&mut c, Key::Named(Named::Escape));
    assert_eq!(tab(&c, "search")["open"], false);
    assert_eq!(st.posts("/api/clear").len(), 0, "Esc closed the list and did not clear the screen");
    act(&mut c, Message::Key(Key::Character("k".into()), Modifiers::CTRL, false));
    assert_eq!(tab(&c, "search")["open"], true);
}

/// encodeURIComponent, as the console sends it
fn aca_console_enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[test]
fn cards_of_the_automatic_part() {
    let st = stand(no_extra());
    let brain = TestBrain::default();
    let next = brain.next.clone();
    let shell = Arc::new(TestShell::default());
    let mut c = console_with(&st, shell.clone(), Box::new(brain));
    event(&mut c, "videos", library_fixture());
    let hear = |c: &mut Console, acts: Vec<Act>| {
        if let Ok(mut q) = next.lock() {
            q.extend(acts);
        }
        act(c, Message::Live(LiveMsg::Sim("ترنيمة".into())));
        act(c, Message::Live(LiveMsg::SimSend));
    };
    let song101 = json!({ "id": 101, "title": "اشتياق قلبي", "author": "فريق التسبيح", "src": 2, "at": 2, "slides": 5, "chorus": true,
        "mini": ["هللويا هللويا", "لك المجد"], "sub": "Heard in the chorus · 5 slides" });
    hear(&mut c, vec![
        Act::VideoCard(json!({ "key": "v:v1", "op": "new", "video": { "id": "v1", "title": "ترنيمة أبانا الذي في السموات", "duration": "4:05", "channel": "كنيسة الرجاء", "playlist": "ترانيم الأحد", "lyrics": true },
            "phrase": "ترنيمة ابانا الذي", "note": "Heard: “ترنيمة ابانا الذي”", "sure": true, "time": 1.766e12 })),
        Act::SongsCard(json!({ "key": "h:ربي يسوع", "op": "new", "badge": "Hymn announced", "heard": "ربي يسوع", "how": "named", "close": false,
            "matches": [{ "video": { "id": "tk2", "title": "ترنيمة ربي يسوع | كلمه ولحن" }, "score": 1.0, "said": "ربي يسوع", "whole": true }],
            "note": "The video database has 1 by that name: press Play on the one you want.", "time": 1.766e12 })),
        Act::SongsCard(json!({ "key": "h:ربي يسوع", "op": "song", "song": { "id": 103, "title": "ربي يسوع", "author": "ترانيم", "src": 0, "at": 0, "slides": 3, "chorus": false,
            "mini": ["ربي يسوع أحبك", "من كل قلبي"], "sub": "From slide 1 · 3 slides" }, "matches": [], "note": "Its words are in the song database." })),
        Act::SongsCard(json!({ "key": "h:ربي يسوع", "op": "youtube", "youtube": { "name": "ربي يسوع", "state": "looking", "videos": [] } })),
        Act::SongsCard(json!({ "key": "h:ربي يسوع", "op": "youtube", "youtube": { "state": "found", "videos": [{ "id": "y9", "title": "ربي يسوع - كلمات", "lyrics": true }] } })),
        Act::SongCard(json!({ "key": "l:101", "op": "new", "song": song101, "meta": "فريق التسبيح · Song lyrics", "heard": "Heard: “هللويا هللويا”, the chorus", "time": 1.766e12 })),
        Act::SongCard(json!({ "key": "l:101", "op": "video", "video": { "id": "tk1", "title": "ترنيمة اشتياق قلبي - كلمات" } })),
    ]);
    let o = p(&c)["others"].clone();
    assert_eq!(o.as_array().map(Vec::len), Some(3), "{o}");
    let find = |o: &Value, key: &str| o.as_array().and_then(|a| a.iter().find(|x| x["key"] == key).cloned()).unwrap_or(Value::Null);
    let hymn = find(&o, "h:ربي يسوع");
    assert_eq!(hymn["data"]["song"]["id"], 103);
    assert_eq!(hymn["data"]["matches"][0]["video"]["id"], "tk2", "the database's videos stay");
    assert_eq!(hymn["data"]["youtube"], json!({ "name": "ربي يسوع", "state": "found", "videos": [{ "id": "y9", "title": "ربي يسوع - كلمات", "lyrics": true }] }));
    let song = find(&o, "l:101");
    assert_eq!(song["data"]["video"]["id"], "tk1");
    // the cards' buttons
    let ids: Vec<u64> = ["v:v1", "h:ربي يسوع", "l:101"].iter().map(|k| find(&o, k)["top"].as_u64().unwrap_or(0)).collect();
    assert!(ids[0] < ids[1] && ids[1] < ids[2], "newest at the top: {ids:?}");
    let v1 = Vid { id: "v1".into(), title: "ترنيمة أبانا الذي في السموات".into(), ..Vid::default() };
    act(&mut c, Message::Cards(CardMsg::Play(ids[0], v1)));
    assert_eq!(last(&st, "/api/video"), json!({ "action": "play", "id": "v1", "title": "ترنيمة أبانا الذي في السموات" }));
    assert_eq!(find(&p(&c)["others"], "v:v1")["shown"], true);
    act(&mut c, Message::Cards(CardMsg::Open("v1".into())));
    assert!(shell.did().contains(&"external https://www.youtube.com/watch?v=v1".to_string()));
    act(&mut c, Message::Cards(CardMsg::PowerPoint(ids[2], 101)));
    let l = last(&st, "/api/lyrics/show");
    assert_eq!((l["id"].clone(), l["slide"].clone(), l["why"].clone()), (json!(101), json!(0), json!("card")));
    act(&mut c, Message::Videos(VidMsg::Plan(Vid { id: "tk2".into(), title: "ترنيمة ربي يسوع | كلمه ولحن".into(), ..Vid::default() })));
    assert_eq!(last(&st, "/api/plan")["items"][0]["id"], "tk2");
    act(&mut c, Message::Cards(CardMsg::Youtube("ربي يسوع كلمه ولحن".into())));
    assert_eq!((p(&c)["view"].clone(), tab(&c, "videos")["input"].clone()), (json!("Hymns"), json!("ربي يسوع كلمه ولحن")));
    act(&mut c, Message::Cards(CardMsg::Lyrics(103)));
    assert_eq!((p(&c)["view"].clone(), tab(&c, "lyrics")["sel"]["id"].clone()), (json!("Lyrics"), json!(103)));
    // heard again (another view open): back at the top, counted on Live, a peek whose button does its main thing
    hear(&mut c, vec![Act::SongCard(json!({ "key": "v:v1", "op": "again", "heard": "Heard again: “ترنيمة ابانا”", "time": 1.766e12 }))]);
    let o = p(&c)["others"].clone();
    assert!(find(&o, "v:v1")["top"].as_u64().unwrap_or(0) > ids[2], "back at the top");
    assert_eq!((p(&c)["liveNew"].clone(), p(&c)["peeks"].clone()), (json!(1), json!(1)));
    // ✕, Clear
    act(&mut c, Message::Cards(CardMsg::X(ids[1])));
    assert_eq!(p(&c)["others"].as_array().map(Vec::len), Some(2));
    act(&mut c, Message::Live(LiveMsg::ClearCards));
    assert_eq!(p(&c)["others"].as_array().map(Vec::len), Some(0));
}

/// 24 Dec 2026, the user: "I can’t select the transcript. Allow me to select it and when highlighted, have the option to search
/// that text or search YouTube videos with it" (what the mouse does: crates/ui/tests/pick.rs)
#[test]
fn words_of_the_transcript_are_chosen() {
    use aca_ui::Picking as P;
    let st = stand(no_extra());
    let mut c = console(&st);
    let say = |c: &mut Console, t: &str| {
        act(c, Message::Live(LiveMsg::Sim(t.into())));
        act(c, Message::Live(LiveMsg::SimSend));
    };
    let said = ["نعيد لك نحتفل بك انت فرحتنا", "خلينا نرنم مع بعض يسوع اسمه عجيب"];
    said.iter().for_each(|t| say(&mut c, t));
    let ids: Vec<u64> = c.probe()["segIds"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    let chosen = |c: &Console| c.probe()["chosen"].as_str().unwrap_or("").to_string();
    let pick = |c: &mut Console, i: usize, p: P| act(c, Message::Live(LiveMsg::Pick(ids[i], p)));
    let from = |word: usize, clicks: u8| P::From { word, words: 6, clicks };
    // from a word of the first sentence on into the second; and back up, past where it began
    pick(&mut c, 0, from(2, 1));
    assert_eq!(chosen(&c), "", "a press alone chooses nothing");
    pick(&mut c, 0, P::To { word: 4 });
    assert_eq!(chosen(&c), "نحتفل بك انت");
    pick(&mut c, 1, P::To { word: 1 });
    assert_eq!(chosen(&c), "نحتفل بك انت فرحتنا خلينا نرنم");
    pick(&mut c, 0, P::To { word: 0 });
    assert_eq!(chosen(&c), "نعيد لك نحتفل");
    // a sentence that comes meanwhile does not take the choice away
    say(&mut c, "هللويا");
    pick(&mut c, 0, P::LetGo);
    assert_eq!(chosen(&c), "نعيد لك نحتفل");
    // Search: everything for those words; the choice is over
    act(&mut c, Message::Live(LiveMsg::PickFind));
    assert_eq!((tab(&c, "search")["q"].as_str(), chosen(&c).as_str()), (Some("نعيد لك نحتفل"), ""));
    key(&mut c, Key::Named(Named::Escape));
    // two clicks choose the word, three the sentence; Esc gives it up, and does not clear the screen
    for (clicks, want) in [(1, ""), (2, "لك"), (3, said[0])] {
        pick(&mut c, 0, from(1, clicks));
        pick(&mut c, 0, P::LetGo);
        assert_eq!(chosen(&c), want);
    }
    st.clear();
    key(&mut c, Key::Named(Named::Escape));
    assert_eq!((chosen(&c).as_str(), st.posts("/api/clear").len()), ("", 0));
    // YouTube with them
    pick(&mut c, 1, from(4, 1));
    pick(&mut c, 1, P::To { word: 6 });
    pick(&mut c, 1, P::LetGo);
    act(&mut c, Message::Live(LiveMsg::PickVideos));
    assert_eq!(st.gets("/api/youtube/search").len(), 1);
}

/// 24 Dec 2026, the user: "In the search bar, add an «add to plan» button": a verse, and out of the plan again
#[test]
fn a_result_goes_into_the_plan() {
    let st = stand(no_extra());
    let mut c = console(&st);
    act(&mut c, Message::Search(GsMsg::Input("John 3:16".into())));
    timers(&mut c);
    act(&mut c, Message::Search(GsMsg::Plan(0)));
    let sent = last(&st, "/api/plan");
    assert_eq!((&sent["items"][0]["kind"], &sent["items"][0]["verse"]), (&json!("verse"), &json!(16)), "{sent}");
    assert_eq!(tab(&c, "search")["open"], json!(true), "the results stay open");
    event(&mut c, "plan", json!({ "items": sent["items"] }));
    act(&mut c, Message::Search(GsMsg::Plan(0)));
    assert_eq!(last(&st, "/api/plan")["items"], json!([]));
}
