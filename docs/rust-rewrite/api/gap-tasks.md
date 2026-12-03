# Test gaps: tasks

Slice `gap-tasks`, branch `rust-rewrite-gap-tasks`. The slice adds no public API. It closes the test gaps of 22 Python test files (491 cases) that the task routes, the task queue, the event bus, the page rules and the MCP flow depend on.

A lock is a vector (`contract/vectors/tasks_gap_*`, recorded on the Python code twice and replayed by a Rust test), a Rust test in `crates/*/tests/` that names the Python tests it locks, or a scenario that existed already. A case is `n/a` only when it reads Python sources, tests its own checker, or tests an import rule. Where a source test states a behavior, a Rust test checks the behavior. The rows are in `docs/rust-rewrite/cutover/judgments.d/gap-tasks.tsv`. The reasons for the choices are in `docs/rust-rewrite/decisions/gap-tasks.tsv`.

Two Rust fixes came out of the work. `GET /api/loops` answers a failed read with the fixed 500 body of the task list and logs the cause (`web/routes/tasks/loops.rs`). A refused task is logged at warning with the line of the Python route (`web/routes/tasks/create.rs`).

## `test_task_id_url_safe_r780.py`

Locks: `vector:tasks_gap_ids` through `vectors_tasks_gap_ids.rs` (656 project names, 348 URLs), `tasks_gap_cwd.rs`, `tasks_gap_web_start.rs`, and the Bark link through `vector:notify_bark_wire`. The recorder calls the real id generator and checks the URL facts of the tests. No difference found. The 31 cases that read page and Python sources are n/a. Nothing stays open.

## `test_typing_extension_keeps_the_task_alive_r883.py`

Locks: `vector:tasks_gap_queue` for the model, `vector:tasks_gap_routes` for the route, and `tasks_gap_typing_extension.rs` for the rules and the numbers of the page (ten tests on `Countdowns`). No difference found. Open: the 7 `TestVscodePanel` cases run the script of the editor panel, which stays JS (PLAN.md), so no Rust crate has a counterpart. The file is `partial`.

## `test_500_answers_do_not_carry_the_exception_r859.py`

Locks: `tasks_gap_web_errors.rs` (seven tests that break a clock and a callback on purpose). Difference found: Rust had no failure branch for `GET /api/loops`, so a failing read dropped the connection. It now answers 500 with the fixed body and logs the cause. Python logs a traceback and Rust logs the text of the cause. The 30 cases that scan sources are n/a. Nothing stays open.

## `test_task_ids_the_pages_can_address_r1006.py`

Locks: `vector:tasks_gap_routes` (16 scenarios through `tasks_gap_routes.rs`) and `vector:tasks_gap_ids`. No difference found. The case that reads the route source for the API text is n/a. Nothing stays open.

## `test_no_hop_by_hop_response_headers_r864.py`

Lock: `tasks_gap_headers.rs`. It sweeps every route of `contract/routes.json` with GET, with every method that a route does not serve, and with OPTIONS, and it reads the stream, the bus event and the subscriber count. Difference found: the router has no `/api/lease` and `/api/lease/release`, so a wrong method on them answers 404 where Python answers 405. The sweep accepts that for these two paths only. Open: those routes belong to another slice. The 23 cases that read sources are n/a.

## `test_feat_loop_engineering_p1.py`

Locks: `tasks_gap_queue`, `tasks_gap_routes`, `tasks_gap_mcp_flow.rs` (the five loop fields in the body of the post) and the tool list in `mcp_modern_discover`. No difference found. The 4 tab badge cases read the page script and CSS and are n/a. Nothing stays open.

## `test_loop_context_carries_over_r803.py`

Locks: 28 queue scenarios in `tasks_gap_queue` and 1 route scenario in `tasks_gap_routes`, with the values of the test. No difference found. Nothing stays open.

## `test_content_type_names_each_parameter_once_r861.py`

Lock: `tasks_gap_headers.rs` (the metrics, markdown and JSON answers, and a sweep of every GET route for a repeated parameter). No difference found. The 16 cases that read sources or test the checker are n/a. Nothing stays open.

## `test_feat_countdown_extend.py`

Locks: `tasks_gap_queue`, `tasks_gap_routes` and `tasks_gap_extend_limit.rs`. The last sends twelve requests in a few seconds. Ten pass and two get 429, as in Python. No difference found. The 6 cases that check names and design anchors in the Python source are n/a. Nothing stays open.

