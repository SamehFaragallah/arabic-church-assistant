//! Hymns heard (app.js 358-627, 2499-2580): our playlists' videos named or announced (their cards, playing by themselves),
//! a hymn announced that is not in them (its card: the video database's videos by that name, its song's words, YouTube),
//! a song's words heard (its card, its video), and what each of these sends to the server (the log, the phone).
//!
//! The cards' JSON (Act::VideoCard / SongsCard / SongCard), for whoever draws them:
//! - every card has `key` ("v:<video id>", "h:<hymn key>", "l:<song id>") and `op`: "new" (a new card at the top),
//!   "again" (that card back at the top, with what is new on it), or an update in place ("song", "youtube", "video",
//!   "no-video", "youtube-error"); `time` (ms) when it was made or came back.
//! - VideoCard: video { id, title, duration, channel, playlist, lyrics }, phrase, note (the card's whole note), matches (the
//!   other videos of that name).
//! - SongsCard (hymn card): badge, heard, how, close, matches [{ video, score, said, whole }], note; "song" (its song's
//!   words: song { id, title, author, src, at, slides, chorus, mini, sub }, matches when found by the song's title,
//!   note); "youtube": youtube { name, state: "looking" | "found" | "none" | "error", videos }.
//! - SongCard: song { … as above }, meta, heard (the "Heard: …" line), via, beside (it comes with a verse's card); once known ("video") videos [{ id, title, … }],
//!   best first, and the first of them as video; "no-video", "youtube-error", "not-asked" (none here, and YouTube was not
//!   searched).
use crate::jobs::{self, Yt};
use crate::{AutoBrain, HymnCard, LyCard, SongCardSt, Timer, conv};
use aca_console::Act;
use aca_console::model::Song;
use aca_songs::{HymnHit, TitleMatch, VideoMatch, hymn_asked, is_talk, names_in, says_hymn, split_ya};
use aca_text::normalize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

fn words_of_title(t: &str) -> Vec<String> {
    normalize(t).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect()
}
fn pairs(list: &[TitleMatch], n: usize) -> Vec<(String, String)> {
    list.iter().take(n).map(|m| (m.video.id.clone(), m.video.title.clone())).collect()
}
fn pairs_json(p: &[(String, String)]) -> Value {
    Value::Array(p.iter().map(|(id, t)| json!({ "id": id, "title": t })).collect())
}
/// how many videos a card has: more only when more of them say which key they are in
const VIDEOS: usize = 8;
/// a hymn's name alone counts this long after hymns were spoken of (ms)
const HYMN_TALK: f64 = 90000.0;
/// The key a video says its song is played in, «طبقة 2», «طبقه2» (99: the word without a number, or only that it is the
/// music, «موسيقى», «كاريوكي»); None: it does not say
fn key_of(title: &str) -> Option<u32> {
    let t = normalize(title);
    let Some(k) = t.split("طبقه").nth(1) else { return (t.contains("موسيقي") || t.contains("كاريوكي")).then_some(99) };
    let n: String = k.trim_start().chars().take_while(char::is_ascii_digit).collect();
    Some(n.parse().unwrap_or(99))
}
/// how many words
fn count(s: &str) -> usize {
    s.split(' ').filter(|w| !w.is_empty()).count()
}

/// A hymn found in what was said (`AutoBrain::hymn_in`)
pub(crate) struct Named {
    hit: HymnHit,
    /// its song, and the slide
    song: Option<(Song, i64)>,
    /// how many of the words said are its name; 0: no song and no video has them
    n: usize,
    /// … three or more, and the first ones after the announcement: known before the sentence is finished
    plain: bool,
    /// a word for a hymn said so (not «نقول», nor the name alone)
    word: bool,
}
impl Named {
    fn same(&self, l: &HymnLive) -> bool {
        self.song.as_ref().is_some_and(|s| l.song == Some(s.0.id)) || self.hit.matches.first().is_some_and(|m| l.video.as_ref() == Some(&m.video.id))
    }
}
/// The hymn that the words still being said announce (`AutoBrain::hymn_early`)
#[derive(Debug, Clone)]
pub(crate) struct HymnLive {
    seg: Option<f64>,
    song: Option<i64>,
    video: Option<String>,
    /// it has its card
    done: bool,
}

