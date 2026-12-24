//! (our change, 23 Dec 2026) Boxes: their ground, their outline and their round corners, put on the window point by point as
//! the graphics card's shader has them (vendor/iced_wgpu/src/shader/quad/solid.wgsl). The original filled and stroked a path
//! for each, through a picture and a mask of its own when its corners were rounder than its outline is thick: a page of
//! Settings took 80 ms to draw on a fast PC, and a third of a second on a laptop, at every step of the wheel.
use crate::core::{Color, Rectangle};
use crate::text::Crop;

/// A colour as the window keeps it: blue, green, red, how much it covers, each already lessened by that.
type Point = [u8; 4];

fn premultiplied(color: Color) -> [f32; 4] {
    [
        color.b * color.a,
        color.g * color.a,
        color.r * color.a,
        color.a,
    ]
}

/// v / 255, rounded
fn part(v: u32) -> u32 {
    (v + 128 + ((v + 128) >> 8)) >> 8
}

fn over(under: &mut [u8], point: Point) {
    match point[3] {
        0 => {}
        255 => under.copy_from_slice(&point),
        covered => {
            let rest = 255 - covered as u32;

            for (under, point) in under.iter_mut().zip(point) {
                *under = (point as u32 + part(*under as u32 * rest)).min(255)
                    as u8;
            }
        }
    }
}

/// A box on the window, in its points: `radii` from the top left corner round to the bottom left one.
pub struct Box {
    pub bounds: Rectangle,
    pub radii: [f32; 4],
    pub ground: Color,
    pub outline: Color,
    pub thick: f32,
}

impl Box {
    /// How far a place is from the box's edge: less than 0 inside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let b = &self.bounds;
        let (dx, dy) =
            (x - b.x - b.width / 2.0, y - b.y - b.height / 2.0);
        let [top_left, top_right, bottom_right, bottom_left] = self.radii;
        let radius = match (dx < 0.0, dy < 0.0) {
            (true, true) => top_left,
            (false, true) => top_right,
            (false, false) => bottom_right,
            (true, false) => bottom_left,
        };
        let (qx, qy) = (
            dx.abs() - b.width / 2.0 + radius,
            dy.abs() - b.height / 2.0 + radius,
        );

        qx.max(qy).min(0.0) + qx.max(0.0).hypot(qy.max(0.0)) - radius
    }

    pub fn draw(&self, pixels: &mut tiny_skia::PixmapMut<'_>, crop: Crop) {
        let b = &self.bounds;
        let (ground, outline) =
            (premultiplied(self.ground), premultiplied(self.outline));
        let color = |distance: f32| -> Point {
            let line = if self.thick > 0.0 {
                (0.5 + distance + self.thick).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let covered = (0.5 - distance).clamp(0.0, 1.0) * 255.0;

            std::array::from_fn(|i| {
                ((ground[i] + (outline[i] - ground[i]) * line) * covered)
                    .round() as u8
            })
        };

        let (across, down) = (pixels.width() as i32, pixels.height() as i32);
        let first = |edge: f32, crop: i32| {
            ((edge - 0.5).floor() as i32).max(crop).max(0)
        };
        let last = |edge: f32, crop: i32, most: i32| {
            ((edge + 0.5).ceil() as i32).min(crop).min(most)
        };
        let (x0, x1) = (
            first(b.x, crop.left),
            last(b.x + b.width, crop.right, across),
        );
        let (y0, y1) = (
            first(b.y, crop.top),
            last(b.y + b.height, crop.bottom, down),
        );

        if x0 >= x1 || y0 >= y1 {
            return;
        }

        // Beyond this far from an edge neither a corner nor the outline is met: a row is one colour between its two ends
        let reach = self
            .radii
            .iter()
            .copied()
            .fold(self.thick + 1.0, f32::max);
        let (m0, m1) = (
            ((b.x + reach).ceil() as i32).clamp(x0, x1),
            ((b.x + b.width - reach).floor() as i32).clamp(x0, x1),
        );
        let m1 = m1.max(m0);
        let center = |at: i32| at as f32 + 0.5;
        let ends = |y: f32| -> Vec<Point> {
            (x0..m0)
                .chain(m1..x1)
                .map(|x| color(self.distance(center(x), y)))
                .collect()
        };
        // (the rows between the corners are all alike)
        let plain = ends(b.y + b.height / 2.0);
        let left = (m0 - x0) as usize;
        let data = pixels.data_mut();

        for y in y0..y1 {
            let middle = center(y);
            let inside = (middle - b.y).min(b.y + b.height - middle);
            let own;
            let ends = if inside >= reach {
                &plain
            } else {
                own = ends(middle);
                &own
            };
            let at = (y as usize * across as usize + x0 as usize) * 4;
            let row = &mut data[at..at + (x1 - x0) as usize * 4];

            for (n, point) in ends[..left].iter().enumerate() {
                over(&mut row[n * 4..n * 4 + 4], *point);
            }

            fill(
                &mut row[left * 4..left * 4 + (m1 - m0) as usize * 4],
                color(-inside),
            );

            let from = (m1 - x0) as usize;

            for (n, point) in ends[left..].iter().enumerate() {
                over(&mut row[(from + n) * 4..(from + n) * 4 + 4], *point);
            }
        }
    }
}

fn fill(row: &mut [u8], point: Point) {
    if point[3] == 255
        && let Ok(row) = bytemuck::try_cast_slice_mut::<u8, u32>(row)
    {
        row.fill(u32::from_ne_bytes(point));
    } else if point[3] > 0 {
        for under in row.chunks_exact_mut(4) {
            over(under, point);
        }
    }
}
