# Brief W9: logging

Slice name: `logging`. Branch: `rust-rewrite-logging`.

## Goal

Port the logging layer: redaction of secrets, protection against forged log lines, duplicate suppression, the log line format on stderr, the runtime log level, and the in-memory ring of recent log lines that the Web UI shows. Every other module will log through `tracing`. Your module installs the subscriber and gives the rest of the server what `enhanced_logging.py` gives the Python code. Logs go to stderr only, because stdout carries the MCP protocol.

## Python files to port (read in full)

- `enhanced_logging.py` (all of it: `LogSanitizer`, `LogDeduplicator`, `sanitize_log_text`, `EnhancedLogger` with `warning_once` and `event`, the level rules, `configure_logging_from_config`, `get_current_log_level`, `apply_runtime_log_level`, the ring buffer functions `get_recent_logs`, `get_recent_error_stats`, `clear_recent_logs`, the bridge from the standard library `logging`)
- Read the tests under `tests/` that name `enhanced_logging` or test its behavior (search for `enhanced_logging`, `LogSanitizer`, `sanitize_log_text`, `get_recent_logs`).

Already done, use them: `pycompat.rs`, `clock.rs` (the deduplicator and the ring take a `Clock`), `config/model.rs` (read the log level setting through `ConfigHandle`; the config worker is extending it in parallel).

## Rust module you own

`crates/ai-intervention-agent/src/logging/` (a `mod.rs` that holds only a doc line today).

## What others will call

- `logging::init(...)`: installs the `tracing` subscriber with a layer that sanitizes and escapes every message, drops duplicates inside the time window and writes the line format of Python (`YYYY-MM-DD HH:mm:ss,SSS - <logger name> - LEVEL - message`) to stderr, and a layer that records into the ring. The level can change at run time without a restart.
- `logging::sanitize_log_text`.
- `logging::{set_runtime_level, current_level, recent_logs, recent_error_stats, clear_recent_logs}` with the same JSON shapes that the system routes return today (read `routes/system.py` to see exactly how they are used and which keys are returned).
- Macros or functions for the two special calls: `warning_once` (a warning that is logged once per cause) and `event` (a named structured event).
- Where Python code names a logger (`EnhancedLogger(__name__)`), Rust modules use `tracing` targets. Map the module path to the logger name in the format so the lines read alike.

## Tests you must write

1. Vectors: a recorder runs `sanitize_log_text` and `LogSanitizer.sanitize` over many strings. Hand-written secrets of every kind in the pattern list, inside prose, inside JSON, with newlines before them, with Unicode around them, with near misses that must not match (one character short, wrong prefix). Add structured generators for each pattern. Replay in Rust. Rust's `regex` differs from Python's `re` in word boundaries, `\s`, and case rules: find each difference and match Python.
2. Deduplicator vectors with a fake clock: sequences of messages and time steps, with the expected `should_log` answers, the cache cleanup, and the 25 percent eviction.
3. Ring buffer and level vectors: sequences of records and calls, and what `get_recent_logs`, `get_recent_error_stats` and the level functions return.
4. A test that runs the real subscriber in a subprocess and checks the stderr bytes of a few log calls, including a forged newline and a secret.

## Out of scope

The HTTP routes that expose logs (system routes, ported later), log files (Python writes none).
