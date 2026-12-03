# Brief: finish the test gaps of the web routes: the route table, the Markdown text and the task fields (continuation)

Slice name: `gap-routes`. Branch: `rust-rewrite-gap-routes`. This continues `g-routes.md`. Read `g-routes.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

The first run ended on its 150 minute limit. It judged 5 of the 9 files (rows in `docs/rust-rewrite/cutover/judgments.d/gap-routes.tsv`) and merged nothing yet: its commits are in your tree. They hold the locks for the nine body routes (`tests/vectors_routes_body_shapes.rs`), the language route on good and broken files (`tests/vectors_routes_language_file.rs`) and the skill catalog and routes (`tests/vectors_routes_skill_catalog.rs`, `tests/routes_skills_route.rs`), plus the helpers in `tests/routes_support/mod.rs`. The last commit is a test-only refactor that the run did not finish: the failing clock `FailsOnCue` moved into `routes_support` with a second switch (`arm_wall`). Compile and run `routes_skills_route` first, and use the helper for the failure cases of `test_web_ui_routes.py`. The four files that are left are the table below. `test_web_ui_routes.py` is the big one (146 cases): split it by route family, lock each family with a scenario or a vector, and write the judgment row at the end of each family so that a stop leaves a true row. The user decided on 2026-12-03 that `/apidocs` keeps the fixed fallback page and that a live Swagger UI is not built. So for `test_lazy_swagger_optin_r23_3.py`: lock what the Rust side keeps (the switch, the fallback page and its answer), and judge the cases that need a live Swagger UI as `n/a`, with the decision named in the notes column. The partial row of `test_language_route_says_when_the_file_cannot_take_the_change_r1069.py` stays: its 40 page cases belong to the browser run, not to this slice.

## Files that are left

4 files, 195 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_web_ui_routes.py` | 146 | gap | none | notification, feedback and task write routes have no scenario; needs notify-send, notify-settings and tasks-write |
| `test_lazy_swagger_optin_r23_3.py` | 28 | gap | none | the apidocs switch and its fallback page; needs the misc routes; live Swagger stays an open question |
| `test_server_sends_markdown_text_not_html.py` | 17 | partial | scenario:tasks_read_after_create | the prompt text inside GET /api/config; needs the misc routes |
| `test_webview_task_fields_parity_r691.py` | 4 | partial | vector:ui_page_types; vector:ui_wire | task fields of GET /api/config need the misc routes; the panel half stays |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-routes.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-routes.md`. Log choices with `AIIA_SLICE=gap-routes tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
