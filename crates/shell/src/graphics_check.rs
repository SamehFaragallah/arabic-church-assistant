//! Does this computer's graphics card draw the windows right? (22 Dec 2026)
//!
//! On a laptop with an Intel HD Graphics 5500 and its 2016 driver every text came out twice as large and in the wrong
//! place and every icon was missing, with the boxes right: a fault of the driver, or of the software card Windows gives
//! in its place, that nothing announces. So before a card is used for the first time a small scene with one of each
//! thing the windows are made of (boxes, a gradient, texts in both scripts, an icon, a picture, a drawn shape) is drawn
//! by the card and by the processor (iced's tiny-skia, the same on every computer), and the two pictures are compared.
//! It runs in a process of its own (`graphics::ask`): a driver that crashes or hangs takes only that process down.
use aca_ui::{Align, Dir, para};
use iced::advanced::renderer::{self, Headless};
use iced::widget::{canvas, column, container, image, row, svg, text};
use iced::{Color, Element, Font, Length, Pixels, Point, Rectangle, Size, Theme};
use iced_renderer::fallback;
use iced_runtime::user_interface::{self, UserInterface};
use serde_json::{Value, json};
use std::time::Instant;

type El = Element<'static, (), Theme, iced::Renderer>;

/// The picture drawn: its size in pixels, at a scale that is not a whole number (as that laptop's 125 %).
const SIZE: Size<u32> = Size::new(1000, 640);
const SCALE: f32 = 1.25;
/// The pictures are compared by squares of this many pixels (their average colours: the edges of letters are smoothed a
/// little differently by the two and an icon may be a pixel off, their averages are not).
const SQUARE: usize = 16;
/// A square is wrong when a colour's average is this far off (of 255) …
const FAR: i32 = 26;
/// … and the picture is wrong when more squares than this share of it are.
const WRONG: f32 = 0.01;

/// What a test makes go wrong (`ACA_GRAPHICS_FAULT`), to see that it is noticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// as on the laptop: the texts twice as large, twice as far from the corner
    DoubleText,
    NoPictures,
    Crash,
    Hang,
}
pub fn fault() -> Option<Fault> {
    Some(match std::env::var("ACA_GRAPHICS_FAULT").ok()?.as_str() {
        "double-text" => Fault::DoubleText,
        "no-pictures" => Fault::NoPictures,
        "crash" => Fault::Crash,
        "hang" => Fault::Hang,
        _ => return None,
    })
}

const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#ffffff" d="M3 3h18v9H3zM3 15h9v6H3z"/></svg>"##;
/// The picture: as many pixels as it takes on the screen (60 at 125 %), so neither way has to stretch it.
const PIC: usize = 75;

struct Disc;
impl canvas::Program<()> for Disc {
    type State = ();
    fn draw(&self, _: &(), r: &iced::Renderer, _: &Theme, b: Rectangle, _: iced::mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(r, b.size());
        f.fill(&canvas::Path::circle(Point::new(b.width / 2.0, b.height / 2.0), b.width / 2.0 - 2.0), Color::from_rgb8(0x3f, 0xb2, 0x7f));
        vec![f.into_geometry()]
    }
}

fn scene(f: Option<Fault>) -> El {
    // (twice as large, and so twice as far from the corner, is what that laptop did to every text)
    let k = if f == Some(Fault::DoubleText) { 2.0 } else { 1.0 };
    let pictures = f != Some(Fault::NoPictures);
    let boxed = |c: El| -> El {
        container(c)
            .padding(10)
            .width(180)
            .height(96)
            .clip(false)
            .style(|_: &Theme| container::Style {
                background: Some(Color::from_rgb8(0x17, 0x19, 0x1c).into()),
                border: iced::Border { color: Color::from_rgb8(0x4a, 0x4e, 0x58), width: 1.0, radius: 6.0.into() },
                ..container::Style::default()
            })
            .into()
    };
    let dots: Vec<u8> = (0..PIC * PIC).flat_map(|i| if (i / PIC / 25 + i % PIC / 25) % 2 == 0 { [0xd9, 0xb2, 0x6a, 255] } else { [0x7e, 0xa6, 0xe0, 255] }).collect();
    let line = |n: usize| -> El {
        let icon: El = if pictures { svg(svg::Handle::from_memory(ICON.as_bytes())).width(48).height(48).into() } else { text("").width(48).into() };
        let pic: El = if pictures { image(image::Handle::from_rgba(PIC as u32, PIC as u32, dots.clone())).width(60).height(60).into() } else { text("").width(60).into() };
        row![
            boxed(para(format!("Start listening {n}")).size(22.0 * k).font(aca_ui::fonts::font(aca_ui::fonts::PLEX, 600)).width(Length::Fill).into()),
            boxed(para("\u{0627}\u{062E}\u{062A}\u{0631} \u{0627}\u{0644}\u{0644}\u{063A}\u{0629}").size(28.0 * k).font(aca_ui::fonts::font(aca_ui::fonts::NASKH, 400)).dir(Dir::Rtl).align(Align::Center).width(Length::Fill).into()),
            boxed(text("Choose a language").size(22.0 * k).font(aca_ui::fonts::font(aca_ui::fonts::PLEX, 400)).color(Color::from_rgb8(0xd9, 0xb2, 0x6a)).into()),
            boxed(row![icon, pic, canvas(Disc).width(36).height(36)].spacing(6).into()),
        ]
        .spacing(12)
        .into()
    };
    container(column![line(1), line(2), line(3), line(4)].spacing(14))
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_: &Theme| container::Style {
            background: Some(iced::gradient::Linear::new(iced::Radians(2.6)).add_stop(0.0, Color::from_rgb8(0x22, 0x28, 0x3c)).add_stop(1.0, Color::from_rgb8(0x0a, 0x0b, 0x0e)).into()),
            ..container::Style::default()
        })
        .into()
}

