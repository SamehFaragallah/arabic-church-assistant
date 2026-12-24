//! Reading YouTube with no API key, the way its own pages do: a playlist's titles (its page and its "load more"s, or
//! its feed), a video's title, a channel's uploads, the feed of a list's newest videos, and search.
use crate::http;
use crate::js::{self, truthy};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;

pub const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
/// The real address; `YouTube::base` replaces it (tests).
pub const YOUTUBE: &str = "https://www.youtube.com";
const PAGE_HEADERS: [(&str, &str); 3] =
    [("User-Agent", UA), ("Accept-Language", "ar,en;q=0.8"), ("Cookie", "CONSENT=YES+1; SOCS=CAI")];

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new(&$pat).expect("a fixed pattern"));
    };
}
// (JS's \w and \b without the u flag are ASCII; its \s is the class in js.rs)
re!(LIST_ID, r"[?&]list=([A-Za-z0-9_-]{10,})");
re!(VIDEO_ID, r"(?:youtu\.be/|[?&]v=|/shorts/|/embed/|/live/)([A-Za-z0-9_-]{11})");
re!(BARE_ID, r"^[A-Za-z0-9_-]{11}$");
re!(CHANNEL_LINK, {
    let not = format!(r"[^/?#{}]", &js::WS_CLASS[1..js::WS_CLASS.len() - 1]);
    format!(r"(?i)youtube\.com/(@{not}+|channel/UC[0-9A-Za-z_-]{{22}}|c/{not}+|user/{not}+)")
});
re!(CHANNEL_ID, r"channel/(UC[0-9A-Za-z_-]{22})");
re!(CANONICAL, r#"<link rel="canonical" href="https://www\.youtube\.com/channel/(UC[0-9A-Za-z_-]{22})""#);
re!(EXTERNAL_ID, r#""externalId":"(UC[0-9A-Za-z_-]{22})""#);
re!(CHANNEL_ID_JSON, r#""channelId":"(UC[0-9A-Za-z_-]{22})""#);
re!(OG_TITLE, r#"<meta property="og:title" content="([^"]*)""#);
re!(CLIENT_VERSION, r#""INNERTUBE_CLIENT_VERSION":"([^"]+)""#);
re!(API_KEY, r#""INNERTUBE_API_KEY":"([^"]+)""#);
re!(GONE, r"(?i-u)^\[(Deleted|Private) video\]$");
re!(PRIVATE, r"(?i)does not exist|private|غير متاح|غير موجود");
re!(FEED_ENTRY, r"(?s)<entry>.*?<yt:videoId>([^<]+)</yt:videoId>.*?<title>([^<]*)</title>.*?</entry>");
re!(FEED_TITLE, r"<title>([^<]*)</title>");
// A video with the words on the screen and the music to sing with, the kind a church plays to sing along, told by its
// title or its channel: «كلمة ولحن», «كلمات», «موسيقى», «توزيع», lyrics, karaoke… A singer's own recording says none of
// them. (29 Nov: "I only want to see things that are lyrics and music.") The consoles show these first.
re!(LYRICS_MUSIC, r"كلمه ولحن|لحن وكلمه|كلمات|موسيق|توزيع|كاريوكي|lyric|karaoke|instrumental|(?-u:\b)music(?-u:\b)|word ?& ?melody");

/// A playlist's id in a link (`...list=PL...`).
pub fn playlist_id_from(url: &str) -> Option<String> {
    LIST_ID.captures(url).map(|c| c[1].to_string())
}
/// A video's id in a link (youtu.be, watch, shorts, embed, live), or the id itself.
pub fn video_id_from(url: &str) -> Option<String> {
    if let Some(c) = VIDEO_ID.captures(url) {
        return Some(c[1].to_string());
    }
    let t = js::trim(url);
    BARE_ID.is_match(t).then(|| t.to_string())
}
/// A channel link (youtube.com/@name, /channel/UC…, /c/name, /user/name): its uploads are a playlist of their own, "UU…"
pub fn channel_link_from(url: &str) -> Option<String> {
    CHANNEL_LINK.captures(url).map(|c| format!("https://www.youtube.com/{}", &c[1]))
}

/// The JSON object that follows `marker` in an HTML page (brace matching, string-aware).
pub fn json_after(html: &str, marker: &str) -> Option<Value> {
    let i = html.find(marker)?;
    let start = i + html[i..].find('{')?;
    let b = html.as_bytes();
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    for (j, &ch) in b.iter().enumerate().skip(start) {
        if in_str {
            if esc {
                esc = false;
            } else if ch == b'\\' {
                esc = true;
            } else if ch == b'"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return parse_lenient(&html[start..=j]);
                }
            }
            _ => {}
        }
    }
    None
}
/// `JSON.parse`, which also takes a half of a surrogate pair written as `\uD83D` (cut titles): here it becomes U+FFFD.
pub fn parse_lenient(s: &str) -> Option<Value> {
    match serde_json::from_str(s) {
        Ok(v) => Some(v),
        Err(_) if s.contains("\\u") => serde_json::from_str(&mend_surrogates(s)).ok(),
        Err(_) => None,
    }
}
fn mend_surrogates(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |i: usize| -> Option<u16> { s.get(i..i + 4).and_then(|h| u16::from_str_radix(h, 16).ok()) };
    let mut out = String::with_capacity(s.len());
    let (mut i, mut last, mut in_str) = (0, 0, false);
    while i < b.len() {
        match b[i] {
            b'"' => in_str = !in_str,
            b'\\' if in_str => {
                if b.get(i + 1) == Some(&b'u') {
                    if let Some(u) = hex(i + 2) {
                        let paired = (0xD800..0xDC00).contains(&u)
                            && b.get(i + 6) == Some(&b'\\')
                            && b.get(i + 7) == Some(&b'u')
                            && hex(i + 8).is_some_and(|l| (0xDC00..0xE000).contains(&l));
                        if paired {
                            i += 12;
                            continue;
                        }
                        if (0xD800..0xE000).contains(&u) {
                            out.push_str(&s[last..i]);
                            out.push_str("\\uFFFD");
                            i += 6;
                            last = i;
                            continue;
                        }
                    }
                }
                i += 2;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out.push_str(&s[last.min(s.len())..]);
    out
}

/// YouTube's text: a string, `simpleText`, `content` or `runs`.
pub fn yt_text(t: Option<&Value>) -> String {
    match t {
        None => String::new(),
        Some(v) if !truthy(v) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => {
            if let Some(x) = v.get("simpleText").filter(|x| truthy(x)) {
                return js::string(x);
            }
            if let Some(x) = v.get("content").filter(|x| truthy(x)) {
                return js::string(x);
            }
            match v.get("runs") {
                Some(Value::Array(runs)) => runs
                    .iter()
                    .map(|r| match r.get("text") {
                        None | Some(Value::Null) => String::new(),
                        Some(t) => js::string(t),
                    })
                    .collect(),
                _ => String::new(),
            }
        }
    }
}

/// A video of a playlist: `{ id, title, duration }`
#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub duration: String,
}
impl Video {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "title": self.title, "duration": self.duration })
    }
}

/// `a || b` on two of an object's fields
fn either<'a>(n: &'a Value, a: &str, b: &str) -> Option<&'a Value> {
    match n.get(a) {
        Some(x) if truthy(x) => Some(x),
        _ => n.get(b),
    }
}

fn token_in(n: &Value) -> Option<String> {
    match n {
        Value::Object(m) => {
            if let Some(Value::String(t)) = m.get("token") {
                if !t.is_empty() {
                    return Some(t.clone());
                }
            }
            js::keys(m).into_iter().find_map(|k| token_in(&m[k]))
        }
        Value::Array(a) => a.iter().find_map(token_in),
        _ => None,
    }
}

/// Walks YouTube's page data collecting videos (old and new page layouts) and the "load more" tokens, in the order they
/// are on the page (a page can hold two: the first, at the end of the list of videos, is the one that brings more).
pub fn collect_videos(node: &Value, out: &mut Vec<Video>, seen: &mut HashSet<String>) -> Vec<String> {
    let mut tokens = Vec::new();
    visit(node, out, seen, &mut tokens);
    tokens
}
fn visit(n: &Value, out: &mut Vec<Video>, seen: &mut HashSet<String>, tokens: &mut Vec<String>) {
    let m = match n {
        Value::Array(a) => {
            for x in a {
                visit(x, out, seen, tokens);
            }
            return;
        }
        Value::Object(m) => m,
        _ => return,
    };
    if let Some(r) = either(n, "playlistVideoRenderer", "playlistPanelVideoRenderer").filter(|r| truthy(r)) {
        if let Some(vid) = r.get("videoId").filter(|v| truthy(v)) {
            let title = yt_text(r.get("title"));
            let id = js::string(vid);
            if !title.is_empty() && r.get("isPlayable") != Some(&Value::Bool(false)) && !GONE.is_match(&title) && !seen.contains(&id) {
                seen.insert(id.clone());
                out.push(Video { id, title, duration: yt_text(r.get("lengthText")) });
            }
        }
    }
    if let Some(lv) = m.get("lockupViewModel").filter(|v| truthy(v)) {
        if let Some(cid) = lv.get("contentId").filter(|v| truthy(v)) {
            let kind = lv.get("contentType").filter(|v| truthy(v)).map_or_else(|| "VIDEO".to_string(), js::string);
            if kind.contains("VIDEO") {
                let md = match lv.get("metadata") {
                    Some(x) if truthy(x) => x.get("lockupMetadataViewModel"),
                    _ => None,
                };
                let title = md.filter(|x| truthy(x)).map(|x| yt_text(x.get("title"))).unwrap_or_default();
                let id = js::string(cid);
                if !title.is_empty() && !seen.contains(&id) {
                    seen.insert(id.clone());
                    out.push(Video { id, title, duration: String::new() });
                }
            }
        }
    }
    if let Some(c) = either(n, "continuationItemRenderer", "continuationItemViewModel").filter(|c| truthy(c)) {
        if let Some(t) = token_in(c) {
            if !tokens.contains(&t) {
                tokens.push(t);
            }
        }
    }
    for k in js::keys(m) {
        if !matches!(k.as_str(), "playlistVideoRenderer" | "lockupViewModel" | "continuationItemRenderer" | "continuationItemViewModel") {
            visit(&m[k], out, seen, tokens);
        }
    }
}

/// The playlist's title on its page ('' when the page does not say: the old code stopped at the first part missing).
pub fn playlist_title_from(data: &Value) -> String {
    // (`a.b` on null or undefined threw, and the whole try gave '')
    fn get<'a>(v: Option<&'a Value>, k: &str) -> Option<Option<&'a Value>> {
        match v {
            None | Some(Value::Null) => None,
            Some(x) => Some(x.get(k)),
        }
    }
    fn first(data: &Value) -> Option<String> {
        let t = yt_text(get(get(get(Some(data), "metadata")?, "playlistMetadataRenderer")?, "title")?);
        if !t.is_empty() {
            return Some(t);
        }
        let header = get(Some(data), "header")?;
        let t = yt_text(get(get(header, "playlistHeaderRenderer")?, "title")?);
        if !t.is_empty() {
            return Some(t);
        }
        Some(yt_text(get(get(header, "pageHeaderRenderer")?, "pageTitle")?))
    }
    first(data).unwrap_or_default()
}

