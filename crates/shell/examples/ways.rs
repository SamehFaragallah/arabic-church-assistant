//! Every way this computer can draw the windows, against the processor's drawing (22 Dec 2026): the test picture of
//! `aca_shell::graphics_check`, drawn by each graphics card wgpu lists through each of its backends (Vulkan, Direct3D 12
//! with Windows' own software card, OpenGL), how many of its parts differ, and the pictures. And what the faults a test
//! can ask for come to, so the limit between right and wrong can be seen.
//!
//!   ways <folder>
use aca_shell::graphics_check as gc;
use std::time::Instant;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("ways <folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    aca_ui::fonts::load().unwrap();
    let w = gc::width() as u32;
    let save = |name: &str, px: &[u8]| {
        let h = px.len() as u32 / 4 / w;
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            let i = ((y * w + x) * 4) as usize;
            image::Rgb([px[i], px[i + 1], px[i + 2]])
        });
        img.save(dir.join(format!("{name}.png"))).unwrap();
    };
    let t = Instant::now();
    let base = gc::by_processor().unwrap();
    println!("processor: {} ms with the fonts", t.elapsed().as_millis());
    save("processor", &base);
    let t = Instant::now();
    gc::by_processor().unwrap();
    println!("processor again: {} ms", t.elapsed().as_millis());
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::all(), ..Default::default() });
    for (n, ad) in instance.enumerate_adapters(wgpu::Backends::all()).into_iter().enumerate() {
        let i = ad.get_info();
        for f in [None, Some(gc::Fault::DoubleText), Some(gc::Fault::NoPictures)] {
            if f.is_some() && n > 1 {
                continue;
            }
            let t = Instant::now();
            match gc::by_card(&ad, f) {
                Ok(px) => {
                    let u = gc::unlike(&base, &px, w as usize);
                    println!("{:7} {:12} {:32} {:5} ms  {:4} of {} parts unlike: {}  {}", format!("{:?}", i.backend), format!("{:?}", i.device_type), i.name,
                        t.elapsed().as_millis(), u.0, u.1, if gc::alike(u) { "right" } else { "WRONG" }, f.map(|f| format!("(made to: {f:?})")).unwrap_or_default());
                    save(&format!("{n}-{:?}-{:?}{}", i.backend, i.device_type, f.map(|f| format!("-{f:?}")).unwrap_or_default()).to_lowercase(), &px);
                }
                Err(e) => println!("{:?} {}: {e}", i.backend, i.name),
            }
        }
    }
}
