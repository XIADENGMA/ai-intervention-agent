# Brief W2: tasks

Slice name: `tasks`. Branch: `rust-rewrite-tasks`.

## Goal

Port the task queue: the state of each question the AI agent asks, the queue with its limits, persistence to disk, expiry and cleanup, the loop ledger, and the events that a route layer turns into SSE messages. The Web UI routes come later. You build the engine, with an API that those routes and the MCP server call.

## Python files to port (read every one in full)

- `task_queue.py` (`Task`, `TaskStatus`, `TaskQueue`, persistence, restore and quarantine of corrupt files, deadline extend and freeze, loop ledger, cleanup loop, status-change callbacks)
- `task_queue_singleton.py` (the file name rule `tasks-<port>.json`: see decisions below)
- `sse_event_schemas.py` (the shape of the events that tasks publish)
- `web_ui_routes/_task_answer.py` (how an answer is turned into a task result)
- `state_machine.py`: check if anything uses it (`grep`). If it is dead code, drop it and log why.
- `rw_lock.py`: drop it, Rust has `RwLock`. Log it.
- The lock watchdog in `task_queue.py` (stack dumps after 30 s): drop it unless you find a user-visible effect. Log it.
- Read the tests under `tests/` that name these modules.

Already done, use them: `constants.rs` (limits), `clock.rs` (take a `Clock`, never call `SystemTime::now()` in logic), `aiia-types` `FeedbackResult` and `FeedbackImage`, `pycompat.rs`.

## Rust modules you own

`crates/ai-intervention-agent/src/tasks/` and `crates/aiia-types/src/prompt.rs`. `PromptImage` comes from `local_images.py`. The browser page also reads it. Define it in `aiia-types` (port only that class here) and re-export it. Do not port the rest of `local_images.py`.

## What others will call

- `TaskQueue`: an `Arc`-shareable async-friendly struct. Methods follow the Python ones: add, get, list with stats, first incomplete, active task, set active, complete, remove, clear completed, cleanup (timed and throttled), extend deadline, freeze deadline, update the auto-resubmit timeout of all tasks, counts, loops snapshot, clear all. Keep the Python names where they read well.
- Events: a typed `TaskEvent` that matches `sse_event_schemas.py`, delivered through a subscription (a `tokio::sync::broadcast` receiver), replacing `register_status_change_callback`.
- Persistence: the Python file is `<package>/data/tasks.json` or `tasks-<port>.json`. In Rust there is no package directory. Take the data directory as a constructor argument. The lead decides where it points (planned: next to `config.toml`, in `data/`). Keep the JSON layout of the Python file so that an old file restores.
- Background cleanup as a tokio task that the owner starts and stops (no thread, no global singleton: the queue lives in `AppState`).

## Tests you must write

Operation-sequence vectors. A recorder drives the Python `TaskQueue` through scripted sequences (add, activate, complete, expire, extend, freeze, restore from a file, corrupt file, overflow of `max_tasks`, oversize prompt, loop rounds) with `time.time`, `time.monotonic` and `datetime.now` replaced by a controllable clock. After each step it records the full observable state (task list as the API would show it, counts, events, file content). Rust replays the same script with `ManualClock` and compares. Add a random-sequence generator with a fixed seed. Also test restore from files that Python wrote (include them as fixtures).

## Out of scope

HTTP routes (`routes/task.py`, `routes/feedback.py`), uploads, notifications (the queue only raises events), the MCP side.