/// `&amp;` and the others in a feed's text (in this order, as the old code did them)
pub fn xml_text(s: &str) -> String {
    s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'")
}
/// The entries of YouTube's feed of a list (its newest 15 videos): (id, title as written in the feed).
pub fn feed_entries(xml: &str) -> Vec<(String, String)> {
    FEED_ENTRY.captures_iter(xml).map(|c| (c[1].to_string(), c[2].to_string())).collect()
}

/// Arabic folded for the words-and-music check: no tashkeel or tatweel, one alef, ya for alef maqsura, ha for ta marbuta.
pub fn ar_fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' => {}
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ى' => out.push('ي'),
            'ة' => out.push('ه'),
            _ => out.push(c),
        }
    }
    out.to_lowercase()
}
/// A video with words and music to sing along with (by its title or channel).
pub fn is_lyrics_music(title: &str, channel: &str) -> bool {
    LYRICS_MUSIC.is_match(&ar_fold(title)) || LYRICS_MUSIC.is_match(&ar_fold(channel))
}

/// A playlist as read from YouTube. `partial`: only its newest 15, from the feed.
#[derive(Clone, Debug)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub videos: Vec<Video>,
    pub partial: bool,
}

/// A search result: `{ id, title, duration, channel, lyrics }`
#[derive(Clone, Debug)]
pub struct Found {
    pub id: String,
    pub title: String,
    pub duration: String,
    pub channel: String,
    pub lyrics: bool,
}
/// What a search gives: `{ videos, corrected }`
#[derive(Clone, Debug)]
pub struct Search {
    pub videos: Vec<Found>,
    pub corrected: Option<String>,
}
impl Search {
    pub fn to_json(&self) -> Value {
        let videos: Vec<Value> = self
            .videos
            .iter()
            .map(|v| json!({ "id": v.id, "title": v.title, "duration": v.duration, "channel": v.channel, "lyrics": v.lyrics }))
            .collect();
        json!({ "videos": videos, "corrected": self.corrected })
    }
}

