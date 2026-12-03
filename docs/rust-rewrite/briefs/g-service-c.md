# Brief: finish the test gaps of the service manager, the leases and the Web UI process (second run) (continuation)

Slice name: `gap-service`. Branch: `rust-rewrite-gap-service`. This continues `g-service.md`. Read `g-service.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

The first run ended on its time limit with one file done: `test_an_older_web_ui_that_nobody_uses_is_replaced.py` (188 cases) is `covered` by `tests/service_gap_replace.rs`. The WIP commit (`git log --grep='wip(gap-service)'`) holds what the run left: changes of `service/manager.rs`, of the test support (`tests/service_gap_support/`: `http.rs`, `program.rs`, `real_web_ui.rs`, `old_web_ui.rs`) and a new test `tests/service_gap_identity.rs` for `test_web_ui_identity_check_r856.py`. None of it is known to compile. Step 1: `cargo test -p ai-intervention-agent --test service_gap_replace --test service_gap_identity`; fix what fails. Step 2: write the judgment row of the file the WIP covers and commit. Step 3: go on with the other files, the largest first (the lease routes, the lease book and the lease keeper tests are covered in part by the web-service slice: `tests/web_lease_routes.rs`, `service_web_*` and the vectors `service_web_*`; read them before you write a new test). Write a judgment row after each file.

## Files that are left

16 files, 399 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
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

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-service.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-service.md`. Log choices with `AIIA_SLICE=gap-service tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
