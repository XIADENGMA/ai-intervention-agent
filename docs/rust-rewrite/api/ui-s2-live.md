# API map: ui-s2-live (slice S2, live updates)

JavaScript of this slice (brief F6): `multi_task.js:337-387`, `:529-614`, `:808-2315` and `app.js:2195-2219`.
Rust: `aiia_ui::tasks_sync` (the driver), `aiia_ui_web::{sse, channel}` (the browser guards), and the machines of `aiia-ui-core` that `api/ui-live.md` maps.

The rules are in `aiia-ui-core` and were ported with `ui-live`: `LiveSync` decides when to read the list, `Board` reads it and applies it. This slice adds the code that connects them to the browser and to `AppCtx`. A name in the Notes column means:

- **core**: the rule lives in a machine of `aiia-ui-core`. The row says which. `api/ui-live.md` has the full mapping.
- **driver**: the code of this slice that carries the effect out.
- **dropped**: no Rust twin, with the reason.
- **later (Sx)**: the owner is another slice.

## How the driver is wired

| Need | Rust |
| --- | --- |
| Start with the page | `Init { name: "live", run: tasks_sync::init }` in `registry::INITS`. It makes the `WebPage` and starts the `Driver`. |
| The two machines | `Driver.live` (`LiveSync`) and `Driver.board` (`Board`). `Driver::feed_live` and `feed_board` give an input and carry out the effects, in order. |
| The browser | The trait `Browser` (`WebBrowser`): visibility, `EventSource` support, the channel probe, the query, `Math.random`, the stream, the channel, the page listeners, reload. |
| The shell | The trait `Page` (`WebPage`): the pill, the two page cards, the answer box, the prompt, the path of the config file. |
| Requests | `tasks_sync::net`: `read_tasks`, `read_details`, `post_typing_extend`, `read_prompts`, `read_config`. Each returns a value, never an error to the caller. |
| Timers | `TimerSlots`, one slot per name of `TimerKind` and `board::Timer`. A guard that goes while its own callback runs waits in the `Graveyard`. |
| Tests without a browser | `tasks_sync::fakes`: `World`, `Bus`, `FakeBrowser`, `FakePage`. Two tabs share one `Bus`. |

The order of the effects follows the old page. One rule is easy to miss. A read that ends inside a feed does not tell `LiveSync` at once. It tells it when the outermost feed returns (`Driver::within`), because the code that awaited `fetchAndApplyTasks` resumed after the stack had unwound.

## multi_task.js:337-387

| JS | Rust | Notes |
| --- | --- | --- |
| `normalizeTaskIdValue`, `getTaskIdString` | none | dropped. An id is a `String` in `aiia_types::Task` and a `TaskId` in `AppCtx`. The empty id stands for no id. |
| `findTaskById` | `Iterator::find` on `AppCtx::tasks` or `Board::tasks()` | dropped as a function. |
| `findOpenTaskById` | `task_diff::is_open` | core |
| `findFirstOpenTask` | `task_diff::refresh_state(..).next_active_id` | core |

## multi_task.js:529-614

| JS | Rust | Notes |
| --- | --- | --- |
| `_buildTaskListDiff` | `task_diff::list_diff` | core |
| `_buildTaskRefreshState` | `task_diff::refresh_state` | core |

## multi_task.js:808-838, the prompts

| JS | Rust | Notes |
| --- | --- | --- |
| `fetchFeedbackPromptsFresh` | `net::read_prompts`, `Driver::fetch_prompts`, `Driver::prompts_arrived` | driver. An answer is taken only when `status` is `success` and `config` is an object. It replaces `AppCtx::prompts` and, with a `meta.config_file`, sets the path field (`Page::set_config_file_path`). Replay: `tasks_sync::tests::prompts` against `contract/vectors/ui_s2_live` (17 answers). |

## multi_task.js:839-886, constants and state

