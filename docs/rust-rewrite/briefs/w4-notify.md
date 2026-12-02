# Brief W4: notifications (core)

Slice name: `notify`. Branch: `rust-rewrite-notify`.

## Goal

Port the notification engine: the event model, the providers (web, sound, Bark, system), the manager that routes events to providers with retries, and the bookkeeping for Bark retraction. The HTTP routes for notifications come later. You build the engine and the Bark HTTP client, and the wire format has to match what Python sends.

## Python files to port (read every one in full)

- `notification_models.py`
- `notification_providers.py` (Bark URL templates, Bark request building and click actions, response handling, retry and "may have reached" logic, retract in background, system notifications through `plyer`)
- `notification_manager.py` (`NotificationManager`: queueing, thread pool, retries and the retry timers, in-flight persistence to disk, provider stats and latency histograms, `retract_task`, shutdown with grace period, config refresh and update)
- `bark_retract.py` (the retraction ledger: a state machine with ordering rules that must hold)
- Read the tests under `tests/` that name these modules.

Already done, use them: `notify/bark_options.rs` (all Bark option parsing and payload building: `payload_options`, `finish_payload`, `fit_to_bytes`), `pycompat.rs`, `clock.rs`, `constants.rs`, `config/model.rs` (`NotificationConfig`, a typed section that the config worker is extending in parallel: build on `config::NotificationConfig` and `ConfigHandle::snapshot()` and do not copy the type).

## Rust module you own

`crates/ai-intervention-agent/src/notify/` (everything except `bark_options.rs`, which you may only extend if you find a bug, then log it).

## Design notes

- Python uses threads and a pool. Use tokio: a manager that owns a task per event, `reqwest` for Bark (a client with retries as `httpx.HTTPTransport(retries=3)` does, explicit no-proxy behavior as in the Python comment), timers for retry with `tokio::time`.
- Time: take a `Clock` for stamps. For waits and timers use `tokio::time`, so tests can use paused time.
- System notifications: use the `notify-rust` crate for the desktop channel. If it cannot show a notification, behave as Python does when `plyer` is missing: log, mark unsupported, skip.
- `NotificationConfig` has an `update_config(**kwargs)` in Python that validates through pydantic. In Rust the config worker supplies validation. Write the manager so that it takes a validated config value or a closure that edits one. The lead connects validation later.
- The manager is not a global singleton. It is a struct that `AppState` will hold.
- In-flight persistence: where Python writes a file (`_get_inflight_file_dir`), take the directory as a constructor argument.

## Tests you must write

1. Wire-format vectors: a recorder runs the Python Bark provider against a local capture server (a `http.server` thread that logs method, path, headers and body, and answers with scripted status codes and delays) for many events and configs. A Rust test runs the Rust provider against its own capture server and compares the recorded requests. Cover click actions, URL templates (`render_bark_url_template` with missing keys and odd values), copy text, metadata fields, level and volume rules, markdown, retract (`delete=1`), invalid URLs, loopback URLs, timeouts, 4xx, 5xx, connection errors, and the retry count.
2. Manager behavior vectors: scripted event sequences with a fake clock and fake providers that succeed or fail on a schedule. Record the Python call order, retry delays, stats, status dictionary (`get_status`), and the in-flight file. Replay in Rust with paused tokio time.
3. A state-machine test of `bark_retract.py` over random interleavings, replayed from a Python recording.

## Out of scope

`routes/notification.py` and `routes/system.py` notification endpoints, the web notification delivery to browsers (the web provider only records clients and events, as in Python), the config file layer.
