# API map: ui-s3-tabs (slice S3)

JavaScript sources of S3 (`slices.md` section 2): `multi_task.js:153-263`, `:388-528`, `:615-807`, `:2316-2860`, `:3843-4178`, and all of `feedback_drafts.js`.
Rust: `aiia-ui::{tabs, composer_port, unsent_bar, deep_link, one_shots}` on `aiia-ui-core::{drafts, unsent, deep_link, switch_lock, focus_request, tab_overflow, task_diff}`. The slice runs on the live updates of S2 (`docs/rust-rewrite/api/ui-s2-live.md`) and keeps no copy of them.

Every observable name of those ranges has a row. The Notes column says what the row is:

- **ported**: the behavior is copied and checked against the old script.
- **seam**: S3 fills a slot of `ctx.seams()` that the other slices call.
- **S2, S4, S6, S7, S8**: the range holds the name, but another slice owns it. The row says where it went.
- **dropped**: no Rust twin, with the reason.

## How the slice plugs in

| Need | Rust |
| --- | --- |
| Start | One `Init { name: "tabs", run: tabs::init }` line in `registry::INITS`. It binds the composer, draws the tabs, fills three seams, adds `tabs::hooks::TabHooks` to the board and shows the Bark toast of a test link. |
| Seam `Tabs` | `WebTabs`: `render`, `ring_colors`, `clear_local`, `set_active`, `apply_deep_link`, `switch`. S2's board calls it. |
| Seam `ComposerPort` | `WebComposer`: `snapshot`, `restore`, `clear`, `focus`, `request_focus`, `apply_pending_focus`, `on_loaded`, `loaded`, `remember_unsent`. |
| Seam `NewTaskHint` | `WebNewTaskHint`: `show` hands the tasks to the `Notifier` seam, `visual` draws the in-page card. |
| Hooks of the board | `TabHooks` implements `BoardHooks::{remember_unsent, apply_pending_focus, switch_task}` and forwards them to `ComposerPort::remember_unsent`, `ComposerPort::apply_pending_focus` and `Tabs::switch`. It looks the seams up at each call. |
| What S3 asks of S2 | `ctx.seams().live`: `typed`, `switch_began`, `switch_settled`, `read(ReadReason::ActivateFailed)`, `countdown`, `load_details`. |
| What S3 asks of S7 | `BoardHooks::show_cached(&Task)` and `BoardHooks::show_remembered_options()`, called on every registered object. S7 implements both in the hooks object that it adds. |
| Test without a browser | `Rig` style tests in each module: a fake `TabsView`, `ComposerView`, `UnsentView`, `HintView` and `SwitchPage`, `tabs::switch::doubles::SwitchingLive` and the doubles of `seams::doubles`. `tabs/with_live.rs` runs the real driver of S2 on its `World`, with the real `WebTabs`, `WebComposer` and `TabHooks`. |

## What replaced the stand-ins

This slice was written before S2 landed, with a `host::Host` trait, a `Standalone` host and a few rules of its own. When the branch joined `rust-rewrite` they went, and the S2 types took their place. Nothing of S2 was copied.

| Stand-in | Now |
| --- | --- |
| `host::Host::typed`, `switch_began`, `switch_settled` | `Live::typed`, `Live::switch_began`, `Live::switch_settled` |
| `Host::read_after_failed_switch` | `Live::read(ReadReason::ActivateFailed)` |
| `Host::countdown` and the countdown view of the tabs | `Live::countdown`, which gives S2's `task_diff::Countdown` |
| `Host::show_remembered_options` | `BoardHooks::show_remembered_options` |
| `Host::show_cached` | `BoardHooks::show_cached`, a method that this slice added to S2's trait with an empty default. The board never calls it. `Switcher` calls it on every hooks object |
| The `Details` seam in `Switcher` | `Live::load_details`. S2's map says `Details::load` may forward to it, and only `Switcher` used it |
| `host::Standalone`, `host::page_host`, `RecordingHost` | Removed, with `crates/aiia-ui/src/host.rs`. The tests use `SwitchingLive`, which wraps S2's `RecordingLive` and makes the task active when a switch begins, as the board does |
| The forwarders of S2's hooks that the lead had to write | `tabs::hooks::TabHooks` |
| `deep_link::read_location` with its own `UrlSearchParams` | `aiia_ui_web::env::{location_search, query_param}`, the reader of S2's `WebBrowser` |
| `tasks_sync::facts::deep_link_id`, a second copy of the rule | A call of `aiia_ui_core::deep_link::from_params`. S2 kept its vectors and tests, and they now pin the one rule |

