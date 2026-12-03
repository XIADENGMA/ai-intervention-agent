# Brief: finish the test gaps of the service manager, the leases and the Web UI process (third run: the eight small files) (continuation)

Slice name: `gap-service`. Branch: `rust-rewrite-gap-service`. This continues `g-service-c.md`. Read `g-service-c.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Two runs ended on their time limits. Nine files of the 17 are judged `covered`; the eight below have no row. The WIP commit (`git log --grep='wip(gap-service)'`) holds what the last run left uncommitted: read `git show --stat HEAD~1` and run what it added (`cargo test -p ai-intervention-agent --tests service_gap` is not a valid filter: list the files with `ls crates/ai-intervention-agent/tests | rg service_gap` and name each one with `--test`). Step 1: compile and run the tests of the service_gap files; fix what fails. Step 2: for each of the eight files, compare its cases with the locks, write the row, and close what is open (the cases are few: 66 in all). Step 3: the API page and the decision rows. Finish within 75 minutes.

## Files that are left

8 files, 66 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_web_ui_child_exit_fails_fast_r1015.py` | 14 | gap | none | a Web UI child that exits at start fails with its exit code and log path; needs service-client |
| `test_health_env_overrides.py` | 11 | gap | none | web_ui_env_overrides in the health route; needs system-obs |
| `test_port_in_use_friendly_message.py` | 9 | gap | none | port_in_use error text with env override, config key and lsof hint is not recorded |
| `test_read_only_package_dir_r755.py` | 8 | partial | vector:tasks_snapshot_path | an unwritable snapshot folder must not stop the server; guess |
| `test_web_ui_exits_by_itself.py` | 7 | gap | none | a started Web UI leaves when its last lease is gone; needs service-web |
| `test_web_ui_cold_start_race_r774.py` | 6 | gap | none | concurrent cold starts spawn one Web UI; needs service-client |
| `test_web_ui_sigterm_r59.py` | 6 | gap | none | the Web UI process turns SIGTERM into its graceful exit and stops mDNS; no scenario signals the Web UI; needs service-web |
| `test_web_ui_probe_skips_retry_when_port_closed_r888.py` | 5 | gap | none | no HTTP retry when the port is closed; needs service-client |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-service.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-service.md`. Log choices with `AIIA_SLICE=gap-service tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
