# Brief: close the test gaps of task routes, queue, SSE and persistence

Slice name: `gap-tasks`. Branch: `rust-rewrite-gap-tasks`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 22 files (491 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-tasks.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-tasks.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_task_id_url_safe_r780.py` | 87 | partial | vector:tasks_random; vector:tasks_queue | id alphabet is recorded; creating a task without a working directory needs tasks-write; guess |
| `test_typing_extension_keeps_the_task_alive_r883.py` | 50 | partial | vector:tasks_queue; vector:ui_board; vector:ui_live; vector:ui_answer | queue quotas and page side are recorded; POST extend with reason typing is not (needs tasks-write) |
| `test_500_answers_do_not_carry_the_exception_r859.py` | 41 | partial | scenario:webcore_not_found | 500 bodies of the task and loop routes are not recorded; guess |
| `test_task_ids_the_pages_can_address_r1006.py` | 41 | partial | vector:tasks_read_helpers | POST /api/tasks refusal of unusable ids; needs the tasks-write routes |
| `test_no_hop_by_hop_response_headers_r864.py` | 32 | partial | scenario:webcore_headers; scenario:sse_connect | write and system routes are not in a scenario; guess |
| `test_feat_loop_engineering_p1.py` | 29 | partial | vector:tasks_queue; scenario:tasks_read_loops | loop fields through POST /api/tasks (tasks_read_loops is pending); needs the tasks-write routes |
| `test_loop_context_carries_over_r803.py` | 29 | gap | none | loop_objective and success_criteria across rounds through POST /api/tasks; needs the tasks-write routes |
| `test_content_type_names_each_parameter_once_r861.py` | 26 | partial | scenario:tasks_read_export_options | Content-Type of /api/system/metrics is not recorded; needs system-obs |
| `test_feat_countdown_extend.py` | 20 | partial | vector:tasks_queue | POST /api/tasks/<id>/extend route and its answers; needs the tasks-write routes |
| `test_sse_emit_to_deliver_latency_r134.py` | 20 | partial | vector:sse_bus | latency percentile fields of sse-stats depend on time; guess |
| `test_feat_mining3_header_chip.py` | 19 | partial | vector:tasks_queue | header_label through POST /api/tasks and the MCP tool; needs the tasks-write routes |
| `test_http_task_options_match_the_mcp_path_r930.py` | 15 | partial | vector:mcp_options | POST /api/tasks option cleaning; needs the tasks-write routes |
| `test_state_machine_gaps_r40.py` | 13 | gap | none | state machine transitions, on_change and flatten_targets have no vector; guess |
| `test_predefined_options_dual_path_parity_cr10_f3.py` | 11 | partial | vector:mcp_options | the HTTP path of POST /api/tasks; needs tasks-write |
| `test_log_level_sse_event_r192.py` | 10 | gap | none | log_level_changed event after POST /api/system/log-level; needs system-obs |
| `test_sse_schema_violation_metric_r207.py` | 10 | partial | scenario:sse_stats_schema_warn; scenario:sse_stats_schema_strict | Prometheus line of the violation counter needs system-obs |
| `test_post_without_answer_leaves_no_task_r847.py` | 10 | partial | rust:crates/ai-intervention-agent/tests/mcp_feedback_flow.rs | the close call after a failed POST; guess |
| `test_task_timeout_explicit_guard_r702.py` | 8 | partial | vector:tasks_queue | config hot update path needs service-web; guess |
| `test_feat_cr36_placeholder_truncated_warning.py` | 6 | gap | none | placeholder cut at 200 characters reaches the agent through POST /api/tasks; needs the tasks-write routes |
| `test_task_queue_persist_fsync.py` | 6 | gap | none | flush and fsync before the rename are not visible to a vector; check the Rust writer |
| `test_task_queue_persist_serialized_r834.py` | 6 | partial | rust:crates/ai-intervention-agent/tests/tasks_runtime.rs | ordering of concurrent writers is not recorded; guess |
| `test_normal_outcomes_are_not_errors_r935.py` | 2 | gap | none | log level of a timeout and of a 409 refusal; guess |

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
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-tasks.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `tasks_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-tasks.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-tasks tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.

## Notes for this slice

Merged parts that these tests lock: the task queue and its persistence (`crates/ai-intervention-agent/src/tasks/`), the task routes (`web/routes/`), the SSE feed (`web/sse/`). Read `docs/rust-rewrite/api/tasks.md`, `tasks-read.md`, `tasks-write.md` and `sse.md`. Python: `task_queue.py`, `state_machine.py`, `task_queue_singleton.py`, `sse_event_schemas.py`, `web_ui_routes/task.py`, `web_ui_routes/system.py` (metrics), `web_ui.py`.

Some files lock process behavior that no wire shows: `test_task_queue_persist_fsync.py` (flush and sync before the rename) and `test_task_queue_persist_serialized_r834.py` (writers take turns). For these, read the Rust writer in `tasks/`, write a Rust test with the same assertions that fails when you remove the step (use a test double for the file system if needed), and name the Python tests in a comment.

The state machine file (`test_state_machine_gaps_r40.py`) is a function of inputs: record a vector from `state_machine.py`.

The SSE latency and metrics lines depend on time. Pin the clock in the recorder (see `tools/golden/vectors/_util.py` and how `sse` and `system-obs` did it).