The tests that went with the stand-ins stayed. The order checks of `switch.rs` now read S2's recording double, and one more test, `the_displays_come_after_the_live_updates_made_the_task_active`, watches which task is active when each display is asked for.

## Still open

- `FlatCatalog::render` of the foundation returns the raw text (`s1-integration.md`). The hint shows `Received {count, plural, one {# new question} other {# new questions}}`, and the ring titles show `{seconds, plural, one {#s until auto-reply} other {#s until auto-reply}}`, until a catalog runs the ICU pass and the `{{name}}` pass of `aiia_ui_core::i18n::render_message`. That is a change of S1 (an `Intl` backed `PluralRules` and `NumberFormat` in `aiia-ui-web`), not of this slice.

## multi_task.js:153-263 (copy of the id and the link)

| JS | Rust | Notes |
| --- | --- | --- |
| `_writeToClipboard` | `tabs::copy::CopyPorts::begin` over `aiia_ui_web::clipboard::begin_write` | ported. Empty text gives false and writes nothing. The write starts before any wait, because Safari honors a selection copy only in the stack of the gesture. |
| `buildTaskDeepLink(taskId, base)` | `deep_link::build_task_deep_link(&str) -> Option<String>` | ported. An empty id gives none. The `base` argument is dropped, since no caller passes one. `window.buildTaskDeepLink` is dropped: no other script calls it. |
| `copyTaskIdToClipboard` | `CopyPorts::copy_id` | ported. Order: write, flash, status line `status.copied` or `status.copyFailed`. `window.copyTaskIdToClipboard` is dropped: only the double-click handler calls it. |
| `_flashCopyOnSourceElement` | `TabsView::flash` (`WebTabsView`) | ported. Class `copy-flash-ok` or `copy-flash-err` for 600 ms. The labels are found by comparing the attribute, so `CSS.escape` has no twin. The forced layout between the removal and the new class stays. |
| `copyTaskLinkToClipboard` | `CopyPorts::copy_link` | ported. Without a link it flashes the error and shows `status.copyFailed` at once. `window.copyTaskLinkToClipboard` is dropped. |
| `window.__aiiaMarkedSecurityConfigured` | none | S7. It belongs to the Markdown setup that happens to sit in the same range. |

## multi_task.js:388-528 (the composer of each task)

The old page has one answer box. The text, the ticked options and the pictures of the tasks that are not on screen wait in `ctx.per_task`. `composer_port::set_active_task` is the one place that changes the active task.

| JS | Rust | Notes |
| --- | --- | --- |
| `setActiveTaskId` | `composer_port::set_active_task(&AppCtx, Option<TaskId>)`, seam `Tabs::set_active` | ported. Parks the task that leaves when it is still open, makes the new one active, empties the box when there was a task before, loads the parked state. Same task: nothing. `window.activeTaskId` is the signal `ctx.active`. |
| `cloneTaskImagesForState` | `Vec<ImageItem>::clone` | dropped. A clone of the vector copies each item. |
| `refreshFeedbackCharCounter` | `ComposerPort::loaded` runs the handlers added by `on_loaded` | seam. S5's counter adds a handler. The handlers run after every load, also when nothing was restored. |
| `saveComposerState` | `composer_port::park`, seam `ComposerPort::snapshot` | ported. The options count only when the options on screen belong to the task (`data-rendered-task-id`). |
| `clearComposerInputs` | seam `ComposerPort::clear` | ported. Empties the box and the picture strip. The strip goes through the `Images` seam (S6). |
| `restoreComposerInputs` | seam `ComposerPort::restore(text, images)` | ported for the text and the pictures. The options are not restored here. The old script draws them again from `taskOptionsStates` in `updateOptionsDisplay`, which is S7's (`BoardHooks::show_remembered_options`). |
| `parkComposerOf` | `composer_port::park` guarded by `is_task_open` | ported. A task that is not in the open list is not parked. |
| `loadComposerOf` | `composer_port::load` | ported. |

## multi_task.js:615-807 (local state, unsent text, deep link)

