//! The Submit button (F-021) and the answer that a countdown sends (F-012).
//!
//! The rules are in [`aiia_ui_core::submit`], which replays a recording of the old page. This file
//! carries them out: it reads the answer box and the option boxes, waits for the images, sends the
//! form and shows what the rules say. Two entries share the request code. [`Submit::press`] is the
//! button (`submitFeedback`, `app.js:1787`). [`Submit::submit_task_feedback`] is the answer of a
//! countdown (`submitTaskFeedback`, `multi_task.js:3703`).
//!
//! What the answer box and the button look like is behind [`AnswerView`], so the host tests run
//! the same flows against a record of the calls.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use aiia_ui_core::board::Input;
use aiia_ui_core::countdown::{Answer, OptionBox};
use aiia_ui_core::js;
use aiia_ui_core::status::StatusKind;
use aiia_ui_core::submit::{
    ButtonOutcome, FetchFailure, FieldValue, REFRESH_AFTER_ANSWER_MS, Reply, SUBMIT_TIMEOUT_MS,
    Said, TaskOutcome, answer_fields, answered_on_screen, button_outcome, classify_fetch_error,
    is_empty_answer, keys, next_open_task_id, submit_url, target_still_current, task_failure_said,
    task_outcome, task_submit_url,
};
use aiia_ui_web::dom;
use aiia_ui_web::els::Els;
use aiia_ui_web::events::Listener;
use aiia_ui_web::http::{Body, FilePart, FormPart, HttpError, HttpRequest};
use aiia_ui_web::spawn::{LocalTask, Spawner};
use aiia_ui_web::timers::{Scheduler, TimerToken};
use leptos::prelude::{GetUntracked, UpdateValue};
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlInputElement, Node};

use crate::app_ctx::AppCtx;
use crate::closed_card::{self, ClosedCard, WebCardView};
use crate::countdown_ui::{CountdownUi, WebCountdownView};
use crate::seams::Translate;
use crate::shortcuts_ui::{self, ShortcutsUi, WebKeysView};
use crate::state::{ConnState, TaskId};

/// The check boxes of the answer. The settings panel has check boxes too, which is why the old
/// page asks the container and not the document.
const CHECKBOXES: &str = "input[type=\"checkbox\"]";

/// The attribute with which the options box says which task it was drawn for
/// (`container.dataset.renderedTaskId`).
const RENDERED_TASK_ATTR: &str = "data-rendered-task-id";

/// The attribute of a check box that holds the mark of the AI's pre-selection
/// (`box.dataset.recommended`).
const RECOMMENDED_ATTR: &str = "data-recommended";

/// Start a task the way a call of an `async function` of the old page starts: the part up to the
/// first wait runs now. A handler that sets a mark in that part, such as the disabled Submit
/// button, is then in front of the next handler of the same event.
///
/// A task that has to wait is handed to the spawner, which polls it again.
pub(crate) fn start_now(spawner: &dyn Spawner, mut task: LocalTask) {
    let mut context = Context::from_waker(Waker::noop());
    if task.as_mut().poll(&mut context) == Poll::Pending {
        spawner.spawn(task);
    }
}

/// Set when the page is torn down. A request that answers after that must not touch the context.
#[derive(Debug, Clone, Default)]
pub struct Lifetime(Rc<Cell<bool>>);

impl Lifetime {
    pub fn ended(&self) -> bool {
        self.0.get()
    }

    /// The guard that the context keeps. It ends the lifetime when the page drops it.
    pub fn guard(&self) -> EndGuard {
        EndGuard(Rc::clone(&self.0))
    }
}

pub struct EndGuard(Rc<Cell<bool>>);

impl Drop for EndGuard {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

/// Timers that run once and that nobody waits for. A token cancels its timer when it drops, so the
/// list keeps each until it has fired. A token that has fired is dropped when the next timer is
/// set, never from inside its own callback.
#[derive(Default)]
pub(crate) struct OneShots {
    pending: RefCell<Vec<(Rc<Cell<bool>>, TimerToken)>>,
}

impl OneShots {
    pub fn after(&self, scheduler: &dyn Scheduler, ms: u32, task: impl FnOnce() + 'static) {
        let fired = Rc::new(Cell::new(false));
        let mark = Rc::clone(&fired);
        let token = scheduler.after(
            ms,
            Box::new(move || {
                task();
                mark.set(true);
            }),
        );
        let mut pending = self.pending.borrow_mut();
        pending.retain(|(done, _)| !done.get());
        pending.push((fired, token));
    }
}

/// What a failed request is to the rules of the old page: `fetch` rejects with a `TypeError`, an
/// aborted wait with a `TimeoutError`, and a body that is not JSON with a `SyntaxError`.
pub(crate) fn failure_of(error: &HttpError) -> FetchFailure {
    match error {
        HttpError::Timeout { .. } => FetchFailure::timeout(error.to_string()),
        HttpError::Network { reason, .. }
        | HttpError::Body { reason, .. }
        | HttpError::Build(reason) => FetchFailure::type_error(reason.clone()),
        HttpError::Json(reason) => FetchFailure::syntax_error(reason.clone()),
    }
}

/// The text of something that the status line says.
pub(crate) fn said_text(translate: &dyn Translate, said: &Said) -> String {
    match said {
        Said::Key(key) => translate.t(key, None),
        Said::Text(text) => text.clone(),
    }
}

/// The form of an answer. `files` keeps the place of each image, and an image without a file leaves
/// a gap in the numbering.
pub(crate) fn answer_form(
    text: &str,
    options: &[String],
    only_prompt: bool,
    files: &[Option<FilePart>],
) -> Vec<FormPart> {
    let has_file: Vec<bool> = files.iter().map(Option::is_some).collect();
    answer_fields(text, options, only_prompt, &has_file)
        .into_iter()
        .filter_map(|field| match field.value {
            FieldValue::Text(value) => Some(FormPart::text(field.name, value)),
            FieldValue::Image(index) => files
                .get(index)
                .cloned()
                .flatten()
                .map(|file| FormPart::file(field.name, file)),
        })
        .collect()
}

/// The option boxes of the answer, as they are drawn now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawn {
    /// The task that the boxes were drawn for, when the container says so.
    pub rendered_for: Option<String>,
    /// Every check box of the container, in order. `label` is its value.
    pub boxes: Vec<OptionBox>,
}

