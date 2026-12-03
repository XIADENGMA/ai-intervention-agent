# API map: ui-s4-submit (slice S4)

JavaScript sources of S4: `multi_task.js:3221-3842`, `app.js:1717-2194`, `app.js:2220-2276`,
`app.js:2378-2459`, `keyboard-shortcuts.js` and `feedback_submit_mode.js` (all). The constants and the flags
that these ranges use sit near the top of `multi_task.js` (lines 120-149). They are mapped here too.
Rust: `aiia-ui-core::{submit, countdown, shortcuts}` (the rules, pure and with time as an argument) and
`aiia-ui::{submit, countdown_ui, closed_card, shortcuts_ui}` (the page).

Every row is ported and checked against the old script, unless the Rust column says `dropped` or `none`. The Notes
column gives the reason for a drop and the quirks of a port. Other slices reach a piece through `AppCtx::seams()`
where the Rust column names a seam. The branch holds the merge of S2, S5, S6, S7, S8, S9 and S10. S3 (tabs and the
answer box) is not in the base yet, so `TaskSwitcher` stays a stand-in of S4. The browser results are in
`docs/rust-rewrite/frontend/evidence/ui-s4-submit.md`.

## What S4 gives the page

| Piece | Rust | Started by |
| --- | --- | --- |
| Submit button and the answer of a countdown | `aiia_ui::submit::{Submit, WebAnswerView}` | `registry::INITS` step `submit` |
| Ring, extension and automatic answer | `aiia_ui::countdown_ui::{CountdownUi, WebCountdownView}`, an object for `BoardHooks` (`draw`, `auto_submit`) | step `submit` |
| Close button and the card of a stopped service | `aiia_ui::closed_card::{ClosedCard, WebCardView}`, an object for `BoardHooks` (`service_answered`, `closed_card_up`, `leave_closed_card`) | step `submit` |
| Keys of the page, the box and the mode select | `aiia_ui::shortcuts_ui::{ShortcutsUi, WebKeysView}`, the seam `Shortcuts` | step `submit` |

S4 adds one step to `registry::INITS`, `submit`, at the comment `// S4 countdown, submit and shortcuts`. The step
makes the four parts, binds `#submit-btn`, `#close-btn`, the three key listeners on the document, the box (keys and
the `input` stamp of the typing hold) and `#feedback-submit-mode-select`, fills the slot `shortcuts`, and adds the two
hook objects with `HookHub::add`. Each part keeps its listeners in the context, which drops them when the page goes.
A `Lifetime` guard ends the requests that are still on their way.

S4 runs no timer of its own. The driver of S2 owns the one ticker of 1000 ms and calls the hooks. `CountdownUi` is what
`BoardHooks::draw` and `BoardHooks::auto_submit` call, and `ClosedCard` is what the three card hooks call.

Each part sits behind a small trait (`AnswerView`, `CountdownView`, `CardView`, `KeysView`). The `Web*View` types touch
the page. The host tests use fakes from the `doubles` modules, because a call of `web_sys` panics on the host.

## What S4 changed outside its modules

| File | Change | Why |
| --- | --- | --- |
| `aiia-ui/src/seams.rs` | `Live::show_no_content_page` and `Live::fetch_prompts` (trait of S2). `Images::composer_files` and `Images::task_files` (trait of S6), with the fields of `FakeImages`. The stand-in `TaskSwitcher`, its slot `task_switcher` and its double. `Status::hide_inline`. The `Countdown` seam and its double stay as the base has them. | The closed card sits on the page of the driver, and the answer needs the prompts and the files of the pictures. |
| `aiia-ui/src/tasks_sync/driver.rs` | `LiveHandle::show_no_content_page` and `LiveHandle::fetch_prompts`: two forwarders to private functions of `Driver`. | The two `Live` additions. |
| `aiia-ui/src/images/mod.rs` | `impl Images for ImagePage` forwards `composer_files` and `task_files` to the methods of the same names. The future holds a weak pointer, so a page that is torn down during the wait sends no files. | S6 left this glue to the lead, and S4 needs it for the Submit button. |
| `aiia-ui/src/status.rs` | `StatusLine` answers the seam call `hide_inline`. | `submitFeedback` calls `hideInlineStatus` before it sends. |
| `aiia-ui-web/src/events.rs` | `is_ime_key`, `is_ime` and `IME_KEY_CODE` (229). | The one test of the page for a key that an input method took. |
| `aiia-ui-web/src/http.rs` | `Body::Multipart`, `FormPart` and `FilePart`. | The answer is a multipart form. A test on the host names a file, because no `File` can be made there. |
| `aiia-ui-core/src/lib.rs`, `submit.rs` | `pub mod submit`: the rules of the Submit button and of the answer of a countdown. | The request and the answer of the extension are S2's (`net::post_typing_extend`, `ExtendResult`). |
| `aiia-ui/src/lib.rs`, `registry.rs` | Four `pub mod` lines and one `Init` line. | The slice guide. |
| `tools/browser/s4_submit.mjs` | The section `rust-timeline` and the changes that the live updates made necessary. | The Rust page has a task list now. |

