# Brief: finish the test gaps of the config manager, the config files and the watcher (third run) (continuation)

Slice name: `gap-config`. Branch: `rust-rewrite-gap-config`. This continues `g-config.md`. Read `g-config.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Two runs ended on their time limits. All 13 files have a judgment row now, but none is `covered`: 11 are `partial` and 2 are `gap` (`git log -p -- docs/rust-rewrite/cutover/judgments.d/gap-config.tsv`; the notes of each row name what is open). The second run also did the Rust side of several of them and wrote tests, and the WIP commit (`git log --grep='wip(gap-config)'`) holds the leftovers, which were never compiled together: Python's log texts in `config/manager.rs`, `manager_netsec.rs` and `paths.rs` (Chinese, as Python wrote them, with an `exc_info` field for the trace and one-line TOML errors in `toml_engine.rs`), the shell quoting of the legacy-directory advice in `paths.rs`, one home for the atomic write in `files.rs` (`notify/inflight.rs` and `tasks/persist.rs` lose their own copies), and the tests `tests/config_atomic_write.rs` and `tests/config_owner_only.rs`. Step 0: `cargo check --all-targets -p ai-intervention-agent`, then run `cargo test -p ai-intervention-agent --test config_bind_interface --test config_atomic_write --test config_owner_only --test vectors_config_manager --test vectors_config_toml` and the tests of `notify/inflight` and `tasks/persist` (`cargo test -p ai-intervention-agent --lib`). The one-home change touches the writers of two other slices: run `cargo test -p ai-intervention-agent --test tasks_gap_persist --test gap_notify_config_file` and `cargo xtask contract verify` too. Step 1: the scenario `notify_settings_file_reset` should pass now (the engine fix is in): the branch removes it from `contract/pending.txt`; check it. Step 2: update each row to the status that is true. Step 3: close what is open, the files with the most cases first (`test_web_ui_config.py` and `test_config_manager.py` are 465 of the 717 cases; their notes say which groups are open). Step 4: finish the API page and the decision rows.

## Files that are left

13 files, 717 cases. Judge only these files.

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

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-config.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-config.md`. Log choices with `AIIA_SLICE=gap-config tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
