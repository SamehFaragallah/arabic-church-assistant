//! Where each part of the two columns is, for the tabs that follow the scroll (the page's spy() read
//! getBoundingClientRect; here a widget operation reads the laid-out containers by their ids).
use iced::advanced::widget::{Id, Operation, operation::Outcome, operation::Scrollable};
use iced::{Rectangle, Vector};

pub const MAIN_ID: &str = "settings-main";
pub const SIDE_ID: &str = "settings-side";

/// The parts and groups of both columns: (id, column 0 main / 1 side, top in its column's content, height), and each
/// column's (height on the screen, height of its content, how far it is scrolled).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tops {
    pub parts: Vec<(String, usize, f32, f32)>,
    pub cols: [(f32, f32, f32); 2],
}
impl Tops {
    pub fn of(&self, id: &str) -> Option<(usize, f32, f32)> {
        self.parts.iter().find(|p| p.0 == id).map(|p| (p.1, p.2, p.3))
    }
}

/// The ids given to the parts' containers ("part-engine", "grp-speech").
pub fn part_id(name: &str) -> Id {
    Id::from(format!("part-{name}"))
}
pub fn grp_id(name: &str) -> Id {
    Id::from(format!("grp-{name}"))
}

pub struct Measure {
    names: Vec<(Id, String)>,
    col: Option<usize>,
    origin: [f32; 2],
    out: Tops,
}
impl Measure {
    /// `names`: the part and group names to look for.
    pub fn new(parts: &[&str], groups: &[&str]) -> Measure {
        let mut names: Vec<(Id, String)> = parts.iter().map(|n| (part_id(n), n.to_string())).collect();
        names.extend(groups.iter().map(|n| (grp_id(n), format!("grp-{n}"))));
        Measure { names, col: None, origin: [0.0; 2], out: Tops::default() }
    }
}
impl Operation<Tops> for Measure {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Tops>)) {
        operate(self);
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        let (Some(id), Some(col)) = (id, self.col) else { return };
        if let Some((_, name)) = self.names.iter().find(|(i, _)| i == id) {
            self.out.parts.push((name.clone(), col, bounds.y - self.origin[col], bounds.height));
        }
    }
    fn scrollable(&mut self, id: Option<&Id>, bounds: Rectangle, content: Rectangle, translation: Vector, _: &mut dyn Scrollable) {
        let col = match id {
            Some(i) if *i == Id::new(MAIN_ID) => 0,
            Some(i) if *i == Id::new(SIDE_ID) => 1,
            _ => return,
        };
        self.col = Some(col);
        self.origin[col] = content.y;
        self.out.cols[col] = (bounds.height, content.height, translation.y);
    }
    fn finish(&self) -> Outcome<Tops> {
        Outcome::Some(self.out.clone())
    }
}
