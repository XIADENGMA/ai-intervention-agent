# Brief: close the test gaps of the config engine

Slice name: `gap-config`. Branch: `rust-rewrite-gap-config`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 13 files (717 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-config.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-config.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_web_ui_config.py` | 247 | partial | vector:config_sections; vector:config_network; vector:mcp_settings | WebUIConfig is covered; the route and API integration cases are not |
| `test_config_manager.py` | 218 | partial | vector:config_manager; vector:config_paths; vector:config_netsec; vector:config_sections | lock and thread-safety cases have no vector, timers and threads are faked |
| `test_bind_interface_defaults_to_loopback_r918.py` | 71 | partial | vector:config_sections; vector:config_network; vector:mcp_urls; vector:notify_urls | default value and resolver order are recorded; the real process listen address and the docs half are not |
| `test_atomic_write_single_home_r844.py` | 40 | partial | vector:config_manager; vector:config_paths | file mode after a save is recorded; syscall order and injected errors at each write site are not |
| `test_files_with_secrets_are_owner_only_r827.py` | 33 | partial | vector:config_manager; vector:config_paths | mode of the notification files and the JSON fallback file is not recorded; guess |
| `test_config_file_override_unusable_r793.py` | 30 | partial | vector:config_paths | unreadable directory, over-long name and unknown home cases are only partly in config_paths; guess |
| `test_unparseable_config_logs_one_line.py` | 30 | partial | vector:config_manager; vector:config_toml; vector:logging_event | bad file keeps the old values and is recorded; one ERROR line without a traceback is not named; guess |
| `test_file_watcher.py` | 17 | partial | vector:config_manager; rust:crates/ai-intervention-agent/tests/config_watcher.rs | start, stop and double start of the watcher thread are not recorded; guess |
| `test_exit_leaves_an_unchanged_file_alone_r1005.py` | 13 | partial | vector:config_manager | the shutdown step is recorded; the exit hook of a real process and the docs half are not; guess |
| `test_atomic_write_windows_busy_file.py` | 7 | gap | none | Windows retry of a busy target in atomic_write has no vector |
| `test_file_watcher_keeps_one_thread_r1120.py` | 6 | partial | rust:crates/ai-intervention-agent/tests/config_watcher.rs | restart from inside a change callback is not recorded; guess |
| `test_legacy_config_advice_is_quoted_r1051.py` | 4 | gap | none | shell quoting of the rm advice in the legacy-config warning has no vector |
| `test_reset_feedback_config_parity.py` | 1 | gap | none | POST /api/reset-feedback-config defaults need the notify-settings route |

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
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-config.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `config_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-config.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-config tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.

## Notes for this slice

Merged parts that these tests lock: the config engine (`crates/ai-intervention-agent/src/config/`: manager, handle, TOML engine, paths, watcher, sections). Read `docs/rust-rewrite/api/config.md`. Python: `config_manager.py`, `config_utils.py`, `config_modules/`, `web_ui_config_sync.py`, `server_config.py`.

Many cases here fake timers, threads, syscalls and file errors in Python (`test_config_manager.py`: lock and thread-safety cases; `test_file_watcher*.py`; `test_atomic_write_*.py`; the owner-only file modes). A wire cannot show them. Write Rust tests that make the same assertions with the Rust types (inject errors with a test double, use `tempfile`, drive the watcher with the real file system), cite the Python test names in a comment, and make the test fail when you break the rule.

One known divergence belongs to this slice: the scenario `notify_settings_file_reset` (in `contract/pending.txt`) fails because the Rust TOML engine writes a new key below the blank line that ends a section, where tomlkit writes it above, when a table array becomes an empty array. Record a vector from Python (tomlkit) for edits of this kind (empty arrays, table arrays turned empty, blank lines before and after, comments), make the engine match (`config/toml_engine.rs`), and report whether the scenario then passes (it also waits for service-web, so it stays pending until that merges; say so).

`test_web_ui_config.py` (247 cases) has a route and API half that was open while the routes were missing. Check the evidence first.