impl Drawn {
    /// The values of the boxes that are ticked. A box with an empty value is not an option.
    fn ticked(&self) -> Vec<String> {
        self.boxes
            .iter()
            .filter(|option| option.checked && !option.label.is_empty())
            .map(|option| option.label.clone())
            .collect()
    }
}

/// What the Submit button reads from the page and writes to it.
pub trait AnswerView {
    /// The value of the answer box, or none when the page has no such box.
    fn text(&self) -> Option<String>;
    /// The option boxes, or none when the page has no options container.
    fn options(&self) -> Option<Drawn>;
    /// The button is disabled: an answer is on its way.
    fn busy(&self) -> bool;
    /// Note what the button holds, once. `SUBMIT_BTN_ORIGINAL_HTML` of the old page.
    fn remember_button(&self);
    /// Disable the button and write `text` into it.
    fn show_sending(&self, text: &str);
    /// Enable the button, write back what [`AnswerView::remember_button`] noted and translate it.
    fn restore_button(&self);
    /// Empty the answer box. Gives `false` when the page has none.
    fn clear_text(&self) -> bool;
    /// Untick every check box of the options container.
    fn untick_options(&self);
}

/// The Submit button and the answer of a countdown.
pub struct Submit {
    ctx: AppCtx,
    view: Rc<dyn AnswerView>,
    life: Lifetime,
    later: OneShots,
}

impl Submit {
    pub fn new(ctx: AppCtx, view: Rc<dyn AnswerView>) -> Rc<Self> {
        Rc::new(Self {
            ctx,
            view,
            life: Lifetime::default(),
            later: OneShots::default(),
        })
    }

    /// The guard that tells the answers that are still on their way that the page is gone.
    pub fn lifetime_guard(&self) -> EndGuard {
        self.life.guard()
    }

    /// The button, or a key that stands for it. The old function runs up to its first wait at once,
    /// and the busy mark is set there, so a second press in the same event finds the button busy.
    pub fn press(self: &Rc<Self>) {
        let me = Rc::clone(self);
        start_now(
            &*self.ctx.spawner(),
            Box::pin(async move { me.submit_feedback().await }),
        );
    }

    /// `submitFeedback`.
    pub async fn submit_feedback(&self) {
        if self.view.busy() {
            return;
        }
        self.view.remember_button();
        let Some(raw) = self.view.text() else {
            return;
        };
        let seams = self.ctx.seams();
        let text = js::trim(&raw).to_owned();
        let ticked = self
            .view
            .options()
            .map(|drawn| drawn.ticked())
            .unwrap_or_default();
        if is_empty_answer(&text, ticked.len(), seams.images.count()) {
            seams.status.status(
                &seams.translate.t(keys::SUBMIT_EMPTY, None),
                StatusKind::Error,
            );
            return;
        }
        seams.status.hide_inline();
        self.send_from_button(&text, &ticked).await;
        if !self.life.ended() {
            self.view.restore_button();
        }
    }

    /// The part of `submitFeedback` between the disabled button and the `finally` that enables it.
    async fn send_from_button(&self, text: &str, ticked: &[String]) {
        let seams = self.ctx.seams();
        self.view
            .show_sending(&seams.translate.t(keys::SUBMITTING, None));
        // Fixed at the click, before the wait for the images lets the reviewer switch tasks.
        let target = self.ctx.active.get_untracked();
        let files = seams.answer_images.composer_files().await;
        if self.life.ended() {
            return;
        }
        let sent = files.iter().filter(|file| file.is_some()).count();
        if is_empty_answer(text, ticked.len(), sent) {
            seams.status.status(
                &seams.translate.t(keys::SUBMIT_EMPTY, None),
                StatusKind::Error,
            );
            return;
        }
        let request = HttpRequest::post(submit_url(target.as_ref().map(TaskId::as_str)))
            .with_body(Body::Multipart(answer_form(text, ticked, false, &files)))
            .with_timeout(SUBMIT_TIMEOUT_MS);
        let response = self.ctx.http().send(request).await;
        if self.life.ended() {
            return;
        }
        match response {
            Err(error) => {
                let key = classify_fetch_error(Some(&failure_of(&error)));
                seams
                    .status
                    .status(&seams.translate.t(key, None), StatusKind::Error);
            }
            Ok(response) => {
                let reply = Reply::from_text(response.status, &response.body);
                self.after_button_reply(&reply, target).await;
            }
        }
    }

