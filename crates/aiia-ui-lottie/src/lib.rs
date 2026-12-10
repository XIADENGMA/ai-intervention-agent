//! A canvas player for the static Lottie subset that the page uses.
//!
//! It replaces `lottie.min.js` for animations without animated properties. It reads the file
//! ([`parse()`]), makes the same canvas calls as lottie-web 5.12 ([`Renderer`]) and keeps the frame
//! clock ([`Manager`], [`Clock`], [`Item`]). The canvas is a trait ([`Canvas2d`]), so the host
//! tests record the calls.
//!
//! [`Player`] follows the page: it pauses the animation when the page is hidden or the window has
//! lost focus, resumes it on the first interaction, and rebuilds it after a theme change. It owns
//! no browser object. Every effect goes through [`Host`], and time and events come in as
//! arguments, so a fake host tests it on the build machine. In the browser the `web` module
//! (built for `wasm32` only) is the host and draws on a `CanvasRenderingContext2D`.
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
#[cfg(target_arch = "wasm32")]
pub mod web;

pub use canvas::{Call, Canvas2d, FillRule, RecordingCanvas};
pub use clock::{Clock, Manager, Tick};
pub use item::{Item, Options};
pub use model::Animation;
pub use parse::{Palette, ParseError, analyze, analyze_text, parse, parse_value};
pub use player::{
    ANIMATION_URL, ANIMATION_URLS, FALLBACK_SVG, Host, LAST_PICK_KEY, Player, Timer, index_of_url,
    pick_index,
};
pub use render::Renderer;
pub use report::{Finding, Report};
