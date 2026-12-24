//! Typing in Arabic, in the library's one-line and many-line boxes (23 Dec 2026: "the selected location bar that is showing
//! where the next letter will be is coming behind the letter"; vendor/README.md, "Typing in Arabic"). Looked at in what is
//! drawn: the caret beside the letters' own points.
#[path = "common/window.rs"]
mod window;
use iced::keyboard::{self, Key, Location, Modifiers, key::Named, key::Physical};
use iced::widget::{column, container, text_editor, text_input};
use iced::{Alignment, Color, Element, Event, Length, Rectangle, Size, Theme, mouse};
use iced_renderer::fallback;
use window::{Window, moved};

const W: f32 = 300.0;
/// where the field is, and its room for words (10 px of padding at each side)
const BOX: Rectangle = Rectangle { x: 20.0, y: 20.0, width: 260.0, height: 34.0 };

fn press(key: Named, modifiers: Modifiers) -> Event {
    let key = Key::Named(key);
    Event::Keyboard(keyboard::Event::KeyPressed { key: key.clone(), modified_key: key, physical_key: Physical::Unidentified(keyboard::key::NativeCode::Unidentified), location: Location::Standard, modifiers, text: None, repeat: false })
}
fn letter(c: char) -> Event {
    let key = Key::Character(c.to_string().into());
    Event::Keyboard(keyboard::Event::KeyPressed { key: key.clone(), modified_key: key, physical_key: Physical::Unidentified(keyboard::key::NativeCode::Unidentified), location: Location::Standard, modifiers: Modifiers::empty(), text: Some(c.to_string().into()), repeat: false })
}
fn click(x: f32) -> Vec<Event> {
    let b = mouse::Button::Left;
    vec![moved(x, BOX.y + 17.0), Event::Mouse(mouse::Event::ButtonPressed(b)), Event::Mouse(mouse::Event::ButtonReleased(b))]
}
fn is_arabic(s: &str) -> bool {
    s.chars().find(|c| c.is_alphabetic()).is_some_and(|c| c as u32 >= 0x590)
}

struct Field {
    win: Window,
    said: String,
}
impl Field {
    fn new() -> Field {
        aca_ui::fonts::load().expect("fonts");
        let mut f = Field { win: Window::new(Size::new(W, 74.0), 1.0, aca_ui::fonts::font(aca_ui::fonts::PLEX_ARABIC, 400), Theme::Dark, Color::BLACK), said: String::new() };
        f.happens(&click(150.0));
        f
    }
    fn happens(&mut self, events: &[Event]) {
        for e in events.iter().map(std::slice::from_ref).chain([&[][..]]) {
            let input = text_input("", &self.said)
                .on_input(|s| s)
                .size(16)
                .width(BOX.width)
                .padding([6, 10])
                .font(aca_ui::fonts::font(aca_ui::fonts::PLEX_ARABIC, 400))
                .align_x(if is_arabic(&self.said) { Alignment::End } else { Alignment::Start })
                .style(|_, _| text_input::Style {
                    background: Color::BLACK.into(),
                    border: iced::Border::default(),
                    icon: Color::BLACK,
                    placeholder: Color::BLACK,
                    value: Color::from_rgb(1.0, 0.0, 0.0),
                    selection: Color::from_rgb(0.0, 0.0, 1.0),
                });
            let view: Element<'_, String, Theme, iced::Renderer> = container(input).padding(20).into();
            for s in self.win.frame(view, e) {
                self.said = s;
            }
        }
    }
    fn types(&mut self, s: &str) {
        let keys: Vec<Event> = s.chars().map(letter).collect();
        self.happens(&keys);
    }
    /// The caret's box and the selection's, as drawn.
    fn marks(&mut self) -> (Option<Rectangle>, Vec<Rectangle>) {
        let fallback::Renderer::Secondary(soft) = &mut self.win.renderer else { panic!("the processor's") };
        let all: Vec<(Rectangle, Color)> = soft
            .layers()
            .iter()
            .flat_map(|l| l.quads.iter())
            .filter_map(|(q, b)| match b {
                iced::Background::Color(c) => Some((q.bounds, *c)),
                _ => None,
            })
            .collect();
        (all.iter().find(|(b, _)| b.width == 1.0).map(|x| x.0), all.iter().filter(|(_, c)| c.b == 1.0 && c.r == 0.0).map(|x| x.0).collect())
    }
    fn caret(&mut self) -> f32 {
        self.marks().0.expect("a caret").x
    }
    /// The columns the letters' own points are in (without the caret's).
    fn ink(&mut self) -> (f32, f32) {
        let caret = self.marks().0.map(|c| c.x as usize);
        let w = W as usize;
        let on: Vec<usize> = (0..w).filter(|x| Some(*x) != caret && (22..52).any(|y| self.win.px.pixels()[y * w + x].blue() > 90)).collect();
        (*on.first().expect("letters") as f32, *on.last().expect("letters") as f32 + 1.0)
    }
}

