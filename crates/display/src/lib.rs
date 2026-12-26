//! The display on the projector, native (public/display.html): what is on the screen (a verse with its reference and
//! its English, a song's slide, a message, a picture, the viewer's QR code, a video's black, nothing) and the display
//! settings, read from the same JSON the old page received, drawn with the page's own rules (its fitting loop, sizes in
//! vh/vw, colours, backgrounds, the picture's placing and zoom, the QR code).
pub mod layout;
pub mod scale;
pub mod state;
pub mod tasbe7na;
pub mod view;
pub mod widgets;

pub use layout::{Fit, Plan, plan};
pub use state::{DisplaySettings, DisplayState, Screen};
pub use view::{Anim, Transition, view};
