//! `loadTaskDetails` (`multi_task.js:2891`): fetch one task and put it on the page.
//!
//! The list of tasks carries no prompt and no options, so a task that comes to the front asks for
//! its details. The answer fills the description, the option boxes and the placeholder of the
//! feedback box, starts the countdown the first time and applies a focus request that was waiting.
//! The page writes none of these itself. The description is S7's own paint, and the others are
//! the seams of the slices that own those parts of the page.
//!
//! An answer that arrives after the user moved to another task is not shown, but the options it
//! carried are kept for that task, so the switch back shows the right boxes at once.

use std::rc::Rc;

use aiia_types::task::{TaskDetail, TaskDetailResponse, TaskStatus};
use aiia_ui_core::js::encode_uri_component;
use aiia_ui_web::http::HttpRequest;
use leptos::prelude::*;

use crate::app_ctx::AppCtx;
use crate::seams::{Details, LocalFuture};
use crate::state::{OptionSet, TaskId};

/// How long the request may take. `fetchWithTimeout(url, undefined, 10000)`.
pub const DETAILS_TIMEOUT_MS: u32 = 10_000;

/// The line that every failure of the load logs first.
const FAILED: &str = "Load task details failed:";

/// What the load needs from the page besides the seams: the paint of the description and the
/// console.
pub trait DetailsPage {
    /// `updateDescriptionDisplay(prompt)`.
    fn show_prompt(&self, prompt: &str);
    /// `console.error(what, detail)`.
    fn log_error(&self, what: &str, detail: &str);
    /// `_debugLog(message)`: written only when `window.AIIA_DEBUG` is set.
    fn log_debug(&self, message: &str);
}

/// What the load does about the countdown of the task it has just read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CountdownStart {
    /// The task has a countdown already, or its time-out is switched off: leave it alone.
    Leave,
    /// The answer has neither the seconds left nor a time-out, so there is nothing to count.
    NoTime,
    /// Start the countdown of the task: `startTaskCountdown(task_id, remaining, total)`.
    Start { remaining: f64, total: Option<f64> },
}

/// The countdown rule of `loadTaskDetails`. A countdown starts the first time the details of a
/// task arrive, from the seconds left if the server gives them and from the whole time-out if
/// not. A time-out of zero or less means the task never times out, and nothing starts.
pub fn countdown_start(task: &TaskDetail, has_countdown: bool) -> CountdownStart {
    let switched_off = task
        .auto_resubmit_timeout
        .is_some_and(|timeout| timeout <= 0);
    if has_countdown || switched_off {
        return CountdownStart::Leave;
    }
    // `task.remaining_time ?? task.auto_resubmit_timeout`
    let Some(remaining) = task.remaining_time.or(task.auto_resubmit_timeout) else {
        return CountdownStart::NoTime;
    };
    CountdownStart::Start {
        remaining: remaining as f64,
        total: task.auto_resubmit_timeout.map(|timeout| timeout as f64),
    }
}

/// `rememberTaskOptionSet`: keep the options of an open task. The list of tasks has neither the
/// options nor which of them were recommended, and a switch must show the boxes of the next task
/// before its details come.
pub fn remember_option_set(ctx: &AppCtx, id: &str, task: &TaskDetail) {
    if id.is_empty() {
        return;
    }
    let open = ctx.tasks.with_untracked(|tasks| {
        tasks
            .iter()
            .any(|t| t.task_id == id && t.status != TaskStatus::Completed)
    });
    if !open {
        return;
    }
    let set = OptionSet {
        options: task.predefined_options.clone().unwrap_or_default(),
        defaults: task.predefined_options_defaults.clone().unwrap_or_default(),
    };
    ctx.with_task_local(&TaskId::from(id), |record| record.option_set = Some(set));
}

/// The implementation of the [`Details`] seam.
pub struct DetailsLoader {
    ctx: AppCtx,
    page: Rc<dyn DetailsPage>,
}

impl DetailsLoader {
    pub fn new(ctx: AppCtx, page: Rc<dyn DetailsPage>) -> Self {
        Self { ctx, page }
    }
}

impl Details for DetailsLoader {
    fn load(&self, id: &TaskId) -> LocalFuture<()> {
        let ctx = self.ctx;
        let page = Rc::clone(&self.page);
        let id = id.clone();
        Box::pin(async move { load(ctx, page.as_ref(), &id).await })
    }
}