## multi_task.js, the countdown (3221-3842)

The rules are in `aiia_ui_core::countdown`. The board that runs them is in `aiia_ui_core::board`. The recorded parts are
`ui_submit.json.gz` (the request that an extension and an automatic answer build) and `ui_board.json.gz` (the board). The
flow of the page is run on the host in `crates/aiia-ui/tests/countdown_flow.rs` against the real board, in virtual time, and in
the browser against the real driver by the section `rust-timeline` of `tools/browser/s4_submit.mjs`.

| JS | Rust | Notes |
| --- | --- | --- |
| `_getOrCacheCountdownDom` | dropped | It cached the ring of a task. `WebCountdownView::draw` asks for the ring by id on each draw. Nothing shows the difference. |
| `forceUpdateAllTaskCountdowns` | `Countdowns::redraw_all`, run by the board on `Input::Visibility` | The `window.multiTaskModule` export is dropped. A hidden page draws nothing and a page that comes back draws every ring once. |
| `tasksCountdownVisibilityHandlerInstalled`, `installCountdownVisibilitySyncHandlerOnce` | dropped | The driver of S2 binds `visibilitychange` once and sends `Input::Visibility`. |
| `TASK_COUNTDOWN_SHARED_TIMER_SENTINEL` | `Entry::running` | A boolean instead of a marker string. |
| `calculateTaskCountdownRemaining` | `countdown::remaining_at` | With a deadline: the floor of the deadline minus the estimated server time, never below zero. Without: one less than before. |
| `hasRunningTaskCountdowns`, `stopSharedTaskCountdownTickerIfIdle`, `ensureSharedTaskCountdownTicker` | private `Countdowns::{has_running, stop_ticker_if_idle, ensure_ticker}`, effects `SetTimer` and `ClearTimer` | One ticker of 1000 ms for all tasks. |
| `_clearTaskCountdown` | `Countdowns::clear`, `Countdowns::forget_task` | |
| `isUserActivelyTyping` | `Countdowns::is_typing` | A keystroke counts for 10 s and only in the task it was made in. |
| `maybeAutoExtendCountdownForTyping` | private `Countdowns::maybe_extend`, `CountdownUi::extend`, `Countdowns::extend_done` | The extension is asked for at 15 s left or less, at least 6 s apart, for the task on screen only. It is asked for from the tick and nowhere else. 422 with `extends_limit_reached` blocks the task. |
| `tickTaskCountdown`, `tickAllTaskCountdowns` | `Countdowns::tick_all`, effects `Draw`, `Extend`, `AutoSubmit` | The ring is not written while the page is hidden, but the numbers keep falling. At zero with typing and no block the task waits. |
| `startTaskCountdown` | `Countdowns::start`, called by the board | The board of S2 calls it when its list or its details arrive. The seam `Countdown` has one caller left, the `DetailsLoader` of S7, and its slot holds a double. Make `Details::load` forward to `Live::load_details` and the seam can go. |
| `autoSubmitTask` | `Countdowns::auto_submit` (the gate of 30 s), `CountdownUi::auto_submit`, `CountdownUi::answer_task` | One answer per task in 30 s. An empty answer sends the resubmit prompt with `auto_resubmit=1`. With no prompt nothing goes out. |
| `collectImagesForTask` | `Images::task_files` | `ImagePage` forwards to its method of the same name. It waits for the pictures that are being shrunk, for at most 10 s. |
| `collectTypedFeedbackForTask` | `countdown::typed_feedback` | The box wins on screen unless it is blank. Else the saved text of the task. |
| `collectSelectedOptionsForTask` | `countdown::selected_options`, `chosen_options`, `saved_option_boxes`, `CountdownUi::chosen_options` | Options that stand as recommended are no answer. A task in the background reads its saved ticks. |
| `_showSubmitFailure` | `submit::task_failure_said`, `Submit::task_failed` | A refusal shows a non-empty string message. The button path shows any truthy message. |
| `submitTaskFeedback` | `Submit::submit_task_feedback`, `submit::task_outcome` | Clears the local state of the target even when the active task changed during the request. |

