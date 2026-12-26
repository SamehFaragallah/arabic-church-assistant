//! Colours as DrawingML writes them: a value or a name of the theme's, then what is done to it, in the order it is written.
use crate::scene::Rgba;
use crate::xml::El;

/// The theme's twelve colours, by the names a slide uses for them.
#[derive(Clone, Debug)]
pub struct Colors {
    /// dk1 lt1 dk2 lt2 accent1..6 hlink folHlink
    pub theme: [Rgba; 12],
    /// which of them bg1 tx1 bg2 tx2 accent1..6 hlink folHlink are
    pub map: [u8; 12],
    /// what "phClr" is: the colour a shape gives to a fill of the theme's
    pub own: Option<Rgba>,
}
pub const THEME: [&str; 12] = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
pub const MAPPED: [&str; 12] = ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
/// bg1 is lt1, tx1 is dk1, and so on.
pub const USUAL: [u8; 12] = [1, 0, 3, 2, 4, 5, 6, 7, 8, 9, 10, 11];

impl Default for Colors {
    fn default() -> Colors {
        let c = |v: u32| Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8);
        Colors { theme: [0x000000, 0xFFFFFF, 0x44546A, 0xE7E6E6, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47, 0x0563C1, 0x954F72].map(c), map: USUAL, own: None }
    }
}
impl Colors {
    pub fn named(&self, n: &str) -> Option<Rgba> {
        if n == "phClr" {
            return self.own;
        }
        if let Some(i) = MAPPED.iter().position(|m| *m == n) {
            return Some(self.theme[self.map[i] as usize]);
        }
        THEME.iter().position(|m| *m == n).map(|i| self.theme[i])
    }
    pub fn with(&self, own: Option<Rgba>) -> Colors {
        Colors { own, ..self.clone() }
    }
    /// The first colour in an element (a:solidFill, a:gs, a:fgClr, ...).
    pub fn first(&self, e: El) -> Option<Rgba> {
        e.all().find_map(|c| self.one(c))
    }
    /// A colour element itself.
    pub fn one(&self, c: El) -> Option<Rgba> {
        let base = match c.name() {
            "srgbClr" => Rgba::hex(c.attr("val")?)?,
            "schemeClr" => self.named(c.attr("val")?)?,
            "sysClr" => c.attr("lastClr").and_then(Rgba::hex).or_else(|| system(c.attr("val")?))?,
            "prstClr" => preset(c.attr("val")?)?,
            "scrgbClr" => {
                let v = |n| part(c.attr(n)).map(|v| to_screen(v.clamp(0.0, 1.0)));
                Rgba { r: v("r")?, g: v("g")?, b: v("b")?, a: 1.0 }
            }
            "hslClr" => from_hsl(angle(c.attr("hue")) / 360.0, part(c.attr("sat"))?, part(c.attr("lum"))?),
            _ => return None,
        };
        Some(c.all().fold(base, changed))
    }
}

/// "50000" and "50%" are both a half.
pub fn part(v: Option<&str>) -> Option<f32> {
    let v = v?.trim();
    match v.strip_suffix('%') {
        Some(p) => p.parse::<f32>().ok().map(|p| p / 100.0),
        None => v.parse::<f32>().ok().map(|p| p / 100_000.0),
    }
    .filter(|v| v.is_finite())
}
/// 60,000 to a degree
pub fn angle(v: Option<&str>) -> f32 {
    v.and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0) / 60_000.0
}