async fn load(ctx: AppCtx, page: &dyn DetailsPage, id: &TaskId) {
    let url = format!("/api/tasks/{}", encode_uri_component(id.as_str()));
    let request = HttpRequest::get(url).with_timeout(DETAILS_TIMEOUT_MS);
    // The old code did not look at the status: an error page that is not JSON fails in `json()`.
    let response = match ctx.http().send(request).await {
        Ok(response) => response,
        Err(error) => return page.log_error(FAILED, &error.to_string()),
    };
    let data: TaskDetailResponse = match response.json() {
        Ok(data) => data,
        Err(error) => return page.log_error(FAILED, &error.to_string()),
    };

    if data.success
        && let Some(task) = &data.task
    {
        remember_option_set(&ctx, id.as_str(), task);
    }

    if ctx.active.get_untracked().as_ref() != Some(id) {
        let active = ctx
            .active
            .get_untracked()
            .map_or_else(|| "null".to_owned(), |active| active.to_string());
        page.log_debug(&format!(
            "Skipping stale task details: {id} (active: {active})"
        ));
        return;
    }

    if !data.success {
        let detail = data.error.as_deref().unwrap_or("undefined");
        return page.log_error(FAILED, detail);
    }
    let Some(task) = data.task else {
        // The old code read `task.prompt` of `undefined` and threw into the catch.
        return page.log_error(FAILED, "the answer has no task");
    };

    page.show_prompt(&task.prompt);
    let seams = ctx.seams();
    let options = task.predefined_options.clone().unwrap_or_default();
    let defaults = task.predefined_options_defaults.clone().unwrap_or_default();
    seams.options.show(&options, &defaults);
    ctx.details_task.set(Some(id.clone()));
    seams
        .options
        .placeholder(task.feedback_placeholder.as_deref());

    let has_countdown = ctx.per_task.with_value(|records| {
        records
            .get(&TaskId::from(task.task_id.as_str()))
            .is_some_and(|record| record.countdown.is_some())
    });
    match countdown_start(&task, has_countdown) {
        CountdownStart::Start { remaining, total } => {
            seams
                .countdown
                .start(&TaskId::from(task.task_id.as_str()), remaining, total);
            // Plain `Display` writes whole seconds as a template string does, and the exact
            // JavaScript number rules would add 13 KB of brotli to the page for a debug line.
            page.log_debug(&format!(
                "First-time countdown start: {id}, remaining {remaining}s / total {}s",
                total.map_or_else(|| "undefined".to_owned(), |total| total.to_string()),
            ));
        }
        CountdownStart::Leave => {
            page.log_debug(&format!("Countdown already exists; not resetting: {id}"));
        }
        CountdownStart::NoTime => {
            page.log_debug(&format!(
                "The details of {id} carry no time; no countdown starts"
            ));
        }
    }

    seams.focus.apply_pending();
    page.log_debug(&format!("Task details loaded: {id}"));
}

/// A page that runs on the host and keeps what it was told.
pub mod doubles {
    use std::cell::RefCell;

    use super::DetailsPage;

    #[derive(Debug, Default)]
    pub struct RecordingPage {
        pub prompts: RefCell<Vec<String>>,
        pub errors: RefCell<Vec<(String, String)>>,
        pub debug: RefCell<Vec<String>>,
    }

    impl DetailsPage for RecordingPage {
        fn show_prompt(&self, prompt: &str) {
            self.prompts.borrow_mut().push(prompt.to_owned());
        }

        fn log_error(&self, what: &str, detail: &str) {
            self.errors
                .borrow_mut()
                .push((what.to_owned(), detail.to_owned()));
        }

        fn log_debug(&self, message: &str) {
            self.debug.borrow_mut().push(message.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_web::http::HttpError;
    use aiia_ui_web::spawn::Spawner;
    use leptos::reactive::owner::Owner;

    use super::doubles::RecordingPage;
    use super::*;
    use crate::app_ctx::Handles;
    use crate::seams::doubles::{FakeCountdown, RecordingFocus, RecordingOptions};
    use crate::state::{CountdownRecord, Task};

    struct Rig {
        ctx: AppCtx,
        handles: Handles,
        page: Rc<RecordingPage>,
        options: Rc<RecordingOptions>,
        countdown: Rc<FakeCountdown>,
        focus: Rc<RecordingFocus>,
        loader: DetailsLoader,
    }

    fn with_rig(work: impl FnOnce(Rig)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let page = Rc::new(RecordingPage::default());
            let options = Rc::new(RecordingOptions::default());
            let countdown = Rc::new(FakeCountdown::default());
            let focus = Rc::new(RecordingFocus::default());
            ctx.update_seams(|seams| {
                seams.options = options.clone();
                seams.countdown = countdown.clone();
                seams.focus = focus.clone();
            });
            let loader = DetailsLoader::new(ctx, page.clone());
            work(Rig {
                ctx,
                handles,
                page,
                options,
                countdown,
                focus,
                loader,
            });
        });
        owner.cleanup();
    }

