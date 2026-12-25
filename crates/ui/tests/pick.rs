//! Words of paragraphs chosen with the mouse (24 Dec 2026, the user: "I can’t select the transcript. Allow me to select it"),
//! with real mouse events over two sentences laid out one under the other, no window on the screen.
#[path = "common/window.rs"]
mod window;
use aca_ui::{Dir, Held, Para, Picking, para, pick};
use iced::widget::column;
use iced::{Color, Element, Event, Size, Theme, mouse};

type Said = (usize, Picking);
const TEXT: [&str; 3] = ["نعيد لك نحتفل بك أنت فرحتنا", "خلينا نرنم مع بعض ترنيمة يسوع اسمه عجيب هو المسيا يسوع هو القدير هو فادينا يسوع", "This is a sentence in English"];

fn one(i: usize) -> Para {
    let p = para(TEXT[i]).font(aca_ui::fonts::font(aca_ui::fonts::PLEX_ARABIC, 400)).size(20.0).line_height(1.9);
    if i == 2 { p.dir(Dir::Ltr) } else { p.dir(Dir::Rtl) }
}
/// held: in which of them the button went down
fn view(held: Option<usize>, chosen: [Option<(usize, usize)>; 3]) -> Element<'static, Said, Theme, iced::Renderer> {
    let ink = Color::from_rgba(1.0, 0.8, 0.3, 0.3);
    let of = |i: usize| pick(one(i), chosen[i], held.map_or(Held::No, |h| if h == i { Held::Here } else { Held::Elsewhere }), ink, move |p| (i, p));
    column![of(0), of(1), of(2)].spacing(8).into()
}

#[test]
fn words_under_the_mouse() {
    aca_ui::fonts::load().expect("fonts");
    let mut w = window::Window::new(Size::new(400.0, 260.0), 1.0, aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), Theme::Dark, Color::BLACK);
    let button = |down: bool| Event::Mouse(if down { mouse::Event::ButtonPressed(mouse::Button::Left) } else { mouse::Event::ButtonReleased(mouse::Button::Left) });
    let none = [None; 3];
    w.frame(view(None, none), &[]);
    // the first sentence's first word is at its right end, the last at its left; beside them the nearest is meant
    let press = |w: &mut window::Window, x: f32, y: f32| {
        let _ = w.frame(view(None, none), &[window::moved(x, y)]);
        let s = w.frame(view(None, none), &[button(true)]);
        let _ = w.frame(view(None, none), &[button(false)]);
        std::thread::sleep(std::time::Duration::from_millis(5));
        s
    };
    assert_eq!(press(&mut w, 395.0, 20.0), [(0, Picking::From { word: 0, words: 6, clicks: 1 })]);
    assert_eq!(press(&mut w, 5.0, 20.0), [(0, Picking::From { word: 5, words: 6, clicks: 1 })]);
    // the second takes two lines: its words are counted on from line to line, the last in the lower one
    let n = TEXT[1].split_whitespace().count();
    let (up, low) = (press(&mut w, 395.0, 60.0), press(&mut w, 5.0, 98.0));
    assert_eq!(up, [(1, Picking::From { word: 0, words: n, clicks: 1 })]);
    assert_eq!(low, [(1, Picking::From { word: n - 1, words: n, clicks: 1 })]);
    // English from the left
    assert_eq!(press(&mut w, 2.0, 146.0), [(2, Picking::From { word: 0, words: 6, clicks: 1 })]);
    // held and moved: from word to word, each told once; a hand that shakes tells nothing; on into the next sentence
    let _ = press(&mut w, 200.0, 240.0);
    w.frame(view(None, none), &[window::moved(390.0, 20.0)]);
    assert_eq!(w.frame(view(None, none), &[button(true)]).len(), 1);
    assert_eq!(w.frame(view(Some(0), none), &[window::moved(387.0, 21.0)]), []);
    let mut words = Vec::new();
    for x in (0..34).map(|i| 380.0 - i as f32 * 5.0) {
        for (i, p) in w.frame(view(Some(0), [Some((0, words.last().copied().unwrap_or(0))), None, None]), &[window::moved(x, 20.0)]) {
            let Picking::To { word } = p else { panic!("{p:?}") };
            assert_eq!(i, 0);
            words.push(word);
        }
    }
    assert!(words.windows(2).all(|p| p[1] == p[0] + 1) && words.len() >= 4, "{words:?}");
    assert_eq!(w.frame(view(Some(0), [Some((0, 5)), None, None]), &[window::moved(395.0, 60.0)]), [(1, Picking::To { word: 0 })]);
    // let go anywhere: told once
    assert_eq!(w.frame(view(Some(0), none), &[button(false)]), [(0, Picking::LetGo)]);
    assert_eq!(w.frame(view(None, none), &[button(false)]), []);
    // twice at the same place: the word; three times: the sentence. (All before the next drawing, as a quick hand does it.)
    std::thread::sleep(std::time::Duration::from_millis(400));
    w.frame(view(None, none), &[window::moved(390.0, 20.0)]);
    let clicks: Vec<Said> = w.frame(view(None, none), &[button(true), button(false), button(true), button(false), button(true), button(false)]);
    let of = |p: &Said| match p.1 {
        Picking::From { clicks, .. } => clicks as i32,
        Picking::LetGo => 0,
        Picking::To { .. } => -1,
    };
    assert_eq!(clicks.iter().map(of).collect::<Vec<_>>(), [1, 0, 2, 0, 3, 0]);
    // the chosen words are marked, and only they
    let count = |w: &mut window::Window, c: [Option<(usize, usize)>; 3]| {
        w.frame(view(None, c), &[window::moved(200.0, 255.0)]);
        w.px.pixels().iter().filter(|p| (60..95).contains(&p.red().max(p.blue())) && p.green() > 45).count()
    };
    let (no, some, more) = (count(&mut w, none), count(&mut w, [Some((0, 1)), None, None]), count(&mut w, [Some((0, 5)), Some((0, 3)), None]));
    assert!(some > no + 1000 && more > some + 4000, "{no} {some} {more}");
}
