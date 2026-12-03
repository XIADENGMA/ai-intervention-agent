# Brief: finish the test gaps of the system and observability routes (continuation)

Slice name: `gap-system`. Branch: `rust-rewrite-gap-system`. This continues `g-system.md`. Read `g-system.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

The first run ended on its 180 minute limit. It judged 12 of the 23 files as covered (rows in `docs/rust-rewrite/cutover/judgments.d/gap-system.tsv`, the paragraphs in `docs/rust-rewrite/api/gap-system.md`). The last commit, `wip(gap-system): files left when the run ended`, holds work in progress on `test_notification_self_test_r141.py`: two scenarios `gap_system_self_test_*`, the test file `tests/gap_system_self_test.rs` and a change to `crates/ai-intervention-agent/src/web/routes/notify/system_test.rs`. That change is product code. Read its diff first (`git show HEAD`). Keep it only if a lock needs it and the contract stays green. Say so in the decision log. Then take the files below in the order of the table. The base was merged into the branch before this run, so the merges of gap-tasks, gap-notify, gap-submit, mcp-notifier and the page slices are in your tree.

## Files that are left

11 files, 177 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_notification_self_test_r141.py` | 28 | gap | none | POST /api/system/notifications/test dispatch and answers; needs notify-send |
| `test_system_api_token_r189.py` | 28 | gap | none | api_token gate of the sensitive write routes; needs system-host |
| `test_system_log_level_runtime_r188.py` | 21 | gap | none | GET and POST /api/system/log-level fields and levels; needs system-obs |
| `test_the_open_health_route_keeps_this_computers_details_back.py` | 17 | gap | none | health body hides this computer from strangers; needs system-obs |
| `test_api_token_info_r199.py` | 15 | gap | none | GET /api/system/api-token-info answers; needs system-host |
| `test_api_token_cascade_clear_r200.py` | 13 | gap | none | clearing the token clears rotated_at; needs system-host |
| `test_rotate_api_token_r195.py` | 13 | gap | none | POST /api/system/rotate-api-token for the local machine; needs system-host |
| `test_local_only_routes_judge_the_visitor_r850.py` | 12 | gap | none | local-only routes judge the real visitor behind a proxy; needs system-host |
| `test_api_token_non_ascii_r788.py` | 11 | partial | vector:web_auth | non-ASCII token on the sensitive routes returns no 500; needs system-host |
| `test_ios_a2hs_server_dismiss_r707.py` | 10 | gap | none | POST /api/system/ios-a2hs-dismiss persists the flag; needs system-host |
| `test_recent_logs_endpoint_r52b.py` | 9 | gap | none | GET /api/system/recent-logs answers; needs system-obs |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-system.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-system.md`. Log choices with `AIIA_SLICE=gap-system tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