impl AutoBrain {
    /// handleVideos(text) (app.js 382-443) -> (our playlists' videos mentioned, a hymn was named or announced and found)
    pub(crate) fn handle_videos(&mut self, text: &str, seg: Option<f64>, out: &mut Vec<Act>) -> (Vec<VideoMatch>, bool) {
        if self.st_false("videoDetect") {
            return (Vec::new(), false);
        }
        let now = self.now();
        let found = match self.matcher.as_mut() {
            Some(m) => m.process(text, now),
            None => Vec::new(),
        };
        let cued = found.iter().any(|m| m.cued);
        // A hymn announced or named that is not in these playlists: what the video database has by that name
        let said = if self.old {
            self.hymn_before(text, cued)
        } else {
            let said = if cued { None } else { self.hymn_in(text, true) };
            self.db_proc.said(text);
            self.hymn_prev = text.to_string();
            if says_hymn(text) {
                self.hymn_talk = now;
            }
            said
        };
        // (its card came while it was still being said)
        let early = self.hymn_live.take().filter(|l| l.done && l.seg == seg);
        let mut named = cued;
        if let Some(h) = said {
            named = named || (h.word && !h.hit.matches.is_empty());
            if early.as_ref().is_none_or(|l| h.n > 0 && !h.same(l)) {
                self.hymn_card(h, out);
            }
        }
        for m in &found {
            let id = m.video.id.clone();
            self.mentioned.insert(id.clone(), now);
            let old = m.repeat == Some(true) && self.video_notes.contains_key(&id);
            let mut note = if old {
                self.video_notes.get(&id).cloned().unwrap_or_default()
            } else {
                format!("Heard: “{}”", m.phrase)
                    + if self.st_on("videoAutoPlay") && !m.sure {
                        if m.invited {
                            " (not heard clearly enough to play by itself)"
                        } else {
                            " (said, but not announced as a hymn we are about to sing, so it did not play by itself: press Play)"
                        }
                    } else {
                        ""
                    }
            };
            // (not over a picture or the viewer's QR code: the card is there, with its Play button. 13 Dec 2026)
            let picture_up = self.last_screen.as_ref().is_some_and(|s| matches!(s.get("type").and_then(Value::as_str), Some("image" | "link")));
            let mut play = false;
            if self.st_on("videoAutoPlay") && m.sure && picture_up {
                if !note.contains("a picture is on the screen") {
                    note += " (it did not play by itself: a picture is on the screen)";
                }
            } else if self.st_on("videoAutoPlay") && m.sure && self.may_auto_play(&id, now) {
                if !self.st_false("videoPlayOnce") && self.auto_played.contains(&id) {
                    if !note.contains("already played") {
                        note += " (mentioned again: it already played by itself once, so it was not played again)";
                    }
                } else {
                    self.auto_played.insert(id.clone());
                    play = true;
                }
            }
            self.video_notes.insert(id.clone(), note.clone());
            self.top = Some(format!("v:{id}"));
            let v = conv::vid_of(&m.video, self.vids.get(&id));
            let more: Vec<Value> = if self.old { Vec::new() } else { self.best_videos(Some(&m.phrase), None, Vec::new()).iter().filter(|x| x.video.id != id).map(conv::title_match_json).collect() };
            out.push(Act::VideoCard(json!({ "key": format!("v:{id}"), "op": if old { "again" } else { "new" }, "video": conv::vid_json(&v),
                "phrase": m.phrase, "note": note, "sure": m.sure, "invited": m.invited, "cued": m.cued, "matches": more, "time": now })));
            if play {
                self.last_played.insert(id.clone(), now);
                out.push(Act::Play(v.clone(), Some("auto-video".into())));
            }
            // the log: what was heard, how it was said, and whether it started by itself
            out.push(Act::Post(
                "/api/hymn".into(),
                json!({ "id": id, "title": m.video.title, "heard": m.phrase, "how": if m.invited { "announced" } else if m.cued { "named" } else { "said" },
                    "played": play, "mine": true }),
            ));
        }
        (found, named)
    }
    /// The hymn's card, and the lines for the log and the phone
    fn hymn_card(&mut self, h: Named, out: &mut Vec<Act>) {
        let a = &h.hit;
        let how = if a.kind == "invite" { "announced" } else { "named" };
        let mut body = json!({ "heard": a.heard, "how": how, "found": a.matches.len(),
            "title": a.matches.first().map(|m| m.video.title.clone()).unwrap_or_default() });
        if let Some((s, _)) = &h.song {
            body["song"] = json!(s.title);
        }
        body["songs"] = pairs_json(&pairs(&a.matches, self.most()));
        self.add_songs_card(a, h.song, how, out);
        out.push(Act::Post("/api/hymn".into(), body)); // (the phone lists them too)
    }
    /// … as the old app looked for it: the words after the last word for a hymn (for the tests that compare with its page)
    fn hymn_before(&mut self, text: &str, cued: bool) -> Option<Named> {
        let now = self.now();
        let mut said = self.db_proc.process(text, now);
        // a name that begins with a word for a hymn, or that came in the sentence after the announcement
        if said.is_none() && self.lines.is_some() && !cued {
            if let Some(a) = hymn_asked(&self.hymn_prev, text) {
                if self.lines.as_mut().and_then(|l| l.named(&a.words, true)).is_some() {
                    said = Some(a);
                }
            }
        }
        self.hymn_prev = text.to_string();
        if cued { None } else { said.and_then(|a| self.named(a)) }
    }
    /// The hymn these words announce or name, that a song or a video is known by; else what they ask for by a name nobody
    /// here has. Nothing is changed.
    ///
    /// 24 Dec 2026 at church (the user: "there were a few times we tried getting a song and it did not understand it"):
    /// - a sentence with two words for a hymn («في الترنيمة بتقول في الليل الساكت والضلمة كان هو النور، مش دي، دي مش في الترنيمة، بس
    ///   هو كان النور»): the words after each are looked at, and the one with the most of a known name is it;
    /// - «تعالوا نقول نعيد لك نحتفل بك»: no word for a hymn, but the words after «نقول» are the name of one (`names_in`);
    /// - its name said alone, a sentence of its own, a moment after hymns were spoken of («في الليل الساكت والضلمة»).
    fn hymn_in(&mut self, text: &str, finished: bool) -> Option<Named> {
        let asked = self.db_proc.asked(text);
        let nobody = asked.is_empty();
        let mut all: Vec<Named> = asked.into_iter().filter_map(|a| self.named(a)).collect();
        if nobody && finished && self.lines.is_some() {
            if let Some(a) = hymn_asked(&self.hymn_prev, text) {
                if self.lines.as_mut().and_then(|l| l.named(&a.words, true)).is_some() {
                    all.extend(self.named(a));
                }
            }
        }
        let alone = finished && self.playing.is_none() && self.ly_on.is_none() && !self.music_on() && self.now() - self.hymn_talk < HYMN_TALK;
        for (after, words) in names_in(text) {
            if !after && !alone {
                continue;
            }
            let matches = self.db_proc.begins(&words);
            let song = self.lines.as_ref().and_then(|l| l.begins(&words));
            let n = matches.first().map_or(0, |m| m.score as usize).max(song.as_ref().map_or(0, |s| s.1));
            // (alone: the name and hardly a word more)
            if n == 0 || (!after && words.len() > n + 1) {
                continue;
            }
            let song = song.and_then(|(h, _)| Some((self.song_at(h.song)?, h.slide)));
            if !after && self.sung_lately(text, song.as_ref().map(|s| s.0.id)) {
                continue;
            }
            let matches = self.best_videos(song.as_ref().map(|s| s.0.title.as_str()), song.as_ref().map(|s| s.0.id), matches);
            let kind = if after { "invite" } else { "cue" };
            let hit = HymnHit { kind, heard: words[..n].join(" "), matches, close: false, named: false, titled: false, strong: false, repeat: false, words };
            all.push(Named { hit, song, n, plain: n >= 3, word: false });
        }
        // (of two as good, the one said last, as before)
        all.into_iter().rev().max_by_key(|h| h.n)
    }
    /// Are these words a line of another song that had its card lately? («يا رئيس السلام», a song too, sung in «ليك المجد يا
    /// فادينا»)
    fn sung_lately(&mut self, text: &str, but: Option<i64>) -> bool {
        let now = self.now();
        let (Some(lines), Some(lyrics)) = (self.lines.as_mut(), self.lyrics.as_ref()) else { return false };
        let lately = self.ly_carded.iter().filter(|(id, t)| now - **t < 600000.0 && Some(**id) != but).filter_map(|(id, _)| lyrics.by_id.get(id));
        lately.into_iter().any(|&i| lines.follow(text, now, i as i64).iter().any(|f| f.mv))
    }
    /// What an announcement named: its song and its videos, or None when it is worth no card
    fn named(&mut self, mut a: HymnHit) -> Option<Named> {
        // the song it is, when what follows «ترنيمة» is a song's title or a line of it (Tasbe7na's songs)
        let (old, lyrics) = (self.old, self.lyrics.as_ref());
        let talk = !old && a.matches.is_empty() && a.words.first().is_some_and(|w| is_talk(w));
        let song = self.lines.as_mut().and_then(|l| {
            if talk {
                return l.begins(&a.words).map(|h| h.0); // («في الترنيم كده يعني مش بس إن احنا …» was «مش كفاية إني أكون»)
            }
            l.named(&a.words, a.strong).or_else(|| {
                // (or its title a word or two on, when it is in the video's title as well: «هي تمر السنين»)
                let video = normalize(&a.matches.first().filter(|_| !old && !a.close)?.video.title).replace(' ', "");
                let on = |i: usize| l.named(a.words.get(i..).filter(|w| w.len() >= 2)?, false).filter(|h| h.how == Some("title"));
                (1..=2).filter_map(on).find(|h| {
                    let title = lyrics.and_then(|x| x.songs.get(usize::try_from(h.song).ok()?)).map(|s| words_of_title(&s.title)).unwrap_or_default();
                    title.len() >= 2 && video.contains(&title[..2].concat())
                })
            })
        });
        let s: Option<Song> = song.as_ref().and_then(|h| self.song_at(h.song));
        if let Some(s) = s.as_ref() {
            if a.matches.is_empty() || a.close {
                let by_title = self.db.lookup(&words_of_title(&s.title), Some(12), false);
                if !by_title.is_empty() {
                    a.matches = by_title;
                    a.close = false;
                }
            }
        }
        // asked for as a hymn, by a name nothing begins like: the titles nearest to what was heard
        if a.strong && s.is_none() && a.matches.is_empty() {
            let near = self.db.near_titles(&a.words, Some(8));
            if !near.is_empty() {
                a.matches = near;
                a.close = true;
            }
        }
        // (how much of a known name was said: the words of the video's title, or of the song's; a line of it, or a name like it,
        //  counts as two)
        let title = song.as_ref().filter(|h| h.how == Some("title") && h.near != Some(true)).and(s.as_ref()).map(|s| words_of_title(&s.title).len().min(a.words.len()));
        let video = a.matches.iter().filter(|_| !a.close).max_by_key(|m| count(&m.said));
        let of_video = video.map_or(0, |m| count(&m.said));
        let n = of_video.max(title.unwrap_or(if s.is_some() { 2 } else { 0 }));
        let plain = n >= 3 && (title == Some(n) || video.is_some_and(|m| a.words.join(" ").starts_with(&m.said)));
        // (every version of it: ours, in each key, the others)
        if !old && !a.close && !a.matches.is_empty() {
            a.matches = self.best_videos(s.as_ref().map(|s| s.title.as_str()), s.as_ref().map(|s| s.id), std::mem::take(&mut a.matches));
        }
        let shown = s.is_some() || if a.close { a.kind == "invite" || a.titled } else { !a.matches.is_empty() || a.named || a.titled };
        shown.then(|| Named { hit: a, song: s.zip(song).map(|(s, h)| (s, h.slide)), n, plain, word: true })
    }
    /// Words still being said: the card of a hymn that is announced, as soon as its name is known, three words of it or more
    /// in two previews one after the other (24 Dec 2026: the announcement was in a sentence of ten seconds, and the operator
    /// had found the hymn himself by its end). The finished sentence makes no second one.
    pub(crate) fn hymn_early(&mut self, text: &str, seg: Option<f64>, out: &mut Vec<Act>) {
        if self.old || self.st_false("videoDetect") {
            return;
        }
        let was = self.hymn_live.take().filter(|l| l.seg == seg);
        if was.as_ref().is_some_and(|l| l.done) {
            self.hymn_live = was;
            return;
        }
        // (the last word may be half said. One of our playlists' hymns waits for the finished sentence: it may play by itself)
        let said = text.trim_end().rsplit_once(' ').map_or("", |x| x.0);
        let ours = |m: &aca_songs::VideoMatcher| m.match_words(&split_ya(&words_of_title(said)), 0).iter().any(|m| m.cued);
        let Some(h) = self.hymn_in(said, false).filter(|h| h.plain) else { return };
        if self.matcher.as_ref().is_some_and(ours) {
            return;
        }
        let done = was.is_some_and(|l| h.same(&l));
        self.hymn_live = Some(HymnLive { seg, song: h.song.as_ref().map(|s| s.0.id), video: h.hit.matches.first().map(|m| m.video.id.clone()), done });
        if done {
            self.hymn_card(h, out);
        }
    }
    /// mayAutoPlay(id): not the one playing, and not within 20 s of its start or stop
    fn may_auto_play(&self, id: &str, now: f64) -> bool {
        self.playing.as_deref() != Some(id) && now - self.last_played.get(id).copied().unwrap_or(0.0) > 20000.0
    }

