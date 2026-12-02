//! The AI Intervention Agent page, written in Rust and compiled to WebAssembly.
//!
//! The server renders the shell. This crate binds the elements of the shell, holds the state of
//! the page and writes to the DOM.

use wasm_bindgen::prelude::*;

/// Runs when the module is instantiated.
#[wasm_bindgen(start)]
fn start() {}