/// By how much light there is, and back.
pub fn to_light(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
pub fn to_screen(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
pub fn to_hsl(c: Rgba) -> (f32, f32, f32) {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d <= 0.0 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == c.r {
        (c.g - c.b) / d + if c.g < c.b { 6.0 } else { 0.0 }
    } else if max == c.g {
        (c.b - c.r) / d + 2.0
    } else {
        (c.r - c.g) / d + 4.0
    };
    (h / 6.0, s, l)
}
pub fn from_hsl(h: f32, s: f32, l: f32) -> Rgba {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let one = |t: f32| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    Rgba { r: one(h + 1.0 / 3.0), g: one(h), b: one(h - 1.0 / 3.0), a: 1.0 }
}

/// One change to a colour. (Shades and tints are by light, brightness and saturation by the numbers on the screen, as
/// PowerPoint reckons them.)
fn changed(c: Rgba, m: El) -> Rgba {
    let v = part(m.attr("val"));
    let light = |f: &dyn Fn(f32) -> f32| {
        let g = |x: f32| to_screen(f(to_light(x)).clamp(0.0, 1.0));
        Rgba { r: g(c.r), g: g(c.g), b: g(c.b), a: c.a }
    };
    let hsl = |f: &dyn Fn((f32, f32, f32)) -> (f32, f32, f32)| {
        let (h, s, l) = f(to_hsl(c));
        from_hsl(h, s, l).alpha(c.a)
    };
    match (m.name(), v) {
        ("alpha", Some(v)) => c.alpha(v.clamp(0.0, 1.0)),
        ("alphaMod", Some(v)) => c.alpha((c.a * v).clamp(0.0, 1.0)),
        ("alphaOff", Some(v)) => c.alpha((c.a + v).clamp(0.0, 1.0)),
        ("lumMod", Some(v)) => hsl(&|(h, s, l)| (h, s, l * v)),
        ("lumOff", Some(v)) => hsl(&|(h, s, l)| (h, s, l + v)),
        ("lum", Some(v)) => hsl(&|(h, s, _)| (h, s, v)),
        ("satMod", Some(v)) => hsl(&|(h, s, l)| (h, s * v, l)),
        ("satOff", Some(v)) => hsl(&|(h, s, l)| (h, s + v, l)),
        ("sat", Some(v)) => hsl(&|(h, _, l)| (h, v, l)),
        ("hueMod", Some(v)) => hsl(&|(h, s, l)| (h * v, s, l)),
        ("hueOff", _) => hsl(&|(h, s, l)| (h + angle(m.attr("val")) / 360.0, s, l)),
        ("hue", _) => hsl(&|(_, s, l)| (angle(m.attr("val")) / 360.0, s, l)),
        ("shade", Some(v)) => light(&|x| x * v),
        ("tint", Some(v)) => light(&|x| x * v + 1.0 - v),
        ("inv", _) => light(&|x| 1.0 - x),
        ("comp", _) => hsl(&|(h, s, l)| (h + 0.5, s, l)),
        ("gray", _) => {
            let l = to_screen(0.2126 * to_light(c.r) + 0.7152 * to_light(c.g) + 0.0722 * to_light(c.b));
            Rgba { r: l, g: l, b: l, a: c.a }
        }
        ("gamma", _) => Rgba { r: to_screen(c.r), g: to_screen(c.g), b: to_screen(c.b), a: c.a },
        ("invGamma", _) => Rgba { r: to_light(c.r), g: to_light(c.g), b: to_light(c.b), a: c.a },
        (n, Some(v)) => {
            let mut p = [to_light(c.r), to_light(c.g), to_light(c.b)];
            let (i, how) = if let Some(h) = n.strip_prefix("red") {
                (0, h)
            } else if let Some(h) = n.strip_prefix("green") {
                (1, h)
            } else if let Some(h) = n.strip_prefix("blue") {
                (2, h)
            } else {
                return c;
            };
            p[i] = match how {
                "" => v,
                "Mod" => p[i] * v,
                "Off" => p[i] + v,
                _ => p[i],
            };
            let [r, g, b] = p.map(|x| to_screen(x.clamp(0.0, 1.0)));
            Rgba { r, g, b, a: c.a }
        }
        _ => c,
    }
}

fn system(n: &str) -> Option<Rgba> {
    Some(match n {
        "window" | "btnHighlight" | "captionText" | "highlightText" => Rgba::WHITE,
        "windowText" | "btnText" | "menuText" | "infoText" | "windowFrame" => Rgba::BLACK,
        "btnFace" | "menu" | "3dLight" | "scrollBar" | "activeBorder" | "inactiveBorder" => Rgba::new(0xF0, 0xF0, 0xF0),
        "btnShadow" | "grayText" => Rgba::new(0x80, 0x80, 0x80),
        "highlight" | "hotLight" => Rgba::new(0x00, 0x78, 0xD7),
        _ => return None,
    })
}

/// The colours with names (the web's, some of them shortened: "dkBlue", "ltGray", "medOrchid").
pub fn preset(n: &str) -> Option<Rgba> {
    let mut long = n.to_ascii_lowercase();
    if n.starts_with("dk") || n.starts_with("lt") {
        long = format!("{}{}", if n.starts_with("dk") { "dark" } else { "light" }, &long[2..]);
    } else if n.starts_with("med") && !n.starts_with("medium") {
        long = format!("medium{}", &long[3..]);
    }
    const NAMES: &str = "aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 azure f0ffff beige f5f5dc bisque ffe4c4 black 000000 blanchedalmond ffebcd blue 0000ff blueviolet 8a2be2 brown a52a2a burlywood deb887 cadetblue 5f9ea0 chartreuse 7fff00 chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk fff8dc crimson dc143c cyan 00ffff darkblue 00008b darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 darkgrey a9a9a9 darkgreen 006400 darkkhaki bdb76b darkmagenta 8b008b darkolivegreen 556b2f darkorange ff8c00 darkorchid 9932cc darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f darkslateblue 483d8b darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1 darkviolet 9400d3 deeppink ff1493 deepskyblue 00bfff dimgray 696969 dimgrey 696969 dodgerblue 1e90ff firebrick b22222 floralwhite fffaf0 forestgreen 228b22 fuchsia ff00ff gainsboro dcdcdc ghostwhite f8f8ff gold ffd700 goldenrod daa520 gray 808080 grey 808080 green 008000 greenyellow adff2f honeydew f0fff0 hotpink ff69b4 indianred cd5c5c indigo 4b0082 ivory fffff0 khaki f0e68c lavender e6e6fa lavenderblush fff0f5 lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan e0ffff lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgrey d3d3d3 lightgreen 90ee90 lightpink ffb6c1 lightsalmon ffa07a lightseagreen 20b2aa lightskyblue 87cefa lightslategray 778899 lightslategrey 778899 lightsteelblue b0c4de lightyellow ffffe0 lime 00ff00 limegreen 32cd32 linen faf0e6 magenta ff00ff maroon 800000 mediumaquamarine 66cdaa mediumblue 0000cd mediumorchid ba55d3 mediumpurple 9370db mediumseagreen 3cb371 mediumslateblue 7b68ee mediumspringgreen 00fa9a mediumturquoise 48d1cc mediumvioletred c71585 midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin ffe4b5 navajowhite ffdead navy 000080 oldlace fdf5e6 olive 808000 olivedrab 6b8e23 orange ffa500 orangered ff4500 orchid da70d6 palegoldenrod eee8aa palegreen 98fb98 paleturquoise afeeee palevioletred db7093 papayawhip ffefd5 peachpuff ffdab9 peru cd853f pink ffc0cb plum dda0dd powderblue b0e0e6 purple 800080 red ff0000 rosybrown bc8f8f royalblue 4169e1 saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee sienna a0522d silver c0c0c0 skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 snow fffafa springgreen 00ff7f steelblue 4682b4 tan d2b48c teal 008080 thistle d8bfd8 tomato ff6347 turquoise 40e0d0 violet ee82ee wheat f5deb3 white ffffff whitesmoke f5f5f5 yellow ffff00 yellowgreen 9acd32";
    let mut it = NAMES.split(' ');
    while let (Some(k), Some(v)) = (it.next(), it.next()) {
        if k == long {
            return Rgba::hex(v);
        }
    }
    None
}
