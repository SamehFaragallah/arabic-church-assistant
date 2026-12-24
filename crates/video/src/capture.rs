//! The view that takes a sound out of a YouTube video (23 Dec 2026): our own page `web/sound.html` with YouTube's player in
//! it, in a window of its own, and one more script run first in every frame (`capture.js`), which hands the page a copy of
//! the sound the player is fed. The page is watched and pressed by a person; what is chosen there the page itself gives to
//! the program's server (`/api/sounds/part`). The display's view, its page and its script are as they were.
use crate::VideoOptions;
use std::path::Path;

impl VideoOptions {
    /// The page with the video `id`, or with what YouTube has for `words` (one of them is empty), in the same browser profile
    /// as the display's videos (a sign-in counts here too).
    pub fn sound(base: &str, data: &Path, id: &str, words: &str) -> VideoOptions {
        let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(20).collect();
        let words: String = words.bytes().take(400).map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let mut o = VideoOptions::new(base, data);
        let page = format!("{}/sound.html", base.trim_end_matches('/').replacen("//127.0.0.1", "//localhost", 1));
        o.url = if id.is_empty() { format!("{page}?q={words}") } else { format!("{page}?v={id}") };
        // (tests: a stand-in for YouTube's player, on this computer)
        if let Some(p) = std::env::var("ACA_SOUND_PLAYER").ok().filter(|p| p.starts_with("http://localhost:")) {
            o.url.push_str(&format!("&player={p}"));
        }
        o.extra_script = Some(include_str!("capture.js").to_string());
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn its_page() {
        assert_eq!(VideoOptions::sound("http://127.0.0.1:5400", Path::new("d"), "", "sad & قال").url, "http://localhost:5400/sound.html?q=sad%20%26%20%D9%82%D8%A7%D9%84");
        let o = VideoOptions::sound("http://127.0.0.1:5400", Path::new("d"), "jNQXAC9IVRw&x=\"1", "");
        assert_eq!(o.url, "http://localhost:5400/sound.html?v=jNQXAC9IVRwx1");
        assert_eq!(o.data_dir, VideoOptions::new("http://127.0.0.1:5400", Path::new("d")).data_dir);
        assert!(o.extra_script.is_some_and(|s| s.contains("appendBuffer")) && !o.sign_in && o.autoplay);
    }
}
