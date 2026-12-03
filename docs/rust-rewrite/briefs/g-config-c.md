# Brief: finish the test gaps of the config manager, the config files and the watcher (continuation)

Slice name: `gap-config`. Branch: `rust-rewrite-gap-config`. This continues `g-config.md`. Read `g-config.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

The first run ended on its 150 minute limit. Its first job was the TOML engine, and that job is done and merged into your tree: commit `59fa14e3` makes the engine write the tomlkit layout for every edit that moves an item (6,180 saves recorded in `contract/vectors/config_toml_edits.json.gz`; `SAVE_LAYOUT_DIFFERENCES` went from 110 to 75; `LAYOUT_ONLY` is gone; decision rows 1 to 3 in `docs/rust-rewrite/decisions/gap-config.tsv`). The run wrote no judgment row, no API page and no decision row after that. Step 0 of this run, before anything else: the scenario `notify_settings_file_reset` is still in `contract/pending.txt`. Run `cargo xtask contract verify notify_settings_file_reset`. If it passes, remove the line from the pending list and commit. If it fails, read the diff first: the engine was the cause that the brief named, and it may not be the only one. The commit `6da640c3` holds the leftovers of the first run: `crates/ai-intervention-agent/tests/config_bind_interface.rs` (536 lines, for `test_bind_interface_defaults_to_loopback_r918.py`, 71 cases). It was never compiled to the end, so run it and fix it before you count on it. Read the file header: it names the groups A to F. One warning: when the first run ended, `src/config/model.rs` held a probe edit that changed the default `bind_interface` from `127.0.0.1` to `0.0.0.0`. I reverted it. The Python default is `127.0.0.1` (`DEFAULT_BIND_INTERFACE` in `web_ui_validators.py`), and the Rust constant is the same. When you probe a lock by editing product code, undo the edit with `git checkout -- <file>` in the same shell command that reads the result, and check `git diff --stat` before every commit. Step 1: for each of the 13 files, read the Python test, read the locks that exist now (`git grep -l <name>` in `crates/ai-intervention-agent/tests`, the vectors `config_*`, `tests/vectors_config_*.rs`), and write the judgment row (`covered`, `partial` or `gap`) with the names of the locks. Do step 1 for all 13 files before you close new gaps, because the rows are what the inventory needs most. Step 2: close what is open, with the files that have the most cases first. Step 3: write `docs/rust-rewrite/api/gap-config.md` and the decision rows.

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
