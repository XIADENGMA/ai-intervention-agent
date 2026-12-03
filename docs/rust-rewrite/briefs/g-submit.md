# Brief: close the test gaps of submit and answer routes

Slice name: `gap-submit`. Branch: `rust-rewrite-gap-submit`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 12 files (705 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-submit.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-submit.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_files_need_an_image_field_to_count_r1071.py` | 187 | partial | vector:tasks_answer | route answers of the two submit routes are not recorded; needs the tasks-write routes |
| `test_task_submit_needs_an_answer_r912.py` | 149 | gap | none | submit routes refuse a request with no answer and keep the task open; needs tasks-write |
| `test_lone_surrogates_r845.py` | 82 | partial | vector:web_json | route-level cases of submit and task routes are not recorded; needs the tasks-write routes |
| `test_submit_json_body_r829.py` | 62 | partial | vector:web_body | 400 answer of POST /api/submit is not recorded; needs the tasks-write routes |
| `test_submit_selected_options_unreadable_r799.py` | 50 | partial | vector:tasks_answer | selected_options parsing inside POST /api/submit; needs the tasks-write routes |
| `test_user_text_newlines_are_normalized_r1020.py` | 41 | partial | vector:web_body | helper is recorded, the submit routes that call it are not; needs the tasks-write routes |
| `test_cut_option_can_be_ticked_r858.py` | 36 | gap | none | long option cut and tick through POST /api/tasks and submit; needs the tasks-write routes |
| `test_the_answer_counter_counts_bytes_against_the_servers_limit_r1037.py` | 31 | partial | vector:ui_bytes | counter is recorded; the submit route refusing one byte over the limit and the limit written into the page are not |
| `test_first_answer_wins_r851.py` | 29 | gap | none | 409 on a second answer and no event for it; needs the tasks-write routes |
| `test_submit_selected_options_validation.py` | 19 | partial | vector:tasks_answer | type and content checks inside POST /api/submit; needs the tasks-write routes; guess |
| `test_submit_answer_must_be_accepted_r846.py` | 11 | gap | none | submit succeeds only when the queue accepts the answer; needs the tasks-write routes |
| `test_answered_tasks_take_no_place_r1009.py` | 8 | partial | vector:tasks_queue | slot count through submit; needs the tasks-write routes |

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
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-submit.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `submit_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-submit.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-submit tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.

## Notes for this slice

The routes and checks that these tests lock are merged: the submit and feedback routes (`crates/ai-intervention-agent/src/web/routes/feedback/` and the task routes) in `docs/rust-rewrite/api/tasks-write.md`, the upload checks (`src/uploads/`, `src/web/uploads/`) in `docs/rust-rewrite/api/uploads.md`, the single-question state in `web/single_task.rs`. Python: `web_ui_routes/feedback.py`, `web_ui_routes/task.py`, `web_ui_routes/_task_answer.py`, `web_ui_routes/_request_body.py`, `web_ui_routes/_upload_helpers.py`, `task_queue.py`.

Several files carry hundreds of cases from one table of inputs (r1071 187, r912 149, r845 82, r829 62). A wire scenario for each input is too slow and the rate limiter counts 10 requests per second. Use two forms together:

- A few wire scenarios for each answer shape (success, each refusal, each status code), as `tasks_write_flow` does.
- A route vector for the bulk: a recorder that drives the Python app with the Flask test client over the same table of inputs and stores status, headers that matter and body, and a Rust test that sends the same requests through the router in process. Read `tests/tasks_write_support/mod.rs`, `tests/vectors_tasks_write_helpers.rs` and `tests/misc_routes.rs` for the pattern. Say in your API note which form locks which behavior.

Python tests that build a Flask client, patch a function and read a mock are Python-only forms. Find the behavior behind the mock (a status code, a body, a task state, a log line) and lock that.
