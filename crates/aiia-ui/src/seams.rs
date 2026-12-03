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

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use aiia_types::TaskDetail;
use aiia_ui_core::lang::Lang;
use aiia_ui_core::live::ReadReason;
use aiia_ui_core::notify::ChannelResult;
use aiia_ui_core::status::StatusKind;
use aiia_ui_core::task_diff::Countdown as CountdownView;
use aiia_ui_web::audio::SoundFile;
use aiia_ui_web::http::FilePart;
use aiia_ui_web::notify::Permission;
use serde_json::{Map, Value};

use crate::i18n::SwitchEvent;
use crate::notifications::{
    ConfigUpdate, NoticeOptions, NotifyStatus, SavedSound, SoundError, SoundMeta,
};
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

/// Tell the user by notification, and keep the sound that goes with it. Owner: S8. JS:
/// `notificationManager` (`notification-manager.js`) and `testNotification` (`app.js:2352`).
///
/// Which slice calls what: S3 sends the new tasks through [`Notifier::dispatch`]. S4 sends the
/// help hint and runs the test on `Ctrl+Shift+N`. S9 applies the settings, reads the permission
/// and the audio state for its status rows, and keeps the custom sound.
pub trait Notifier {
    /// `notificationManager.init()`: bind the permission listeners, register the service worker,
    /// load the sounds. S9 calls it once the stored settings are applied, because the listeners
    /// need to know whether the person turned the automatic request off. Every call after the
    /// first gives the same answer.
    fn init(&self) -> LocalFuture<()>;
    /// `dispatchEvent`: fire and forget.
    fn dispatch(&self, event: &NotifyEvent);
    /// `sendNotification`: the channels that were tried, web first.
    fn send(
        &self,
        title: &str,
        message: &str,
        options: &NoticeOptions,
    ) -> LocalFuture<Vec<ChannelResult>>;
    /// `testNotification`: send the test notification and tell the user how it went.
    fn run_test(&self);
    /// `updateConfig`.
    fn update_config(&self, update: &ConfigUpdate);
    /// `getStatus`.
    fn status(&self) -> NotifyStatus;
    /// `requestPermission()` with its default, which needs a gesture: call it from a click
    /// handler.
    fn request_permission(&self) -> LocalFuture<bool>;
    /// `playSound(name)`. `None` plays the custom sound when there is one.
    fn play_sound(&self, name: Option<&str>) -> LocalFuture<bool>;
    /// `getCustomSoundMeta`.
    fn custom_sound_meta(&self) -> Option<SoundMeta>;
    /// `saveCustomSoundFromFile`.
    fn save_custom_sound(
        &self,
        file: Rc<dyn SoundFile>,
    ) -> LocalFuture<Result<SavedSound, SoundError>>;
    /// `clearCustomSound`.
    fn clear_custom_sound(&self);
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
/// (`multi_task.js:3930`) and `showNewTaskVisualHint`.
pub trait NewTaskHint {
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
/// (`multi_task.js:3575`). Added by S4, as a stand-in until S6 lands: S6 offers the two calls as
/// `ImagePage::composer_files` and `ImagePage::task_files`.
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

/// The byte counter under the answer box. Owner: S5. JS: `AIIA_FEEDBACK_CHAR_COUNTER.refresh()`
/// (`multi_task.js:422`). Same trait, name and slot as S5 gives it, so that the two copies merge
/// into one.
pub trait CounterControl {
    /// Count the answer again. The counter follows the `input` events of the answer box by itself.
    /// A caller that sets the text without such an event asks for this.
    fn refresh(&self);
}

/// Show a task, and ask for the focus of the answer box. Owner: S3. JS: `switchTask`
/// (`multi_task.js:2723`) and `requestFeedbackInputFocus` (`:4009`). Added by S4, which moves on
/// to the next task after an answer, as a stand-in until S3 lands: S3 offers `Tabs::switch` and
/// `ComposerPort::request_focus`.
pub trait TaskSwitcher {
    fn switch_to(&self, id: &TaskId);
    fn request_input_focus(&self);
}

/// The large picture. Owner: S6. JS: the `Escape` shortcut of `keyboard-shortcuts.js:199`, which
/// reads the class `show` of `#image-modal` and calls `closeImageModal`. Added by S4, as a
/// stand-in until S6 lands: S6 offers `ImagePage::close_modal`, which gives whether a view was in
/// the page.
pub trait ImageModal {
    fn is_open(&self) -> bool;
    fn close(&self);
}

/// "Insert code": read the clipboard and put the text into the answer box as a fenced code block.
/// Owner: S5. JS: `insertCodeFromClipboard` (`app.js:1341`). The button of the answer box starts it
/// by itself. The key Alt+C is bound by S4, which starts it through this seam. Same trait, name
/// and slot as S5 gives it, so that the two copies merge into one.
pub trait CodeInsert {
    fn insert_from_clipboard(&self);
}

/// How the tabs of one origin share the task stream. JS: `window.multiTaskModule.sseSharedMode`
/// (`multi_task.js:4161`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedMode {
    /// No channel: this tab holds its own stream.
    Direct,
    /// This tab holds the stream for the group.
    Leader,
    /// Another tab holds it and passes the events on.
    Follower,
}

impl SharedMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Leader => "leader",
            Self::Follower => "follower",
        }
    }
}

