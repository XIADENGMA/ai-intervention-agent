//! The description of the task: Markdown into the page (F-026, F-027, F-028), the pictures of the
//! message that open large, and the paint of the details of a task ([`hooks`]).
//!
//! Slice S7. The string work, from a message to markup, is in `aiia-ui-render` and runs on the
//! host. This module is what the page adds in the DOM: it sets the markup, asks Prism to colour
//! the code, puts a copy button into each toolbar, makes the pictures open large and hands the
//! formulas to MathJax. Prism and MathJax stay the vendored scripts, loaded lazily as before.
//!
//! - [`flow`] holds the two paints of the old page and the rules that skip them, against an
//!   element behind a trait, so their order runs on the host.
//! - [`loader`] holds the load of Prism grammars, with the browser behind a trait.
//! - [`math`] decides when a message needs MathJax.
//! - [`hooks`] is the paint of `loadTaskDetails` and of the cached task of `switchTask`. The
//!   reading of the answer and the decisions are the board's, in `tasks_sync`.
//!
//! The pieces that touch the browser are in `web`, which only the WebAssembly build has.

pub mod flow;
pub mod hooks;
pub mod latch;
pub mod loader;
pub mod math;

#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
use crate::app_ctx::AppCtx;

/// The `init` of slice S7.
///
/// The host build has no page to paint into. The tests of the page run `init` through the registry
/// only to read the names of the steps.
#[cfg(not(target_arch = "wasm32"))]
pub fn init(_ctx: &AppCtx) {}

#[cfg(target_arch = "wasm32")]
pub use web::init;
