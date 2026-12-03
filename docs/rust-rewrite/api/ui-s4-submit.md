# API map: ui-s4-submit (slice S4)

JavaScript sources of S4: `multi_task.js:3221-3842`, `app.js:1717-2194`, `app.js:2220-2276`,
`app.js:2378-2459`, `keyboard-shortcuts.js` and `feedback_submit_mode.js` (all). The constants and the flags
that these ranges use sit near the top of `multi_task.js` (lines 120-149). They are mapped here too.
Rust: `aiia-ui-core::{submit, countdown, shortcuts}` (the rules, pure and with time as an argument) and
`aiia-ui::{submit, countdown_ui, closed_card, shortcuts_ui}` (the page).

Every row is ported and checked against the old script, unless the Rust column says `dropped` or `none`. The Notes
column gives the reason for a drop and the quirks of a port. Other slices reach a piece through `AppCtx::seams()`
where the Rust column names a seam.

## What S4 gives the page

| Piece | Rust | Started by |
| --- | --- | --- |
| Submit button and the answer of a countdown | `aiia_ui::submit::{Submit, WebAnswerView}` | `registry::INITS` step `submit` |
| Ring, extension and automatic answer | `aiia_ui::countdown_ui::{CountdownUi, WebCountdownView}`, the seam `Countdown` | step `submit` |
| Close button and the card of a stopped service | `aiia_ui::closed_card::{ClosedCard, WebCardView}`, the seam `ClosedCardControl` | step `submit` |
| Keys of the page, the box and the mode select | `aiia_ui::shortcuts_ui::{ShortcutsUi, WebKeysView}`, the seam `Shortcuts` | step `submit` |

S4 adds one step to `registry::INITS`, `submit`, at the comment `// S4 countdown, submit and shortcuts`. The step
makes the four parts, binds `#submit-btn`, `#close-btn`, the three key listeners on the document and the box, and
`#feedback-submit-mode-select`, and fills the three seams of the table. Each part keeps its listeners in the context,
which drops them when the page goes. A `Lifetime` guard ends the requests that are still on their way.

Each part sits behind a small trait (`AnswerView`, `CountdownView`, `CardView`, `KeysView`). The `Web*View` types touch
the page. The host tests use fakes from the `doubles` modules, because a call of `web_sys` panics on the host.

## What S4 changed outside its modules

| File | Change | Why |
| --- | --- | --- |
| `aiia-ui/src/seams.rs` | The traits `AnswerImages`, `CharCounter`, `TaskList`, `TaskSwitcher`, `Pages`, `BoardPort`, `ClosedCardControl`, `ImageModal`, `CodeInsert` and `TestNotify`, with their fields in `Seams` and their doubles. `Countdown::start` is replaced by `Countdown::carry_out(&Effect) -> bool`. `Status::hide_inline` is added. | The page code of S4 reaches the slices that have not landed only through seams. The board starts countdowns by itself, so `start` has no caller. The effects that draw, extend and answer are page work of S4. |
| `aiia-ui/src/status.rs` | `StatusLine` answers the seam call `hide_inline`. | `submitFeedback` calls `hideInlineStatus` before it sends. |
| `aiia-ui-web/src/events.rs` | `is_ime_key`, `is_ime` and `IME_KEY_CODE` (229). | The one test of the page for a key that an input method took. |
| `aiia-ui-web/src/http.rs` | `Body::Multipart`, `FormPart` and `FilePart`. | The answer is a multipart form. A test on the host names a file, because no `File` can be made there. |
| `aiia-ui-core/src/lib.rs`, `submit.rs` | `pub mod submit`, the rules of the Submit button and of the answer of a countdown, with `read_extend_result`. | The old page reads the answer of an extension by property. A body of `[1]` or `null` counts as an answer without a code. |
| `aiia-ui/src/lib.rs`, `registry.rs` | Four `pub mod` lines and one `Init` line. | The slice guide. |

The seams are new in this branch. Another slice that adds a trait of the same name must keep one of the two.

## multi_task.js, the countdown (3221-3842)

The rules are in `aiia_ui_core::countdown`. The board that runs them is in `aiia_ui_core::board`. The recorded parts are
`ui_submit.json.gz` (the request that an extension and an automatic answer build) and `ui_board.json.gz` (the board). The
flow of the page is run on the host in `crates/aiia-ui/tests/countdown_flow.rs` against the real board, in virtual time.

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
| `startTaskCountdown` | `Countdowns::start`, called by the board | The seam `Countdown::start` is dropped. The list and the detail reads belong to S2. |
| `autoSubmitTask` | `Countdowns::auto_submit` (the gate of 30 s), `CountdownUi::auto_submit`, `CountdownUi::answer_task` | One answer per task in 30 s. An empty answer sends the resubmit prompt with `auto_resubmit=1`. With no prompt nothing goes out. |
| `collectImagesForTask` | the seam `AnswerImages::task_files` | S6 fills it. |
| `collectTypedFeedbackForTask` | `countdown::typed_feedback` | The box wins on screen unless it is blank. Else the saved text of the task. |
| `collectSelectedOptionsForTask` | `countdown::selected_options`, `chosen_options`, `saved_option_boxes`, `CountdownUi::chosen_options` | Options that stand as recommended are no answer. A task in the background reads its saved ticks. |
| `_showSubmitFailure` | `submit::task_failure_said`, `Submit::task_failed` | A refusal shows a non-empty string message. The button path shows any truthy message. |
| `submitTaskFeedback` | `Submit::submit_task_feedback`, `submit::task_outcome` | Clears the local state of the target even when the active task changed during the request. |