| JS | Rust | Notes |
| --- | --- | --- |
| `clearTaskLocalState` | `AppCtx::clear_task_local`, seam `Tabs::clear_local` | ported. One call removes the record of `per_task`: the text, the option states, the option set, the pictures, and also the deadline, the countdown and the auto-submit mark, which are fields of the same record. |
| `unsentText`, `unsentTextBarBound` | `UnsentBar` state, listeners kept by `ctx.keep` | ported. |
| `rememberUnsentText` | `UnsentBar::remember`, seam `ComposerPort::remember_unsent`, rule `unsent::pick` | ported. Order: the removed tasks, then the completed ones. The task on screen wins over one that came earlier. Its text is read from the box. |
| `unsentTextPreview` | `unsent::preview` | ported. White space runs become one space, cut at 80 code points with `…` at the 80th. |
| `renderUnsentTextBar` | `UnsentView::render` (`WebUnsentView`) | ported. Sets `#unsent-text-preview` and `hidden` of `#unsent-text-bar`. |
| `restoreUnsentText` | `UnsentBar::restore`, rule `unsent::restored` | ported. Appends after a blank line to text that is there. Focuses the box, puts the caret at the end, sends an `input` event. |
| `dismissUnsentText` | `UnsentBar::dismiss` | ported. |
| `bindUnsentTextBar` | `composer_port::init` | ported. The old script binds after the first list. The Rust page binds at start. Nothing can click the buttons before the first list, since the bar is hidden. |
| `getDeepLinkedTaskIdFromUrl` | `aiia_ui_core::deep_link::{read, from_params}`, `deep_link::read_location` | ported. Keys `task_id`, `taskId`, `tid` in that order. An id of more than 200 UTF-16 units is ignored. `aiia_test` with `1`, `true` or `yes` returns no id and sets the Bark flag. There is no hash form. This is the one copy of the rule: S2's `tasks_sync::facts::deep_link_id` calls `from_params`, and the page reads the address with `aiia_ui_web::env`. |
| `BARK_TEST_TOAST_MS` | `tabs::BARK_TEST_TOAST_MS` | ported. 4000 ms. |
| `announceBarkTestOpened` | `WebTabs::announce_bark_test`, seam `Tabs::apply_deep_link` | ported. Once per page. The toast waits for the language table: the Rust code polls every 100 ms for up to 5 s, then writes the English text. |
| `tryApplyDeepLinkedTask` | S2: `Board::try_deep_link`, then `BoardHooks::switch_task`, then seam `Tabs::switch` | S2. S2 never calls `Tabs::apply_deep_link`, so `tabs::init` calls it once. |

## multi_task.js:2316-2860 (tabs and the switch)

