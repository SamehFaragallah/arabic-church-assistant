//! The songs' words (app.js 2102-2497): the screen's song told to the song clock, the slides it moves on, what each slide
//! is sung like (songPatterns, learnSlide), and the songs heard (lyricsHeard, songCardEarly).
use crate::{AutoBrain, ClockMoveAt, LyCard, LyOn, conv, int};
use aca_console::Act;
use aca_console::model::{Song, VRef, truthy};
use aca_director::{CardSource, Finished};
use aca_songs::{SongClock, SongHit, SongPatterns};
use aca_songs::clock::SongPattern;
use aca_songs::clock::{Overall, Rates};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

/// Math.round(x * 1000) / 1000 of a rate (positive)
fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
/// / ×\d+\s*$/: a line sung more than once
fn marked(l: &str) -> bool {
    let t = l.trim_end_matches(aca_text::util::is_js_space);
    let digits = t.len() - t.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    digits > 0 && t[..t.len() - digits].ends_with(" ×")
}

impl AutoBrain {
    /// onScreenState (app.js 1353-1415), the parts that are not drawing
    pub(crate) fn on_screen_state(&mut self, s: &Value, out: &mut Vec<Act>) {
        let now = self.now();
        self.last_screen = Some(s.clone());
        let kind = s.get("type").and_then(Value::as_str).unwrap_or("");
        if let Some(d) = self.director.as_mut() {
            let r = s.get("ref").and_then(VRef::from_json).map(|r| conv::show_ref(&r));
            d.on_screen(kind, r, truthy(s.get("back")));
        }
        self.effects(out);
        let video = s.get("video").filter(|v| kind == "video" && truthy(Some(v)));
        let song = s.get("song").filter(|v| kind == "lyrics" && truthy(Some(v)));
        let before = self.ly_on.clone();
        let before_at = self.ly_up_at;
        self.ly_on = song.map(|x| LyOn { id: int(x.get("id")).unwrap_or(0), slide: int(x.get("slide")).unwrap_or(0), total: int(x.get("total")).unwrap_or(0) });
        let same = match (&before, &self.ly_on) {
            (Some(b), Some(n)) => b.id == n.id && b.slide == n.slide,
            _ => false,
        };
        if !same {
            self.ly_up_at = now / 1000.0;
        }
        if let Some(b) = before {
            if self.ly_up_at != before_at {
                self.learn_slide(&b, before_at, s, out); // (before the clock hears of the move)
            }
        }
        let up = self.ly_on.clone();
        self.clock_screen(up.as_ref());
        let was = self.playing.clone();
        self.playing = video.and_then(|v| v.get("id")).and_then(Value::as_str).map(str::to_string);
        if let Some(w) = was {
            if Some(&w) != self.playing.as_ref() {
                self.last_played.insert(w, now);
                self.hymn_talk = now; // (after one hymn the next is often only named)
            }
        }
    }

