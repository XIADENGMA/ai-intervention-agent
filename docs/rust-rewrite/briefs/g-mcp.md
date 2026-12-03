# Brief: close the test gaps of the MCP server and its Web UI client

Slice name: `gap-mcp`. Branch: `rust-rewrite-gap-mcp`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 15 files (521 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-mcp.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-mcp.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_server_functions.py` | 207 | partial | vector:mcp_options; vector:mcp_settings; vector:mcp_response; mcp:mcp_call_blank_message; mcp:mcp_call_oversize_message | service_manager calls inside the integration cases are not recorded; needs service-client |
| `test_mcp_side_shows_the_token.py` | 53 | partial | vector:mcp_urls; rust:crates/ai-intervention-agent/tests/mcp_feedback_flow.rs | the header on the task calls of a remote Web UI is not in a scenario; guess |
| `test_feedback_stops_retry_loop_r857.py` | 52 | partial | rust:crates/ai-intervention-agent/tests/mcp_feedback_flow.rs | the wording of the third failure and the counter cases beyond three Rust tests; guess |
| `test_log_lines_carry_lengths_not_text_r832.py` | 33 | gap | none | log lines of the tool call carry lengths, not text; no vector reads them; guess |
| `test_server_feedback_poll_cadence_r22_1.py` | 33 | partial | rust:crates/ai-intervention-agent/tests/mcp_feedback_flow.rs | poll constants of the wait loop are asserted by no vector; guess |
| `test_prom_histogram_r190.py` | 24 | partial | vector:mcp_metrics | text of the histogram in /api/system/metrics is not recorded; needs system-obs |
| `test_web_ui_revived_during_wait_r825.py` | 23 | partial | rust:crates/ai-intervention-agent/tests/mcp_feedback_flow.rs | restart of a dead Web UI; mcp_call_web_ui_dies is pending; needs service-client |
| `test_server_cli_argparse.py` | 22 | partial | mcp:mcp_cli_version; mcp:mcp_cli_unknown_argument | --help text and program name are not in a scenario; guess |
| `test_diagnostic_event_log_r40.py` | 17 | partial | vector:logging_event | diagnostic lines of the server and server_feedback are not recorded |
| `test_server_info_sse_r50.py` | 15 | partial | mcp:mcp_resources_read_info | debounce of the config-changed event is in web_ui_config_sync; needs service-web |
| `test_recent_logs_aggregation_r55.py` | 13 | partial | mcp:mcp_resources_read_info; vector:logging_ring | merge with the Web UI log ring and the 1 s cache; needs system-obs |
| `test_sse_stats_cache_r54a.py` | 11 | partial | mcp:mcp_resources_read_info | the 1 s time-to-live of the cached sse-stats fetch is not recorded; guess |
| `test_feedback_counters_every_exit_r779.py` | 10 | partial | rust:crates/ai-intervention-agent/tests/mcp_feedback_flow.rs | counter after each exit kind is not recorded; guess |
| `test_loopback_requests_ignore_env_proxies_r782.py` | 6 | gap | none | calls to a local Web UI ignore proxy variables; no vector sets them; guess |
| `test_server_info_sorts_logs_with_a_bad_time.py` | 2 | partial | mcp:mcp_resources_read_info | a log line with a bad time is not in a scenario; guess |

The last two columns come from a first pass that read test names and docstrings, before several slices merged (tasks-write, notify-send, notify-settings, system-obs, misc). Treat them as hints. About 1 row in 10 is wrong. The scenarios, vectors and Rust tests that exist now may lock more than the cells say, and the cell "needs X" may be out of date. Read the evidence before you build a new lock.

## How to close one file

1. Read the Python test file in full, and the Python code it exercises. List the behaviors that the cases lock. A parametrized test is one behavior with many inputs, and the lock must cover all of those inputs (or a superset).
2. Find the evidence that exists: the tokens in "Evidence now", `contract/scenarios`, `contract/mcp`, `contract/vectors`, `tools/golden/vectors`, `crates/*/tests`. Decide for each behavior whether a lock exists. A lock is real only when you have seen it fail on a rule that you broke on purpose.
3. Close what is open with the lock that fits:
   - An HTTP scenario in `contract/scenarios/<name>.json`, when the behavior shows on a route. Record it from Python (`cargo xtask contract record <name>`), then verify it on Rust.
   - An MCP scenario in `contract/mcp/`, when it shows on the MCP wire.
   - A vector (`tools/golden/vectors/<name>.py` and `crates/ai-intervention-agent/tests/vectors_<name>.rs`), when it is a function of its inputs.
   - A Rust test, when the behavior is about threads, timers, syscalls, log lines or process state that a wire cannot show. The test must name the Python tests that it locks in a comment and must make the same assertion. Do not weaken an assertion.
   - Status `n/a`, only for a case that locks nothing the port must keep: a Python import rule, a check of a source form, a test of another test. Say which in the note.
4. Count honestly. A file with 695 cases needs the input space of those 695 cases, not five samples. Read the parameter lists and generate the same space or a superset in the recorder. The Rust replay must print many mismatches in one run.
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-mcp.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `mcp_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-mcp.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-mcp tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.

## Notes for this slice

Merged parts that these tests lock: the MCP server (`crates/ai-intervention-agent/src/mcp/`), the Web UI client of the tool call, the server info and logs. Read `docs/rust-rewrite/api/mcp.md` and `service-client.md`. Python: `server.py`, `server_feedback.py`, `server_config.py`, `service_manager.py`, `mcp_tool_call_metrics.py`, `shared_types.py`, `feedback_types.py`.

Out of scope, because other slices own them: local images (`gap-images`), the notifier of the tool call (`mcp-notifier`), the 2026-07-28 protocol era (`mcp-modern`), the Web UI process and its lease (`service-web`).

Several files lock the tool call loop: the retry rule after a failure (`test_feedback_stops_retry_loop_r857.py`), the poll cadence (`test_server_feedback_poll_cadence_r22_1.py`), the counters at every exit (`test_feedback_counters_every_exit_r779.py`) and the log lines that carry lengths and not text (`test_log_lines_carry_lengths_not_text_r832.py`). They fake time in Python. Write Rust tests with the clock trait (see `clock.rs`) that make the same assertions, or vectors where the logic is a function. For log lines, capture the Rust tracing output in the test.

Files that need a Web UI behind the call can use the in-process harness of `tests/mcp_feedback_flow.rs` or the real-binary rig in `tests/service_real.rs`.
