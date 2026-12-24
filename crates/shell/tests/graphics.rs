//! Who draws the windows (aca_shell::graphics): the choice table, this PC's cards as Windows lists them, and the test
//! picture's judge. The check's own process, the kept answers, a driver that crashes or hangs: crates/app/tests/graphics.rs.
use aca_shell::graphics::{Adapter, Graphics, Path, Verdict, decide};
use aca_shell::graphics_check as gc;

fn card(name: &str, vendor: u32, device: u32, software: bool) -> Adapter {
    Adapter { name: name.into(), vendor, device, driver: "1.2.3.4".into(), software }
}
fn good(card: &str) -> Verdict {
    Verdict { ok: true, card: card.into(), ms: 180, sure: true, ..Verdict::default() }
}
fn bad(why: &str) -> Verdict {
    Verdict { why: why.into(), ms: 900, sure: true, ..Verdict::default() }
}

#[test]
fn the_choice_table() {
    let nvidia = card("NVIDIA GeForce RTX 4090", 0x10de, 0x2684, false);
    let intel = card("Intel(R) UHD Graphics 770", 0x8086, 0x4680, false);
    let old = card("Intel(R) HD Graphics 5500", 0x8086, 0x1616, false);
    let warp = card("Microsoft Basic Render Driver", 0x1414, 0x8c, true);
    let remote = card("Microsoft Remote Display Adapter", 0x1414, 0x2a, false);
    let ok = |v: Vec<Adapter>| Some(Ok(v));
    type Row<'a> = (Option<&'a str>, Option<Result<Vec<Adapter>, String>>, Option<Verdict>, Path, &'a str);
    // (what a person set, what was found, what the check says (None: it must not be asked)) -> the path, a word of why
    let table: Vec<Row> = vec![
        // a person's choice always wins, unchecked
        (Some("WGPU_BACKEND=vulkan"), ok(vec![nvidia.clone()]), None, Path::Set("WGPU_BACKEND=vulkan".into()), "set by a person"),
        (Some("ICED_BACKEND=tiny-skia"), None, None, Path::Set("ICED_BACKEND=tiny-skia".into()), "set by a person"),
        // a card that draws right
        (Some("  "), ok(vec![nvidia.clone()]), Some(good("NVIDIA GeForce RTX 4090")), Path::Direct3D12, "NVIDIA GeForce RTX 4090 (checked now in 180 ms)"),
        (None, ok(vec![intel.clone(), nvidia.clone(), warp.clone()]), Some(good("NVIDIA GeForce RTX 4090")), Path::Direct3D12, "NVIDIA GeForce RTX 4090"),
        // the laptop of 22 Dec 2026: whatever the reason, the processor
        (None, ok(vec![old.clone(), warp.clone()]), Some(bad("it draws the test picture wrong (501 of 2480 parts)")), Path::Processor, "Intel(R) HD Graphics 5500: it draws the test picture wrong"),
        (None, ok(vec![old, warp.clone()]), Some(bad("the drawing library cannot use it with Direct3D 12")), Path::Processor, "cannot use it with Direct3D 12"),
        // no card at all: nothing to check
        (None, ok(vec![warp.clone()]), None, Path::Processor, "no graphics card, only Microsoft Basic Render Driver"),
        (None, ok(vec![remote, warp]), None, Path::Processor, "only Microsoft Remote Display Adapter"),
        (None, ok(vec![]), None, Path::Processor, "Windows lists no graphics card"),
        (None, Some(Err("DXGI is missing (dxgi.dll did not load)".into())), None, Path::Processor, "dxgi.dll did not load"),
        // a Mac
        (None, None, None, Path::Wgpu, "not Windows"),
    ];
    for (i, (set, found, says, path, why)) in table.into_iter().enumerate() {
        let g = decide(set, found, |_, _| says.clone().unwrap_or_else(|| panic!("row {i}: the check was asked")));
        assert_eq!(g.path, path, "row {i}");
        assert!(g.why.contains(why), "row {i}: {}", g.why);
    }
}

#[test]
fn one_card_listed_twice_is_one_card() {
    let c = card("NVIDIA GeForce RTX 4070", 0x10de, 0x2786, false);
    let mut asked = (String::new(), String::new());
    decide(None, Some(Ok(vec![c.clone(), c])), |key, names| {
        asked = (key.into(), names.into());
        good("x")
    });
    assert_eq!(asked.1, "NVIDIA GeForce RTX 4070");
    assert_eq!(asked.0, "NVIDIA GeForce RTX 4070 10de:2786 1.2.3.4", "its driver is part of what an answer is kept for");
}

#[test]
fn the_logs_line() {
    let l = |path, why: &str| Graphics { path, why: why.into() }.line();
    assert_eq!(l(Path::Direct3D12, "NVIDIA (checked before)"), "Graphics: the graphics card (Direct3D 12): NVIDIA (checked before).");
    assert_eq!(l(Path::Processor, "Intel: wrong"), "Graphics: drawn by the processor: Intel: wrong.");
    assert_eq!(l(Path::Set("WGPU_BACKEND=gl".into()), ""), "Graphics: WGPU_BACKEND=gl was set before the program started.");
}

/// This PC's cards as Windows lists them, with their drivers' versions. Read only.
#[cfg(windows)]
#[test]
fn this_pcs_cards() {
    let t = std::time::Instant::now();
    let list = aca_shell::graphics::probe().expect("DXGI answers");
    eprintln!("{} ms: {list:#?}", t.elapsed().as_millis());
    let real: Vec<_> = list.iter().filter(|a| a.real()).collect();
    assert!(!real.is_empty(), "{list:?}");
    assert!(real.iter().all(|a| a.driver.split('.').count() == 4), "{real:?}");
}

/// The judge: the same picture is right, one moved by a pixel too; texts twice as large or missing pictures are not.
#[test]
fn right_and_wrong_pictures() {
    aca_ui::fonts::load().unwrap();
    let w = gc::width();
    let base = gc::by_processor().unwrap();
    assert!(gc::alike(gc::unlike(&base, &base, w)));
    let mut moved = base.clone();
    moved.rotate_right(4);
    let u = gc::unlike(&base, &moved, w);
    assert!(gc::alike(u), "one pixel to the side: {u:?}");
    let Some(ad) = gc::adapter(wgpu::Backends::DX12) else { return eprintln!("no Direct3D 12 here: the rest is not checked") };
    for (f, right) in [(None, true), (Some(gc::Fault::DoubleText), false), (Some(gc::Fault::NoPictures), false)] {
        let u = gc::unlike(&base, &gc::by_card(&ad, f).unwrap(), w);
        assert_eq!(gc::alike(u), right, "{f:?}: {u:?}");
    }
}
