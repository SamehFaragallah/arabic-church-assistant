//! The console's three seams: what it asks of the automatic part (`Brain`, stage 2), of the program around it
//! (`Shell`: what the page asked of Electron), and of the display (`Preview`: the picture of the screen).
use crate::model::{Card, Lyrics, VRef, Vid};
use aca_quotes::FuzzyQuoteIndex;
use aca_songs::SongIndex;
use aca_text::Bible;
use iced::widget::{container, text};
use iced::{Element, Length};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

/// What the automatic part asks the console to do (the Director's o.card / o.show, the song clock's moves, the hymn
/// rules' cards and plays, their log lines).
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// addCard(c, info) (app.js 262): a verse card, with whether it went up by itself (info.auto) and why not (info.held)
    Card(Card),
    /// putOnScreen(r, why) (app.js 848): the Director's o.show
    Show(VRef, String),
    /// clockShow (app.js 2173) -> showSlide: a song's slide put up by Follow the song ('song-clock' or 'sung')
    Slide { song: i64, slide: usize, why: String },
    /// playVideo(v, why) (app.js 597): a hymn from our playlists announced ('auto-video')
    Play(Vid, Option<String>),
    /// addVideoCard(m) (app.js 581), addSongsCard(a, sg, how) (app.js 525), addSongCard(s, src, heard, via) (app.js
    /// 2539): the hymn and song cards. Stage 2 draws them (their JSON as the rules give it).
    VideoCard(Value),
    SongsCard(Value),
    SongCard(Value),
    /// a line the rules send to the server for the log, the history or the phone (/api/hymn, /api/card,
    /// /api/song-passes, /api/found/song)
    Post(String, Value),
    /// warmEnglish(r, english) (app.js 191): an online translation's text asked for before it is needed
    Warm(VRef, bool),
}

/// What a finished sentence gave (handleFinal, app.js 232-245)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Heard {
    /// the verses found in it (the gold chips after the sentence in the transcript)
    pub found: Vec<Card>,
    /// our playlists' videos named in it (the "▶ title" chips)
    pub videos: Vec<Vid>,
    pub acts: Vec<Act>,
}

