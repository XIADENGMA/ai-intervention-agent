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

/// Keep the page from announcing a change that it made itself. Owner: S2. JS:
/// `window.suppressLocalConfigChangedEcho(ms)` (`multi_task.js:981`).
///
/// The server tells every open page when its configuration changes, and the page that made the
/// change hears it too. The settings dialog calls this just before each request that changes the
/// configuration (notification settings, reply settings, language), so that the page ignores the
/// echo and does not reset a form that the person is still editing.
pub trait ConfigEcho {
    /// Ignore `config_changed` events for the next `ms` milliseconds.
    fn suppress(&self, ms: u32);
}

/// What `describeTestResult` made of the answers of a test notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestOutcome {
    /// Something was delivered.
    pub ok: bool,
    /// A sentence that says why nothing was shown, when the notification manager has one.
    pub hint: Option<String>,
}

/// The custom sound of this browser, as the notification manager keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomSoundMeta {
    pub name: String,
    /// In bytes.
    pub size: f64,
}

/// A file that the person chose in a file box.
#[derive(Debug, Clone, PartialEq)]
pub struct PickedFile {
    pub name: String,
    /// In bytes.
    pub size: f64,
    /// The MIME type that the browser reports.
    pub mime: String,
    /// The file itself. A host test has none.
    pub file: Option<web_sys::File>,
}

/// What `saveCustomSoundFromFile` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundSave {
    Saved,
    /// The code of the failure: `invalid_mime`, `too_large`, `read_failed`, `storage_failed`,
    /// `decode_failed`, `duration_too_long`, or any other word.
    Failed(String),
}

/// The notification manager as the settings dialog uses it. Owner: S8. JS: `notificationManager`
/// (`notification-manager.js`), the members that `settings-manager.js` calls.
///
/// [`Notifier`] is what the rest of the page calls to tell the user about a task. This is the
/// other direction: the dialog gives the manager its settings, asks what the browser can do, and
/// runs the two test buttons and the custom sound.
pub trait NotifyControl {
    /// `updateConfig`: the settings changed.
    fn update_config(&self, config: &aiia_ui_core::settings_rules::NotificationConfig);
    /// `isSupported`.
    fn is_supported(&self) -> bool;
    /// `permission`.
    fn permission(&self) -> aiia_ui_core::settings_rules::status::Permission;
    /// `audioContext.state`, or `None` when there is no audio context.
    fn audio_state(&self) -> Option<String>;
    /// `sendNotification(title, body, { tag: "settings-test", requireInteraction: false })` and
    /// `describeTestResult` of what it returned. `Err` is the message of an error that was thrown.
    fn send_test(&self, title: &str, body: &str) -> LocalFuture<Result<TestOutcome, String>>;
    /// `getCustomSoundMeta`.
    fn custom_sound(&self) -> Option<CustomSoundMeta>;
    /// `saveCustomSoundFromFile`. `Err` means the call threw.
    fn save_custom_sound(&self, file: PickedFile) -> LocalFuture<Result<SoundSave, String>>;
    /// `playSound("custom")`. A sound that cannot play is not an error for the dialog.
    fn play_custom_sound(&self) -> LocalFuture<()>;
    /// `clearCustomSound`.
    fn clear_custom_sound(&self);
}