/// The live updates of the page: what the other slices ask of the driver of S2. Owner: S2.
/// JS: `refreshTasksList`, `fetchAndApplyTasks`, `loadTaskDetails`, `window.multiTaskModule`
/// and `window.suppressLocalConfigChangedEcho` (`multi_task.js:808-2315`, `:2891`, `:4146`).
///
/// A method that tells the board of a user action (`typed`, `switch_began`, `switch_settled`,
/// `clear_countdown`) returns once the effects of that action have run, and those effects may
/// call back into the hooks of [`BoardHooks`] before it returns.
pub trait Live {
    /// `refreshTasksList()`: read the task list now. The read starts when this is called. The
    /// future ends when the read has ended, so a caller that does not wait may drop it.
    fn refresh(&self) -> LocalFuture<()>;
    /// `fetchAndApplyTasks(reason)`.
    fn read(&self, reason: ReadReason);
    /// `loadTaskDetails(id)`: read `/api/tasks/{id}`, remember its options, and show it if the
    /// task is still the active one. The future ends when the request has ended. The `Details`
    /// seam of S7 may forward to it.
    fn load_details(&self, id: &TaskId) -> LocalFuture<()>;
    /// A key was pressed in the answer box (`handleRealtimeTextareaAutosave` of S3 calls it).
    fn typed(&self);
    /// `switchTask` began: the lock closes and the task becomes the active one. The board then
    /// asks the `Tabs` seam to park and load the composer, so `switchTask` must not do that too.
    fn switch_began(&self, id: &TaskId);
    /// The lock of the switch is over. A read that it held back is made now.
    fn switch_settled(&self);
    /// The server accepted the answer of a task: its countdown ends.
    fn clear_countdown(&self, id: &TaskId);
    /// `window.suppressLocalConfigChangedEcho(ms)`: the page saved the config and expects the
    /// echo of it. `None` is the standard 5 s.
    fn suppress_config_echo(&self, ms: Option<f64>);
    /// What the page keeps for the countdown of a task, for the tab of that task.
    fn countdown(&self, id: &TaskId) -> Option<CountdownView>;
    /// `isManualSwitching`.
    fn is_switching(&self) -> bool;
    /// `window.multiTaskModule.sseConnected`.
    fn sse_connected(&self) -> bool;
    /// `window.multiTaskModule.sseSharedMode`.
    fn shared_mode(&self) -> SharedMode;
    /// `refreshPageSafely()` (`app.js:2195`): reload the page, with the two fallbacks.
    fn refresh_page(&self);
    /// `showNoContentPage()` (`app.js:1128`): show the waiting page, and keep its buttons hidden
    /// while a hook says that the closed card is up. Added by S4. The closed card sits on that
    /// page, and the page is the driver's, so the card asks for it here and draws nothing twice.
    fn show_no_content_page(&self);
    /// `fetchFeedbackPromptsFresh()` (`multi_task.js:808`): read the prompts of the server and
    /// keep them in [`crate::AppCtx::prompts`], with the path of the config file. The request
    /// starts when this is called, and the future ends once the answer has been applied. A
    /// request that fails leaves the prompts that the page has. Added by S4, whose automatic
    /// answer asks for the resubmit prompt when the box is empty.
    fn fetch_prompts(&self) -> LocalFuture<()>;
}

