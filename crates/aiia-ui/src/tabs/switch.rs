//! `switchTask`: what a click on a tab does, as far as time and the server are concerned.
//!
//! The rules of the lock that holds back the live updates are in `aiia_ui_core::switch_lock`. It
//! owns no timer and hands back what the page must do. This file does it: it starts and stops the
//! two timers of a switch, tells `window` that a switch began and ended, asks the server to make
//! the task the active one, and reads the task list once more when the server refused.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use aiia_ui_core::js::{encode_uri_component, truthy};
use aiia_ui_core::status::StatusKind;
use aiia_ui_core::switch_lock::{
    ACTIVATE_TIMEOUT_MS, Effect, MAX_LOCK_MS, MIN_LOCK_MS, RECOVER_READ_DELAY_MS, SwitchLock,
};
use aiia_ui_web::http::HttpRequest;
use leptos::prelude::*;
use serde_json::Value;

use crate::app_ctx::AppCtx;
use crate::host::Host;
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
    host: Rc<dyn Host>,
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
    pub fn new(ctx: &AppCtx, host: Rc<dyn Host>, page: Rc<dyn SwitchPage>) -> Self {
        Self {
            inner: Rc::new(Inner {
                ctx: *ctx,
                host,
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

    /// `switchTask(id)`. The host makes the task the active one, as `Host::switch_began` says.
    /// `show` then draws the tab bar for it, and gets the task that was active before.
    pub fn switch(&self, id: &TaskId, show: impl FnOnce(Option<&TaskId>)) {
        let inner = &self.inner;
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
        inner.host.switch_began(id);
        show(previous.as_ref());

        let cached = inner.ctx.tasks.with_untracked(|tasks| {
            tasks
                .iter()
                .find(|task| task.task_id == id.as_str())
                .cloned()
        });
        if let Some(task) = cached.filter(|task| !task.prompt.is_empty()) {
            inner.host.show_cached(&task);
        }
        inner.host.show_remembered_options();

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
                    self.host.switch_settled();
                }
                Effect::SwitchFailed => {
                    let seams = self.ctx.seams();
                    let message = seams.translate.t("status.switchFailed", None);
                    seams.status.status(&message, StatusKind::Error);
                }
                Effect::RecoverRead => {
                    let host = Rc::clone(&self.host);
                    self.shots.after(RECOVER_READ_DELAY_MS, move || {
                        host.read_after_failed_switch()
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
    /// leaves what the cache showed.
    fn load_details(&self, id: &TaskId) {
        let load = self.ctx.seams().details.load(id);
        self.ctx.spawner().spawn(Box::pin(load));
    }
}

/// A page that records what a switch tells it.
pub mod doubles {
    use super::SwitchPage;
    use crate::seams::doubles::Calls;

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
}

#[cfg(test)]
mod tests {
    use aiia_types::TaskStatus;
    use leptos::reactive::owner::Owner;

    use super::doubles::RecordingPage;
    use super::*;
    use crate::app_ctx::Handles;
    use crate::host::doubles::RecordingHost;
    use crate::seams::doubles::{RecordingDetails, RecordingStatus};
    use crate::state::Task;

    struct Rig {
        ctx: AppCtx,
        handles: Handles,
        host: Rc<RecordingHost>,
        page: Rc<RecordingPage>,
        status: Rc<RecordingStatus>,
        details: Rc<RecordingDetails>,
        switcher: Switcher,
    }

    fn with_rig(work: impl FnOnce(Rig)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let host = Rc::new(RecordingHost::activating(&ctx));
            let page = Rc::new(RecordingPage::default());
            let status = Rc::new(RecordingStatus::default());
            let details = Rc::new(RecordingDetails::default());
            ctx.update_seams(|seams| {
                seams.status = status.clone();
                seams.details = details.clone();
            });
            let switcher = Switcher::new(&ctx, host.clone(), page.clone());
            ctx.tasks
                .set(vec![task("a", ""), task("b", "the prompt of b")]);
            work(Rig {
                ctx,
                handles,
                host,
                page,
                status,
                details,
                switcher,
            });
        });
        owner.cleanup();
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
            assert!(rig.host.calls.all().contains(&"switch_settled".to_owned()));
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
            assert!(
                !rig.host
                    .calls
                    .all()
                    .contains(&"read_after_failed_switch".to_owned())
            );
            rig.handles.advance(249);
            assert!(
                !rig.host
                    .calls
                    .all()
                    .contains(&"read_after_failed_switch".to_owned())
            );
            rig.handles.advance(1);
            let reads = rig
                .host
                .calls
                .all()
                .iter()
                .filter(|call| *call == "read_after_failed_switch")
                .count();
            assert_eq!(reads, 1);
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
            let calls = rig.host.calls.all();
            assert_eq!(
                calls,
                [
                    "switch_began a",
                    "show_remembered_options",
                    "switch_began b",
                    "show_cached b",
                    "show_remembered_options",
                ]
            );
        });
    }

    #[test]
    fn the_bar_is_drawn_after_the_host_made_the_task_active_and_hears_which_task_it_left() {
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
            assert_eq!(*rig.details.loaded.borrow(), [TaskId::from("b")]);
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