    async fn after_button_reply(&self, reply: &Reply, target: Option<TaskId>) {
        let seams = self.ctx.seams();
        match button_outcome(reply) {
            ButtonOutcome::Sent { message } => {
                seams.status.status(&message, StatusKind::Success);
                let active = self.ctx.active.get_untracked();
                if target_still_current(
                    target.as_ref().map(TaskId::as_str),
                    active.as_ref().map(TaskId::as_str),
                ) {
                    if self.view.clear_text() {
                        seams.char_counter.refresh();
                    }
                    self.view.untick_options();
                    seams.images.clear();
                }
                if let Some(id) = target.filter(|id| !id.as_str().is_empty()) {
                    self.forget_submitted(&id);
                }
                seams.task_list.refresh().await;
            }
            ButtonOutcome::Refused { said, refresh } => {
                seams
                    .status
                    .status(&said_text(&*seams.translate, &said), StatusKind::Error);
                if refresh {
                    seams.task_list.refresh().await;
                }
            }
            ButtonOutcome::Failed { key } => {
                seams
                    .status
                    .status(&seams.translate.t(key, None), StatusKind::Error);
            }
        }
    }

    /// `clearSubmittedTaskLocalState`: the saved text, ticks and images of a task that was
    /// answered. What the page keeps for its countdown stays.
    fn forget_submitted(&self, id: &TaskId) {
        self.ctx.per_task.update_value(|records| {
            if let Some(record) = records.get_mut(id) {
                record.text = None;
                record.options_state = None;
                record.images.clear();
            }
        });
    }

    /// `submitTaskFeedback`: answer a task from its countdown. `files` are the images that have a
    /// file, in order.
    pub async fn submit_task_feedback(
        &self,
        task_id: &TaskId,
        answer: &Answer,
        files: Vec<FilePart>,
    ) {
        let seams = self.ctx.seams();
        let active = self.ctx.active.get_untracked();
        let on_screen = answered_on_screen(active.as_ref().map(TaskId::as_str), task_id.as_str());
        let files: Vec<Option<FilePart>> = files.into_iter().map(Some).collect();
        let request = HttpRequest::post(task_submit_url(task_id.as_str()))
            .with_body(Body::Multipart(answer_form(
                &answer.text,
                &answer.options,
                answer.only_prompt,
                &files,
            )))
            .with_timeout(SUBMIT_TIMEOUT_MS);
        let response = self.ctx.http().send(request).await;
        if self.life.ended() {
            return;
        }
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                self.task_failed(on_screen, &failure_of(&error));
                return;
            }
        };
        let reply = Reply::from_text(response.status, &response.body);
        match task_outcome(&reply, on_screen, answer.only_prompt) {
            Err(failure) => self.task_failed(on_screen, &failure),
            Ok(TaskOutcome::Accepted) => self.task_accepted(task_id, on_screen),
            Ok(TaskOutcome::AnsweredElsewhere) => {
                if !self.stream_connected() {
                    self.read_list_soon(None);
                }
            }
            Ok(TaskOutcome::Refused { said, refresh }) => {
                seams
                    .status
                    .status(&said_text(&*seams.translate, &said), StatusKind::Error);
                if refresh {
                    // Not waited for: what this submit says must not hang on a list read that
                    // stalls, and a list read that fails adds no second message to this one.
                    self.ctx.spawner().spawn(seams.task_list.refresh());
                }
            }
            Ok(TaskOutcome::NotAnsweredInBackground { .. }) => {}
        }
    }

    fn task_failed(&self, on_screen: bool, failure: &FetchFailure) {
        if let Some(said) = task_failure_said(on_screen, failure) {
            let seams = self.ctx.seams();
            seams
                .status
                .status(&said_text(&*seams.translate, &said), StatusKind::Error);
        }
    }

    fn stream_connected(&self) -> bool {
        self.ctx.conn.get_untracked() == ConnState::Connected
    }

    /// What the page does once the server has taken the answer of a task.
    fn task_accepted(&self, task_id: &TaskId, on_screen: bool) {
        let seams = self.ctx.seams();
        if on_screen {
            seams.task_switcher.request_input_focus();
        }
        seams.board.send(Input::ClearCountdown {
            task_id: task_id.to_string(),
        });
        self.forget_submitted(task_id);
        if self.ctx.active.get_untracked().as_ref() == Some(task_id) {
            self.view.clear_text();
            if seams.images.count() > 0 {
                seams.images.clear();
            }
        }
        if !self.stream_connected() {
            self.read_list_soon(on_screen.then(|| task_id.clone()));
        }
    }

    /// Read the task list 200 ms from now. When `answered` is given and a task is still open, show
    /// the first one that is not `answered`.
    fn read_list_soon(&self, answered: Option<TaskId>) {
        let ctx = self.ctx;
        let life = self.life.clone();
        self.later
            .after(&*ctx.scheduler(), REFRESH_AFTER_ANSWER_MS, move || {
                if life.ended() {
                    return;
                }
                ctx.spawner().spawn(Box::pin(async move {
                    let seams = ctx.seams();
                    seams.task_list.refresh().await;
                    if life.ended() {
                        return;
                    }
                    let Some(answered) = answered else {
                        return;
                    };
                    let tasks = ctx.tasks.get_untracked();
                    let next = next_open_task_id(
                        tasks
                            .iter()
                            .map(|task| (task.task_id.as_str(), task.status.as_str())),
                        answered.as_str(),
                    );
                    if let Some(next) = next {
                        seams.task_switcher.switch_to(&TaskId::from(next));
                    }
                }));
            });
    }
}

