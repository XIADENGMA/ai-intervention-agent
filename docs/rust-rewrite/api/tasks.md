# Tasks slice: API map

This page maps the Python task queue to its Rust port. Callers in other slices port from it.

- Python: `task_queue.py`, `task_queue_singleton.py`, `sse_event_schemas.py`, `web_ui_routes/_task_answer.py`, and `PromptImage` of `local_images.py`.
- Rust: `ai_intervention_agent::tasks` in `crates/ai-intervention-agent/src/tasks/`, and `aiia_types::PromptImage` in `crates/aiia-types/src/prompt.rs`.
- Out of scope: the HTTP routes, the uploads, the notifications and the MCP side.

## Wiring

```rust
use std::num::NonZeroU16;
use std::sync::Arc;

use ai_intervention_agent::clock::{Clock, SystemClock};
use ai_intervention_agent::tasks::{CLEANUP_PERIOD, DEFAULT_MAX_TASKS, TaskQueue};

let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
let port = NonZeroU16::new(port);                  // None before the port is known
let queue = Arc::new(TaskQueue::in_data_dir(DEFAULT_MAX_TASKS, &data_dir, port, clock.clone()));
let cleanup = queue.start_cleanup(CLEANUP_PERIOD); // inside the tokio runtime
let mut events = queue.subscribe();                // one receiver per consumer
// ...
cleanup.stop().await;                              // at shutdown
```

The application state keeps the `Arc<TaskQueue>` and the `Arc<dyn Clock>`. The routes take the monotonic reading for `get_remaining_time` from that same clock.

## What changes for a caller

1. Results are typed. Python returns `False` or a tuple. Rust returns `Result` with an error enum, so the reason is in the type. The tables below name the variants.
2. Tasks are snapshots. `get_task` returns an `Arc<Task>`. The queue swaps in a changed copy and never edits a shared one, so a task you hold does not change under you. Python hands out the live object. Read again after a change.
3. Time is an argument. `Task::get_remaining_time` and `Task::is_expired` take the monotonic reading. Read it from the clock you gave the queue.
4. Events are a channel. `subscribe()` returns a `tokio::sync::broadcast::Receiver<TaskEvent>`. There is no callback list. Dropping the receiver unsubscribes.
5. Calls are synchronous. No method is `async`. A method that changes the queue writes the snapshot file before it returns, which takes a few milliseconds. A handler that must not block calls it through `tokio::task::spawn_blocking`. The `get_*` methods take a read lock and do no I/O.
6. There is no global. `get_task_queue()` is gone. The application state owns the queue and builds it once.
7. There is no thread. The background cleanup is a tokio task, and the owner holds its handle.
8. Texts for users come from the caller. `answer.rs` returns catalog keys and the route looks the text up.

## `task_queue.py`

### Module level

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | Messages are English. |
| `_PROMPT_WARN_BYTES` (6 MiB) | private `PROMPT_WARN_BYTES` | Warn and accept. |
| `_PROMPT_REJECT_BYTES` (10 MiB) | private `PROMPT_REJECT_BYTES` | Refuse with `AddTaskError::PromptTooLarge`. |
| `_prompt_utf8_size_for_guard` | `str::len()` | A Rust string is UTF-8, so its length is the size. |
| `_COMPACT_JSON_SEPARATORS` | private `pyvalue::dumps` | Compact separators and the Python text of floats. |
| `_normalize_optional_text` | private `normalize_optional_text` | Strip, empty becomes `None`, cut to the limit in characters. |
| `_as_utc` | `PyDateTime::as_utc` | |
| `_parse_utc_timestamp` | private in `loops.rs`, built on `PyDateTime::from_isoformat` | A bad or naive stamp gives `None`. |
| `_LOCK_WATCHDOG_TIMEOUT_S`, `_LOCK_WATCHDOG_SCAN_INTERVAL_S`, `_pending_acquisitions`, `_pending_acquisitions_lock`, `_watchdog_thread`, `_watchdog_started_lock`, `_lock_watchdog_wake_event`, `_capture_all_thread_stacks`, `_scan_pending_and_dump_slow`, `_lock_watchdog_loop`, `_ensure_lock_watchdog_started`, `_watched_write_lock` | dropped | The watchdog wrote the stacks of all threads to the error log when a write lock was held for 30 s. No API, event or file depends on it. The Rust queue holds its lock for microseconds and does no I/O under it. |

### `TaskStatus`

