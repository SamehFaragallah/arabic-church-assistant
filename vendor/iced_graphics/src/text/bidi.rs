//! (our change, 23 Dec 2026) Where the caret stands and what a selection covers in a line of Arabic, of English, or of
//! both: vendor/README.md. The library took every line for one that runs to the right: typing Arabic, the caret stood
//! before the last letter instead of after it, a selection was not to be seen, and the arrow keys went the other way.
use crate::core::Rectangle;

use cosmic_text::{Buffer, BufferLine, LayoutGlyph};
use unicode_segmentation::UnicodeSegmentation;

/// One letter as a person counts them (a grapheme): where it stands, and which way it runs.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Letter {
    left: f32,
    right: f32,
    rtl: bool,
}

/// The letters of one line on the screen, in the order they are said.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Letters {
    letters: Vec<Letter>,
    /// where each letter starts in the text, and where the last one ends, in bytes
    starts: Vec<usize>,
    /// the line runs to the left
    pub rtl: bool,
}

impl Letters {
    /// The first line of a text (what a one-line field holds).
    pub fn first(buffer: &Buffer) -> Option<Self> {
        let run = buffer.layout_runs().next()?;

        Some(Self::of(run.text, run.glyphs, run.rtl))
    }

    /// The letters of `text` that `glyphs` draw: all of it, or one line of a paragraph.
    pub fn of(text: &str, glyphs: &[LayoutGlyph], rtl: bool) -> Self {
        let from = glyphs.iter().map(|g| g.start).min().unwrap_or(0);
        let to = glyphs.iter().map(|g| g.end).max().unwrap_or(0);
        let part = text.get(from..to).unwrap_or_default();

        let mut starts: Vec<usize> = part
            .grapheme_indices(true)
            .map(|(at, _)| from + at)
            .collect();
        let mut places: Vec<Option<Letter>> = vec![None; starts.len()];
        starts.push(to);

        for glyph in glyphs {
            // (a glyph may be several letters, as «لا» is, and a letter several glyphs, as one with its harakat is)
            let first = starts.partition_point(|at| *at <= glyph.start) - 1;
            let last = starts.partition_point(|at| *at < glyph.end);
            let count = last.saturating_sub(first).max(1);
            let share = glyph.w / count as f32;
            let runs_left = glyph.level.is_rtl();

            for n in 0..count {
                let Some(place) = places.get_mut(first + n) else {
                    break;
                };
                let nth = if runs_left { count - 1 - n } else { n };
                let left = glyph.x + share * nth as f32;

                *place = Some(match *place {
                    Some(seen) => Letter {
                        left: seen.left.min(left),
                        right: seen.right.max(left + share),
                        ..seen
                    },
                    None => Letter {
                        left,
                        right: left + share,
                        rtl: runs_left,
                    },
                });
            }
        }

        // (a letter that nothing is drawn for: no room, after the one before it)
        let mut at = Letter { left: 0.0, right: 0.0, rtl };
        let letters = places
            .into_iter()
            .map(|place| {
                at = place.unwrap_or_else(|| {
                    let edge = if at.rtl { at.left } else { at.right };

                    Letter { left: edge, right: edge, ..at }
                });
                at
            })
            .collect();

        Self { letters, starts, rtl }
    }

    /// Where the caret stands after the first `count` letters: after the last of them, on the side it runs to; before the
    /// first one when there are none.
    pub fn caret(&self, count: usize) -> f32 {
        let after = count.min(self.letters.len());

        match after.checked_sub(1) {
            Some(last) => {
                let letter = self.letters[last];

                if letter.rtl { letter.left } else { letter.right }
            }
            None => self.letters.first().map_or(0.0, |letter| {
                if letter.rtl { letter.right } else { letter.left }
            }),
        }
    }

    /// The caret after `count` letters, one point wide, stands to the left of this place: it follows a letter that runs to
    /// the left (over it, it would hide the letter's end).
    pub fn caret_is_left(&self, count: usize) -> bool {
        let after = count.min(self.letters.len());

        after > 0 && self.letters[after - 1].rtl
    }

    /// The parts of the line that the letters `from..to` cover: more than one where Arabic and English meet.
    pub fn covered(&self, from: usize, to: usize) -> Vec<(f32, f32)> {
        let to = to.min(self.letters.len());
        let mut parts: Vec<(f32, f32)> = self
            .letters
            .get(from..to)
            .unwrap_or_default()
            .iter()
            .map(|letter| (letter.left, letter.right))
            .collect();

        parts.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut joined: Vec<(f32, f32)> = Vec::new();

        for part in parts {
            match joined.last_mut() {
                Some(last) if part.0 <= last.1 + 0.5 => {
                    last.1 = last.1.max(part.1);
                }
                _ => joined.push(part),
            }
        }

        joined
    }

    /// How many letters come before the byte `index` of the text.
    pub fn before(&self, index: usize) -> usize {
        self.starts[..self.letters.len()].partition_point(|at| *at < index)
    }

    /// Where the letters start and end in the text, in bytes.
    pub fn bytes(&self) -> (usize, usize) {
        (
            self.starts.first().copied().unwrap_or(0),
            self.starts.last().copied().unwrap_or(0),
        )
    }
}

/// The lines of one paragraph on the screen, each with its letters.
pub fn lines(line: &BufferLine) -> Vec<Letters> {
    let rtl = line.shape_opt().is_some_and(|shape| shape.rtl);

    line.layout_opt().map_or_else(Vec::new, |layout| {
        layout
            .iter()
            .map(|visual| Letters::of(line.text(), &visual.glyphs, rtl))
            .collect()
    })
}

/// The line of a paragraph that the byte `index` stands in. In a word broken over two lines the place of the break is in
/// both: in the first when `before` says so (the caret came there from it).
pub fn line_at(lines: &[Letters], index: usize, before: bool) -> usize {
    let line = lines
        .partition_point(|line| line.bytes().0 <= index)
        .saturating_sub(1);
    let broken = line > 0
        && lines[line].bytes().0 == index
        && lines[line - 1].bytes().1 == index;

    if before && broken { line - 1 } else { line }
}

/// The parts of a paragraph's lines that its bytes `from..to` cover, each `height` tall: the first line at `top`.
pub fn covered(
    line: &BufferLine,
    (from, to): (usize, usize),
    top: f32,
    height: f32,
) -> Vec<Rectangle> {
    lines(line)
        .iter()
        .enumerate()
        .flat_map(|(n, letters)| {
            letters
                .covered(letters.before(from), letters.before(to))
                .into_iter()
                .map(move |(left, right)| Rectangle {
                    x: left,
                    y: top + n as f32 * height,
                    width: right - left,
                    height,
                })
        })
        .filter(|part| part.width > 0.0)
        .collect()
}