Top of `multi_task.js` (outside the ranges):

| JS | Rust | Notes |
| --- | --- | --- |
| `TYPING_HOLD_IDLE_MS`, `TYPING_HOLD_TRIGGER_S`, `TYPING_EXTEND_MIN_GAP_MS` | `countdown::{TYPING_HOLD_IDLE_MS, TYPING_HOLD_TRIGGER_S, TYPING_EXTEND_MIN_GAP_MS}` | 10 000 ms, 15 s and 6 000 ms. `TYPING_EXTEND_SECONDS` (60) and `AUTO_SUBMIT_RETRY_MS` (30 000) are named too. |
| `autoSubmitAttempted` | `Countdowns::attempts` | |
| `lastFeedbackTypingAtMs`, `lastFeedbackTypingTaskId` | `Countdowns::{typed, is_typing}`, `Live::typed` | The stamp is written by `handleRealtimeTextareaAutosave` (line 4035), which is S3's. Until S3 lands, `ShortcutsUi::typed` calls `Live::typed` from an `input` listener on the box. S3 calls it too, and a second call for one event writes the same time again. The listener of S4 can go then. |
| `__aiiaTypingAutoExtendInFlight`, `__aiiaTypingAutoExtendNextAtMs`, `__aiiaTypingAutoExtendBlocked` | `Countdowns::{extend_in_flight, extend_next_at_ms, blocked}` | The request is S2's: `net::post_typing_extend` and `ExtendResult`. A body that is not an object, or has no `success`, reads as no JSON, where the old page read the property. A real server always sends `success: false` with the 422. |

## app.js, the Submit button and the card (1717-2194)

The rules are replayed against the old script: `contract/vectors/ui_submit.json.gz` (145 fetch errors, 34 statuses, 49
targets, 172 task answers, 60 button forms, 280 failures, 968 button replies, 1488 task replies), recorder
`tools/golden/js/ui_submit.mjs`, replay `crates/aiia-ui-core/tests/vectors_ui_submit.rs`. The page code runs the
recorded replies again in `crates/aiia-ui/tests/vectors_ui_submit_flow.rs`.