/// What the board of S2 asks the slices that draw the page to do. Owner: S2. Each method stands
/// for one effect of `aiia_ui_core::board`. A slice implements the methods that concern it,
/// leaves the others to their empty default and adds the object with `HookHub::add`:
///
/// ```text
/// ctx.seams().hooks.add(Rc::new(MyHooks::new(ctx)));
/// ```
///
/// The driver calls every registered object for a method, in the order they were added. The
/// methods run inside the loop that carries out the effects of one input. A hook may call the
/// seams, [`Live`] included. Whatever it asks of the board is carried out before the call
/// returns.
pub trait BoardHooks {
    /// `Draw`: write the remaining seconds into the ring and the number of a task, and the dash
    /// offset of its circle (`tickTaskCountdown`). A task without a ring on screen is left alone.
    fn draw(&self, _id: &TaskId, _remaining: f64, _offset: f64) {}
    /// `AutoSubmit`: the countdown of a task has ended, so send the answer that
    /// `aiia_ui_core::countdown::auto_answer` chooses (`autoSubmitTask`).
    fn auto_submit(&self, _id: &TaskId) {}
    /// `ServiceAnswered`: a list came from a live service (`noteServiceAnswered`, `app.js:2187`).
    fn service_answered(&self) {}
    /// `RememberUnsent`: offer back what was typed for tasks that closed (`rememberUnsentText`).
    fn remember_unsent(&self, _removed: &[TaskId], _completed: &[TaskId]) {}
    /// `ShowRememberedOptions` (`showRememberedOptionsOfActiveTask`).
    fn show_remembered_options(&self) {}
    /// `ShowDetails`: show the prompt, the options and the placeholder of the task whose details
    /// came (`updateDescriptionDisplay`, `updateOptionsDisplay`, `updateFeedbackPlaceholder`).
    fn show_details(&self, _id: &TaskId, _task: &TaskDetail) {}
    /// `ApplyPendingFocus` (`maybeApplyPendingInputFocus`).
    fn apply_pending_focus(&self) {}
    /// `SwitchTask`: a link asked for this task, so switch to it (`switchTask(id)`).
    fn switch_task(&self, _id: &TaskId) {}
    /// What `window.__aiiaNotificationSettingsApplied` was: a future that ends when the
    /// notification settings are applied, or `None` when nothing is pending. A notice of the
    /// first list waits for it, for at most 3 s (`_afterNotificationSettings`).
    fn settings_applied(&self) -> Option<LocalFuture<()>> {
        None
    }

    /// `config.predefined_options` of `loadConfig` (`updateOptionsDisplay`).
    fn show_options(&self, _options: &[String], _defaults: &[bool]) {}
    /// Whether the card that says "service stopped" is on screen (`_closedCard`, `app.js:2052`).
    fn closed_card_up(&self) -> bool {
        false
    }
    /// `leaveClosedTerminalState()`: put the waiting page back, since a task is shown now.
    fn leave_closed_card(&self) {}
    /// `_syncHourglassPlayback()`: the page switched, so the hourglass plays or stops.
    fn page_switched(&self) {}
}

/// The objects that carry out the effects of the board, in the order that they were added.
#[derive(Default)]
pub struct HookHub {
    hooks: RefCell<Vec<Rc<dyn BoardHooks>>>,
}

impl HookHub {
    pub fn add(&self, hooks: Rc<dyn BoardHooks>) {
        self.hooks.borrow_mut().push(hooks);
    }

    pub fn len(&self) -> usize {
        self.hooks.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.hooks.borrow().is_empty()
    }

