//! The seams of `slices.md` section 4: the places where one slice calls another.
//!
//! In the old page a seam is a bare name on `window` (`showStatus`, `renderTaskTabs`) or a DOM
//! event. Here each is a trait. A slice codes against the trait and tests against the double in
//! [`doubles`]. The slice that owns a seam puts its implementation into [`Seams`] from its
//! `init` function, and callers look it up with [`crate::AppCtx::seams`] when they need it, not
//! earlier, so the order of the `init` functions does not matter to a caller.
//!
//! These signatures are the first reading of `slices.md`, written by slice S1. The owner of a
//! seam may change its trait to fit the real code. It must then change the double in the same
//! commit, because the doubles are what the other slices test against.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use aiia_ui_core::lang::Lang;
use aiia_ui_core::status::StatusKind;
use serde_json::{Map, Value};

use crate::i18n::SwitchEvent;
use crate::state::{ComposerSnapshot, ImageItem, Task, TaskId};

/// A future that no thread needs to share, as the page runs on one thread.
pub type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;

/// Values for `{{name}}` and ICU arguments of a translation, by name.
pub type Args = Map<String, Value>;

/// What a slice hands to [`LangHooks::after_switch`].
pub type SwitchHook = Box<dyn Fn(&SwitchEvent)>;

/// Show a short message to the user. Owner: S1. JS: `showStatus` (`app.js:1188`).
pub trait Status {
    fn status(&self, message: &str, kind: StatusKind);

    /// `_showToast(message, durationMs)` (`app.js:1274`): the pill at the top, whatever page is on
    /// screen, for `duration_ms`. `showStatus` picks the pill by its own rule, and a caller
    /// that wants the pill whatever the rule says asks for it here: the notice of a changed
    /// config file, the Bark test. S2 added the method. An implementation that predates it falls
    /// back to a success status, which is a pill of 1.8 s on the task page.
    fn toast(&self, message: &str, duration_ms: u32) {
        let _ = duration_ms;
        self.status(message, StatusKind::Success);
    }
}

/// Look up a translation. Owner: S1. JS: `window.AIIA_I18N.t`.
pub trait Translate {
    fn lang(&self) -> Lang;
    /// The text of `key` in the language on screen, or `key` itself when no table has it.
    fn t(&self, key: &str, args: Option<&Args>) -> String;
}

/// Run code after the user switched the language. Owner: S1. JS: the second half of
/// `_handleLanguageSelectChange` (`settings-manager.js:2154-2191`), which S9 ports.
///
/// A hook runs once per switch, after the page shows the new language and after the DOM event
/// `aiia:langchange` went out. A switch that a newer one overtook runs no hook, so only the newest
/// choice becomes the preference. The hook is told the value that started the switch (`auto` or a
/// language code) and the language that came out. The hooks go when the page is torn down.
pub trait LangHooks {
    fn after_switch(&self, hook: SwitchHook);
}

/// The tasks and the active one. Owner: S1 for the types, S2 fills it. JS: `window.currentTasks`
/// and `activeTaskId`. [`crate::AppCtx`] implements it over its signals.
pub trait TaskStore {
    fn tasks(&self) -> Vec<Task>;
    fn set_tasks(&self, tasks: Vec<Task>);
    fn active(&self) -> Option<TaskId>;
    fn set_active(&self, id: Option<TaskId>);
}