/// Tells when the settings of the page have been read and handed to the notification manager.
/// Owner: S9. JS: `window.__aiiaNotificationSettingsApplied` (`app.js:2500`), a promise that
/// always resolves.
///
/// S8 starts the notification manager after it, and S2 holds the announcement of tasks that
/// arrived during an outage until it (`_afterNotificationSettings`, `multi_task.js:2055`), so that
/// the first notification already follows what the person chose.
pub trait SettingsApplied {
    /// The first reading and applying of the settings is over, whether it worked or not.
    fn is_applied(&self) -> bool;
    /// Resolves when [`SettingsApplied::is_applied`] turns true. It never fails.
    fn wait(&self) -> LocalFuture<()>;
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
    pub config_echo: Rc<dyn ConfigEcho>,
    pub notify_control: Rc<dyn NotifyControl>,
    pub settings_applied: Rc<dyn SettingsApplied>,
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
            config_echo: Rc::new(doubles::RecordingConfigEcho::default()),
            notify_control: Rc::new(doubles::FakeNotifyControl::default()),
            settings_applied: Rc::new(doubles::ReadyApplied),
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
    }

    impl Status for RecordingStatus {
        fn status(&self, message: &str, kind: StatusKind) {
            self.messages.borrow_mut().push((message.to_owned(), kind));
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

    /// Keeps the windows that were asked for, in milliseconds.
    #[derive(Debug, Default)]
    pub struct RecordingConfigEcho {
        pub windows: RefCell<Vec<u32>>,
    }

    impl ConfigEcho for RecordingConfigEcho {
        fn suppress(&self, ms: u32) {
            self.windows.borrow_mut().push(ms);
        }
    }

    /// A notification manager that keeps what it is told and answers from what a test put in. It
    /// starts as a browser that supports notifications and has not been asked for permission, with
    /// no audio context and no custom sound.
    pub struct FakeNotifyControl {
        pub configs: RefCell<Vec<aiia_ui_core::settings_rules::NotificationConfig>>,
        pub supported: Cell<bool>,
        pub permission: Cell<aiia_ui_core::settings_rules::status::Permission>,
        pub audio: RefCell<Option<String>>,
        pub test_answer: RefCell<Result<TestOutcome, String>>,
        pub sound: RefCell<Option<CustomSoundMeta>>,
        pub save_answer: RefCell<Result<SoundSave, String>>,
        /// `send_test`, `save_custom_sound <name>`, `play_custom_sound` and `clear_custom_sound`,
        /// in the order that they were called.
        pub calls: Calls,
    }

    impl Default for FakeNotifyControl {
        fn default() -> Self {
            Self {
                configs: RefCell::default(),
                supported: Cell::new(true),
                permission: Cell::new(aiia_ui_core::settings_rules::status::Permission::Other),
                audio: RefCell::new(None),
                test_answer: RefCell::new(Ok(TestOutcome {
                    ok: true,
                    hint: None,
                })),
                sound: RefCell::new(None),
                save_answer: RefCell::new(Ok(SoundSave::Saved)),
                calls: Calls::default(),
            }
        }
    }

    impl NotifyControl for FakeNotifyControl {
        fn update_config(&self, config: &aiia_ui_core::settings_rules::NotificationConfig) {
            self.configs.borrow_mut().push(config.clone());
        }

        fn is_supported(&self) -> bool {
            self.supported.get()
        }

        fn permission(&self) -> aiia_ui_core::settings_rules::status::Permission {
            self.permission.get()
        }

        fn audio_state(&self) -> Option<String> {
            self.audio.borrow().clone()
        }

        fn send_test(&self, _title: &str, _body: &str) -> LocalFuture<Result<TestOutcome, String>> {
            self.calls.push("send_test");
            Box::pin(std::future::ready(self.test_answer.borrow().clone()))
        }

        fn custom_sound(&self) -> Option<CustomSoundMeta> {
            self.sound.borrow().clone()
        }

        fn save_custom_sound(&self, file: PickedFile) -> LocalFuture<Result<SoundSave, String>> {
            self.calls.push(format!("save_custom_sound {}", file.name));
            let answer = self.save_answer.borrow().clone();
            if matches!(answer, Ok(SoundSave::Saved)) {
                *self.sound.borrow_mut() = Some(CustomSoundMeta {
                    name: file.name,
                    size: file.size,
                });
            }
            Box::pin(std::future::ready(answer))
        }

        fn play_custom_sound(&self) -> LocalFuture<()> {
            self.calls.push("play_custom_sound");
            Box::pin(std::future::ready(()))
        }

        fn clear_custom_sound(&self) {
            self.calls.push("clear_custom_sound");
            *self.sound.borrow_mut() = None;
        }
    }

    /// Says that the settings are applied at once, which is what a page without a settings dialog
    /// can claim.
    #[derive(Debug, Default)]
    pub struct ReadyApplied;

    impl SettingsApplied for ReadyApplied {
        fn is_applied(&self) -> bool {
            true
        }

        fn wait(&self) -> LocalFuture<()> {
            Box::pin(std::future::ready(()))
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
    fn the_echo_double_keeps_the_windows_in_order() {
        let echo = RecordingConfigEcho::default();
        echo.suppress(5000);
        echo.suppress(1);
        assert_eq!(*echo.windows.borrow(), [5000, 1]);
        Seams::doubles().config_echo.suppress(5000);
    }

    #[test]
    fn the_notification_double_answers_from_what_a_test_set_and_keeps_the_sound() {
        use futures_util::FutureExt;

        let notify = FakeNotifyControl::default();
        assert!(notify.is_supported());
        assert_eq!(notify.audio_state(), None);
        assert_eq!(notify.custom_sound(), None);
        assert_eq!(
            notify.send_test("t", "b").now_or_never(),
            Some(Ok(TestOutcome {
                ok: true,
                hint: None
            }))
        );
        *notify.test_answer.borrow_mut() = Err("boom".into());
        assert_eq!(
            notify.send_test("t", "b").now_or_never(),
            Some(Err("boom".to_owned()))
        );

        let file = PickedFile {
            name: "ding.mp3".into(),
            size: 2048.0,
            mime: "audio/mpeg".into(),
            file: None,
        };
        assert_eq!(
            notify.save_custom_sound(file.clone()).now_or_never(),
            Some(Ok(SoundSave::Saved))
        );
        assert_eq!(
            notify.custom_sound(),
            Some(CustomSoundMeta {
                name: "ding.mp3".into(),
                size: 2048.0
            })
        );
        *notify.save_answer.borrow_mut() = Ok(SoundSave::Failed("too_large".into()));
        notify.clear_custom_sound();
        assert!(notify.save_custom_sound(file).now_or_never().is_some());
        assert_eq!(notify.custom_sound(), None, "a refused file is not kept");
        assert_eq!(
            notify.calls.all(),
            [
                "send_test",
                "send_test",
                "save_custom_sound ding.mp3",
                "clear_custom_sound",
                "save_custom_sound ding.mp3"
            ]
        );
    }

    #[test]
    fn a_page_without_a_settings_dialog_is_applied_from_the_start() {
        use futures_util::FutureExt;

        let applied = Seams::doubles().settings_applied;
        assert!(applied.is_applied());
        assert_eq!(applied.wait().now_or_never(), Some(()));
    }
}
