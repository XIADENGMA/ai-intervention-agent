# ui-live slice: API map

This page maps the live-update, countdown and task-list code of the old page to its Rust port. The page wrapper (S2, S3, S4) ports from it.

- JavaScript: `multi_task.js` (the ranges `:337-387`, `:529-614`, `:808-2315` of S2, the countdown part of `:3221-3842` of S4, and the helpers of S3 that the list needs), the constants at `:144-149`, and `app.js:2186-2192` (`noteServiceAnswered`).
- Rust: `aiia_ui_core::{js, backoff, leader, sse_events, live, task_diff, countdown, board}`, with the wire types in `aiia_types` (`Task`, `TaskStatus`, `TasksResponse`, `TaskDetail`, `TaskDetailResponse`, `ExtendRequest`, `ExtendResult`, `SseEvent`, `ApiError`).
- Out of scope: the DOM, real `fetch`, `EventSource` and `BroadcastChannel`, the timers themselves, the settings dialog and the composer.

## Wiring

Two machines share the page. `LiveSync` decides when to read the task list. `Board` reads it, applies it and runs the countdowns. Each has one entry, `handle(now_ms, input)`, and returns the effects to carry out, in order. Nothing in them waits, reads a clock or touches the page.

```rust
use aiia_ui_core::board::{self, Board, BoardConfig};
use aiia_ui_core::live::{self, LiveConfig, LiveSync};

let mut live = LiveSync::new(LiveConfig { client_id, hidden, event_source, channel });
let mut board = Board::new(BoardConfig { hidden, deep_link });

// `now_ms` is `Date.now()`. Each function handles one event of the page.
fn on_live(input: live::Input) {
    for effect in live.handle(now_ms(), input) {
        match effect {
            live::Effect::ReadTasks { reason } => on_board(board::Input::ReadTasks { reason }),
            live::Effect::AbortRead => on_board(board::Input::AbortRead),
            other => run_live_effect(other), // timers, stream, channel, status, toast
        }
    }
}

fn on_board(input: board::Input) {
    for effect in board.handle(now_ms(), input) {
        match effect {
            board::Effect::ReadFinished { reason, ok } => {
                on_live(live::Input::ReadDone { reason, ok, random: Some(js_random()) })
            }
            board::Effect::SnapshotLoaded => on_live(live::Input::SnapshotLoaded),
            other => run_board_effect(other), // timers, requests, draws, notices, storage
        }
    }
}
```

`handle` returns before any effect runs, so one machine can feed the other without re-entry. The page keeps one timer per name. When a timer fires it sends `Timer { timer }` to the machine that set it.

### Which event of the page becomes which input

| Event of the page | Input |
| --- | --- |
| Boot, `startTasksPolling()` and `startTasksHealthCheck()` | `live::Input::StartPolling`, `live::Input::StartHealthCheck` |
| `stopTasksPolling(keepSse)`, `stopTasksHealthCheck()` | `live::Input::StopPolling { keep_sse }`, `live::Input::StopHealthCheck` |
| `refreshTasksList()` | `live::Input::RefreshTasksList` |
| `visibilitychange` | `Visibility { hidden }` to both machines |
| `beforeunload`, `online`, `pageshow` | `live::Input::BeforeUnload`, `Online`, `PageShow { persisted }` |
| The first reply of an `EventSource`, an event, an error | `live::Input::SseOpen`, `SseEvent`, `SseError`, each with the id from `OpenSource` |
| A message on the channel | `live::Input::ChannelMessage { message }`, the data as it was posted |
| `window.suppressLocalConfigChangedEcho(ms)` | `live::Input::SuppressConfigEcho { ms }` |
| A key pressed in the answer box | `board::Input::Typed` |
| `switchTask(id)` starts, its lock ends | `board::Input::SwitchBegan { task_id }`, `board::Input::SwitchSettled` |
| A submit that the server accepted | `board::Input::ClearCountdown { task_id }` |
| A `fetch` that an effect asked for has ended | `ReadAnswered`, `ExtendAnswered`, `DetailsLoaded` |

## What changes for a caller

