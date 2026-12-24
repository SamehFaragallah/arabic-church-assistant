// the reference stays after the verse's last word on the wrapped last line, in each font and size
#[test]
fn reference_after_the_last_word() {
    aca_ui::fonts::load().unwrap();
    for name in ["verse-ar", "font-cairo", "font-readex", "font-kufi", "font-tajawal", "font-scheherazade", "passage-long"] {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/states/{name}.json"));
        let st = aca_display::DisplayState::from_file(&p).unwrap();
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (1024.0, 768.0)] {
            if let aca_display::Plan::Slide { blocks, .. } = aca_display::plan(&st, w, h) {
                let b = &blocks[0];
                let lines = b.para.clusters(Some(b.width));
                let last = lines.last().unwrap();
                let k = last.iter().find(|c| c.0 == "\u{640}").map(|c| c.1).unwrap_or(f32::MAX);
                let others = last.iter().filter(|c| c.0 != "\u{640}" && !c.0.trim().is_empty() && c.0 != "\u{200f}").map(|c| c.1).fold(f32::MAX, f32::min);
                assert!(k < others, "{name} at {w}: the reference is not after the last word");
            }
        }
    }
}