| Python | Rust |
| --- | --- |
| `TaskStatus.PENDING`, `ACTIVE`, `COMPLETED`, `REMOVED` | `TaskStatus::{Pending, Active, Completed, Removed}` |
| the string value | `as_str()`, `Display` and `Serialize` give `"pending"`, `"active"`, `"completed"`, `"removed"` |

A queue stores the first three. `Removed` only appears in events.

### `Task`

Fields keep their Python names. `Task` is a plain struct with public fields. Only the queue builds and changes tasks, so the `validate_assignment` of the pydantic model has no counterpart.

| Python field | Rust field type |
| --- | --- |
| `task_id`, `prompt` | `String` |
| `predefined_options` | `Option<Vec<String>>` |
| `predefined_options_defaults` | `Option<Vec<bool>>` |
| `auto_resubmit_timeout`, `extends_used`, `typing_extends_used` | `i64`, `u32`, `u32` |
| `auto_resubmit_timeout_explicit` | `bool` |
| `created_at`, `completed_at` | `PyDateTime`, `Option<PyDateTime>` (`isoformat()` gives the Python text) |
| `created_at_monotonic` | `f64` |
| `status` | `TaskStatus` |
| `result` | `Option<TaskResult>`, where `TaskResult` is `serde_json::Map<String, Value>` |
| `feedback_placeholder`, `header_label`, `loop_id`, `loop_objective`, `loop_phase`, `success_criteria`, `iteration_label` | `Option<String>` |
| `prompt_images` | `Arc<[Option<PromptImage>]>` |

| Python method | Rust | Notes |
| --- | --- | --- |
| `get_remaining_time(now_monotonic=None) -> int` | `get_remaining_time(&self, now_monotonic: f64) -> i64` | Whole seconds, truncated, never below zero. |
| `get_deadline_monotonic() -> float` | `get_deadline_monotonic(&self) -> f64` | Infinity when there is no countdown. |
| `is_expired() -> bool` | `is_expired(&self, now_monotonic: f64) -> bool` | Strict: the countdown must be over. |
| `extend_deadline(seconds, *, max_extends, min_seconds, max_seconds, typing_max_extends=None) -> (bool, str \| None)` | `extend_deadline(&mut self, seconds: i64, limits: ExtendLimits) -> Result<(), DeadlineError>` | `ExtendLimits { max_extends, min_seconds, max_seconds, typing_max_extends: Option<i64> }`. |
| `freeze_deadline() -> (bool, str \| None)` | `freeze_deadline(&mut self) -> Result<(), DeadlineError>` | |

`DeadlineError` has the variants `TaskNotFound`, `TaskCompleted`, `AutoResubmitDisabled`, `ExtendsLimitReached`, `InvalidSeconds` and `AlreadyFrozen`. `code()` returns the string that Python returns: `task_not_found`, `task_completed`, `auto_resubmit_disabled`, `extends_limit_reached`, `invalid_seconds`, `already_frozen`.

### `TaskQueue`

