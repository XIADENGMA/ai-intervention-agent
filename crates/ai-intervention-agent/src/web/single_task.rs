//! The question the Web UI process was started for. Port of the instance fields of
//! `WebFeedbackUI` that hold it, and of `update_content`.
//!
//! Before the task queue existed, a Web UI process served one question. `WebFeedbackUI` still
//! keeps it in `current_prompt` and the fields next to it. `GET /api/config` shows it when the
//! queue holds no task, and `/api/update` and `/api/submit` change it. [`Seed`] is what the
//! command line starts it with, and [`SingleTask`] is the state behind `_state_lock`.
//!
//! `python -m ai_intervention_agent.web_ui --prompt "..."` shows one prompt without the task
//! queue and ends with the answer of the user. An MCP process starts its Web UI with an empty
//! prompt and works through the queue, so for it these fields stay empty.
//!
//! The countdown follows the setting `feedback.frontend_countdown` while no caller named one.
//! `web::config_sync` carries a change of the setting to this state.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value, json};

use crate::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;

/// `FeedbackResult`: what the user answered. The keys are `user_input`, `selected_options` and
/// `images`, and a route may add more.
pub type FeedbackResult = Map<String, Value>;

/// What the command line starts the Web UI with: `--prompt`, `--predefined-options`,
/// `--task-id` and `--auto-resubmit-timeout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seed {
    pub prompt: String,
    pub options: Vec<String>,
    pub task_id: Option<String>,
    pub auto_resubmit_timeout: i64,
}

impl Default for Seed {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            options: Vec::new(),
            task_id: None,
            auto_resubmit_timeout: AUTO_RESUBMIT_TIMEOUT_DEFAULT,
        }
    }
}

/// `current_prompt`, `current_options`, `current_options_defaults`, `current_task_id`,
/// `current_auto_resubmit_timeout`, `_single_task_timeout_explicit`, `has_content`,
/// `initial_empty` and `feedback_result` of `WebFeedbackUI`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SingleTaskState {
    pub prompt: String,
    pub options: Vec<String>,
    /// The default tick of each option, by position.
    pub options_defaults: Vec<bool>,
    pub task_id: Option<String>,
    /// The countdown in seconds. A setting that the caller did not name follows the config.
    pub auto_resubmit_timeout: i64,
    /// A caller named the countdown, so a change of the default leaves it alone.
    pub timeout_explicit: bool,
    pub has_content: bool,
    /// The Web UI started without a prompt.
    pub initial_empty: bool,
    /// The answer that `POST /api/submit` kept for `GET /api/feedback`, until `run` returns it.
    pub feedback_result: Option<FeedbackResult>,
}

impl SingleTaskState {
    /// What `WebFeedbackUI.__init__` makes of its arguments. The countdown was not named by a
    /// caller, so it follows the config. A prompt that is empty means that the page starts empty.
    pub fn new(
        prompt: &str,
        options: &[String],
        task_id: Option<&str>,
        auto_resubmit_timeout: i64,
    ) -> Self {
        Self {
            prompt: prompt.to_owned(),
            options: options.to_vec(),
            options_defaults: Vec::new(),
            task_id: task_id.map(str::to_owned),
            auto_resubmit_timeout,
            timeout_explicit: false,
            has_content: !prompt.is_empty(),
            initial_empty: prompt.is_empty(),
            feedback_result: None,
        }
    }
}

impl Default for SingleTaskState {
    fn default() -> Self {
        Self::from(&Seed::default())
    }
}

impl From<&Seed> for SingleTaskState {
    fn from(seed: &Seed) -> Self {
        Self::new(
            &seed.prompt,
            &seed.options,
            seed.task_id.as_deref(),
            seed.auto_resubmit_timeout,
        )
    }
}

/// The state of the single question behind one lock, which plays the part of `_state_lock`.
#[derive(Default)]
pub struct SingleTask {
    state: Mutex<SingleTaskState>,
}

impl SingleTask {
    pub fn new(state: SingleTaskState) -> Self {
        Self {
            state: Mutex::new(state),
        }
    }

    /// The state, locked (`self._state_lock`). A holder that panicked leaves the data as it was.
    pub fn lock(&self) -> MutexGuard<'_, SingleTaskState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> SingleTaskState {
        self.lock().clone()
    }

    /// Replace the state, as the start of the process does with its arguments.
    pub fn reset(&self, state: SingleTaskState) {
        *self.lock() = state;
    }

    /// `WebFeedbackUI.update_content`: the prompt, the options and the task id of the page. The
    /// countdown and the answer stay as they are, and `has_content` follows the prompt without
    /// stripping it. The page finds the change when it asks `/api/config` again.
    pub fn update_content(
        &self,
        new_prompt: &str,
        new_options: Option<Vec<String>>,
        new_task_id: Option<String>,
    ) {
        // Python formats the id with `str()`, so a missing one reads `None`.
        let shown_id = new_task_id.clone().unwrap_or_else(|| "None".to_owned());
        {
            let mut state = self.lock();
            state.prompt = new_prompt.to_owned();
            state.options = new_options.unwrap_or_default();
            state.options_defaults = Vec::new();
            state.task_id = new_task_id;
            state.has_content = !new_prompt.is_empty();
        }
        if new_prompt.is_empty() {
            tracing::info!("内容已清空，显示无有效内容页面");
        } else {
            tracing::info!(
                "内容已更新 (task_id: {shown_id}, prompt_len: {})",
                new_prompt.chars().count()
            );
        }
    }

    /// The end of `POST /api/submit`: keep the answer for `GET /api/feedback` and empty the page.
    /// The defaults of the options stay, as they do in Python.
    pub fn record_answer(&self, answer: FeedbackResult) {
        let mut state = self.lock();
        state.feedback_result = Some(answer);
        state.prompt = String::new();
        state.options = Vec::new();
        state.has_content = false;
    }

    /// `GET /api/feedback`: the answer, once. A second call gets none. Python tests the answer
    /// for truth, so an empty one counts as none, and it is cleared all the same.
    pub fn take_feedback(&self) -> Option<FeedbackResult> {
        self.lock()
            .feedback_result
            .take()
            .filter(|answer| !answer.is_empty())
    }

    /// What `run` returns: the answer, or an empty one when nobody answered. Python writes
    /// `self.feedback_result or empty_result`, so an answer with no key counts as none.
    pub fn result_or_empty(&self) -> FeedbackResult {
        match &self.lock().feedback_result {
            Some(result) if !result.is_empty() => result.clone(),
            _ => empty_result(),
        }
    }
}