fn shoot(r: &mut iced::Renderer, size: Size<u32>, scale: f32, f: Option<Fault>) -> Vec<u8> {
    let logical = Size::new(size.width as f32 / scale, size.height as f32 / scale);
    let mut ui = UserInterface::build(scene(f), logical, user_interface::Cache::default(), r);
    ui.draw(r, &Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
    r.screenshot(size, scale, Color::BLACK)
}

/// The scene as the processor draws it.
pub fn by_processor() -> Result<Vec<u8>, String> {
    let mut soft = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(13.0), Some("tiny-skia"))).ok_or("no processor renderer")?;
    Ok(shoot(&mut soft, SIZE, SCALE, None))
}

/// The scene as this graphics card draws it, the way the windows use it: first a smaller window, then the same window
/// larger (a card or driver that keeps the first size is a fault too), and twice, as a picture may be put into the
/// card's memory only after the first drawing that asked for it.
pub fn by_card(ad: &wgpu::Adapter, f: Option<Fault>) -> Result<Vec<u8>, String> {
    let mut why = String::new();
    for limits in [wgpu::Limits::default(), wgpu::Limits::downlevel_defaults()] {
        // (iced_wgpu 0.14 window/compositor.rs asks for exactly this)
        let made = iced::futures::executor::block_on(ad.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits { max_bind_groups: 2, max_non_sampler_bindings: 2048, ..limits },
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }));
        let (device, queue) = match made {
            Ok(x) => x,
            Err(e) => {
                why = format!("it gives no device: {e}");
                continue;
            }
        };
        let engine = iced_wgpu::Engine::new(ad, device, queue, wgpu::TextureFormat::Bgra8UnormSrgb, None, iced_wgpu::graphics::Shell::headless());
        let mut r: iced::Renderer = fallback::Renderer::Primary(iced_wgpu::Renderer::new(engine, Font::DEFAULT, Pixels(13.0)));
        shoot(&mut r, Size::new(400, 300), 1.0, f);
        shoot(&mut r, SIZE, SCALE, f);
        return Ok(shoot(&mut r, SIZE, SCALE, f));
    }
    Err(why)
}

/// How many squares of the two pictures are not alike, and of how many.
pub fn unlike(a: &[u8], b: &[u8], w: usize) -> (usize, usize) {
    let h = a.len().min(b.len()) / 4 / w.max(1);
    let (mut bad, mut all) = (0, 0);
    for sy in 0..h / SQUARE {
        for sx in 0..w / SQUARE {
            let mut d = [0i32; 3];
            for y in sy * SQUARE..(sy + 1) * SQUARE {
                for x in sx * SQUARE..(sx + 1) * SQUARE {
                    let i = (y * w + x) * 4;
                    for (c, d) in d.iter_mut().enumerate() {
                        *d += a[i + c] as i32 - b[i + c] as i32;
                    }
                }
            }
            all += 1;
            if d.iter().any(|d| (d / (SQUARE * SQUARE) as i32).abs() > FAR) {
                bad += 1;
            }
        }
    }
    (bad, all)
}
pub fn alike((bad, all): (usize, usize)) -> bool {
    all > 0 && bad as f32 <= all as f32 * WRONG
}
pub fn width() -> usize {
    SIZE.width as usize
}

/// The adapter iced would take for the windows with this backend.
pub fn adapter(backends: wgpu::Backends) -> Option<wgpu::Adapter> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends, flags: wgpu::InstanceFlags::empty(), ..Default::default() });
    iced::futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::HighPerformance),
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok()
}

/// The whole check, in the process made for it: `{ ok, card, why, ms }`.
pub fn run(backends: wgpu::Backends) -> Value {
    let t = Instant::now();
    let f = fault();
    match f {
        Some(Fault::Crash) => std::process::abort(),
        Some(Fault::Hang) => std::thread::sleep(std::time::Duration::from_secs(600)),
        _ => {}
    }
    let mut card = String::new();
    let r = (|| -> Result<(), String> {
        let ad = adapter(backends).ok_or("the drawing library cannot use it with Direct3D 12")?;
        let i = ad.get_info();
        if i.device_type == wgpu::DeviceType::Cpu {
            // (too old for the library: Windows gives its own software card instead, slower than iced's own drawing)
            return Err(format!("the drawing library cannot use it with Direct3D 12 (it was given {} instead)", i.name));
        }
        card = i.name.clone();
        aca_ui::fonts::load().map_err(|e| format!("fonts: {e}"))?;
        let want = by_processor()?;
        let got = by_card(&ad, f)?;
        if let Ok(p) = std::env::var("ACA_GRAPHICS_PICTURES") {
            save(&p, "processor", &want);
            save(&p, "card", &got);
        }
        let u = unlike(&want, &got, width());
        if !alike(u) {
            return Err(format!("it draws the test picture wrong ({} of {} parts)", u.0, u.1));
        }
        Ok(())
    })();
    json!({ "ok": r.is_ok(), "card": card, "why": r.err().unwrap_or_default(), "ms": t.elapsed().as_millis() as u64 })
}

fn save(dir: &str, name: &str, px: &[u8]) {
    let _ = std::fs::create_dir_all(dir);
    if let Some(i) = ::image::RgbaImage::from_raw(SIZE.width, SIZE.height, px.to_vec()) {
        let _ = ::image::DynamicImage::ImageRgba8(i).to_rgb8().save(std::path::Path::new(dir).join(format!("{name}.png")));
    }
}
