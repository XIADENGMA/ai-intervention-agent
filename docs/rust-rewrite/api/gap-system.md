# Gap-system slice: locks for the system, web core and page tests

This page lists, for each Python test file of the slice, the locks that now run against the Rust crates, the differences that the work found, and what stays open. The slice adds no production code of its own. It adds recorders, vectors, scenarios and Rust tests that keep the assertions of 23 Python files (550 cases).

- Recorders are in `tools/golden/vectors/gap_system_*.py` and write `contract/vectors/gap_system_*.json`. They run the real Python helpers and views with the fixed values of the Python tests.
- Scenarios are in `contract/scenarios/gap_system_*.json`.
- Rust tests are in `crates/ai-intervention-agent/tests/gap_system_*.rs` and `vectors_gap_system_*.rs`. A test names the Python tests that it locks.
- Every lock was seen failing after a rule of Rust was broken on purpose. The rows in `docs/rust-rewrite/cutover/judgments.d/gap-system.tsv` say which.

## Rules used for the cases that have no lock

- A source-form check (a regex on the source of a view, a word in a docstring, `hasattr` on a module, an import) is `n/a`. Where the check guards a visible behavior, that behavior is locked instead and the row says so.
- A test that makes a helper raise an exception that the Rust function cannot raise is `n/a`. What the answer shows when the value is missing (`null`) is locked by the vectors that run Python with the helper returning `None`.
- A test that only builds a Python object (`WebFeedbackUI(...) is not None`) is `n/a`.

## Files

`test_cross_origin_writes_r787.py` (89 cases). Locks: the vector `gap_system_origin` with its Rust replay, the in-process test `gap_system_cross_origin.rs`, and the scenarios `gap_system_cross_origin_routes`, `_submit`, `_feedback_kept` and `_live_setting`. All cases are locked. One case makes the config read raise and has no Rust counterpart. Python quirks are copied: `GET /api/feedback` counts as a write for the cross-origin check, and `HEAD /api/feedback` without `Sec-Fetch` headers consumes the answer. No difference found.

`test_integration.py` (47 cases). Locks: the scenario `gap_system_pages_integration`, the vector `gap_system_integration` (the two answers, the two messages, the file verdicts) and the Rust tests `gap_system_pages_assets.rs` (script and style checks). 12 cases are `n/a`: object construction, imports, singletons and loaded values. The test allowed two answers for some routes, and the locks pin the one that Python gives. No difference found.

`test_web_ui_routes_system.py` (39 cases). Locks: `gap_system_routes_system.rs`, one test per Python test, on a temporary machine with fake programs and a launcher that records the command. The editor allowlist of open-config is locked there, and no test starts an editor. Two cases make a resolver or the log ring raise and are `n/a`. The scenarios `system_host_open_config`, `_no_editor`, `_token` and `_token_wall` wait for service-web, so the run of the real binary on that route is open. Difference: Python starts the editor with `start_new_session=True`, and `ProcessLauncher` makes a process group of its own with `process_group(0)`. The editor is detached from the terminal group in both, and Rust does not start a new session.

`test_system_health_r121.py` (38 cases), `test_notification_health_last_error_class_r143.py` (36), `test_notification_health_per_provider_r142.py` (28), `test_system_health_r53f.py` (14) and `test_system_health_build_info_r132.py` (13). These five test one view. Locks: the vector `gap_system_health` and its replay `vectors_gap_system_health.rs`, and the in-process tests `gap_system_health.rs`. The vector has four sets: `classify` (every error text of r142 and r143), `snapshots` (every table of statistics), `summaries` (every status of r121) and `health` (the answer of the real view for scripted sources). The `health` set holds the edges of the downgrade rule that the random vector `system_obs_health` never reached: 29, 30 and 31 finalized events at success rates on both sides of 0.8. With the rate threshold set to 0.7 the old vector still passed and the new set failed in 6 cases. Source-form and docstring checks are `n/a`. The order of the four channels is locked on the summary, because the answer sorts its keys. No difference found.