1. Time is an argument. Every `handle` takes `now_ms`, the wall clock in milliseconds since 1970. The clock that the countdown needs for its own ticks is the same one, and the server offset keeps the two apart.
2. Decisions come out as values. A call that the old page made (`setTimeout`, `fetch`, `showStatus`, `sessionStorage.setItem`) is an `Effect`. The page runs it. The machine never learns whether it worked, only what the page tells it with the next input.
3. A read has a ticket. `Board` gives each read a number in `FetchTasks { ticket }`. The page answers with `ReadAnswered { ticket, result }`. A late answer of a read that was aborted is ignored.
4. A timer is a name. There is one handle per name, as in the old page. A one-shot timer that has fired still counts as set until the next call clears it. This is a quirk of the old page, and the recorded traces show it.
5. Randomness is an argument. `ReadDone` carries `random`, a number in `[0, 1)`, and the machine uses it only for the jitter after a failed poll.
6. Texts for the reader come from the page. The core returns the numbers and the keys, such as `hint_label(translated, count)` and `config_changed_hint(translated, data)`. The lookup of a language text stays in the wrapper.
7. Typed values. A countdown is whole seconds in `Task` (`remaining_time`, `auto_resubmit_timeout` are `i64`). The JavaScript reads them as doubles. Fractions never come from the server.
8. Facts about the page are arguments too. Whether the answer box holds text, which option boxes are ticked and how many images wait are read by the wrapper and passed to `typed_feedback`, `selected_options` and `auto_answer`.

## Inputs and effects

### `LiveSync`

| Effect | What the page does |
| --- | --- |
| `SetTimer { timer, delay_ms, repeat }` | `setTimeout` or, with `repeat`, `setInterval`, under the name `poll`, `health_check`, `reconnect`, `debounce`, `election`, `watchdog` or `heartbeat`. |
| `ClearTimer { timer }` | `clearTimeout` of that name. It is safe when the timer has fired. |
| `OpenSource { source, url }` | `new EventSource(url)`. Listen for `open`, `error` and the events `task_changed`, `config_changed`, `gap_warning`, `heartbeat`. Send each back with this `source`. `url` is `sse_events::events_url(last_event_id)`. |
| `CloseSource { source }` | `source.close()`. |
| `OpenChannel { name }`, `CloseChannel` | `new BroadcastChannel(name)`, `channel.close()`. |
| `Post { message }` | `channel.postMessage(message)`. The message serializes with the keys of the old page (`type`, `clientId`, `ts`, `leaderId`, and so on). |
| `Status { state }` | `_setSseStatus(state)`: the dot, the title and the words of the stream. |
| `ReadTasks { reason }` | Send `board::Input::ReadTasks { reason }`. The board decides whether a hidden page or a switch holds it back. |
| `AbortRead` | Send `board::Input::AbortRead`. |
| `Listen { event }` | Add the page listener once. It sends the matching input. |
| `ConfigChanged { data }` | Show the toast `config_changed_hint(translated, data)`. |

### `Board`

| Effect | JavaScript call it stands for |
| --- | --- |
| `SetTimer`, `ClearTimer` for `ticker`, `new_task_hint`, `deep_link`, `read_again` | `setInterval`, `setTimeout` of the shared ticker (1 s, repeating), the 150 ms hint, the deep link and the read that is made again at once. |
| `FetchTasks { ticket }` | `fetch("/api/tasks", { cache: "no-store" })`, stopped after `board::READ_TIMEOUT_MS`. Answer with `ReadAnswered`. |
| `AbortRead { ticket }` | `AbortController.abort()` for that request. |
| `ReadFinished { reason, ok }` | Send `live::Input::ReadDone`. |
| `SnapshotLoaded` | Send `live::Input::SnapshotLoaded`. |
| `ServiceAnswered` | `noteServiceAnswered()`. `board::closed_card_may_leave(closed_at_ms, now_ms)` decides whether the card goes. |
| `Draw { task_id, remaining, offset }` | The number and the circle of the ring of a task (`tickTaskCountdown`, `forceUpdateAllTaskCountdowns`). A task without a ring on screen is left alone. |
| `Extend { task_id }` | `POST /api/tasks/{id}/extend` with 60 seconds and the reason `typing`. Answer with `ExtendAnswered`. |
| `AutoSubmit { task_id }` | `autoSubmitTask(taskId)`: ask `countdown::auto_answer` and, when it says `NeedPrompt`, `countdown::prompt_answer`. |
| `Notify`, `NotifyAfterSettings` | `showNewTaskNotification(count, undefined, summary)`, at once or after the notification settings loaded (at most `task_diff::NOTIFICATION_SETTINGS_WAIT_MS`). |
| `Store`, `Unstore` | `sessionStorage.setItem`, `removeItem`. |
| `RememberUnsent { removed, completed }` | `rememberUnsentText(removed, completed)`. Not sent when both lists are empty. |
| `ForgetTask { task_id }` | The composer part of `clearTaskLocalState`: text, ticks, options and images of that task. |
| `ActiveChanged { from, to }` | `parkComposerOf(from)`, then `loadComposerOf(to, from)`. |
| `ShowRememberedOptions` | `showRememberedOptionsOfActiveTask()`. |
| `RecolorRings { from, to }` | `updateCountdownRingColors(from, to)`. |
| `ShowContentPage`, `ShowNoContentPage` | `showContentPage()`, `showNoContentPage()`. |
| `RenderTabs` | `renderTaskTabs()`. Read `Board::tasks()`, `Board::countdown_view` and `task_diff::tabs_plan`. |
| `LoadDetails { task_id }` | `loadTaskDetails(id)`. Answer with `DetailsLoaded`. |
| `SwitchTask { task_id }` | `switchTask(id)` for a deep link. |
| `RememberOptions { task_id, options, defaults }` | `rememberTaskOptionSet(...)`. |
| `ShowDetails { task_id }` | `updateDescriptionDisplay`, `updateOptionsDisplay`, `updateFeedbackPlaceholder` for the task whose details came. |
| `ApplyPendingFocus` | `maybeApplyPendingInputFocus()`. |
| `Reload` | `location.reload()` after a sign-in ended and nothing would be lost. |
| `ShowSignInEnded` | `showStatus(_t("status.signInEnded"), "error")`. |