/// The page: the elements that the Submit button reads and writes.
pub struct WebAnswerView {
    ctx: AppCtx,
    els: Rc<Els>,
    /// The children that the button had when it was first used. The old page keeps its
    /// `innerHTML`.
    original: RefCell<Option<Vec<Node>>>,
}

impl WebAnswerView {
    pub fn new(ctx: AppCtx) -> Self {
        Self {
            ctx,
            els: ctx.els(),
            original: RefCell::new(None),
        }
    }
}

impl AnswerView for WebAnswerView {
    fn text(&self) -> Option<String> {
        Some(self.els.feedback_text.value())
    }

    fn options(&self) -> Option<Drawn> {
        let container: &Element = &self.els.options_container;
        let boxes = dom::query_all_in(container, CHECKBOXES)
            .iter()
            .filter_map(|element| element.dyn_ref::<HtmlInputElement>())
            .map(|input| OptionBox {
                label: input.value(),
                checked: input.checked(),
                recommended: dom::attr(input, RECOMMENDED_ATTR).as_deref() == Some("true"),
            })
            .collect();
        Some(Drawn {
            rendered_for: dom::attr(container, RENDERED_TASK_ATTR),
            boxes,
        })
    }

    fn busy(&self) -> bool {
        self.els.submit_btn.disabled()
    }

    fn remember_button(&self) {
        if self.original.borrow().is_some() {
            return;
        }
        let children = self.els.submit_btn.child_nodes();
        let copies = (0..children.length())
            .filter_map(|index| children.item(index))
            .filter_map(|node| node.clone_node_with_deep(true).ok())
            .collect();
        *self.original.borrow_mut() = Some(copies);
    }

    fn show_sending(&self, text: &str) {
        self.els.submit_btn.set_disabled(true);
        dom::set_text(&self.els.submit_btn, text);
    }

    fn restore_button(&self) {
        let button = &self.els.submit_btn;
        button.set_disabled(false);
        let original = self.original.borrow();
        let Some(original) = original.as_ref() else {
            return;
        };
        dom::clear(button);
        for node in original {
            if let Ok(copy) = node.clone_node_with_deep(true) {
                // A copy that cannot be appended leaves the button without that part. Nothing in
                // the page can repair it, and the next press starts from the same copies.
                let _ = button.append_child(&copy);
            }
        }
        let translate = self.ctx.seams().translate;
        translate_inside(button, &|key| translate.t(key, None));
    }

    fn clear_text(&self) -> bool {
        self.els.feedback_text.set_value("");
        true
    }

    fn untick_options(&self) {
        let container: &Element = &self.els.options_container;
        for element in dom::query_all_in(container, CHECKBOXES) {
            if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
                input.set_checked(false);
            }
        }
    }
}

/// `AIIA_I18N.translateDOM(root)`: the elements below `root` that carry a `data-i18n*` key. The
/// root itself is not translated, as in the old script.
fn translate_inside(root: &Element, translate: &dyn Fn(&str) -> String) {
    crate::i18n::translate_page(&Inside(root.clone()), translate);
}

/// The part of the page below one element, for the translation pass.
struct Inside(Element);

impl crate::i18n::LangPage for Inside {
    fn nodes(&self, selector: &str) -> Vec<Rc<dyn crate::i18n::I18nNode>> {
        dom::query_all_in(&self.0, selector)
            .into_iter()
            .map(|element| Rc::new(Leaf(element)) as Rc<dyn crate::i18n::I18nNode>)
            .collect()
    }

    fn write_html(&self, _lang: &str, _dir: &str) {}

    fn announce(&self, _lang: aiia_ui_core::lang::Lang) {}

    fn query_lang(&self) -> Option<String> {
        None
    }

    fn global_lang(&self) -> Option<String> {
        None
    }

    fn navigator_lang(&self) -> Option<String> {
        None
    }
}

struct Leaf(Element);

impl crate::i18n::I18nNode for Leaf {
    fn attr(&self, name: &str) -> Option<String> {
        dom::attr(&self.0, name)
    }

    fn set_text(&self, text: &str) {
        dom::set_text(&self.0, text);
    }

    fn set_html(&self, html: &str) {
        dom::set_html(&self.0, &dom::TrustedHtml::new(html));
    }

    fn set_property(&self, name: &str, value: &str) {
        dom::set_property(&self.0, name, value);
    }

    fn set_attribute(&self, name: &str, value: &str) {
        dom::set_attr(&self.0, name, value);
    }
}

/// The start-up of the slice: the Submit button, the countdown, the Close button with its card, and
/// the keys. Each part that other slices call is put into its seam.
///
/// The guards of the parts come first in the list that the context keeps, so that a request that
/// is still on its way finds its part ended when the listeners go.
pub fn init(ctx: &AppCtx) {
    let answer = Rc::new(WebAnswerView::new(*ctx));
    let submit = Submit::new(*ctx, Rc::clone(&answer) as Rc<dyn AnswerView>);
    let card = ClosedCard::new(*ctx, Rc::new(WebCardView::new(ctx)));
    let countdown = CountdownUi::new(
        *ctx,
        Rc::new(WebCountdownView::new(ctx)),
        answer,
        Rc::clone(&submit),
        Rc::clone(&card),
    );
    let keys = ShortcutsUi::new(*ctx, Rc::new(WebKeysView::new(ctx)), Rc::clone(&submit));

    ctx.keep(submit.lifetime_guard());
    ctx.keep(card.lifetime_guard());
    ctx.keep(countdown.lifetime_guard());
    bind_button(ctx, &submit);
    closed_card::bind_button(ctx, &card);
    shortcuts_ui::bind(ctx, &keys);
    keys.show_initial_state();

    ctx.update_seams(|seams| {
        seams.countdown = countdown;
        seams.closed_card = card;
        seams.shortcuts = keys;
    });
}

