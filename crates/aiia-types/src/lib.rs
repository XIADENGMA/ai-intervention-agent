//! Types shared by the server and the WASM page.
//!
//! This crate compiles for native targets and for `wasm32-unknown-unknown`, so it holds no
//! I/O and no platform code.

pub mod feedback;
pub mod page;
pub mod prompt;

pub use feedback::{FeedbackImage, FeedbackResult};
pub use prompt::PromptImage;
