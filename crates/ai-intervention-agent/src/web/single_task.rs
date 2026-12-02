//! The one task of a Web UI that a person started by hand. Port of the instance fields of
//! `WebFeedbackUI` and of `update_content`.
//!
//! `python -m ai_intervention_agent.web_ui --prompt "..."` shows one prompt without the task
//! queue, and ends with the answer of the user. An MCP process starts its Web UI with an empty
//! prompt and works through the queue, so for it these fields stay empty. The routes of Python
//! read and write the fields under `_state_lock`. Here the same lock is [`SingleTask::lock`].

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value, json};

use crate::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;

/// `FeedbackResult`: the answer of the user. The keys are `user_input`, `selected_options` and
/// `images`, and a route may add more.
pub type FeedbackResult = Map<String, Value>;

/// What the command line starts the Web UI with: `--prompt`, `--predefined-options`,
/// `--task-id` and `--auto-resubmit-timeout`.
#[derive(Debug, Clone, PartialEq)]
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

/// The fields that `/api/config`, `/api/update`, `/api/submit` and `/api/feedback` share.
#[derive(Debug, Clone, PartialEq)]
pub struct Single {
    /// `current_prompt`.
    pub prompt: String,
    /// `current_options`.
    pub options: Vec<String>,
    /// `current_options_defaults`.
    pub options_defaults: Vec<bool>,
    /// `current_task_id`.
    pub task_id: Option<String>,
    /// `current_auto_resubmit_timeout`.
    pub auto_resubmit_timeout: i64,
    /// `_single_task_timeout_explicit`: a caller chose the timeout, so a change of the config
    /// does not replace it.
    pub timeout_explicit: bool,
    /// `has_content`.
    pub has_content: bool,
    /// `initial_empty`: the Web UI started without a prompt.
    pub initial_empty: bool,
    /// `feedback_result`: the answer, until `run` returns it.
    pub feedback_result: Option<FeedbackResult>,
}

/// The shared, locked [`Single`]. A clone is another handle on the same fields.
#[derive(Debug, Clone)]
pub struct SingleTask(Arc<Mutex<Single>>);

impl SingleTask {
    /// The state that `WebFeedbackUI.__init__` sets up.
    pub fn new(seed: &Seed) -> Self {
        Self(Arc::new(Mutex::new(Single {
            prompt: seed.prompt.clone(),
            options: seed.options.clone(),
            options_defaults: Vec::new(),
            task_id: seed.task_id.clone(),
            auto_resubmit_timeout: seed.auto_resubmit_timeout,
            timeout_explicit: false,
            has_content: !seed.prompt.is_empty(),
            initial_empty: seed.prompt.is_empty(),
            feedback_result: None,
        })))
    }

    /// `_state_lock`. A thread that panicked while it held the lock left the fields in a state
    /// that is still valid, so the lock is taken again.
    pub fn lock(&self) -> MutexGuard<'_, Single> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `update_content`: show another prompt. The answer in `feedback_result` stays. The page
    /// finds the change when it asks `/api/config` again.
    pub fn update_content(
        &self,
        new_prompt: &str,
        new_options: Option<Vec<String>>,
        new_task_id: Option<&str>,
    ) {
        {
            let mut single = self.lock();
            single.prompt = new_prompt.to_owned();
            single.options = new_options.unwrap_or_default();
            single.options_defaults = Vec::new();
            single.task_id = new_task_id.map(str::to_owned);
            single.has_content = !new_prompt.is_empty();
        }
        if new_prompt.is_empty() {
            tracing::info!("内容已清空，显示无有效内容页面");
        } else {
            tracing::info!(
                "内容已更新 (task_id: {}, prompt_len: {})",
                new_task_id.unwrap_or("None"),
                new_prompt.chars().count()
            );
        }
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
    fn a_web_ui_started_with_a_prompt_has_content() {
        let single = SingleTask::new(&Seed {
            prompt: "question".to_owned(),
            options: vec!["a".to_owned()],
            task_id: Some("t1".to_owned()),
            auto_resubmit_timeout: 60,
        });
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
        let single = SingleTask::new(&Seed::default());
        let fields = single.lock();
        assert!(!fields.has_content);
        assert!(fields.initial_empty);
        assert_eq!(fields.auto_resubmit_timeout, AUTO_RESUBMIT_TIMEOUT_DEFAULT);
    }

    #[test]
    fn update_content_keeps_the_answer_and_the_timeout() {
        let single = SingleTask::new(&Seed::default());
        single.lock().feedback_result = Some(empty_result());
        single.lock().auto_resubmit_timeout = 99;
        single.update_content("new", Some(vec!["x".to_owned()]), Some("t2"));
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
        let single = SingleTask::new(&Seed {
            prompt: "question".to_owned(),
            ..Seed::default()
        });
        single.update_content("", None, None);
        let fields = single.lock();
        assert_eq!(fields.prompt, "");
        assert!(fields.options.is_empty());
        assert!(!fields.has_content);
        assert!(!fields.initial_empty);
    }

    #[test]
    fn nobody_answered_gives_the_empty_result_in_the_order_of_python() {
        let single = SingleTask::new(&Seed::default());
        let result = single.result_or_empty();
        let keys: Vec<&str> = result.keys().map(String::as_str).collect();
        assert_eq!(keys, ["user_input", "selected_options", "images"]);
        single.lock().feedback_result = Some(FeedbackResult::new());
        assert_eq!(single.result_or_empty(), empty_result());
    }
}
