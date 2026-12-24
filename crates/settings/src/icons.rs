//! The page's line icons (settings.html ICONS: 24x24 strokes in the text's colour).
use iced::widget::svg;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn paths(k: &str) -> &'static str {
    match k {
        "mic" => r#"<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M19 10v1a7 7 0 0 1-14 0v-1M12 18v4"/>"#,
        "zap" => r#"<path d="M13 2 3 14h9l-1 8 10-12h-9z"/>"#,
        "book" => r#"<path d="M2 4h6a4 4 0 0 1 4 4v13a3 3 0 0 0-3-3H2z"/><path d="M22 4h-6a4 4 0 0 0-4 4v13a3 3 0 0 1 3-3h7z"/>"#,
        "youtube" => r#"<rect x="2" y="5" width="20" height="14" rx="4"/><path d="m10 9 5 3-5 3z"/>"#,
        "monitor" => r#"<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>"#,
        "cast" => r#"<path d="M2 8V6a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-6M2 12a9 9 0 0 1 8 8M2 16a5 5 0 0 1 4 4M2 20h.01"/>"#,
        "info" => r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4M12 8h.01"/>"#,
        "lang" => r#"<path d="M4 5h9M8.5 3v2M6 5c.6 3.4 2.6 6 5.5 7.5M11 5c-.8 3.8-3.2 6.7-6.5 8M13 21l4-9 4 9M14.5 18h5"/>"#,
        "phone" => r#"<rect x="6.5" y="2" width="11" height="20" rx="2"/><path d="M11 18h2"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>"#,
        "chev" => r#"<path d="m6 9 6 6 6-6"/>"#,
        // (the same turned a quarter back: a folded part, `.sec.folded .fold .ic { transform: rotate(-90deg) }`)
        "chevside" => r#"<path d="m9 18 6-6-6-6"/>"#,
        "chevup" => r#"<path d="m6 15 6-6 6 6"/>"#,
        // ("↻")
        "again" => r#"<path d="M16.5 4.4a9 9 0 1 1-9 0"/><path d="M2 3.4h6.2v6.2"/>"#,
        "plus" => r#"<path d="M12 4v16M4 12h16"/>"#,
        "x" => r#"<path d="m4 4 16 16M20 4 4 20"/>"#,
        "check" => r#"<path d="m5 12 5 5L20 7"/>"#,
        "globe" => r#"<circle cx="12" cy="12" r="10"/><path d="M2 12h20M12 2a15 15 0 0 1 0 20M12 2a15 15 0 0 0 0 20"/>"#,
        "chip" => r#"<rect x="5" y="5" width="14" height="14" rx="2"/><path d="M9 9h6v6H9zM9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3"/>"#,
        "auto" => r#"<path d="M21 12a9 9 0 0 1-15.5 6.2L3 16M3 12a9 9 0 0 1 15.5-6.2L21 8M21 3v5h-5M3 21v-5h5"/>"#,
        "wave" => r#"<path d="M2 12h2M6 8v8M10 5v14M14 9v6M18 7v10M22 12h-2"/>"#,
        "arrow" => r#"<path d="M5 12h14M13 6l6 6-6 6"/>"#,
        "restart" => r#"<path d="M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5"/>"#,
        "log" => r#"<path d="M14 3H6a1 1 0 0 0-1 1v16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V8z"/><path d="M14 3v5h5M9 13h6M9 17h6"/>"#,
        "eye" => r#"<path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#,
        "bulb" => r#"<path d="M9 18h6M10 22h4M12 2a7 7 0 0 0-4 12.7c.6.5 1 1.3 1 2.3h6c0-1 .4-1.8 1-2.3A7 7 0 0 0 12 2z"/>"#,
        _ => "",
    }
}

/// The icon `k` drawn with strokes of `width` (the page: 1.8; 2 on the fold and search; 2.6 in "Saved on this PC").
pub fn handle(k: &str, width: f32) -> svg::Handle {
    static CACHE: OnceLock<Mutex<HashMap<(String, u32), svg::Handle>>> = OnceLock::new();
    let key = (k.to_string(), (width * 10.0) as u32);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(c) = cache.lock() {
        if let Some(h) = c.get(&key) {
            return h.clone();
        }
    }
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
        paths(k)
    );
    let h = svg::Handle::from_memory(doc.into_bytes());
    if let Ok(mut c) = cache.lock() {
        c.insert(key, h.clone());
    }
    h
}