    /// how many videos the phone is told of (server: remote.rs, clean_songs)
    fn most(&self) -> usize {
        if self.old { 6 } else { VIDEOS }
    }
    /// The videos of a song for its card, best first: ours; then those that are the music to sing with, in each key,
    /// «طبقة 1», «طبقة 2» …, every one found, in that order, and those that say «موسيقى» with no key; then the others, eight in
    /// all. (23 Dec 2026, the user: "I want to see more than 1 video and all found videos with the word «طبقة»": the operator
    /// took another key's video each time, and the card had one. 24 Dec: every song that had its music was sung to it, and the
    /// card of «فوق الرياسات فوق السلاطين» had it last, its title being shorter.) title: the song's, id: its number; found: the
    /// videos found by the words said. One whose title only begins alike comes last.
    fn best_videos(&self, title: Option<&str>, id: Option<i64>, found: Vec<TitleMatch>) -> Vec<TitleMatch> {
        let mut all = Vec::new();
        if let Some(w) = title.map(words_of_title) {
            all = self.mine.as_ref().map(|m| m.lookup(&w, Some(40), false)).unwrap_or_default();
            all.extend(self.db.lookup(&w, Some(40), false));
        }
        all.extend(found);
        let mut ids = HashSet::new();
        all.retain(|m| ids.insert(m.video.id.clone()));
        let top = all.iter().map(|m| m.score).fold(0.0, f64::max);
        let said = all.iter().filter(|m| m.score >= top).map(|m| count(&m.said)).max().unwrap_or(0);
        // the same song: as much of its title was said («حبكِ يا مريم» is not «حبك بيحير»), or all of a shorter one that is not
        // the title of another song («فوق الرياسات»; not «قدوس قدوس قدوس» for «قدوس قدوس قدوس ها صوت الملايكة»)
        let mut same = Vec::with_capacity(all.len());
        for m in &all {
            let other = || self.lines.as_ref().and_then(|l| l.title(&m.said)).and_then(|h| self.song_at(h.song)).is_some_and(|o| id != Some(o.id));
            same.push((m.score >= top - 0.6 && count(&m.said) >= said) || (m.whole && !other()));
        }
        let rank = |m: &TitleMatch, same: bool| {
            let ours = self.vids.contains_key(&m.video.id);
            let (kind, key) = if ours { (0, 0) } else { key_of(&m.video.title).map_or((2, 0), |k| (1, k)) };
            (!same, kind, key)
        };
        let mut all: Vec<_> = all.into_iter().zip(same).map(|(m, same)| (rank(&m, same), m)).collect();
        all.sort_by_key(|x| x.0);
        let mut left = VIDEOS.saturating_sub(all.iter().filter(|x| x.0.1 < 2).count());
        all.retain(|x| {
            let other = x.0.1 == 2;
            let keep = !other || left > 0;
            left -= usize::from(other && keep);
            keep
        });
        all.into_iter().map(|x| x.1).collect()
    }