| JS | Rust | Notes |
| --- | --- | --- |
| `TASKS_POLL_BASE_MS`, `TASKS_POLL_MAX_MS`, `TASKS_POLL_SSE_FALLBACK_MS` | `backoff::POLL_BASE_MS`, `POLL_MAX_MS`, `POLL_SSE_FALLBACK_MS` | core |
| `TASKS_POLL_TIMEOUT_MS` | `board::READ_TIMEOUT_MS`, used by `net::read_tasks` as the timeout of the request | driver |
| `tasksPollBackoffMs` | `LiveState::poll_backoff_ms` | core |
| `tasksPollAbortController` | `Driver.reads`: ticket to `aiia_ui_web::http::AbortHandle` | driver. `Effect::AbortRead` aborts the handle. |
| `tasksPollVisibilityHandlerInstalled` | `LiveState::listeners_installed`, `Driver.listeners`, `Driver::listen` | The page also listens to `visibilitychange` from the start, for the board. |
| `_sseSource` | `Driver.sources`: stream id to the `EventStream` guard | driver |
| `_sseConnected` | `LiveState::sse_connected`, `AppCtx::conn`, `Live::sse_connected` | |
| `_sseReconnectTimer`, `_sseDebounceTimer` | `TimerKind::Reconnect`, `TimerKind::Debounce` in `Driver.live_timers` | |
| `_sseReconnectDelay`, `_sseOpenedAtMs` | `backoff::ReconnectBackoff` inside `LiveSync` | core |
| `SSE_STABLE_CONNECTION_MS`, `SSE_RECONNECT_MAX_MS`, `SSE_RECONNECT_MAX_AFTER_DROP_MS` | `backoff::*` | core |
| `SSE_SHARED_CHANNEL_NAME`, `SSE_SHARED_ELECTION_DELAY_MS`, `SSE_SHARED_LEADER_STALE_MS`, `SSE_SHARED_LEADER_HEARTBEAT_MS` | `leader::CHANNEL_NAME`, `ELECTION_DELAY_MS`, `LEADER_STALE_MS`, `LEADER_HEARTBEAT_MS` | core. `Driver` opens the channel by `CHANNEL_NAME`. |
| `_sseSharedChannel` | `Driver.channel`: the `ChannelPort` that `WebBrowser` makes from `aiia_ui_web::channel::Channel` | driver |
| `_sseSharedClientId` | `LiveConfig.client_id`, from `leader::make_client_id(now, Browser::random())` in `Driver::start` | |
| `_sseSharedLeaderId`, `_sseSharedLeaderSeenAtMs`, `_sseSharedIsLeader` | `LiveState` | core |
| `_sseSharedElectionTimer`, `_sseSharedWatchdogTimer`, `_sseSharedLeaderHeartbeatTimer` | `TimerKind::Election`, `Watchdog`, `Heartbeat` | |
| `SSE_STATUS_CONNECTED`, `SSE_STATUS_RECONNECTING`, `SSE_STATUS_DISCONNECTED` | `backoff::SseStatus`, `state::ConnState` | `ConnState::from(SseStatus)` |
| `SSE_STATUS_DISCONNECTED_DELAY_MS` | `backoff::SSE_STATUS_DISCONNECTED_DELAY_MS` | core |

## multi_task.js:888-996, the pill and the config echo

| JS | Rust | Notes |
| --- | --- | --- |
| `_resolveSseStatusLabel`, `_sseStatusWords` | `pill::pill(state, translate)`, private `text_or` | ported. The keys are `page.sseStatus.*` and the fallbacks are English. Replay: 267 cases of `ui_s2_live`. |
| `_setSseStatus` | `Driver::show_status`, `Page::show_pill`, `AppCtx::conn` | driver |
| `_suppressConfigChangedToastUntilMs`, `_isConfigChangedToastSuppressed` | `LiveSync` (`echo_until_ms`), `sse_events::echo_window_is_open` | core |
| `window.suppressLocalConfigChangedEcho` | `Live::suppress_config_echo(Option<f64>)`, and the wasm export `suppress_config_echo(ms)` | The seam is for S4 (settings). The export is for the browser test of G-06. |
| `window.__aiiaResetConfigChangedSuppression` | none | dropped. A hook for the old tests. A new `LiveSync` starts closed. |
| `_lastEventId` | `LiveState::last_event_id`, `sse_events::events_url` | core |

