//! The countdown of a task, as the page carries it out (F-011, F-012).
//!
//! `aiia_ui_core::board::Board` decides when a ring is drawn and when a countdown ends. The driver
//! of S2 runs the board, owns the one timer of the page, and gives each effect to the hooks of
//! [`BoardHooks`]. This file is the hook for two effects:
//!
//! - `draw` writes the time left into the ring of a task (`tickTaskCountdown`).
//! - `auto_submit` answers a task whose time is up (`autoSubmitTask`).
//!
//! It runs no timer. The typing extension (`maybeAutoExtendCountdownForTyping`) and the end of a
//! countdown after an answer (`Live::clear_countdown`) belong to the driver too. The card that
//! says "service stopped" listens for `service_answered` in `closed_card.rs`.

use std::rc::{Rc, Weak};

use aiia_ui_core::countdown::{
    AutoAnswer, DrawnOptions, SavedOptions, auto_answer, prompt_answer, selected_options,
    typed_feedback,
};
use aiia_ui_core::js;
use aiia_ui_core::submit::keys;
use aiia_ui_web::dom;
use leptos::prelude::{GetUntracked, WithValue};
use serde_json::{Number, Value};
use web_sys::Element;

use crate::app_ctx::AppCtx;
use crate::seams::{Args, BoardHooks};
use crate::state::{TaskId, TaskLocal};
use crate::submit::{AnswerView, EndGuard, Lifetime, Submit, start_now};

/// The id of the ring of a task is this prefix and the id of the task.
const RING_PREFIX: &str = "countdown-";

/// What the ring of the countdown is on the page.
pub trait CountdownView {
    /// Write the time left into the ring of a task: the dash offset of its circle, the number, and
    /// the tooltip. A task without a ring on screen is left alone, and then `title` is not asked.
    fn draw(&self, task_id: &str, number: &str, offset: &str, title: &dyn Fn() -> String);
}

/// The countdown of the page.
pub struct CountdownUi {
    ctx: AppCtx,
    me: Weak<Self>,
    view: Rc<dyn CountdownView>,
    answer: Rc<dyn AnswerView>,
    submit: Rc<Submit>,
    life: Lifetime,
}

impl CountdownUi {
    pub fn new(
        ctx: AppCtx,
        view: Rc<dyn CountdownView>,
        answer: Rc<dyn AnswerView>,
        submit: Rc<Submit>,
    ) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            ctx,
            me: me.clone(),
            view,
            answer,
            submit,
            life: Lifetime::default(),
        })
    }

    /// The guard that tells an answer that is still on its way that the page is gone.
    pub fn lifetime_guard(&self) -> EndGuard {
        self.life.guard()
    }

    /// The part of `tickTaskCountdown` that writes to the page. The offset is the dash offset of
    /// the circle, and the number and the tooltip show the whole seconds that are left.
    fn write_ring(&self, task_id: &str, remaining: f64, offset: f64) {
        let translate = self.ctx.seams().translate;
        let title = move || {
            let mut args = Args::new();
            let seconds = Number::from_f64(remaining).map_or_else(
                || Value::String(js::number_to_string(remaining)),
                Value::Number,
            );
            args.insert("seconds".to_owned(), seconds);
            translate.t(keys::COUNTDOWN_TITLE, Some(&args))
        };
        self.view.draw(
            task_id,
            &js::number_to_string(remaining),
            &js::number_to_string(offset),
            &title,
        );
    }

    /// `autoSubmitTask` after its gate, which the board keeps. What was typed, ticked and attached
    /// is read at once, the images are waited for, and then the answer is chosen: what the reviewer
    /// gave, or else the resubmit prompt of the configuration, or else nothing.
    async fn answer_task(&self, id: &TaskId) {
        let seams = self.ctx.seams();
        let on_screen = self.ctx.active.get_untracked().as_ref() == Some(id);
        let record = self
            .ctx
            .per_task
            .with_value(|records| records.get(id).cloned())
            .unwrap_or_default();
        let live = self.answer.text();
        let typed = typed_feedback(on_screen, live.as_deref(), record.text.as_deref());
        let chosen = self.chosen_options(id, on_screen, &record);
        let files = seams.answer_images.task_files(id).await;
        if self.life.ended() {
            return;
        }
        match auto_answer(&typed, chosen, files.len()) {
            AutoAnswer::Send { answer } => {
                self.submit.submit_task_feedback(id, &answer, files).await;
            }
            AutoAnswer::NeedPrompt => {
                // The driver reads the prompts and keeps them, as `fetchFeedbackPromptsFresh` does.
                // A request that failed leaves the prompts that the page has, and those are used.
                seams.live.fetch_prompts().await;
                if self.life.ended() {
                    return;
                }
                let prompts = self.ctx.prompts.get_untracked();
                if let Some(answer) = prompt_answer(Some(&prompts.resubmit_prompt)) {
                    self.submit
                        .submit_task_feedback(id, &answer, Vec::new())
                        .await;
                }
            }
        }
    }

    /// `collectSelectedOptionsForTask`: the boxes on screen when the task is the one on screen and
    /// they were drawn for it, else what the details and the saved ticks of the task say.
    fn chosen_options(&self, id: &TaskId, on_screen: bool, record: &TaskLocal) -> Vec<String> {
        let drawn = self.answer.options();
        let ticks = record
            .options_state
            .as_ref()
            .map(|ticks| Value::Array(ticks.iter().map(|tick| Value::Bool(*tick)).collect()));
        let saved = record.option_set.as_ref().map(|set| SavedOptions {
            options: &set.options,
            defaults: &set.defaults,
            ticks: ticks.as_ref(),
        });
        let drawn = drawn.as_ref().map(|drawn| DrawnOptions {
            rendered_for: drawn.rendered_for.as_deref(),
            boxes: &drawn.boxes,
        });
        selected_options(id.as_str(), on_screen, drawn, saved)
    }
}