/// The automatic part: the Detector, the Director, SongLines, SongClock, VideoMatcher and the video database's
/// SongIndex.process (public/engine.js), as app.js drives them. Every call app.js makes into them is one method here;
/// the full list with line numbers is in NOTES.md under "Stage 2". The console calls these and does what comes back
/// (`Act`); `NoBrain` does nothing, except `show`, which puts a verse up as the Director would by hand.
pub trait Brain {
    /// loadBibles (app.js 96-112): the Arabic Bible is in. new Detector(bible, { quotes }), new Director(bible, detector,
    /// { settings, card, show, english, sighted }), director.hold, director.onScreen(the screen now), then the
    /// QuoteIndex and the FuzzyQuoteIndex (the console builds the fuzzy one, also for its own search by words: `fuzzy`).
    fn bible(&mut self, _ar: Arc<Bible>, _fuzzy: Option<Arc<FuzzyQuoteIndex>>) {}
    /// loadEnglish (app.js 128-149): the English translations on this PC: English QuoteIndex + FuzzyQuoteIndex, enBibles
    fn english(&mut self, _bibles: Vec<Arc<Bible>>) {}
    /// loadPhrases (app.js 116-119): detector.setPhrases(list)
    fn phrases(&mut self, _list: &Value) {}
    /// the status line (app.js 1465-1466): (the quote index is ready, the English quotes are ready)
    fn ready(&self) -> (bool, bool) {
        (true, true)
    }
    /// onServerSettings (app.js 80), the Automatic menu (app.js 2811): detector.opts.quotes = catchQuotes; the song
    /// clock's opts.early = songEarly (app.js 2188); the Director reads the settings each time (o.settings)
    fn settings(&mut self, _s: &Value) {}
    /// every 250 ms (app.js 2186-2187): SongClock.tuning(model), Detector.tuning(model) for the speech model in use
    fn speech_model(&mut self, _model: &str) {}
    /// onHold (app.js 873), loadBibles (app.js 103): director.hold
    fn hold(&mut self, _on: bool) {}
    /// show (app.js 844-847): director.show(ref, why). The verse that goes up (a passage of more than 3 verses: its first
    /// verse; a range that ends before it starts: one verse), or None (the rules keep it off: just taken off with Back).
    fn show(&mut self, r: &VRef, _why: &str) -> Option<VRef> {
        let mut x = r.clone();
        x.verse?;
        if x.is_long() || x.verse_end.is_some_and(|e| Some(e) <= x.verse) {
            x.verse_end = None;
        }
        Some(x)
    }
    /// addCard (app.js 266): director.noteCard(c)
    fn note_card(&mut self, _c: &Card) {}
    /// onScreenState (app.js 1358, 1362-1368): director.onScreen(s.type, s.ref, !!s.back); learnSlide (2148-2160);
    /// clockScreen (2162-2168). now: seconds.
    fn screen(&mut self, _s: &Value, _now: f64) -> Vec<Act> {
        vec![]
    }
    /// handleFinal (app.js 232-245): handleVideos (380-443) first, then director.final(text, late, seg, { hymn }), then
    /// lyricsHeard (2437-2482) unless late. now: ms.
    fn final_text(&mut self, _text: &str, _late: bool, _seg: Option<f64>, _now: f64) -> Heard {
        Heard::default()
    }
    /// handleInterim (app.js 246-252): director.interim(text, seg), songWords (2180-2184), songCardEarly (2487-2497)
    fn interim(&mut self, _text: &str, _seg: Option<f64>, _now: f64) -> Vec<Act> {
        vec![]
    }
    /// whether `tick` is wanted (every 250 ms: the console asks for a timer only then)
    fn ticks(&self) -> bool {
        false
    }
    /// once a second: director.tick() (app.js 254); every 250 ms: songClock.tick (2189-2192). now: ms.
    fn tick(&mut self, _now: f64) -> Vec<Act> {
        vec![]
    }
    /// the music meter (app.js 3010-3014): musicOnSince, songClock.music(level, now)
    fn music(&mut self, _level: &Value, _now: f64) {}
    /// Clear under Transcript (app.js 2900): detector.reset(), videoMatcher.reset()
    fn reset(&mut self) {}
    /// setLibrary (app.js 367-375): new VideoMatcher(videos), the playlists' SongIndex (mineIndex)
    fn playlists(&mut self, _videos: &[Vid]) {}
    /// loadSongs (app.js 448-456): the video database's SongIndex (its .process hears hymns announced)
    fn video_db(&mut self, _index: Arc<SongIndex>) {}
    /// loadLyricsNow (app.js 2236-2253) and songPatterns (2116-2142): the songs, new SongLines(lyIndex, titles), the
    /// song clock's patterns from the database's passes and this church's (data/slide-passes.json)
    fn lyrics(&mut self, _songs: Arc<Lyrics>, _slides: Arc<FuzzyQuoteIndex>, _passes: &Value) {}
    fn church_passes(&mut self, _passes: &Value) {}
    /// runVoiceCommand (app.js 3086-3093): videoMatcher.match(normalize('ترنيمة ' + text)) — a playlist's video by its
    /// title; the quote indexes' query(qtokens(text)) — the words of a verse; songLines.named(words, true) — a song
    fn voice_video(&mut self, _text: &str) -> Option<Vid> {
        None
    }
    fn voice_verse(&mut self, _text: &str) -> Option<VRef> {
        None
    }
    fn voice_song(&mut self, _text: &str) -> Option<(i64, usize)> {
        None
    }

