//! What the page paints for a task: the part of `loadTaskDetails` and `switchTask` that is not a
//! decision.
//!
//! The board of S2 reads the answer of `/api/tasks/{id}`, decides whether the task is still the
//! one on screen, starts its countdown and asks for the pending focus. When it decides to show the
//! task it calls [`BoardHooks::show_details`], and a switch to a task that the list knows calls
//! [`BoardHooks::show_cached`] before the answer comes. This object paints. The prompt is the
//! paint of this slice, and the option boxes and the placeholder are the seams of S5.

use aiia_types::TaskDetail;

use crate::app_ctx::AppCtx;
use crate::seams::BoardHooks;
use crate::state::{Task, TaskId};

/// The `ShowDetails` and cached-task hooks of the board.
pub struct DetailsHooks {
    ctx: AppCtx,
}

impl DetailsHooks {
    pub fn new(ctx: AppCtx) -> Self {
        Self { ctx }
    }
}

impl BoardHooks for DetailsHooks {
    /// `updateDescriptionDisplay`, `updateOptionsDisplay` and `updateFeedbackPlaceholder` of
    /// `loadTaskDetails`, in that order. An answer without options draws no boxes.
    fn show_details(&self, _id: &TaskId, task: &TaskDetail) {
        let seams = self.ctx.seams();
        seams.render.show_prompt(&task.prompt);
        let options = task.predefined_options.clone().unwrap_or_default();
        let defaults = task.predefined_options_defaults.clone().unwrap_or_default();
        seams.options.show(&options, &defaults);
        seams
            .options
            .placeholder(task.feedback_placeholder.as_deref());
    }

    /// `switchTask`: the prompt and the placeholder that the list holds, before the details of the
    /// task come. The boxes are the business of `show_remembered_options`.
    fn show_cached(&self, task: &Task) {
        let seams = self.ctx.seams();
        seams.render.show_prompt(&task.prompt);
        seams
            .options
            .placeholder(task.feedback_placeholder.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use leptos::reactive::owner::Owner;

    use super::*;
    use crate::seams::doubles::{RecordingOptions, RecordingRender};

    fn detail(json: serde_json::Value) -> TaskDetail {
        serde_json::from_value(json).expect("a task detail")
    }

    struct Page {
        ctx: AppCtx,
        render: Rc<RecordingRender>,
        options: Rc<RecordingOptions>,
    }

    fn page() -> Page {
        let (ctx, _handles) = AppCtx::for_tests();
        let render = Rc::new(RecordingRender::default());
        let options = Rc::new(RecordingOptions::default());
        ctx.update_seams(|seams| {
            seams.render = render.clone();
            seams.options = options.clone();
        });
        Page {
            ctx,
            render,
            options,
        }
    }

    #[test]
    fn the_details_paint_the_prompt_then_the_boxes_then_the_placeholder() {
        let owner = Owner::new();
        owner.with(|| {
            let page = page();
            let task = detail(serde_json::json!({
                "task_id": "t1",
                "prompt": "# Hello",
                "predefined_options": ["A", "B"],
                "predefined_options_defaults": [false, true],
                "feedback_placeholder": "say it"
            }));
            DetailsHooks::new(page.ctx).show_details(&TaskId::from("t1"), &task);
            assert_eq!(*page.render.prompts.borrow(), ["# Hello"]);
            assert_eq!(
                page.options.calls.all(),
                [
                    "show [\"A\", \"B\"] [false, true]",
                    "placeholder Some(\"say it\")"
                ]
            );
        });
        owner.cleanup();
    }

    #[test]
    fn an_answer_without_options_gives_empty_lists_and_no_placeholder() {
        let owner = Owner::new();
        owner.with(|| {
            let page = page();
            let task = detail(serde_json::json!({"task_id": "t1", "prompt": "p"}));
            DetailsHooks::new(page.ctx).show_details(&TaskId::from("t1"), &task);
            assert_eq!(page.options.calls.all(), ["show [] []", "placeholder None"]);
        });
        owner.cleanup();
    }

    #[test]
    fn a_cached_task_paints_the_prompt_and_the_placeholder_and_leaves_the_boxes() {
        let owner = Owner::new();
        owner.with(|| {
            let page = page();
            let task: Task = serde_json::from_value(serde_json::json!({
                "task_id": "t2",
                "prompt": "second",
                "feedback_placeholder": "hint"
            }))
            .expect("a task");
            DetailsHooks::new(page.ctx).show_cached(&task);
            assert_eq!(*page.render.prompts.borrow(), ["second"]);
            assert_eq!(page.options.calls.all(), ["placeholder Some(\"hint\")"]);
        });
        owner.cleanup();
    }
}
