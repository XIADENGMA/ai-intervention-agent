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

/// Turn Markdown into the page. Owner: S7. JS: `renderMarkdownContent` (`app.js:604`) and
/// `updateDescriptionDisplay` (`multi_task.js:2955`).
pub trait Render {
    /// `renderMarkdownContent(target, text, true)`. The paint waits for the next frame.
    fn markdown_into(&self, target: &web_sys::Element, text: &str);
    /// `updateDescriptionDisplay(prompt)`: paint `#description` at once.
    ///
    /// Slice S7 added this method. `switchTask` calls it with the prompt of the cached task before
    /// the details arrive, and `slices.md` lists only the call that waits for the frame. The two
    /// calls skip on different marks, so one cannot stand in for the other.
    fn show_prompt(&self, prompt: &str);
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
/// help hint and runs the test on `Ctrl+Shift+N`. S9 does not use this seam. It applies the
/// settings, reads the permission and the audio state for its status rows, and keeps the custom
/// sound through [`NotifyControl`].
pub trait Notifier {
    /// `notificationManager.init()`: bind the permission listeners, register the service worker,
    /// load the sounds. S8 calls it once the stored settings are applied (the
    /// [`SettingsApplied`] seam), because the listeners need to know whether the person turned
    /// the automatic request off. Every call after the first gives the same answer.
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

/// A request to focus the feedback box that arrived before the details of the task did. Owner:
/// S3. JS: `maybeApplyPendingInputFocus` (`multi_task.js:4013`).
///
/// Slice S7 added this seam, for the end of `loadTaskDetails`. The old call reads
/// `window.__aiiaFocusInputRequestAtMs` and clears it, so the owner decides whether the request
/// is still fresh.
pub trait FocusRequests {
    fn apply_pending(&self);
}

/// The large view of a picture. Owner: S6. JS: `openImageModal(src, alt, undefined, { source:
/// "prompt" })` and `closeImageModalFromPrompt` (`image-upload.js:1520`, `:1608`).
///
/// Slice S7 added this seam. A picture of the agent's message opens in the same viewer as a
/// picture the user attached, and only the viewer knows which of the two it shows.
pub trait ImageViewer {
    /// Open the picture of the message. Gives `false` when the page has no viewer to open.
    fn open_from_prompt(&self, src: &str, alt: &str) -> bool;
    /// Close the viewer when it shows a picture of the message, and leave an attached picture
    /// alone. Gives whether it closed one.
    fn close_from_prompt(&self) -> bool;
}

/// The pictures of the composer. Owner: S6. JS: `collectImagesForTask` (`multi_task.js:3575`).
pub trait Images {
    fn collect(&self, id: &TaskId) -> Vec<ImageItem>;
    fn clear(&self);
    fn count(&self) -> usize;
    /// The pictures of the composer as the Submit button sends them, once none is being
    /// shrunk. JS: `waitForImageProcessing(selectedImages)` (`app.js:1859`). The list keeps the
    /// place of every picture: one that has no file, or that the wait dropped, is `None`, and the
    /// form names each file by its place, `image_<index>`. Added by S4, which sends the answer.
    fn composer_files(&self) -> LocalFuture<Vec<Option<FilePart>>>;
    /// The pictures that go out with the answer of a task whose countdown ended, once none is
    /// being shrunk. JS: `waitForImageProcessing` over `collectImagesForTask` (`multi_task.js:3536`,
    /// `:3575`). Only the pictures that have a file, in order, so the places are dense. Added by S4.
    fn task_files(&self, id: &TaskId) -> LocalFuture<Vec<FilePart>>;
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
///
/// The board of S2 runs the countdowns, and it starts one itself when its own read of the details
/// arrives. S4 draws the ring and sends the automatic answer through [`BoardHooks`], and ends a
/// countdown through [`Live::clear_countdown`]. This seam is left for the one caller that goes
/// round the board, the `DetailsLoader` of S7. When `Details::load` forwards to
/// [`Live::load_details`], as the note of that method says, nothing calls it and it goes.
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

/// The option boxes above the answer box and the placeholder of the answer box. Owner: S5. JS:
/// `updateOptionsDisplay`, `rememberTaskOptionSet`, `showRememberedOptionsOfActiveTask` and
/// `updateFeedbackPlaceholder` (`multi_task.js:3107`, `:2861`, `:2872`, `:3079`).
///
/// The implementation reads the active task, the task list and the saved ticks of the task from
/// [`crate::AppCtx`] when it runs, and keeps no copy of them.
pub trait OptionsView {
    /// Draw the boxes of the active task. The boxes that are on screen for the same options stay,
    /// with the ticks that the reader made. `defaults` marks the options that the AI recommends.
    fn show(&self, options: &[String], defaults: &[bool]);
    /// Keep the options of a task, so that a switch to that task can show its boxes before its
    /// details arrive. A task that is not in the list, or is completed, is not remembered.
    fn remember(&self, id: &TaskId, options: &[String], defaults: &[bool]);
    /// Right after the active task changed: show the options that were remembered for it, or no
    /// boxes until its details come.
    fn show_remembered(&self);
    /// Put the placeholder of the task in the answer box. `None` or a blank text gives the
    /// translated default, which a change of language translates again.
    fn placeholder(&self, custom: Option<&str>);
}

/// The byte counter under the answer box. Owner: S5. JS: `AIIA_FEEDBACK_CHAR_COUNTER.refresh()`
/// (`multi_task.js:422`).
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

/// "Insert code": read the clipboard and put the text into the answer box as a fenced code block.
/// Owner: S5. JS: `insertCodeFromClipboard` (`app.js:1341`). The button of the answer box starts it
/// by itself. The key Alt+C is bound by S4, which starts it through this seam.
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
    /// Not an effect of the board. `switchTask` of S3 calls it when the task that the reader
    /// chose has a prompt in the list, so the prompt and the placeholder show before the details
    /// come (`updateDescriptionDisplay`, `updateFeedbackPlaceholder`). The options stay as they
    /// are.
    fn show_cached(&self, _task: &Task) {}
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
    pub focus: Rc<dyn FocusRequests>,
    pub viewer: Rc<dyn ImageViewer>,
    pub images: Rc<dyn Images>,
    pub shortcuts: Rc<dyn Shortcuts>,
    pub theme: Rc<dyn ThemeControl>,
    pub help: Rc<dyn ShortcutHelp>,
    pub animations: Rc<dyn Animations>,
    pub notify_control: Rc<dyn NotifyControl>,
    pub settings_applied: Rc<dyn SettingsApplied>,
    pub options: Rc<dyn OptionsView>,
    pub counter: Rc<dyn CounterControl>,
    pub code_insert: Rc<dyn CodeInsert>,
    pub countdown: Rc<dyn Countdown>,
    /// Owner: S2.
    pub live: Rc<dyn Live>,
    /// The hooks of the board. A slice adds its own with [`HookHub::add`].
    pub hooks: Rc<HookHub>,
    /// Stand-in until S3 lands.
    pub task_switcher: Rc<dyn TaskSwitcher>,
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
            focus: Rc::new(doubles::RecordingFocus::default()),
            viewer: Rc::new(doubles::FakeImageViewer::default()),
            images: Rc::new(doubles::FakeImages::default()),
            shortcuts: Rc::new(doubles::RecordingShortcuts::default()),
            theme: Rc::new(doubles::RecordingThemeControl::default()),
            help: Rc::new(doubles::RecordingShortcutHelp::default()),
            animations: Rc::new(doubles::RecordingAnimations::default()),
            notify_control: Rc::new(doubles::FakeNotifyControl::default()),
            settings_applied: Rc::new(doubles::ReadyApplied),
            options: Rc::new(doubles::RecordingOptions::default()),
            counter: Rc::new(doubles::RecordingCounter::default()),
            code_insert: Rc::new(doubles::RecordingCodeInsert::default()),
            countdown: Rc::new(doubles::FakeCountdown::default()),
            live: Rc::new(doubles::RecordingLive::default()),
            hooks: Rc::new(HookHub::default()),
            task_switcher: Rc::new(doubles::RecordingTaskSwitcher::default()),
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

