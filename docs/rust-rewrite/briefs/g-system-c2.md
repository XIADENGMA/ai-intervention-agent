# Brief: finish the test gaps of the system and observability routes (third run) (continuation)

Slice name: `gap-system`. Branch: `rust-rewrite-gap-system`. This continues `g-system.md`. Read `g-system.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Two runs ended on their time limits. The second run judged 20 of the 23 files as `covered` and wrote the token routes and the visitors locks (`tests/gap_system_token_routes.rs`, `tests/gap_system_visitors.rs`, the vector `gap_system_token`), which the WIP commit holds and which are not known to compile. Three files have no row: the three below. Step 1: run `cargo test -p ai-intervention-agent --test gap_system_token_routes --test gap_system_visitors` and fix what fails. Step 2: write the rows of the three files. Step 3: close their open cases. Step 4: the API page and the decision rows are already in the tree for the 20 files: add the three.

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
