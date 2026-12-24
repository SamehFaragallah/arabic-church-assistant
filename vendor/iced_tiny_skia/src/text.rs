use crate::core::alignment;
use crate::core::text::{Alignment, Shaping};
use crate::core::{Color, Font, Pixels, Point, Rectangle, Transformation};
use crate::graphics::text::cache::{self, Cache};
use crate::graphics::text::editor;
use crate::graphics::text::font_system;
use crate::graphics::text::paragraph;

use rustc_hash::{FxHashMap, FxHashSet};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::hash_map;

#[derive(Debug)]
pub struct Pipeline {
    glyph_cache: GlyphCache,
    cache: RefCell<Cache>,
}

impl Pipeline {
    pub fn new() -> Self {
        Pipeline {
            glyph_cache: GlyphCache::new(),
            cache: RefCell::new(Cache::new()),
        }
    }

    // TODO: Shared engine
    #[allow(dead_code)]
    pub fn load_font(&mut self, bytes: Cow<'static, [u8]>) {
        font_system()
            .write()
            .expect("Write font system")
            .load_font(bytes);

        self.cache = RefCell::new(Cache::new());
    }

    pub fn draw_paragraph(
        &mut self,
        paragraph: &paragraph::Weak,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        crop: Crop,
        transformation: Transformation,
    ) {
        let Some(paragraph) = paragraph.upgrade() else {
            return;
        };

        let mut font_system = font_system().write().expect("Write font system");

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            paragraph.buffer(),
            position,
            color,
            pixels,
            crop,
            transformation,
        );
    }

    pub fn draw_editor(
        &mut self,
        editor: &editor::Weak,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        crop: Crop,
        transformation: Transformation,
    ) {
        let Some(editor) = editor.upgrade() else {
            return;
        };

        let mut font_system = font_system().write().expect("Write font system");

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            editor.buffer(),
            position,
            color,
            pixels,
            crop,
            transformation,
        );
    }

    pub fn draw_cached(
        &mut self,
        content: &str,
        bounds: Rectangle,
        color: Color,
        size: Pixels,
        line_height: Pixels,
        font: Font,
        align_x: Alignment,
        align_y: alignment::Vertical,
        shaping: Shaping,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        crop: Crop,
        transformation: Transformation,
    ) {
        let line_height = f32::from(line_height);

        let mut font_system = font_system().write().expect("Write font system");
        let font_system = font_system.raw();

        let key = cache::Key {
            bounds: bounds.size(),
            content,
            font,
            size: size.into(),
            line_height,
            shaping,
            align_x,
        };

        let (_, entry) = self.cache.get_mut().allocate(font_system, key);

        let width = entry.min_bounds.width;
        let height = entry.min_bounds.height;

        let x = match align_x {
            Alignment::Default | Alignment::Left | Alignment::Justified => {
                bounds.x
            }
            Alignment::Center => bounds.x - width / 2.0,
            Alignment::Right => bounds.x - width,
        };

        let y = match align_y {
            alignment::Vertical::Top => bounds.y,
            alignment::Vertical::Center => bounds.y - height / 2.0,
            alignment::Vertical::Bottom => bounds.y - height,
        };

        draw(
            font_system,
            &mut self.glyph_cache,
            &entry.buffer,
            Point::new(x, y),
            color,
            pixels,
            crop,
            transformation,
        );
    }

    pub fn draw_raw(
        &mut self,
        buffer: &cosmic_text::Buffer,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        crop: Crop,
        transformation: Transformation,
    ) {
        let mut font_system = font_system().write().expect("Write font system");

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            buffer,
            position,
            color,
            pixels,
            crop,
            transformation,
        );
    }

    pub fn trim_cache(&mut self) {
        self.cache.get_mut().trim();
        self.glyph_cache.trim();
    }
}

