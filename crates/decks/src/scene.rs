//! A slide as it is to be drawn, whatever kind of file it came from: boxes in points from the slide's top left corner,
//! with what fills them, their outline and their words. Made anew for each picture and not kept: reading a slide's part
//! again takes less than a thousandth of a second.
use std::sync::Arc;

/// A colour as it is on the screen (sRGB), each part 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
impl Rgba {
    pub const BLACK: Rgba = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const WHITE: Rgba = Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub fn new(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
    }
    /// "FF8800"
    pub fn hex(s: &str) -> Option<Rgba> {
        let v = u32::from_str_radix(s.trim().trim_start_matches('#').get(..6)?, 16).ok()?;
        Some(Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
    pub fn alpha(self, a: f32) -> Rgba {
        Rgba { a, ..self }
    }
}

#[derive(Clone, Debug, Default)]
pub enum Paint {
    #[default]
    None,
    Color(Rgba),
    Grad(Arc<Gradient>),
    Pict(Arc<Picture>),
    /// lines or dots of the first colour on the second, by the name DrawingML has for them ("ltUpDiag")
    Patt(Rgba, Rgba, Arc<str>),
}
impl Paint {
    pub fn is_none(&self) -> bool {
        matches!(self, Paint::None)
    }
    /// One colour for all of it, where only one can be drawn.
    pub fn color(&self) -> Option<Rgba> {
        match self {
            Paint::None | Paint::Pict(_) => None,
            Paint::Color(c) | Paint::Patt(c, ..) => Some(*c),
            Paint::Grad(g) => g.stops.first().map(|s| s.1),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Gradient {
    /// where (0 to 1) and what
    pub stops: Vec<(f32, Rgba)>,
    pub way: Way,
    /// it turns with the shape it fills
    pub turns: bool,
}
#[derive(Clone, Debug)]
pub enum Way {
    /// along a line: degrees clockwise from left to right; `scaled`: the angle is stretched with the shape
    Line { angle: f32, scaled: bool },
    /// outwards from a rectangle inside the shape (its distances from the four edges, 0 to 1)
    Out { round: bool, from: [f32; 4] },
}

/// A picture that fills something.
#[derive(Clone, Debug)]
pub struct Picture {
    /// which of the file's pictures
    pub id: usize,
    /// what is cut off at the left, top, right and bottom (parts of its size; below 0: empty room beside it)
    pub crop: [f32; 4],
    pub fit: Fit,
    pub alpha: f32,
    pub change: Vec<Change>,
}
#[derive(Clone, Debug)]
pub enum Fit {
    /// over the whole shape but for these parts of it at the left, top, right and bottom
    Stretch([f32; 4]),
    /// again and again: moved by, scaled by, mirrored every second time (across, down), from which corner
    Tile { by: (f32, f32), scale: (f32, f32), mirror: (bool, bool), from: Arc<str> },
}
#[derive(Clone, Debug)]
pub enum Change {
    Gray,
    /// black or white by how light it is
    TwoTone(f32),
    /// from the first colour to the second by how light it is
    Duotone(Rgba, Rgba),
    /// brighter, more contrast (-1 to 1)
    Light(f32, f32),
    /// this colour made another (often: invisible)
    Color(Rgba, Rgba),
}

#[derive(Clone, Debug)]
pub struct Line {
    pub width: f32,
    pub paint: Paint,
    /// lengths of dashes and gaps, in line widths
    pub dash: Vec<f32>,
    pub cap: Cap,
    pub join: Join,
    pub head: Option<End>,
    pub tail: Option<End>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cap {
    Flat,
    Round,
    Square,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Join {
    Round,
    Bevel,
    Miter(f32),
}
/// An arrow's head: its shape, how wide and how long (line widths).
#[derive(Clone, Debug)]
pub struct End {
    pub shape: Arc<str>,
    pub wide: f32,
    pub long: f32,
}

#[derive(Clone, Debug)]
pub struct Shadow {
    pub color: Rgba,
    pub blur: f32,
    pub dx: f32,
    pub dy: f32,
    /// its size beside the shape's, and the corner that stays where it is
    pub scale: (f32, f32),
    pub from: (f32, f32),
}
/// Light around something.
#[derive(Clone, Debug)]
pub struct Glow {
    pub color: Rgba,
    pub size: f32,
}
#[derive(Clone, Debug, Default)]
pub struct Effects {
    pub shadow: Option<Shadow>,
    pub glow: Option<Glow>,
    /// how far its edges fade
    pub soft: f32,
}

/// Where a box is: as it lies before it is turned about its middle.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// degrees clockwise
    pub turn: f32,
    pub flip_h: bool,
    pub flip_v: bool,
}

/// How a group's own coordinates lie on what it is in.
#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub at: Place,
    /// its children's: where they begin, and how much larger they become
    pub from: (f32, f32),
    pub by: (f32, f32),
}
impl Group {
    /// A box in the group, as it lies outside it.
    pub fn out(&self, mut p: Place) -> Place {
        let g = self;
        // (one that is turned about a quarter is stretched the other way)
        let q = p.turn.rem_euclid(180.0);
        let (sx, sy) = if (45.0..135.0).contains(&q) { (g.by.1, g.by.0) } else { g.by };
        let c = (((p.x + p.w / 2.0) - g.from.0) * g.by.0 + g.at.x, ((p.y + p.h / 2.0) - g.from.1) * g.by.1 + g.at.y);
        let (w, h) = (p.w * sx, p.h * sy);
        let m = (g.at.x + g.at.w / 2.0, g.at.y + g.at.h / 2.0);
        let (mut dx, mut dy) = (c.0 - m.0, c.1 - m.1);
        if g.at.flip_h {
            dx = -dx;
            p.flip_h = !p.flip_h;
            p.turn = -p.turn;
        }
        if g.at.flip_v {
            dy = -dy;
            p.flip_v = !p.flip_v;
            p.turn = -p.turn;
        }
        let (s, k) = g.at.turn.to_radians().sin_cos();
        let c = (m.0 + dx * k - dy * s, m.1 + dx * s + dy * k);
        Place { x: c.0 - w / 2.0, y: c.1 - h / 2.0, w, h, turn: p.turn + g.at.turn, ..p }
    }
}

/// One outline of a shape, in its box (points from the box's corner).
#[derive(Clone, Debug)]
pub struct Outline {
    pub path: tiny_skia::Path,
    pub fill: Shade,
    pub stroke: bool,
}
/// How one part of a shape takes the shape's colour (the sides of a cube are darker).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shade {
    No,
    As,
    /// lighter (above 0) or darker by this much
    By(f32),
}

/// One thing on a slide.
#[derive(Clone, Debug)]
pub struct Item {
    pub at: Place,
    /// (none: the box itself)
    pub shape: Vec<Outline>,
    pub fill: Paint,
    pub line: Option<Line>,
    pub fx: Effects,
    pub text: Option<Text>,
}

/// The words in a box.
#[derive(Clone, Debug)]
pub struct Text {
    pub paras: Vec<Para>,
    /// the part of the shape's box that is for words (left, top, right, bottom)
    pub area: [f32; 4],
    /// kept free inside it (left, top, right, bottom)
    pub inset: [f32; 4],
    pub anchor: Anchor,
    /// the block of lines in the middle of the box, whatever the lines' own alignment
    pub centered: bool,
    pub wrap: bool,
    /// quarter turns of the words in the box, clockwise
    pub quarter: u8,
    /// degrees more
    pub turn: f32,
    pub columns: u32,
    pub gap: f32,
    /// PowerPoint's own shrinking to fit: the letters' size, and what is taken off the line spacing
    pub scale: f32,
    pub tighter: f32,
    /// made as large as the box is (WordArt)
    pub warp: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    /// both edges, by wider spaces
    Both,
    /// both edges, by longer letters (Arabic: kashida)
    Stretched,
    /// both edges, the last line too
    Spread,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Space {
    /// of a line's height
    Part(f32),
    Points(f32),
}

#[derive(Clone, Debug)]
pub struct Para {
    pub runs: Vec<Run>,
    pub rtl: bool,
    pub align: Align,
    /// from the side it begins at, and from the other
    pub start: f32,
    pub end: f32,
    /// of the first line, more than `start`
    pub indent: f32,
    pub line: Space,
    pub before: Space,
    pub after: Space,
    pub bullet: Option<Bullet>,
    pub tabs: Vec<(f32, Align)>,
    pub tab: f32,
    /// how an empty paragraph is written: it is as high as this
    pub mark: Arc<Style>,
}
#[derive(Clone, Debug)]
pub struct Run {
    /// (`\n`: a new line in the same paragraph; `\t`)
    pub text: String,
    pub style: Arc<Style>,
}
#[derive(Clone, Debug)]
pub struct Bullet {
    pub text: String,
    pub style: Arc<Style>,
    pub picture: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Style {
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    /// lines through it
    pub strike: u8,
    pub fill: Paint,
    pub line: Option<Line>,
    pub fx: Arc<Effects>,
    pub behind: Option<Rgba>,
    pub latin: Arc<str>,
    pub east: Arc<str>,
    /// Arabic, Hebrew and the like
    pub complex: Arc<str>,
    /// raised (above 0) or lowered by this part of its size, and smaller for it
    pub raise: f32,
    /// more room after each letter
    pub spread: f32,
    pub caps: Caps,
    pub kern: bool,
    /// its language is written from the right: its spaces, signs and numbers go that way too
    pub right: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Heavy,
    Dotted,
    Dashed,
    Wavy,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Caps {
    #[default]
    No,
    All,
    Small,
}
impl Default for Style {
    fn default() -> Style {
        Style {
            size: 18.0,
            bold: false,
            italic: false,
            underline: Underline::None,
            strike: 0,
            fill: Paint::Color(Rgba::BLACK),
            line: None,
            fx: Arc::default(),
            behind: None,
            latin: "Arial".into(),
            east: "".into(),
            complex: "Arial".into(),
            raise: 0.0,
            spread: 0.0,
            caps: Caps::No,
            kern: false,
            right: false,
        }
    }
}

/// A slide.
#[derive(Clone, Debug)]
pub struct Scene {
    pub w: f32,
    pub h: f32,
    pub back: Paint,
    pub items: Vec<Item>,
}