## `multi_task.js`: top-level names

"Dropped" means that nothing in the Rust port stands for it, and the reason is given. "S3", "S5", "S7" and "S8" name the slice that owns the code. The line numbers are those of `multi_task.js`.

### Debug and text lookup (`:54-100`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `_t` | dropped | The wrapper looks up texts. The core takes the translated text as an argument. |
| `_debugLogEnabled`, `_debugLog`, `_debugSseTaskChanged`, `_debugSseDetail` | dropped | Debug printing of the old page. A wrapper that wants it can log the effects. |

### Typing constants (`:144-149`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `TYPING_HOLD_IDLE_MS` | `countdown::TYPING_HOLD_IDLE_MS` | 10 s without a key ends the hold. |
| `TYPING_HOLD_TRIGGER_S` | `countdown::TYPING_HOLD_TRIGGER_S` | The hold starts when 15 s or less remain. |
| `TYPING_EXTEND_MIN_GAP_MS` | `countdown::TYPING_EXTEND_MIN_GAP_MS` | Two extensions are at least 6 s apart. |
| the `seconds: 60` of `maybeAutoExtendCountdownForTyping` | `countdown::TYPING_EXTEND_SECONDS` | The body of the extend request. |
| the `1000` of the shared ticker | `countdown::TICK_MS` | |
| `RETRY_INTERVAL_MS` inside `autoSubmitTask` (`30 * 1000`) | `countdown::AUTO_SUBMIT_RETRY_MS` | A task is answered at most once in 30 s. |

### Clipboard and links (`:153-263`)

`_writeToClipboard`, `buildTaskDeepLink`, `copyTaskIdToClipboard`, `_flashCopyOnSourceElement`, `copyTaskLinkToClipboard` belong to S3 (F-006). They are DOM and clipboard code. The page keeps the link rule: `getDeepLinkedTaskIdFromUrl` hands the id to `BoardConfig.deep_link`.

`configureMarkedSecurityOnce` (`:264`) and its flag `window.__aiiaMarkedSecurityConfigured` (`:260`) belong to S7. They set up the Markdown renderer and have no part in the live rules.