## multi_task.js:998-1583, the stream and the group of tabs

| JS | Rust | Notes |
| --- | --- | --- |
| `_connectDirectSSE` | `Driver::open_source`, `Browser::open_source`, `EventStream::open` | driver. The three handlers become `SourceEvent::{Open, Error, Message}` and then `Input::{SseOpen, SseError, SseEvent}`. |
| `_sseNowMs` | none | dropped. Time is an argument. |
| `_settleSseBackoff` | `backoff::ReconnectBackoff::dropped` | core |
| `_makeSseSharedClientId` | `leader::make_client_id` | core |
| `_getBroadcastChannelCtor` | `Browser::probe_channel(name) -> ChannelSupport` | driver. It tries `new BroadcastChannel` once and closes it. |
| `_postSseSharedMessage` | `Driver::post`, `ChannelPort::post` | driver |
| `_closeSseSource` | `Driver::close_source` | driver. A stream whose callback is running is buried and dropped after it. |
| `_markSharedSseConnected`, `_updateSharedLastEventId`, `_scheduleSharedSseFetch`, `_consumeSharedSseEvent` | `LiveSync` private methods, `sse_events::merge_last_event_id` | core |
| `_broadcastSseLeader`, `_stepDownFromSseLeader`, `_becomeSseLeader`, `_scheduleSseLeaderElection`, `_handleSseLeaderMessage`, `_onSseSharedMessage`, `_startSseSharedWatchdog` | `Input::ChannelMessage`, `leader::{Incoming, contest, leader_is_lost, election_delay_ms}` | core. The driver parses nothing. It passes the message as it came. |
| `_connectSharedSSE`, `_connectSSE`, `_disconnectSSE` | `LiveSync` private methods | core |

## multi_task.js:1584-1976, poll, sign-in and health check

| JS | Rust | Notes |
| --- | --- | --- |
| `getNextBackoffMs` | `backoff::next_poll_backoff_ms` | core. The driver draws `Browser::random()` when a read ends. |
| `SIGN_IN_RELOAD_GAP_MS`, `SIGN_IN_NOTICE_GAP_MS`, `SIGN_IN_RELOAD_MARK_KEY` | `board::*` | core |
| `_signInReloadAtMs`, `_signInNoticeAtMs` | `BoardState` | core |
| `_hasTypedInput` | `facts::has_typed_input`, `Driver::has_typed_input` | ported. The rule compares with `String(activeTaskId)`, so a task named `null` is skipped while no task is active. Replay: 710 cases of `ui_s2_live`. |
| `_withinGap`, `_signInReloadAllowed`, `noteSignInEnded` | `board::within_gap`, private `Board` methods | core. The effects `Store`, `Reload` and `ShowSignInEnded` run in the driver. |
| `fetchAndApplyTasks` | `Board` (`ReadTasks`, `ReadAnswered`), `Driver::start_read`, `read_answered`, `read_result`, `net::read_tasks` | The driver adds the facts that the board cannot see: the page cards, the storage and the typed input. |
| `scheduleNextTasksPoll`, `startTasksPolling`, `stopTasksPolling` | `live::Input::{StartPolling, StopPolling}`, private `LiveSync` methods | core |
| `startTasksHealthCheck`, `stopTasksHealthCheck`, `window.tasksHealthCheckTimer` | `Input::{StartHealthCheck, StopHealthCheck}`, `TimerKind::HealthCheck` | core. The handle lives in `Driver.live_timers`. |

## multi_task.js:1977-2084, the switch lock and the new tasks