/// The composer, the one text box and its options that serve every task. Owner: S3. JS:
/// `saveComposerState`, `restoreComposerInputs`, `clearComposerInputs`
/// (`multi_task.js:428-516`), `requestFeedbackInputFocus` and `maybeApplyPendingInputFocus`
/// (`multi_task.js:4005-4033`).
///
/// S3 changed the first reading of S1: a snapshot is read for a task, because the option boxes
/// belong to the task they were drawn for, and `restore` takes the parked parts, because a task
/// without a parked text leaves the box as it is.
pub trait ComposerPort {
    /// What `saveComposerState(task)` keeps: the text of the box, the ticked option boxes when
    /// the boxes on screen were drawn for `task` (else `options` is `None`), and the pictures.
    fn snapshot(&self, task: &TaskId) -> ComposerSnapshot;
    /// `restoreComposerInputs`: write the parked text when there is one, and show the parked
    /// pictures when there are any. Option boxes are drawn by the details of the task.
    fn restore(&self, text: Option<&str>, images: &[ImageItem]);
    /// `clearComposerInputs`: empty box, no pictures. The object URLs of the pictures stay valid,
    /// because a parked copy of the list shares them.
    fn clear(&self);
    /// Put the caret in the box.
    fn focus(&self);
    /// `requestFeedbackInputFocus`: the box takes the focus when a task shows next, if that
    /// happens within 8 s.
    fn request_focus(&self);
    /// `maybeApplyPendingInputFocus`.
    fn apply_pending_focus(&self);
    /// Ask to be called each time a switch of task has loaded the composer. The byte counter of
    /// the box redraws then (`refreshFeedbackCharCounter`).
    fn on_loaded(&self, handler: Box<dyn Fn()>);
    /// Call the handlers of [`ComposerPort::on_loaded`].
    fn loaded(&self);
    /// `rememberUnsentText`: tasks closed. Offer back the text that somebody typed for one of
    /// them, above the box, until it is restored or dismissed.
    fn remember_unsent(&self, removed: &[TaskId], completed: &[TaskId]);
}

/// Turn Markdown into the page. Owner: S7. JS: `renderMarkdownContent` (`app.js:604`).
pub trait Render {
    fn markdown_into(&self, target: &web_sys::Element, text: &str);
}

/// What the notification manager is told. JS: the objects that `dispatchEvent` of
/// `notification-manager.js:1002` takes.
#[derive(Debug, Clone, PartialEq)]
pub enum NotifyEvent {
    NewTasks {
        count: f64,
        task_ids: Vec<TaskId>,
        summary: String,
    },
    Message {
        title: String,
        message: String,
    },
}

/// Tell the user by notification. Owner: S8.
pub trait Notifier {
    fn dispatch(&self, event: &NotifyEvent);
}

/// The tab bar. Owner: S3. JS: `renderTaskTabs`, `updateCountdownRingColors`,
/// `clearTaskLocalState`, `setActiveTaskId`, `switchTask` (`multi_task.js:2403`, `:2835`, `:615`,
/// `:388`, `:2724`).
pub trait Tabs {
    /// `renderTaskTabs`: make the bar show the open tasks of the list.
    fn render(&self);
    fn ring_colors(&self, old_active: Option<&TaskId>, new_active: Option<&TaskId>);
    /// What the page keeps for a task that left the list, except the countdown of S4.
    fn clear_local(&self, id: &TaskId);
    /// `setActiveTaskId`: park the composer of the task on screen, make `next` the active one and
    /// load its composer.
    fn set_active(&self, next: Option<TaskId>);
    /// `announceBarkTestOpened`: the toast of a page that a Bark test push opened. It comes once.
    /// The address is read when the page starts, and the id of a deep link goes to the board.
    fn apply_deep_link(&self);
    /// `switchTask(id)`: what a click on a tab does, and what a deep link does when its task has
    /// come in the list. S3 added the method, so that the board can ask for a switch.
    fn switch(&self, id: &TaskId);
}

/// The hint that new tasks arrived. Owner: S3. JS: `showNewTaskNotification`
/// (`multi_task.js:3930`) and `showNewTaskVisualHint` (`multi_task.js:3843`).
pub trait NewTaskHint {
    /// `showNewTaskNotification`: tell the notifier. The in-page hint is the fallback of the old
    /// code when no notification manager exists, and the notifier of S8 asks for it by
    /// [`NewTaskHint::visual`] when the page is in front.
    fn show(&self, count: usize, ids: &[TaskId], summary: &str);
    /// `window.showNewTaskVisualHint(count)`: only the in-page hint, with no notification and no
    /// sound. The notification manager calls it when the tab is in view. [`NewTaskHint::show`]
    /// cannot serve, because it sends the tasks to the notification manager. `false` when the page
    /// has no such hint, and the manager then shows its own card.
    fn visual(&self, count: usize) -> bool;
}