/// YouTube as this app reads it. `base` is its address (`https://www.youtube.com`; a stand-in's in tests).
#[derive(Clone, Debug)]
pub struct YouTube {
    pub base: String,
    /// before a search is asked again (400 ms)
    pub search_again_after: Duration,
}
impl Default for YouTube {
    fn default() -> Self {
        YouTube { base: YOUTUBE.into(), search_again_after: Duration::from_millis(400) }
    }
}

impl YouTube {
    /// A link to youtube.com as this `base` has it.
    pub fn url(&self, link: &str) -> String {
        match link.strip_prefix(YOUTUBE) {
            Some(rest) => format!("{}{rest}", self.base),
            None => link.to_string(),
        }
    }

    /// A playlist's videos: its page (+ "load more" for long playlists, at most `max_pages` of them; 0: 25), else
    /// YouTube's feed (only the newest 15 videos, but very reliable).
    pub fn fetch_playlist(&self, list_id: &str, max_pages: usize) -> Result<Playlist, String> {
        let mut last_err = match self.playlist_page(list_id, if max_pages == 0 { 25 } else { max_pages }) {
            Ok(Ok(pl)) => return Ok(pl),
            Ok(Err(why)) | Err(why) => Some(why),
        };
        match self.playlist_feed(list_id) {
            Ok(Some(pl)) => return Ok(pl),
            Ok(None) => {}
            Err(e) => last_err = last_err.or(Some(e)),
        }
        Err(format!(
            "Could not read that playlist from YouTube ({}). Make sure it is Public or Unlisted and that this PC is online.",
            last_err.as_deref().unwrap_or("unknown error")
        ))
    }