    /// Call `work` for each object. The list is copied first, so an object may add another
    /// while it runs.
    pub fn each(&self, mut work: impl FnMut(&dyn BoardHooks)) {
        let hooks: Vec<Rc<dyn BoardHooks>> = self.hooks.borrow().clone();
        for hook in &hooks {
            work(hook.as_ref());
        }
    }

    /// Whether any object answers `true`.
    pub fn any(&self, mut test: impl FnMut(&dyn BoardHooks) -> bool) -> bool {
        let hooks: Vec<Rc<dyn BoardHooks>> = self.hooks.borrow().clone();
        hooks.iter().any(|hook| test(hook.as_ref()))
    }

    /// The first future that an object gives.
    pub fn first_future(
        &self,
        mut ask: impl FnMut(&dyn BoardHooks) -> Option<LocalFuture<()>>,
    ) -> Option<LocalFuture<()>> {
        let hooks: Vec<Rc<dyn BoardHooks>> = self.hooks.borrow().clone();
        hooks.iter().find_map(|hook| ask(hook.as_ref()))
    }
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
    pub shortcuts: Rc<dyn Shortcuts>,
    pub theme: Rc<dyn ThemeControl>,
    pub help: Rc<dyn ShortcutHelp>,
    pub animations: Rc<dyn Animations>,
    /// Owner: S2.
    pub live: Rc<dyn Live>,
    /// The hooks of the board. A slice adds its own with [`HookHub::add`].
    pub hooks: Rc<HookHub>,
    /// Stand-in until S6 lands.
    pub answer_images: Rc<dyn AnswerImages>,
    /// S5 gives this slot the same name.
    pub counter: Rc<dyn CounterControl>,
    /// Stand-in until S3 lands.
    pub task_switcher: Rc<dyn TaskSwitcher>,
    /// Stand-in until S6 lands.
    pub image_modal: Rc<dyn ImageModal>,
    /// S5 gives this slot the same name.
    pub code_insert: Rc<dyn CodeInsert>,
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
            shortcuts: Rc::new(doubles::RecordingShortcuts::default()),
            theme: Rc::new(doubles::RecordingThemeControl::default()),
            help: Rc::new(doubles::RecordingShortcutHelp::default()),
            animations: Rc::new(doubles::RecordingAnimations::default()),
            live: Rc::new(doubles::RecordingLive::default()),
            hooks: Rc::new(HookHub::default()),
            answer_images: Rc::new(doubles::FakeAnswerImages::default()),
            counter: Rc::new(doubles::RecordingCounter::default()),
            task_switcher: Rc::new(doubles::RecordingTaskSwitcher::default()),
            image_modal: Rc::new(doubles::FakeImageModal::default()),
            code_insert: Rc::new(doubles::RecordingCodeInsert::default()),
        }
    }
}

/// Test doubles for the seams. Each records what it was asked, and the ones that answer questions
/// answer from what a test put in. They are always compiled. A page that never names one does
/// not carry it, because the linker drops what nothing uses.
pub mod doubles {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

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
        /// How often the task page's message was asked to hide.
        pub hides: Cell<u32>,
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

    /// Records what it is told. Its answers are fixed: nothing is shown, no sound plays, the
    /// permission is `default`, and a chosen sound is refused unless a test sets one to keep.
    #[derive(Default)]
    pub struct RecordingNotifier {
        pub events: RefCell<Vec<NotifyEvent>>,
        pub sent: RefCell<Vec<(String, String, NoticeOptions)>>,
        pub updates: RefCell<Vec<ConfigUpdate>>,
        pub calls: Calls,
        pub custom_sound: RefCell<Option<SoundMeta>>,
    }

    impl Notifier for RecordingNotifier {
        fn init(&self) -> LocalFuture<()> {
            self.calls.push("init");
            Box::pin(std::future::ready(()))
        }

        fn dispatch(&self, event: &NotifyEvent) {
            self.events.borrow_mut().push(event.clone());
        }