| JS | Rust | Notes |
| --- | --- | --- |
| `isManualSwitching`, `manualSwitchSeq`, `taskListReadAfterSwitch`, `holdTaskListReadUntilSwitchSettles` | `BoardState`, private `Board::hold`, `Live::is_switching` | core |
| `manualSwitchingTimer`, `MANUAL_SWITCH_LOCK_MS`, `MANUAL_SWITCH_LOCK_MAX_MS` | none | later (S3). `switchTask` owns the lock time. It tells the board with `Live::switch_began` and `switch_settled`. |
| `_newTaskSummary` | `task_diff::new_task_summary` | core |
| `OFFLINE_RECOVERY_MARK_KEY`, `OFFLINE_RECOVERY_MARK_FRESH_MS`, `SEEN_TASK_IDS_KEY` | `task_diff::*` | core. `Driver::storage_facts` reads the two keys while no list has been applied. |
| `_readSeenTaskIds`, `_rememberSeenTaskIds`, `_consumeOfflineRecoveryMark` | `task_diff::{parse_seen_ids, seen_ids_text, offline_mark_is_fresh}`, `Effect::{Store, Unstore}` | core. The driver writes the session storage. |
| `NOTIFICATION_SETTINGS_WAIT_MS`, `_afterNotificationSettings`, `window.__aiiaNotificationSettingsApplied` | `task_diff::NOTIFICATION_SETTINGS_WAIT_MS`, `Driver::announce_after_settings`, `BoardHooks::settings_applied` | driver. The notice waits for the future that S9 returns, for 3 s at most. |

## multi_task.js:2085-2315, the list

| JS | Rust | Notes |
| --- | --- | --- |
| `updateTasksList` | private `Board::update_tasks_list`, `Driver::run_board` | The effects that the old page runs while `currentTasks` is still the old list run before the driver copies the new list into `AppCtx::tasks` (`runs_on_the_old_list`). |
| `updateTasksStats` | none | dropped. It returns at once. |
| `window.currentTasks`, `window.hasLoadedTaskSnapshot` | `AppCtx::tasks`, `AppCtx::snapshot_loaded` | The driver fills them. |
| `window.pendingNewTaskCount`, `pendingNewTaskSummary`, `newTaskHintTimer` | `BoardState`, `board::Timer::NewTaskHint` | dropped as globals. The board keeps them. |
| `window.serverTimeOffset`, `window.taskDeadlines` | `Board::server_offset_s`, `AppCtx::offset_ms`, `Countdowns` | |
| `window.lastLoadedDetailsTaskId` | `BoardState::last_details` | |
| `window.feedbackPrompts` | `AppCtx::prompts` | |

## app.js:2195-2219

| JS | Rust | Notes |
| --- | --- | --- |
| `refreshPageSafely` | `Live::refresh_page`, `Driver::refresh_page`, `Browser::reload` | driver. `location.reload()`, then `location.href = origin`, then `about:blank`. `Effect::Reload` of the sign-in guard uses the same call. |
| `stopContentPolling` | none | dropped. It only logs that polling is off. |

## Taken over from S1

The page switch and the config load sat in the first wave and nothing used them yet. The driver owns them now, because the boot order and the retry need them.

| JS | Rust | Notes |
| --- | --- | --- |
| `loadConfig` (`app.js:1027-1099`) | `net::read_config`, `Driver::config_arrived` | The prompt goes through `Page::render_prompt`. The options go to `BoardHooks::show_options`, which S5 implements. The fallback renderer of the options is dropped, because the hook replaces `updateOptionsDisplay`. |
| `showNoContentPage`, `showContentPage`, `enableSubmitButton` | `Driver::show_no_content_page`, `show_content_page`, `Page::enable_inputs` | |
| `initializeApp`, the config part (`app.js:2460-2486`) | `Driver::begin`, `Driver::boot` | The config is asked for first. A failed config runs multi-task support 3 s later (`BOOT_RETRY_MS`). |
| `initMultiTaskSupport`, the live part | `Driver::init_multi_task_support` | The prompts and the first list in parallel, then polling and the health check. The unsent bar and the autosave are S3. |
| `getDeepLinkedTaskIdFromUrl` | `facts::deep_link_id`, `Browser::query_param` | ported. S3 took the rule over: `deep_link_id` calls `aiia_ui_core::deep_link::from_params`. `task_id`, `taskId`, `tid` in that order, at most 200 UTF-16 units. `aiia_test` makes it empty. Replay: 539 cases of `ui_s2_live` through that one rule, and the 376 cases of `ui_deep_link` in `aiia-ui-core`. |

## What S3 needs from S2