| JS | Rust | Notes |
| --- | --- | --- |
| `captureSubmitBtnOriginalHTML` | `AnswerView::remember_button` | The children of the button are copied on the first submit only. |
| `isSubmitTargetStillCurrent` | `submit::target_still_current` | |
| `clearSubmittedTaskLocalState` | `Submit::forget_submitted` | |
| `_classifyFetchError` | `submit::classify_fetch_error`, `failure_of` | A request that runs out of time says `status.networkError`. `status.requestTimeout` is never shown. |
| `_classifyHttpResponse` | `submit::classify_http_status` | |
| `submitFeedback` | `Submit::press`, `Submit::submit_feedback`, `send_from_button`, `submit::button_outcome`, `answer_fields` | `press` starts the request at once, as an async function of the old page does (`start_now`). The busy mark of the button stops a second press. A `null` answer shows `status.uiRenderingError`. A 2xx that is not JSON shows `status.serverResponseInvalid`. |
| `_closeRequestInFlight` | `ClosedCard` field `in_flight` | |
| `closeInterface` | `ClosedCard::press`, `ClosedCard::close_interface` | One `POST /api/close` with a limit of 10 s. A 2xx that is not JSON counts as a failure: `closeUIFailed` and a reload after 2 s. |
| `CLOSED_CARD_GRACE_MS` | `board::CLOSED_CARD_GRACE_MS` | 5000 ms. |
| `_closedCard`, `_rememberCardText`, `_setCardText`, `_restoreCardText`, `_captureClosedCard` | `closed_card::{Memory, Line, Part}`, `CardView::{capture, show, restore}`, `submit::restored_card_text` | The texts of the waiting card come back when the card is left. `status-message` and `no-content-status-message` stay `display: none`. |
| `renderClosedTerminalState` | `ClosedCard::render` | Calls `Animations::retire` and `Live::show_no_content_page`. |
| `leaveClosedTerminalState` | `ClosedCard::leave_card`, the hook `BoardHooks::leave_closed_card` | Calls `Animations::reactivate`. `icon.textContent = ""` of the old code is done there. |
| `noteServiceAnswered` | `ClosedCard::note_service_answered`, the hook `BoardHooks::service_answered` | The card goes away with the first list that comes after the 5 s. `BoardHooks::closed_card_up` tells the driver that the card is up. |
| the refresh after a close or an answer | `ClosedCard::refresh_page_safely`, `Submit::read_list_soon` | The reload falls back to the origin and then to `about:blank`. |

## app.js, the platform and the keys (2220-2276, 2378-2459)

| JS | Rust | Notes |
| --- | --- | --- |
| `isMobileDevice` | `shortcuts::global::is_mobile_device` | The old pattern has the flag `i` and no `u`, so only ASCII letters fold. |
| `detectPlatform` | `shortcuts::global::detect_platform`, `Platform` | |
| `initializeShortcutTooltip`, `setShortcutText`, `updateShortcutDisplay` | `shortcuts::global::shortcut_hints`, `ShortcutsUi::show_initial_state`, `KeysView::show_hints` | Writes `#shortcut-submit`, `-code`, `-paste`, `-upload` and `-delete`. |
| `isEditableTarget` | `shortcuts::global::is_editable_target` | |
| `handleGlobalKeydown` | `shortcuts::global::handle_global_keydown`, `ShortcutsUi::page_key` | `Cmd` on a Mac and `Ctrl` elsewhere. A held key does not repeat. |
| `_globalKeydownHandlerWired`, `installGlobalKeydownHandler` | `shortcuts_ui::bind` | The flag is dropped. `init` runs once, and the listeners belong to the context. |

## keyboard-shortcuts.js

The rules were recorded from the old script before S4 started: `contract/vectors/ui_shortcuts.json.gz`, recorder `tools/golden/js/ui_shortcuts.mjs`, replay `crates/aiia-ui-core/tests/vectors_ui_shortcuts.rs`.

| JS | Rust | Notes |
| --- | --- | --- |
| `MODIFIER_KEYS`, `KEY_ALIASES`, `parseShortcut` | `shortcuts::parse_shortcut`, `ParsedShortcut`, `Modifiers` | |
| `IGNORED_ELEMENTS` | `shortcuts::Target::is_typing_field` | |
| `shortcuts` (the map) | `shortcuts::Registry<A>` | |
| `initialized` | dropped | The page makes one `ShortcutsUi`. |
| `normalizeKeyForId`, `buildShortcutId`, `getShortcutId` | `shortcuts::{normalize_key_for_id, build_shortcut_id, shortcut_id, shortcut_text_id}` | |
| `getActiveTaskTabIndex` | `shortcuts::active_tab_index`, `task_switch` | `[` and `]` step through `.task-tab:not(.hidden)`. |
| `isModalDialogOpen` | `KeysView::modal_open`, `shortcuts::OPEN_MODAL_SELECTOR` | |
| `shouldIgnore` | `shortcuts::should_ignore`, `Options` | |
| `handleKeydown` | `Registry::dispatch`, `ShortcutsUi::registry_key` | |
| `KeyboardShortcuts.init` | `ShortcutsUi::new`, `shortcuts_ui::bind` | The `DOMContentLoaded` hook of the file is the step `submit`. |
| `KeyboardShortcuts.register` | the seam `Shortcuts::register`, `Registry::register` | |
| `KeyboardShortcuts.unregister` | `Registry::unregister` | Only the core has it. Nobody calls it. |
| `KeyboardShortcuts.registerDefaults` | `shortcuts::default_shortcuts`, `Registry::register_defaults` | `T`, the platform key plus `,`, `/` and `U`, `?`, `[`, `]` and the keys of the box. `Escape` calls `ImageViewer::close_from_prompt`. The view closes itself on Escape too (`handleModalKeydown`), so the shortcut only adds the close of a picture of the message. |
| `KeyboardShortcuts.showHelp` | the seam `ShortcutHelp::show` | The console and notification fallback of the old code is dropped. S10 owns the overlay. |
| `KeyboardShortcuts.getAll` | `ShortcutsUi::ids` | |
| `KeyboardShortcuts.destroy` | dropped | The guards of the context remove the listeners. |
| `window.KeyboardShortcuts`, `module.exports` | dropped | Page globals are not kept. |