/// (our change) The part of the window something may be drawn in, in whole points: its edges rounded as those of the
/// ground under it are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crop {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Crop {
    /// What the two have in common, if anything: a layer's part that is drawn now, and the edge of what is drawn.
    pub fn of(a: Rectangle, b: Rectangle) -> Option<Self> {
        let both = a.intersection(&b)?;
        let at = |edge: f32| (edge + 0.5).floor() as i32;
        let crop = Self {
            left: at(both.x),
            top: at(both.y),
            right: at(both.x + both.width),
            bottom: at(both.y + both.height),
        };

        (crop.left < crop.right && crop.top < crop.bottom).then_some(crop)
    }
}

/// (our change) Finished points (a letter, an icon) put on the window at `x`, `y`: only those inside `crop`. The original
/// gave each letter to `draw_pixmap`, with a mask as large as the window for a text that reached out of its layer, and
/// did not look at the edge a text has of its own at all.
pub fn blit(
    pixels: &mut tiny_skia::PixmapMut<'_>,
    crop: Crop,
    (x, y): (i32, i32),
    image: &[u8],
    (width, height): (u32, u32),
    opacity: f32,
) {
    let (across, down) = (pixels.width() as i32, pixels.height() as i32);
    let (x0, x1) = (
        x.max(crop.left).max(0),
        (x + width as i32).min(crop.right).min(across),
    );
    let (y0, y1) = (
        y.max(crop.top).max(0),
        (y + height as i32).min(crop.bottom).min(down),
    );
    let opacity = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;

    if x0 >= x1 || y0 >= y1 || opacity == 0 {
        return;
    }

    // v / 255, rounded
    let part = |v: u32| (v + 128 + ((v + 128) >> 8)) >> 8;
    let length = (x1 - x0) as usize * 4;
    let data = pixels.data_mut();

    for row in y0..y1 {
        let from = ((row - y) as usize * width as usize + (x0 - x) as usize) * 4;
        let to = (row as usize * across as usize + x0 as usize) * 4;

        for (under, over) in data[to..to + length]
            .chunks_exact_mut(4)
            .zip(image[from..from + length].chunks_exact(4))
        {
            let covered = part(over[3] as u32 * opacity);

            if covered == 0 {
                continue;
            }

            for (under, over) in under.iter_mut().zip(over) {
                *under = (part(*over as u32 * opacity)
                    + part(*under as u32 * (255 - covered)))
                .min(255) as u8;
            }
        }
    }
}

fn draw(
    font_system: &mut cosmic_text::FontSystem,
    glyph_cache: &mut GlyphCache,
    buffer: &cosmic_text::Buffer,
    position: Point,
    color: Color,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    crop: Crop,
    transformation: Transformation,
) {
    let position = position * transformation;

    let mut swash = cosmic_text::SwashCache::new();

    for run in buffer.layout_runs() {
        // (our change) a line that does not reach the part drawn is left out (its letters may reach a line's height out
        // of it)
        let scale = transformation.scale_factor();
        let (top, height) =
            (position.y + run.line_top * scale, run.line_height * scale);

        if top + 2.0 * height < crop.top as f32
            || top - height > crop.bottom as f32
        {
            continue;
        }

        for glyph in run.glyphs {
            let physical_glyph = glyph.physical(
                (position.x, position.y),
                transformation.scale_factor(),
            );

            if let Some((buffer, placement)) = glyph_cache.allocate(
                physical_glyph.cache_key,
                glyph.color_opt.map(from_color).unwrap_or(color),
                font_system,
                &mut swash,
            ) {
                let opacity = color.a
                    * glyph
                        .color_opt
                        .map(|c| c.a() as f32 / 255.0)
                        .unwrap_or(1.0);

                blit(
                    pixels,
                    crop,
                    (
                        physical_glyph.x + placement.left,
                        physical_glyph.y - placement.top
                            + (run.line_y * transformation.scale_factor())
                                .round() as i32,
                    ),
                    buffer,
                    (placement.width, placement.height),
                    opacity,
                );
            }
        }
    }
}

fn from_color(color: cosmic_text::Color) -> Color {
    let [r, g, b, a] = color.as_rgba();

    Color::from_rgba8(r, g, b, a as f32 / 255.0)
}