/// The answer of a Web UI that was stopped without one.
pub fn empty_result() -> FeedbackResult {
    match json!({ "user_input": "", "selected_options": [], "images": [] }) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_state_is_what_init_makes_of_its_arguments() {
        let options = vec!["a".to_owned(), "b".to_owned()];
        let cases = [
            ("", vec![], None, 240, false),
            ("question", options.clone(), Some("t1"), 60, true),
            (" ", vec![], None, 0, true),
            ("\n", options, Some(""), 3600, true),
        ];
        for (prompt, options, task_id, timeout, has_content) in cases {
            let state = SingleTaskState::new(prompt, &options, task_id, timeout);
            assert_eq!(state.prompt, prompt);
            assert_eq!(state.options, options);
            assert!(state.options_defaults.is_empty());
            assert_eq!(state.task_id.as_deref(), task_id);
            assert_eq!(state.auto_resubmit_timeout, timeout);
            assert!(!state.timeout_explicit, "{prompt:?}");
            assert_eq!(state.has_content, has_content, "{prompt:?}");
            assert_eq!(state.initial_empty, !has_content, "{prompt:?}");
        }
        assert_eq!(
            SingleTaskState::default(),
            SingleTaskState::new("", &[], None, 240)
        );
    }

    #[test]
    fn a_web_ui_started_with_a_prompt_has_content() {
        let single = SingleTask::new(SingleTaskState::from(&Seed {
            prompt: "question".to_owned(),
            options: vec!["a".to_owned()],
            task_id: Some("t1".to_owned()),
            auto_resubmit_timeout: 60,
        }));
        let fields = single.lock();
        assert_eq!(fields.prompt, "question");
        assert_eq!(fields.options, ["a"]);
        assert!(fields.has_content);
        assert!(!fields.initial_empty);
        assert!(!fields.timeout_explicit);
        assert_eq!(fields.auto_resubmit_timeout, 60);
    }

    #[test]
    fn a_web_ui_started_without_a_prompt_is_empty() {
        let single = SingleTask::new(SingleTaskState::from(&Seed::default()));
        let fields = single.lock();
        assert!(!fields.has_content);
        assert!(fields.initial_empty);
        assert_eq!(fields.auto_resubmit_timeout, AUTO_RESUBMIT_TIMEOUT_DEFAULT);
    }

    #[test]
    fn update_content_keeps_the_answer_and_the_timeout() {
        let single = SingleTask::default();
        single.lock().feedback_result = Some(empty_result());
        single.lock().auto_resubmit_timeout = 99;
        single.update_content("new", Some(vec!["x".to_owned()]), Some("t2".to_owned()));
        let fields = single.lock();
        assert_eq!(fields.prompt, "new");
        assert_eq!(fields.options, ["x"]);
        assert_eq!(fields.task_id.as_deref(), Some("t2"));
        assert!(fields.has_content);
        assert_eq!(fields.auto_resubmit_timeout, 99);
        assert!(fields.feedback_result.is_some());
    }

    #[test]
    fn update_content_with_an_empty_prompt_clears_the_content() {
        let single = SingleTask::new(SingleTaskState::from(&Seed {
            prompt: "question".to_owned(),
            ..Seed::default()
        }));
        single.update_content("", None, None);
        let fields = single.lock();
        assert_eq!(fields.prompt, "");
        assert!(fields.options.is_empty());
        assert!(!fields.has_content);
        assert!(!fields.initial_empty);
    }

    #[test]
    fn nobody_answered_gives_the_empty_result_in_the_order_of_python() {
        let single = SingleTask::default();
        let result = single.result_or_empty();
        let keys: Vec<&str> = result.keys().map(String::as_str).collect();
        assert_eq!(keys, ["user_input", "selected_options", "images"]);
        single.lock().feedback_result = Some(FeedbackResult::new());
        assert_eq!(single.result_or_empty(), empty_result());
    }

    #[test]
    fn a_reset_replaces_the_whole_state() {
        let single = SingleTask::default();
        single.lock().timeout_explicit = true;
        single.reset(SingleTaskState::new("again", &[], Some("t9"), 30));
        let state = single.snapshot();
        assert_eq!(state.prompt, "again");
        assert_eq!(state.task_id.as_deref(), Some("t9"));
        assert!(!state.timeout_explicit);
    }
}
