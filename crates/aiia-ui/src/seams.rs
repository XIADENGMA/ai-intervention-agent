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

use aiia_ui_core::board::{Effect, Input};
use aiia_ui_core::lang::Lang;
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::http::FilePart;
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

    /// Hide the message of the task page and leave the one of the waiting page. JS:
    /// `hideInlineStatus` (`app.js:1244`). Added by S4, which calls it when an answer starts. The
    /// default does nothing, so a service that has no such box needs no change.
    fn hide_inline(&self) {}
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
/// (`multi_task.js:428-516`).
pub trait ComposerPort {
    fn snapshot(&self) -> ComposerSnapshot;
    fn restore(&self, snapshot: &ComposerSnapshot);
    fn clear(&self);
    fn focus(&self);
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
/// `clearTaskLocalState`, `setActiveTaskId` (`multi_task.js:2403`, `:2835`, `:615`, `:388`).
pub trait Tabs {
    fn render(&self);
    fn ring_colors(&self, old_active: Option<&TaskId>, new_active: Option<&TaskId>);
    fn clear_local(&self, id: &TaskId);
    fn set_active(&self, next: Option<TaskId>);
    fn apply_deep_link(&self);
}

/// The hint that new tasks arrived. Owner: S3. JS: `showNewTaskNotification`
/// (`multi_task.js:3930`).
pub trait NewTaskHint {
    fn show(&self, count: usize, ids: &[TaskId], summary: &str);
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
}

/// The countdown of a task. Owner: S4. JS: `_clearTaskCountdown` (`multi_task.js:3323`) and the
/// read of `__aiiaTypingAutoExtendBlocked`.
///
/// S4 dropped `start` (`startTaskCountdown`, `multi_task.js:3488`). The board starts a countdown
/// when it applies a list, and no page code starts one by hand.
pub trait Countdown {
    fn stop(&self, id: &TaskId);
    fn extend_blocked(&self, id: &TaskId) -> bool;
    /// Carry out one effect of the board that S4 owns: `Draw`, `Extend`, `AutoSubmit` and
    /// `ServiceAnswered`. Gives `false` for any other effect, which the driver of the board runs
    /// itself. Added by S4, whose effects these are.
    fn carry_out(&self, effect: &Effect) -> bool;
}

/// Global keys. Owner: S4. JS: `KeyboardShortcuts.register` (`keyboard-shortcuts.js`).
pub trait Shortcuts {
    fn register(&self, combo: &str, handler: Box<dyn Fn()>);
}

/// Flip the theme, as the `t` key does. Owner: S10. JS: `ThemeManager.toggle()`
/// (`keyboard-shortcuts.js:236`). The slice that binds the key calls it.
pub trait ThemeControl {
    fn toggle(&self);
}

/// Open the cheat sheet of the keyboard shortcuts, as `Ctrl+/` does. Owner: S10. JS:
/// `AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay()` (`keyboard-shortcuts.js:260`). The slice that
/// binds the key calls it. The `?` key is bound by the overlay itself.
pub trait ShortcutHelp {
    fn show(&self);
}

/// The sprout of the no-task page. Owner: S10. JS: `_syncHourglassPlayback`,
/// `retireHourglassAnimation` and the restart in `leaveClosedTerminalState` (`app.js:401`, `:331`,
/// `:2174`). The slices that show the no-task, content and closed states call it. The start at
/// `initializeApp` is the `init` of S10 itself.
pub trait Animations {
    /// The page shows or hides the no-task state: play when it is shown and fits, pause when not.
    fn sync_playback(&self);
    /// The page shows the closed state: the sprout stops for good until [`Animations::reactivate`].
    fn retire(&self);
    /// The page leaves the closed state: empty the container and start the sprout again.
    fn reactivate(&self);
}

/// The files of an answer, once none is being compressed. Owner: S6. JS: `waitForImageProcessing`
/// (`app.js:1859`, `multi_task.js:3536`) over `selectedImages` and over `collectImagesForTask`
/// (`multi_task.js:3575`). Added by S4.
pub trait AnswerImages {
    /// The images of the composer, as the Submit button sends them. The list keeps the place of
    /// every image: one that has no file, or that the wait dropped, is `None`, and the form names
    /// each file by its place, `image_<index>`.
    fn composer_files(&self) -> LocalFuture<Vec<Option<FilePart>>>;
    /// The images of a task whose countdown ended: the composer's for the task on screen, the
    /// ones saved for it for a task in the background. Only the images that have a file, in
    /// order, so the places are dense.
    fn task_files(&self, id: &TaskId) -> LocalFuture<Vec<FilePart>>;
}

/// The counter under the answer box. Owner: S5. JS: `refreshFeedbackCharCounter`
/// (`multi_task.js:421`). Added by S4, which calls it after the box was emptied.
pub trait CharCounter {
    fn refresh(&self);
}

/// Read the task list now. Owner: S2. JS: `refreshTasksList` (`multi_task.js:3989`). Added by S4,
/// which reads the list after an answer.
pub trait TaskList {
    fn refresh(&self) -> LocalFuture<()>;
}

/// Show a task, and ask for the focus of the answer box. Owner: S3. JS: `switchTask`
/// (`multi_task.js:2723`) and `requestFeedbackInputFocus` (`:4009`). Added by S4, which moves on
/// to the next task after an answer.
pub trait TaskSwitcher {
    fn switch_to(&self, id: &TaskId);
    fn request_input_focus(&self);
}

/// The two pages of the shell. Owner: S1, for the part of `app.js` that no slice took. JS:
/// `showContentPage` and `showNoContentPage` (`app.js:1116-1146`). Added by S4, whose closed card
/// is shown on the waiting page.
pub trait Pages {
    fn show_content(&self);
    fn show_no_content(&self);
}

/// The task board, as the slice that drives it offers it. Owner: S2. Added by S4, which feeds it
/// the answers of the requests that its effects started.
pub trait BoardPort {
    /// Give the board one input and carry out the effects that come back, in order.
    fn send(&self, input: Input);
    /// The server refused more typing extensions for the task. JS:
    /// `__aiiaTypingAutoExtendBlocked[id]`.
    fn extend_blocked(&self, id: &TaskId) -> bool;
}

/// The "service stopped" card. Owner: S4. JS: `leaveClosedTerminalState` and the `_closedCard`
/// test of `showNoContentPage` (`app.js:1128`, `:2162`). The pages call it: `show_content` leaves
/// the card first, and `show_no_content` keeps the buttons hidden while the card is up.
pub trait ClosedCardControl {
    /// The card is up.
    fn is_up(&self) -> bool;
    /// Put back what the card replaced. Gives `false` when no card was up.
    fn leave(&self) -> bool;
}

/// The large picture. Owner: S6. JS: the `Escape` shortcut of `keyboard-shortcuts.js:199`, which
/// reads the class `show` of `#image-modal` and calls `closeImageModal`. Added by S4.
pub trait ImageModal {
    fn is_open(&self) -> bool;
    fn close(&self);
}

/// Insert the clipboard into the answer as a code block. Owner: S5. JS: `insertCodeFromClipboard`.
/// Added by S4, which binds the `Alt+C` key. The click of `#insert-code-btn` is S5's.
pub trait CodeInsert {
    fn insert_from_clipboard(&self);
}

/// Send a test notification. Owner: S8. JS: `testNotification` (`app.js:2350`). Added by S4, which
/// binds the key.
pub trait TestNotify {
    fn send(&self);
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
    pub theme: Rc<dyn ThemeControl>,
    pub help: Rc<dyn ShortcutHelp>,
    pub animations: Rc<dyn Animations>,
    pub answer_images: Rc<dyn AnswerImages>,
    pub char_counter: Rc<dyn CharCounter>,
    pub task_list: Rc<dyn TaskList>,
    pub task_switcher: Rc<dyn TaskSwitcher>,
    pub pages: Rc<dyn Pages>,
    pub board: Rc<dyn BoardPort>,
    pub closed_card: Rc<dyn ClosedCardControl>,
    pub image_modal: Rc<dyn ImageModal>,
    pub code_insert: Rc<dyn CodeInsert>,
    pub test_notify: Rc<dyn TestNotify>,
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
            theme: Rc::new(doubles::RecordingThemeControl::default()),
            help: Rc::new(doubles::RecordingShortcutHelp::default()),
            animations: Rc::new(doubles::RecordingAnimations::default()),
            answer_images: Rc::new(doubles::FakeAnswerImages::default()),
            char_counter: Rc::new(doubles::RecordingCharCounter::default()),
            task_list: Rc::new(doubles::RecordingTaskList::default()),
            task_switcher: Rc::new(doubles::RecordingTaskSwitcher::default()),
            pages: Rc::new(doubles::RecordingPages::default()),
            board: Rc::new(doubles::RecordingBoard::default()),
            closed_card: Rc::new(doubles::FakeClosedCard::default()),
            image_modal: Rc::new(doubles::FakeImageModal::default()),
            code_insert: Rc::new(doubles::RecordingCodeInsert::default()),
            test_notify: Rc::new(doubles::RecordingTestNotify::default()),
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
        /// How often the task page's message was asked to hide.
        pub hides: Cell<u32>,
    }