| JS | Rust | Notes |
| --- | --- | --- |
| `_buildTaskTabRenderState` | `task_diff::{tab_view, tabs_plan}` (S2's core) and `WebTabs::render` | ported. `TabsMode::Keep` does nothing, `Incremental` (up to two changes) adds and fades in place, `Rebuild` empties the bar. |
| `_cssEscape` | none | dropped. Elements are found by comparing `data-task-id`. |
| `renderTaskTabs` | `WebTabs::render`, `TabsView::{append, begin_exit, finish_exit, empty, mark_active, set_hidden}` | ported. Exit class, `animationend` and a 300 ms fallback timer. Stagger of 60 ms per new tab. The tab markup is built with the DOM API, so there are no white space text nodes. |
| `_updateTabsOverflowHint` | `WebTabsView::write_overflow`, rule `tab_overflow::overflow` | ported. `data-overflow-left` and `data-overflow-right` on `#task-tabs-container`. |
| `_tabsOverflowListenersInstalled`, `_installTabsOverflowHintListeners` | `WebTabsView::install_overflow_listeners` | ported. Installed on the first update. The scroll listener cannot be passive: `web-sys` takes no option. |
| `taskTabCopyHint` | `WebTabs::copy_hint`, key `page.taskTabCopyHint` | ported. English fallback only when `t` answers nothing. |
| `refreshTaskTabTooltips` | `WebTabs::refresh_tooltips`, run on `aiia:langchange` | ported. |
| `clampTabHeaderLabel` | `task_diff::clamp_header_label` | ported. 16 code points after the trim. |
| `createTaskTab` | `WebTabsView::build` | ported. `role=tab`, `aria-selected`, `tabindex` 0 or -1, `data-task-id`, label with `title`, `data-copy-hint-suffix`, `data-copyable-task-id` and a pointer cursor, `.task-tab-iter` badge, `.countdown-ring` with the SVG and the number. The click and double-click handlers are not set per tab but by delegation (`tabs::bind`): a click on any part of the tab switches, also on a tab that is fading out; a double-click on the label copies the id, with Shift the link, and stops the event. |
| `switchTask` | `tabs::switch::Switcher::switch`, seam `Tabs::switch` | ported. Order: lock begin and cap, `taskSwitchStart` on `window`, make the task active through `Live::switch_began` (the board asks `Tabs::set_active` to park and load the composer), draw tabs and ring colors, show the cached prompt when it has text (`BoardHooks::show_cached`), the remembered options (`BoardHooks::show_remembered_options`), `POST /api/tasks/{id}/activate` (10 s), the details (`Live::load_details`), the 200 ms minimum lock, `taskSwitchComplete`, and `Live::switch_settled` when the lock opens. The success is read from the JSON `success` field whatever the HTTP status. The Rust call returns at once and the rest runs on the spawner. A switch to the task that is already active posts again, as before. The lock is `switch_lock::SwitchLock`. |
| `_recoverFromFailedActivate` | `Switcher` failure branch, `Live::read(ReadReason::ActivateFailed)` | ported. Shows `status.switchFailed`, and when the task is still active reads the list once after 250 ms. |
| `updateCountdownRingColors` | `WebTabs::ring_colors`, `TabsView::set_ring_stroke` | ported. White stroke on the active tab, orange on the others. |
| `window.taskSwitchStart`, `taskSwitchComplete` events | `aiia_ui_web::events::dispatch_custom(window, ...)` | ported. Dispatched on `window` and never on `document`. The detail is `{ taskId }`. |

## multi_task.js:3843-4178 (hint, focus, autosave)

| JS | Rust | Notes |
| --- | --- | --- |
| `showNewTaskVisualHint` | `WebNewTaskHint::visual`, seam `NewTaskHint::visual(count: usize) -> bool` | ported. The card `#new-task-hint` stays 3000 ms. A second card takes the place of the first and cancels its timer. S8's notifier calls it. |
| `showNewTaskNotification` | `WebNewTaskHint::show`, seam `NewTaskHint::show(count, ids, summary)` | ported as a hand-over to the `Notifier` seam. The old script falls back to the in-page card when no notification manager exists. The Rust page always has one. |
| `initMultiTaskSupport` | `tabs::init` for the parts of S3 | The Bark toast and the two binds (`bindUnsentTextBar`, `setupRealtimeAutosaveListeners`). The polling, the health check and the first list are S2's. |
| `refreshTasksList` | S2: `Live::read` | S2. |
| `__aiiaFocusInputRequestAtMs`, `FOCUS_REQUEST_FRESH_MS` | `WebComposer::focus_requested_at`, `focus_request::FRESH_MS` | ported. 8000 ms. The window flag is dropped: only this script and `app.js` write it, and `app.js` calls the seam. |
| `requestFeedbackInputFocus` | seam `ComposerPort::request_focus` | seam. S4 calls it after a submit. |
| `maybeApplyPendingInputFocus` | seam `ComposerPort::apply_pending_focus`, rule `focus_request::apply` | ported. The request is spent when it is fresh and the page is visible, or when it is stale. |
| `handleRealtimeTextareaAutosave` | `WebComposer::on_text_input` | ported. Stamps `lastFeedbackTypingAtMs` and `lastFeedbackTypingTaskId` (`ctx.typing`), and tells the live updates (`Live::typed`) so that S2 can extend a countdown that waits. The text goes into the record of the active task. |
| `window.lastFeedbackTypingAtMs`, `window.lastFeedbackTypingTaskId` | `ctx.typing` | S4 reads it. The window properties are dropped. |
| `handleRealtimeOptionsAutosave` | `WebComposer::on_option_change` | ported. The boxes go into the record of the task they were drawn for (`data-rendered-task-id`), not of the active one, as in the old script. The old script keeps an array after a switch and an object keyed by `option-N` after a tick. The Rust record keeps one shape, a `Vec<bool>` in box order. S7 reads it. |
| `bindRealtimeTextareaAutosave`, `bindRealtimeOptionsAutosave`, `setupRealtimeAutosaveListeners` | `composer_port::init` | ported. The `input` listener on `#feedback-text` and the `change` listener on `#options-container` (checkboxes only). Both are kept by `ctx.keep`. The old script rebinds when the element changes. The elements of the Rust page never change. |
| `window.multiTaskModule` | none | dropped for S3 (`switchTask` is `Tabs::switch`). The rest of the object is S2's and S4's. |
| `window.refreshTasksList` | none | S2. |
| The `DOMContentLoaded` handler at the end of the file (`:4170-4178`), which calls `fetchFeedbackPromptsFresh` | S2: `Driver::fetch_prompts` | S2. A second read of the prompts, besides the one in `initMultiTaskSupport`. |

## feedback_drafts.js

The rules live in `aiia_ui_core::drafts` (recorded from the old file by the ui-composer slice). `composer_port::drafts::Drafts` runs them on the page.

| JS | Rust | Notes |
| --- | --- | --- |
| `STORAGE_KEY`, `SCHEMA_VERSION`, `TARGET_ID`, `TTL_MS`, `MAX_DRAFTS`, `INPUT_DEBOUNCE_MS`, `SYNC_INTERVAL_MS` | `drafts::{STORAGE_KEY, SCHEMA_VERSION, TARGET_ID, TTL_MS, MAX_DRAFTS, INPUT_DEBOUNCE_MS, SYNC_INTERVAL_MS}` | ported. `aiia.feedbackDrafts.v1`, 1, `feedback-text`, 7 days, 50, 500 ms, 30 s. |
| `_now`, `_isStorageAvailable` | `DraftStore::is_storage_available` over `StoreAdapter` | ported. The time is an argument. |
| `_readEnvelope`, `_writeEnvelope` | `drafts::{read_envelope, write_envelope}` | ported. `{ schema_version, drafts, saved_at }`. |
| `_normalizeDraft`, `_applyTtlAndLru` | `drafts::{normalize_draft, apply_ttl_and_lru}` | ported. Newest 50 within 7 days. |
| `loadAllDrafts`, `getDraft`, `saveDraft`, `clearDraft`, `clearAllDrafts` | `DraftStore::{load_all, get_draft, save_draft, clear_draft, clear_all_drafts}` | ported. |
| `hydrateMemoryCache` | `DraftStore::hydrate_memory_cache`, `Drafts::start` | ported. The memory is `ctx.per_task`, where `text` stands for `taskTextareaContents`. |
| `reconcileMemoryToStorage` | `DraftStore::reconcile_memory_to_storage`, `Drafts::sync_tick`, `Drafts::on_visibility` | ported. A task that left the memory drops out of the store at the next sync. |
| `_getActiveTaskId` | `ctx.active` | ported. |
| `setupInputListener` | `Drafts::on_input` called by the `input` listener of `composer_port::init` | ported. One debounce timer of 500 ms. The save goes to the task that is active when the timer fires. |
| `flushActiveTextareaDraft` | `DraftSession::flush_active_textarea_draft` | ported. |
| `setupPeriodicSync`, `stopPeriodicSync` | `PeriodicSync`, `Drafts::apply` | ported. Runs while the page is visible. |
| `flushDraftsForPageExit` | `DraftSession::flush_for_page_exit`, `Drafts::on_page_hide` | ported. |
| `handleVisibilityChange` | `Drafts::on_visibility` | ported. Hidden: write and stop the timer. Visible: read the store into the memory and start the timer. |
| `setupLifecycleListeners` | `composer_port::init` (`visibilitychange` on `document`, `pagehide` on `window`) | ported. |
| `init` | `Drafts::start` | ported. A page that starts hidden writes at once and runs no timer. |
| `window.AIIA_FEEDBACK_DRAFTS` | none | dropped. Only tests of the old page read it. |

## What S3 needs from the others, and what they need from S3

| Slice | Needs from S3 | Gives to S3 |
| --- | --- | --- |
| S2 | `Tabs`, `ComposerPort::remember_unsent`, `NewTaskHint` | `Live::{typed, switch_began, switch_settled, read, countdown, load_details}` |
| S4 | `Tabs::{switch, ring_colors, clear_local}` after a submit, `ComposerPort::{request_focus, apply_pending_focus}`, `ctx.typing`, `ctx.active`. The shortcut `[` and `]` click `.task-tab:not(.hidden)`, which the delegated handler takes. | |
| S5 | `ComposerPort::on_loaded` for the character counter after a load | |
| S6 | | `Images::{current, replace}`. Pictures of a task come back through `ComposerPort::restore`. The image part of B-19 is covered by unit tests only. |
| S7 | `BoardHooks::show_cached`, `BoardHooks::show_remembered_options`, `BoardHooks::show_details` | The prompt, the options and the `data-rendered-task-id` mark on `#options-container` |
| S8 | `NewTaskHint::visual(count)` | The notifier that decides when the card shows |
| S9, S10 | nothing | |
