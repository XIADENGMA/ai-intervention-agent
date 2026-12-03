# API map: ui-s3-tabs (slice S3)

JavaScript sources of S3 (`slices.md` section 2): `multi_task.js:153-263`, `:388-528`, `:615-807`, `:2316-2860`, `:3843-4178`, and all of `feedback_drafts.js`.
Rust: `aiia-ui::{tabs, composer_port, unsent_bar, deep_link, host, one_shots}` on `aiia-ui-core::{drafts, unsent, deep_link, switch_lock, focus_request, tab_overflow, task_diff}`.

Every observable name of those ranges has a row. The Notes column says what the row is:

- **ported**: the behavior is copied and checked against the old script.
- **seam**: S3 fills a slot of `ctx.seams()` that the other slices call.
- **S2, S4, S6, S7, S8**: the range holds the name, but another slice owns it. The row says where it went.
- **dropped**: no Rust twin, with the reason.

## How the slice plugs in

| Need | Rust |
| --- | --- |
| Start | One `Init { name: "tabs", run: tabs::init }` line in `registry::INITS`. It binds the composer, draws the tabs, fills three seams and shows the Bark toast of a test link. |
| Seam `Tabs` | `WebTabs`: `render`, `ring_colors`, `clear_local`, `set_active`, `apply_deep_link`, `switch`. S2's board calls it. |
| Seam `ComposerPort` | `WebComposer`: `snapshot`, `restore`, `clear`, `focus`, `request_focus`, `apply_pending_focus`, `on_loaded`, `loaded`, `remember_unsent`. |
| Seam `NewTaskHint` | `WebNewTaskHint`: `show` hands the tasks to the `Notifier` seam, `visual` draws the in-page card. |
| What S3 asks of the page | One trait, `host::Host`. `Standalone` is the stopgap that `page_host` returns. The lead replaces that one line, see "Glue for the lead". |
| Test without a browser | `Rig` style tests in each module: a fake `TabsView`, `ComposerView`, `UnsentView`, `HintView` and `SwitchPage`, a `RecordingHost`, and the doubles of `seams::doubles`. |

## Glue for the lead

The tree of S3 alone has no S2, S7 or S8, so three things are stand-ins. A scratch tree that merges S2 and adds them runs the browser test (`tools/browser/ui_s3_tabs.mjs`).

1. `host::page_host` returns `Standalone`. Return a host that sends `typed`, `switch_began`, `switch_settled` and the failed-switch read to `ctx.seams().live` (S2's `Live`), `countdown` to `Live::countdown`, and `show_cached` and `show_remembered_options` to S7. `switch_began` makes the task active through the board and the `Tabs::set_active` seam, so `Switcher` does not do it twice.
2. S2's `BoardHooks` need a forwarder for `remember_unsent` (to `ComposerPort::remember_unsent`), `apply_pending_focus` (to `ComposerPort::apply_pending_focus`) and `switch_task` (to `Tabs::switch`). S2's `Details` seam goes to `Live::load_details`.
3. S2's `tasks_sync::facts::deep_link_id` and S3's `deep_link::read_location` both read the address. Keep one: `aiia_ui_core::deep_link::read` is the rule that is recorded from the old script. S2's `TabsProbe` double needs `fn switch(&self, _id: &TaskId) {}` since the seam has a sixth method now.
4. `FlatCatalog::render` of the foundation returns the raw text (`s1-integration.md`). The hint says `Received {count, plural, one {# new question} other {# new questions}}` until a catalog runs the ICU pass. B-14 passes in the scratch tree with a catalog that calls `aiia_ui_core::i18n::render_message`.

The two pieces that the scratch tree uses, as the lead can write them:

```rust
pub struct LiveHost {
    pub ctx: AppCtx,
}

impl Host for LiveHost {
    fn typed(&self) {
        self.ctx.seams().live.typed();
    }
    fn switch_began(&self, id: &TaskId) {
        self.ctx.seams().live.switch_began(id);
    }
    fn switch_settled(&self) {
        self.ctx.seams().live.switch_settled();
    }
    fn read_after_failed_switch(&self) {
        self.ctx.seams().live.read(ReadReason::ActivateFailed);
    }
    fn countdown(&self, id: &TaskId) -> Option<Countdown> {
        self.ctx.seams().live.countdown(id)
    }
    fn show_cached(&self, task: &Task) {
        // S7: the prompt and the placeholder of the cached task.
    }
    fn show_remembered_options(&self) {
        // S7: the boxes of the active task from `per_task`.
    }
}

struct Forward(AppCtx);

impl BoardHooks for Forward {
    fn remember_unsent(&self, removed: &[TaskId], completed: &[TaskId]) {
        self.0.seams().composer.remember_unsent(removed, completed);
    }
    fn apply_pending_focus(&self) {
        self.0.seams().composer.apply_pending_focus();
    }
    fn switch_task(&self, id: &TaskId) {
        self.0.seams().tabs.switch(id);
    }
    // `show_remembered_options` and `show_details` are S7's.
}
```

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
| `restoreComposerInputs` | seam `ComposerPort::restore(text, images)` | ported for the text and the pictures. The options are not restored here. The old script draws them again from `taskOptionsStates` in `updateOptionsDisplay`, which is S7's (`Host::show_remembered_options`). |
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
| `getDeepLinkedTaskIdFromUrl` | `aiia_ui_core::deep_link::read`, `deep_link::read_location` | ported. Keys `task_id`, `taskId`, `tid` in that order. An id of more than 200 UTF-16 units is ignored. `aiia_test` with `1`, `true` or `yes` returns no id and sets the Bark flag. There is no hash form. |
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
| `switchTask` | `tabs::switch::Switcher::switch`, seam `Tabs::switch` | ported. Order: lock begin and cap, `taskSwitchStart` on `window`, make the task active through the host, draw tabs and ring colors, show the cached prompt when it has text, the remembered options, `POST /api/tasks/{id}/activate` (10 s), the details, the 200 ms minimum lock, `taskSwitchComplete`. The success is read from the JSON `success` field whatever the HTTP status. The Rust call returns at once and the rest runs on the spawner. A switch to the task that is already active posts again, as before. The lock is `switch_lock::SwitchLock`. |
| `_recoverFromFailedActivate` | `Switcher` failure branch, `Host::read_after_failed_switch` | ported. Shows `status.switchFailed`, and when the task is still active reads the list once after 250 ms. |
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
| `handleRealtimeTextareaAutosave` | `WebComposer::on_text_input` | ported. Stamps `lastFeedbackTypingAtMs` and `lastFeedbackTypingTaskId` (`ctx.typing`), and tells the host (`Host::typed`) so that S2 can extend a countdown that waits. The text goes into the record of the active task. |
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
| S4 | `Tabs::{switch, ring_colors, clear_local}` after a submit, `ComposerPort::{request_focus, apply_pending_focus}`, `ctx.typing`, `ctx.active`. The shortcut `[` and `]` click `.task-tab:not(.hidden)`, which the delegated handler takes. | `Host::countdown` |
| S5 | `ComposerPort::on_loaded` for the character counter after a load | |
| S6 | | `Images::{current, replace}`. Pictures of a task come back through `ComposerPort::restore`. The image part of B-19 is covered by unit tests only. |
| S7 | `Host::show_cached`, `Host::show_remembered_options`, `BoardHooks::show_details` | The prompt, the options and the `data-rendered-task-id` mark on `#options-container` |
| S8 | `NewTaskHint::visual(count)` | The notifier that decides when the card shows |
| S9, S10 | nothing | |
