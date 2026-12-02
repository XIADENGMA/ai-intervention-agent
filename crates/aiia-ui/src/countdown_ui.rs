//! The countdown of a task, as the page carries it out (F-011, F-012, F-013).
//!
//! `aiia_ui_core::board::Board` decides when a ring is drawn, when typing asks for more time and
//! when a countdown ends. It hands back effects. This file does what four of them say:
//!
//! - `Draw` writes the time left into the ring of a task (`tickTaskCountdown`).
//! - `Extend` asks the server for 60 more seconds while somebody types
//!   (`maybeAutoExtendCountdownForTyping`).
//! - `AutoSubmit` answers a task whose time is up (`autoSubmitTask`).
//! - `ServiceAnswered` lets a closed card go (`noteServiceAnswered`).
//!
//! The driver of the board gives each effect to [`Countdown::carry_out`] and runs the rest itself.

use std::rc::{Rc, Weak};

use aiia_types::page::{FeedbackPrompts, FeedbackPromptsResponse};
use aiia_ui_core::board::{Effect, Input};
use aiia_ui_core::countdown::{
    AutoAnswer, DrawnOptions, SavedOptions, auto_answer, prompt_answer, selected_options,
    typed_feedback,
};
use aiia_ui_core::js;
use aiia_ui_core::jscompat;
use aiia_ui_core::submit::{extend_url, keys, read_extend_result, typing_extend_request};
use aiia_ui_web::dom;
use aiia_ui_web::els::Els;
use aiia_ui_web::http::{HttpRequest, HttpResponse};
use leptos::prelude::{GetUntracked, Set, WithValue};
use serde_json::{Number, Value};
use web_sys::Element;

use crate::app_ctx::AppCtx;
use crate::closed_card::ClosedCard;
use crate::seams::{Args, Countdown};
use crate::state::{TaskId, TaskLocal};
use crate::submit::{AnswerView, EndGuard, Lifetime, Submit, start_now};

/// `GET /api/get-feedback-prompts`.
const PROMPTS_URL: &str = "/api/get-feedback-prompts";

/// The wait for the prompts (`fetchWithTimeout(..., 10000)`).
const PROMPTS_TIMEOUT_MS: u32 = 10_000;

/// The id of the ring of a task is this prefix and the id of the task.
const RING_PREFIX: &str = "countdown-";

/// What the ring and the settings field of the countdown are on the page.
pub trait CountdownView {
    /// Write the time left into the ring of a task: the dash offset of its circle, the number, and
    /// the tooltip. A task without a ring on screen is left alone, and then `title` is not asked.
    fn draw(&self, task_id: &str, number: &str, offset: &str, title: &dyn Fn() -> String);
    /// `#config-file-path` shows the file that the prompts came from. The attribute that
    /// translation writes the value from goes, so that the next language switch keeps the path.
    fn show_config_path(&self, path: &str);
}

/// The countdown of the page.
pub struct CountdownUi {
    ctx: AppCtx,
    me: Weak<Self>,
    view: Rc<dyn CountdownView>,
    answer: Rc<dyn AnswerView>,
    submit: Rc<Submit>,
    card: Rc<ClosedCard>,
    life: Lifetime,
}