| Python | Rust | Notes |
| --- | --- | --- |
| `TaskQueue(max_tasks=10, persist_path=None)` | `TaskQueue::new(max_tasks: usize, persist_path: Option<PathBuf>, clock: Arc<dyn Clock>)` | Restores from the file when its directory is usable. Starts no thread. `DEFAULT_MAX_TASKS` is the default 10 of Python. |
| the file name that `task_queue_singleton.py` gives `persist_path` | `TaskQueue::in_data_dir(max_tasks: usize, data_dir: &Path, port: Option<NonZeroU16>, clock: Arc<dyn Clock>)` | `new` with the file that `snapshot_path` names. The lead picks `data_dir`. |
| `max_tasks` attribute | `max_tasks()` | |
| `_persist_path` attribute | `persist_path() -> Option<&Path>` | `None` when persistence is off, also after a directory failure. |
| `clear_all_tasks() -> int` | `clear_all_tasks() -> usize` | Also empties the loop ledger. No events. |
| `add_task(task_id, prompt, predefined_options=None, auto_resubmit_timeout=..., predefined_options_defaults=None, feedback_placeholder=None, header_label=None, auto_resubmit_timeout_explicit=False, loop_id=None, loop_objective=None, loop_phase=None, success_criteria=None, iteration_label=None, prompt_images=()) -> bool` | `add_task(NewTask) -> Result<(), AddTaskError>` | `NewTask::new(id, prompt)` holds the Python defaults. Set the other public fields directly. |
| `get_task(task_id)` | `get_task(&str) -> Option<Arc<Task>>` | |
| `get_all_tasks()` | `get_all_tasks() -> Vec<Arc<Task>>` | Insertion order. |
| `get_first_incomplete_task()` | `get_first_incomplete_task() -> Option<Arc<Task>>` | |
| `has_tasks()` | `has_tasks() -> bool` | |
| `get_all_tasks_with_stats()` | `get_all_tasks_with_stats() -> (Vec<Arc<Task>>, TaskCounts)` | One read lock for both. |
| `update_auto_resubmit_timeout_for_all(timeout) -> int` | `update_auto_resubmit_timeout_for_all(i64) -> usize` | Skips answered tasks and tasks with the explicit flag. One event per changed task. |
| `get_active_task()` | `get_active_task() -> Option<Arc<Task>>` | |
| `extend_task_deadline(task_id, seconds, *, max_extends, min_seconds, max_seconds, typing_max_extends=None) -> (ok, code, used, timeout)` | `extend_task_deadline(&str, i64, ExtendLimits) -> Result<DeadlineState, DeadlineFailure>` | `DeadlineState { extends_used, auto_resubmit_timeout }`. `DeadlineFailure { error, state }` holds the Python `code` as `error.code()` and the two numbers of the error body. Both are zero for an unknown task. |
| `freeze_task_deadline(task_id) -> (ok, code, timeout)` | `freeze_task_deadline(&str) -> Result<DeadlineState, DeadlineFailure>` | |
| `set_active_task(task_id) -> bool` | `set_active_task(&str) -> Result<(), SetActiveError>` | `NotFound`, `Completed`. |
| `complete_task(task_id, result) -> bool` | `complete_task(&str, TaskResult) -> Result<(), CompleteError>` | `NotFound`, `AlreadyAnswered`. The first answer wins. |
| `get_loops_snapshot() -> list[dict]` | `get_loops_snapshot() -> Vec<LoopSnapshot>` | `LoopSnapshot` and `LiveLoopTask` derive `Serialize` with the keys of `/api/loops` in their order. |
| `remove_task(task_id) -> bool` | `remove_task(&str) -> Result<(), TaskNotFound>` | |
| `clear_completed_tasks() -> int` | `clear_completed_tasks() -> usize` | No events. |
| `cleanup_completed_tasks(age_seconds=10) -> int` | `cleanup_completed_tasks(age_seconds: i64) -> usize` | No default argument. `CLEANUP_AGE_SECONDS` is 10. No events. |
| `cleanup_completed_tasks_throttled(age_seconds=10, throttle_seconds=30.0) -> int` | `cleanup_completed_tasks_throttled(age_seconds: i64, throttle_seconds: f64) -> usize` | Pass `CLEANUP_AGE_SECONDS` (10) and `HOTPATH_CLEANUP_THROTTLE_SECONDS` (30.0), which both routes pass in Python. The first call always runs. |
| `_cleanup_loop` and the thread that `__init__` starts | `start_cleanup(self: &Arc<Self>, period: Duration) -> CleanupHandle` | The owner calls it once. `CLEANUP_PERIOD` is 5 s. |
| `stop_cleanup()` | `CleanupHandle::stop(self).await` | Waits for a round in progress. Dropping the handle aborts the task. |
| `get_task_count() -> dict` | `get_task_count() -> TaskCounts` | `TaskCounts { total, pending, active, completed, max }`, which serializes as the Python dict. |
| `register_status_change_callback(cb)`, `unregister_status_change_callback(cb)` | `subscribe() -> broadcast::Receiver<TaskEvent>` | See Events. |
| `_trigger_status_change` | private `emit` | |
| `_persist`, `_restore`, `_restore_loop_history`, `_quarantine_corrupt_persist_file` | private, in `persist.rs`, `restore.rs` and `loops.rs` | Same file layout. See Snapshot file. |
| `_carried_loop_text`, `_record_loop_round` | private, in `loops.rs` | |

## `task_queue_singleton.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `_global_task_queue`, `_global_task_queue_lock`, `get_task_queue()` | dropped | The application state owns an `Arc<TaskQueue>`. The Web UI size is `DEFAULT_MAX_TASKS` (10). |
| `_bound_port`, `bind_task_queue_to_port(port) -> bool` | dropped | The port is an argument of `snapshot_path`. Python accepts only an integer from 1 to 65535. The type `NonZeroU16` says the same. |
| `_default_persist_path()` | dropped | Python keeps the file next to the code, in `<package>/data/`. The Rust app picks the data directory and passes it in. |
| `_snapshot_path()` | `snapshot_path(data_dir: &Path, port: Option<NonZeroU16>) -> PathBuf` | `tasks.json`, or `tasks-<port>.json`. |
| `_shutdown_global_task_queue()` and its `atexit` hook | `CleanupHandle::stop().await` | The owner stops the cleanup at shutdown. |