    /// Answers with the key, or with the text a test set for it. When the caller gives arguments,
    /// the `{{name}}` fillers of the text are filled, as `t(key, params)` of the page does.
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

        fn t(&self, key: &str, args: Option<&Args>) -> String {
            let text = self
                .texts
                .borrow()
                .get(key)
                .cloned()
                .unwrap_or_else(|| key.to_owned());
            match args {
                Some(args) => {
                    let params: aiia_ui_core::i18n::Params = args
                        .iter()
                        .map(|(name, value)| {
                            (name.clone(), aiia_ui_core::jscompat::JsValue::from(value))
                        })
                        .collect();
                    aiia_ui_core::i18n::interpolate_mustache(&text, Some(&params))
                }
                None => text,
            }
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
        pub prompts: RefCell<Vec<String>>,
    }

    impl Render for RecordingRender {
        fn markdown_into(&self, _target: &web_sys::Element, text: &str) {
            self.texts.borrow_mut().push(text.to_owned());
        }

        fn show_prompt(&self, prompt: &str) {
            self.prompts.borrow_mut().push(prompt.to_owned());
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

    /// A task, with the options that were kept for it and the marks of the recommended ones.
    pub type RememberedSet = (TaskId, Vec<String>, Vec<bool>);

    /// Records what the details of a task asked of the option boxes: the options and the
    /// placeholder that it showed, and the set that it kept. `order` holds the names of the calls
    /// in the order they came. The call that switches to a task is not what the details make, so
    /// it is only counted.
    #[derive(Debug, Default)]
    pub struct ShownOptions {
        pub shown: RefCell<Vec<(Vec<String>, Vec<bool>)>>,
        pub placeholders: RefCell<Vec<Option<String>>>,
        pub remembered: RefCell<Vec<RememberedSet>>,
        pub show_remembered_calls: Cell<u32>,
        pub order: RefCell<Vec<&'static str>>,
    }

    impl OptionsView for ShownOptions {
        fn show(&self, options: &[String], defaults: &[bool]) {
            self.order.borrow_mut().push("show");
            self.shown
                .borrow_mut()
                .push((options.to_vec(), defaults.to_vec()));
        }

        fn remember(&self, id: &TaskId, options: &[String], defaults: &[bool]) {
            self.order.borrow_mut().push("remember");
            self.remembered
                .borrow_mut()
                .push((id.clone(), options.to_vec(), defaults.to_vec()));
        }

        fn show_remembered(&self) {
            self.order.borrow_mut().push("show_remembered");
            self.show_remembered_calls
                .set(self.show_remembered_calls.get() + 1);
        }

        fn placeholder(&self, placeholder: Option<&str>) {
            self.order.borrow_mut().push("placeholder");
            self.placeholders
                .borrow_mut()
                .push(placeholder.map(str::to_owned));
        }
    }

    /// Counts the times that a pending focus request was applied.
    #[derive(Debug, Default)]
    pub struct RecordingFocus {
        pub applied: Cell<u32>,
    }

    impl FocusRequests for RecordingFocus {
        fn apply_pending(&self) {
            self.applied.set(self.applied.get() + 1);
        }
    }

    /// A viewer that keeps what it was asked to open. It opens whatever it is given, unless a
    /// test says the page has no viewer.
    #[derive(Debug)]
    pub struct FakeImageViewer {
        pub opened: RefCell<Vec<(String, String)>>,
        pub closed: Cell<u32>,
        /// What `open_from_prompt` answers.
        pub available: Cell<bool>,
        /// Whether a picture of the message is on view, which `close_from_prompt` answers.
        pub showing_prompt: Cell<bool>,
    }

    impl Default for FakeImageViewer {
        fn default() -> Self {
            Self {
                opened: RefCell::default(),
                closed: Cell::new(0),
                available: Cell::new(true),
                showing_prompt: Cell::new(false),
            }
        }
    }

    impl ImageViewer for FakeImageViewer {
        fn open_from_prompt(&self, src: &str, alt: &str) -> bool {
            if !self.available.get() {
                return false;
            }
            self.opened
                .borrow_mut()
                .push((src.to_owned(), alt.to_owned()));
            self.showing_prompt.set(true);
            true
        }

        fn close_from_prompt(&self) -> bool {
            if !self.showing_prompt.replace(false) {
                return false;
            }
            self.closed.set(self.closed.get() + 1);
            true
        }
    }

    /// Pictures by task, as a test set them. The files that the Submit button sends are separate:
    /// `files` are the ones of the composer and `files_by_task` the ones of each task.
    #[derive(Debug, Default)]
    pub struct FakeImages {
        pub by_task: RefCell<HashMap<TaskId, Vec<ImageItem>>>,
        pub cleared: Cell<u32>,
        pub files: RefCell<Vec<Option<FilePart>>>,
        pub files_by_task: RefCell<HashMap<TaskId, Vec<FilePart>>>,
        pub calls: Calls,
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

        fn composer_files(&self) -> LocalFuture<Vec<Option<FilePart>>> {
            self.calls.push("composer_files");
            Box::pin(std::future::ready(self.files.borrow().clone()))
        }

        fn task_files(&self, id: &TaskId) -> LocalFuture<Vec<FilePart>> {
            self.calls.push(format!("task_files {id}"));
            let files = self
                .files_by_task
                .borrow()
                .get(id)
                .cloned()
                .unwrap_or_default();
            Box::pin(std::future::ready(files))
        }

        fn current(&self) -> Vec<ImageItem> {
            self.shown.borrow().clone()
        }

        fn replace(&self, images: &[ImageItem]) {
            *self.shown.borrow_mut() = images.to_vec();
        }
    }

    /// The countdown seam, as a test sees it: what was started and stopped, and which tasks may
    /// not ask for more time.
    #[derive(Debug, Default)]
    pub struct FakeCountdown {
        pub calls: Calls,
        pub blocked: RefCell<std::collections::HashSet<TaskId>>,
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

    /// What a test runs when the window of the config echo is asked for, to see what else had
    /// happened by then.
    pub struct EchoProbe(pub Box<dyn Fn(Option<f64>)>);

    impl std::fmt::Debug for EchoProbe {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("EchoProbe")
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

    /// The live updates, as a test sets them: the calls it saw and the answers it was told to
    /// give.
    #[derive(Debug, Default)]
    pub struct RecordingLive {
        pub calls: Calls,
        pub countdowns: RefCell<HashMap<TaskId, CountdownView>>,
        pub switching: Cell<bool>,
        pub connected: Cell<bool>,
        pub follower: Cell<bool>,
        /// Runs inside `suppress_config_echo`, after the call is recorded.
        pub on_echo: RefCell<Option<EchoProbe>>,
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
            if let Some(probe) = self.on_echo.borrow().as_ref() {
                (probe.0)(ms);
            }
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

        fn show_cached(&self, task: &Task) {
            self.calls.push(format!("show_cached {}", task.task_id));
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

    /// Records the calls of the option boxes, in order, with their data.
    #[derive(Debug, Default)]
    pub struct RecordingOptions {
        pub calls: Calls,
    }

    impl OptionsView for RecordingOptions {
        fn show(&self, options: &[String], defaults: &[bool]) {
            self.calls.push(format!("show {options:?} {defaults:?}"));
        }

        fn remember(&self, id: &TaskId, options: &[String], defaults: &[bool]) {
            self.calls
                .push(format!("remember {id} {options:?} {defaults:?}"));
        }

        fn show_remembered(&self) {
            self.calls.push("show_remembered");
        }

        fn placeholder(&self, custom: Option<&str>) {
            self.calls.push(format!("placeholder {custom:?}"));
        }
    }

    /// Counts the refreshes of the byte counter.
    #[derive(Debug, Default)]
    pub struct RecordingCounter {
        pub refreshed: Cell<u32>,
    }

    impl CounterControl for RecordingCounter {
        fn refresh(&self) {
            self.refreshed.set(self.refreshed.get() + 1);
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
        seams.countdown.stop(&TaskId::from("a"));
        assert!(!seams.countdown.extend_blocked(&TaskId::from("a")));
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

        assert!(images.current().is_empty());
        images.replace(&[ImageItem::default(), ImageItem::default()]);
        assert_eq!(images.current().len(), 2);
        images.replace(&[]);
        assert!(images.current().is_empty());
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
    fn the_options_focus_and_viewer_doubles_record_what_they_get() {
        let seams = Seams::doubles();
        seams.options.show(&["a".to_owned()], &[true]);
        seams.options.placeholder(None);
        seams.focus.apply_pending();
        assert!(!seams.viewer.close_from_prompt(), "nothing is open");
        assert!(seams.viewer.open_from_prompt("/a.png", "alt"));

        let options = ShownOptions::default();
        options.show(&["x".to_owned(), "y".to_owned()], &[false, true]);
        options.placeholder(Some("say it"));
        options.placeholder(None);
        assert_eq!(
            *options.shown.borrow(),
            [(vec!["x".to_owned(), "y".to_owned()], vec![false, true])]
        );
        assert_eq!(
            *options.placeholders.borrow(),
            [Some("say it".to_owned()), None]
        );

        let focus = RecordingFocus::default();
        focus.apply_pending();
        focus.apply_pending();
        assert_eq!(focus.applied.get(), 2);

        let viewer = FakeImageViewer::default();
        assert!(viewer.open_from_prompt("/b.png", ""));
        assert!(viewer.close_from_prompt());
        assert!(!viewer.close_from_prompt(), "closed once");
        viewer.available.set(false);
        assert!(!viewer.open_from_prompt("/c.png", ""));
        assert_eq!(
            *viewer.opened.borrow(),
            [("/b.png".to_owned(), String::new())]
        );
        assert_eq!(viewer.closed.get(), 1);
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
    fn the_stand_in_doubles_keep_what_reaches_them() {
        let switcher = RecordingTaskSwitcher::default();
        switcher.switch_to(&TaskId::from("b"));
        switcher.request_input_focus();
        assert_eq!(switcher.calls.all(), ["switch_to b", "request_input_focus"]);

        let status = RecordingStatus::default();
        status.hide_inline();
        assert_eq!(status.hides.get(), 1);
    }

    #[test]
    fn a_page_without_a_settings_dialog_is_applied_from_the_start() {
        use futures_util::FutureExt;

        let applied = Seams::doubles().settings_applied;
        assert!(applied.is_applied());
        assert_eq!(applied.wait().now_or_never(), Some(()));
    }

    #[test]
    fn the_composer_doubles_keep_their_calls_in_order() {
        let options = RecordingOptions::default();
        options.show(&["a".to_owned(), "b".to_owned()], &[true]);
        options.remember(&TaskId::from("t1"), &["a".to_owned()], &[]);
        options.show_remembered();
        options.placeholder(Some("Say it"));
        options.placeholder(None);
        assert_eq!(
            options.calls.all(),
            [
                "show [\"a\", \"b\"] [true]",
                "remember t1 [\"a\"] []",
                "show_remembered",
                "placeholder Some(\"Say it\")",
                "placeholder None",
            ]
        );

        let seams = Seams::doubles();
        seams.counter.refresh();
        seams.code_insert.insert_from_clipboard();
        seams.code_insert.insert_from_clipboard();
        let counter = RecordingCounter::default();
        counter.refresh();
        counter.refresh();
        assert_eq!(counter.refreshed.get(), 2);
        let insert = RecordingCodeInsert::default();
        insert.insert_from_clipboard();
        assert_eq!(insert.asked.get(), 1);
    }
}