    /// Ok(Err(why)): the page was read and had no videos.
    fn playlist_page(&self, list_id: &str, max_pages: usize) -> Result<Result<Playlist, String>, String> {
        let res = http::get(&format!("{}/playlist?list={list_id}&hl=ar", self.base), 25000, &PAGE_HEADERS)?;
        if !res.ok() {
            return Err(format!("HTTP {}", res.status));
        }
        let html = res.text();
        let data = json_after(&html, "var ytInitialData = ")
            .or_else(|| json_after(&html, "window[\"ytInitialData\"] = "))
            .or_else(|| json_after(&html, "ytInitialData = "))
            .ok_or("could not read the page")?;
        let alert = match data.get("alerts") {
            Some(a) if truthy(a) => serde_json::to_string(a).unwrap_or_default(),
            _ => "\"\"".to_string(),
        };
        let version = CLIENT_VERSION.captures(&html).map_or("2.20250101.00.00".to_string(), |c| c[1].to_string());
        let key = API_KEY.captures(&html).map(|c| c[1].to_string());
        let browse = format!(
            "{}/youtubei/v1/browse?prettyPrint=false{}",
            self.base,
            key.map(|k| format!("&key={k}")).unwrap_or_default()
        );
        let mut headers = vec![("Content-Type", "application/json")];
        headers.extend(PAGE_HEADERS);
        let mut videos = Vec::new();
        let mut seen = HashSet::new();
        let mut tokens = collect_videos(&data, &mut videos, &mut seen);
        let mut page = 0;
        while !tokens.is_empty() && page < max_pages {
            let mut next = Vec::new();
            for token in &tokens {
                // the "load more" that brings videos is the one to follow
                let had = videos.len();
                let body = json!({ "context": { "client": { "clientName": "WEB", "clientVersion": version, "hl": "ar" } }, "continuation": token });
                let body = serde_json::to_vec(&body).unwrap_or_default();
                let mut r: Option<http::Answer> = None;
                for _ in 0..2 {
                    if r.as_ref().is_some_and(http::Answer::ok) {
                        break;
                    }
                    r = http::post(&browse, 25000, &headers, &body).ok();
                }
                let Some(r) = r.filter(http::Answer::ok) else { continue };
                // (an answer that is not JSON stopped the reading of the page, as it did)
                let more = collect_videos(&r.json()?, &mut videos, &mut seen);
                if videos.len() > had {
                    next = more;
                    break;
                }
            }
            tokens = next;
            page += 1;
        }
        if !videos.is_empty() {
            let title = playlist_title_from(&data);
            return Ok(Ok(Playlist {
                id: list_id.to_string(),
                title: if title.is_empty() { "YouTube playlist".into() } else { title },
                videos,
                partial: false,
            }));
        }
        Ok(Err(if PRIVATE.is_match(&alert) { "the playlist is private or does not exist" } else { "no videos found on the page" }.into()))
    }

