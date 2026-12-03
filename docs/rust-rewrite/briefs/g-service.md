# Brief: close the test gaps of the Web UI process, its lease and its client

Slice name: `gap-service`. Branch: `rust-rewrite-gap-service`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 17 files (587 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-service.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-service.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_an_older_web_ui_that_nobody_uses_is_replaced.py` | 188 | gap | none | version compare and replacement of an older Web UI; needs service-client |
| `test_web_ui_identity_check_r856.py` | 98 | gap | none | only JSON /api/health with status ok counts as this Web UI; needs service-client |
| `test_web_ui_stays_while_in_use.py` | 51 | gap | none | lease logic between MCP processes and the Web UI; needs service-client and needs service-web |
| `test_web_ui_lease_routes.py` | 49 | gap | none | POST /api/lease and /api/lease/release and the exit with no lease; needs service-web |
| `test_web_ui_lease_book.py` | 47 | gap | none | the lease book rules that decide when a Web UI has no user; needs service-web |
| `test_web_ui_lease_keeper.py` | 32 | gap | none | the keeper renews the lease every interval and gives it back; needs service-client |
| `test_two_mcp_processes_start_the_web_ui_one_by_one.py` | 22 | gap | none | start lock file beside the config file; needs service-client |
| `test_remote_environment_detector_r225.py` | 19 | gap | none | SSH and WSL detection has no vector; needs system-host; guess |
| `test_read_only_warnings_are_said_once_r1054.py` | 15 | gap | none | one WARNING per cause for a read-only install; guess |
| `test_web_ui_child_exit_fails_fast_r1015.py` | 14 | gap | none | a Web UI child that exits at start fails with its exit code and log path; needs service-client |
| `test_health_env_overrides.py` | 11 | gap | none | web_ui_env_overrides in the health route; needs system-obs |
| `test_port_in_use_friendly_message.py` | 9 | gap | none | port_in_use error text with env override, config key and lsof hint is not recorded |
| `test_read_only_package_dir_r755.py` | 8 | partial | vector:tasks_snapshot_path | an unwritable snapshot folder must not stop the server; guess |
| `test_web_ui_exits_by_itself.py` | 7 | gap | none | a started Web UI leaves when its last lease is gone; needs service-web |
| `test_web_ui_cold_start_race_r774.py` | 6 | gap | none | concurrent cold starts spawn one Web UI; needs service-client |
| `test_web_ui_sigterm_r59.py` | 6 | gap | none | the Web UI process turns SIGTERM into its graceful exit and stops mDNS; no scenario signals the Web UI; needs service-web |
| `test_web_ui_probe_skips_retry_when_port_closed_r888.py` | 5 | gap | none | no HTTP retry when the port is closed; needs service-client |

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
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-service.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `service_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-service.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-service tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.