### Page state (`:316-335`, and the `window.` defaults at `:1-142`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `currentTasks`, `window.currentTasks` | `Board::tasks()` | The tasks of the last list applied. |
| `activeTaskId` | `Board::active_task_id()` | |
| `taskCountdowns` | `Countdowns` entries, `Board::countdown_view(task_id)` | `entry.remaining` and `entry.timeout` as `task_diff::Countdown`. |
| `tasksCountdownTickerTimer` | `board::Timer::Ticker`, `CountdownState` | One shared ticker. |
| `tasksPollingTimer` | `live::TimerKind::Poll`, `TimerHandles.poll` | |
| `tasksHealthCheckTimer` | `live::TimerKind::HealthCheck`, `TimerHandles.health_check` | |
| `taskTextareaContents`, `taskOptionsStates`, `taskOptionSets`, `taskImages` | S3 and S5 own them | Their values enter the rules as arguments of `typed_feedback`, `selected_options` and `auto_answer`. |
| `pendingNewTaskCount`, `pendingNewTaskSummary`, `newTaskHintTimer` | `BoardState.pending_new_tasks`, `pending_summary`, `hint_timer`, `Timer::NewTaskHint` | |
| `hasLoadedTaskSnapshot` | `BoardState.snapshot_loaded`, `Effect::SnapshotLoaded` | |
| `feedbackPrompts` | S4 owns the config | `prompt_answer(Option<&str>)` takes the `resubmit_prompt` text. |
| `autoSubmitAttempted` | `CountdownState` (`attempts`) | The 30 s gate of `Countdowns::auto_submit`. |
| `barkTestOpenedPending`, `BARK_TEST_TOAST_MS`, `announceBarkTestOpened` | S8 | |
| `pendingDeepLinkedTaskId` | `BoardState.deep_link`, `BoardConfig.deep_link` | |
| `realtimeTextareaAutosaveBinding`, `realtimeOptionsAutosaveBinding` | S3 | |
| `window.lastLoadedDetailsTaskId` | `BoardState.last_details` | |
| `window.serverTimeOffset` | `Countdowns::offset_s()` | |
| `window.taskDeadlines` | `Countdowns::set_deadline`, `forget_deadline` | |
| `window.lastFeedbackTypingAtMs`, `lastFeedbackTypingTaskId` | `Countdowns::typed(now_ms, active)` | |
| `window.__aiiaTypingAutoExtendInFlight` | `CountdownState.extend_in_flight` | |
| `window.__aiiaTypingAutoExtendNextAtMs` | `CountdownState.extend_next_at_ms` | Set to now plus 6 s when a request starts. No request starts before then. |
| `window.__aiiaTypingAutoExtendBlocked` | `CountdownState.extend_blocked` | Set for a task when the server answers `extends_limit_reached`. The task is not extended again, and a countdown at zero stops waiting for the typing to end. |
| `window.__aiiaFocusInputRequestAtMs` | S3 | |
| `window.suppressLocalConfigChangedEcho(ms)` | `live::Input::SuppressConfigEcho { ms }` | `sse_events::extend_echo_window`, `echo_window_is_open`. |
| `window.__aiiaResetConfigChangedSuppression` | dropped | A hook for tests. A new `LiveSync` starts with the window closed. |
| `window.multiTaskModule.sseConnected` | `LiveState.sse_connected` | `LiveSync::state()`. |
| `window.multiTaskModule.sseSharedMode` | derived from `LiveState` | `"direct"` when `channel` is false, else `"leader"` when `is_leader`, else `"follower"`. |
| `window.multiTaskModule`, `window.refreshTasksList` | the two machines | See the table of events above. |

### Task lookups and the active task (`:337-528`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `normalizeTaskIdValue`, `getTaskIdString` | dropped | An id is a `String` in `Task`. The empty id stands for no id, as before. |
| `findTaskById` | `slice::iter().find` on `Board::tasks()` | |
| `findOpenTaskById` | `task_diff::is_open` | |
| `findFirstOpenTask` | `task_diff::refresh_state(...).next_active_id` | |
| `setActiveTaskId` | private `Board::set_active`, `Effect::ActiveChanged`, `Effect::RecolorRings` | The page parks and loads the composer on the effect (S3). |
| `cloneTaskImagesForState`, `refreshFeedbackCharCounter`, `saveComposerState`, `clearComposerInputs`, `restoreComposerInputs`, `parkComposerOf`, `loadComposerOf` | S3, S5 | DOM and composer code. |
| `_buildTaskListDiff` | `task_diff::list_diff` | |
| `_buildTaskRefreshState` | `task_diff::refresh_state` | |
| `clearTaskLocalState` | private `Board::forget_task`, `Countdowns::forget_task`, `Effect::ForgetTask` | |

### Unsent text and deep links (`:649-807`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `unsentText`, `unsentTextBarBound`, `rememberUnsentText`, `unsentTextPreview`, `renderUnsentTextBar`, `restoreUnsentText`, `dismissUnsentText`, `bindUnsentTextBar` | S3 (F-009) | `Effect::RememberUnsent` is the call. |
| `getDeepLinkedTaskIdFromUrl` | S3 | The page reads the address and gives `BoardConfig.deep_link`. |
| `tryApplyDeepLinkedTask` | private `Board::try_deep_link`, `Timer::DeepLink`, `Effect::SwitchTask` | A link to a task that is not open leaves the link in place. |

### Prompts (`:808-838`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `fetchFeedbackPromptsFresh` | dropped | A plain `GET /api/get-feedback-prompts` with `cache: no-store`. The wrapper makes it. `countdown::prompt_answer` consumes the `resubmit_prompt` of the answer. |