Top of `multi_task.js` (outside the ranges):

| JS | Rust | Notes |
| --- | --- | --- |
| `TYPING_HOLD_IDLE_MS`, `TYPING_HOLD_TRIGGER_S`, `TYPING_EXTEND_MIN_GAP_MS` | `countdown::{TYPING_HOLD_IDLE_MS, TYPING_HOLD_TRIGGER_S, TYPING_EXTEND_MIN_GAP_MS}` | 10 000 ms, 15 s and 6 000 ms. `TYPING_EXTEND_SECONDS` (60) and `AUTO_SUBMIT_RETRY_MS` (30 000) are named too. |
| `autoSubmitAttempted` | `Countdowns::attempts` | |
| `lastFeedbackTypingAtMs`, `lastFeedbackTypingTaskId` | `Countdowns::{typed, is_typing}`, `Input::Typed` | The stamp is written by `handleRealtimeTextareaAutosave` (line 4035), which is outside S4. The slice that ports the box must send `Input::Typed`. |
| `__aiiaTypingAutoExtendInFlight`, `__aiiaTypingAutoExtendNextAtMs`, `__aiiaTypingAutoExtendBlocked` | `Countdowns::{extend_in_flight, extend_next_at_ms, blocked}`, the seam `Countdown::extend_blocked` | |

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
| `renderClosedTerminalState` | `ClosedCard::render` | Calls `Animations::retire` and `Pages::show_no_content`. |
| `leaveClosedTerminalState` | `ClosedCard::leave_card`, the seam `ClosedCardControl::leave` | Calls `Animations::reactivate`. `icon.textContent = ""` of the old code is done there. |
| `noteServiceAnswered` | `ClosedCard::note_service_answered`, run by `CountdownUi::carry_out(Effect::ServiceAnswered)` | The card goes away with the first list that comes after the 5 s. |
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
| `KeyboardShortcuts.registerDefaults` | `shortcuts::default_shortcuts`, `Registry::register_defaults` | `T`, the platform key plus `,`, `/` and `U`, `?`, `[`, `]` and the keys of the box. |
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
| `Countdown` (`stop`, `extend_blocked`, `carry_out`) | S4 (`CountdownUi`) | S2 stops a countdown and hands each effect of the board to `carry_out`. |
| `ClosedCardControl` (`is_up`, `leave`) | S4 (`ClosedCard`) | The code that shows the content page asks `is_up` and calls `leave`. |
| `Shortcuts` (`register`) | S4 (`ShortcutsUi`) | Other slices bind a combo. |
| `BoardPort` (`send`, `extend_blocked`) | S2 | `Input::ExtendAnswered`, `Input::ClearCountdown`. |
| `TaskList` (`refresh`) | S2 | The list is read again after an answer. |
| `TaskSwitcher` (`switch_to`, `request_input_focus`) | S3 | The next open task after an answer. |
| `CharCounter` (`refresh`) | S5 | After a successful send of the button. |
| `CodeInsert` (`insert_from_clipboard`) | S5 | The key `Alt+C`, the `Option` key on a Mac. |
| `AnswerImages` (`composer_files`, `task_files`) | S6 | The pictures of an answer. |
| `Images` (`collect`, `clear`, `count`) | S6 | The empty check and the key `Delete`. |
| `ImageModal` (`is_open`, `close`) | S6 | `Escape` closes a picture. |
| `TestNotify` (`send`) | S8 | The key of the test notification. |
| `Pages` (`show_content`, `show_no_content`) | the slice that shows the pages | `ClosedCard::render`. |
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
| S2 (the board) | Hand every `Effect` of the board to `ctx.seams().countdown.carry_out(&effect)` before anything else. It answers `true` for `Draw`, `Extend`, `AutoSubmit` and `ServiceAnswered`. Fill `BoardPort` and `TaskList`. Send `Input::Visibility` from `visibilitychange`. |
| S3 (tabs and the box) | Write the ring markup. Send `Input::Typed` from the `input` event of `#feedback-text`, as `handleRealtimeTextareaAutosave` stamps it. Fill `TaskSwitcher`. |
| S5 and S6 | Fill `CharCounter`, `CodeInsert`, `AnswerImages`, `Images` and `ImageModal`. Bind `#insert-code-btn` and the click of `#upload-image-btn` (the key `Cmd+U` or `Ctrl+U` only clicks the button). |
| S8 | Fill `TestNotify`. |
| The slice that shows the pages | Fill `Pages`. Ask `ClosedCardControl::is_up` before it writes the waiting card and call `leave` in `showContentPage`. |
| `fetchFeedbackPromptsFresh` (outside S4) | `countdown_ui::fresh_prompts` is a private copy. The owner of the function replaces it with its own. |

## Size

`cargo xtask build-ui` and `cargo xtask size-gate`, brotli:

| | boot.js | app.js | app_bg.wasm | Total |
| --- | --- | --- | --- | --- |
| Base `28c27529` (S1 and S10, the seams of S4, no page code) | 323 | 8,249 | 139,904 | 148,476 |
| With S4 `4cad118b` | 323 | 8,676 | 197,233 | 206,232 |
| S4 adds | 0 | 427 | 57,329 | 57,756 |

The budget is 430,000 bytes. The raw `app_bg.wasm` grows from 424,029 to 584,373 bytes, and its static data from
61,687 to 97,563 bytes. S4 makes `keyboard-shortcuts.js`, `feedback_submit_mode.js` and the ranges of `app.js` and
`multi_task.js` unneeded on the page.