## `sse_event_schemas.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `EventSchema` | `schemas::EventSchema` | The fields are `name`, `required_fields`, `optional_fields`, `description` and `emitted_by`. Python holds the two field sets in a `frozenset`. Rust holds them sorted. |
| `EVENT_SCHEMAS` | `schemas::EVENT_SCHEMAS: [EventSchema; 4]` | Same order, same texts. |
| `_KNOWN_EVENT_TYPES` | private | |
| `get_known_event_types()` | `schemas::get_known_event_types() -> Vec<&'static str>` | Sorted. |
| `get_schema(event_type)` | `schemas::get_schema(&str) -> Option<&'static EventSchema>` | |
| `validate_payload(event_type, payload)` | `schemas::validate_payload(&str, Option<&Value>) -> Vec<String>` | Python lists the missing fields in `frozenset` order, which varies between processes. Rust lists them sorted, then the unexpected ones in payload order. |

## `web_ui_routes/_task_answer.py`

The decisions move here. The Flask glue (`jsonify`, `request`, the logging) stays with the route author.

| Python | Rust | Notes |
| --- | --- | --- |
| `ANSWER_FIELDS` | `answer::ANSWER_FIELDS` | |
| `is_image_field` prefix (from `_upload_helpers`) | `answer::IMAGE_FIELD_PREFIX` | `"image_"`. |
| `refused_answer_response(queue, task_id)` | `answer::refused_answer(&TaskQueue, &str) -> AnswerRefusal` | Then `status()`, `message_key()` and `body(message)`. A task that is gone gives 404 and a task that is still there gives 409. |
| `request_holds_an_answer()` | `answer::request_holds_an_answer(file_fields, form_fields) -> bool` | The caller passes the field names of the request. |
| `no_answer_response(task_id)` | `answer::no_answer_body(message) -> Value` | With `NO_ANSWER_STATUS` (400) and `INVALID_BODY_MESSAGE_KEY` (`feedback.bodyMustBeForm`). The warning log stays with the route. |

The catalog text for `feedback.alreadyAnswered` and `feedback.bodyMustBeForm` is passed in as `message`.

## `local_images.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `PromptImage(mime_type, data)` | `aiia_types::PromptImage { mime_type: String, data: Vec<u8> }` | No serde impls, as Python never serializes it. `Debug` prints the byte count. |

Other items of `local_images.py` belong to the uploads slice.

## Dropped modules

| Python | Reason |
| --- | --- |
| `rw_lock.py` (`ReadWriteLock`, `read_lock`, `write_lock`) | `std::sync::RwLock` has the same rule of many readers or one writer. The queue is the only user in this slice. `config_manager.py` also imports it, and the config slice decides there. |
| `state_machine.py` (`ConnectionStatus`, `ContentStatus`, `InteractionPhase`, `TRANSITIONS`, `InvalidTransition`, `StateMachine`, `list_all_states`, `list_transitions`, `flatten_targets`, `validate_transition_table`) | No backend module imports it. Only `scripts/generate_docs.py` and tests do. The page has its own copy in `static/js/state.js`, which the frontend slice owns. |

## Events

`TaskEvent { task_id, old_status: Option<TaskStatus>, new_status, stats: TaskCounts }` is the `task_changed` event. `payload()` builds the SSE payload with the keys in the order of the Python route: `task_id`, `old_status`, `new_status`, `stats`.

| Operation | Events |
| --- | --- |
| `add_task` | `None` to `Active` for the first task, `None` to `Pending` for the others. |
| `set_active_task` | The old active task to `Pending`, then the target to `Active`. |
| `complete_task` | The task to `Completed`, then the promoted task to `Active`. |
| `remove_task` | The task to `Removed`, then the promoted task to `Active`. |
| `extend_task_deadline`, `freeze_task_deadline` | One event with equal old and new status. |
| `update_auto_resubmit_timeout_for_all` | One such event for each changed task. |
| `clear_all_tasks`, `clear_completed_tasks`, `cleanup_*`, restore | None. |

Each event carries the counts after the whole operation. The queue reads them under its lock and sends the events after it released the lock. Python reads the counts in the callback, so a change by another thread in between can show up there.

The channel holds 1024 events. A receiver that falls further behind gets `RecvError::Lagged(n)` on its next `recv`. It should read the task list again. Every `task_changed` event asks for that anyway. A send with no receiver is not an error.