    // ---- (added 21 Dec 2026, evening: what the page's rules learnt from the page itself)
    /// A card under Detected closed with its × (the page: el.remove(); its rules then find no card with el.isConnected,
    /// and the card at the top is cardsEl.firstElementChild): the card's key ("c" a verse card, "v:<video id>",
    /// "h:<hymn key>", "l:<song id>", as the cards' JSON gives them) and the key of the card at the top now (None: none left)
    fn card_gone(&mut self, _key: &str, _top: Option<&str>) {}
    /// Clear under Detected (app.js 2901): every card gone
    fn cards_cleared(&mut self) {}
    /// runVoiceCommand (app.js 3092-3101): a hymn asked for on the phone by its title and found in the video database
    /// (findSongs, best first): its hymn card, as addSongsCard({ kind: 'cue', heard: text, matches: found, named: true },
    /// its song when songLines.named(words, true) finds one, 'phone'); what the card asks for comes back
    fn voice_hymn(&mut self, _text: &str, _found: &[Vid]) -> Vec<Act> {
        vec![]
    }
    /// loadLyricsNow (app.js 2226): the song database is gone or could not be read (st.have false): lyrics, songLines = null
    fn lyrics_gone(&mut self) {}
}

/// The stand-in: nothing is heard, nothing goes up by itself.
#[derive(Debug, Default)]
pub struct NoBrain;
impl Brain for NoBrain {}

/// A screen of this computer, as Display options lists them (electron/main.js displays())
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DisplayInfo {
    pub id: i64,
    /// numbered from the left, as "Show each screen's number" shows them
    pub number: i64,
    pub label: String,
    pub width: i64,
    pub height: i64,
    pub primary: bool,
    /// the controls are on it / the display is on it
    pub console: bool,
    pub display: bool,
}

/// What YouTube's window of the Sounds tab opens with: a video (its id), or what YouTube has for these words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundAsk {
    Video(String),
    Words(String),
}

/// What the page asked of Electron (window.vfDesktop, electron/preload.js -> electron/main.js), and what the native
/// window needs of the program around it instead of a browser's (files, the clipboard's picture, YouTube's pictures).
/// Called off the interface thread when it may take a while (dialogs, lists).
/// The program tells the console of changes with `Message::DisplayState`, `Message::ScreensChanged`, `Message::AskQuit`.
pub trait Shell: Send + Sync {
    /// "win32", "darwin" or "linux" (desktop.platform)
    fn platform(&self) -> &'static str {
        match std::env::consts::OS {
            "windows" => "win32",
            "macos" => "darwin",
            x => x,
        }
    }
    /// desktop.openExternal(url): a YouTube page in the computer's browser
    fn open_external(&self, _url: &str) {}
    /// desktop.openInBrowser('/cast'): one of the app's pages in the computer's own browser
    fn open_in_browser(&self, _path: &str) {}
    /// window.open('/settings#…', 'vf-settings'): the Settings window, at a part of it ("" for the top)
    fn open_settings(&self, _part: &str) {}
    /// desktop.openDisplay() / closeDisplay() / displayState().open
    fn open_display(&self) {}
    fn close_display(&self) {}
    fn display_open(&self) -> bool {
        false
    }
    /// the display fills its screen (else it is a window), and the other way round
    fn display_full(&self) -> bool {
        false
    }
    fn toggle_display_full(&self) {}
    /// desktop.displays(): the screens, numbered from the left
    fn displays(&self) -> Vec<DisplayInfo> {
        vec![]
    }
    /// desktop.consoleTo(id): the console's window to that screen
    fn console_to(&self, _id: i64) {}
    /// desktop.screenMode('extend' | 'clone'): Windows' own Extend / Duplicate; false when it could not
    fn screen_mode(&self, _mode: &str) -> bool {
        false
    }
    /// desktop.showScreenNumbers()
    fn show_screen_numbers(&self) {}
    /// desktop.openFolder('history')
    fn open_folder(&self, _which: &str) {}
    /// desktop.pickFile(): a recording or video to test with
    fn pick_recording(&self) -> Option<PathBuf> {
        None
    }
    /// the Images tab's Upload (the page's file input): pictures
    fn pick_images(&self) -> Vec<PathBuf> {
        vec![]
    }
    /// the Sounds tab's Add files: sounds, and videos for their sound
    fn pick_sounds(&self) -> Vec<PathBuf> {
        vec![]
    }
    /// its Export: where the one file with all the sounds goes (a name offered; none: not now)
    fn place_for_sounds(&self, _name: &str) -> Option<PathBuf> {
        None
    }
    /// its Import: such a file, or the folder it was unpacked into
    fn pick_sound_set(&self) -> Option<PathBuf> {
        None
    }
    /// the Sounds tab's YouTube: a window to search it, listen, and keep a video's sound or a part of it
    fn youtube_sound(&self, _ask: SoundAsk) {}
    /// Lyrics → Song database…: songs.db or a newer tasbe7na_db_….sqlite
    fn pick_song_db(&self) -> Option<PathBuf> {
        None
    }
    /// History → Save as text… (the page let the browser download it): true when it was saved
    fn save_file(&self, _name: &str, _bytes: &[u8]) -> bool {
        false
    }
    /// Ctrl+V outside a text box: a picture on the clipboard, as (name, its bytes as PNG)
    fn clipboard_image(&self) -> Option<(String, Vec<u8>)> {
        None
    }
    /// a YouTube video's picture (i.ytimg.com/vi/<id>/mqdefault.jpg): JPEG bytes, kept by the program
    fn video_thumb(&self, _id: &str) -> Option<Vec<u8>> {
        None
    }
    /// YouTube asked this computer to sign in before it plays (22 Dec 2026): a window with YouTube's own sign-in, in the
    /// browser profile the display plays its videos with
    fn youtube_sign_in(&self) {}
    /// desktop.quitAnswer(yes): the console's own "Quit?" was answered
    fn quit_answer(&self, _yes: bool) {}
}