impl BoardHooks for CountdownUi {
    fn draw(&self, id: &TaskId, remaining: f64, offset: f64) {
        self.write_ring(id.as_str(), remaining, offset);
    }

    /// The call starts the answer at once, as the old function ran up to its first wait, and the
    /// rest goes on from the spawner. The driver does not wait for it.
    fn auto_submit(&self, id: &TaskId) {
        let Some(me) = self.me.upgrade() else {
            return;
        };
        let id = id.clone();
        start_now(
            &*self.ctx.spawner(),
            Box::pin(async move { me.answer_task(&id).await }),
        );
    }
}

/// The page: the rings.
pub struct WebCountdownView;

impl CountdownView for WebCountdownView {
    fn draw(&self, task_id: &str, number: &str, offset: &str, title: &dyn Fn() -> String) {
        let Some(ring) = dom::by_id::<Element>(&format!("{RING_PREFIX}{task_id}")) else {
            return;
        };
        if let Some(circle) = dom::query_in::<Element>(&ring, "circle") {
            dom::set_attr(&circle, "stroke-dashoffset", offset);
        }
        if let Some(span) = dom::query_in::<Element>(&ring, ".countdown-number") {
            dom::set_text(&span, number);
        }
        dom::set_property(&ring, "title", &title());
    }
}

pub mod doubles {
    //! A record of what the countdown wrote, for host tests.

    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::CountdownView;