impl CountdownUi {
    pub fn new(
        ctx: AppCtx,
        view: Rc<dyn CountdownView>,
        answer: Rc<dyn AnswerView>,
        submit: Rc<Submit>,
        card: Rc<ClosedCard>,
    ) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            ctx,
            me: me.clone(),
            view,
            answer,
            submit,
            card,
            life: Lifetime::default(),
        })
    }

    /// The guard that tells the requests that are still on their way that the page is gone.
    pub fn lifetime_guard(&self) -> EndGuard {
        self.life.guard()
    }

    /// The part of `tickTaskCountdown` that writes to the page. The offset is the dash offset of
    /// the circle, and the number and the tooltip show the whole seconds that are left.
    fn draw(&self, task_id: &str, remaining: f64, offset: f64) {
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

    /// The request of `maybeAutoExtendCountdownForTyping`. Whatever comes back goes to the board,
    /// which decides whether the task is blocked and moves the deadline. The call starts at once,
    /// as `fetch` does, and nothing waits for it.
    fn extend(&self, task_id: String) {
        let Some(me) = self.me.upgrade() else {
            return;
        };
        start_now(
            &*self.ctx.spawner(),
            Box::pin(async move {
                let request =
                    match HttpRequest::post_json(extend_url(&task_id), &typing_extend_request()) {
                        Ok(request) => request.with_header("Content-Type", "application/json"),
                        Err(_) => return,
                    };
                let response = me.ctx.http().send(request).await;
                if me.life.ended() {
                    return;
                }
                let (ok, body) = match response {
                    Ok(response) => (response.ok(), read_json(&response)),
                    Err(_) => (false, None),
                };
                me.ctx.seams().board.send(Input::ExtendAnswered {
                    task_id,
                    ok,
                    body: body.as_ref().map(read_extend_result),
                });
            }),
        );
    }

    /// `autoSubmitTask` after its gate, which the board keeps. What was typed, ticked and attached
    /// is read at once, the images are waited for, and then the answer is chosen: what the reviewer
    /// gave, or else the resubmit prompt of the configuration, or else nothing.
    fn auto_submit(&self, task_id: String) {
        let Some(me) = self.me.upgrade() else {
            return;
        };
        start_now(
            &*self.ctx.spawner(),
            Box::pin(async move { me.answer_task(&TaskId::new(task_id)).await }),
        );
    }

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
                let prompts = self.fresh_prompts().await;
                if self.life.ended() {
                    return;
                }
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

    /// `fetchFeedbackPromptsFresh` (`multi_task.js:808`, which S2 owns): the prompts of the server,
    /// kept as the prompts of the page, or the prompts that the page has when the server does not
    /// give any.
    async fn fresh_prompts(&self) -> FeedbackPrompts {
        let request = HttpRequest::get(PROMPTS_URL)
            .with_no_store()
            .with_timeout(PROMPTS_TIMEOUT_MS);
        if let Ok(response) = self.ctx.http().send(request).await
            && response.ok()
            && !self.life.ended()
            && let Ok(data) = response.json::<FeedbackPromptsResponse>()
            && data.status == "success"
            && let Some(config) = data.config
        {
            self.ctx.prompts.set(config.clone());
            if let Some(meta) = data.meta
                && !meta.config_file.is_empty()
            {
                self.view.show_config_path(&meta.config_file);
            }
            return config;
        }
        self.ctx.prompts.get_untracked()
    }
}

/// The body of an answer as `response.json()` reads it, or none when it is not JSON.
fn read_json(response: &HttpResponse) -> Option<Value> {
    jscompat::parse_json(&response.body).ok()
}

impl Countdown for CountdownUi {
    fn stop(&self, id: &TaskId) {
        self.ctx.seams().board.send(Input::ClearCountdown {
            task_id: id.to_string(),
        });
    }

    fn extend_blocked(&self, id: &TaskId) -> bool {
        self.ctx.seams().board.extend_blocked(id)
    }

    fn carry_out(&self, effect: &Effect) -> bool {
        match effect {
            Effect::Draw {
                task_id,
                remaining,
                offset,
            } => self.draw(task_id, *remaining, *offset),
            Effect::Extend { task_id } => self.extend(task_id.clone()),
            Effect::AutoSubmit { task_id } => self.auto_submit(task_id.clone()),
            Effect::ServiceAnswered => {
                self.card.note_service_answered();
            }
            _ => return false,
        }
        true
    }
}

/// The page: the rings and the field of the config file.
pub struct WebCountdownView {
    els: Rc<Els>,
}

