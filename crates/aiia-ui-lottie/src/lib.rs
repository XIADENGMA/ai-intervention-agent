//! A canvas player for the static Lottie subset that the page uses.
//!
//! It replaces `lottie.min.js` for animations without animated properties. It reads the file
//! ([`parse`]), makes the same canvas calls as lottie-web 5.12 ([`Renderer`]) and keeps the frame
//! clock ([`Clock`]). The canvas is a trait ([`Canvas2d`]), so the host tests record the calls.
//! In the browser the same code draws on a `CanvasRenderingContext2D` (see the `web` module).
//!
//! The scan ([`analyze`]) lists what a file uses and fails on anything the renderer lacks.

pub mod canvas;
pub mod clock;
pub mod item;
pub mod matrix;
pub mod model;
pub mod num;
pub mod parse;
pub mod player;
pub mod render;
pub mod report;
mod styles;

pub use canvas::{Call, Canvas2d, FillRule, RecordingCanvas};
pub use clock::{Clock, Manager, Tick};
pub use item::{Item, Options};
pub use model::Animation;
pub use parse::{Palette, ParseError, analyze, analyze_text, parse, parse_value};
pub use player::{FALLBACK_SVG, Host, Player, Timer};
pub use render::Renderer;
pub use report::{Finding, Report};