    fn playlist_feed(&self, list_id: &str) -> Result<Option<Playlist>, String> {
        let res = http::get(&format!("{}/feeds/videos.xml?playlist_id={list_id}", self.base), 20000, &PAGE_HEADERS)?;
        if !res.ok() {
            return Err(format!("HTTP {}", res.status));
        }
        let xml = res.text();
        let videos: Vec<Video> =
            feed_entries(&xml).into_iter().map(|(id, t)| Video { id, title: xml_text(&t), duration: String::new() }).collect();
        if videos.is_empty() {
            return Ok(None);
        }
        let title = FEED_TITLE.captures(&xml).map(|c| c[1].to_string()).filter(|t| !t.is_empty());
        Ok(Some(Playlist {
            id: list_id.to_string(),
            title: xml_text(title.as_deref().unwrap_or("YouTube playlist")),
            videos,
            partial: true,
        }))
    }

    /// The feed of a list's newest 15 videos (the answer whatever its status).
    pub fn feed(&self, list_id: &str) -> Result<http::Answer, String> {
        let url = format!("{}/feeds/videos.xml?playlist_id={}", self.base, js::encode_uri_component(list_id));
        http::get(&url, 20000, &[("User-Agent", UA)])
    }

    /// A single video's title (YouTube's oEmbed).
    pub fn fetch_video_title(&self, video_id: &str) -> Result<Video, String> {
        let watch = js::encode_uri_component(&format!("https://www.youtube.com/watch?v={video_id}"));
        let res = http::get(&format!("{}/oembed?url={watch}&format=json", self.base), 15000, &[("User-Agent", UA)])?;
        if !res.ok() {
            return Err(format!("YouTube could not find that video (HTTP {})", res.status));
        }
        let j = res.json()?;
        let title = j.get("title").filter(|t| truthy(t)).map_or_else(|| video_id.to_string(), js::string);
        Ok(Video { id: video_id.to_string(), title, duration: String::new() })
    }

    /// A channel's uploads list ("UU…") and its name, from its page.
    pub fn channel_uploads(&self, link: &str) -> Result<(String, String), String> {
        let mut id = CHANNEL_ID.captures(link).map(|c| c[1].to_string());
        let res = http::get(&format!("{}?hl=ar", self.url(link)), 25000, &PAGE_HEADERS)?;
        if !res.ok() {
            return Err(format!("YouTube could not open that channel (HTTP {})", res.status));
        }
        let html = res.text();
        if id.is_none() {
            id = [&*CANONICAL, &*EXTERNAL_ID, &*CHANNEL_ID_JSON].iter().find_map(|r| r.captures(&html)).map(|c| c[1].to_string());
        }
        let id = id.ok_or("Could not find that channel on YouTube. Copy the link of its page (youtube.com/@name).")?;
        let title = OG_TITLE.captures(&html).map(|c| c[1].to_string()).unwrap_or_default();
        let title = title.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'");
        Ok((format!("UU{}", &id[2..]), title))
    }