### Poll and stream constants and state (`:839-886`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `TASKS_POLL_BASE_MS` | `backoff::POLL_BASE_MS` | 2 s. |
| `TASKS_POLL_MAX_MS` | `backoff::POLL_MAX_MS` | 30 s. |
| `TASKS_POLL_SSE_FALLBACK_MS` | `backoff::POLL_SSE_FALLBACK_MS` | 30 s. |
| `TASKS_POLL_TIMEOUT_MS` | `board::READ_TIMEOUT_MS` | 6 s. The board owns the request, so the limit sits with `FetchTasks`. |
| `tasksPollBackoffMs` | `LiveState.poll_backoff_ms` | |
| `tasksPollAbortController` | `BoardState.read_in_flight`, `Effect::AbortRead { ticket }` | |
| `tasksPollVisibilityHandlerInstalled` | `LiveState.listeners_installed`, `Effect::Listen` | |
| `_sseSource` | `LiveState.source` | The id that `OpenSource` gave. |
| `_sseConnected` | `LiveState.sse_connected` | |
| `_sseReconnectTimer`, `_sseDebounceTimer` | `TimerHandles.reconnect`, `TimerHandles.debounce` | |
| `_sseReconnectDelay`, `_sseOpenedAtMs` | `LiveState.reconnect_delay_ms`, `opened_at_ms`, `backoff::ReconnectBackoff` | |
| `SSE_STABLE_CONNECTION_MS`, `SSE_RECONNECT_MAX_MS`, `SSE_RECONNECT_MAX_AFTER_DROP_MS` | `backoff::SSE_STABLE_CONNECTION_MS`, `SSE_RECONNECT_MAX_MS`, `SSE_RECONNECT_MAX_AFTER_DROP_MS` | 10 s, 5 s, 30 s. |
| `SSE_SHARED_CHANNEL_NAME` | `leader::CHANNEL_NAME` | `aiia:sse:v1`. |
| `SSE_SHARED_ELECTION_DELAY_MS`, `SSE_SHARED_LEADER_STALE_MS`, `SSE_SHARED_LEADER_HEARTBEAT_MS` | `leader::ELECTION_DELAY_MS`, `LEADER_STALE_MS`, `LEADER_HEARTBEAT_MS` | 160 ms, 5 s, 2 s. |
| `_sseSharedChannel`, `_sseSharedClientId`, `_sseSharedLeaderId`, `_sseSharedLeaderSeenAtMs`, `_sseSharedIsLeader` | `LiveState.channel`, `LiveConfig.client_id`, `leader_id`, `leader_seen_at_ms`, `is_leader` | |
| `_sseSharedElectionTimer`, `_sseSharedWatchdogTimer`, `_sseSharedLeaderHeartbeatTimer` | `TimerHandles.election`, `watchdog`, `heartbeat` | `leader::WATCHDOG_MS` is the 2.5 s of the watchdog. |
| `SSE_STATUS_CONNECTED`, `SSE_STATUS_RECONNECTING`, `SSE_STATUS_DISCONNECTED` | `backoff::SseStatus::{Connected, Reconnecting, Disconnected}` | |
| `SSE_STATUS_DISCONNECTED_DELAY_MS` | `backoff::SSE_STATUS_DISCONNECTED_DELAY_MS` | 5 s. `ReconnectBackoff::dropped` returns the status. |

### Status words and the config echo (`:888-996`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `_resolveSseStatusLabel`, `_sseStatusWords` | dropped | Text lookup. The wrapper maps `SseStatus` to words. |
| `_setSseStatus` | `Effect::Status { state }` | |
| `_suppressConfigChangedToastUntilMs` | private `LiveSync` field | Set by `Input::SuppressConfigEcho`. |
| `_isConfigChangedToastSuppressed` | `sse_events::echo_window_is_open` | The window is open while `now < until`. |
| `_lastEventId` | `LiveState.last_event_id` | |