## Snapshot file

The layout is the Python one, in compact JSON: `version` (1), `active_task_id`, `tasks`, `loop_history`, `saved_at`. A task has the keys `task_id`, `prompt`, `predefined_options`, `predefined_options_defaults`, `auto_resubmit_timeout`, `auto_resubmit_timeout_explicit`, `created_at`, `status`, `feedback_placeholder`, `header_label`, `loop_id`, `loop_objective`, `loop_phase`, `success_criteria`, `iteration_label`.

- Answered tasks, the extend counters and the prompt images are not saved.
- With nothing to keep the file is deleted.
- A write goes to a temporary file in the same directory (mode 0600), is flushed to disk, and replaces the target by a rename.
- A file that cannot be read as a snapshot is renamed to `<name>.corrupt-<UTC stamp>Z`, and the queue starts empty or partial.
- A file of another `version`, and an empty file, are ignored and left where they are.
- The restore is as lenient as the pydantic model of Python. Restored tasks start `pending`. The saved active task becomes active again, or the first task when it is gone.
- A file that Python restores and `serde_json` cannot parse is the one place where the result differs. See Tests and vectors.

## Behavior worth knowing

These are Python behaviors that the port keeps. Some look wrong. Each one is recorded in a vector.

- An answered task keeps its id until the cleanup removes it, after more than 10 s. `add_task` with that id fails with `DuplicateTaskId` until then. Answered tasks do not count against `max_tasks`.
- The first answer wins. A second `complete_task` for the same task fails with `AlreadyAnswered` and changes nothing.
- An empty `task_id` is accepted. The queue treats an empty active id as no active task, so a second task can become active. The `empty_ids` scenario records it.
- A countdown counts from the monotonic reading at creation. `get_remaining_time` truncates to whole seconds, and `is_expired` is true only after the countdown is over.
- `extend_task_deadline` checks in this order: task exists, task not answered, countdown on, extends left, seconds in range. A `typing` extend uses its own counter, and neither counter is saved.
- `freeze_task_deadline` sets the countdown to 0 and sets the explicit flag, so a later default timeout leaves the task alone.
- `update_auto_resubmit_timeout_for_all` clamps a positive value to the allowed range and turns anything else into 0. Tasks that are answered or explicit keep their value.
- Extend, freeze and a default change send an event with equal old and new status. `clear_all_tasks`, `clear_completed_tasks` and the cleanup send none.
- Restore does not look at `max_tasks`, takes a countdown without clamping it, and accepts a numeric string for a number.
- The loop ledger keeps the newest loop first and its rounds oldest first. A round copies the objective and the success criteria from an earlier round when its own are empty.

## Tests and vectors

The behavior in this map is replayed against vectors that the Python code wrote. Re-record one with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run.

| Vector file | Recorder | Replay | What it holds |
| --- | --- | --- | --- |
| `tasks_datetime.json.gz` | `tasks_datetime.py` | `tests/vectors_tasks_datetime.rs` | `fromisoformat`, `fromtimestamp` and subtraction of `datetime` |
| `tasks_queue.json.gz` | `tasks_queue.py` | `tests/vectors_tasks_queue.rs` | 616 scripted cases of every operation on a manual clock, also for a queue with no path, an empty path and a directory that cannot be made |
| `tasks_random.json.gz` | `tasks_random.py` | `tests/vectors_tasks_random.rs` | 40 seeded random scripts, 8308 cases |
| `tasks_restore.json.gz` | `tasks_restore.py` | `tests/vectors_tasks_restore.rs` | 107 snapshot files written by Python, forged or damaged |
| `tasks_schemas.json` | `tasks_schemas.py` | `tests/vectors_tasks_schemas.rs` | the registry and the messages of `validate_payload` |
| `tasks_answer.json` | `tasks_answer.py` | `tests/vectors_tasks_answer.rs` | refusals, answer detection and bodies |
| `tasks_snapshot_path.json` | `tasks_snapshot_path.py` | `tests/vectors_tasks_snapshot_path.rs` | file names by port |
| `tasks_cleanup_loop.json` | `tasks_cleanup_loop.py` | `tests/vectors_tasks_cleanup_loop.rs` | the period and the age inside the cleanup loop, and the defaults of the cleanup calls |

`tests/tasks_runtime.rs` covers what a recording cannot: the cleanup task, the event channel and shared use from threads. `tests/tasks_restore_divergence.rs` pins the restore cases that differ from Python by design.