    /// songPatterns(passes) (app.js 2116-2142): each song's slides as they are sung, from the song database (lyrics.json's
    /// passes) and this church's own singing (data\slide-passes.json, counted twice); over all the database's songs, how
    /// often a slide is sung again after its 1st, 2nd and 3rd time, with «×N» in it or not
    pub(crate) fn song_patterns(&mut self, passes: Option<&Value>) {
        if let Some(p) = passes {
            self.ly_passes = p.clone();
        }
        let Some(lyrics) = self.lyrics.clone() else { return };
        let mut songs: HashMap<String, SongPattern> = HashMap::new();
        let mut cnt = [[0u64; 6]; 2]; // marked, unmarked: (sung a 1st time, again; a 2nd, again; …)
        let mut add = |id: String, key: String, list: Vec<f64>| {
            songs.entry(id).or_default().slides.entry(key).or_default().extend(list);
        };
        if let Some(m) = self.ly_passes.as_object() {
            for (sid, list) in m {
                let n = conv::js_num(Some(&Value::String(sid.clone())));
                let Some(s) = (n.is_finite() && n.fract() == 0.0).then(|| lyrics.get(n as i64)).flatten() else { continue };
                let Some(list) = list.as_array() else { continue };
                let flat: Vec<&Vec<String>> = s.verses.iter().flat_map(|v| v.1.iter()).collect();
                let mut seen: Vec<String> = Vec::new();
                for item in list {
                    let k = item.get(0).map(|k| conv::js_num(Some(k))).unwrap_or(f64::NAN);
                    let lines = (k.is_finite() && k >= 0.0 && k.fract() == 0.0).then(|| flat.get(k as usize).copied()).flatten();
                    let times = item.get(1).and_then(Value::as_array);
                    let (Some(lines), Some(times)) = (lines, times) else { continue };
                    let key = SongClock::slide_key(lines);
                    if seen.contains(&key) {
                        continue; // (the same words twice in the song: one slide)
                    }
                    seen.push(key.clone());
                    let times: Vec<f64> = times.iter().map(|x| conv::js_num(Some(x))).collect();
                    add(s.id.to_string(), key, times.clone());
                    let c = &mut cnt[if lines.iter().any(|l| marked(l)) { 0 } else { 1 }];
                    for x in times {
                        for n in 1..=3usize {
                            if x >= n as f64 {
                                c[2 * n - 2] += 1;
                                if x > n as f64 {
                                    c[2 * n - 1] += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(cs) = self.church_passes.as_ref().and_then(|c| c.get("songs")).and_then(Value::as_object) {
            for (id, c) in cs {
                for (key, times) in c.get("slides").and_then(Value::as_object).into_iter().flatten() {
                    if let Some(t) = times.as_array() {
                        add(id.clone(), key.clone(), t.iter().flat_map(|x| [conv::js_num(Some(x)); 2]).collect());
                    }
                }
            }
        }
        let rate = |c: &[u64; 6]| Rates {
            again1: (c[0] != 0).then(|| round3(c[1] as f64 / c[0] as f64)),
            again2: (c[2] != 0).then(|| round3(c[3] as f64 / c[2] as f64)),
            again3: (c[4] != 0).then(|| round3(c[5] as f64 / c[4] as f64)),
            n: Some(c[0] as f64),
        };
        let p = SongPatterns { songs, overall: Some(Overall { marked: Some(rate(&cnt[0])), unmarked: Some(rate(&cnt[1])) }) };
        self.set_patterns(Arc::new(p));
    }
    fn set_patterns(&mut self, p: Arc<SongPatterns>) {
        self.song_clock.patterns = Some(p.clone());
        self.patterns = Some(p);
    }

    /// learnSlide(before, at, s) (app.js 2148-2160): a person moving a song on says the slide before was sung to its end;
    /// how many times in a row it was sung is kept for that song (data\slide-passes.json) and used from the next time
    fn learn_slide(&mut self, before: &LyOn, at: f64, s: &Value, out: &mut Vec<Act>) {
        let Some(lyrics) = self.lyrics.clone() else { return };
        let by = s.get("by").and_then(Value::as_str).unwrap_or("");
        if self.song_clock.id != Some(before.id) || !matches!(by, "operator" | "arrows" | "phone" | "card" | "search" | "history") {
            return;
        }
        let song = s.get("song").filter(|v| truthy(Some(v)));
        let same = s.get("type").and_then(Value::as_str) == Some("lyrics") && song.is_some_and(|x| int(x.get("id")) == Some(before.id));
        if same {
            if song.and_then(|x| int(x.get("slide"))).unwrap_or(0) <= before.slide {
                return;
            }
        } else if before.slide != before.total - 1 {
            return;
        }
        if self.now() / 1000.0 - at < 4.0 {
            return;
        }
        let Ok(k) = usize::try_from(before.slide) else { return };
        let r = self.song_clock.passes_of(k, at - 10.0);
        let key = self.song_clock.keys.get(k).cloned().filter(|k| !k.is_empty());
        let title = lyrics.get(before.id).map(|s| s.title.clone());
        let (Some(r), Some(key), Some(title)) = (r, key, title) else { return };
        if r.passes < 1 || r.passes > 6 || (r.words as f64) < (3f64).max(0.4 * r.len as f64) * r.passes as f64 {
            return;
        }
        out.push(Act::Post(
            "/api/song-passes".into(),
            json!({ "song": before.id, "key": key, "passes": r.passes, "words": r.words, "title": title, "slide": before.slide }),
        ));
        let mut p = self.patterns.as_deref().cloned().unwrap_or_default();
        p.songs.entry(before.id.to_string()).or_default().slides.entry(key).or_default().extend([r.passes as f64, r.passes as f64]);
        self.set_patterns(Arc::new(p));
    }

    /// clockScreen(song) (app.js 2162-2168): the screen's song changed: a song went up, a slide was moved (by the clock,
    /// the words heard, or the arrows), or it went
    fn clock_screen(&mut self, song: Option<&LyOn>) {
        let now = self.now() / 1000.0;
        let s = song.and_then(|x| self.lyrics.as_ref().and_then(|l| l.get(x.id).cloned()).map(|s| (x.clone(), s)));
        let Some((up, s)) = s else {
            if self.song_clock.id.is_some() {
                self.song_clock.stop();
            }
            self.clock_move = None;
            return;
        };
        let by = match self.clock_move {
            Some(m) if m.id == up.id && m.slide == up.slide && now - m.t < 5.0 => m.why,
            _ => "operator",
        };
        self.clock_move = None;
        if self.song_clock.id != Some(up.id) {
            self.song_clock.start(up.id, &conv::clock_slides(&s), usize::try_from(up.slide).unwrap_or(0), now);
        } else {
            self.song_clock.moved(up.slide, now, if by == "music" { "clock" } else { by });
        }
    }

    /// clockShow (app.js 2171-2176): a slide put up by Follow the song (why: 'music' when the clock moved it on by time,
    /// 'sung' / 'back' when words heard did)
    pub(crate) fn clock_show(&mut self, id: i64, i: i64, why: &'static str, out: &mut Vec<Act>) {
        self.clock_move = Some(ClockMoveAt { id, slide: i, why, t: self.now() / 1000.0 });
        let Ok(slide) = usize::try_from(i) else { return };
        out.push(Act::Slide { song: id, slide, why: if why == "music" { "song-clock".into() } else { "sung".into() } });
    }

    /// songWords(text) (app.js 2180-2184): the words still being said, to the song clock (also with Follow off: it knows
    /// the pace when it is turned on)
    pub(crate) fn song_words(&mut self, text: &str, out: &mut Vec<Act>) {
        let Some(id) = self.ly_on.as_ref().map(|l| l.id) else { return };
        if self.song_clock.id != Some(id) {
            return;
        }
        let r = self.song_clock.words(text, self.now() / 1000.0);
        if let Some(r) = r {
            if self.clock_on() {
                self.clock_show(id, r.to as i64, r.why, out);
            }
        }
    }

    pub(crate) fn song_at(&self, hit_song: i64) -> Option<Song> {
        let l = self.lyrics.as_ref()?;
        l.songs.get(usize::try_from(hit_song).ok()?).cloned()
    }
    /// the hymn card waiting for its song (hymnPending), if it is still waiting: no song yet, made in the last 20 s
    fn pending_hymn(&self) -> Option<usize> {
        let key = self.hymn_pending.as_ref()?;
        let i = self.hymns.iter().position(|h| &h.key == key)?;
        let h = &self.hymns[i];
        (h.song.is_none() && self.now() - h.t < 20000.0).then_some(i)
    }

    /// lyricsHeard(text, seg, found, quoted) (app.js 2433-2482): a song's words in a finished sentence. line: the song it is a
    /// line of (looked for already when no song is up)
    pub(crate) fn lyrics_heard(&mut self, text: &str, seg: Option<f64>, r: &Finished, line: Option<SongHit>, out: &mut Vec<Act>) {
        let Some(lyrics) = self.lyrics.clone() else { return };
        if self.lines.is_none() {
            return;
        }
        // the verse rules found a verse (or a set prayer) in the same sentence: the Bible was what was said …
        let in_seg = |list: &[i64]| seg.is_some_and(|s| list.contains(&(s.floor() as i64)));
        let verse = !r.found.is_empty() || r.quoted || in_seg(&self.verse_segs);
        // … or a song: a verse quoted that is as plainly a line of a song has its song's card beside its own (23 Dec 2026, the
        // user: "Allow it to find both a song card and the verse card"). Not in a passage being read.
        let quoted = !self.old && !r.followed && (r.found.iter().any(|c| c.source == CardSource::Quote) || in_seg(&self.quote_segs));
        let up = self.ly_on.as_ref().and_then(|l| lyrics.by_id.get(&l.id).copied());
        if let Some(up) = up {
            let Some(s) = lyrics.songs.get(up).cloned() else { return };
            if self.song_clock.id == Some(s.id) {
                let r = self.song_clock.words(text, self.now() / 1000.0);
                self.song_clock.ended(text, None);
                if let Some(r) = r {
                    if self.clock_on() {
                        self.clock_show(s.id, r.to as i64, r.why, out);
                    }
                }
            }
            let now = self.now();
            let followed = self.lines.as_mut().map(|l| l.follow(text, now, up as i64)).unwrap_or_default();
            if !followed.is_empty() {
                if let Some(d) = self.director.as_mut() {
                    d.song_heard(); // (it is still being sung: verses stay cards meanwhile)
                }
                return;
            }
        }
        let now = self.now();
        let no_song_up = self.ly_on.is_none();
        let music = self.music_on();
        let Some(lines) = self.lines.as_mut() else { return };
        let mut hit = if no_song_up { line } else { lines.heard(text, now, false) };
        if no_song_up && verse {
            lines.let_go();
        }
        // (with a song's words on the screen as well, since 26 Dec 2026: this sentence is none of its lines)
        if (no_song_up || !self.old) && !verse && music {
            let ev = lines.evidence(text, now);
            hit = hit.or_else(|| lines.title(text)).or(ev).or_else(|| lines.searched(now));
        }
        let Some(mut hit) = hit else { return };
        // (of two songs with the same line, the one that is being sung: Psalm 103's words are in many)
        for (s, t) in [self.sung_last, self.line_last].into_iter().flatten().filter(|_| !self.old && no_song_up && music) {
            if s == hit.song || now - t >= 60000.0 {
                continue;
            }
            if let Some(f) = lines.follow(text, now, s).iter().find(|f| f.mv && Some(f.block) >= hit.block) {
                (hit.song, hit.slide) = (s, f.src);
                break;
            }
        }
        self.sing_hit(hit.song);
        self.line_last = Some((hit.song, now));
        if music {
            self.sung_last = Some((hit.song, now));
        }
        let Some(s) = self.song_at(hit.song) else { return };
        if self.ly_on.as_ref().is_some_and(|l| l.id == s.id) {
            // (heard over the sentences before: the song, not which slide)
            if let Some(d) = self.director.as_mut() {
                d.song_heard();
            }
            return;
        }
        if verse && !(quoted && hit.window == Some(false)) {
            return;
        }
        if self.song_card_again(&s, hit.slide, text, out) || now - self.ly_carded.get(&s.id).copied().unwrap_or(0.0) < 600000.0 {
            return;
        }
        self.ly_carded.insert(s.id, now);
        // a hymn announced a moment ago whose card has no song yet: this is it
        if let Some(p) = self.pending_hymn() {
            self.song_to_hymn_card(p, &s, hit.slide, out);
            return;
        }
        let via = (hit.searched == Some(true)).then_some("the sentences heard together, as the search finds them");
        self.add_song_card(&s, hit.slide, text, via, verse, out);
    }

    /// songCardEarly(text, seg) (app.js 2486-2497): words still being sung, the band playing: the song's card as soon as a
    /// line of it is plain. Also while another song is on (its words on the screen, or its video), since 26 Dec 2026: only the
    /// card comes, the slides on the screen stay as they are (`SongLines::sung`).
    pub(crate) fn song_card_early(&mut self, text: &str, seg: Option<f64>, out: &mut Vec<Act>) {
        if self.lines.is_none() || self.lyrics.is_none() || (self.old && (self.ly_on.is_some() || !self.music_on())) {
            return;
        }
        if seg.is_some_and(|s| self.verse_segs.contains(&(s.floor() as i64))) {
            return; // (a verse was found in these words: the Bible)
        }
        let now = self.now();
        let (old, on, had, band) = (self.old, self.songs_on(), self.songs_had(), self.singing_on());
        let hits = match self.lines.as_mut() {
            Some(l) if old => l.partial(text, now).into_iter().collect(),
            Some(l) => l.sung(text, now, &on, &had, band),
            None => return,
        };
        if let Some(on) = self.lines.as_ref().and_then(|l| l.sung_on()).filter(|_| !old) {
            self.sing_hit(on);
        }
        // (two songs with the same line: both have their card, the likelier one's on top)
        for hit in hits.into_iter().rev() {
            self.sing_hit(hit.song);
            let Some(s) = self.song_at(hit.song) else { continue };
            self.line_last = Some((hit.song, now));
            if self.song_card_again(&s, hit.slide, text, out) || now - self.ly_carded.get(&s.id).copied().unwrap_or(0.0) < 600000.0 {
                continue;
            }
            self.ly_carded.insert(s.id, now);
            if let Some(p) = self.pending_hymn() {
                self.song_to_hymn_card(p, &s, hit.slide, out);
                continue;
            }
            self.add_song_card(&s, hit.slide, text, None, false, out);
        }
    }

    /// the songs that are on: the one whose words are on the screen; the video's and the one heard last (a minute), as long as
    /// their card is the one at the top (else singing brings it back there)
    fn songs_on(&self) -> Vec<i64> {
        let up = self.ly_on.as_ref().and_then(|l| self.lyrics.as_ref()?.by_id.get(&l.id)).map(|&i| i as i64);
        let last = self.line_last.filter(|x| self.now() - x.1 < 60000.0).map(|x| x.0);
        let top = |i: &i64| self.top.is_some() && self.song_at(*i).and_then(|s| self.ly_card_key(s.id)).map(|k| k.1) == self.top;
        [up, self.sing_song_on().filter(top), last.filter(top)].into_iter().flatten().collect()
    }
    /// the songs that have their card, the one heard last first, then the newest
    fn songs_had(&self) -> Vec<i64> {
        let Some(l) = self.lyrics.as_ref() else { return Vec::new() };
        let mut all: Vec<(f64, i64)> =
            self.ly_card_el.keys().filter_map(|id| Some((self.ly_carded.get(id).copied().unwrap_or(0.0), *l.by_id.get(id)? as i64))).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        self.line_last.map(|x| x.0).into_iter().chain(all.into_iter().map(|x| x.1)).collect()
    }
    /// something is being sung: the band plays, or a song or a video is on the screen
    fn singing_on(&self) -> bool {
        self.music_on() || self.ly_on.is_some() || self.playing.is_some()
    }

    /// the song card (or hymn card) a song has: LyCard and its key
    pub(crate) fn ly_card_key(&self, id: i64) -> Option<(LyCard, String)> {
        match self.ly_card_el.get(&id)? {
            LyCard::Song => Some((LyCard::Song, format!("l:{id}"))),
            LyCard::Hymn(k) => Some((LyCard::Hymn(k.clone()), format!("h:{k}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::marked;
    #[test]
    fn marked_lines() {
        assert!(marked("هللويا ×2"));
        assert!(marked("هللويا ×12  "));
        assert!(!marked("هللويا ×"));
        assert!(!marked("هللويا×2"));
        assert!(!marked("هللويا"));
    }
}