### Stream and group of tabs (`:998-1583`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `_connectDirectSSE` | private `LiveSync::connect_direct`, `Effect::OpenSource`, `CloseSource`, `sse_events::events_url` | The handlers become `Input::SseOpen`, `SseEvent`, `SseError`. |
| `_sseNowMs` | dropped | Time is an argument. |
| `_settleSseBackoff` | `backoff::ReconnectBackoff::dropped` | A stream that lived 10 s or more resets the delay. |
| `_makeSseSharedClientId` | `leader::make_client_id(now_ms, random)`, then `LiveConfig.client_id` | `"tab-"`, the time in base 36, `"-"`, 8 digits of the random fraction in base 36. The page draws `random` once. |
| `_getBroadcastChannelCtor` | `LiveConfig.channel` (`ChannelSupport`) | The page probes once: `Works`, `None` or `Broken`. |
| `_postSseSharedMessage` | `Effect::Post`, `leader::Post` | |
| `_closeSseSource` | private `LiveSync::close_source`, `Effect::CloseSource` | |
| `_markSharedSseConnected` | private `LiveSync::mark_shared_connected` | |
| `_updateSharedLastEventId` | `sse_events::merge_last_event_id` | The larger number wins. A text that is not a number replaces. |
| `_scheduleSharedSseFetch` | private `LiveSync::schedule_read`, `TimerKind::Debounce` | A hidden page reads at once. |
| `_consumeSharedSseEvent` | private `LiveSync::leader_passed_on` | |
| `_broadcastSseLeader`, `_stepDownFromSseLeader`, `_becomeSseLeader` | private `LiveSync::broadcast_leader`, `step_down`, `become_leader` | |
| `_scheduleSseLeaderElection` | private `LiveSync::schedule_election`, `leader::election_delay_ms` | A request for 0 ms waits the standard 160 ms, as `delay \|\| 160` did. |
| `_handleSseLeaderMessage`, `_onSseSharedMessage` | `live::Input::ChannelMessage`, `leader::Incoming::parse`, `leader::contest` | The lower id leads. Ids compare by UTF-16 units. |
| `_startSseSharedWatchdog` | private `LiveSync::start_watchdog`, `leader::leader_is_lost` | |
| `_connectSharedSSE`, `_connectSSE`, `_disconnectSSE` | private `LiveSync::connect_shared`, `connect_sse`, `disconnect_sse` | |
| stream event names | `sse_events::StreamEvent`, `planned_read` | `task_changed` reads after 80 ms, `gap_warning` at once. |
| the text of the config toast | `sse_events::config_changed_hint` | |

### Poll, health check and the 401 guard (`:1584-1976`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `getNextBackoffMs` | `backoff::next_poll_backoff_ms(current_ms, random)` | The factor is 1.7, then the cap, then the jitter. |
| `SIGN_IN_RELOAD_GAP_MS`, `SIGN_IN_NOTICE_GAP_MS`, `SIGN_IN_RELOAD_MARK_KEY` | `board::SIGN_IN_RELOAD_GAP_MS`, `SIGN_IN_NOTICE_GAP_MS`, `SIGN_IN_RELOAD_MARK_KEY` | 30 s, 60 s, `aiia.signInReloadAt`. |
| `_signInReloadAtMs`, `_signInNoticeAtMs` | `BoardState.sign_in_reload_at_ms`, `sign_in_notice_at_ms` | |
| `_hasTypedInput` | the fact `ReadResult::SignedOut { typed_input }` | The wrapper reads the composer. |
| `_withinGap` | `board::within_gap` | A mark in the future is not a gap. |
| `_signInReloadAllowed`, `noteSignInEnded` | private `Board::sign_in_reload_allowed`, `sign_in_ended` | Effects `Store`, `Reload`, `ShowSignInEnded`. |
| `fetchAndApplyTasks` | `board::Input::ReadTasks`, `ReadAnswered`, `Effect::FetchTasks`, `ReadFinished` | Private `Board::read`, `read_answered`, `apply_answer`. |
| `scheduleNextTasksPoll` | private `LiveSync::schedule_next_poll` | |
| `startTasksPolling`, `stopTasksPolling` | `live::Input::StartPolling`, `StopPolling { keep_sse }` | |
| `startTasksHealthCheck`, `stopTasksHealthCheck` | `live::Input::StartHealthCheck`, `StopHealthCheck` | `backoff::health_check_restarts_polling`, `health_check_reconnects` are the two rules. |

### Switch lock and new tasks (`:1977-2084`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `isManualSwitching`, `manualSwitchSeq`, `taskListReadAfterSwitch` | `BoardState.switching`, `switch_seq`, `held_read`, `Board::is_switching()` | |
| `holdTaskListReadUntilSwitchSettles` | private `Board::hold` | A read during a switch waits for `SwitchSettled`. |
| `manualSwitchingTimer`, `MANUAL_SWITCH_LOCK_MS`, `MANUAL_SWITCH_LOCK_MAX_MS` | S3 | The lock timing belongs to `switchTask`. The board sees `SwitchBegan` and `SwitchSettled`. |
| `_newTaskSummary` | `task_diff::new_task_summary` | |
| `OFFLINE_RECOVERY_MARK_KEY`, `OFFLINE_RECOVERY_MARK_FRESH_MS`, `SEEN_TASK_IDS_KEY` | `task_diff::OFFLINE_RECOVERY_MARK_KEY`, `OFFLINE_RECOVERY_MARK_FRESH_MS`, `SEEN_TASK_IDS_KEY` | |
| `_readSeenTaskIds`, `_rememberSeenTaskIds` | `task_diff::parse_seen_ids`, `seen_ids_text`, `Effect::Store` | |
| `NOTIFICATION_SETTINGS_WAIT_MS` | `task_diff::NOTIFICATION_SETTINGS_WAIT_MS` | |
| `_afterNotificationSettings` | `Effect::NotifyAfterSettings` | |
| `_consumeOfflineRecoveryMark` | private `Board::consume_offline_mark`, `task_diff::offline_mark_is_fresh` | The mark is removed whenever it was read. |
| `updateTasksList` | private `Board::update_tasks_list` | It sits behind `ReadAnswered`. |
| `updateTasksStats` | dropped | The function returns at once. |