## `test_sse_emit_to_deliver_latency_r134.py`

Locks: `vector:tasks_gap_sse` through `vectors_tasks_gap_sse.rs`: 333 latency cases, the stamp that emit writes and the shape of the statistics, with an injected clock. No difference found. The 4 cases that read a TypedDict, the swagger text or the source are n/a. Nothing stays open.

## `test_feat_mining3_header_chip.py`

Locks: `tasks_gap_queue` (clamp and persistence), `tasks_gap_routes` (the four routes), `tasks_gap_mcp_flow.rs` (the header label in the body of the post) and the tool list. No difference found. The 2 frontend cases read the page script and CSS and are n/a. Nothing stays open.

## `test_http_task_options_match_the_mcp_path_r930.py`

Locks: `vector:tasks_gap_options` for the MCP half and `tasks_gap_routes` for the HTTP half. The recorder checks that the two halves agree while it records. No difference found. The 2 cases that read the Python source are n/a. Nothing stays open.

## `test_state_machine_gaps_r40.py`

Lock: `vector:tasks_gap_state_machine` through `vectors_tasks_gap_state_machine.rs` (the three tables, 234 machines, 255 moves, 390 resets and two scripts of listeners). One difference: Python calls a copy of the listener list, and the Rust machine reads the live list as `state.js` does. The recorded scripts never change the list inside a call, so both agree on them. The 2 `validate_transition_table` cases test a check that Python runs at import and are n/a. Nothing stays open.

## `test_predefined_options_dual_path_parity_cr10_f3.py`

Locks: `vector:tasks_gap_options` (28 cases) and `tasks_gap_routes` for the refusal of a non-string option. No difference found. Nothing stays open.

## `test_log_level_sse_event_r192.py`

Lock: the scenario `system_obs_log_level_event` covers 7 cases. Open: the 3 `TestFailOpenBehavior` cases make the emit raise. `EventBus::emit` cannot fail in Rust, so there is nothing to inject. The file is `partial`.

## `test_sse_schema_violation_metric_r207.py`

Locks: `vector:tasks_gap_sse` (19 violation scripts with the metric line, its HELP and its TYPE) and the scenarios `sse_stats_schema_warn` and `sse_stats_schema_strict`. No difference found. Nothing stays open.

## `test_post_without_answer_leaves_no_task_r847.py`

Lock: `tasks_gap_mcp_flow.rs` with the mock Web UI. A post that times out, or that the Web UI hangs up on, closes the task of this call. The task of another call, an answered task and a failed close keep their rules. No difference found. The client has one timeout where Python has a read and a write timeout, and one hang-up where Python has a protocol and a read error. The structure case is n/a. Nothing stays open.

## `test_task_timeout_explicit_guard_r702.py`

Locks: `tasks_gap_queue`, `tasks_gap_routes`, `tasks_gap_mcp_flow.rs` (no `auto_resubmit_timeout` in the body of the post) and `tasks_gap_hot_reload.rs` (the registration records the baseline and changes no task, and a change reaches only the tasks that follow the config). No difference found. All 8 cases are locked.

## `test_feat_cr36_placeholder_truncated_warning.py`

Lock: `tasks_gap_routes` (the 6 cases through `POST /api/tasks`, with the cut at 200 characters). No difference found. Nothing stays open.

## `test_task_queue_persist_fsync.py`

Lock: `tasks_gap_persist.rs`. A test cannot make `sync_all` fail without a tracer or unsafe code, so it reads the source of both atomic writers (tasks and config): write, flush, sync and rename come in that order, and each step ends in `?`. A write that fails at the temporary file leaves the old file whole. No difference found. The 3 cases that read the Python source are n/a. Open: a failed sync itself is not injected.

## `test_task_queue_persist_serialized_r834.py`

Locks: `tasks_gap_persist.rs`. A big snapshot makes the first writer slow. The writers behind it land, and six workers beside two noisy disks end with a file equal to memory. Removing the persist lock fails two of the tests. No difference found. The 2 structure cases read the source and are n/a. Nothing stays open.

## `test_normal_outcomes_are_not_errors_r935.py`

Locks: `tasks_gap_mcp_flow.rs` (a question that nobody answered logs at info) and `tasks_gap_web_errors.rs` (a refused task logs at warning). Difference found: Rust logged the text of the queue error, where the route of Python logs one Chinese line. The route now logs that line. The lines of the queue itself stay English where Python's are Chinese. Nothing stays open.
