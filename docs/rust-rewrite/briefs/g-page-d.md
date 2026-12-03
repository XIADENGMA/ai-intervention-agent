# Brief PL-d: close the page test gaps of submit, tasks, options, images and the connection pill

Slice name: `gap-page-d`. Branch: `rust-rewrite-gap-page-d`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`, then `docs/rust-rewrite/frontend/worker-guide-ui.md`.

## Goal

The Python tests below read or run the hand-written JavaScript of the old page. At the cutover that JavaScript goes, and so do the tests. The page is now Rust compiled to WebAssembly (crates `aiia-ui`, `aiia-ui-core`, `aiia-ui-web`, `aiia-ui-render`, `aiia-ui-lottie`). Each test locks something that the page must still do. A lock that nothing holds goes with the test. Your job gives every case of these 38 files (893 cases) a lock that runs against the Rust page, or records why a case needs none.

A test of the page JavaScript is one of two kinds. Some run the old script in Node and check what it does: the behavior is the oracle, and the old script is the oracle that records it. Others read the source text (`"inert" in source`, a regular expression on a function). A source-form check locks nothing that the Rust page must keep, unless the form stands for a behavior (a focus trap, a timer, an ARIA attribute). For those, read what the check protects and lock the behavior.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_image_click_to_enlarge_r903.py` | 131 | partial | vector:ui_render_passes;vector:ui_render_corpus | zoomable image marking is recorded; opening and closing the modal are not |
| `test_submit_failure_reason_shown_r854.py` | 106 | partial | vector:ui_board;vector:ui_status;vector:ui_answer | refusal notices are recorded; the submit button text and the panel half are not; guess |
| `test_options_unpin_r901.py` | 90 | gap | none | unpinning the options tray; the dock is not recorded; the panel half stays |
| `test_connection_pill_says_what_is_wrong_r1023.py` | 82 | partial | vector:ui_live;vector:ui_status;vector:ui_i18n_runtime | pill states follow the live link; the words and the tooltip are not recorded; guess |
| `test_web_ui_options_dock_r819.py` | 50 | gap | none | the sticky options tray with its grip and scroll list is not recorded |
| `test_first_question_reaches_a_listening_page_r926.py` | 37 | partial | vector:ui_live;vector:ui_task_diff;vector:ui_board | new-task notice and read rules are recorded; the panel half stays; guess |
| `test_a_refused_request_does_not_freeze_the_page.py` | 31 | partial | vector:ui_board;vector:ui_live | sign-in guard and reload are recorded; the stale view and the status text are not; guess |
| `test_image_upload_shows_progress_and_failure_reasons_r1019.py` | 30 | partial | vector:ui_image_rules | failure reasons are recorded; progress strip and theme visibility are not |
| `test_feat_sse_status_indicator.py` | 26 | partial | vector:pages_templates;vector:ui_shell_ids;vector:ui_live | markup and live states are recorded; the pill words are not; guess |
| `test_feedback_textarea_height_r137.py` | 23 | gap | none | textarea height save and restore in localStorage is not recorded |
| `test_feat_mining8_ios_a2hs_hint.py` | 22 | gap | none | the iOS add-to-home-screen banner is not recorded |
| `test_countdown_changes_reach_other_clients_over_sse_r890.py` | 21 | partial | vector:ui_live;vector:sse_bus | poll fallback is recorded; the countdown field of task_changed is not named; guess |
| `test_http_error_body_classification_r725.py` | 21 | gap | none | classification of a failed submit by status code with a non-JSON body is not recorded |
| `test_closed_card_goes_away_when_the_service_is_back.py` | 20 | partial | vector:ui_answer;vector:ui_board;vector:ui_live | a live list ends the card; the stop and ask again flows are not named in the vectors; guess |
| `test_feat_mining3_placeholder.py` | 20 | partial | vector:tasks_schemas;vector:ui_wire | the field and its clamp are recorded; the textarea placeholder write is not; guess |
| `test_feat_mining6_freeze_countdown.py` | 16 | partial | vector:tasks_queue;vector:ui_board | queue freeze is recorded; the freeze route needs tasks-write; guess |
| `test_page_remembers_task_options_r929.py` | 15 | partial | vector:ui_answer;vector:ui_board | option sets per task are inputs of the answer; the page cache rules are not named; guess |
| `test_feat_classify_http_response_r294.py` | 14 | gap | none | HTTP status to message key choice of the page is not recorded |
| `test_multi_task_composer_isolation_r731.py` | 14 | partial | vector:ui_board;vector:ui_drafts | park and restore rules are recorded; guess |
| `test_textarea_height_is_saved_only_after_a_drag_r1036.py` | 14 | gap | none | textarea height save after a grip drag is not recorded |
| `test_feat_classify_http_5xx_subclass_r301.py` | 12 | gap | none | 502, 503 and 504 map to their own keys on the page; not recorded |
| `test_close_terminal_state_r713.py` | 10 | gap | none | the terminal card after Close is not recorded |
| `test_feat_classify_fetch_error_r289.py` | 10 | gap | none | five fetch error classes and their keys are not recorded |
| `test_feat_perf_audit_cycle3_anti_fouc.py` | 10 | partial | vector:pages_templates | the inline theme script text is recorded; its run in a browser is not |
| `test_bug5_init_resilience_and_online_recovery.py` | 9 | partial | vector:ui_live | poll and health recovery are recorded; init after failed fetches is not; guess |
| `test_first_paint_highlights_code_r806.py` | 9 | partial | vector:ui_render_passes | code block language is recorded; the highlight call at first paint is not |
| `test_answer_waits_for_image_compression_r947.py` | 6 | partial | vector:ui_answer;vector:ui_image_rules | the answer only sends compressed files; the wait is not named; guess |
| `test_feat_cr37_followups.py` | 6 | partial | vector:tasks_schemas;vector:ui_board | placeholder clamp is recorded in Python; the hidden textarea rule is not; guess |
| `test_image_upload_live_filelist_r736.py` | 5 | partial | vector:ui_image_rules | batch summary is recorded with a plain array; a live FileList that empties on input reset is not |
| `test_multi_task_refresh_state_r527.py` | 5 | partial | vector:ui_board;vector:ui_task_diff | list refresh state is recorded; stale DOM state is not named; guess |
| `test_web_task_switch_failure_r757.py` | 5 | partial | vector:ui_board | the switch lock is recorded; the failure message is not named; guess |
| `test_feat_image_upload_limits_consistency_r276.py` | 4 | partial | vector:ui_image_rules | page limits are recorded; the backend limits need the uploads slice |
| `test_image_compressed_after_a_task_switch_r945.py` | 4 | partial | vector:ui_image_rules;vector:ui_board | compression is recorded; the switch race is not named; guess |
| `test_multi_task_new_task_hint_xss_r452.py` | 4 | partial | vector:ui_task_diff | new-task hint text is recorded; DOM construction safety is not named; guess |
| `test_feat_classifier_i18n_resolution_r360.py` | 3 | gap | none | fetch error classes resolve to localized texts; not recorded |
| `test_image_preview_alt_text_r746.py` | 3 | gap | none | the preview alt is the raw file name; not recorded |
| `test_predefined_options_defaults_ui_r457.py` | 3 | partial | vector:mcp_options;vector:ui_answer;vector:ui_wire | option defaults on the server are recorded; the panel path stays; guess |
| `test_submit_clears_only_the_answer_r941.py` | 2 | partial | vector:ui_board;vector:ui_answer | the clear of answer boxes is not named; guess |

