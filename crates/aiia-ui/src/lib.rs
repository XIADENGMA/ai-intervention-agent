//! The AI Intervention Agent page, written in Rust and compiled to WebAssembly.
//!
//! The server renders the shell. This crate binds the elements of the shell, holds the state of
//! the page and writes to the DOM.
//!
//! Start-up is in [`boot`]. State and services are in [`app_ctx`], and the places where slices
//! call each other are in [`seams`]. The list of start-up functions, one per slice, is in
//! [`registry`].

use wasm_bindgen::prelude::*;

pub mod animations;
pub mod app_ctx;
pub mod boot;
pub mod composer_port;
pub mod deep_link;
pub mod foundation;
pub mod host;
pub mod i18n;
pub mod ios_hint;
pub mod notifications;
pub mod one_shots;
pub mod registry;
pub mod seams;
pub mod shortcut_help;
pub mod state;
pub mod status;
pub mod tabs;
pub mod tasks_sync;
pub mod theme;
pub mod tri_state;
pub mod unsent_bar;

pub use app_ctx::{AppCtx, Env, Handles};

/// Runs when the module is instantiated.
#[wasm_bindgen(start)]
fn start() {
    boot::start(registry::INITS);
}

/// Undo the start: drop every listener and timer, and free the state. The browser test calls it
/// and counts the listeners that are left.
#[wasm_bindgen]
pub fn teardown() {
    boot::teardown();
}

/// Show a message through the status line. `kind` is `success`, `warning`, `error` or `info`.
/// Gives `false` when the page is not running or the kind is not one of the four. The browser
/// test uses it to see the toast, because the code that shows toasts in the page belongs to
/// slices that come later.
#[wasm_bindgen]
pub fn show_status(message: &str, kind: &str) -> bool {
    boot::show_status(message, kind)
}