/// How light a letter's colour is: 0 (dark) to 1.
fn lightness(r: u8, g: u8, b: u8) -> f32 {
    let l = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let y = 0.2126 * l(r) + 0.7152 * l(g) + 0.0722 * l(b);
    let t = ((y - 0.2) / 0.1).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// How much of a point a letter covers, as it is drawn: a browser makes the points a light letter covers in part
/// brighter (22 Dec 2026: beside the old page the same words looked thin and dim).
fn covers(c: u8, light: f32) -> u8 {
    let c = c as f32 / 255.0;
    ((c + 0.8 * light * c * (1.0 - c)) * 255.0).round() as u8
}

#[derive(Debug, Clone, Default)]
struct GlyphCache {
    entries: FxHashMap<
        (cosmic_text::CacheKey, [u8; 3]),
        (Vec<u32>, cosmic_text::Placement),
    >,
    recently_used: FxHashSet<(cosmic_text::CacheKey, [u8; 3])>,
    trim_count: usize,
}

impl GlyphCache {
    const TRIM_INTERVAL: usize = 300;
    const CAPACITY_LIMIT: usize = 16 * 1024;

    fn new() -> Self {
        GlyphCache::default()
    }

    fn allocate(
        &mut self,
        cache_key: cosmic_text::CacheKey,
        color: Color,
        font_system: &mut cosmic_text::FontSystem,
        swash: &mut cosmic_text::SwashCache,
    ) -> Option<(&[u8], cosmic_text::Placement)> {
        let [r, g, b, _a] = color.into_rgba8();
        let key = (cache_key, [r, g, b]);

        if let hash_map::Entry::Vacant(entry) = self.entries.entry(key) {
            // TODO: Outline support
            let image = swash.get_image_uncached(font_system, cache_key)?;

            let glyph_size = image.placement.width as usize
                * image.placement.height as usize;

            if glyph_size == 0 {
                return None;
            }

            let mut buffer = vec![0u32; glyph_size];
            // (our change: as vendor/cryoglyph's shader does on the graphics card)
            let light = lightness(r, g, b);

            match image.content {
                cosmic_text::SwashContent::Mask => {
                    let mut i = 0;

                    // TODO: Blend alpha

                    for _y in 0..image.placement.height {
                        for _x in 0..image.placement.width {
                            buffer[i] = bytemuck::cast(
                                tiny_skia::ColorU8::from_rgba(
                                    b,
                                    g,
                                    r,
                                    covers(image.data[i], light),
                                )
                                .premultiply(),
                            );

                            i += 1;
                        }
                    }
                }
                cosmic_text::SwashContent::Color => {
                    let mut i = 0;

                    for _y in 0..image.placement.height {
                        for _x in 0..image.placement.width {
                            // TODO: Blend alpha
                            buffer[i >> 2] = bytemuck::cast(
                                tiny_skia::ColorU8::from_rgba(
                                    image.data[i + 2],
                                    image.data[i + 1],
                                    image.data[i],
                                    image.data[i + 3],
                                )
                                .premultiply(),
                            );

                            i += 4;
                        }
                    }
                }
                cosmic_text::SwashContent::SubpixelMask => {
                    // TODO
                }
            }

            let _ = entry.insert((buffer, image.placement));
        }

        let _ = self.recently_used.insert(key);

        self.entries.get(&key).map(|(buffer, placement)| {
            (bytemuck::cast_slice(buffer.as_slice()), *placement)
        })
    }

    pub fn trim(&mut self) {
        if self.trim_count > Self::TRIM_INTERVAL
            || self.recently_used.len() >= Self::CAPACITY_LIMIT
        {
            self.entries
                .retain(|key, _| self.recently_used.contains(key));

            self.recently_used.clear();

            self.entries.shrink_to(Self::CAPACITY_LIMIT);
            self.recently_used.shrink_to(Self::CAPACITY_LIMIT);

            self.trim_count = 0;
        } else {
            self.trim_count += 1;
        }
    }
}
