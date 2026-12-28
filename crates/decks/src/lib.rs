//! The PowerPoint tab's files (26 Dec 2026). The user: "It should search the entire computer and show the most recent 5
//! powerpoint slides ... Clicking on it should open in a middle column its contents and the user can press on each slide
//! to make it live. Do this in a very optimized way."
//!
//! `Finder` finds the presentations on this computer; `Deck` is one of them opened, its slides drawn by our own code with
//! no other program, or (`Deck::exact`) by PowerPoint itself where there is one.
mod color;
mod draw;
mod find;
mod fonts;
mod key;
#[cfg(windows)]
mod metafile;
mod odp;
mod odp_path;
mod ole;
mod pictures;
mod ppt;
mod pptx;
mod scene;
mod shapes;
mod text;
mod xml;

use aca_zip as zip;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use find::{Finder, Found, KINDS};
pub use fonts::own_fonts;

/// What is on a slide in words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slide {
    /// what stands in its title (often nothing: song slides have none)
    pub title: String,
    /// all its words, a line for each paragraph
    pub text: String,
    /// left out when the presentation is shown
    pub hidden: bool,
}

/// An opened presentation. It keeps where its slides are and what they share, not the slides themselves.
pub struct Deck {
    kind: Kind,
    slides: Vec<Slide>,
    size: (f32, f32),
    pictures: pictures::Pictures,
    path: PathBuf,
    /// a slide could not be drawn because its file could not be read
    failed: std::sync::atomic::AtomicBool,
}
enum Kind {
    Pptx(pptx::Pptx),
    Ppt(ppt::Ppt),
    Key(key::Key),
    Odp(odp::Odp),
}

impl Deck {
    /// Err: one plain sentence for a person.
    pub fn open(path: &Path) -> Result<Arc<Deck>, String> {
        // (a file no reader was ready for is one that cannot be opened)
        std::panic::catch_unwind(|| Self::read(path)).unwrap_or_else(|_| Err("This presentation could not be read.".into()))
    }
    fn read(path: &Path) -> Result<Arc<Deck>, String> {
        let src = zip::Source::open(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "This file is no longer there.".to_string(),
            std::io::ErrorKind::PermissionDenied => "This file may not be opened.".to_string(),
            _ => "This file could not be read.".to_string(),
        })?;
        let head = src.read(0, src.len().min(8) as usize).ok_or("This file could not be read.")?;
        let deck = |kind, slides, size| Arc::new(Deck { kind, slides, size, pictures: Default::default(), path: path.into(), failed: Default::default() });
        // (by what is in it, not by its name: many a .pps is a .pptx inside)
        if head.starts_with(b"PK") {
            let z = zip::Zip::open(src).ok_or("This presentation is damaged: its file ends too soon.")?;
            if key::Key::is(&z) {
                let (p, slides) = key::Key::open(z).map_err(|e| match e {
                    key::Not::Locked => "This presentation is protected with a password.",
                    key::Not::Old => "This Keynote file is from an old Keynote. In Keynote, export it as PowerPoint (File, Export To).",
                    key::Not::Bare => "This Keynote file has no pictures of its slides in it. In Keynote, export it as PowerPoint (File, Export To).",
                    key::Not::Broken => "This presentation is damaged and cannot be read.",
                })?;
                let size = p.size;
                return Ok(deck(Kind::Key(p), slides, size));
            }
            if odp::Odp::is(&z) {
                let (p, slides) = odp::Odp::open(z).map_err(|e| match e {
                    odp::Not::Locked => "This presentation is protected with a password.",
                    odp::Not::Broken => "This file is not a presentation that can be read.",
                })?;
                let size = p.size;
                return Ok(deck(Kind::Odp(p), slides, size));
            }
            if let Some((p, slides)) = pptx::Pptx::open(z) {
                let size = p.size;
                return Ok(deck(Kind::Pptx(p), slides, size));
            }
        } else if head == ole::MARK {
            let (p, slides) = ppt::Ppt::open(src).map_err(|e| match e {
                ppt::Not::Locked => "This presentation is protected with a password.",
                ppt::Not::Broken => "This presentation is damaged and cannot be read.",
            })?;
            let size = p.size;
            return Ok(deck(Kind::Ppt(p), slides, size));
        }
        Err("This file is not a presentation that can be read.".into())
    }

    pub fn slides(&self) -> &[Slide] {
        &self.slides
    }
    /// Points.
    pub fn size(&self) -> (f32, f32) {
        self.size
    }
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A slide's picture, `width` points wide, from any thread and several at once. None: there is no such slide, or the
    /// file could not be read any more (`trouble` says it in words): the stick it is on was pulled out.
    pub fn draw(&self, slide: usize, width: u32) -> Option<image::RgbaImage> {
        zip::FAILED.set(false);
        let p = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &self.kind {
            Kind::Pptx(p) => draw::draw(&p.scene(slide)?, width, &self.pictures, &|id| p.zip.read(id)),
            Kind::Ppt(p) => draw::draw(&p.scene(slide)?, width, &self.pictures, &|id| p.picture(id)),
            Kind::Key(p) => draw::draw(&p.scene(slide, self.slides.get(slide)?)?, width, &self.pictures, &|id| p.zip.read(id)),
            Kind::Odp(p) => draw::draw(&p.scene(slide)?, width, &self.pictures, &|id| p.zip.read(id)),
        }));
        // (a slide without the picture behind it is not that slide)
        if zip::FAILED.get() {
            self.failed.store(true, std::sync::atomic::Ordering::Relaxed);
            return None;
        }
        p.ok().flatten()
    }
    /// The words of a slide's boxes line by line, as they are broken in the picture (examples/lines.rs sets them against
    /// PowerPoint's: words that wrap where PowerPoint keeps them on one line are the worst difference for a church).
    #[doc(hidden)]
    pub fn lines(&self, slide: usize) -> Vec<Vec<String>> {
        let scene = match &self.kind {
            Kind::Pptx(p) => p.scene(slide),
            Kind::Ppt(p) => p.scene(slide),
            Kind::Key(p) => self.slides.get(slide).and_then(|s| p.scene(slide, s)),
            Kind::Odp(p) => p.scene(slide),
        };
        let boxes = scene.map(|s| s.items).unwrap_or_default();
        boxes.iter().filter_map(|i| i.text.as_ref()).map(|t| text::lines(t, t.area[2] - t.area[0], t.area[3] - t.area[1])).collect()
    }
    /// Why slides cannot be drawn any more, in one plain sentence; none while they can.
    pub fn trouble(&self) -> Option<String> {
        self.failed.load(std::sync::atomic::Ordering::Relaxed).then(|| if self.path.exists() { "This file could not be read." } else { "This file is no longer there." }.to_string())
    }

    /// PowerPoint's own pictures of every slide, as JPEG files in `dir`, one after another in the background; `done` is told
    /// of each. False: not possible here.
    pub fn exact(self: &Arc<Self>, dir: PathBuf, width: u32, done: Arc<dyn Fn(usize, PathBuf) + Send + Sync>) -> bool {
        let _ = (dir, width, done);
        false
    }
}
