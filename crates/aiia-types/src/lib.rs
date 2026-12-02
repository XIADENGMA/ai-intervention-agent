//! Types shared by the server and the WASM page.
//!
//! This crate compiles for native targets and for `wasm32-unknown-unknown`, so it holds no
//! I/O and no platform code.

pub mod api;
pub mod feedback;
pub mod page;
pub mod prompt;
pub mod sse;
pub mod task;

pub use api::ApiError;
pub use feedback::{FeedbackImage, FeedbackResult};
pub use prompt::PromptImage;
pub use sse::{ConfigChanged, GapWarning, Heartbeat, SseEvent, TaskChanged};
pub use task::{
    ExtendReason, ExtendRequest, ExtendResult, Task, TaskDetail, TaskDetailResponse, TaskStats,
    TaskStatus, TasksResponse,
};