### Tabs (`:2316-2860`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `_buildTaskTabRenderState`, `renderTaskTabs` | `task_diff::tabs_plan`, `TabsPlan`, `TabsMode` | The page builds the DOM from the plan. |
| `createTaskTab` | `task_diff::tab_view`, `TabView`, `Ring`, `display_name`, `iteration_badge`, `countdown_is_off`, `or_default_total` | |
| `clampTabHeaderLabel` | `task_diff::clamp_header_label` | |
| `taskTabCopyHint`, `refreshTaskTabTooltips`, `_cssEscape`, `_updateTabsOverflowHint`, `_tabsOverflowListenersInstalled`, `_installTabsOverflowHintListeners` | S3 | DOM code. |
| `switchTask`, `_recoverFromFailedActivate` | S3 | The activation request and its failure rules. The failure reads the list again with `ReadReason::ActivateFailed`. |
| `updateCountdownRingColors` | `Effect::RecolorRings`, `task_diff::ACTIVE_RING_STROKE`, `INACTIVE_RING_STROKE` | |

### Options, details and rendering (`:2861-3220`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `rememberTaskOptionSet`, `showRememberedOptionsOfActiveTask` | `Effect::RememberOptions`, `Effect::ShowRememberedOptions` | S5 stores them. |
| `loadTaskDetails` | `Effect::LoadDetails`, `board::Input::DetailsLoaded` | Private `Board::details_loaded`. The details start a countdown for a task that the list gave none. |
| `updateDescriptionDisplay`, `updateFeedbackPlaceholder`, `updateOptionsDisplay` | `Effect::ShowDetails` | S7 and S5 own the rendering. |

### Countdown (`:3221-3576`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `_getOrCacheCountdownDom` | dropped | A cache of DOM nodes. The page may keep its own. |
| `forceUpdateAllTaskCountdowns` | `Countdowns::redraw_all`, `countdown::redraw_numbers` | Not in a hidden page. |
| `installCountdownVisibilitySyncHandlerOnce`, `window.tasksCountdownVisibilityHandlerInstalled` | `board::Input::Visibility { hidden }` | A page that is shown again redraws and catches up. The flag only kept the page from adding the listener twice. The wrapper adds one listener, so the flag is dropped. |
| `TASK_COUNTDOWN_SHARED_TIMER_SENTINEL` | dropped | A marker for a running entry. The entry keeps a flag. |
| `calculateTaskCountdownRemaining` | `countdown::remaining_at` | |
| `hasRunningTaskCountdowns`, `stopSharedTaskCountdownTickerIfIdle`, `ensureSharedTaskCountdownTicker` | private `Countdowns` methods, `Timer::Ticker` | |
| `_clearTaskCountdown` | `Countdowns::clear`, `board::Input::ClearCountdown` | |
| `isUserActivelyTyping` | `Countdowns::is_typing` | |
| `maybeAutoExtendCountdownForTyping` | private `Countdowns::maybe_extend`, `extend_done`, `Effect::Extend` | |
| `tickTaskCountdown`, `tickAllTaskCountdowns` | `Countdowns::tick_all`, private `tick` | |
| `startTaskCountdown` | `Countdowns::start` | |
| `autoSubmitTask` | `Countdowns::auto_submit`, `Effect::AutoSubmit`, `countdown::auto_answer`, `prompt_answer` | The 30 s gate, the answer and the prompt rule. |
| `collectImagesForTask` | the count passed to `auto_answer` | S6 owns the images. |
| `collectTypedFeedbackForTask` | `countdown::typed_feedback` | |
| `collectSelectedOptionsForTask` | `countdown::selected_options`, `chosen_options`, `saved_option_boxes`, `DrawnOptions`, `SavedOptions`, `OptionBox` | |

