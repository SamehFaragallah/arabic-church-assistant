use crate::core::image as raster;
use crate::core::{Rectangle, Size};
use crate::graphics;

use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::collections::hash_map;

#[derive(Debug)]
pub struct Pipeline {
    cache: RefCell<Cache>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            cache: RefCell::new(Cache::default()),
        }
    }

    pub fn load(
        &self,
        handle: &raster::Handle,
    ) -> Result<raster::Allocation, raster::Error> {
        let mut cache = self.cache.borrow_mut();
        let image = cache.allocate(handle)?;

        #[allow(unsafe_code)]
        Ok(unsafe {
            raster::allocate(handle, Size::new(image.width(), image.height()))
        })
    }

    pub fn dimensions(&self, handle: &raster::Handle) -> Option<Size<u32>> {
        let mut cache = self.cache.borrow_mut();
        let image = cache.allocate(handle).ok()?;

        Some(Size::new(image.width(), image.height()))
    }

    pub fn draw(
        &mut self,
        handle: &raster::Handle,
        filter_method: raster::FilterMethod,
        bounds: Rectangle,
        seen: &tiny_skia::Path,
        rounded: bool,
        opacity: f32,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        transform: tiny_skia::Transform,
        clip_mask: Option<&tiny_skia::Mask>,
    ) {
        let mut cache = self.cache.borrow_mut();

        let Ok(image) = cache.allocate(handle) else {
            return;
        };

        // Changed for Arabic Church Assistant (22 and 23 Dec 2026; see vendor/README.md): `bounds` is where the whole
        // picture stands on the window, exactly, and `seen` the part of it that shows (its box, its corners rounded). The
        // original gave its place to `draw_pixmap` in whole pixels of the picture itself, so an enlarged picture stood up
        // to one of its own (enlarged) pixels off: a QR code by most of a square; and it drew all of it, square.
        let place = tiny_skia::Transform::from_row(
            bounds.width / image.width() as f32,
            0.0,
            0.0,
            bounds.height / image.height() as f32,
            bounds.x,
            bounds.y,
        );

        let quality = match filter_method {
            raster::FilterMethod::Linear => tiny_skia::FilterQuality::Bilinear,
            raster::FilterMethod::Nearest => tiny_skia::FilterQuality::Nearest,
        };

        pixels.fill_path(
            seen,
            &tiny_skia::Paint {
                shader: tiny_skia::Pattern::new(
                    image,
                    tiny_skia::SpreadMode::Pad,
                    quality,
                    opacity,
                    place,
                ),
                anti_alias: rounded,
                ..tiny_skia::Paint::default()
            },
            tiny_skia::FillRule::Winding,
            transform,
            clip_mask,
        );
    }

    /// (our own, 24 Dec 2026) A picture that is not turned, rounded or see-through, point by point: the same points as
    /// `draw` gives (`FilterMethod::Linear`: between the four of the picture around each), in a quarter of the time, and a
    /// large one by several processors at once. `place`: where the whole picture stands, `seen`: the part of it that is
    /// drawn. False: this is not such a picture.
    pub fn blit(
        &mut self,
        handle: &raster::Handle,
        filter_method: raster::FilterMethod,
        place: Rectangle,
        seen: Rectangle,
        pixels: &mut tiny_skia::PixmapMut<'_>,
    ) -> bool {
        let mut cache = self.cache.borrow_mut();

        if cache.allocate(handle).is_err() {
            return true;
        }

        let Some(Some(image)) = cache.entries.get(&handle.id()) else {
            return true;
        };

        let (width, height) = (pixels.width() as usize, pixels.height() as usize);
        let Ok(window) = bytemuck::try_cast_slice_mut::<u8, u32>(pixels.data_mut())
        else {
            return false;
        };

        if !image.opaque || !(place.width > 0.0 && place.height > 0.0) {
            return false;
        }

        // (the points whose middle is inside; one right on the edge as tiny-skia has it)
        let inside = |from: f32, long: f32, most: usize| {
            let at = |edge: f32| (edge + 0.5).floor().max(0.0) as usize;
            let end = at(from + long).min(most);
            at(from).min(end)..end
        };
        let columns = inside(seen.x, seen.width, width);
        let rows = inside(seen.y, seen.height, height);

        if columns.is_empty() || rows.is_empty() {
            return true;
        }

        // where a point's middle is in the picture: the two rows (or columns) of it around that, and how far between them it
        // lies, of 256
        let linear = filter_method == raster::FilterMethod::Linear;
        let between = |point: usize, from: f32, long: f32, size: u32| {
            let at = (point as f64 + 0.5 - from as f64) * size as f64 / long as f64;
            let last = size as usize - 1;
            if !linear {
                let one = (at.max(0.0) as usize).min(last);
                return (one, one, 0);
            }
            let at = at - 0.5;
            let low = at.floor();
            let part = ((at - low) * 256.0).round() as u32;
            let on = |v: f64| (v.max(0.0) as usize).min(last);
            (on(low), on(low + 1.0), part)
        };
        let across: Vec<(usize, usize, u32)> = columns
            .clone()
            .map(|x| between(x, place.x, place.width, image.width))
            .collect();
        // (as large as it is, on whole points: copied)
        let plain = across.iter().all(|(_, _, part)| part % 256 == 0)
            && across.windows(2).all(|two| two[1].0 == two[0].0 + 1);
        let (wide, across, columns) =
            (image.width as usize, &across[..], &columns);

        let row = |y: usize, out: &mut [u32]| {
            let (above, below, part) =
                between(y, place.y, place.height, image.height);
            let line = |row: usize| &image.pixels[row * wide..(row + 1) * wide];
            let (above, below) = (line(above), line(below));
            let out = &mut out[columns.clone()];

            if plain && part % 256 == 0 {
                let from = if part == 256 { below } else { above };
                let start =
                    if across[0].2 == 256 { across[0].1 } else { across[0].0 };

                if let Some(from) = from.get(start..start + out.len()) {
                    out.copy_from_slice(from);
                    return;
                }
            }

            for (out, (left, right, share)) in out.iter_mut().zip(across) {
                *out = mix(
                    mix(above[*left], above[*right], *share),
                    mix(below[*left], below[*right], *share),
                    part,
                );
            }
        };

        let lines = &mut window[rows.start * width..rows.end * width];
        let threads = if rows.len() * columns.len() < 300_000 {
            1
        } else {
            std::thread::available_parallelism()
                .map_or(1, std::num::NonZero::get)
                .min(4)
        };
        let each = rows.len().div_ceil(threads);

        std::thread::scope(|scope| {
            let mut parts = lines.chunks_mut(each * width).enumerate();
            let mine = parts.next();

            let draw = |(i, part): (usize, &mut [u32])| {
                for (j, out) in part.chunks_mut(width).enumerate() {
                    row(rows.start + i * each + j, out);
                }
            };

            for part in parts {
                let _ = scope.spawn(move || draw(part));
            }

            if let Some(part) = mine {
                draw(part);
            }
        });

        true
    }

    pub fn trim_cache(&mut self) {
        self.cache.borrow_mut().trim();
    }
}