    /// addSongsCard(a, sg, how) (app.js 500-530): a hymn announced or named that is not in our playlists
    pub(crate) fn add_songs_card(&mut self, a: &HymnHit, sg: Option<(Song, i64)>, how: &str, out: &mut Vec<Act>) {
        let now = self.now();
        let key = match (a.matches.first(), &sg) {
            (Some(m), _) => m.video.id.clone(),
            (None, Some((s, _))) => format!("song:{}", s.id),
            (None, None) => a.heard.clone(),
        };
        // (24 Dec 2026: or found by its song, or by another of its videos, a moment ago: «في الترنيمة بتقول في الليل الساكت …», then
        //  the name alone)
        let id = sg.as_ref().map(|s| s.0.id);
        let has = |h: &HymnCard| h.key == key || (id.is_some() && h.song.as_ref().map(|s| s.0) == id) || h.videos.iter().any(|v| v.0 == key);
        let again = if self.old { a.repeat.then(|| self.hymns.iter().position(|h| h.key == key)).flatten() } else { self.hymns.iter().rposition(|h| now - h.t.max(h.again_at) < 300000.0 && has(h)) };
        if let Some(i) = again {
            let key = self.hymns[i].key.clone();
            self.top = Some(format!("h:{key}"));
            if !self.old {
                self.hymns[i].again_at = now;
            }
            out.push(Act::SongsCard(json!({ "key": format!("h:{key}"), "op": "again", "time": now })));
            self.hymn_to_phone(i, out); // (up again on the phone too)
            return;
        }
        let card = HymnCard {
            key: key.clone(),
            t: now,
            heard: a.heard.clone(),
            how: if how.is_empty() { "named".into() } else { how.into() },
            song: None,
            src: None,
            matches: a.matches.len(),
            videos: pairs(&a.matches, self.most()),
            yt_seq: 0,
            again_at: 0.0,
        };
        self.hymns.retain(|h| h.key != key);
        self.hymns.push(card);
        while self.hymns.len() > 100 {
            self.hymns.remove(0);
        }
        let i = self.hymns.len() - 1;
        let note = self.hymn_note(i, a.close);
        self.top = Some(format!("h:{key}"));
        out.push(Act::SongsCard(json!({ "key": format!("h:{key}"), "op": "new", "badge": if a.kind == "invite" { "Hymn announced" } else { "Hymn mentioned" },
            "heard": a.heard, "how": self.hymns[i].how, "close": a.close, "matches": a.matches.iter().map(conv::title_match_json).collect::<Vec<_>>(),
            "note": note, "time": now })));
        self.hymn_pending = Some(key.clone());
        match sg {
            Some((s, slide)) => self.song_to_hymn_card(i, &s, slide, out),
            None => {
                self.hymn_to_phone(i, out);
                if a.matches.is_empty() {
                    // (unless its song comes next)
                    self.timers.push((now + 1500.0, Timer::HymnYoutube(key)));
                }
            }
        }
    }
    /// hymnNote(card, close) (app.js 567-575)
    fn hymn_note(&self, i: usize, close: bool) -> String {
        let c = &self.hymns[i];
        let n = c.matches;
        format!("Heard: “{}”. It is not in your playlists. ", c.heard)
            + &c.song.as_ref().map(|(_, t)| format!("It is the song «{t}». ")).unwrap_or_default()
            + &if n == 0 {
                if self.db.size() > 0 { "The video database has nothing by that name.".to_string() } else { String::new() }
            } else if close {
                "Nothing in the video database begins exactly like that. The nearest: press Play if it is the one.".to_string()
            } else {
                (if n == 1 { "The video database has it".to_string() } else { format!("The video database has {n} by that name") })
                    + ": press Play on the one you want."
            }
    }
    /// hymnToPhone(card) (app.js 562-566): the hymn card in the phone's Found list too
    fn hymn_to_phone(&self, i: usize, out: &mut Vec<Act>) {
        let c = &self.hymns[i];
        let lyric = match (&c.song, c.src) {
            (Some((id, title)), src) => json!({ "id": id, "title": title, "src": src }),
            _ => Value::Null,
        };
        out.push(Act::Post(
            "/api/found/song".into(),
            json!({ "key": format!("h:{}", c.heard), "heard": c.heard, "how": c.how, "lyric": lyric, "songs": pairs_json(&c.videos) }),
        ));
    }
    /// songToHymnCard(card, s, src) (app.js 583-604): the song of a hymn card: its words, and its videos by its title
    pub(crate) fn song_to_hymn_card(&mut self, i: usize, s: &Song, src: i64, out: &mut Vec<Act>) {
        let now = self.now();
        let key = self.hymns[i].key.clone();
        self.hymns[i].song = Some((s.id, s.title.clone()));
        self.hymns[i].src = Some(src);
        self.ly_carded.insert(s.id, now); // (its words sung next make no second card)
        self.ly_card_el.insert(s.id, LyCard::Hymn(key.clone()));
        let (opt, _) = conv::song_opt(s, src);
        let mut by_title = Vec::new();
        if self.hymns[i].matches == 0 {
            by_title = if self.old { self.db.lookup(&words_of_title(&s.title), Some(12), false) } else { self.best_videos(Some(&s.title), Some(s.id), Vec::new()) };
            self.hymns[i].matches = by_title.len();
            self.hymns[i].videos = pairs(&by_title, self.most());
        }
        let note = self.hymn_note(i, false);
        out.push(Act::SongsCard(json!({ "key": format!("h:{key}"), "op": "song", "song": opt,
            "matches": by_title.iter().map(conv::title_match_json).collect::<Vec<_>>(), "note": note })));
        if self.hymns[i].matches == 0 {
            self.hymn_youtube(i, &s.title.clone(), out);
        }
        self.hymn_to_phone(i, out);
    }
    /// hymnYoutube(card, name) (app.js 606-620): YouTube's videos with the words and music, on the card
    pub(crate) fn hymn_youtube(&mut self, i: usize, name: &str, out: &mut Vec<Act>) {
        self.hymns[i].yt_seq += 1;
        let (key, seq) = (self.hymns[i].key.clone(), self.hymns[i].yt_seq);
        out.push(Act::SongsCard(json!({ "key": format!("h:{key}"), "op": "youtube", "youtube": { "name": name, "state": "looking", "videos": [] } })));
        self.ask_youtube(Yt::Hymn { key, seq }, name.to_string());
    }
    fn ask_youtube(&mut self, to: Yt, name: String) {
        let ours: Arc<HashSet<String>> = Arc::new(self.vids.keys().cloned().chain(self.db_ids.iter().cloned()).collect());
        let src = self.source.clone();
        self.spawn(move || jobs::youtube(to, src, name, ours));
    }
    /// YouTube answered (hymnYoutube's and songVideo's awaits)
    pub(crate) fn youtube_answer(&mut self, to: Yt, res: Result<Vec<Value>, String>, out: &mut Vec<Act>) {
        let text = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let pair = |x: &Value| (text(x, "id"), text(x, "title"));
        // (those in each key first, as on every card)
        let res = res.map(|mut v| {
            if !self.old {
                v.sort_by_key(|x| key_of(&text(x, "title")).map_or((1, 0), |k| (0, k)));
            }
            v.truncate(if self.old { 4 } else { VIDEOS });
            v
        });
        match to {
            Yt::Hymn { key, seq } => {
                let Some(i) = self.hymns.iter().position(|h| h.key == key) else { return };
                if self.hymns[i].yt_seq != seq {
                    return;
                }
                let k = format!("h:{key}");
                match res {
                    Ok(v) if v.is_empty() => out.push(Act::SongsCard(json!({ "key": k, "op": "youtube", "youtube": { "state": "none", "videos": [] } }))),
                    Ok(v) => {
                        self.hymns[i].videos = v.iter().map(pair).collect();
                        out.push(Act::SongsCard(json!({ "key": k, "op": "youtube", "youtube": { "state": "found", "videos": v } })));
                        self.hymn_to_phone(i, out);
                    }
                    Err(_) => out.push(Act::SongsCard(json!({ "key": k, "op": "youtube", "youtube": { "state": "error", "videos": [] } }))),
                }
            }
            Yt::Song { id } => {
                let k = format!("l:{id}");
                match res {
                    Ok(v) if v.is_empty() => out.push(Act::SongCard(json!({ "key": k, "op": "no-video" }))),
                    Ok(mut v) => {
                        v.truncate(if self.old { 1 } else { VIDEOS });
                        self.song_card_videos(id, v, out);
                    }
                    Err(_) => out.push(Act::SongCard(json!({ "key": k, "op": "youtube-error" }))),
                }
            }
        }
    }