        fn send(
            &self,
            title: &str,
            message: &str,
            options: &NoticeOptions,
        ) -> LocalFuture<Vec<ChannelResult>> {
            self.sent
                .borrow_mut()
                .push((title.to_owned(), message.to_owned(), options.clone()));
            Box::pin(std::future::ready(Vec::new()))
        }

        fn run_test(&self) {
            self.calls.push("run_test");
        }

        fn update_config(&self, update: &ConfigUpdate) {
            self.updates.borrow_mut().push(update.clone());
        }

        fn status(&self) -> NotifyStatus {
            NotifyStatus {
                supported: true,
                permission: Permission::Default,
                service_worker_registered: false,
                audio_state: None,
            }
        }

        fn request_permission(&self) -> LocalFuture<bool> {
            self.calls.push("request_permission");
            Box::pin(std::future::ready(false))
        }

        fn play_sound(&self, name: Option<&str>) -> LocalFuture<bool> {
            self.calls
                .push(format!("play_sound {}", name.unwrap_or("-")));
            Box::pin(std::future::ready(false))
        }

        fn custom_sound_meta(&self) -> Option<SoundMeta> {
            self.custom_sound.borrow().clone()
        }

        fn save_custom_sound(
            &self,
            file: Rc<dyn SoundFile>,
        ) -> LocalFuture<Result<SavedSound, SoundError>> {
            self.calls
                .push(format!("save_custom_sound {}", file.name()));
            Box::pin(std::future::ready(Err(SoundError::ReadFailed)))
        }