/// Bind the click of the Submit button. The old page wired it once, with a flag on the element.
pub(crate) fn bind_button(ctx: &AppCtx, submit: &Rc<Submit>) {
    let submit = Rc::clone(submit);
    let button = ctx.els().submit_btn.clone();
    match Listener::add(&button, "click", move |_: Event| submit.press()) {
        Ok(listener) => ctx.keep(listener),
        Err(error) => web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(&format!(
            "Cannot bind the Submit button: {error}"
        ))),
    }
}

pub mod doubles {
    //! A record of what the Submit button was asked, and a whole page of records, for host tests.

    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use aiia_ui_web::http::{Body, FormPart, HttpRequest};
    use leptos::reactive::owner::Owner;

    use super::{AnswerView, Drawn, Submit};
    use crate::app_ctx::{AppCtx, Handles};
    use crate::seams::doubles::{
        EchoTranslate, FakeAnswerImages, FakeClosedCard, FakeImages, RecordingAnimations,
        RecordingBoard, RecordingCharCounter, RecordingPages, RecordingStatus, RecordingTaskList,
        RecordingTaskSwitcher,
    };

    /// A page whose seams are records that a test can read. Make it inside [`in_owner`].
    pub struct Page {
        pub ctx: AppCtx,
        pub handles: Handles,
        pub translate: Rc<EchoTranslate>,
        pub status: Rc<RecordingStatus>,
        pub images: Rc<FakeImages>,
        pub answer_images: Rc<FakeAnswerImages>,
        pub counter: Rc<RecordingCharCounter>,
        pub list: Rc<RecordingTaskList>,
        pub switcher: Rc<RecordingTaskSwitcher>,
        pub board: Rc<RecordingBoard>,
        pub pages: Rc<RecordingPages>,
        pub animations: Rc<RecordingAnimations>,
        pub closed_card: Rc<FakeClosedCard>,
        pub answer: Rc<FakeAnswerView>,
    }

    impl Page {
        pub fn new() -> Self {
            let (ctx, handles) = AppCtx::for_tests();
            let page = Self {
                ctx,
                handles,
                translate: Rc::default(),
                status: Rc::default(),
                images: Rc::default(),
                answer_images: Rc::default(),
                counter: Rc::default(),
                list: Rc::default(),
                switcher: Rc::default(),
                board: Rc::default(),
                pages: Rc::default(),
                animations: Rc::default(),
                closed_card: Rc::default(),
                answer: Rc::new(FakeAnswerView::with_text("")),
            };
            ctx.update_seams(|seams| {
                seams.translate = page.translate.clone();
                seams.status = page.status.clone();
                seams.images = page.images.clone();
                seams.answer_images = page.answer_images.clone();
                seams.char_counter = page.counter.clone();
                seams.task_list = page.list.clone();
                seams.task_switcher = page.switcher.clone();
                seams.board = page.board.clone();
                seams.pages = page.pages.clone();
                seams.animations = page.animations.clone();
                seams.closed_card = page.closed_card.clone();
            });
            page
        }

        pub fn submit(&self) -> Rc<Submit> {
            Submit::new(self.ctx, self.answer.clone())
        }

        /// The messages of the status line as `text (kind)`.
        pub fn said(&self) -> Vec<String> {
            self.status
                .messages
                .borrow()
                .iter()
                .map(|(text, kind)| format!("{text} ({})", kind.as_str()))
                .collect()
        }
    }

    impl Default for Page {
        fn default() -> Self {
            Self::new()
        }
    }

    /// Run `work` inside an owner, as the reactive state of a context needs, and free it after.
    pub fn in_owner<R>(work: impl FnOnce() -> R) -> R {
        let owner = Owner::new();
        let result = owner.with(work);
        owner.cleanup();
        result
    }

