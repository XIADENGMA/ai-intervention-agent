# Brief: close the test gaps of system routes, web core and pages

Slice name: `gap-system`. Branch: `rust-rewrite-gap-system`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 23 files (550 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-system.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-system.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_cross_origin_writes_r787.py` | 89 | partial | vector:web_origin; scenario:webcore_cross_origin; scenario:webcore_cross_origin_external; scenario:webcore_cross_origin_wildcard_bind | write routes of feedback and tasks are not reachable yet (webcore_cross_origin_feedback is pending) |
| `test_integration.py` | 47 | partial | scenario:pages_index_default; scenario:health | mock and patch cases of WebFeedbackUI construction are Python only; guess |
| `test_web_ui_routes_system.py` | 39 | gap | none | open-config-file editor choice and allowlist, and the other system routes; needs system-host and needs system-obs |
| `test_system_health_r121.py` | 38 | gap | none | extended health fields and the notification downgrade rule; needs system-obs |
| `test_notification_health_last_error_class_r143.py` | 36 | gap | none | six stable classes of last_error in the health route; needs system-obs |
| `test_system_metrics_prometheus_r186.py` | 29 | gap | none | Prometheus 0.0.4 text of /api/system/metrics, label escaping and value forms; needs system-obs |
| `test_notification_health_per_provider_r142.py` | 28 | gap | none | per_provider snapshot keys and order in the health route; needs system-obs |
| `test_notification_self_test_r141.py` | 28 | gap | none | POST /api/system/notifications/test dispatch and answers; needs notify-send |
| `test_system_api_token_r189.py` | 28 | gap | none | api_token gate of the sensitive write routes; needs system-host |
| `test_system_log_level_runtime_r188.py` | 21 | gap | none | GET and POST /api/system/log-level fields and levels; needs system-obs |
| `test_compute_age_seconds_from_iso_r208.py` | 17 | gap | none | age helper of the token and health fields; needs system-host |
| `test_the_open_health_route_keeps_this_computers_details_back.py` | 17 | gap | none | health body hides this computer from strangers; needs system-obs |
| `test_api_token_info_r199.py` | 15 | gap | none | GET /api/system/api-token-info answers; needs system-host |
| `test_system_health_r53f.py` | 14 | gap | none | health route contract, rate limit and aggregation; needs system-obs |
| `test_api_token_cascade_clear_r200.py` | 13 | gap | none | clearing the token clears rotated_at; needs system-host |
| `test_rotate_api_token_r195.py` | 13 | gap | none | POST /api/system/rotate-api-token for the local machine; needs system-host |
| `test_system_health_build_info_r132.py` | 13 | partial | vector:process_meta; rust:crates/ai-intervention-agent/tests/process_meta_checkout.rs | the build block inside the health route; needs system-obs |
| `test_local_only_routes_judge_the_visitor_r850.py` | 12 | gap | none | local-only routes judge the real visitor behind a proxy; needs system-host |
| `test_sse_emit_by_type_counter_r202.py` | 12 | partial | vector:sse_bus | the Prometheus line of aiia_sse_emit_by_type_total; needs system-obs |
| `test_api_token_non_ascii_r788.py` | 11 | partial | vector:web_auth | non-ASCII token on the sensitive routes returns no 500; needs system-host |
| `test_token_age_seconds_metric_r204.py` | 11 | gap | none | aiia_token_age_seconds gauge; needs system-obs |
| `test_ios_a2hs_server_dismiss_r707.py` | 10 | gap | none | POST /api/system/ios-a2hs-dismiss persists the flag; needs system-host |
| `test_recent_logs_endpoint_r52b.py` | 9 | gap | none | GET /api/system/recent-logs answers; needs system-obs |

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
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-system.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `system_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-system.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-system tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.

## Notes for this slice

Merged parts that these tests lock: the health, metrics, log-level, recent-logs and token routes and the web core (rate limit, token wall, CORS, same-origin). Read `docs/rust-rewrite/api/system-obs.md`, `system-host.md`, `webcore.md`, `logging.md`, `pages.md`. Python: `web_ui_routes/system.py`, `web_ui_routes/auth.py`, `web_ui_security.py`, `web_ui_auth.py`, `web_ui_rate_limiter.py`, `web_ui_http.py`, `enhanced_logging.py`, `web_ui.py`.

Five scenarios wait for the service-web slice (health host facts, open-config route and its token variants). Another worker finishes service-web in parallel, so do not fix those. If a file of your table needs them, record what you can and mark the rest `partial` with the reason.

`test_web_ui_routes_system.py` includes the allowlist of the editor that the open-config route starts. The risk of a regression there is running an arbitrary command. Read the Rust side with care.

`test_integration.py` (the Pages row) builds the Web UI object with mocks. Find the behavior behind each mock and lock that, or mark the cases `n/a` with the reason (Python object construction).