        fn clear_custom_sound(&self) {
            self.calls.push("clear_custom_sound");
            *self.custom_sound.borrow_mut() = None;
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

    /// Counts the requests to count the answer again.
    #[derive(Debug, Default)]
    pub struct RecordingCounter {
        pub refreshed: Cell<u32>,
    }

    impl CounterControl for RecordingCounter {
        fn refresh(&self) {
            self.refreshed.set(self.refreshed.get() + 1);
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

    /// Counts the requests to insert code from the clipboard.
    #[derive(Debug, Default)]
    pub struct RecordingCodeInsert {
        pub asked: Cell<u32>,
    }

    impl CodeInsert for RecordingCodeInsert {
        fn insert_from_clipboard(&self) {
            self.asked.set(self.asked.get() + 1);
        }
    }

    /// The live updates, as a test sets them: the calls it saw and the answers it was told to
    /// give.
    #[derive(Debug, Default)]
    pub struct RecordingLive {
        pub calls: Calls,
        pub countdowns: RefCell<HashMap<TaskId, CountdownView>>,
        pub switching: Cell<bool>,
        pub connected: Cell<bool>,
        pub follower: Cell<bool>,
    }

    impl Live for RecordingLive {
        fn refresh(&self) -> LocalFuture<()> {
            self.calls.push("refresh");
            Box::pin(std::future::ready(()))
        }

        fn read(&self, reason: ReadReason) {
            self.calls.push(format!("read {reason:?}"));
        }

        fn load_details(&self, id: &TaskId) -> LocalFuture<()> {
            self.calls.push(format!("load_details {id}"));
            Box::pin(std::future::ready(()))
        }

        fn typed(&self) {
            self.calls.push("typed");
        }

        fn switch_began(&self, id: &TaskId) {
            self.calls.push(format!("switch_began {id}"));
        }

        fn switch_settled(&self) {
            self.calls.push("switch_settled");
        }

        fn clear_countdown(&self, id: &TaskId) {
            self.calls.push(format!("clear_countdown {id}"));
        }

        fn suppress_config_echo(&self, ms: Option<f64>) {
            self.calls.push(format!("suppress_config_echo {ms:?}"));
        }

        fn countdown(&self, id: &TaskId) -> Option<CountdownView> {
            self.countdowns.borrow().get(id).copied()
        }

        fn is_switching(&self) -> bool {
            self.switching.get()
        }

        fn sse_connected(&self) -> bool {
            self.connected.get()
        }

        fn shared_mode(&self) -> SharedMode {
            if self.follower.get() {
                SharedMode::Follower
            } else {
                SharedMode::Direct
            }
        }

        fn refresh_page(&self) {
            self.calls.push("refresh_page");
        }

        fn show_no_content_page(&self) {
            self.calls.push("show_no_content_page");
        }

        fn fetch_prompts(&self) -> LocalFuture<()> {
            self.calls.push("fetch_prompts");
            Box::pin(std::future::ready(()))
        }
    }

    /// A future that is pending while its flag is down.
    pub struct Gate(pub Rc<Cell<bool>>);

    impl Future for Gate {
        type Output = ();

        fn poll(
            self: Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Self::Output> {
            if self.0.get() {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        }
    }

    /// Hooks that write each call as a short line, and answer the questions from what a test
    /// set.
    #[derive(Debug, Default)]
    pub struct RecordingHooks {
        pub calls: Calls,
        /// The answer of `closed_card_up`.
        pub closed_card: Cell<bool>,
        /// When set, `settings_applied` gives a future that waits for this flag.
        pub settings_gate: RefCell<Option<Rc<Cell<bool>>>>,
    }

    impl BoardHooks for RecordingHooks {
        fn draw(&self, id: &TaskId, remaining: f64, offset: f64) {
            self.calls.push(format!("draw {id} {remaining} {offset}"));
        }

        fn auto_submit(&self, id: &TaskId) {
            self.calls.push(format!("auto_submit {id}"));
        }

        fn service_answered(&self) {
            self.calls.push("service_answered");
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

        fn show_remembered_options(&self) {
            self.calls.push("show_remembered_options");
        }

        fn show_details(&self, id: &TaskId, task: &TaskDetail) {
            self.calls
                .push(format!("show_details {id} {}", task.prompt));
        }

        fn apply_pending_focus(&self) {
            self.calls.push("apply_pending_focus");
        }

        fn switch_task(&self, id: &TaskId) {
            self.calls.push(format!("switch_task {id}"));
        }

        fn settings_applied(&self) -> Option<LocalFuture<()>> {
            self.calls.push("settings_applied");
            let gate = self.settings_gate.borrow().clone()?;
            Some(Box::pin(Gate(gate)))
        }

        fn show_options(&self, options: &[String], defaults: &[bool]) {
            self.calls
                .push(format!("show_options {} {}", options.len(), defaults.len()));
        }

        fn closed_card_up(&self) -> bool {
            self.closed_card.get()
        }

        fn leave_closed_card(&self) {
            self.calls.push("leave_closed_card");
        }

        fn page_switched(&self) {
            self.calls.push("page_switched");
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
        seams.tabs.render();
        seams.composer.focus();
        seams.status.hide_inline();
        seams.counter.refresh();
        seams.code_insert.insert_from_clipboard();
        seams.task_switcher.request_input_focus();
        assert!(!seams.image_modal.is_open());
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
    fn the_images_double_answers_from_what_a_test_set() {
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
    fn a_status_without_a_toast_of_its_own_shows_a_success_message() {
        struct Plain(RefCell<Vec<(String, StatusKind)>>);
        impl Status for Plain {
            fn status(&self, message: &str, kind: StatusKind) {
                self.0.borrow_mut().push((message.to_owned(), kind));
            }
        }
        let plain = Plain(RefCell::default());
        plain.toast("saved", 4000);
        assert_eq!(
            *plain.0.borrow(),
            [("saved".to_owned(), StatusKind::Success)]
        );

        let recording = RecordingStatus::default();
        recording.toast("saved", 4000);
        assert_eq!(*recording.toasts.borrow(), [("saved".to_owned(), 4000)]);
        assert!(recording.messages.borrow().is_empty());
    }

    #[test]
    fn the_hook_hub_asks_every_object_in_order_and_takes_the_first_future() {
        let hub = HookHub::default();
        assert!(hub.is_empty());
        assert!(hub.first_future(|hooks| hooks.settings_applied()).is_none());

        let quiet = Rc::new(RecordingHooks::default());
        let waiting = Rc::new(RecordingHooks::default());
        *waiting.settings_gate.borrow_mut() = Some(Rc::new(std::cell::Cell::new(false)));
        hub.add(quiet.clone());
        hub.add(waiting.clone());
        assert_eq!(hub.len(), 2);

        hub.each(|hooks| hooks.service_answered());
        assert_eq!(quiet.calls.all(), ["service_answered"]);
        assert_eq!(waiting.calls.all(), ["service_answered"]);

        assert!(!hub.any(|hooks| hooks.closed_card_up()));
        waiting.closed_card.set(true);
        assert!(hub.any(|hooks| hooks.closed_card_up()));

        assert!(hub.first_future(|hooks| hooks.settings_applied()).is_some());
        assert_eq!(
            quiet.calls.all(),
            ["service_answered", "settings_applied"],
            "the object without a future was asked first"
        );
    }

    #[test]
    fn an_object_may_add_another_to_the_hub_while_the_hub_calls_it() {
        let hub = Rc::new(HookHub::default());
        let late = Rc::new(RecordingHooks::default());
        struct Adder {
            hub: Rc<HookHub>,
            late: Rc<RecordingHooks>,
        }
        impl BoardHooks for Adder {
            fn service_answered(&self) {
                self.hub.add(self.late.clone());
            }
        }
        hub.add(Rc::new(Adder {
            hub: Rc::clone(&hub),
            late: Rc::clone(&late),
        }));
        hub.each(|hooks| hooks.service_answered());
        assert_eq!(hub.len(), 2);
        assert!(
            late.calls.is_empty(),
            "the list was copied before the call, so the new object waits for the next one"
        );
        hub.each(|hooks| hooks.page_switched());
        assert_eq!(late.calls.all(), ["page_switched"]);
    }

    #[test]
    fn the_live_double_records_its_calls_and_answers_from_what_a_test_set() {
        let live = RecordingLive::default();
        live.read(ReadReason::Manual);
        live.typed();
        live.suppress_config_echo(None);
        live.suppress_config_echo(Some(1200.0));
        live.switch_began(&TaskId::from("b"));
        live.switch_settled();
        live.clear_countdown(&TaskId::from("b"));
        live.refresh_page();
        live.show_no_content_page();
        drop(live.fetch_prompts());
        assert_eq!(
            live.calls.all(),
            [
                "read Manual",
                "typed",
                "suppress_config_echo None",
                "suppress_config_echo Some(1200.0)",
                "switch_began b",
                "switch_settled",
                "clear_countdown b",
                "refresh_page",
                "show_no_content_page",
                "fetch_prompts",
            ]
        );
        assert!(!live.sse_connected());
        live.connected.set(true);
        assert!(live.sse_connected());
        assert_eq!(live.shared_mode(), SharedMode::Direct);
        live.follower.set(true);
        assert_eq!(live.shared_mode(), SharedMode::Follower);
        assert_eq!(live.shared_mode().as_str(), "follower");
        assert_eq!(SharedMode::Leader.as_str(), "leader");
        assert!(!live.is_switching());
        live.switching.set(true);
        assert!(live.is_switching());
        let view = CountdownView {
            remaining: 5.0,
            timeout: 10.0,
        };
        live.countdowns.borrow_mut().insert(TaskId::from("b"), view);
        assert_eq!(live.countdown(&TaskId::from("b")), Some(view));
        assert_eq!(live.countdown(&TaskId::from("c")), None);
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
    fn the_stand_in_doubles_keep_what_reaches_them() {
        let switcher = RecordingTaskSwitcher::default();
        switcher.switch_to(&TaskId::from("b"));
        switcher.request_input_focus();
        assert_eq!(switcher.calls.all(), ["switch_to b", "request_input_focus"]);

        let modal = FakeImageModal::default();
        modal.open.set(true);
        modal.close();
        assert!(!modal.is_open());
        assert_eq!(modal.closed.get(), 1);

        let counter = RecordingCounter::default();
        counter.refresh();
        assert_eq!(counter.refreshed.get(), 1);

        let insert = RecordingCodeInsert::default();
        insert.insert_from_clipboard();
        assert_eq!(insert.asked.get(), 1);

        let status = RecordingStatus::default();
        status.hide_inline();
        assert_eq!(status.hides.get(), 1);
    }
}