impl WebCountdownView {
    pub fn new(ctx: &AppCtx) -> Self {
        Self { els: ctx.els() }
    }
}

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

    fn show_config_path(&self, path: &str) {
        self.els.config_file_path.set_value(path);
        dom::remove_attr(&self.els.config_file_path, "data-i18n-value");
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
        pub config_paths: RefCell<Vec<String>>,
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

        fn show_config_path(&self, path: &str) {
            self.config_paths.borrow_mut().push(path.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_core::countdown::OptionBox;
    use aiia_ui_core::lang::Lang;
    use aiia_ui_web::http::{FilePart, HttpError, Method};
    use leptos::prelude::Set;
    use serde_json::json;

    use super::doubles::FakeCountdownView;
    use super::*;
    use crate::closed_card::doubles::FakeCardView;
    use crate::seams::{ClosedCardControl, Translate};
    use crate::state::{ImageItem, OptionSet};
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
        card_view: Rc<FakeCardView>,
        card: Rc<ClosedCard>,
    }

    fn ui(rings: &[&str]) -> Ui {
        let page = Page::new();
        page.ctx
            .update_seams(|seams| seams.translate = Rc::new(ArgsTranslate));
        let ring = Rc::new(FakeCountdownView::with_rings(rings));
        let card_view = Rc::new(FakeCardView::default());
        let card = ClosedCard::new(page.ctx, card_view.clone());
        let countdown = CountdownUi::new(
            page.ctx,
            ring.clone(),
            page.answer.clone(),
            page.submit(),
            Rc::clone(&card),
        );
        Ui {
            page,
            ring,
            countdown,
            card_view,
            card,
        }
    }

    fn auto_submit(ui: &Ui, id: &str) {
        let carried = ui.countdown.carry_out(&Effect::AutoSubmit {
            task_id: id.to_owned(),
        });
        assert!(carried);
        ui.page.handles.settle();
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    fn prompts_body(prompt: &str) -> String {
        json!({
            "status": "success",
            "config": { "resubmit_prompt": prompt, "frontend_countdown": 90 },
            "meta": { "config_file": "/home/me/config.toml" },
        })
        .to_string()
    }

    #[test]
    fn a_draw_writes_the_number_the_offset_and_the_tooltip_of_the_ring() {
        in_owner(|| {
            let ui = ui(&["t1"]);
            ui.countdown.carry_out(&Effect::Draw {
                task_id: "t1".to_owned(),
                remaining: 45.0,
                offset: 12.5,
            });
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
            ui.countdown.carry_out(&Effect::Draw {
                task_id: "elsewhere".to_owned(),
                remaining: 5.0,
                offset: 1.0,
            });
            assert!(ui.ring.drawn.borrow().is_empty());
            assert!(ui.ring.titles_asked.borrow().is_empty());
        });
    }

    #[test]
    fn numbers_that_are_not_whole_are_written_as_javascript_writes_them() {
        in_owner(|| {
            let ui = ui(&["t1"]);
            for (remaining, offset) in [(0.0, 188.49555921538757), (f64::NAN, 1e21)] {
                ui.countdown.carry_out(&Effect::Draw {
                    task_id: "t1".to_owned(),
                    remaining,
                    offset,
                });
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
    fn an_extension_request_goes_out_as_the_old_page_sends_it() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.handles.http.answer(
                "/api/tasks/t1/extend",
                200,
                r#"{"success":true,"new_remaining_time":75,"new_auto_resubmit_timeout":135}"#,
            );
            assert!(ui.countdown.carry_out(&Effect::Extend {
                task_id: "t1".to_owned()
            }));
            ui.page.handles.settle();

            let requests = ui.page.handles.http.requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].method, Method::Post);
            assert_eq!(requests[0].header("content-type"), Some("application/json"));
            assert_eq!(requests[0].timeout_ms, None);
            assert!(matches!(
                &requests[0].body,
                aiia_ui_web::http::Body::Json(text)
                    if text == r#"{"seconds":60,"reason":"typing"}"#
            ));
            let sent = ui.page.board.inputs.borrow();
            assert_eq!(
                *sent,
                [Input::ExtendAnswered {
                    task_id: "t1".to_owned(),
                    ok: true,
                    body: Some(aiia_types::ExtendResult {
                        success: true,
                        new_remaining_time: Some(75),
                        new_auto_resubmit_timeout: Some(135),
                        ..aiia_types::ExtendResult::default()
                    }),
                }]
            );
        });
    }

    /// An answer to the extension request, and what the board must hear of it. The code is
    /// `None` when no JSON body is handed over, and the empty text for a body without a code.
    struct ExtendCase {
        answer: Result<(u16, &'static str), HttpError>,
        want_ok: bool,
        want_code: Option<&'static str>,
    }

    #[test]
    fn what_the_board_hears_of_each_kind_of_extension_answer() {
        let network = HttpError::Network {
            url: "/api/tasks/t1/extend".to_owned(),
            reason: "Failed to fetch".to_owned(),
        };
        let case = |answer, want_ok, want_code| ExtendCase {
            answer,
            want_ok,
            want_code,
        };
        let cases = [
            case(
                Ok((422, r#"{"code":"extends_limit_reached"}"#)),
                false,
                Some("extends_limit_reached"),
            ),
            case(Ok((500, "<html>")), false, None),
            case(Ok((200, "[1]")), true, Some("")),
            case(Ok((404, r#"{"error":"unknown"}"#)), false, Some("")),
            case(Err(network), false, None),
        ];
        for ExtendCase {
            answer,
            want_ok,
            want_code,
        } in cases
        {
            in_owner(|| {
                let ui = ui(&[]);
                match &answer {
                    Ok((status, body)) => {
                        ui.page
                            .handles
                            .http
                            .answer("/api/tasks/t1/extend", *status, body);
                    }
                    Err(error) => {
                        ui.page
                            .handles
                            .http
                            .fail("/api/tasks/t1/extend", error.clone());
                    }
                }
                ui.countdown.carry_out(&Effect::Extend {
                    task_id: "t1".to_owned(),
                });
                ui.page.handles.settle();
                let sent = ui.page.board.inputs.borrow();
                let Input::ExtendAnswered { ok, body, .. } = &sent[0] else {
                    panic!("an answer of the extension: {sent:?}");
                };
                assert_eq!(*ok, want_ok, "{answer:?}");
                match want_code {
                    None => assert_eq!(*body, None, "{answer:?}"),
                    Some(code) => {
                        let got = body.as_ref().and_then(|body| body.code.as_deref());
                        assert_eq!(got.unwrap_or(""), code, "{answer:?}");
                    }
                }
            });
        }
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
        });
    }

    #[test]
    fn an_empty_box_sends_the_resubmit_prompt_alone() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.ctx.active.set(Some(TaskId::from("t1")));
            ui.page.handles.http.answer(
                "/api/get-feedback-prompts",
                200,
                &prompts_body("keep going"),
            );
            ui.page
                .handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            auto_submit(&ui, "t1");

            let requests = ui.page.handles.http.requests();
            assert_eq!(requests.len(), 2);
            assert_eq!(requests[0].url, "/api/get-feedback-prompts");
            assert!(requests[0].no_store);
            assert_eq!(requests[0].timeout_ms, Some(10_000));
            assert_eq!(
                form_of(&requests[1]),
                [
                    pair("feedback_text", "keep going"),
                    pair("selected_options", "[]"),
                    pair("auto_resubmit", "1"),
                ]
            );
            assert_eq!(
                ui.page.ctx.prompts.get_untracked().resubmit_prompt,
                "keep going",
                "the prompts that were read are kept"
            );
            assert_eq!(*ui.ring.config_paths.borrow(), ["/home/me/config.toml"]);
        });
    }

    #[test]
    fn an_empty_box_without_a_prompt_sends_nothing() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.ctx.active.set(Some(TaskId::from("t1")));
            ui.page
                .handles
                .http
                .answer("/api/get-feedback-prompts", 200, &prompts_body(""));
            auto_submit(&ui, "t1");
            assert_eq!(ui.page.handles.http.count("/api/tasks/t1/submit"), 0);
            assert!(ui.page.said().is_empty());
        });
    }

    #[test]
    fn a_prompt_that_cannot_be_read_falls_back_to_the_prompts_the_page_has() {
        let failures: [Result<(u16, &str), HttpError>; 5] = [
            Ok((
                500,
                r#"{"status":"success","config":{"resubmit_prompt":"from 500"}}"#,
            )),
            Ok((200, "not json")),
            Ok((
                200,
                r#"{"status":"error","config":{"resubmit_prompt":"from an error"}}"#,
            )),
            Ok((200, r#"{"status":"success"}"#)),
            Err(HttpError::Network {
                url: "/api/get-feedback-prompts".to_owned(),
                reason: "Failed to fetch".to_owned(),
            }),
        ];
        for answer in failures {
            in_owner(|| {
                let ui = ui(&[]);
                ui.page.ctx.active.set(Some(TaskId::from("t1")));
                ui.page.ctx.prompts.set(aiia_types::page::FeedbackPrompts {
                    resubmit_prompt: "cached".to_owned(),
                    ..aiia_types::page::FeedbackPrompts::default()
                });
                match &answer {
                    Ok((status, body)) => {
                        ui.page
                            .handles
                            .http
                            .answer("/api/get-feedback-prompts", *status, body);
                    }
                    Err(error) => {
                        ui.page
                            .handles
                            .http
                            .fail("/api/get-feedback-prompts", error.clone());
                    }
                }
                ui.page
                    .handles
                    .http
                    .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
                auto_submit(&ui, "t1");
                let requests = ui.page.handles.http.requests();
                assert_eq!(
                    form_of(&requests[1])[0],
                    pair("feedback_text", "cached"),
                    "{answer:?}"
                );
                assert!(ui.ring.config_paths.borrow().is_empty());
            });
        }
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
                .images
                .by_task
                .borrow_mut()
                .insert(TaskId::from("t1"), vec![ImageItem::default()]);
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
    fn a_task_list_from_a_live_service_goes_to_the_card() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.card.render();
            assert!(ui.countdown.carry_out(&Effect::ServiceAnswered));
            assert!(ui.card.is_up(), "the grace is not over");
            ui.page.handles.clock.advance(5000.0);
            assert!(ui.countdown.carry_out(&Effect::ServiceAnswered));
            assert!(!ui.card.is_up());
            assert_eq!(ui.card_view.restored.borrow().len(), 1);
        });
    }

    #[test]
    fn the_effects_of_other_slices_are_left_to_the_driver() {
        in_owner(|| {
            let ui = ui(&[]);
            for effect in [
                Effect::RenderTabs,
                Effect::Reload,
                Effect::FetchTasks { ticket: 1 },
            ] {
                assert!(!ui.countdown.carry_out(&effect), "{effect:?}");
            }
        });
    }

    #[test]
    fn stopping_a_countdown_tells_the_board_and_the_block_is_the_boards_to_say() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.countdown.stop(&TaskId::from("t1"));
            assert_eq!(
                *ui.page.board.inputs.borrow(),
                [Input::ClearCountdown {
                    task_id: "t1".to_owned()
                }]
            );
            assert!(!ui.countdown.extend_blocked(&TaskId::from("t1")));
            ui.page
                .board
                .blocked
                .borrow_mut()
                .insert(TaskId::from("t1"));
            assert!(ui.countdown.extend_blocked(&TaskId::from("t1")));
        });
    }

    #[test]
    fn a_page_that_is_gone_is_not_touched_by_an_answer_that_comes_late() {
        in_owner(|| {
            let ui = ui(&[]);
            ui.page.handles.http.answer(
                "/api/tasks/t1/extend",
                200,
                r#"{"success":true,"new_remaining_time":75}"#,
            );
            ui.page.handles.http.hold("/api/tasks/t1/extend");
            let guard = ui.countdown.lifetime_guard();
            ui.countdown.carry_out(&Effect::Extend {
                task_id: "t1".to_owned(),
            });
            ui.page.handles.settle();
            drop(guard);
            ui.page.handles.http.release("/api/tasks/t1/extend");
            ui.page.handles.settle();
            assert!(ui.page.board.inputs.borrow().is_empty());
        });
    }
}
