# Brief: finish the test gaps of the answer routes and the task routes (the last files of gap-submit and gap-tasks) (continuation)

Slice name: `gap-rest1`. Branch: `rust-rewrite-gap-rest1`. This continues `g-submit.md`. Read `g-submit.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Two workers, `gap-submit` and `gap-tasks`, ended on their time limits. Both are merged into the base. `gap-submit` judged 9 of its 12 files as covered. `gap-tasks` judged 20 of its 22 files as covered and 2 as partial. The files below are what they left. Read `docs/rust-rewrite/api/gap-submit.md`, `docs/rust-rewrite/api/gap-tasks.md` and the judgment rows in `docs/rust-rewrite/cutover/judgments.d/gap-submit.tsv` and `gap-tasks.tsv` first: the locks that exist (the vectors `submit_*`, `tasks_gap_*`, the tests `submit_*.rs`) are the method to copy, and the helpers (`tests/submit_support/mod.rs`, `tools/golden/vectors/_submit_play.py`) are there to reuse. The two rows of `gap-tasks` for the files below are `partial`: the notes in them say what is missing. For the files of `g-tasks.md`, the original brief is `g-tasks.md`; its method is the same as the one of `g-submit.md`.

## Files that are left

5 files, 108 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_first_answer_wins_r851.py` | 29 | gap | none | 409 on a second answer and no event for it; needs the tasks-write routes |
| `test_submit_answer_must_be_accepted_r846.py` | 11 | gap | none | submit succeeds only when the queue accepts the answer; needs the tasks-write routes |
| `test_answered_tasks_take_no_place_r1009.py` | 8 | partial | vector:tasks_queue | slot count through submit; needs the tasks-write routes |
| `test_typing_extension_keeps_the_task_alive_r883.py` | 50 | partial | vector:tasks_queue; vector:ui_board; vector:ui_live; vector:ui_answer | queue quotas and page side are recorded; POST extend with reason typing is not (needs tasks-write) |
| `test_log_level_sse_event_r192.py` | 10 | gap | none | log_level_changed event after POST /api/system/log-level; needs system-obs |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-rest1.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-rest1.md`. Log choices with `AIIA_SLICE=gap-rest1 tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