    /// songCardAgain(s, src, heard) (app.js 2516-2537): a song heard again that has its card still: that card back at
    /// the top, with the slide and words heard now, on the phone too; at most every 30 s, or 8 s when another song's card came
    /// on top of it (26 Dec 2026: a wrong one, perhaps, or they went back to this one). -> whether the song has its card
    pub(crate) fn song_card_again(&mut self, s: &Song, src: i64, heard: &str, out: &mut Vec<Act>) -> bool {
        let Some((which, key)) = self.ly_card_key(s.id) else { return false };
        let now = self.now();
        let again_at = match &which {
            LyCard::Song => self.song_cards.get(&s.id).map(|c| c.again_at),
            LyCard::Hymn(k) => self.hymns.iter().find(|h| &h.key == k).map(|h| h.again_at),
        };
        let Some(again_at) = again_at else { return false };
        let song_on_top = !self.old && self.top.as_ref().is_some_and(|t| t.starts_with("l:") || t.starts_with("h:"));
        if self.top.as_deref() == Some(key.as_str()) || now - again_at < if song_on_top { 8000.0 } else { 30000.0 } {
            return true;
        }
        let (opt, chorus) = conv::song_opt(s, src);
        let line = format!("Heard again: “{}”{}", conv::clip90(heard), if chorus { ", the chorus" } else { "" });
        self.top = Some(key.clone());
        match which {
            LyCard::Song => {
                if let Some(c) = self.song_cards.get_mut(&s.id) {
                    c.again_at = now;
                }
                out.push(Act::SongCard(json!({ "key": key, "op": "again", "song": opt, "heard": line, "time": now })));
                if let Some(c) = self.song_cards.get_mut(&s.id) {
                    c.at = src;
                    c.said = heard.to_string();
                }
                self.song_to_phone(s.id, out);
            }
            LyCard::Hymn(k) => {
                let Some(i) = self.hymns.iter().position(|h| h.key == k) else { return false };
                self.hymns[i].again_at = now;
                self.hymns[i].src = Some(src);
                out.push(Act::SongsCard(json!({ "key": key, "op": "again", "song": opt, "heard": line, "time": now })));
                self.hymn_to_phone(i, out);
            }
        }
        out.push(Act::Post("/api/card".into(), json!({ "label": s.title, "labelEn": format!("Song: {}", s.title), "source": "lyrics", "again": true })));
        true
    }

