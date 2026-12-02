//! Pure logic of the page: countdown, back-off, leader election, task diff, drafts, byte
//! counting, slash menu scoring, shortcuts, translation lookup, link rules and math slots.
//!
//! This crate never names `web_sys`, `js_sys` or `wasm_bindgen`. Time comes in as an argument.
//! Every module has tests whose expected values come from running the JavaScript it replaces.

pub mod backoff;
pub mod board;
pub mod countdown;
pub mod js;
pub mod lang;
pub mod leader;
pub mod live;
pub mod shortcut_help;
pub mod sse_events;
pub mod state_machine;
pub mod status;
pub mod task_diff;
pub mod theme;
pub mod tri_state;
