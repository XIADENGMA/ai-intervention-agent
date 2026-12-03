# Brief: close the test gaps of notifications and Bark

Slice name: `gap-notify`. Branch: `rust-rewrite-gap-notify`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 19 files (1256 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-notify.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-notify.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_bark_options_r1095.py` | 695 | partial | vector:bark_options; vector:notify_bark_pure; vector:notify_bark_wire; vector:notify_providers | the settings route and the Test route are not recorded; needs notify-settings and notify-send |
| `test_push_title_language_r830.py` | 126 | partial | vector:i18n; vector:notify_manager | titles are built by the new-task route; needs notify-send; guess |
| `test_write_routes_unusable_values_r797.py` | 90 | gap | none | 400 answers of the notification and feedback config write routes; needs notify-settings |
| `test_bark_url_whitespace_r823.py` | 73 | partial | vector:notify_bark_pure; vector:notify_urls; vector:notify_bark_wire | Test route and update route cases are not recorded; needs notify-send |
| `test_notification_config_atomic_r790.py` | 68 | gap | none | a rejected update applies none of its fields; needs notify-settings |
| `test_config_routes_say_when_the_file_cannot_take_the_change_r1065.py` | 42 | gap | none | update routes report a config file that cannot be parsed; needs notify-settings |
| `test_blank_bark_url_means_the_default_on_both_pages_r1093.py` | 31 | partial | vector:ui_settings_rules; vector:notify_urls; vector:bark_options | page and panel rules are recorded; the get, update and test-bark routes need notify-settings and notify-send |
| `test_notification_health_streak_r145.py` | 25 | partial | vector:notify_manager | streak fields inside the system health route; needs system-obs |
| `test_bark_ignores_proxy_environment_r833.py` | 16 | gap | none | the Bark client must ignore HTTP proxy variables; no vector sets them |
| `test_notification_latency_histogram_r191.py` | 16 | partial | vector:notify_manager | bucket text in /api/system/metrics is not recorded; needs system-obs |
| `test_negative_countdown_turns_it_off_r972.py` | 12 | partial | vector:config_sections | update-feedback-config route case; needs notify-settings |
| `test_test_bark_closes_its_provider_r909.py` | 12 | gap | none | Test route closes its client after each press; needs notify-send |
| `test_latency_invariant_r197.py` | 10 | partial | vector:notify_manager | histogram value in /api/system/metrics is not recorded; needs system-obs |
| `test_bark_click_url_mcp_path_r778.py` | 8 | partial | vector:notify_urls; vector:mcp_urls | base_url metadata of the new-task notification call; needs notify-send |
| `test_self_test_reads_the_settings_r1108.py` | 8 | gap | none | self-test route judges by the file settings; needs notify-send |
| `test_test_bark_aiia_test_sentinel_r63a.py` | 8 | partial | vector:notify_template | end to end through POST /api/test-bark; needs notify-send |
| `test_notification_shutdown_race_r114.py` | 6 | partial | vector:notify_manager; rust:crates/ai-intervention-agent/tests/notify_shutdown_wait.rs | race between a round and shutdown is not recorded; guess |
| `test_reset_feedback_config_endpoint.py` | 6 | gap | none | POST /api/reset-feedback-config answers; needs notify-settings |
| `test_feedback_hot_reload.py` | 4 | gap | none | config hot update callbacks and the prompt defaults route; needs service-web and notify-settings |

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
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-notify.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `notify_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-notify.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-notify tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.

## Notes for this slice

Merged parts that these tests lock: the Bark client and the manager (`crates/ai-intervention-agent/src/notify/`), the settings routes and the Test routes (`web/notify_settings.rs`, `web/routes/notify/`). Read `docs/rust-rewrite/api/notify.md`, `notify-send.md`, `notify-settings.md`. Python: `notification_manager.py`, `notification_providers.py`, `notification_models.py`, `bark_options.py`, `bark_retract.py`, `web_ui_routes/notification.py`, `web_ui_routes/_config_persistence.py`.

`test_bark_options_r1095.py` has 695 cases. The function level is recorded already (`vector:bark_options`). What is missing is the route level: the settings route and the Test route answer the same bad inputs in the same way. Build the route-level lock from the same input table. The harness has a fake Bark server (`crates/aiia-contract/src/fake_bark.rs`, scenario key `bark`), so a Test route can send to something. For bulk inputs use a route vector (recorder with the Flask test client, Rust replay through the router in process), as `tests/vectors_notify_send_test_bark.rs` does.

`test_push_title_language_r830.py` (126 cases) locks the language of the push title that the new-task route builds.

Files about the health route, Prometheus text and the streak (`test_notification_health_streak_r145.py`, `test_notification_latency_histogram_r191.py`, `test_latency_invariant_r197.py`) read `/api/system/metrics` and `/api/system/health`. The system-obs vectors exist (`vector:system_obs_*`). Check what they hold before you add anything.