/// After each letter typed, the caret is where the next one will be.
#[test]
fn the_caret_follows_the_last_letter() {
    for (said, arabic) in [("اقو", true), ("اقوياء في المسيح", true), ("لا", true), ("سلام", true), ("strong in Christ", false), ("Jn 3:16", false)] {
        let mut f = Field::new();
        for c in said.chars() {
            f.types(&c.to_string());
            if c == ' ' {
                continue;
            }
            let (caret, (left, right)) = (f.caret(), f.ink());
            if arabic {
                assert!(caret < left + 0.5 && caret > left - 5.0, "«{}»: the caret is at {caret}, the letters from {left} to {right}", f.said);
                assert!(right > BOX.x + BOX.width - 14.0, "an Arabic line begins at the right: {right}");
            } else {
                assert!(caret + 0.5 > right - 1.0 && caret < right + 5.0, "{}: the caret is at {caret}, the letters from {left} to {right}", f.said);
            }
        }
        assert_eq!(f.said, said);
    }
}

/// A space, a number, an English word in an Arabic line.
#[test]
fn the_caret_in_a_mixed_line() {
    let mut f = Field::new();
    f.types("يوحنا");
    let word = f.caret();
    f.types(" ");
    assert!(f.caret() < word - 2.0, "a space moves the caret on, to the left");
    let space = f.caret();
    f.types("3");
    // (a number in an Arabic line stands to the left of the word; its next digit goes to its right)
    let (left, _) = f.ink();
    assert!(left < space, "the number is to the left: {left}, {space}");
    assert!(f.caret() > left + 3.0 && f.caret() <= space + 2.0, "after the digit: {} ({left}..{space})", f.caret());
    f.types("16");
    assert_eq!(f.said, "يوحنا 316");
}

/// An arrow key goes the way it points, and Backspace takes the letter before the caret.
#[test]
fn the_arrows_go_the_way_they_point() {
    let mut f = Field::new();
    f.types("سلام");
    let none = Modifiers::empty();
    let end = f.caret();
    f.happens(&[press(Named::ArrowRight, none)]);
    let one = f.caret();
    assert!(one > end + 3.0, "right in Arabic: {end} then {one}");
    f.happens(&[press(Named::ArrowRight, none)]);
    assert!(f.caret() > one + 1.0);
    f.happens(&[press(Named::ArrowLeft, none), press(Named::ArrowLeft, none)]);
    assert_eq!(f.caret(), end, "and back");
    f.happens(&[press(Named::Home, none)]);
    assert!(f.caret() > f.ink().1 - 2.0, "Home is the right end");
    f.happens(&[press(Named::End, none), press(Named::Backspace, none)]);
    assert_eq!(f.said, "سلا");
    let mut f = Field::new();
    f.types("peace");
    let end = f.caret();
    f.happens(&[press(Named::ArrowLeft, none)]);
    assert!(f.caret() < end - 3.0, "left in English");
}

/// What is chosen is seen: all of it, or a part of an Arabic word (it was not to be seen at all).
#[test]
fn a_selection_covers_its_letters() {
    let mut f = Field::new();
    f.types("اقوياء في المسيح");
    let (left, right) = f.ink();
    let shift = Modifiers::SHIFT;
    f.happens(&[Event::Keyboard(keyboard::Event::ModifiersChanged(shift)), press(Named::Home, shift)]);
    let all = f.marks().1;
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(all[0].x <= left + 1.0 && all[0].x + all[0].width >= right - 1.0, "{all:?} over {left}..{right}");
    f.happens(&[Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::empty())), press(Named::End, Modifiers::empty())]);
    f.happens(&[Event::Keyboard(keyboard::Event::ModifiersChanged(shift)), press(Named::ArrowRight, shift), press(Named::ArrowRight, shift)]);
    let two = f.marks().1;
    assert!(two.len() == 1 && two[0].x < left + 2.0 && two[0].width > 4.0 && two[0].width < 40.0, "its last two letters: {two:?} from {left}");
    f.types("ة");
    assert_eq!(f.said, "اقوياء في المسة");
}

/// Pressed to the left of an Arabic line: its end. To the right: its beginning. In a word: there.
#[test]
fn a_press_puts_the_caret_there() {
    let mut f = Field::new();
    f.types("سلام لكم");
    let (left, right) = f.ink();
    let end = f.caret();
    f.happens(&click(BOX.x + BOX.width - 3.0));
    assert!(f.caret() > right - 2.0, "the beginning, at the right: {}", f.caret());
    f.happens(&click(BOX.x + 30.0));
    assert_eq!(f.caret(), end, "the end, at the left");
    let mid = (left + right) / 2.0;
    f.happens(&click(mid));
    assert!((f.caret() - mid).abs() < 9.0, "{} for a press at {mid}", f.caret());
}