    /// addSongCard(s, src, heard, via) (app.js 2539-2572): a song's card: its slide heard, PowerPoint, its videos. verse: it
    /// comes beside a verse's card, from the same words: YouTube is not searched for it (fifteen times in a sermon), only
    /// what is here
    pub(crate) fn add_song_card(&mut self, s: &Song, src: i64, heard: &str, via: Option<&str>, verse: bool, out: &mut Vec<Act>) {
        let now = self.now();
        let key = format!("l:{}", s.id);
        self.ly_card_el.insert(s.id, LyCard::Song);
        self.song_cards.insert(s.id, SongCardSt { at: src, said: heard.to_string(), videos: Vec::new(), again_at: 0.0 });
        let (opt, chorus) = conv::song_opt(s, src);
        let meta = [s.author.as_str(), "Song lyrics"].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" · ");
        self.top = Some(key.clone());
        let mut card = json!({ "key": key, "op": "new", "song": opt, "meta": meta,
            "heard": format!("Heard: “{}”{}", conv::clip90(heard), if chorus { ", the chorus" } else { "" }), "time": now });
        let mut body = json!({ "label": s.title, "labelEn": format!("Song: {}", s.title), "source": "lyrics" });
        if let Some(v) = via {
            card["via"] = json!(v);
            body["via"] = json!(v);
        }
        if verse {
            card["beside"] = json!(true);
        }
        out.push(Act::SongCard(card));
        out.push(Act::Post("/api/card".into(), body)); // (the log: for checking afterwards)
        self.song_to_phone(s.id, out);
        // songVideo(title): ours (our playlists, then the video database, by its title), else YouTube's
        let ours = if self.old {
            let w = words_of_title(&s.title);
            self.mine.as_ref().and_then(|m| m.lookup(&w, Some(3), false).into_iter().next()).or_else(|| self.db.lookup(&w, Some(3), false).into_iter().next()).into_iter().collect()
        } else {
            self.best_videos(Some(&s.title), Some(s.id), Vec::new())
        };
        if ours.is_empty() && verse {
            out.push(Act::SongCard(json!({ "key": key, "op": "not-asked" })));
        } else if ours.is_empty() {
            self.ask_youtube(Yt::Song { id: s.id }, s.title.clone());
        } else {
            let list = ours.iter().map(|m| conv::vid_json(&conv::vid_of(&m.video, self.vids.get(&m.video.id)))).collect();
            self.song_card_videos(s.id, list, out);
        }
    }
    /// a song card's videos are known: on the card, and in the phone's Found list
    fn song_card_videos(&mut self, id: i64, list: Vec<Value>, out: &mut Vec<Act>) {
        let text = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(c) = self.song_cards.get_mut(&id) {
            c.videos = list.iter().map(|x| (text(x, "id"), text(x, "title"))).collect();
        }
        self.song_to_phone(id, out);
        out.push(Act::SongCard(json!({ "key": format!("l:{id}"), "op": "video", "video": list.first(), "videos": list })));
    }
    /// the song card's toPhone(): the phone's Found list: PowerPoint, and Video once found
    fn song_to_phone(&self, id: i64, out: &mut Vec<Act>) {
        let Some(c) = self.song_cards.get(&id) else { return };
        let title = self.lyrics.as_ref().and_then(|l| l.get(id)).map(|s| s.title.clone()).unwrap_or_default();
        out.push(Act::Post(
            "/api/found/song".into(),
            json!({ "key": format!("l:{id}"), "heard": c.said, "how": "sung", "lyric": { "id": id, "title": title, "src": c.at }, "songs": pairs_json(&c.videos) }),
        ));
    }
}