    impl Status for RecordingStatus {
        fn status(&self, message: &str, kind: StatusKind) {
            self.messages.borrow_mut().push((message.to_owned(), kind));
        }

        fn hide_inline(&self) {
            self.hides.set(self.hides.get() + 1);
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

    /// A composer that keeps one snapshot and counts the calls.
    #[derive(Debug, Default)]
    pub struct FakeComposer {
        pub current: RefCell<ComposerSnapshot>,
        pub calls: Calls,
    }

    impl ComposerPort for FakeComposer {
        fn snapshot(&self) -> ComposerSnapshot {
            self.calls.push("snapshot");
            self.current.borrow().clone()
        }

        fn restore(&self, snapshot: &ComposerSnapshot) {
            self.calls.push("restore");
            *self.current.borrow_mut() = snapshot.clone();
        }

        fn clear(&self) {
            self.calls.push("clear");
            *self.current.borrow_mut() = ComposerSnapshot::default();
        }

        fn focus(&self) {
            self.calls.push("focus");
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
    }

    #[derive(Debug, Default)]
    pub struct RecordingNewTaskHint {
        pub shown: RefCell<Vec<(usize, Vec<TaskId>, String)>>,
    }

    impl NewTaskHint for RecordingNewTaskHint {
        fn show(&self, count: usize, ids: &[TaskId], summary: &str) {
            self.shown
                .borrow_mut()
                .push((count, ids.to_vec(), summary.to_owned()));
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
    }

    impl Images for FakeImages {
        fn collect(&self, id: &TaskId) -> Vec<ImageItem> {
            self.by_task.borrow().get(id).cloned().unwrap_or_default()
        }

        fn clear(&self) {
            self.cleared.set(self.cleared.get() + 1);
        }

        fn count(&self) -> usize {
            self.by_task.borrow().values().map(Vec::len).sum()
        }
    }

    #[derive(Debug, Default)]
    pub struct FakeCountdown {
        pub calls: Calls,
        pub blocked: RefCell<HashSet<TaskId>>,
        /// The effects of S4 that were carried out, in order.
        pub effects: RefCell<Vec<Effect>>,
    }

    impl Countdown for FakeCountdown {
        fn stop(&self, id: &TaskId) {
            self.calls.push(format!("stop {id}"));
        }

        fn extend_blocked(&self, id: &TaskId) -> bool {
            self.blocked.borrow().contains(id)
        }

        fn carry_out(&self, effect: &Effect) -> bool {
            let mine = matches!(
                effect,
                Effect::Draw { .. }
                    | Effect::Extend { .. }
                    | Effect::AutoSubmit { .. }
                    | Effect::ServiceAnswered
            );
            if mine {
                self.effects.borrow_mut().push(effect.clone());
            }
            mine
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

    /// Counts the toggles that were asked for.
    #[derive(Debug, Default)]
    pub struct RecordingThemeControl {
        pub toggles: Cell<u32>,
    }

    impl ThemeControl for RecordingThemeControl {
        fn toggle(&self) {
            self.toggles.set(self.toggles.get() + 1);
        }
    }

    /// Counts the times that the cheat sheet was asked for.
    #[derive(Debug, Default)]
    pub struct RecordingShortcutHelp {
        pub shown: Cell<u32>,
    }

    impl ShortcutHelp for RecordingShortcutHelp {
        fn show(&self) {
            self.shown.set(self.shown.get() + 1);
        }
    }

    /// Records `sync_playback`, `retire` and `reactivate`, in order.
    #[derive(Debug, Default)]
    pub struct RecordingAnimations {
        pub calls: Calls,
    }

    impl Animations for RecordingAnimations {
        fn sync_playback(&self) {
            self.calls.push("sync_playback");
        }

        fn retire(&self) {
            self.calls.push("retire");
        }

        fn reactivate(&self) {
            self.calls.push("reactivate");
        }
    }

    /// The files of the composer and of each task, as a test set them.
    #[derive(Debug, Default)]
    pub struct FakeAnswerImages {
        pub composer: RefCell<Vec<Option<FilePart>>>,
        pub by_task: RefCell<HashMap<TaskId, Vec<FilePart>>>,
        pub calls: Calls,
    }

    impl AnswerImages for FakeAnswerImages {
        fn composer_files(&self) -> LocalFuture<Vec<Option<FilePart>>> {
            self.calls.push("composer_files");
            Box::pin(std::future::ready(self.composer.borrow().clone()))
        }

        fn task_files(&self, id: &TaskId) -> LocalFuture<Vec<FilePart>> {
            self.calls.push(format!("task_files {id}"));
            let files = self.by_task.borrow().get(id).cloned().unwrap_or_default();
            Box::pin(std::future::ready(files))
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingCharCounter {
        pub calls: Calls,
    }

    impl CharCounter for RecordingCharCounter {
        fn refresh(&self) {
            self.calls.push("refresh");
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingTaskList {
        pub calls: Calls,
    }

    impl TaskList for RecordingTaskList {
        fn refresh(&self) -> LocalFuture<()> {
            self.calls.push("refresh");
            Box::pin(std::future::ready(()))
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingTaskSwitcher {
        pub calls: Calls,
    }

    impl TaskSwitcher for RecordingTaskSwitcher {
        fn switch_to(&self, id: &TaskId) {
            self.calls.push(format!("switch_to {id}"));
        }

        fn request_input_focus(&self) {
            self.calls.push("request_input_focus");
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingPages {
        pub calls: Calls,
    }

    impl Pages for RecordingPages {
        fn show_content(&self) {
            self.calls.push("show_content");
        }

        fn show_no_content(&self) {
            self.calls.push("show_no_content");
        }
    }

    /// Keeps every input that it was given, and answers `extend_blocked` from a set.
    #[derive(Debug, Default)]
    pub struct RecordingBoard {
        pub inputs: RefCell<Vec<Input>>,
        pub blocked: RefCell<HashSet<TaskId>>,
    }

    impl BoardPort for RecordingBoard {
        fn send(&self, input: Input) {
            self.inputs.borrow_mut().push(input);
        }

        fn extend_blocked(&self, id: &TaskId) -> bool {
            self.blocked.borrow().contains(id)
        }
    }

    /// A card that is up or not, as a test set it, and the calls of `leave`.
    #[derive(Debug, Default)]
    pub struct FakeClosedCard {
        pub up: Cell<bool>,
        pub left: Cell<u32>,
    }

    impl ClosedCardControl for FakeClosedCard {
        fn is_up(&self) -> bool {
            self.up.get()
        }

        fn leave(&self) -> bool {
            self.left.set(self.left.get() + 1);
            self.up.replace(false)
        }
    }

    /// A large picture that is open or not, as a test set it.
    #[derive(Debug, Default)]
    pub struct FakeImageModal {
        pub open: Cell<bool>,
        pub closed: Cell<u32>,
    }

    impl ImageModal for FakeImageModal {
        fn is_open(&self) -> bool {
            self.open.get()
        }

        fn close(&self) {
            self.closed.set(self.closed.get() + 1);
            self.open.set(false);
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingCodeInsert {
        pub calls: Calls,
    }

    impl CodeInsert for RecordingCodeInsert {
        fn insert_from_clipboard(&self) {
            self.calls.push("insert_from_clipboard");
        }
    }

    #[derive(Debug, Default)]
    pub struct RecordingTestNotify {
        pub calls: Calls,
    }

    impl TestNotify for RecordingTestNotify {
        fn send(&self) {
            self.calls.push("send");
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
        let snapshot = ComposerSnapshot {
            text: "draft".into(),
            options: vec![true, false],
            images: Vec::new(),
        };
        composer.restore(&snapshot);
        assert_eq!(composer.snapshot(), snapshot);
        composer.clear();
        assert_eq!(composer.snapshot(), ComposerSnapshot::default());
        assert_eq!(
            composer.calls.all(),
            ["restore", "snapshot", "clear", "snapshot"]
        );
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
        assert_eq!(
            tabs.calls.all(),
            [
                "set_active b",
                "ring_colors a b",
                "ring_colors - -",
                "clear_local a",
                "set_active -"
            ]
        );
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
        countdown.stop(&TaskId::from("t"));
        assert_eq!(countdown.calls.all(), ["stop t"]);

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
    }

    #[test]
    fn the_theme_and_help_doubles_count_the_calls_that_reach_them() {
        let seams = Seams::doubles();
        seams.theme.toggle();
        seams.theme.toggle();
        seams.help.show();
        let theme = RecordingThemeControl::default();
        theme.toggle();
        assert_eq!(theme.toggles.get(), 1);
        let help = RecordingShortcutHelp::default();
        help.show();
        help.show();
        assert_eq!(help.shown.get(), 2);
    }

    #[test]
    fn the_animation_double_keeps_the_order_of_the_calls() {
        let animations = RecordingAnimations::default();
        animations.retire();
        animations.reactivate();
        animations.sync_playback();
        assert_eq!(
            animations.calls.all(),
            ["retire", "reactivate", "sync_playback"]
        );
        let seams = Seams::doubles();
        seams.animations.retire();
    }

    #[test]
    fn the_answer_doubles_hand_back_what_a_test_set() {
        use futures_util::FutureExt;
        let images = FakeAnswerImages::default();
        images
            .composer
            .borrow_mut()
            .extend([Some(FilePart::Named("a.png".into())), None]);
        images
            .by_task
            .borrow_mut()
            .insert(TaskId::from("t"), vec![FilePart::Named("b.png".into())]);
        let composer = images.composer_files().now_or_never().expect("it is ready");
        assert_eq!(composer.len(), 2);
        assert!(composer[1].is_none());
        let task = images
            .task_files(&TaskId::from("t"))
            .now_or_never()
            .expect("it is ready");
        assert_eq!(task[0].name(), "b.png");
        assert!(
            images
                .task_files(&TaskId::from("u"))
                .now_or_never()
                .expect("it is ready")
                .is_empty()
        );
        assert_eq!(
            images.calls.all(),
            ["composer_files", "task_files t", "task_files u"]
        );
    }

    #[test]
    fn the_page_doubles_keep_the_order_of_their_calls() {
        use futures_util::FutureExt;
        let switcher = RecordingTaskSwitcher::default();
        switcher.switch_to(&TaskId::from("b"));
        switcher.request_input_focus();
        assert_eq!(switcher.calls.all(), ["switch_to b", "request_input_focus"]);

        let list = RecordingTaskList::default();
        list.refresh().now_or_never().expect("it is ready");
        assert_eq!(list.calls.all(), ["refresh"]);

        let pages = RecordingPages::default();
        pages.show_no_content();
        pages.show_content();
        assert_eq!(pages.calls.all(), ["show_no_content", "show_content"]);

        let card = FakeClosedCard::default();
        assert!(!card.leave(), "no card was up");
        card.up.set(true);
        assert!(card.is_up());
        assert!(card.leave());
        assert!(!card.is_up());
        assert_eq!(card.left.get(), 2);

        let modal = FakeImageModal::default();
        modal.open.set(true);
        modal.close();
        assert!(!modal.is_open());
        assert_eq!(modal.closed.get(), 1);
    }

    #[test]
    fn the_board_double_keeps_every_input_and_answers_the_blocked_set() {
        let board = RecordingBoard::default();
        board.send(Input::ClearCountdown {
            task_id: "t".into(),
        });
        board.blocked.borrow_mut().insert(TaskId::from("t"));
        assert!(board.extend_blocked(&TaskId::from("t")));
        assert!(!board.extend_blocked(&TaskId::from("u")));
        assert_eq!(board.inputs.borrow().len(), 1);
        let status = RecordingStatus::default();
        status.hide_inline();
        assert_eq!(status.hides.get(), 1);
    }
}
