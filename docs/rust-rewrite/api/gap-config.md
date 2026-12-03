# Test gaps: config

Slice `gap-config`, branch `rust-rewrite-gap-config`. The slice adds almost no public API. It closes the test gaps of 13 Python test files (717 cases) that the config manager, the config paths, the file writes and the Web UI config depend on.

A lock is a vector (`contract/vectors/config_*`, recorded on the Python code and replayed by a Rust test), a Rust test in `crates/*/tests/` that names the Python tests it locks, or a scenario that existed already. A case is `n/a` only when it reads Python sources, patches Python internals that Rust does not have, or tests an API that the port dropped. Where a source test states a behavior, a Rust test checks the behavior. The rows are in `cutover/judgments.d/gap-config.tsv`.

Three code changes came out of the work, all in `config/paths.rs`.

- `paths::is_absent_on(error, platform)` and `paths::examination_problem_on(error, platform)` take the platform as an argument, so the errno table of Windows is tested on any host. `paths::is_absent` keeps the old rule for the running host.
- `paths::config_file_from_env_override_with(text, name, ctx, examine)` takes the check of the path as a function. A test can make the check fail without a file system that fails.
- The two warnings of the config path and the legacy advice (`rm -rf` with a shell-quoted directory) use the texts of Python.

## `test_web_ui_config.py`

Locks: the section validators (`vector:config_sections`, `vector:config_network`), the mDNS helpers and lifecycle (`vector:mdns_utils`, `vector:mdns_lifecycle`, `mdns_real.rs`), the access rules (`vector:web_access`), the countdown sync and the run method (`vector:service_web_sync`, `vector:service_web_run`), the templates (`vector:pages_templates`), the `/api/config` states (`misc_config_*` scenarios) and the answers to an `AIAgentError` (`web_agent_errors.rs`). The file is `partial`. About 45 cases are n/a: the generation token, `get_project_version`, the double-checked lock, the lazy network_security load, the module-level sync hooks that mocks drive, the signature compat of the mDNS register call, and source-text checks. The route classes (41 cases) are matched to scenarios by class and not replayed case by case.

## `test_config_manager.py`

Locks: `vector:config_manager` (476 scenarios), `vector:config_paths`, `vector:config_netsec`, `vector:config_sections`, `vector:config_toml`, `vector:config_toml_edits`, `vector:config_misc`, the new `vector:config_jsonc` (1117 texts through `parse_jsonc`, replayed by `vectors_config_jsonc.rs`), and the Rust tests for the pause, the threads, the watcher, the log lines and the first-run fallback. No difference found in `parse_jsonc`. About 36 cases are n/a: the `ReadWriteLock` class, the section cache and its counters, `get_config` and the global manager, and branches that only a mock can raise. The file is `covered`.

## `test_bind_interface_defaults_to_loopback_r918.py`

Locks: the vectors of the host rule, `config_bind_interface.rs`, and the new `config_bind_interface_docs.rs`. The docs test reads the README files, the guides, the template and `web --help` and fails when one of them gives `0.0.0.0` as the default. The case that read `scripts/manual_test.py` is n/a because the script is removed. `web --help` replaces it. The file is `covered`.

## `test_atomic_write_single_home_r844.py`

Locks: `config_atomic_write.rs` and `config_owner_only.rs`, which check the one home of the write and the order of its calls through the seam of `files.rs`. The file is `covered`.

## `test_files_with_secrets_are_owner_only_r827.py`

Locks: `config_owner_only.rs` for the modes on first run, save, backup and JSON fallback, and `config_first_run_fallback.rs` for the fallback file. The cases about template files of the Python package are n/a. The file is `covered`.

## `test_config_file_override_unusable_r793.py`

Lock: `config_file_override.rs` (21 tests: the errno table per platform, the warning text, unreadable directories, a name that is too long, `~no_such_user`, a real process that prints its config path). Difference found: Rust had no verdict function by platform and no seam for the check, so the Windows cases had no form. Both exist now. The file is `covered`.

## `test_unparseable_config_logs_one_line.py`

Lock: `config_unparseable_logs.rs` (14 tests that capture the `tracing` lines). Three kinds of damage and an unreadable file give one `ERROR` line without a traceback field, a `DEBUG` line with it, a `WARN` line that says the file is not rewritten, defaults in memory and the file bytes unchanged. Difference found: the Rust lines were English. The lines that the troubleshooting guide quotes now carry the Python text. The file is `covered`.

## `test_file_watcher.py`

Lock: `config_watcher.rs` on a gated pace. It covers start, stop, an edit seen once, two edits in one interval, our own write not seen again, a deleted file, a failing stat, a start on an unreadable file, and the wait of two seconds between looks. One case that patches a thread class is n/a. The file is `covered`.

## `test_exit_leaves_an_unchanged_file_alone_r1005.py`

Lock: `config_exit_leaves_file_alone.rs` (13 tests). It compares inode, time and bytes before and after the exit for a short file, a file from an older version, a real process, pending keys with and without a timer, and a change made with `save=false`. It reads the two guides that promise this. The file is `covered`.

## `test_atomic_write_windows_busy_file.py`

Lock: `config_atomic_write.rs`. The retry of a busy target runs through the seam with a Windows platform value, so Linux and macOS hosts test it. No difference found. The file is `covered`.

## `test_file_watcher_keeps_one_thread_r1120.py`

Lock: `config_watcher.rs`. A callback that starts the watcher again from inside a change leaves one watcher. Stop before the first look and the wait between two looks are tested. The file is `covered`.

## `test_legacy_config_advice_is_quoted_r1051.py`

Lock: `config_legacy_advice.rs` (4 tests, with a shell word splitter that reads the advice back). Difference found: the Rust warning had no `rm` advice and no quoting. It has both now. The file is `covered`.

## `test_reset_feedback_config_parity.py`

Lock: `config_reset_feedback_parity.rs` and the two reset scenarios. The keys and the values of the reset answer match the feedback section model and the section that a manager holds. The file is `covered`.

## Quirks

- `parse_jsonc` drops a comma before a closing bracket inside a string too, because the second step looks at the whole text. Rust does the same.
- `serde_json` refuses nesting deeper than 128 levels. Python accepts about 990. Config files do not nest that deep.
- The English texts of the manager logs (pending changes, delayed save, path search) stay English. Only the lines that tests or guides quote carry the Python text.
