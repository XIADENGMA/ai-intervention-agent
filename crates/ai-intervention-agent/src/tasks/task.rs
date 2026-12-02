use std::sync::Arc;

use aiia_types::PromptImage;
use serde_json::{Map, Value};
use thiserror::Error;

use super::pydatetime::PyDateTime;
use super::status::TaskStatus;
use crate::pycompat::strip;

/// The answer stored on a finished task: a free-form dict. The routes put `user_input`,
/// `selected_options` and `images` in it, and sometimes `auto_resubmit`.
pub type TaskResult = Map<String, Value>;

/// One question that the AI agent asked. Port of the `Task` model.
///
/// The queue keeps tasks in an `Arc` and swaps in a changed copy, so a task that a caller got
/// earlier never changes under it. In Python the caller holds the live object.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub task_id: String,
    pub prompt: String,
    pub predefined_options: Option<Vec<String>>,
    pub predefined_options_defaults: Option<Vec<bool>>,
    /// The countdown in seconds. Zero or less means that there is none.
    pub auto_resubmit_timeout: i64,
    /// Set when the caller chose the countdown. A change of the default skips such a task.
    pub auto_resubmit_timeout_explicit: bool,
    pub created_at: PyDateTime,
    /// Where the countdown starts on the monotonic clock. A restored task has it moved back by
    /// its age.
    pub created_at_monotonic: f64,
    pub status: TaskStatus,
    pub result: Option<TaskResult>,
    pub completed_at: Option<PyDateTime>,
    /// Manual extends. Only the queue's memory holds it, the snapshot file does not.
    pub extends_used: u32,
    /// Extends that the page made while the user typed. Counted apart, and not saved either.
    pub typing_extends_used: u32,
    pub feedback_placeholder: Option<String>,
    pub header_label: Option<String>,
    pub loop_id: Option<String>,
    pub loop_objective: Option<String>,
    pub loop_phase: Option<String>,
    pub success_criteria: Option<String>,
    pub iteration_label: Option<String>,
    /// The images that the prompt links to, by position. `None` keeps the place of one that
    /// failed validation. Never saved.
    pub prompt_images: Arc<[Option<PromptImage>]>,
}

/// The bounds that an extend must respect. The route layer owns the numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtendLimits {
    /// Manual extends allowed per task.
    pub max_extends: i64,
    pub min_seconds: i64,
    pub max_seconds: i64,
    /// `Some` marks an extend that the page makes while the user types. Such extends are
    /// counted apart and capped by this number, and they do not use the manual allowance.
    pub typing_max_extends: Option<i64>,
}

/// Why an extend or a freeze was refused. `code()` is the text that the API puts in `error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DeadlineError {
    #[error("task not found")]
    TaskNotFound,
    #[error("task completed")]
    TaskCompleted,
    #[error("auto resubmit is off")]
    AutoResubmitDisabled,
    #[error("no extends left")]
    ExtendsLimitReached,
    #[error("seconds out of range")]
    InvalidSeconds,
    #[error("countdown already frozen")]
    AlreadyFrozen,
}

impl DeadlineError {
    pub fn code(self) -> &'static str {
        match self {
            Self::TaskNotFound => "task_not_found",
            Self::TaskCompleted => "task_completed",
            Self::AutoResubmitDisabled => "auto_resubmit_disabled",
            Self::ExtendsLimitReached => "extends_limit_reached",
            Self::InvalidSeconds => "invalid_seconds",
            Self::AlreadyFrozen => "already_frozen",
        }
    }
}

impl Task {
    /// The countdown left in whole seconds, never below zero. A finished task or a task with
    /// no countdown has none.
    pub fn get_remaining_time(&self, now_monotonic: f64) -> i64 {
        if self.status == TaskStatus::Completed || self.auto_resubmit_timeout <= 0 {
            return 0;
        }
        let elapsed = now_monotonic - self.created_at_monotonic;
        let remaining = self.auto_resubmit_timeout as f64 - elapsed;
        // The cast truncates toward zero, as `int()` does.
        (remaining as i64).max(0)
    }

    /// Where the countdown ends on the monotonic clock. Infinite when there is none.
    pub fn get_deadline_monotonic(&self) -> f64 {
        if self.auto_resubmit_timeout <= 0 {
            return f64::INFINITY;
        }
        self.created_at_monotonic + self.auto_resubmit_timeout as f64
    }

    pub fn is_expired(&self, now_monotonic: f64) -> bool {
        if self.status == TaskStatus::Completed || self.auto_resubmit_timeout <= 0 {
            return false;
        }
        now_monotonic > self.get_deadline_monotonic()
    }

    /// Adds `seconds` to the countdown. The checks run in this order: completed, no countdown,
    /// no extends left, seconds out of range. A refused call changes nothing.
    pub fn extend_deadline(
        &mut self,
        seconds: i64,
        limits: ExtendLimits,
    ) -> Result<(), DeadlineError> {
        if self.status == TaskStatus::Completed {
            return Err(DeadlineError::TaskCompleted);
        }
        if self.auto_resubmit_timeout <= 0 {
            return Err(DeadlineError::AutoResubmitDisabled);
        }
        let (used, cap) = match limits.typing_max_extends {
            None => (self.extends_used, limits.max_extends),
            Some(cap) => (self.typing_extends_used, cap),
        };
        if i64::from(used) >= cap {
            return Err(DeadlineError::ExtendsLimitReached);
        }
        if !(limits.min_seconds..=limits.max_seconds).contains(&seconds) {
            return Err(DeadlineError::InvalidSeconds);
        }
        // Python integers do not overflow. A countdown near `i64::MAX` is not a real one.
        self.auto_resubmit_timeout = self.auto_resubmit_timeout.saturating_add(seconds);
        if limits.typing_max_extends.is_none() {
            self.extends_used = self.extends_used.saturating_add(1);
        } else {
            self.typing_extends_used = self.typing_extends_used.saturating_add(1);
        }
        Ok(())
    }

    /// Turns the countdown off for this task. The task also stops following a new default
    /// countdown, as a task created with its own countdown does.
    pub fn freeze_deadline(&mut self) -> Result<(), DeadlineError> {
        if self.status == TaskStatus::Completed {
            return Err(DeadlineError::TaskCompleted);
        }
        if self.auto_resubmit_timeout <= 0 {
            return Err(DeadlineError::AlreadyFrozen);
        }
        self.auto_resubmit_timeout = 0;
        self.auto_resubmit_timeout_explicit = true;
        Ok(())
    }
}

/// Free text from a caller: stripped, empty becomes `None`, cut to `max_chars` characters.
pub(super) fn normalize_optional_text(value: Option<&str>, max_chars: usize) -> Option<String> {
    let stripped = strip(value?);
    if stripped.is_empty() {
        return None;
    }
    Some(stripped.chars().take(max_chars).collect())
}
