# Brief: close the test gaps of small routes, skills and write-route bodies

Slice name: `gap-routes`. Branch: `rust-rewrite-gap-routes`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 9 files (515 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-routes.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-routes.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_web_ui_routes.py` | 146 | gap | none | notification, feedback and task write routes have no scenario; needs notify-send, notify-settings and tasks-write |
| `test_request_body_shapes_r789.py` | 134 | partial | vector:web_body | answers of the write routes to a body that is no JSON object; needs the write routes |
| `test_skill_catalog_r721.py` | 85 | gap | none | skill folders, SKILL.md parsing and hidden entries are not recorded; needs the misc worker |
| `test_language_route_says_when_the_file_cannot_take_the_change_r1069.py` | 82 | partial | vector:ui_i18n_runtime; vector:ui_settings_rules | page half of the language save is recorded; persisted false from POST /api/update-language is in the misc slice |
| `test_lazy_swagger_optin_r23_3.py` | 28 | gap | none | the apidocs switch and its fallback page; needs the misc routes; live Swagger stays an open question |
| `test_server_sends_markdown_text_not_html.py` | 17 | partial | scenario:tasks_read_after_create | the prompt text inside GET /api/config; needs the misc routes |
| `test_skill_routes_r721.py` | 11 | gap | none | GET /api/skills lists, hides absolute paths and returns an empty list; needs the misc routes |
| `test_web_ui_update_language.py` | 8 | gap | none | POST /api/update-language answers; needs the misc routes |
| `test_webview_task_fields_parity_r691.py` | 4 | partial | vector:ui_page_types; vector:ui_wire | task fields of GET /api/config need the misc routes; the panel half stays |

The last two columns come from a first pass that read test names and docstrings, before several slices merged (tasks-write, notify-send, notify-settings, system-obs, misc). Treat them as hints. About 1 row in 10 is wrong. The scenarios, vectors and Rust tests that exist now may lock more than the cells say, and the cell "needs X" may be out of date. Read the evidence before you build a new lock.

## How to close one file

1. Read the Python test file in full, and the Python code it exercises. List the behaviors that the cases lock. A parametrized test is one behavior with many inputs, and the lock must cover all of those inputs (or a superset).
2. Find the evidence that exists: the tokens in "Evidence now", `contract/scenarios`, `contract/mcp`, `contract/vectors`, `tools/golden/vectors`, `crates/*/tests`. Decide for each behavior whether a lock exists. A lock is real only when you have seen it fail on a rule that you broke on purpose.
3. Close what is open with the lock that fits:
   - An HTTP scenario in `contract/scenarios/<name>.json`, when the behavior shows on a route. Record it from Python (`cargo xtask contract record <name>`), then verify it on Rust.
   - An MCP scenario in `contract/mcp/`, when it shows on the MCP wire.
   - A vector (`tools/golden/vectors/<name>.py` and `crates/ai-intervention-agent/tests/vectors_<name>.rs`), when it is a function of its inputs.
   - A Rust test, when the behavior is about threads, timers, syscalls, log lines or process state that a wire cannot show. The test must name the Python tests that it locks in a comment and must make the same assertion. Do not weaken an assertion.
   - Status `n/a`, only for a case that locks nothing the port must keep: a Python import rule, a check of a source form, a test of another test. Say which in the note.
4. Count honestly. A file with 695 cases needs the input space of those 695 cases, not five samples. Read the parameter lists and generate the same space or a superset in the recorder. The Rust replay must print many mismatches in one run.
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-routes.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `routes_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-routes.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-routes tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.

## Notes for this slice

Merged parts that these tests lock: the small routes of the misc slice (skills, language, apidocs, config, close, clock, capabilities) and the write routes. Read `docs/rust-rewrite/api/misc.md`, `tasks-write.md`, `notify-settings.md`. Python: `web_ui_routes/skills.py`, `web_ui_routes/static.py`, `web_ui_routes/notification.py`, `web_ui_routes/task.py`, `web_ui_routes/feedback.py`, `web_ui_routes/_request_body.py`, `skill_catalog.py`, `web_ui.py`.

`test_web_ui_routes.py` (146 cases) is the broad route test. It touches many routes, and several of them are locked by other slices (submit, notify, tasks). Walk it case by case and cite the existing lock where one exists. Do not duplicate it.

`test_request_body_shapes_r789.py` (134 cases): nine write routes read a JSON body, and a body that is not a JSON object must be the caller's mistake (400), not a server fault. One route vector over the nine routes with the same body shapes is the right lock.

The swagger row (`test_lazy_swagger_optin_r23_3.py`): live Swagger UI is an open question for the user and stays a fallback page in Rust (the apidocs scenario exists in misc). Lock only what the Rust side keeps. Mark the live-Swagger cases `partial` and name them.
