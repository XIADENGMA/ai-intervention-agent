//! The single-task page: the fields of `WebFeedbackUI` that hold the one prompt a page shows and
//! the answer that came back.
//!
//! The task queue is the way of the MCP server. This state is the older way: `POST /api/update`
//! puts a prompt on the page, `POST /api/submit` takes the answer, and `GET /api/feedback` hands
//! it over once. Python guards the fields with `_state_lock`, and so does the mutex here. A caller
//! that needs several fields of one moment takes [`SingleTask::lock`] and reads them together.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value};

use crate::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;

/// `FeedbackResult`: what the user answered. The keys are `user_input`, `selected_options` and
/// `images`.
pub type FeedbackResult = Map<String, Value>;

/// The fields of `WebFeedbackUI` that the single-task page reads and writes.
#[derive(Debug, Clone, PartialEq)]
pub struct PageState {
    pub current_prompt: String,
    pub current_options: Vec<String>,
    pub current_options_defaults: Vec<bool>,
    pub current_task_id: Option<String>,
    pub current_auto_resubmit_timeout: i64,
    /// `_single_task_timeout_explicit`: the countdown came with the request that set the prompt.
    /// The default countdown of the configuration then leaves it alone.
    pub timeout_explicit: bool,
    pub has_content: bool,
    pub initial_empty: bool,
    pub feedback_result: Option<FeedbackResult>,
}

impl PageState {
    /// The fields as `WebFeedbackUI.__init__` sets them from its arguments.
    pub fn new(
        prompt: &str,
        options: Vec<String>,
        task_id: Option<String>,
        auto_resubmit_timeout: i64,
    ) -> Self {
        Self {
            current_prompt: prompt.to_owned(),
            current_options: options,
            current_options_defaults: Vec::new(),
            current_task_id: task_id,
            current_auto_resubmit_timeout: auto_resubmit_timeout,
            timeout_explicit: false,
            has_content: !prompt.is_empty(),
            initial_empty: prompt.is_empty(),
            feedback_result: None,
        }
    }
}

impl Default for PageState {
    /// A page started with no prompt: the arguments that `WebFeedbackUI()` has by default.
    fn default() -> Self {
        Self::new("", Vec::new(), None, AUTO_RESUBMIT_TIMEOUT_DEFAULT)
    }
}

#[derive(Debug, Default)]
pub struct SingleTask {
    page: Mutex<PageState>,
}

impl SingleTask {
    pub fn new(page: PageState) -> Self {
        Self {
            page: Mutex::new(page),
        }
    }

    /// `with self._state_lock:`. A panic inside another holder does not poison the page, because
    /// the fields stay valid whichever of them was written last.
    pub fn lock(&self) -> MutexGuard<'_, PageState> {
        self.page.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A copy of every field at one moment.
    pub fn snapshot(&self) -> PageState {
        self.lock().clone()
    }

    /// `WebFeedbackUI.update_content`: the prompt, the options and the task id of the page. The
    /// countdown and the answer stay as they are, and `has_content` follows the prompt without
    /// stripping it.
    pub fn update_content(
        &self,
        new_prompt: &str,
        new_options: Option<Vec<String>>,
        new_task_id: Option<String>,
    ) {
        let mut page = self.lock();
        page.current_prompt = new_prompt.to_owned();
        page.current_options = new_options.unwrap_or_default();
        page.current_options_defaults = Vec::new();
        page.current_task_id = new_task_id;
        page.has_content = !new_prompt.is_empty();
        if new_prompt.is_empty() {
            tracing::info!("content cleared, the page shows no content");
        } else {
            tracing::info!(
                "content updated (task_id: {:?}, prompt_len: {})",
                page.current_task_id,
                new_prompt.chars().count()
            );
        }
    }

    /// The end of `POST /api/submit`: keep the answer for `GET /api/feedback` and empty the page.
    /// The defaults of the options stay, as they do in Python.
    pub fn record_answer(&self, answer: FeedbackResult) {
        let mut page = self.lock();
        page.feedback_result = Some(answer);
        page.current_prompt = String::new();
        page.current_options = Vec::new();
        page.has_content = false;
    }

    /// `GET /api/feedback`: the answer, once. A second call gets none. Python tests the answer
    /// for truth, so an empty one counts as none, and it is cleared all the same.
    pub fn take_feedback(&self) -> Option<FeedbackResult> {
        self.lock()
            .feedback_result
            .take()
            .filter(|answer| !answer.is_empty())
    }
}