/// Load the details of a task into the page. Owner: S7. JS: `loadTaskDetails`
/// (`multi_task.js:2891`).
pub trait Details {
    fn load(&self, id: &TaskId) -> LocalFuture<()>;
}

/// The pictures of the composer. Owner: S6. JS: `collectImagesForTask` (`multi_task.js:3575`).
pub trait Images {
    fn collect(&self, id: &TaskId) -> Vec<ImageItem>;
    fn clear(&self);
    fn count(&self) -> usize;
    /// `selectedImages` as it is now, every item, also one that is still loading. S3 added the
    /// method for the park of a composer (`saveComposerState`).
    fn current(&self) -> Vec<ImageItem>;
    /// Make `images` the list of the composer and draw its previews, the counter and the
    /// visibility of the preview area, as `restoreComposerInputs` and `clearComposerInputs` do. An
    /// empty list empties the area. Unlike `clear`, it revokes no object URL, because a parked
    /// copy of the list shares them. S3 added the method for the park of a composer.
    fn replace(&self, images: &[ImageItem]);
}

/// The countdown of a task. Owner: S4. JS: `startTaskCountdown` (`multi_task.js:3488`).
pub trait Countdown {
    fn start(&self, id: &TaskId, remaining_s: f64, total_s: Option<f64>);
    fn stop(&self, id: &TaskId);
    fn extend_blocked(&self, id: &TaskId) -> bool;
}

/// Global keys. Owner: S4. JS: `KeyboardShortcuts.register` (`keyboard-shortcuts.js`).
pub trait Shortcuts {
    fn register(&self, combo: &str, handler: Box<dyn Fn()>);
}

/// The implementations that slices have registered. A slot that no slice has filled holds a
/// double that records its calls, so a call into a slice that has not landed is visible in a test
/// and does nothing in the page.
#[derive(Clone)]
pub struct Seams {
    pub status: Rc<dyn Status>,
    pub translate: Rc<dyn Translate>,
    pub lang_hooks: Rc<dyn LangHooks>,
    pub composer: Rc<dyn ComposerPort>,
    pub render: Rc<dyn Render>,
    pub notifier: Rc<dyn Notifier>,
    pub tabs: Rc<dyn Tabs>,
    pub new_task_hint: Rc<dyn NewTaskHint>,
    pub details: Rc<dyn Details>,
    pub images: Rc<dyn Images>,
    pub countdown: Rc<dyn Countdown>,
    pub shortcuts: Rc<dyn Shortcuts>,
}

impl Seams {
    /// Every slot holds its recording double.
    pub fn doubles() -> Self {
        Self {
            status: Rc::new(doubles::RecordingStatus::default()),
            translate: Rc::new(doubles::EchoTranslate::default()),
            lang_hooks: Rc::new(doubles::RecordingLangHooks::default()),
            composer: Rc::new(doubles::FakeComposer::default()),
            render: Rc::new(doubles::RecordingRender::default()),
            notifier: Rc::new(doubles::RecordingNotifier::default()),
            tabs: Rc::new(doubles::RecordingTabs::default()),
            new_task_hint: Rc::new(doubles::RecordingNewTaskHint::default()),
            details: Rc::new(doubles::RecordingDetails::default()),
            images: Rc::new(doubles::FakeImages::default()),
            countdown: Rc::new(doubles::FakeCountdown::default()),
            shortcuts: Rc::new(doubles::RecordingShortcuts::default()),
        }
    }
}

