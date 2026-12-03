//! `switchTask`: what a click on a tab does, as far as time and the server are concerned.
//!
//! The rules of the lock that holds back the live updates are in `aiia_ui_core::switch_lock`. It
//! owns no timer and hands back what the page must do. This file does it: it starts and stops the
//! two timers of a switch, tells `window` that a switch began and ended, asks the server to make
//! the task the active one, and reads the task list once more when the server refused.
//!
//! The live updates own the lock that holds back the reads of the list. This file tells them
//! through the `Live` seam when a switch begins and when its lock opens.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use aiia_ui_core::js::{encode_uri_component, truthy};
use aiia_ui_core::live::ReadReason;
use aiia_ui_core::status::StatusKind;
use aiia_ui_core::switch_lock::{
    ACTIVATE_TIMEOUT_MS, Effect, MAX_LOCK_MS, MIN_LOCK_MS, RECOVER_READ_DELAY_MS, SwitchLock,
};
use aiia_ui_web::http::HttpRequest;
use leptos::prelude::*;
use serde_json::Value;

use crate::app_ctx::AppCtx;
use crate::one_shots::{OneShots, Shot};
use crate::state::TaskId;

/// How `console.error` prints what the server gave as the reason: a string as it is, nothing as
/// `undefined`.
fn console_text(reason: Option<&Value>) -> String {
    match reason {
        None => "undefined".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

/// What a switch does to the page outside the tab bar.
pub trait SwitchPage {
    /// `window.dispatchEvent(new CustomEvent(name, { detail: { taskId } }))`. The events go to
    /// `window`, so a listener on `document` sees nothing.
    fn announce(&self, name: &str, task_id: &str);
    /// `console.error`, for a refused or failed activation.
    fn log_error(&self, text: &str);
}

struct Inner {
    ctx: AppCtx,
    page: Rc<dyn SwitchPage>,
    lock: RefCell<SwitchLock>,
    shots: OneShots,
    /// The 15 s timer of each switch whose lock is still closed.
    caps: RefCell<HashMap<u64, Shot>>,
    /// The 200 ms timer. One timer serves all switches, as in the old page.
    minimum: Cell<Option<Shot>>,
}

#[derive(Clone)]
pub struct Switcher {
    inner: Rc<Inner>,
}

impl Switcher {
    pub fn new(ctx: &AppCtx, page: Rc<dyn SwitchPage>) -> Self {
        Self {
            inner: Rc::new(Inner {
                ctx: *ctx,
                page,
                lock: RefCell::new(SwitchLock::new()),
                shots: OneShots::new(ctx),
                caps: RefCell::new(HashMap::new()),
                minimum: Cell::new(None),
            }),
        }
    }

    /// `isManualSwitching`.
    pub fn is_switching(&self) -> bool {
        self.inner.lock.borrow().is_switching()
    }

    /// `switchTask(id)`. The live updates make the task the active one when they hear
    /// `Live::switch_began`: the board asks the `Tabs` seam to park and load the composer before
    /// the call returns, so this file does not. `show` then draws the tab bar for it, and gets the
    /// task that was active before.
    pub fn switch(&self, id: &TaskId, show: impl FnOnce(Option<&TaskId>)) {
        let inner = &self.inner;
        let seams = inner.ctx.seams();
        let (seq, effects) = inner.lock.borrow_mut().begin(id.as_str());
        // The lock closes, the cap starts and `taskSwitchStart` goes out. The switch itself
        // follows, and the 200 ms timer starts last, after the work, as in the old code.
        let split = effects
            .iter()
            .position(|effect| matches!(effect, Effect::ClearMinimum))
            .unwrap_or(effects.len());
        let (before, after) = effects.split_at(split);
        inner.apply(before);

        let previous = inner.ctx.active.get_untracked();
        seams.live.switch_began(id);
        show(previous.as_ref());

        let cached = inner.ctx.tasks.with_untracked(|tasks| {
            tasks
                .iter()
                .find(|task| task.task_id == id.as_str())
                .cloned()
        });
        if let Some(task) = cached.filter(|task| !task.prompt.is_empty()) {
            seams.hooks.each(|hooks| hooks.show_cached(&task));
        }
        seams.hooks.each(|hooks| hooks.show_remembered_options());

        inner.send_activation(seq, id);
        inner.load_details(id);
        inner.apply(after);
    }
}

impl Inner {
    fn apply(self: &Rc<Self>, effects: &[Effect]) {
        for effect in effects {
            match effect {
                Effect::SetCap { seq } => {
                    let seq = *seq;
                    let weak = Rc::downgrade(self);
                    let shot = self.shots.after(MAX_LOCK_MS, move || {
                        let Some(inner) = weak.upgrade() else {
                            return;
                        };
                        inner.caps.borrow_mut().remove(&seq);
                        let effects = inner.lock.borrow_mut().cap_reached(seq);
                        inner.apply(&effects);
                    });
                    self.caps.borrow_mut().insert(seq, shot);
                }
                Effect::ClearCap { seq } => {
                    let shot = self.caps.borrow_mut().remove(seq);
                    if let Some(shot) = shot {
                        self.shots.cancel(shot);
                    }
                }
                Effect::SetMinimum { seq } => {
                    let seq = *seq;
                    let weak = Rc::downgrade(self);
                    let shot = self.shots.after(MIN_LOCK_MS, move || {
                        let Some(inner) = weak.upgrade() else {
                            return;
                        };
                        let effects = inner.lock.borrow_mut().minimum_passed(seq);
                        inner.apply(&effects);
                    });
                    self.minimum.set(Some(shot));
                }
                Effect::ClearMinimum => {
                    if let Some(shot) = self.minimum.take() {
                        self.shots.cancel(shot);
                    }
                }
                Effect::Started { task_id } => self.page.announce("taskSwitchStart", task_id),
                Effect::Completed { task_id } => {
                    self.page.announce("taskSwitchComplete", task_id);
                    self.ctx.seams().live.switch_settled();
                }
                Effect::SwitchFailed => {
                    let seams = self.ctx.seams();
                    let message = seams.translate.t("status.switchFailed", None);
                    seams.status.status(&message, StatusKind::Error);
                }
                Effect::RecoverRead => {
                    let ctx = self.ctx;
                    self.shots.after(RECOVER_READ_DELAY_MS, move || {
                        ctx.seams().live.read(ReadReason::ActivateFailed);
                    });
                }
            }
        }
    }

    /// `POST /api/tasks/{id}/activate`. Only a JSON object with a true `success` counts as an
    /// answer of the server. The status of the response does not matter, as in the old page.
    fn send_activation(self: &Rc<Self>, seq: u64, id: &TaskId) {
        let request = HttpRequest::post(format!(
            "/api/tasks/{}/activate",
            encode_uri_component(id.as_str())
        ))
        .with_timeout(ACTIVATE_TIMEOUT_MS);
        let (inner, http, id) = (Rc::clone(self), self.ctx.http(), id.clone());
        self.ctx.spawner().spawn(Box::pin(async move {
            let ok = match http.send(request).await {
                Ok(response) => match response.json::<Value>() {
                    Ok(data) => {
                        let accepted = data.get("success").is_some_and(truthy);
                        if !accepted {
                            inner.page.log_error(&format!(
                                "Activate task failed: {}",
                                console_text(data.get("error"))
                            ));
                        }
                        accepted
                    }
                    Err(error) => {
                        inner
                            .page
                            .log_error(&format!("Activate task failed: {error}"));
                        false
                    }
                },
                Err(error) => {
                    inner
                        .page
                        .log_error(&format!("Activate task failed: {error}"));
                    false
                }
            };
            let active = inner.ctx.active.get_untracked();
            let effects = inner.lock.borrow_mut().activation_ended(
                seq,
                id.as_str(),
                ok,
                active.as_ref().map(TaskId::as_str),
            );
            inner.apply(&effects);
        }));
    }

    /// `loadTaskDetails(id)`: the prompt of the cache is on screen already, so a failure only
    /// leaves what the cache showed. The live updates run the request and tell the hooks.
    fn load_details(&self, id: &TaskId) {
        let load = self.ctx.seams().live.load_details(id);
        self.ctx.spawner().spawn(load);
    }
}

/// A page that records what a switch tells it, and a `Live` for the tests of the tabs.
pub mod doubles {
    use aiia_ui_core::live::ReadReason;
    use aiia_ui_core::task_diff::Countdown;

    use super::SwitchPage;
    use crate::app_ctx::AppCtx;
    use crate::composer_port::set_active_task;
    use crate::seams::doubles::{Calls, RecordingLive};
    use crate::seams::{Live, LocalFuture, SharedMode};
    use crate::state::TaskId;

    #[derive(Default)]
    pub struct RecordingPage {
        /// `name task_id`, one per event sent to `window`.
        pub events: Calls,
        pub errors: Calls,
    }

    impl SwitchPage for RecordingPage {
        fn announce(&self, name: &str, task_id: &str) {
            self.events.push(format!("{name} {task_id}"));
        }

        fn log_error(&self, text: &str) {
            self.errors.push(text);
        }
    }

    /// The recording double of S2, plus what the driver does when a switch begins: the board
    /// makes the task the active one, and the `Tabs` seam parks and loads the composer. The
    /// tests that run the real driver do not need this.
    pub struct SwitchingLive {
        ctx: AppCtx,
        pub recorded: RecordingLive,
    }

    impl SwitchingLive {
        pub fn new(ctx: &AppCtx) -> Self {
            Self {
                ctx: *ctx,
                recorded: RecordingLive::default(),
            }
        }
    }

    impl Live for SwitchingLive {
        fn refresh(&self) -> LocalFuture<()> {
            self.recorded.refresh()
        }

        fn read(&self, reason: ReadReason) {
            self.recorded.read(reason);
        }

        fn load_details(&self, id: &TaskId) -> LocalFuture<()> {
            self.recorded.load_details(id)
        }

        fn typed(&self) {
            self.recorded.typed();
        }

        fn switch_began(&self, id: &TaskId) {
            self.recorded.switch_began(id);
            set_active_task(&self.ctx, Some(id.clone()));
        }

        fn switch_settled(&self) {
            self.recorded.switch_settled();
        }

        fn clear_countdown(&self, id: &TaskId) {
            self.recorded.clear_countdown(id);
        }

        fn suppress_config_echo(&self, ms: Option<f64>) {
            self.recorded.suppress_config_echo(ms);
        }

        fn countdown(&self, id: &TaskId) -> Option<Countdown> {
            self.recorded.countdown(id)
        }

        fn is_switching(&self) -> bool {
            self.recorded.is_switching()
        }

        fn sse_connected(&self) -> bool {
            self.recorded.sse_connected()
        }

        fn shared_mode(&self) -> SharedMode {
            self.recorded.shared_mode()
        }

        fn refresh_page(&self) {
            self.recorded.refresh_page();
        }

        fn show_no_content_page(&self) {
            self.recorded.show_no_content_page();
        }

        fn fetch_prompts(&self) -> LocalFuture<()> {
            self.recorded.fetch_prompts()
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_types::TaskStatus;
    use leptos::reactive::owner::Owner;

    use super::doubles::{RecordingPage, SwitchingLive};
    use super::*;
    use crate::app_ctx::Handles;
    use crate::seams::BoardHooks;
    use crate::seams::doubles::{RecordingHooks, RecordingStatus};
    use crate::state::Task;

    struct Rig {
        ctx: AppCtx,
        handles: Handles,
        live: Rc<SwitchingLive>,
        hooks: Rc<RecordingHooks>,
        page: Rc<RecordingPage>,
        status: Rc<RecordingStatus>,
        switcher: Switcher,
    }

    fn with_rig(work: impl FnOnce(Rig)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let live = Rc::new(SwitchingLive::new(&ctx));
            let hooks = Rc::new(RecordingHooks::default());
            let page = Rc::new(RecordingPage::default());
            let status = Rc::new(RecordingStatus::default());
            ctx.update_seams(|seams| {
                seams.status = status.clone();
                seams.live = live.clone();
            });
            ctx.seams().hooks.add(hooks.clone());
            let switcher = Switcher::new(&ctx, page.clone());
            ctx.tasks
                .set(vec![task("a", ""), task("b", "the prompt of b")]);
            work(Rig {
                ctx,
                handles,
                live,
                hooks,
                page,
                status,
                switcher,
            });
        });
        owner.cleanup();
    }

    fn live_calls(rig: &Rig) -> Vec<String> {
        rig.live.recorded.calls.all()
    }

    fn task(id: &str, prompt: &str) -> Task {
        Task {
            task_id: id.to_owned(),
            status: TaskStatus::Pending,
            prompt: prompt.to_owned(),
            ..Task::default()
        }
    }

    fn click(rig: &Rig, id: &str) {
        rig.switcher.switch(&TaskId::from(id), |_| {});
    }

    #[test]
    fn a_switch_tells_window_when_it_begins_and_when_the_lock_opens() {
        with_rig(|rig| {
            rig.handles
                .http
                .answer("/api/tasks/b/activate", 200, r#"{"success":true}"#);
            click(&rig, "b");
            assert_eq!(rig.page.events.all(), ["taskSwitchStart b"]);
            assert!(rig.switcher.is_switching());
            rig.handles.settle();
            assert!(rig.switcher.is_switching(), "the 200 ms have not passed");
            rig.handles.advance(199);
            assert!(rig.switcher.is_switching());
            rig.handles.advance(1);
            assert!(!rig.switcher.is_switching());
            assert_eq!(
                rig.page.events.all(),
                ["taskSwitchStart b", "taskSwitchComplete b"]
            );
            assert!(live_calls(&rig).contains(&"switch_settled".to_owned()));
        });
    }

    #[test]
    fn the_lock_waits_for_the_server_even_after_the_200_ms() {
        with_rig(|rig| {
            rig.handles
                .http
                .answer("/api/tasks/b/activate", 200, r#"{"success":true}"#);
            rig.handles.http.hold("/api/tasks/b/activate");
            click(&rig, "b");
            rig.handles.advance(5000);
            assert!(rig.switcher.is_switching());
            rig.handles.http.release("/api/tasks/b/activate");
            rig.handles.settle();
            assert!(!rig.switcher.is_switching());
        });
    }

    #[test]
    fn the_cap_opens_the_lock_after_15_seconds_whatever_the_server_did() {
        with_rig(|rig| {
            rig.handles.http.hold("/api/tasks/b/activate");
            click(&rig, "b");
            rig.handles.advance(14_999);
            assert!(rig.switcher.is_switching());
            rig.handles.advance(1);
            assert!(!rig.switcher.is_switching());
            assert_eq!(rig.page.events.all().len(), 2);
        });
    }

    #[test]
    fn a_refused_activation_of_the_task_on_screen_says_so_and_reads_the_list_once() {
        with_rig(|rig| {
            rig.handles.http.answer(
                "/api/tasks/b/activate",
                500,
                r#"{"success":false,"error":"no"}"#,
            );
            click(&rig, "b");
            rig.handles.settle();
            assert_eq!(
                *rig.status.messages.borrow(),
                [("status.switchFailed".to_owned(), StatusKind::Error)]
            );
            let reads = |rig: &Rig| {
                live_calls(rig)
                    .iter()
                    .filter(|call| *call == "read ActivateFailed")
                    .count()
            };
            assert_eq!(reads(&rig), 0);
            rig.handles.advance(249);
            assert_eq!(reads(&rig), 0);
            rig.handles.advance(1);
            assert_eq!(reads(&rig), 1);
            assert_eq!(rig.page.errors.all(), ["Activate task failed: no"]);
        });
    }

    #[test]
    fn the_console_says_what_the_server_gave_as_the_reason_as_the_old_page_prints_it() {
        let cases = [
            (r#"{"success":false,"error":"no"}"#, "no"),
            (r#"{"success":false}"#, "undefined"),
            (r#"{"success":false,"error":null}"#, "null"),
            (r#"{"success":false,"error":7}"#, "7"),
        ];
        for (body, printed) in cases {
            with_rig(|rig| {
                rig.handles.http.answer("/api/tasks/b/activate", 400, body);
                click(&rig, "b");
                rig.handles.settle();
                assert_eq!(
                    rig.page.errors.all(),
                    [format!("Activate task failed: {printed}")],
                    "{body}"
                );
            });
        }
    }

    #[test]
    fn only_the_newest_of_two_quick_switches_opens_the_lock() {
        with_rig(|rig| {
            rig.handles
                .http
                .answer("/api/tasks/a/activate", 200, r#"{"success":true}"#);
            rig.handles
                .http
                .answer("/api/tasks/b/activate", 200, r#"{"success":true}"#);
            click(&rig, "a");
            rig.handles.advance(50);
            click(&rig, "b");
            rig.handles.settle();
            rig.handles.advance(150);
            assert!(
                rig.switcher.is_switching(),
                "the 200 ms of b have not passed"
            );
            rig.handles.advance(50);
            assert!(!rig.switcher.is_switching());
            assert_eq!(
                rig.page.events.all(),
                [
                    "taskSwitchStart a",
                    "taskSwitchStart b",
                    "taskSwitchComplete b"
                ]
            );
        });
    }

    #[test]
    fn a_switch_shows_the_cached_prompt_when_it_has_one_and_the_remembered_options_always() {
        with_rig(|rig| {
            click(&rig, "a");
            click(&rig, "b");
            assert_eq!(
                rig.hooks.calls.all(),
                [
                    "show_remembered_options",
                    "show_cached b",
                    "show_remembered_options",
                ],
                "task a has no prompt in the list, so only task b shows one"
            );
        });
    }

    /// Writes down which task was active when each display was asked for.
    struct Watch {
        ctx: AppCtx,
        seen: RefCell<Vec<String>>,
    }

    impl Watch {
        fn note(&self, what: &str) {
            let active = self.ctx.active.get_untracked().map(|id| id.to_string());
            self.seen
                .borrow_mut()
                .push(format!("{what} while {active:?} is active"));
        }
    }

    impl BoardHooks for Watch {
        fn show_cached(&self, task: &Task) {
            self.note(&format!("show_cached {}", task.task_id));
        }

        fn show_remembered_options(&self) {
            self.note("show_remembered_options");
        }
    }

    #[test]
    fn the_displays_come_after_the_live_updates_made_the_task_active() {
        with_rig(|rig| {
            let watch = Rc::new(Watch {
                ctx: rig.ctx,
                seen: RefCell::new(Vec::new()),
            });
            rig.ctx.seams().hooks.add(watch.clone());
            click(&rig, "b");
            assert_eq!(
                *watch.seen.borrow(),
                [
                    "show_cached b while Some(\"b\") is active",
                    "show_remembered_options while Some(\"b\") is active"
                ]
            );
        });
    }

    #[test]
    fn the_bar_is_drawn_after_the_live_updates_made_the_task_active_and_hears_which_task_it_left() {
        with_rig(|rig| {
            let mut seen = None;
            rig.switcher.switch(&TaskId::from("b"), |previous| {
                seen = Some(previous.cloned())
            });
            assert_eq!(seen, Some(None));
            assert_eq!(rig.ctx.active.get_untracked(), Some(TaskId::from("b")));
            let mut seen = None;
            rig.switcher.switch(&TaskId::from("a"), |previous| {
                seen = Some(previous.cloned())
            });
            assert_eq!(seen, Some(Some(TaskId::from("b"))));
            assert_eq!(rig.ctx.active.get_untracked(), Some(TaskId::from("a")));
        });
    }

    #[test]
    fn a_switch_sends_one_activation_and_asks_for_the_details_once() {
        with_rig(|rig| {
            rig.handles
                .http
                .answer("/api/tasks/b/activate", 200, r#"{"success":true}"#);
            click(&rig, "b");
            rig.handles.settle();
            assert_eq!(rig.handles.http.count("/api/tasks/b/activate"), 1);
            assert_eq!(
                live_calls(&rig)
                    .iter()
                    .filter(|call| call.starts_with("load_details"))
                    .collect::<Vec<_>>(),
                ["load_details b"]
            );
        });
    }

    #[test]
    fn the_answer_counts_by_the_success_field_of_the_body_and_not_by_the_status() {
        let cases = [
            (200, r#"{"success":true}"#, true),
            (500, r#"{"success":true}"#, true),
            (200, r#"{"success":1}"#, true),
            (200, r#"{"success":"yes"}"#, true),
            (200, r#"{"success":false,"error":"no"}"#, false),
            (200, r#"{"success":0}"#, false),
            (200, r#"{"success":""}"#, false),
            (200, r#"{"success":null}"#, false),
            (200, "{}", false),
            (200, "[]", false),
            (200, "null", false),
            (502, "<html>bad gateway</html>", false),
        ];
        for (status, body, accepted) in cases {
            with_rig(|rig| {
                rig.handles
                    .http
                    .answer("/api/tasks/b/activate", status, body);
                click(&rig, "b");
                rig.handles.settle();
                let refused = !rig.status.messages.borrow().is_empty();
                assert_eq!(!refused, accepted, "{status} {body}");
            });
        }
    }

    #[test]
    fn a_network_failure_counts_as_a_refusal() {
        with_rig(|rig| {
            rig.handles.http.fail(
                "/api/tasks/b/activate",
                aiia_ui_web::http::HttpError::Network {
                    url: "/api/tasks/b/activate".to_owned(),
                    reason: "offline".to_owned(),
                },
            );
            click(&rig, "b");
            rig.handles.settle();
            assert_eq!(rig.status.messages.borrow().len(), 1);
            assert_eq!(rig.page.errors.all().len(), 1);
        });
    }

    #[test]
    fn the_request_names_the_task_with_its_characters_escaped() {
        with_rig(|rig| {
            click(&rig, "a b/c");
            rig.handles.settle();
            let requests = rig.handles.http.requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].url, "/api/tasks/a%20b%2Fc/activate");
            assert_eq!(requests[0].timeout_ms, Some(ACTIVATE_TIMEOUT_MS));
        });
    }
}