    /// The fields of a multipart request as `name` and value, where a file shows as `file:name`.
    pub fn form_of(request: &HttpRequest) -> Vec<(String, String)> {
        match &request.body {
            Body::Multipart(parts) => parts
                .iter()
                .map(|part| match part {
                    FormPart::Text { name, value } => (name.clone(), value.clone()),
                    FormPart::File { name, file } => {
                        (name.clone(), format!("file:{}", file.name()))
                    }
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    #[derive(Debug, Default)]
    pub struct FakeAnswerView {
        /// The answer box, or none when the page has none.
        pub text: RefCell<Option<String>>,
        /// The option boxes, or none when the page has no container.
        pub drawn: RefCell<Option<Drawn>>,
        pub disabled: Cell<bool>,
        /// What the button held while the answer was on its way.
        pub sending: RefCell<Option<String>>,
        pub remembered: Cell<u32>,
        pub restored: Cell<u32>,
        pub cleared: Cell<u32>,
        pub unticked: Cell<u32>,
    }

    impl FakeAnswerView {
        pub fn with_text(text: &str) -> Self {
            Self {
                text: RefCell::new(Some(text.to_owned())),
                ..Self::default()
            }
        }
    }

    impl AnswerView for FakeAnswerView {
        fn text(&self) -> Option<String> {
            self.text.borrow().clone()
        }

        fn options(&self) -> Option<Drawn> {
            self.drawn.borrow().clone()
        }

        fn busy(&self) -> bool {
            self.disabled.get()
        }

        fn remember_button(&self) {
            self.remembered.set(self.remembered.get() + 1);
        }

        fn show_sending(&self, text: &str) {
            self.disabled.set(true);
            *self.sending.borrow_mut() = Some(text.to_owned());
        }

        fn restore_button(&self) {
            self.disabled.set(false);
            self.restored.set(self.restored.get() + 1);
        }

        fn clear_text(&self) -> bool {
            let mut text = self.text.borrow_mut();
            let present = text.is_some();
            if present {
                *text = Some(String::new());
                self.cleared.set(self.cleared.get() + 1);
            }
            present
        }

        fn untick_options(&self) {
            self.unticked.set(self.unticked.get() + 1);
            if let Some(drawn) = self.drawn.borrow_mut().as_mut() {
                for option in &mut drawn.boxes {
                    option.checked = false;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_web::http::{HttpError, Method};
    use aiia_ui_web::spawn::ManualSpawner;
    use leptos::prelude::Set;

    use super::doubles::{Page, form_of, in_owner};
    use super::*;
    use crate::state::{ImageItem, TaskLocal};

    fn ticked(label: &str) -> OptionBox {
        OptionBox {
            label: label.to_owned(),
            checked: true,
            recommended: false,
        }
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    fn typed(page: &Page, text: &str) {
        page.answer.text.replace(Some(text.to_owned()));
    }

    #[test]
    fn an_empty_answer_says_so_and_sends_nothing() {
        in_owner(|| {
            let page = Page::new();
            page.submit().press();
            page.handles.settle();
            assert_eq!(page.said(), ["status.submitEmpty (error)"]);
            assert!(page.handles.http.requests().is_empty());
            assert!(!page.answer.disabled.get(), "the button was never disabled");
            assert_eq!(page.status.hides.get(), 0);
        });
    }

    #[test]
    fn a_page_without_an_answer_box_does_nothing() {
        in_owner(|| {
            let page = Page::new();
            page.answer.text.replace(None);
            page.submit().press();
            page.handles.settle();
            assert!(page.said().is_empty());
            assert!(page.handles.http.requests().is_empty());
        });
    }

    #[test]
    fn the_answer_goes_to_the_task_on_screen_with_its_text_options_and_images() {
        in_owner(|| {
            let page = Page::new();
            typed(&page, "  looks good \n");
            page.answer.drawn.replace(Some(Drawn {
                rendered_for: None,
                boxes: vec![
                    ticked("Yes"),
                    OptionBox {
                        label: "No".to_owned(),
                        checked: false,
                        recommended: false,
                    },
                    ticked(""),
                ],
            }));
            page.answer_images.composer.borrow_mut().extend([
                Some(FilePart::Named("a.png".to_owned())),
                None,
                Some(FilePart::Named("c.png".to_owned())),
            ]);
            page.images
                .by_task
                .borrow_mut()
                .insert(TaskId::from("t1"), vec![ImageItem::default(); 3]);
            page.ctx.active.set(Some(TaskId::from("t1")));
            page.handles.http.answer(
                "/api/tasks/t1/submit",
                200,
                r#"{"success":true,"message":"Sent"}"#,
            );
            page.submit().press();
            page.handles.settle();

            let requests = page.handles.http.requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].method, Method::Post);
            assert_eq!(requests[0].timeout_ms, Some(30_000));
            assert_eq!(
                form_of(&requests[0]),
                [
                    pair("feedback_text", "looks good"),
                    pair("selected_options", r#"["Yes"]"#),
                    pair("image_0", "file:a.png"),
                    pair("image_2", "file:c.png"),
                ],
                "the text is trimmed and a gap in the images keeps its place"
            );
            assert_eq!(page.said(), ["Sent (success)"]);
            assert_eq!(page.status.hides.get(), 1);
            assert_eq!(
                page.answer.sending.borrow().as_deref(),
                Some("status.submitting")
            );
            assert_eq!(page.answer.restored.get(), 1);
            assert!(!page.answer.disabled.get());
            assert_eq!(page.list.calls.len(), 1);
        });
    }

    #[test]
    fn without_a_task_on_screen_the_answer_goes_to_the_general_route() {
        in_owner(|| {
            let page = Page::new();
            typed(&page, "hello");
            page.handles
                .http
                .answer("/api/submit", 200, r#"{"message":"ok"}"#);
            page.submit().press();
            page.handles.settle();
            let requests = page.handles.http.requests();
            assert_eq!(requests[0].url, "/api/submit");
            assert_eq!(
                form_of(&requests[0]),
                [
                    pair("feedback_text", "hello"),
                    pair("selected_options", "[]")
                ]
            );
        });
    }

    #[test]
    fn pictures_that_the_wait_dropped_do_not_make_an_answer() {
        in_owner(|| {
            let page = Page::new();
            typed(&page, "   ");
            page.images
                .by_task
                .borrow_mut()
                .insert(TaskId::from("t1"), vec![ImageItem::default()]);
            page.answer_images.composer.borrow_mut().push(None);
            page.submit().press();
            page.handles.settle();
            assert_eq!(page.said(), ["status.submitEmpty (error)"]);
            assert!(page.handles.http.requests().is_empty());
            assert!(!page.answer.disabled.get(), "the button is back");
        });
    }

    #[test]
    fn a_second_press_while_the_first_is_on_its_way_sends_nothing() {
        in_owner(|| {
            let page = Page::new();
            typed(&page, "hello");
            page.handles
                .http
                .answer("/api/submit", 200, r#"{"message":"ok"}"#);
            page.handles.http.hold("/api/submit");
            let submit = page.submit();
            submit.press();
            submit.press();
            page.handles.settle();
            assert_eq!(page.handles.http.count("/api/submit"), 1);
            assert!(page.answer.disabled.get(), "the answer is still on its way");

            page.handles.http.release("/api/submit");
            page.handles.settle();
            assert!(!page.answer.disabled.get());
            assert_eq!(page.answer.remembered.get(), 1, "the button is noted once");
        });
    }

    #[test]
    fn the_busy_mark_is_set_before_the_press_returns() {
        in_owner(|| {
            let page = Page::new();
            typed(&page, "hello");
            page.handles
                .http
                .answer("/api/submit", 200, r#"{"message":"ok"}"#);
            page.handles.http.hold("/api/submit");
            page.submit().press();
            assert!(
                page.answer.disabled.get(),
                "a second handler of the same key event must find the button busy"
            );
            assert_eq!(page.handles.http.count("/api/submit"), 1);
        });
    }

    #[test]
    fn a_request_that_fails_says_why_and_enables_the_button_again() {
        let network = |reason: &str| HttpError::Network {
            url: "/api/submit".to_owned(),
            reason: reason.to_owned(),
        };
        let timeout = HttpError::Timeout {
            url: "/api/submit".to_owned(),
            after_ms: 30_000,
        };
        let cases = [
            (network("Failed to fetch"), "status.networkOffline"),
            (network("Load failed"), "status.networkOffline"),
            (network("something else"), "status.uiRenderingError"),
            (timeout, "status.networkError"),
        ];
        for (error, key) in cases {
            in_owner(|| {
                let page = Page::new();
                typed(&page, "hello");
                page.handles.http.fail("/api/submit", error.clone());
                page.submit().press();
                page.handles.settle();
                assert_eq!(page.said(), [format!("{key} (error)")], "{error}");
                assert!(!page.answer.disabled.get());
                assert_eq!(page.answer.cleared.get(), 0, "the text is kept");
            });
        }
    }

    #[test]
    fn a_refused_answer_of_a_vanished_task_reads_the_list_again() {
        in_owner(|| {
            let page = Page::new();
            typed(&page, "hello");
            page.ctx.active.set(Some(TaskId::from("t1")));
            page.handles.http.answer(
                "/api/tasks/t1/submit",
                409,
                r#"{"message":"already answered"}"#,
            );
            page.submit().press();
            page.handles.settle();
            assert_eq!(page.said(), ["already answered (error)"]);
            assert_eq!(page.list.calls.len(), 1);
            assert_eq!(page.answer.cleared.get(), 0);
        });
    }

    #[test]
    fn the_saved_state_of_the_answered_task_goes_but_its_countdown_stays() {
        in_owner(|| {
            let page = Page::new();
            typed(&page, "hello");
            let id = TaskId::from("t1");
            page.ctx.active.set(Some(id.clone()));
            page.ctx.with_task_local(&id, |record| {
                *record = TaskLocal {
                    text: Some("saved".to_owned()),
                    options_state: Some(vec![true]),
                    images: vec![ImageItem::default()],
                    deadline: Some(5.0),
                    auto_submit_attempted: true,
                    extend_blocked: true,
                    ..TaskLocal::default()
                };
            });
            page.handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"message":"ok"}"#);
            page.submit().press();
            page.handles.settle();
            page.ctx.with_task_local(&id, |record| {
                assert_eq!(record.text, None);
                assert_eq!(record.options_state, None);
                assert!(record.images.is_empty());
                assert_eq!(record.deadline, Some(5.0));
                assert!(record.auto_submit_attempted);
                assert!(record.extend_blocked);
            });
        });
    }

    fn only_prompt(text: &str) -> Answer {
        Answer {
            text: text.to_owned(),
            options: Vec::new(),
            images: 0,
            only_prompt: true,
        }
    }

    #[test]
    fn an_answer_that_is_only_the_prompt_says_so_to_the_server() {
        in_owner(|| {
            let page = Page::new();
            page.handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            let submit = page.submit();
            let spawner = page.ctx.spawner();
            spawner.spawn(Box::pin(async move {
                submit
                    .submit_task_feedback(&TaskId::from("t1"), &only_prompt("continue"), Vec::new())
                    .await;
            }));
            page.handles.settle();
            let requests = page.handles.http.requests();
            assert_eq!(
                form_of(&requests[0]),
                [
                    pair("feedback_text", "continue"),
                    pair("selected_options", "[]"),
                    pair("auto_resubmit", "1"),
                ]
            );
            assert_eq!(requests[0].timeout_ms, Some(30_000));
        });
    }

    #[test]
    fn the_files_of_a_countdown_answer_are_numbered_without_gaps() {
        in_owner(|| {
            let page = Page::new();
            page.handles
                .http
                .answer("/api/tasks/t1/submit", 200, r#"{"success":true}"#);
            let submit = page.submit();
            let answer = Answer {
                text: "x".to_owned(),
                options: vec!["A".to_owned()],
                images: 2,
                only_prompt: false,
            };
            let files = vec![
                FilePart::Named("a.png".to_owned()),
                FilePart::Named("b.png".to_owned()),
            ];
            page.ctx.spawner().spawn(Box::pin(async move {
                submit
                    .submit_task_feedback(&TaskId::from("t1"), &answer, files)
                    .await;
            }));
            page.handles.settle();
            assert_eq!(
                form_of(&page.handles.http.requests()[0]),
                [
                    pair("feedback_text", "x"),
                    pair("selected_options", r#"["A"]"#),
                    pair("image_0", "file:a.png"),
                    pair("image_1", "file:b.png"),
                ]
            );
        });
    }

    #[test]
    fn a_background_task_that_fails_stays_silent() {
        in_owner(|| {
            let page = Page::new();
            page.ctx.active.set(Some(TaskId::from("other")));
            page.handles.http.fail(
                "/api/tasks/t1/submit",
                HttpError::Network {
                    url: "/api/tasks/t1/submit".to_owned(),
                    reason: "Failed to fetch".to_owned(),
                },
            );
            let submit = page.submit();
            page.ctx.spawner().spawn(Box::pin(async move {
                submit
                    .submit_task_feedback(&TaskId::from("t1"), &only_prompt("go"), Vec::new())
                    .await;
            }));
            page.handles.settle();
            assert!(page.said().is_empty());
        });
    }

    #[test]
    fn a_page_that_is_gone_is_not_touched_by_an_answer_that_comes_late() {
        in_owner(|| {
            let page = Page::new();
            typed(&page, "hello");
            page.handles
                .http
                .answer("/api/submit", 200, r#"{"message":"ok"}"#);
            page.handles.http.hold("/api/submit");
            let submit = page.submit();
            let guard = submit.lifetime_guard();
            submit.press();
            page.handles.settle();
            drop(guard);
            page.handles.http.release("/api/submit");
            page.handles.settle();
            assert!(page.said().is_empty());
            assert_eq!(page.answer.restored.get(), 0);
            assert_eq!(page.answer.cleared.get(), 0);
        });
    }

    #[test]
    fn start_now_runs_the_part_before_the_first_wait_and_hands_on_the_rest() {
        let spawner = ManualSpawner::new();
        let marks = Rc::new(RefCell::new(Vec::<&str>::new()));
        let gate = Rc::new(Cell::new(true));
        let seen = Rc::clone(&marks);
        let wait = Rc::clone(&gate);
        start_now(
            &spawner,
            Box::pin(async move {
                seen.borrow_mut().push("before");
                std::future::poll_fn(|_| {
                    if wait.get() {
                        Poll::Pending
                    } else {
                        Poll::Ready(())
                    }
                })
                .await;
                seen.borrow_mut().push("after");
            }),
        );
        assert_eq!(*marks.borrow(), ["before"]);
        assert_eq!(spawner.pending(), 1);
        gate.set(false);
        spawner.run_until_stalled();
        assert_eq!(*marks.borrow(), ["before", "after"]);

        let done = Rc::new(Cell::new(false));
        let flag = Rc::clone(&done);
        start_now(&spawner, Box::pin(async move { flag.set(true) }));
        assert!(done.get());
        assert_eq!(
            spawner.pending(),
            0,
            "a task that never waits is not handed on"
        );
    }

    #[test]
    fn a_one_shot_that_fired_is_dropped_when_the_next_is_set() {
        let scheduler = aiia_ui_web::timers::ManualScheduler::new();
        let later = OneShots::default();
        let hits = Rc::new(Cell::new(0));
        let first = Rc::clone(&hits);
        later.after(&scheduler, 10, move || first.set(first.get() + 1));
        scheduler.advance(10);
        assert_eq!(hits.get(), 1);
        let second = Rc::clone(&hits);
        later.after(&scheduler, 10, move || second.set(second.get() + 10));
        assert_eq!(
            later.pending.borrow().len(),
            1,
            "the fired timer was dropped"
        );
        scheduler.advance(10);
        assert_eq!(hits.get(), 11);
    }

    #[test]
    fn a_dropped_one_shot_never_fires() {
        let scheduler = aiia_ui_web::timers::ManualScheduler::new();
        let hits = Rc::new(Cell::new(0));
        {
            let later = OneShots::default();
            let mark = Rc::clone(&hits);
            later.after(&scheduler, 10, move || mark.set(1));
        }
        scheduler.advance(10);
        assert_eq!(hits.get(), 0);
    }

    #[test]
    fn the_form_keeps_the_place_of_each_image() {
        let files = [
            Some(FilePart::Named("a.png".to_owned())),
            None,
            Some(FilePart::Named("c.png".to_owned())),
        ];
        let form = answer_form("t", &[], false, &files);
        let names: Vec<String> = form
            .iter()
            .map(|part| match part {
                FormPart::Text { name, .. } | FormPart::File { name, .. } => name.clone(),
            })
            .collect();
        assert_eq!(
            names,
            ["feedback_text", "selected_options", "image_0", "image_2"]
        );
    }

    #[test]
    fn a_failure_is_told_by_the_kind_of_error() {
        let kind = |error: HttpError| classify_fetch_error(Some(&failure_of(&error)));
        assert_eq!(
            kind(HttpError::Json("Unexpected token".to_owned())),
            keys::SERVER_RESPONSE_INVALID
        );
        assert_eq!(
            kind(HttpError::Build("bad".to_owned())),
            keys::UI_RENDERING_ERROR
        );
        assert_eq!(
            kind(HttpError::Body {
                url: "/x".to_owned(),
                reason: "Failed to fetch".to_owned()
            }),
            keys::NETWORK_OFFLINE
        );
    }
}