## feedback_submit_mode.js

The rules were recorded from the old script before S4 started: `contract/vectors/ui_submit_mode.json.gz`, recorder `tools/golden/js/ui_submit_mode.mjs`, replay `crates/aiia-ui-core/tests/vectors_ui_submit_mode.rs`.

| JS | Rust | Notes |
| --- | --- | --- |
| `STORAGE_KEY`, `SCHEMA_VERSION`, `DEFAULT_MODE`, `VALID_MODES`, `TARGET_ID`, `SUBMIT_BTN_ID` | `submit_mode::{STORAGE_KEY, SCHEMA_VERSION, Mode::CtrlEnter, VALID_MODES, TARGET_ID, SUBMIT_BTN_ID}` | `aiia.submitMode.v1`, 1 and `ctrl_enter` (`Mode::CtrlEnter`, the default). |
| `activeKeydownInterceptor`, `activeSelectBinding` | listeners kept by the context | |
| `_isStorageAvailable` | `SubmitModeStore::is_storage_available` | |
| `getMode` | `SubmitModeStore::get_mode`, `read_mode` | |
| `setMode` | `SubmitModeStore::set_mode`, `mode_document` | The document has the time as an argument. |
| `_shouldSubmitOnEnter` | `submit_mode::should_submit_on_enter` | No Shift, Alt, Ctrl or Meta, and no composition (`isComposing` or code 229). |
| `_triggerSubmit` | `KeysView::click_submit`, called by `ShortcutsUi::answer_key` | Does nothing when the button is disabled. |
| `handleTextareaKeydown` | `submit_mode::textarea_keydown`, `ShortcutsUi::answer_key` | `Enter` sends only in the mode `enter`. A repeated key does not send. The IME helper `is_ime_key` of `aiia-ui-web` is the one test for the listener. |
| `setupKeydownInterceptor` | `shortcuts_ui::bind` | A listener in the capture phase on `#feedback-text`. |
| `handleSubmitModeSelectChange` | `ShortcutsUi::mode_changed` | |
| `setupSelectListener` | `shortcuts_ui::bind`, `ShortcutsUi::show_initial_state` | The select shows the stored mode at the start. |
| `init` | step `submit` | |
| `window.AIIA_FEEDBACK_SUBMIT_MODE` | dropped | Page global. |

## Seams

