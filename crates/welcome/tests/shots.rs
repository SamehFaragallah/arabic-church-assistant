#![recursion_limit = "512"]
//! Pictures of every page in English and in Arabic, drawn over a stand-in for the console by iced_test's simulator
//! with no window (tests/shots/, 1280x800): the first start (its first page of explanation while it still counts),
//! the Soniox steps from its last page, the tutorial opened again (with its ✕) and the Soniox steps alone.
mod common;
use aca_ui::i18n::Lang;
use aca_welcome::{Act, Message, StandIn, Welcome};
use common::*;
use iced::widget::{Space, column, container, row};
use iced::{Color, Element, Length};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn shots_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("shots")
}

/// The simulator draws at twice the size: read its PNG back and halve it (2x2 averaged) to 1280x800.
fn halve(from: &Path, to: &Path) {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(from).unwrap()));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let (w, h) = (info.width as usize, info.height as usize);
    let (nw, nh) = (w / 2, h / 2);
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let px = |dx: usize, dy: usize| buf[((2 * y + dy) * w + 2 * x + dx) * 4 + c] as u32;
                out[(y * nw + x) * 4 + c] = ((px(0, 0) + px(1, 0) + px(0, 1) + px(1, 1) + 2) / 4) as u8;
            }
        }
    }
    let file = std::fs::File::create(to).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), nw as u32, nh as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_compression(png::Compression::High);
    let mut wr = enc.write_header().unwrap();
    wr.write_image_data(&out).unwrap();
}

/// A stand-in for the screen below: a top bar, a rail and two panels (enough to see it darkened)
fn below<'a>() -> Element<'a, Message> {
    let block = |w: Length, c: u32| -> Element<'a, Message> {
        container(Space::new()).width(w).height(Length::Fill).style(move |_| container::Style {
            background: Some(Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8).into()),
            ..Default::default()
        })
        .into()
    };
    let bar = container(Space::new()).width(Length::Fill).height(48).style(|_| container::Style { background: Some(aca_ui::theme::BAR.into()), ..Default::default() });
    column![bar, row![block(Length::Fixed(68.0), 0x111215), block(Length::Fill, 0x141518), block(Length::Fixed(404.0), 0x17191c)].spacing(1)].into()
}

fn shoot(w: &Welcome, tmp: &Path, name: &str) {
    let settings = iced::Settings { default_font: aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), default_text_size: 13.into(), ..Default::default() };
    let mut sim = iced_test::Simulator::with_size(settings, (1280.0, 800.0), w.over(below(), |m| m));
    let snap = sim.snapshot(&aca_ui::theme::theme()).expect("a picture");
    // (matches_image writes the picture when there is none: <name>-<renderer>.png)
    for e in std::fs::read_dir(tmp).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with(&format!("{name}-")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    assert!(snap.matches_image(tmp.join(format!("{name}.png"))).unwrap());
    let made = std::fs::read_dir(tmp)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{name}-"))))
        .expect("the picture");
    halve(&made, &shots_dir().join(format!("{name}.png")));
}

fn go(w: &mut Welcome, a: Act) {
    send(w, Message::Act(a));
}

#[test]
fn pictures_of_every_page_in_english_and_arabic() {
    let _l = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("welcome-shots");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::create_dir_all(shots_dir()).unwrap();
    for (lang, code) in [(Lang::En, "en"), (Lang::Ar, "ar")] {
        let s = stand("auto");
        let (mut w, _) = first(&s);
        if lang == Lang::En {
            shoot(&w, &tmp, "01-language");
        }
        go(&mut w, Act::Pick(lang));
        // (the first page of explanation while its button still counts)
        shoot(&w, &tmp, &format!("{code}-02-what"));
        for name in ["03-search", "04-images", "05-remote", "06-help"] {
            wait_out(&mut w);
            go(&mut w, Act::Go);
            wait_out(&mut w);
            shoot(&w, &tmp, &format!("{code}-{name}"));
        }
        go(&mut w, Act::Guide(0));
        for i in 0..6 {
            shoot(&w, &tmp, &format!("{code}-{:02}-soniox-{}", 7 + i, i + 1));
            go(&mut w, Act::Go);
        }
        // opened again from Settings: a ✕, no waiting
        let shell = Arc::new(StandIn::default());
        let (mut r, t) = Welcome::replay(s.client(), shell.clone());
        run(&mut r, t);
        if lang == Lang::En {
            shoot(&r, &tmp, "13-replay-language");
        }
        go(&mut r, Act::Pick(lang));
        shoot(&r, &tmp, &format!("{code}-14-replay-what"));
        // the Soniox steps alone (over Settings)
        let (mut a, t) = Welcome::soniox(s.client(), shell, lang);
        run(&mut a, t);
        shoot(&a, &tmp, &format!("{code}-15-alone-soniox-1"));
        for _ in 0..5 {
            go(&mut a, Act::Go);
        }
        shoot(&a, &tmp, &format!("{code}-16-alone-soniox-6"));
    }
}
