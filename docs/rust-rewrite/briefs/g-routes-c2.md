# Brief: finish the test gaps of the web routes: the route table, the Markdown text and the task fields (third run) (continuation)

Slice name: `gap-routes`. Branch: `rust-rewrite-gap-routes`. This continues `g-routes.md`. Read `g-routes.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Two runs ended on their time limits. The second run locked the routes in four commits (`git log --format=%s -n 8`): the task, feedback and clock routes of `test_web_ui_routes.py` (`tests/routes_web_ui_tasks.rs`, `routes_web_ui_clock.rs`, `routes_web_ui_failures.rs`), the static and favicon requests, the Swagger switch (`tests/routes_swagger_switch_on.rs`; the user decided on 2026-12-03 that `/apidocs` keeps the fixed fallback page and a live Swagger UI is not built, so the cases that need a live UI are `n/a` with that decision in the notes) and the Markdown text answers (`tests/routes_markdown_text_server.rs`). It wrote no judgment row for any of the four files below, so the inventory still counts all 195 cases as open. Step 1 of this run, before anything else: for each of the four files, read the Python test, read the locks above, and write the judgment row with the status that is true now (`covered`, `partial` or `gap`, each `partial` row naming the cases that are open). Commit after each row. Step 2: close the open cases, the biggest file first. Step 3: the API page `docs/rust-rewrite/api/gap-routes.md` and the decision rows. Run `cargo test -p ai-intervention-agent --test routes_web_ui_tasks --test routes_web_ui_clock --test routes_web_ui_failures --test routes_swagger_switch_on --test routes_markdown_text_server` first, because the last run never ran them together after the merge of the base.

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
