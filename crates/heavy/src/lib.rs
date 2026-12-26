//! Letters with heavier strokes than the font has them (Settings -> Display -> Boldness, 26 Dec 2026): a letter's outline
//! drawn with a line of some width around it, as a browser does for `-webkit-text-stroke`. How much goes along in the
//! letter's flags: put there where a paragraph is laid out (`aca_ui::Para::heavier`; the letters stay where they are), read
//! where a letter is painted, on the graphics card (vendor/cryoglyph) and on the processor (vendor/iced_tiny_skia).
use cosmic_text::{CacheKey, CacheKeyFlags, FontSystem, SwashCache, SwashContent, SwashImage};
use swash::zeno::{Format, Join, Mask, Origin, Stroke, Vector};

/// (cosmic-text uses the first three bits)
const AT: u32 = 16;

/// The flags of letters with their strokes thicker by this much, in em (0: as the font has them; 0.1 at the most).
pub fn flags(em: f32) -> CacheKeyFlags {
    CacheKeyFlags::from_bits_retain(((em * 1000.0).round().clamp(0.0, 100.0) as u32) << AT)
}
pub fn of(flags: CacheKeyFlags) -> f32 {
    (flags.bits() >> AT) as f32 / 1000.0
}

/// A letter's picture: cosmic-text's own, with the line around it.
pub fn image(fs: &mut FontSystem, cache: &mut SwashCache, key: CacheKey) -> Option<SwashImage> {
    let mut img = cache.get_image_uncached(fs, key)?;
    let width = of(key.flags) * f32::from_bits(key.font_size_bits);
    if width <= 0.0 || img.content != SwashContent::Mask || img.data.is_empty() {
        return Some(img);
    }
    let Some(path) = cache.get_outline_commands_uncached(fs, key) else { return Some(img) };
    let off = Vector::new(key.x_bin.as_float(), key.y_bin.as_float());
    let mut line = Stroke::new(width);
    line.join(Join::Round);
    // (inspect: zeno knows where the top is only once it was asked for the size)
    let (edge, at) = Mask::new(&path[..]).format(Format::Alpha).origin(Origin::BottomLeft).style(line).offset(off).render_offset(off).inspect(|_, _, _| {}).render();
    let p = img.placement;
    // (both in one picture: what either covers)
    let (left, top) = (p.left.min(at.left), p.top.max(at.top));
    let right = (p.left + p.width as i32).max(at.left + at.width as i32);
    let bottom = (p.top - p.height as i32).min(at.top - at.height as i32);
    let (w, h) = ((right - left) as usize, (top - bottom) as usize);
    let mut both = vec![0u8; w * h];
    for (data, q) in [(&img.data, p), (&edge, at)] {
        let (x0, y0, across) = ((q.left - left) as usize, (top - q.top) as usize, q.width as usize);
        if across == 0 {
            continue;
        }
        for (y, row) in data.chunks_exact(across).enumerate() {
            let to = &mut both[(y0 + y) * w + x0..][..across];
            for (t, &c) in to.iter_mut().zip(row) {
                *t = 255 - ((255 - u32::from(*t)) * (255 - u32::from(c)) / 255) as u8;
            }
        }
    }
    img.data = both;
    (img.placement.left, img.placement.top, img.placement.width, img.placement.height) = (left, top, w as u32, h as u32);
    Some(img)
}
