# Brief: finish the test gaps of the system and observability routes (fourth run: close the three files) (continuation)

Slice name: `gap-system`. Branch: `rust-rewrite-gap-system`. This continues `g-system-c2.md`. Read `g-system-c2.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Three runs ended on their time limits. The last run wrote the locks for the three files and no judgment row: `tests/gap_system_health_wall.rs`, `gap_system_log_level.rs`, `gap_system_recent_logs.rs`, the scenarios `gap_system_health_wall` and `gap_system_health_wall_no_token` (with goldens), the vectors `gap_system_health_wall`, `gap_system_log_level`, `gap_system_recent_logs` and their recorders. The WIP commit (`git log --grep='wip(gap-system)'`) holds them and none of it is known to compile or pass. Step 1: `cargo check --all-targets -p ai-intervention-agent`, then `cargo test -p ai-intervention-agent --test gap_system_token_routes --test gap_system_visitors --test gap_system_health_wall --test gap_system_log_level --test gap_system_recent_logs` and `cargo xtask contract verify gap_system_health_wall gap_system_health_wall_no_token`; fix what fails (a failure that shows a difference from Python is a finding: fix Rust with a small change and a test, or put the scenario in `contract/pending.d/gap-system.txt` with the reason). Step 2: write the judgment rows of the three files. Step 3: the API page and the decision rows. Finish within 60 minutes.

## Files that are left

3 files, 47 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_system_log_level_runtime_r188.py` | 21 | gap | none | GET and POST /api/system/log-level fields and levels; needs system-obs |
| `test_the_open_health_route_keeps_this_computers_details_back.py` | 17 | gap | none | health body hides this computer from strangers; needs system-obs |
| `test_recent_logs_endpoint_r52b.py` | 9 | gap | none | GET /api/system/recent-logs answers; needs system-obs |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-system.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-system.md`. Log choices with `AIIA_SLICE=gap-system tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