1. **The task type.** `aiia_ui::state::Task` is `aiia_types::Task`. Fields are typed. `AppCtx::tasks` holds the list, `AppCtx::active` the active id, and the driver keeps both current.
2. **The `Live` seam** (`ctx.seams().live`). Call `switch_began(id)` when `switchTask` starts and `switch_settled()` when the lock ends. Call `typed()` from the answer box handler. Call `read(ReadReason::ActivateFailed)` when an activation fails. Use `countdown(id)` for the ring of a tab and `is_switching()` for the lock.
3. **The board calls `Tabs`.** On `ActiveChanged` the driver calls `Tabs::set_active`. `RenderTabs` calls `Tabs::render`, `RecolorRings` calls `Tabs::ring_colors`, and `ForgetTask` calls `Tabs::clear_local` and then clears the record in `AppCtx::per_task`. So `switchTask` must not park or load the composer again after `switch_began`.
4. **`BoardHooks`.** Implement `remember_unsent`, `switch_task` (the deep link), `show_remembered_options` and `apply_pending_focus`. Add the object with `ctx.seams().hooks.add(..)`. The hooks run inside the loop of effects. A hook may call the seams. What it asks of the board is carried out before the call returns.
5. **`Details::load`** should forward to `Live::load_details(id)`. That is `loadTaskDetails`: the request, the options record and the `show_details` hooks.
6. **`NewTaskHint::show(count, ids, summary)`** is called by the driver with an empty `ids`, 150 ms after the last new task. It is `showNewTaskNotification`. The bell and the sound are S8 (`Notifier`).
7. **The deep link.** The driver reads the address once at start and gives it to the board (`BoardConfig.deep_link`). S3 may read it again for `tryApplyDeepLinkedTask`. The board asks for the switch with the hook `switch_task`.
8. **Left to S3 and S8.** `announceBarkTestOpened` and `barkTestOpenedPending` (set when `aiia_test` is in the link), the unsent text bar, the autosave binding, the copy of the task id and link, and the tab DOM.
9. **The pill.** `Driver::show_status` writes `#sse-status-indicator` through `Page::show_pill`. S3 does not need to touch it.

## New names with no JavaScript twin

| Rust | Why |
| --- | --- |
| `Driver`, `LiveHandle`, `Kept` | The object that runs both machines, the `Live` seam over it, and the guard that stops it when the page goes. |
| `Browser`, `WebBrowser`, `Page`, `WebPage` | The two edges that a host test replaces. |
| `TimerSlots`, `Graveyard`, `oneshot` | One handle per timer name, safe disposal from inside a callback, and the future that `refresh` returns. |
| `net::{TASKS_URL, CONFIG_URL, PROMPTS_URL, RawRead, task_url, ..}` | The five requests of this slice as values. |
| `pill::Pill` | What the pill shows for a state: the attribute, the keys and the words. |
| `aiia_ui_web::sse::EventStream`, `aiia_ui_web::channel::Channel` | Guards over `EventSource` and `BroadcastChannel`. Dropping one closes it. They came with the foundation, and this slice uses them as they are. |
| `aiia_ui_web::http::AbortHandle` | Lets the caller abort a request that is in flight. |

## Tests and evidence

| What | Where |
| --- | --- |
| Recorder of the three small rules and the prompts answers | `tools/golden/js/ui_s2_live.mjs`, writing `contract/vectors/ui_s2_live.json.gz` |
| Replay of `typed_input`, `deep_link`, `pill` | `crates/aiia-ui/tests/vectors_ui_s2_live.rs` |
| Replay of `prompts` and the scripted browser tests | `crates/aiia-ui/src/tasks_sync/tests.rs` |
| Browser rows against the oracle, 13 sections and 45 checks in each of Chromium and WebKit | `tools/browser/s2_live.mjs`, results in `docs/rust-rewrite/frontend/evidence/ui-s2-live.md` |
| Mutation checks of the rules, the driver and the browser checks | `docs/rust-rewrite/decisions/ui-s2-live.tsv` |
| Size of the slice | 79,924 bytes of brotli, 190,014 in all (`cargo xtask size-gate`). The split is in the evidence file. |