/// (our own) Between two points: `part` of 256 of the way from one to the other.
#[inline(always)]
fn mix(from: u32, to: u32, part: u32) -> u32 {
    const TWO: u32 = 0x00ff_00ff;
    let (a, b) = (from & TWO, to & TWO);
    let (c, d) = ((from >> 8) & TWO, (to >> 8) & TWO);
    let near = 0x0080_0080;
    let low = ((a * (256 - part) + b * part + near) >> 8) & TWO;
    let high = (c * (256 - part) + d * part + near) & !TWO;
    low | high
}

#[derive(Debug, Default)]
struct Cache {
    entries: FxHashMap<raster::Id, Option<Entry>>,
    hits: FxHashSet<raster::Id>,
}

impl Cache {
    pub fn allocate(
        &mut self,
        handle: &raster::Handle,
    ) -> Result<tiny_skia::PixmapRef<'_>, raster::Error> {
        let id = handle.id();

        if let hash_map::Entry::Vacant(entry) = self.entries.entry(id) {
            let image = match graphics::image::load(handle) {
                Ok(image) => image,
                Err(error) => {
                    let _ = entry.insert(None);

                    return Err(error);
                }
            };

            if image.width() == 0 || image.height() == 0 {
                return Err(raster::Error::Empty);
            }

            let mut buffer =
                vec![0u32; image.width() as usize * image.height() as usize];

            for (i, pixel) in image.pixels().enumerate() {
                let [r, g, b, a] = pixel.0;

                buffer[i] = bytemuck::cast(
                    tiny_skia::ColorU8::from_rgba(b, g, r, a).premultiply(),
                );
            }

            let _ = entry.insert(Some(Entry {
                width: image.width(),
                height: image.height(),
                opaque: image.pixels().all(|pixel| pixel.0[3] == 255),
                pixels: buffer,
            }));
        }

        let _ = self.hits.insert(id);

        Ok(self
            .entries
            .get(&id)
            .unwrap()
            .as_ref()
            .map(|entry| {
                tiny_skia::PixmapRef::from_bytes(
                    bytemuck::cast_slice(&entry.pixels),
                    entry.width,
                    entry.height,
                )
                .expect("Build pixmap from image bytes")
            })
            .expect("Image should be allocated"))
    }

    fn trim(&mut self) {
        self.entries.retain(|key, _| self.hits.contains(key));
        self.hits.clear();
    }
}

#[derive(Debug)]
struct Entry {
    width: u32,
    height: u32,
    /// (our own) nothing of it is see-through
    opaque: bool,
    pixels: Vec<u32>,
}