#[derive(Debug, Default)]
pub struct NoShell;
impl Shell for NoShell {}

/// Which picture of the screen: what is on it now, or what comes next
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Which {
    Now,
    Next,
}

/// The picture on the screen, framed or turned here just now: the program's own display and its preview take it at once
/// (`Console::take_framing`), ahead of the server's word, which comes a few times a second at most while a hand moves it.
#[derive(Debug, Clone, PartialEq)]
pub struct Framing {
    pub name: String,
    pub turn: u8,
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
    /// a hand moves it (else a button changed it: it glides there)
    pub held: bool,
}

/// The display drawn small in the console (the page's two iframes of /display?obs=1&embed=1). The program fills this
/// with aca-display; the console tells it what to draw and asks for the picture at a width (16:9).
pub trait Preview {
    /// the screen to draw (the 'screen' event's JSON, or what comes next) and the settings it is drawn with
    fn set(&mut self, _which: Which, _screen: &Value, _settings: &Value) {}
    /// the picture on the screen framed or turned just now
    fn framing(&mut self, _f: &Framing) {}
    /// a video's time (video-status), for a preview that plays the video itself
    fn video_at(&mut self, _status: &Value) {}
    fn view(&self, which: Which, width: f32) -> Element<'_, ()>;
    /// small pictures of other screens, each by a name of its own (the plan's rows), in place of the ones there were
    fn small(&mut self, _screens: &[(String, Value)], _settings: &Value) {}
    fn small_view(&self, _name: &str, _width: f32) -> Option<Element<'_, ()>> {
        None
    }
}

/// The stand-in: a dark 16:9 box with what is up written small in it.
#[derive(Debug, Default)]
pub struct PlainPreview {
    now: String,
    next: String,
}
impl Preview for PlainPreview {
    fn set(&mut self, which: Which, screen: &Value, _settings: &Value) {
        let what = crate::screen_summary(screen);
        match which {
            Which::Now => self.now = what,
            Which::Next => self.next = what,
        }
    }
    fn view(&self, which: Which, width: f32) -> Element<'_, ()> {
        let s = if which == Which::Now { &self.now } else { &self.next };
        let label: Element<'_, ()> = if s.is_empty() {
            text("").into()
        } else {
            aca_ui::para(s.clone()).size(13.0).color(aca_ui::theme::MUTED).align(aca_ui::Align::Center).font(crate::ui::ui_font(400)).into()
        };
        container(label)
            .width(Length::Fixed(width))
            .height(Length::Fixed(width * 9.0 / 16.0))
            .center_y(Length::Fixed(width * 9.0 / 16.0))
            .padding(10)
            .style(|_| container::Style { background: Some(iced::Color::BLACK.into()), ..container::Style::default() })
            .into()
    }
}