/// A line longer than its box: its end is seen while it is typed, its beginning when nobody types in it.
#[test]
fn a_long_line_is_moved_as_it_should() {
    let long = "نعمة ربنا يسوع المسيح ومحبة الله الآب وشركة وعطية وموهبة الروح القدس تكون مع جميعكم";
    let mut f = Field::new();
    f.types(long);
    let caret = f.caret() - BOX.x;
    // (the marks are where they are drawn, moved with the words)
    let at = |f: &mut Field| {
        let w = W as usize;
        (0..w).find(|x| (28..44).all(|y| f.win.px.pixels()[y * w + x].blue() > 200)).map(|x| x as f32)
    };
    let seen = at(&mut f).expect("the caret is seen");
    assert!(seen >= BOX.x && seen < BOX.x + 20.0, "at the left end of the box: {seen} ({caret})");
    f.happens(&[press(Named::Home, Modifiers::empty())]);
    let seen = at(&mut f).expect("the caret is seen");
    assert!(seen > BOX.x + BOX.width - 20.0 && seen <= BOX.x + BOX.width, "at the right end: {seen}");
    let first = f.win.px.clone();
    f.happens(&[press(Named::End, Modifiers::empty())]);
    f.happens(&[moved(5.0, 5.0), Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))]);
    assert!(at(&mut f).is_none(), "not typed in: no caret");
    // its beginning is there again: the same points as with the caret at the beginning, but for the caret
    let same = f.win.px.pixels().iter().zip(first.pixels()).filter(|(a, b)| a.blue().abs_diff(b.blue()) > 60).count();
    assert!(same < 60, "its first words are shown: {same} points differ");
}

/// The many-line box (a message for the screen, a report to the developer).
#[test]
fn the_caret_in_many_lines() {
    aca_ui::fonts::load().expect("fonts");
    let font = aca_ui::fonts::font(aca_ui::fonts::PLEX_ARABIC, 400);
    let mut win = Window::new(Size::new(260.0, 140.0), 1.0, font, Theme::Dark, Color::BLACK);
    let mut content = text_editor::Content::new();
    let happens = |win: &mut Window, content: &mut text_editor::Content, events: &[Event]| {
        for e in events.iter().map(std::slice::from_ref).chain([&[][..]]) {
            let ed = text_editor(content).on_action(|a| a).size(16).font(font).height(Length::Fill).padding(10).style(|_, _| text_editor::Style {
                background: Color::BLACK.into(),
                border: iced::Border::default(),
                placeholder: Color::BLACK,
                value: Color::from_rgb(1.0, 0.0, 0.0),
                selection: Color::from_rgb(0.0, 0.0, 1.0),
            });
            let view: Element<'_, text_editor::Action, Theme, iced::Renderer> = column![ed].into();
            let said = win.frame(view, e);
            said.into_iter().for_each(|a| content.perform(a));
        }
    };
    let b = mouse::Button::Left;
    happens(&mut win, &mut content, &[moved(100.0, 40.0), Event::Mouse(mouse::Event::ButtonPressed(b)), Event::Mouse(mouse::Event::ButtonReleased(b))]);
    let marks = |win: &mut Window| -> Vec<Rectangle> {
        let fallback::Renderer::Secondary(soft) = &mut win.renderer else { panic!("the processor's") };
        soft.layers().iter().flat_map(|l| l.quads.iter()).map(|(q, _)| q.bounds).filter(|b| b.width < 250.0).collect()
    };
    let keys = |s: &str| -> Vec<Event> { s.chars().map(|c| if c == '\n' { press(Named::Enter, Modifiers::empty()) } else { letter(c) }).collect() };
    let left_ink = |win: &Window, y: std::ops::Range<usize>, skip: usize| (0..260usize).find(|x| *x != skip && y.clone().any(|y| win.px.pixels()[y * 260 + x].blue() > 90)).map(|x| x as f32);
    let mut top = 0.0;
    for (n, line) in ["سلام", "نعمة لكم"].iter().enumerate() {
        happens(&mut win, &mut content, &keys(line));
        let caret = *marks(&mut win).iter().find(|m| m.width <= 2.0).expect("a caret");
        let rows = caret.y as usize + 2..(caret.y + caret.height) as usize - 2;
        let left = left_ink(&win, rows, caret.x as usize).expect("letters");
        assert!(caret.x < left + 0.5 && caret.x > left - 6.0, "line {n}: the caret at {caret:?}, the letters from {left}");
        assert!(caret.y > top, "on its own line");
        top = caret.y + 1.0;
        happens(&mut win, &mut content, &keys("\n"));
    }
    // chosen with the keyboard: seen, over the letters
    happens(&mut win, &mut content, &[press(Named::ArrowUp, Modifiers::empty())]);
    happens(&mut win, &mut content, &[press(Named::Home, Modifiers::empty())]);
    happens(&mut win, &mut content, &[press(Named::End, Modifiers::SHIFT)]);
    let sel: Vec<Rectangle> = marks(&mut win).into_iter().filter(|m| m.width > 3.0).collect();
    assert!(sel.iter().any(|m| m.x + m.width > 240.0 && m.width > 30.0 && m.width < 120.0), "the second line, from the right: {sel:?}");
}
