//! The welcome's line icons (welcome.js ICON: 24x24 strokes drawn in the colour they are given), and the small
//! drawings of its pictures: the play mark, a QR code's look (not a real code) and the pictures in the Images library.
use iced::widget::svg;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn paths(k: &str) -> &'static str {
    match k {
        "book" => r#"<path d="M2 4h6a4 4 0 0 1 4 4v13a3 3 0 0 0-3-3H2z"/><path d="M22 4h-6a4 4 0 0 0-4 4v13a3 3 0 0 1 3-3h7z"/>"#,
        "music" => r#"<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>"#,
        "quote" => r#"<path d="M10 11H6a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v6c0 2-1 3.5-3 4"/><path d="M19 11h-4a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v6c0 2-1 3.5-3 4"/>"#,
        "monitor" => r#"<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>"#,
        "sliders" => r#"<path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6"/>"#,
        "mic" => r#"<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M19 10v1a7 7 0 0 1-14 0v-1M12 18v4"/>"#,
        "phone" => r#"<rect x="6.5" y="2" width="11" height="20" rx="2"/><path d="M11 18h2"/>"#,
        "translate" => r#"<path d="M4 5h9M8.5 3v2M6 5c.6 3.4 2.6 6 5.5 7.5M11 5c-.8 3.8-3.2 6.7-6.5 8M13 21l4-9 4 9M14.5 18h5"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>"#,
        "image" => r#"<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/>"#,
        "upload" => r#"<path d="M12 16V4M7 9l5-5 5 5M4 20h16"/>"#,
        "live" => r#"<circle cx="12" cy="12" r="3"/><path d="M6.3 6.3a8 8 0 0 0 0 11.4M17.7 6.3a8 8 0 0 1 0 11.4"/>"#,
        "video" => r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="m10 9 5 3-5 3z"/>"#,
        "list" => r#"<path d="M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01"/>"#,
        "globe" => r#"<circle cx="12" cy="12" r="10"/><path d="M2 12h20M12 2a15 15 0 0 1 0 20M12 2a15 15 0 0 0 0 20"/>"#,
        "arrow" => r#"<path d="M5 12h14M13 6l6 6-6 6"/>"#,
        // (the same turned round, for a page read right to left: `[dir="rtl"] .wc-gbtn svg { transform: scaleX(-1) }`)
        "arrow-rtl" => r#"<path d="M19 12H5M11 6l-6 6 6 6"/>"#,
        "ext" => r#"<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>"#,
        "info" => r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4M12 8h.01"/>"#,
        "chev" => r#"<path d="m6 9 6 6 6-6"/>"#,
        _ => "",
    }
}

fn cached(key: String, make: impl FnOnce() -> String) -> svg::Handle {
    static CACHE: OnceLock<Mutex<HashMap<String, svg::Handle>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(h) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return h;
    }
    let h = svg::Handle::from_memory(make().into_bytes());
    if let Ok(mut c) = cache.lock() {
        c.insert(key, h.clone());
    }
    h
}

/// The icon `k` in strokes of `width` (1.8 as the page drew `.wc-ic` and `.wm-ic`; 2.2 for `.xs`; 2 on the buttons).
pub fn handle(k: &str, width: f32) -> svg::Handle {
    cached(format!("{k}/{width}"), || {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
            paths(k)
        )
    })
}

/// The play mark on a video's picture (filled)
pub fn play() -> svg::Handle {
    cached("play".into(), || r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#000" d="M8 5v14l11-7z"/></svg>"##.into())
}

/// A QR code's look (not a real code), for the pictures of Settings
pub fn qr() -> svg::Handle {
    cached("qr".into(), || {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21">"##,
            r##"<path fill="#111" d="M0 0h7v7H0zM14 0h7v7h-7zM0 14h7v7H0zM9 1h2v2H9zM8 8h2v2H8zM12 9h3v2h-3zM9 12h2v3H9zM15 15h2v2h-2zM18 13h2v4h-2zM13 18h3v2h-3zM10 17h2v2h-2z"/>"##,
            r##"<path fill="#fff" d="M1 1h5v5H1zM15 1h5v5h-5zM1 15h5v5H1z"/><path fill="#111" d="M2 2h3v3H2zM16 2h3v3h-3zM2 16h3v3H2z"/></svg>"##
        )
        .into()
    })
}

/// A picture in the Images library, drawn: a sun over hills, or hills alone (stretched to its box)
pub fn hills(sun: bool) -> svg::Handle {
    cached(format!("hills/{sun}"), || {
        let inner = if sun {
            r##"<circle cx="74" cy="17" r="7" fill="#d9b26a"/><path d="M0 56 32 24l18 18 14-12 36 26z" fill="#3f4d5e"/>"##
        } else {
            r##"<path d="M0 56 20 30l16 14 22-26 42 38z" fill="#35574a"/>"##
        };
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 56" preserveAspectRatio="none">{inner}</svg>"##)
    })
}