| Seam | Filled by | Used by S4 for |
| --- | --- | --- |
| `Shortcuts` (`register`) | S4 (`ShortcutsUi`) | Other slices bind a combo. |
| `BoardHooks` (`draw`, `auto_submit`, `service_answered`, `closed_card_up`, `leave_closed_card`) | S4 adds two objects (`CountdownUi`, `ClosedCard`) | The driver of S2 calls them. |
| `Live` (`refresh`, `clear_countdown`, `show_no_content_page`, `fetch_prompts`, `typed`) | S2 (`LiveHandle`) | The list is read again after an answer. A countdown ends. The waiting page is shown. The prompts are read fresh. The typing stamp. |
| `Countdown` (`start`, `stop`, `extend_blocked`) | nobody, a double | One caller, the `DetailsLoader` of S7. The board starts the countdowns. |
| `TaskSwitcher` (`switch_to`, `request_input_focus`) | nobody, a stand-in until S3 | The next open task after an answer. S3 offers `Tabs::switch` and `ComposerPort::request_focus`. |
| `CounterControl` (`refresh`), `CodeInsert` (`insert_from_clipboard`) | S5 | After a successful send of the button. The key `Alt+C`, the `Option` key on a Mac. |
| `Images` (`collect`, `clear`, `count`, `composer_files`, `task_files`) | S6 (`ImagePage`) | The empty check, the key `Delete` and the pictures of an answer. |
| `ImageViewer` (`close_from_prompt`) | nobody yet (the join of S6 and S7 fills it) | `Escape`. |
| `Notifier` (`run_test`) | S8 | The key of the test notification. |
| `ThemeControl`, `ShortcutHelp`, `Animations` | S10 | `T`, the help keys, `retire` and `reactivate`. |
| `Status`, `Translate` | S1 | Every message. |

## Template notes

For the shell that replaces `templates/web_ui.html`:

- Keep `#submit-btn`, `#feedback-text`, `#options-container` (with `data-rendered-task-id` and `data-recommended` on the
  boxes), `#feedback-submit-mode-select`, `#close-btn`, `#settings-btn`, `#upload-image-btn`, `#config-file-path`,
  `#no-content-container` with its title, description and progress elements, `#no-content-buttons`, `#status-message`,
  `#no-content-status-message`, `#hourglass-lottie`, and the five hints `#shortcut-submit`, `#shortcut-code`,
  `#shortcut-paste`, `#shortcut-upload` and `#shortcut-delete`.
- A task tab holds `.countdown-ring#countdown-<task id>` with a `circle` and a `.countdown-number`. The slice that
  draws the tabs (S3) must write that markup. `CountdownUi` writes `stroke-dashoffset`, the number and the `title`.
- Drop the script tags of `keyboard-shortcuts.js` and `feedback_submit_mode.js`. The variables `keyboard_shortcuts_version` and `feedback_submit_mode_version` then have no reader.

## What the next slice needs

| Slice | Call |
| --- | --- |
| S3 (tabs and the box) | Write the ring markup. Call `Live::typed` from the `input` event of `#feedback-text`, as `handleRealtimeTextareaAutosave` stamps it, and delete the listener of `ShortcutsUi::typed`. Replace `TaskSwitcher` by `Tabs::switch` and `ComposerPort::request_focus`. Implement `BoardHooks::switch_task`, `page_switched` and `apply_pending_focus`. `page_switched` has no implementer, and it must call `Animations::sync_playback`. |
| The join of S6 and S7 | Fill the slot `viewer` with the modal of S6. Make `Details::load` forward to `Live::load_details` and delete the seam `Countdown`. |
| The slice that draws the options and the details | `BoardHooks::show_details` has no implementer, so the Rust page shows no options and no prompt of a task yet. The answer reads the boxes in `#options-container`. |
| S5 and S6 | Bind `#insert-code-btn` and the click of `#upload-image-btn` (the key `Cmd+U` or `Ctrl+U` only clicks the button). |

## Size

`cargo xtask build-ui` and `cargo xtask size-gate`, brotli:

| | boot.js | app.js | app_bg.wasm | Total |
| --- | --- | --- | --- | --- |
| Base `28c27529` (S1 and S10, the seams of S4, no page code) | 323 | 8,249 | 139,904 | 148,476 |
| With S4 `4cad118b` (first run) | 323 | 8,676 | 197,233 | 206,232 |
| S4 adds | 0 | 427 | 57,329 | 57,756 |
| This branch, with all merged slices (build `2a27ca854f86`) | 323 | 16,097 | 520,360 | 536,780 |

The budget is 430,000 bytes. The gate fails on this branch by 106,780 bytes, and the brief of the join says that the sum
of the slices is over it. The share of S4 was not measured again, because a build of the base costs more than the time
that was left. The raw `app_bg.wasm` of this branch is 1,661,952 bytes. S4 makes `keyboard-shortcuts.js`,
`feedback_submit_mode.js` and the ranges of `app.js` and `multi_task.js` unneeded on the page.