    /// Searches YouTube the way its own page does (no API key): the results are in the page's data.
    /// (YouTube sometimes answers with a page that has no results in it: then it is asked once more. When it has nothing
    /// for the words but knows better words, it is asked for those, and `corrected` says which: 29 Nov, «حبيبي سباني بحبك
    /// سباني», misheard, had nothing, and YouTube asked "Did you mean «حبيبي سباني بحبه سباني»?")
    pub fn search(&self, q: &str) -> Result<Search, String> {
        let mut r = self.search_once(q)?;
        if r.0.is_empty() && r.1.is_none() {
            std::thread::sleep(self.search_again_after);
            r = self.search_once(q)?;
        }
        let (videos, corrected, shown) = r;
        if videos.is_empty() {
            if let Some(c) = corrected.clone().filter(|c| c != q) {
                let again = self.search_once(&c)?;
                return Ok(Search { videos: again.0, corrected: Some(c) });
            }
        }
        Ok(Search { videos, corrected: if shown { corrected } else { None } })
    }

    /// One search: (videos, "Did you mean …" / "Showing results for …", whether it was the second).
    fn search_once(&self, q: &str) -> Result<(Vec<Found>, Option<String>, bool), String> {
        let url = format!("{}/results?search_query={}&sp=EgIQAQ%253D%253D", self.base, js::encode_uri_component(q));
        let res = http::get(&url, 20000, &PAGE_HEADERS)?;
        if !res.ok() {
            return Err(format!("HTTP {}", res.status));
        }
        let data = json_after(&res.text(), "var ytInitialData = ").unwrap_or_else(|| json!({}));
        let mut s = SearchWalk { out: Vec::new(), seen: HashSet::new(), corrected: None, shown: false };
        s.visit(&data);
        s.out.retain(|v| !v.title.is_empty());
        Ok((s.out, s.corrected, s.shown))
    }
}

struct SearchWalk {
    out: Vec<Found>,
    seen: HashSet<String>,
    corrected: Option<String>,
    shown: bool,
}
impl SearchWalk {
    fn visit(&mut self, n: &Value) {
        let m = match n {
            Value::Array(a) => {
                for x in a {
                    self.visit(x);
                }
                return;
            }
            Value::Object(m) => m,
            _ => return,
        };
        if let Some(fix) = either(n, "didYouMeanRenderer", "showingResultsForRenderer").filter(|f| truthy(f)) {
            if self.corrected.is_none() {
                let e = match fix.get("correctedQueryEndpoint") {
                    Some(x) if truthy(x) => x.get("searchEndpoint"),
                    _ => None,
                };
                let q = match e.filter(|e| truthy(e)).and_then(|e| e.get("query")).filter(|q| truthy(q)) {
                    Some(q) => js::string(q),
                    None => yt_text(fix.get("correctedQuery")),
                };
                let q = js::trim(&q).to_string();
                self.corrected = (!q.is_empty()).then_some(q);
                self.shown = m.get("showingResultsForRenderer").is_some_and(truthy);
            }
        }
        if let Some(r) = m.get("videoRenderer").filter(|r| truthy(r)) {
            if let Some(vid) = r.get("videoId").filter(|v| truthy(v)) {
                let id = js::string(vid);
                if !self.seen.contains(&id) && self.out.len() < 25 {
                    self.seen.insert(id.clone());
                    let title = yt_text(r.get("title"));
                    let channel = yt_text(either(r, "ownerText", "longBylineText"));
                    let lyrics = is_lyrics_music(&title, &channel);
                    self.out.push(Found { id, title, duration: yt_text(r.get("lengthText")), channel, lyrics });
                }
            }
        }
        for k in js::keys(m) {
            if k != "videoRenderer" {
                self.visit(&m[k]);
            }
        }
    }
}
