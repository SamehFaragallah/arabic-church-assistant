//! Weighs what the video view adds to a program (21 Dec 2026): an iced daemon with one window, built twice in the
//! release profile, once as it is and once with ACA_VIDEO_WEIGH set at build time, when it makes the view in its window.
//! Only built, never run (see NOTES.md, "Costs"); its state names no type of this crate, so the plain build has none
//! of it.
use std::any::Any;
use std::sync::Arc;

use iced::window;

type View = Arc<dyn Any + Send + Sync>;

#[derive(Debug, Clone)]
enum Msg {
    Opened(window::Id),
    Made(Option<View>),
}

struct State {
    view: Option<View>,
}

fn update(s: &mut State, m: Msg) -> iced::Task<Msg> {
    match m {
        Msg::Opened(id) if option_env!("ACA_VIDEO_WEIGH").is_some() => window::run(id, |w| {
            let o = aca_video::VideoOptions::new("http://127.0.0.1:9", std::path::Path::new("weigh"));
            aca_video::open(w, o, |_| {}).ok().map(|h| Arc::new(h) as View)
        })
        .map(Msg::Made),
        Msg::Opened(_) => iced::exit(),
        Msg::Made(v) => {
            s.view = v;
            iced::exit()
        }
    }
}

fn view(_: &State, _: window::Id) -> iced::Element<'_, Msg> {
    iced::widget::text("").into()
}

fn main() -> iced::Result {
    iced::daemon(
        || {
            let (_, open) = window::open(window::Settings::default());
            (State { view: None }, open.map(Msg::Opened))
        },
        update,
        view,
    )
    .run()
}