    fn open_task(id: &str, status: TaskStatus) -> Task {
        Task {
            task_id: id.into(),
            status,
            ..Task::default()
        }
    }

    fn answer(rig: &Rig, id: &str, body: &str) {
        rig.handles
            .http
            .answer(&format!("/api/tasks/{id}"), 200, body);
    }

    fn run(rig: &Rig, id: &str) {
        rig.handles
            .spawner
            .spawn(rig.loader.load(&TaskId::from(id)));
        rig.handles.settle();
    }

    const FULL: &str = r##"{"success":true,"server_time":1.0,"task":{
        "task_id":"t1","status":"active","prompt":"# Title\n\ntext",
        "predefined_options":["yes","no"],"predefined_options_defaults":[true,false],
        "auto_resubmit_timeout":120,"remaining_time":119,
        "feedback_placeholder":"Say it"}}"##;

    #[test]
    fn the_details_of_the_active_task_fill_the_page_in_the_order_of_the_old_function() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            answer(&rig, "t1", FULL);
            run(&rig, "t1");

            let requests = rig.handles.http.requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].url, "/api/tasks/t1");
            assert_eq!(requests[0].timeout_ms, Some(10_000));

            assert_eq!(*rig.page.prompts.borrow(), ["# Title\n\ntext"]);
            assert_eq!(
                *rig.options.shown.borrow(),
                [(vec!["yes".to_owned(), "no".to_owned()], vec![true, false])]
            );
            assert_eq!(
                *rig.options.placeholders.borrow(),
                [Some("Say it".to_owned())]
            );
            assert_eq!(
                rig.ctx.details_task.get_untracked(),
                Some(TaskId::from("t1"))
            );
            assert_eq!(rig.countdown.calls.all(), ["start t1 119 Some(120.0)"]);
            assert_eq!(rig.focus.applied.get(), 1);
            assert!(rig.page.errors.borrow().is_empty());
        });
    }

    #[test]
    fn the_id_is_encoded_into_the_path() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("a/b c?")));
            rig.handles.http.answer(
                "/api/tasks/a%2Fb%20c%3F",
                200,
                r#"{"success":true,"task":{"task_id":"a/b c?","prompt":"p"}}"#,
            );
            run(&rig, "a/b c?");
            assert_eq!(rig.page.prompts.borrow().len(), 1);
            assert_eq!(
                rig.handles.http.requests()[0].url,
                "/api/tasks/a%2Fb%20c%3F"
            );
        });
    }

    #[test]
    fn an_answer_for_a_task_that_is_no_longer_active_shows_nothing_but_keeps_its_options() {
        with_rig(|rig| {
            rig.ctx.tasks.set(vec![
                open_task("t1", TaskStatus::Active),
                open_task("t2", TaskStatus::Pending),
            ]);
            rig.ctx.active.set(Some(TaskId::from("t2")));
            answer(&rig, "t1", FULL);
            run(&rig, "t1");

            assert!(rig.page.prompts.borrow().is_empty());
            assert!(rig.options.shown.borrow().is_empty());
            assert!(rig.countdown.calls.is_empty());
            assert_eq!(rig.focus.applied.get(), 0);
            assert_eq!(rig.ctx.details_task.get_untracked(), None);
            let kept = rig
                .ctx
                .with_task_local(&TaskId::from("t1"), |record| record.option_set.clone());
            assert_eq!(
                kept,
                Some(OptionSet {
                    options: vec!["yes".into(), "no".into()],
                    defaults: vec![true, false],
                })
            );
            assert_eq!(
                *rig.page.debug.borrow(),
                ["Skipping stale task details: t1 (active: t2)"]
            );
        });
    }

    #[test]
    fn with_no_active_task_the_answer_is_stale() {
        with_rig(|rig| {
            answer(&rig, "t1", FULL);
            run(&rig, "t1");
            assert!(rig.page.prompts.borrow().is_empty());
            assert_eq!(
                *rig.page.debug.borrow(),
                ["Skipping stale task details: t1 (active: null)"]
            );
        });
    }

    #[test]
    fn the_options_are_kept_only_for_a_task_the_list_has_and_has_not_completed() {
        with_rig(|rig| {
            rig.ctx.tasks.set(vec![
                open_task("done", TaskStatus::Completed),
                open_task("open", TaskStatus::Pending),
            ]);
            rig.ctx.active.set(Some(TaskId::from("other")));
            for id in ["done", "open", "unknown"] {
                answer(
                    &rig,
                    id,
                    &format!(
                        r#"{{"success":true,"task":{{"task_id":"{id}","prompt":"p","predefined_options":["a"]}}}}"#
                    ),
                );
                run(&rig, id);
            }
            let has = |id: &str| {
                rig.ctx
                    .with_task_local(&TaskId::from(id), |record| record.option_set.clone())
            };
            assert_eq!(has("done"), None);
            assert_eq!(has("unknown"), None);
            // No defaults in the answer: an empty list, not a missing one.
            assert_eq!(
                has("open"),
                Some(OptionSet {
                    options: vec!["a".into()],
                    defaults: Vec::new(),
                })
            );
        });
    }

    #[test]
    fn a_failed_answer_is_not_kept() {
        with_rig(|rig| {
            rig.ctx.tasks.set(vec![open_task("t1", TaskStatus::Active)]);
            rig.ctx.active.set(Some(TaskId::from("t1")));
            answer(
                &rig,
                "t1",
                r#"{"success":false,"error":"no such task","task":{"task_id":"t1","predefined_options":["a"]}}"#,
            );
            run(&rig, "t1");
            let kept = rig
                .ctx
                .with_task_local(&TaskId::from("t1"), |record| record.option_set.clone());
            assert_eq!(kept, None);
        });
    }

    #[test]
    fn a_task_the_server_does_not_know_logs_the_error_and_changes_nothing() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            rig.handles.http.answer(
                "/api/tasks/t1",
                404,
                r#"{"success":false,"error":"Task not found"}"#,
            );
            run(&rig, "t1");
            assert_eq!(
                *rig.page.errors.borrow(),
                [(FAILED.to_owned(), "Task not found".to_owned())]
            );
            assert!(rig.page.prompts.borrow().is_empty());
            assert!(rig.options.shown.borrow().is_empty());
            assert_eq!(rig.focus.applied.get(), 0);
        });
    }

    #[test]
    fn a_failure_without_an_error_text_logs_undefined() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            answer(&rig, "t1", r#"{"success":false}"#);
            run(&rig, "t1");
            assert_eq!(
                *rig.page.errors.borrow(),
                [(FAILED.to_owned(), "undefined".to_owned())]
            );
        });
    }

    #[test]
    fn a_request_that_fails_and_an_answer_that_is_not_json_log_the_same_line() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            rig.handles.http.fail(
                "/api/tasks/t1",
                HttpError::Timeout {
                    url: "/api/tasks/t1".into(),
                    after_ms: 10_000,
                },
            );
            run(&rig, "t1");
            answer(&rig, "t2", "<html>502</html>");
            rig.ctx.active.set(Some(TaskId::from("t2")));
            run(&rig, "t2");
            let errors = rig.page.errors.borrow();
            assert_eq!(errors.len(), 2);
            assert!(errors.iter().all(|(what, _)| what == FAILED));
            assert!(errors[0].1.contains("timed out"), "{}", errors[0].1);
            assert!(errors[1].1.contains("not the JSON"), "{}", errors[1].1);
            assert!(rig.page.prompts.borrow().is_empty());
        });
    }

    #[test]
    fn a_success_without_a_task_logs_instead_of_painting() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            answer(&rig, "t1", r#"{"success":true}"#);
            run(&rig, "t1");
            assert_eq!(rig.page.errors.borrow().len(), 1);
            assert!(rig.page.prompts.borrow().is_empty());
        });
    }

    #[test]
    fn a_countdown_that_exists_is_left_alone() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            rig.ctx.with_task_local(&TaskId::from("t1"), |record| {
                record.countdown = Some(CountdownRecord {
                    remaining: 50.0,
                    timeout: 120.0,
                });
            });
            answer(&rig, "t1", FULL);
            run(&rig, "t1");
            assert!(rig.countdown.calls.is_empty());
            assert_eq!(rig.page.prompts.borrow().len(), 1);
            assert_eq!(rig.focus.applied.get(), 1);
            assert!(
                rig.page
                    .debug
                    .borrow()
                    .contains(&"Countdown already exists; not resetting: t1".to_owned())
            );
        });
    }

    #[test]
    fn the_first_countdown_is_logged_with_the_numbers_as_a_template_string_writes_them() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            answer(&rig, "t1", FULL);
            run(&rig, "t1");
            assert!(
                rig.page.debug.borrow().contains(
                    &"First-time countdown start: t1, remaining 119s / total 120s".into()
                )
            );
        });
    }

    #[test]
    fn a_countdown_with_no_total_logs_undefined_as_the_old_line_does() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            answer(
                &rig,
                "t1",
                r#"{"success":true,"task":{"task_id":"t1","prompt":"p","remaining_time":30}}"#,
            );
            run(&rig, "t1");
            assert_eq!(rig.countdown.calls.all(), ["start t1 30 None"]);
            assert!(rig.page.debug.borrow().contains(
                &"First-time countdown start: t1, remaining 30s / total undefineds".into()
            ));
        });
    }

    #[test]
    fn the_countdown_rules_cover_the_time_out_the_seconds_left_and_neither() {
        let task = |remaining: Option<i64>, timeout: Option<i64>| TaskDetail {
            remaining_time: remaining,
            auto_resubmit_timeout: timeout,
            ..TaskDetail::default()
        };
        let start = |remaining: f64, total: Option<f64>| CountdownStart::Start { remaining, total };
        assert_eq!(
            countdown_start(&task(Some(119), Some(120)), false),
            start(119.0, Some(120.0))
        );
        // Seconds left of zero are seconds left: the countdown starts at zero.
        assert_eq!(
            countdown_start(&task(Some(0), Some(120)), false),
            start(0.0, Some(120.0))
        );
        // No seconds left: the whole time-out.
        assert_eq!(
            countdown_start(&task(None, Some(120)), false),
            start(120.0, Some(120.0))
        );
        // No time-out: the seconds left, with no total.
        assert_eq!(
            countdown_start(&task(Some(30), None), false),
            start(30.0, None)
        );
        assert_eq!(
            countdown_start(&task(None, None), false),
            CountdownStart::NoTime
        );
        // A time-out of zero or less switches the countdown off, whatever else is there.
        assert_eq!(
            countdown_start(&task(Some(30), Some(0)), false),
            CountdownStart::Leave
        );
        assert_eq!(
            countdown_start(&task(Some(30), Some(-1)), false),
            CountdownStart::Leave
        );
        assert_eq!(
            countdown_start(&task(None, None), true),
            CountdownStart::Leave
        );
        assert_eq!(
            countdown_start(&task(Some(1), Some(2)), true),
            CountdownStart::Leave
        );
    }

    #[test]
    fn a_task_without_options_hides_them_and_without_a_placeholder_asks_for_the_default() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            answer(
                &rig,
                "t1",
                r#"{"success":true,"task":{"task_id":"t1","prompt":"p","predefined_options":null}}"#,
            );
            run(&rig, "t1");
            assert_eq!(
                *rig.options.shown.borrow(),
                [(Vec::<String>::new(), Vec::<bool>::new())]
            );
            assert_eq!(*rig.options.placeholders.borrow(), [None]);
            assert!(rig.countdown.calls.is_empty(), "no time in the answer");
        });
    }

    #[test]
    fn two_loads_for_two_tasks_each_check_the_active_task_when_their_answer_comes() {
        with_rig(|rig| {
            rig.ctx.active.set(Some(TaskId::from("t1")));
            rig.handles.http.hold("/api/tasks/t1");
            answer(&rig, "t1", FULL);
            rig.handles
                .spawner
                .spawn(rig.loader.load(&TaskId::from("t1")));
            rig.handles.settle();
            assert!(rig.page.prompts.borrow().is_empty(), "the answer is held");
            // The user moves on before the answer comes.
            rig.ctx.active.set(Some(TaskId::from("t2")));
            rig.handles.http.release("/api/tasks/t1");
            rig.handles.settle();
            assert!(rig.page.prompts.borrow().is_empty());
            assert_eq!(rig.page.debug.borrow().len(), 1);
        });
    }
}
