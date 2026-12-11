//! Pure logic of the page: countdown, back-off, leader election, task diff, drafts, byte
//! counting, slash menu scoring, shortcuts, translation lookup, link rules and math slots.
//!
//! This crate never names `web_sys`, `js_sys` or `wasm_bindgen`. Time comes in as an argument.
//! Every module has tests whose expected values come from running the JavaScript it replaces.

// The composer slice: drafts, byte counter, slash menu, shortcuts, translations and the rules of
// the image and settings widgets. `jscompat` holds the JavaScript rules that they share.
pub mod backoff;
pub mod board;
pub mod bytes;
pub mod code_paste;
pub mod countdown;
pub mod deep_link;
pub mod drafts;
pub mod fallback_log;
pub mod focus_request;
pub mod i18n;
pub mod image_rules;
pub mod intl;
pub mod ios_hint;
pub mod js;
pub mod jscompat;
pub mod lang;
pub mod leader;
pub mod live;
pub mod notify;
pub mod options_display;
pub mod options_dock;
pub mod prism;
pub mod settings_rules;
pub mod shortcut_help;
pub mod shortcuts;
pub mod slash;
pub mod slash_geometry;
pub mod sound;
pub mod sse_events;
pub mod state_machine;
pub mod status;
pub mod storage;
pub mod strip_markdown;
pub mod submit;
pub mod switch_lock;
pub mod tab_overflow;
pub mod task_diff;
pub mod textarea_height;
pub mod theme;
pub mod tri_state;
pub mod unsent;
