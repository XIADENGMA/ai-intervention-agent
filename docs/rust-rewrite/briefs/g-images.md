# Brief: close the test gaps of uploads and images

Slice name: `gap-images`. Branch: `rust-rewrite-gap-images`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`.

## Goal

The Python tests below lock behavior that the Rust port must keep. At the cutover the Python backend and its tests go. A lock that no scenario, vector or Rust test holds goes with them. Your slice gives every case of these 10 files (810 cases) a lock that runs against the Rust binary or the Rust crates, or records why a case needs none.

The Python code is the oracle. A lock that you record from Python and that Rust fails is a finding, not a failure of the slice. Fix the Rust code (small, in the module that owns the behavior, with a test), or list the scenario in `contract/pending.d/gap-images.txt` (for an MCP scenario: `contract/mcp/pending.d/gap-images.txt`) with a comment line above it that gives the reason, and say so in the report. Do not edit `contract/pending.txt`: the harness reads both, and separate files keep merges clean. Never change a golden to make Rust pass.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_html_image_becomes_a_markdown_image_r1062.py` | 226 | gap | none | the img tag becomes a Markdown image with a clean alt; needs the local images worker |
| `test_filename_with_dots_is_not_a_path_r880.py` | 177 | partial | vector:ui_image_rules | page validator is recorded; the Python upload validator and the submit route are not (needs uploads and tasks-write) |
| `test_local_images_r726.py` | 159 | partial | vector:config_prompts | only the directory list is recorded; reading, sniffing and path guards need the local images worker |
| `test_upload_scan_does_not_drop_clean_images_r869.py` | 89 | gap | none | scan windows of the upload validator and the submit routes; needs uploads and tasks-write |
| `test_file_validator.py` | 40 | gap | none | magic numbers, malicious content scan, file names and MIME rules of the upload validator; needs uploads |
| `test_local_images_mcp_r726.py` | 31 | gap | none | roots capability and local image wiring; mcp_call_local_image_paths is pending |
| `test_local_images_routes_r726.py` | 29 | partial | scenario:tasks_read_image_bad_index; vector:tasks_read_routes | serving a posted image needs POST /api/tasks; needs the tasks-write routes |
| `test_local_image_code_spans_stay_linear_r1122.py` | 23 | gap | none | code span scan of the local image reader; needs the local images worker |
| `test_local_images_config_r726.py` | 21 | partial | vector:config_prompts | only the directory list is recorded; docs half and reading rules need the local images worker |
| `test_upload_helpers_caps.py` | 15 | gap | none | image count and total byte caps of uploads; needs uploads |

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
5. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-images.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock. Use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` and `rust:<path under crates/*/tests/>`. Check your rows with `.venv/bin/python tools/cutover/run.py stats` (it reads `judgments.d`).
6. Commit after each file or small group, with the hooks on.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Run the whole contract (`cargo xtask contract verify`, `cargo xtask contract mcp-verify`) and `cargo test --workspace --no-fail-fast` before your last commit. The machine is loaded by other workers, so a timing test can fail on a slow run. Run a failing test again alone before you call it a failure.

## Rules for this slice

- Never edit the Python baseline. Never edit the golden or the scenario of another slice, except to fix a mistake that you can prove (say so in the report).
- Other gap workers run now on other test files (submit, tasks, notify, system, routes, config, mcp, images). Judge only your files. Give your scenarios and vectors names that start with your area so that names do not clash (for example `images_...`).
- Changes to Rust code outside your area must be small and have a test. Other workers edit the same modules at the same time. Put new code in new files where you can.
- Break one rule on purpose for each new scenario family and each new vector set, see the test fail, put the rule back.
- Write `docs/rust-rewrite/api/gap-images.md`: one short paragraph per file with the names of the locks, the differences that you found and what stays open.
- Log each non-obvious choice with `AIIA_SLICE=gap-images tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT`.

## Report

At most 60 lines. Add one table: file, cases, status before, status after, locks (names). Then list every difference between Python and Rust that you found and how it ended, and every file that is still `partial` or `gap` with the reason.

## Notes for this slice

Merged parts that these tests lock: the upload validator and the answer image handling (`crates/ai-intervention-agent/src/uploads/` and `src/web/uploads/`, map `docs/rust-rewrite/api/uploads.md`) and, once the lead has merged it, the local image reader (`mcp/local_images/`, map `api/local-images.md`). The local-images slice recorded many vectors and scenarios of its own: read `api/local-images.md` and the evidence before you add any lock. Python: `file_validator.py`, `local_images.py`, `web_ui_routes/_upload_helpers.py`, `web_ui_validators.py`, `web_ui_routes/feedback.py`.

`test_html_image_becomes_a_markdown_image_r1062.py` has 226 cases on one function: an `img` tag in an agent prompt becomes a clean Markdown image. Record a vector with the same input space (attribute orders, quoting, entities, missing and odd `alt`, nested tags, uppercase) and replay it in Rust.

The two upload validator files (`test_filename_with_dots_is_not_a_path_r880.py`, `test_upload_scan_does_not_drop_clean_images_r869.py`) have 266 cases on file names and the byte scan. The scan once rejected about 1 percent of compressed images on a three byte match. Build the vector so that it includes compressed image bytes from real encodes (generate them in the recorder with Pillow if the oracle has it, else with fixed byte strings of every kind of image header and random tails from a seeded generator).