    /// One call of `draw`, with the tooltip that it asked for.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Drawn {
        pub task_id: String,
        pub number: String,
        pub offset: String,
        pub title: String,
    }

    #[derive(Debug, Default)]
    pub struct FakeCountdownView {
        /// The tasks that have a ring on screen.
        pub rings: RefCell<Vec<String>>,
        pub drawn: RefCell<Vec<Drawn>>,
        /// How often the tooltip was asked for, by task.
        pub titles_asked: RefCell<HashMap<String, u32>>,
    }

    impl FakeCountdownView {
        pub fn with_rings(ids: &[&str]) -> Self {
            Self {
                rings: RefCell::new(ids.iter().map(|id| (*id).to_owned()).collect()),
                ..Self::default()
            }
        }
    }

    impl CountdownView for FakeCountdownView {
        fn draw(&self, task_id: &str, number: &str, offset: &str, title: &dyn Fn() -> String) {
            if !self.rings.borrow().iter().any(|id| id == task_id) {
                return;
            }
            *self
                .titles_asked
                .borrow_mut()
                .entry(task_id.to_owned())
                .or_default() += 1;
            self.drawn.borrow_mut().push(Drawn {
                task_id: task_id.to_owned(),
                number: number.to_owned(),
                offset: offset.to_owned(),
                title: title(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_core::countdown::OptionBox;
    use aiia_ui_core::lang::Lang;
    use aiia_ui_web::http::FilePart;
    use leptos::prelude::Set;

    use super::doubles::FakeCountdownView;
    use super::*;
    use crate::seams::Translate;
    use crate::state::OptionSet;
    use crate::submit::Drawn;
    use crate::submit::doubles::{Page, form_of, in_owner};

    /// Writes the arguments after the key, so that a test sees what the tooltip was given.
    struct ArgsTranslate;

    impl Translate for ArgsTranslate {
        fn lang(&self) -> Lang {
            Lang::DEFAULT
        }

        fn t(&self, key: &str, args: Option<&Args>) -> String {
            match args {
                Some(args) => format!("{key}{}", serde_json::to_string(args).unwrap_or_default()),
                None => key.to_owned(),
            }
        }
    }

    struct Ui {
        page: Page,
        ring: Rc<FakeCountdownView>,
        countdown: Rc<CountdownUi>,
    }

    fn ui(rings: &[&str]) -> Ui {
        let page = Page::new();
        page.ctx
            .update_seams(|seams| seams.translate = Rc::new(ArgsTranslate));
        let ring = Rc::new(FakeCountdownView::with_rings(rings));
        let countdown =
            CountdownUi::new(page.ctx, ring.clone(), page.answer.clone(), page.submit());
        Ui {
            page,
            ring,
            countdown,
        }
    }

    /// What the driver does for an `AutoSubmit` effect, and then the requests run to their end.
    fn auto_submit(ui: &Ui, id: &str) {
        ui.countdown.auto_submit(&TaskId::from(id));
        ui.page.handles.settle();
    }

    fn draw(ui: &Ui, id: &str, remaining: f64, offset: f64) {
        ui.countdown.draw(&TaskId::from(id), remaining, offset);
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    /// What the driver of S2 leaves in the context when the prompts of the server came.
    fn prompts_kept(ui: &Ui, prompt: &str) {
        ui.page.ctx.prompts.set(aiia_types::page::FeedbackPrompts {
            resubmit_prompt: prompt.to_owned(),
            ..aiia_types::page::FeedbackPrompts::default()
        });
    }

    #[test]
    fn a_draw_writes_the_number_the_offset_and_the_tooltip_of_the_ring() {
        in_owner(|| {
            let ui = ui(&["t1"]);
            draw(&ui, "t1", 45.0, 12.5);
            let drawn = ui.ring.drawn.borrow();
            assert_eq!(drawn.len(), 1);
            assert_eq!(drawn[0].number, "45");
            assert_eq!(drawn[0].offset, "12.5");
            assert_eq!(drawn[0].title, r#"page.countdown{"seconds":45.0}"#);
        });
    }

    #[test]
    fn a_task_without_a_ring_on_screen_is_not_asked_for_its_tooltip() {
        in_owner(|| {
            let ui = ui(&["t1"]);
            draw(&ui, "elsewhere", 5.0, 1.0);
            assert!(ui.ring.drawn.borrow().is_empty());
            assert!(ui.ring.titles_asked.borrow().is_empty());
        });
    }

    #[test]
    fn numbers_that_are_not_whole_are_written_as_javascript_writes_them() {
        in_owner(|| {
            let ui = ui(&["t1"]);
            for (remaining, offset) in [(0.0, 188.49555921538757), (f64::NAN, 1e21)] {
                draw(&ui, "t1", remaining, offset);
            }
            let drawn = ui.ring.drawn.borrow();
            assert_eq!(drawn[0].number, "0");
            assert_eq!(drawn[0].offset, "188.49555921538757");
            assert_eq!(drawn[1].number, "NaN");
            assert_eq!(drawn[1].offset, "1e+21");
            assert_eq!(drawn[1].title, r#"page.countdown{"seconds":"NaN"}"#);
        });
    }

    #[test]
    fn typed_text_on_screen_goes_out_as_typed() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.ctx.active.set(Some(TaskId::from("t1")));
            ui.page.answer.text.replace(Some("  my answer ".to_owned()));
            ui.page
                .handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            auto_submit(&ui, "t1");
            let requests = ui.page.handles.http.requests();
            assert_eq!(requests.len(), 1, "the prompt is not read when text exists");
            assert_eq!(
                form_of(&requests[0]),
                [
                    pair("feedback_text", "  my answer "),
                    pair("selected_options", "[]"),
                ],
                "the text goes out with its edges and without the prompt flag"
            );
            assert!(ui.page.said().is_empty());
            assert!(
                !ui.page
                    .live
                    .calls
                    .all()
                    .contains(&"fetch_prompts".to_owned()),
                "no prompt is asked for"
            );
        });
    }

    #[test]
    fn an_empty_box_asks_the_driver_for_fresh_prompts_and_sends_the_resubmit_prompt_alone() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.ctx.active.set(Some(TaskId::from("t1")));
            prompts_kept(&ui, "keep going");
            ui.page
                .handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            auto_submit(&ui, "t1");

            let requests = ui.page.handles.http.requests();
            assert_eq!(
                requests.len(),
                1,
                "the driver reads the prompts, not this page"
            );
            assert_eq!(
                form_of(&requests[0]),
                [
                    pair("feedback_text", "keep going"),
                    pair("selected_options", "[]"),
                    pair("auto_resubmit", "1"),
                ]
            );
            let calls = ui.page.live.calls.all();
            let asked = calls.iter().position(|call| call == "fetch_prompts");
            assert!(asked.is_some(), "{calls:?}");
        });
    }

    #[test]
    fn an_empty_box_without_a_prompt_sends_nothing() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.ctx.active.set(Some(TaskId::from("t1")));
            prompts_kept(&ui, "");
            auto_submit(&ui, "t1");
            assert_eq!(ui.page.handles.http.count("/api/tasks/t1/submit"), 0);
            assert!(ui.page.said().is_empty());
        });
    }

    #[test]
    fn a_task_in_the_background_is_answered_from_what_the_page_saved() {
        in_owner(|| {
            let ui = ui(&[]);
            let id = TaskId::from("t1");
            ui.page.ctx.active.set(Some(TaskId::from("other")));
            // What is in the box belongs to the task on screen and is not this task's answer.
            ui.page.answer.text.replace(Some("not mine".to_owned()));
            ui.page.ctx.with_task_local(&id, |record| {
                record.text = Some("saved text".to_owned());
                record.options_state = Some(vec![true, false]);
                record.option_set = Some(OptionSet {
                    options: vec!["A".to_owned(), "B".to_owned()],
                    defaults: vec![false, true],
                });
            });
            ui.page
                .answer_images
                .by_task
                .borrow_mut()
                .insert(id, vec![FilePart::Named("a.png".to_owned())]);
            ui.page
                .handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            auto_submit(&ui, "t1");
            assert_eq!(
                form_of(&ui.page.handles.http.requests()[0]),
                [
                    pair("feedback_text", "saved text"),
                    pair("selected_options", r#"["A"]"#),
                    pair("image_0", "file:a.png"),
                ]
            );
            assert!(
                ui.page.said().is_empty(),
                "a background task never shows a message"
            );
        });
    }

    #[test]
    fn the_boxes_on_screen_count_only_for_the_task_they_were_drawn_for() {
        let boxes = vec![
            OptionBox {
                label: "A".to_owned(),
                checked: false,
                recommended: false,
            },
            OptionBox {
                label: "B".to_owned(),
                checked: true,
                recommended: false,
            },
        ];
        for (drawn_for, want) in [("t1", r#"["B"]"#), ("t2", "[]")] {
            in_owner(|| {
                let ui = ui(&[]);
                ui.page.ctx.active.set(Some(TaskId::from("t1")));
                ui.page.answer.text.replace(Some("hi".to_owned()));
                ui.page.answer.drawn.replace(Some(Drawn {
                    rendered_for: Some(drawn_for.to_owned()),
                    boxes: boxes.clone(),
                }));
                ui.page
                    .handles
                    .http
                    .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
                auto_submit(&ui, "t1");
                assert_eq!(
                    form_of(&ui.page.handles.http.requests()[0])[1],
                    pair("selected_options", want),
                    "drawn for {drawn_for}"
                );
            });
        }
    }

    #[test]
    fn a_picture_alone_is_an_answer() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.ctx.active.set(Some(TaskId::from("t1")));
            ui.page.answer_images.by_task.borrow_mut().insert(
                TaskId::from("t1"),
                vec![FilePart::Named("a.png".to_owned())],
            );
            ui.page
                .handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            auto_submit(&ui, "t1");
            let requests = ui.page.handles.http.requests();
            assert_eq!(requests.len(), 1, "no prompt is read");
            assert_eq!(
                form_of(&requests[0]),
                [
                    pair("feedback_text", ""),
                    pair("selected_options", "[]"),
                    pair("image_0", "file:a.png"),
                ]
            );
        });
    }

    #[test]
    fn an_answer_that_was_accepted_ends_the_countdown_of_its_task_in_the_driver() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.ctx.active.set(Some(TaskId::from("t1")));
            ui.page.answer.text.replace(Some("hi".to_owned()));
            ui.page
                .handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            auto_submit(&ui, "t1");
            let calls = ui.page.live.calls.all();
            assert!(
                calls.contains(&"clear_countdown t1".to_owned()),
                "{calls:?}"
            );
        });
    }

    #[test]
    fn a_page_that_is_gone_sends_no_automatic_answer() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.ctx.active.set(Some(TaskId::from("t1")));
            ui.page.answer.text.replace(Some("hi".to_owned()));
            ui.page
                .handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            drop(ui.countdown.lifetime_guard());
            auto_submit(&ui, "t1");
            assert!(ui.page.handles.http.requests().is_empty());
        });
    }
}