### Submit, hints and boot (`:3677-4178`)

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `_showSubmitFailure`, `submitTaskFeedback` | S4 | Submit and its outcome rules. A submit that the server accepted sends `ClearCountdown`. |
| `showNewTaskVisualHint`, `showNewTaskNotification` | S3, S8 | `Effect::Notify` is the call. `task_diff::hint_label` is the text rule of the hint. |
| `initMultiTaskSupport` | the page boot | It sends `StartPolling` and `StartHealthCheck`. |
| `refreshTasksList` | `live::Input::RefreshTasksList` | |
| `FOCUS_REQUEST_FRESH_MS`, `requestFeedbackInputFocus`, `maybeApplyPendingInputFocus` | S3 | `Effect::ApplyPendingFocus`. |
| `handleRealtimeTextareaAutosave` | S3 | Its effect on the countdown is `board::Input::Typed`. |
| `handleRealtimeOptionsAutosave`, `bindRealtimeTextareaAutosave`, `bindRealtimeOptionsAutosave`, `setupRealtimeAutosaveListeners` | S3 | DOM and storage. |

## `app.js`

| JavaScript | Rust | Notes |
| --- | --- | --- |
| `CLOSED_CARD_GRACE_MS` (`:2051`) | `board::CLOSED_CARD_GRACE_MS` | 5 s. |
| `noteServiceAnswered` (`:2186-2193`) | `board::closed_card_may_leave(closed_at_ms, now_ms)`, `Effect::ServiceAnswered` | A clock that went back lets the card go. |
| `refreshPageSafely` (`:2195`) | the wrapper's reload, the same call as `Effect::Reload` | A reload with two fallbacks. No decision in it. |
| `stopContentPolling` (`:2216`) | dropped | It only logs that polling is off. |

## Rules ported outside the listed ranges

The brief names `multi_task.js:3284-3507` and the constants for the countdown. These rules were ported too, because the countdown cannot be tested without them:

- `autoSubmitTask`, `collectTypedFeedbackForTask`, `collectSelectedOptionsForTask` (`:3509-3676`): `countdown::{auto_answer, prompt_answer, typed_feedback, selected_options, ...}`.
- `noteServiceAnswered` of `app.js`: `board::closed_card_may_leave`.
- `_buildTaskTabRenderState`, `createTaskTab`, `clampTabHeaderLabel` (S3): `task_diff`.

## Tests

| Recorder (runs the old code) | Vectors | Replay |
| --- | --- | --- |
| `tools/golden/js/ui_js.mjs` | `contract/vectors/ui_js.json.gz` | `crates/aiia-ui-core/tests/vectors_ui_js.rs` |
| `tools/golden/js/ui_task_diff.mjs` | `ui_task_diff.json.gz` | `vectors_ui_task_diff.rs` |
| `tools/golden/js/ui_live.mjs` | `ui_live.json.gz`, `ui_live_random_1.json.gz`, `ui_live_random_2.json.gz` | `vectors_ui_live.rs` |
| `tools/golden/js/ui_board.mjs` | `ui_board.json.gz`, `ui_board_random_1.json.gz`, `ui_board_random_2.json.gz` | `vectors_ui_board.rs` |
| `tools/golden/js/ui_answer.mjs` | `ui_answer.json.gz` | `vectors_ui_answer.rs` |

The recorders run the real `multi_task.js` in a Node `vm` context. A fake clock, a fake `Date`, a fake `EventSource`, a fake `BroadcastChannel` and a fake `fetch` give each script of events a fixed time line. Calls of the page that need the DOM are replaced by spies, and each spy writes one effect. The random worlds come from a seeded generator, so a second run writes the same bytes. The mutation checks are logged in `docs/rust-rewrite/decisions/ui-live.tsv`.

## Known differences from the old page

- `serde_json` refuses a lone surrogate escape and a number that does not fit a double (`1e999`). `JSON.parse` takes both. The server never sends them.
- A list that says `success: true` and has no `tasks` ends the read as failed in Rust, after the service has been marked as answering and the server offset has been noted. The old page goes on with an empty diff and stops with an error in the middle of applying the list. The server always sends `tasks` with `success: true`.
- `undefined` where a number is expected is `NaN` in the model.
- A task id that equals a name of `Object.prototype` (`constructor`, `toString`) is an ordinary id in Rust. The old page keeps deadlines and entries in plain objects, so such an id finds a function that every object inherits. The server makes ids of the form `YYYYMMDD-HHMMSS-...`.
- A label cut inside a surrogate pair gives U+FFFD in Rust where the old page kept the lone half.
- `predefined_options_defaults` that is not a list of booleans and a `resubmit_prompt` that is not text cannot be typed. The server never sends them. The replay maps them to the nearest typed value for the comparison.