The last two columns come from a first pass that read test names and docstrings. Treat them as hints. About 1 row in 5 is wrong: the page vectors (`contract/vectors/ui_*.json`), the Rust tests of the five page crates and the browser scripts (`tools/browser/s*_*.mjs`, with the evidence pages in `docs/rust-rewrite/frontend/evidence/`) may lock more than the cells say. `docs/rust-rewrite/frontend/parity-checklist.md` lists rows of the page behavior, and `docs/rust-rewrite/frontend/features.md` says which feature each row belongs to. Read the evidence before you build a new lock.

## How to close one file

1. Read the Python test file in full and the old script it exercises (`src/ai_intervention_agent/static/js/`, `templates/web_ui.html`, `packages/vscode/` for the panel half, which stays unchanged: a case that is only about the VS Code panel has fate `keep` and status `n/a`, with the note "panel half"). List the behaviors that the cases lock. A parametrized test is one behavior with many inputs.
2. Find the Rust code that does it (`rg` in `crates/aiia-ui*`) and the lock that exists: a vector, a Rust test, a browser check. A lock is real only when you have seen it fail on a rule that you broke on purpose (the mutation check: break the rule in Rust, see the replay fail, restore it in the same command).
3. Close what is open with the lock that fits:
   - A **vector** (`tools/golden/js/<name>.mjs` records the old function with `tools/golden/js/_util.mjs`; `contract/vectors/ui_<name>.json`; a replay test in the crate's `tests/` with `aiia_contract::vectors`), when the behavior is a function of its inputs.
   - A **Rust host test** in the crate that owns the behavior, using its fakes (`seams.rs`, `tasks_sync/fakes.rs`, the `Browser` and `Dom` doubles), when it is state, timers or event order that the old script ran in a Node `vm`. It must make the same assertions as the Python test and name the Python test in a comment.
   - A **browser check** in the script of the slice that owns the behavior (or a new `tools/browser/g_page_d.mjs` that you add to `run-all.sh`), when it needs a layout engine: focus and Tab order, `inert`, IME composition, selection, scroll, the clipboard, notification permission, audio. It runs the same steps on the old page and on the Rust page and compares what a person sees (see `s5_composer.mjs` and `s9_settings.mjs` as models). Run it in Chromium and WebKit.
   - Status `n/a`, only for a case that locks nothing the port must keep: an import rule, a check of a source form, a test of another test, the VS Code panel half. Say which in the note.
4. When the Rust page does not do what the old page did, that is a finding. Fix the Rust page in the module that owns the behavior with a small change and a test that fails without it. If the fix is large, or it touches more than one slice, stop and write it under Open questions with the file and the case.
5. Count honestly. A file with 100 cases needs the input space of those 100 cases, not five samples. Read the parameter lists.
6. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-page-d.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock; use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` or `rust:<path>` joined with `;`; a browser check is `rust:tools/browser/<script>.mjs` with the row id in the note.
7. Commit after each file or small group, with the hooks on. Never `git commit --no-verify`.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Before your last commit run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aiia-ui -p aiia-ui-core -p aiia-ui-web -p aiia-ui-render -p aiia-ui-lottie -p aiia-types --no-fail-fast`, and the browser scripts that you changed in both engines. The machine is loaded by other workers, so a timing test can fail on a slow run: run a failing test again alone before you call it a failure. Run browser scripts one after the other, never in parallel: the oracle answers `429` to a client that asks too fast.

## Rules for this slice

- Do not edit the Python baseline `src/ai_intervention_agent/` (it is the oracle) or the extension `packages/vscode/`.
- Another job (`ui-size`) is making the page smaller at the same time. It changes the build settings, `Els::bind_in`, the Markdown pipeline and the JSON parsing of the page. Keep your edits of product code small and local, and do not touch those places. The size gate is not your concern.
- Do not bump the version. Never push. Do not touch the main checkout.
- Each long command runs with `timeout` (for example `timeout 1500`). Never start a command that waits for input. The contract harness claims server ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder. Undo each probe edit of product code with `git checkout -- <file>` in the same shell command that reads its result, and read `git diff --stat` before each commit.
- `AIIA_SLICE=gap-page-d tools/decide.sh ...` writes a row of the decision log `docs/rust-rewrite/decisions/gap-page-d.tsv`. Log each finding and each `n/a` rule that covers more than one file.
- Stop within 150 minutes. Do not start a command that runs longer than 10 minutes in the last 20 minutes. Commit, then write the report, even if a file is open.

## Report

Goal, what changed, the table of files with the status before and after, each finding (with what you did), the open items with the file and the reason, the checks you ran with their results, the branch and the last commit. Write the API page `docs/rust-rewrite/api/gap-page-d.md`: each file, the behaviors, the lock for each. Under 60 lines for the report.