/// Test doubles for the seams. Each records what it was asked, and the ones that answer questions
/// answer from what a test put in. They are always compiled. A page that never names one does
/// not carry it, because the linker drops what nothing uses.
pub mod doubles {
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, HashSet};

    use super::*;

    /// The calls a double has seen, as short lines.
    #[derive(Debug, Default)]
    pub struct Calls(RefCell<Vec<String>>);

    impl Calls {
        pub fn push(&self, line: impl Into<String>) {
            self.0.borrow_mut().push(line.into());
        }

        pub fn all(&self) -> Vec<String> {
            self.0.borrow().clone()
        }

        pub fn len(&self) -> usize {
            self.0.borrow().len()
        }

        pub fn is_empty(&self) -> bool {
            self.0.borrow().is_empty()
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingStatus {
        pub messages: RefCell<Vec<(String, StatusKind)>>,
        /// The pills that were asked for directly, with their time in milliseconds.
        pub toasts: RefCell<Vec<(String, u32)>>,
    }

    impl Status for RecordingStatus {
        fn status(&self, message: &str, kind: StatusKind) {
            self.messages.borrow_mut().push((message.to_owned(), kind));
        }

        fn toast(&self, message: &str, duration_ms: u32) {
            self.toasts
                .borrow_mut()
                .push((message.to_owned(), duration_ms));
        }
    }

    /// Answers with the key, or with the text a test set for it.
    #[derive(Debug)]
    pub struct EchoTranslate {
        pub lang: Cell<Lang>,
        pub texts: RefCell<HashMap<String, String>>,
    }

    impl Default for EchoTranslate {
        fn default() -> Self {
            Self {
                lang: Cell::new(Lang::DEFAULT),
                texts: RefCell::default(),
            }
        }
    }

    impl Translate for EchoTranslate {
        fn lang(&self) -> Lang {
            self.lang.get()
        }

        fn t(&self, key: &str, _args: Option<&Args>) -> String {
            self.texts
                .borrow()
                .get(key)
                .cloned()
                .unwrap_or_else(|| key.to_owned())
        }
    }

    /// Keeps the hooks it is given and runs them when a test says a switch happened.
    #[derive(Default)]
    pub struct RecordingLangHooks {
        hooks: RefCell<Vec<SwitchHook>>,
    }

    impl RecordingLangHooks {
        /// Call every hook, in the order they came. Returns how many ran.
        pub fn fire(&self, event: &SwitchEvent) -> usize {
            let hooks = self.hooks.borrow();
            for hook in hooks.iter() {
                hook(event);
            }
            hooks.len()
        }
    }

    impl LangHooks for RecordingLangHooks {
        fn after_switch(&self, hook: SwitchHook) {
            self.hooks.borrow_mut().push(hook);
        }
    }

    /// A task store that is plain data.
    #[derive(Debug, Default)]
    pub struct MemoryTaskStore {
        tasks: RefCell<Vec<Task>>,
        active: RefCell<Option<TaskId>>,
    }

    impl TaskStore for MemoryTaskStore {
        fn tasks(&self) -> Vec<Task> {
            self.tasks.borrow().clone()
        }

        fn set_tasks(&self, tasks: Vec<Task>) {
            *self.tasks.borrow_mut() = tasks;
        }

        fn active(&self) -> Option<TaskId> {
            self.active.borrow().clone()
        }

        fn set_active(&self, id: Option<TaskId>) {
            *self.active.borrow_mut() = id;
        }
    }

    /// A composer made of plain data: the box, the option boxes with the task they were drawn
    /// for, and the pictures. It counts the calls.
    #[derive(Default)]
    pub struct FakeComposer {
        pub text: RefCell<String>,
        /// The task that the option boxes on screen were drawn for, and which of them are ticked.
        pub options: RefCell<Option<(TaskId, Vec<bool>)>>,
        pub images: RefCell<Vec<ImageItem>>,
        pub calls: Calls,
        loaded: RefCell<Vec<Box<dyn Fn()>>>,
    }

    impl ComposerPort for FakeComposer {
        fn snapshot(&self, task: &TaskId) -> ComposerSnapshot {
            self.calls.push(format!("snapshot {task}"));
            ComposerSnapshot {
                text: Some(self.text.borrow().clone()),
                options: self
                    .options
                    .borrow()
                    .as_ref()
                    .filter(|(owner, _)| owner == task)
                    .map(|(_, states)| states.clone()),
                images: self.images.borrow().clone(),
            }
        }

        fn restore(&self, text: Option<&str>, images: &[ImageItem]) {
            self.calls.push("restore");
            if let Some(text) = text {
                *self.text.borrow_mut() = text.to_owned();
            }
            if !images.is_empty() {
                *self.images.borrow_mut() = images.to_vec();
            }
        }

        fn clear(&self) {
            self.calls.push("clear");
            self.text.borrow_mut().clear();
            self.images.borrow_mut().clear();
        }

        fn focus(&self) {
            self.calls.push("focus");
        }

        fn request_focus(&self) {
            self.calls.push("request_focus");
        }

        fn apply_pending_focus(&self) {
            self.calls.push("apply_pending_focus");
        }

        fn on_loaded(&self, handler: Box<dyn Fn()>) {
            self.loaded.borrow_mut().push(handler);
        }

        fn loaded(&self) {
            self.calls.push("loaded");
            for handler in self.loaded.borrow().iter() {
                handler();
            }
        }

        fn remember_unsent(&self, removed: &[TaskId], completed: &[TaskId]) {
            let join = |ids: &[TaskId]| {
                ids.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            };
            self.calls.push(format!(
                "remember_unsent [{}] [{}]",
                join(removed),
                join(completed)
            ));
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingRender {
        pub texts: RefCell<Vec<String>>,
    }

    impl Render for RecordingRender {
        fn markdown_into(&self, _target: &web_sys::Element, text: &str) {
            self.texts.borrow_mut().push(text.to_owned());
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingNotifier {
        pub events: RefCell<Vec<NotifyEvent>>,
    }

    impl Notifier for RecordingNotifier {
        fn dispatch(&self, event: &NotifyEvent) {
            self.events.borrow_mut().push(event.clone());
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingTabs {
        pub calls: Calls,
    }

    impl Tabs for RecordingTabs {
        fn render(&self) {
            self.calls.push("render");
        }

        fn ring_colors(&self, old_active: Option<&TaskId>, new_active: Option<&TaskId>) {
            let name = |id: Option<&TaskId>| id.map_or("-".to_owned(), ToString::to_string);
            self.calls.push(format!(
                "ring_colors {} {}",
                name(old_active),
                name(new_active)
            ));
        }

        fn clear_local(&self, id: &TaskId) {
            self.calls.push(format!("clear_local {id}"));
        }

        fn set_active(&self, next: Option<TaskId>) {
            self.calls.push(format!(
                "set_active {}",
                next.map_or("-".to_owned(), |id| id.to_string())
            ));
        }

        fn apply_deep_link(&self) {
            self.calls.push("apply_deep_link");
        }

        fn switch(&self, id: &TaskId) {
            self.calls.push(format!("switch {id}"));
        }
    }

    /// Records the hints. It has an in-page hint, as the page does once S3 has landed, until a
    /// test sets `without_visual`.
    #[derive(Debug, Default)]
    pub struct RecordingNewTaskHint {
        pub shown: RefCell<Vec<(usize, Vec<TaskId>, String)>>,
        pub visual_counts: RefCell<Vec<usize>>,
        pub without_visual: Cell<bool>,
    }

    impl NewTaskHint for RecordingNewTaskHint {
        fn show(&self, count: usize, ids: &[TaskId], summary: &str) {
            self.shown
                .borrow_mut()
                .push((count, ids.to_vec(), summary.to_owned()));
        }

        fn visual(&self, count: usize) -> bool {
            if self.without_visual.get() {
                return false;
            }
            self.visual_counts.borrow_mut().push(count);
            true
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingDetails {
        pub loaded: RefCell<Vec<TaskId>>,
    }

    impl Details for RecordingDetails {
        fn load(&self, id: &TaskId) -> LocalFuture<()> {
            self.loaded.borrow_mut().push(id.clone());
            Box::pin(std::future::ready(()))
        }
    }

    /// Pictures by task, as a test set them.
    #[derive(Debug, Default)]
    pub struct FakeImages {
        pub by_task: RefCell<HashMap<TaskId, Vec<ImageItem>>>,
        pub cleared: Cell<u32>,
        /// The list of the composer, which `current` gives and `replace` writes.
        pub shown: RefCell<Vec<ImageItem>>,
    }

    impl Images for FakeImages {
        fn collect(&self, id: &TaskId) -> Vec<ImageItem> {
            self.by_task.borrow().get(id).cloned().unwrap_or_default()
        }

        fn clear(&self) {
            self.cleared.set(self.cleared.get() + 1);
            self.shown.borrow_mut().clear();
        }

        fn count(&self) -> usize {
            self.by_task.borrow().values().map(Vec::len).sum()
        }

        fn current(&self) -> Vec<ImageItem> {
            self.shown.borrow().clone()
        }

        fn replace(&self, images: &[ImageItem]) {
            *self.shown.borrow_mut() = images.to_vec();
        }
    }

    #[derive(Debug, Default)]
    pub struct FakeCountdown {
        pub calls: Calls,
        pub blocked: RefCell<HashSet<TaskId>>,
    }

    impl Countdown for FakeCountdown {
        fn start(&self, id: &TaskId, remaining_s: f64, total_s: Option<f64>) {
            self.calls
                .push(format!("start {id} {remaining_s} {total_s:?}"));
        }

        fn stop(&self, id: &TaskId) {
            self.calls.push(format!("stop {id}"));
        }

        fn extend_blocked(&self, id: &TaskId) -> bool {
            self.blocked.borrow().contains(id)
        }
    }

    #[derive(Default)]
    pub struct RecordingShortcuts {
        pub combos: RefCell<Vec<String>>,
        handlers: RefCell<Vec<Box<dyn Fn()>>>,
    }

    impl RecordingShortcuts {
        /// Press the key `combo`: call every handler that registered it.
        pub fn press(&self, combo: &str) -> usize {
            let combos = self.combos.borrow();
            let handlers = self.handlers.borrow();
            let mut called = 0;
            for (registered, handler) in combos.iter().zip(handlers.iter()) {
                if registered == combo {
                    handler();
                    called += 1;
                }
            }
            called
        }
    }

    impl Shortcuts for RecordingShortcuts {
        fn register(&self, combo: &str, handler: Box<dyn Fn()>) {
            self.combos.borrow_mut().push(combo.to_owned());
            self.handlers.borrow_mut().push(handler);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::doubles::*;
    use super::*;

    #[test]
    fn every_slot_starts_with_a_double_that_does_nothing_visible() {
        let seams = Seams::doubles();
        seams.status.status("hello", StatusKind::Info);
        assert_eq!(seams.translate.t("a.b", None), "a.b");
        assert_eq!(seams.translate.lang(), Lang::En);
        assert_eq!(seams.images.count(), 0);
        assert!(!seams.countdown.extend_blocked(&TaskId::from("x")));
        seams.tabs.render();
        seams.composer.focus();
    }

    #[test]
    fn the_language_hook_double_runs_its_hooks_in_the_order_they_came() {
        use std::rc::Rc;
        let hooks = RecordingLangHooks::default();
        let seen = Rc::new(RefCell::new(Vec::<String>::new()));
        for name in ["first", "second"] {
            let sink = Rc::clone(&seen);
            hooks.after_switch(Box::new(move |event| {
                sink.borrow_mut().push(format!("{name} {}", event.value));
            }));
        }
        let event = SwitchEvent {
            value: "auto".into(),
            lang: Lang::ZhCn,
        };
        assert_eq!(hooks.fire(&event), 2);
        assert_eq!(*seen.borrow(), ["first auto", "second auto"]);
    }

    #[test]
    fn the_composer_double_keeps_what_it_is_given_and_clears_it() {
        let composer = FakeComposer::default();
        let image = ImageItem {
            id: "i1".into(),
            ..ImageItem::default()
        };
        composer.restore(Some("draft"), std::slice::from_ref(&image));
        *composer.options.borrow_mut() = Some((TaskId::from("a"), vec![true, false]));
        let snapshot = composer.snapshot(&TaskId::from("a"));
        assert_eq!(snapshot.text.as_deref(), Some("draft"));
        assert_eq!(snapshot.options, Some(vec![true, false]));
        assert_eq!(snapshot.images, [image]);
        assert_eq!(
            composer.snapshot(&TaskId::from("b")).options,
            None,
            "the boxes were drawn for another task"
        );
        composer.restore(None, &[]);
        assert_eq!(
            composer.text.borrow().as_str(),
            "draft",
            "nothing parked leaves the box alone"
        );
        composer.clear();
        let cleared = composer.snapshot(&TaskId::from("a"));
        assert_eq!(cleared.text.as_deref(), Some(""));
        assert!(cleared.images.is_empty());
    }

    #[test]
    fn the_composer_double_runs_the_handlers_of_a_load() {
        use std::rc::Rc;
        let composer = FakeComposer::default();
        let hits = Rc::new(std::cell::Cell::new(0));
        let counter = Rc::clone(&hits);
        composer.on_loaded(Box::new(move || counter.set(counter.get() + 1)));
        composer.loaded();
        composer.loaded();
        assert_eq!(hits.get(), 2);
    }

    #[test]
    fn the_task_store_double_holds_the_list_and_the_active_task() {
        let store = MemoryTaskStore::default();
        assert!(store.tasks().is_empty());
        assert_eq!(store.active(), None);
        store.set_tasks(vec![Task {
            task_id: "t1".into(),
            ..Task::default()
        }]);
        store.set_active(Some(TaskId::from("t1")));
        assert_eq!(store.tasks()[0].task_id, "t1");
        assert_eq!(store.active(), Some(TaskId::from("t1")));
    }

    #[test]
    fn the_tabs_double_names_its_calls() {
        let tabs = RecordingTabs::default();
        tabs.set_active(Some(TaskId::from("b")));
        tabs.ring_colors(Some(&TaskId::from("a")), Some(&TaskId::from("b")));
        tabs.ring_colors(None, None);
        tabs.clear_local(&TaskId::from("a"));
        tabs.set_active(None);
        tabs.switch(&TaskId::from("c"));
        assert_eq!(
            tabs.calls.all(),
            [
                "set_active b",
                "ring_colors a b",
                "ring_colors - -",
                "clear_local a",
                "set_active -",
                "switch c"
            ]
        );
    }

    #[test]
    fn the_composer_double_names_the_closed_tasks_it_is_told_of() {
        let composer = FakeComposer::default();
        composer.remember_unsent(&[TaskId::from("a"), TaskId::from("b")], &[]);
        assert_eq!(composer.calls.all(), ["remember_unsent [a,b] []"]);
    }

    #[test]
    fn the_shortcut_double_calls_the_handlers_of_the_pressed_combo() {
        use std::rc::Rc;
        let shortcuts = RecordingShortcuts::default();
        let hits = Rc::new(RefCell::new(Vec::<&str>::new()));
        let a = Rc::clone(&hits);
        shortcuts.register("t", Box::new(move || a.borrow_mut().push("t")));
        let b = Rc::clone(&hits);
        shortcuts.register("escape", Box::new(move || b.borrow_mut().push("esc")));
        assert_eq!(shortcuts.press("escape"), 1);
        assert_eq!(shortcuts.press("x"), 0);
        assert_eq!(*hits.borrow(), ["esc"]);
    }

    #[test]
    fn the_countdown_and_images_doubles_answer_from_what_a_test_set() {
        let countdown = FakeCountdown::default();
        countdown.blocked.borrow_mut().insert(TaskId::from("t"));
        assert!(countdown.extend_blocked(&TaskId::from("t")));
        assert!(!countdown.extend_blocked(&TaskId::from("u")));
        countdown.start(&TaskId::from("t"), 12.5, None);
        assert_eq!(countdown.calls.all(), ["start t 12.5 None"]);

        let images = FakeImages::default();
        images.by_task.borrow_mut().insert(
            TaskId::from("t"),
            vec![ImageItem {
                id: "i1".into(),
                ..ImageItem::default()
            }],
        );
        assert_eq!(images.collect(&TaskId::from("t")).len(), 1);
        assert_eq!(images.collect(&TaskId::from("u")).len(), 0);
        assert_eq!(images.count(), 1);

        assert!(images.current().is_empty());
        images.replace(&[ImageItem::default(), ImageItem::default()]);
        assert_eq!(images.current().len(), 2);
        images.replace(&[]);
        assert!(images.current().is_empty());
    }
}
