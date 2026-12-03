# Brief PL-b: close the page test gaps of notifications, sound and copy buttons

Slice name: `gap-page-b`. Branch: `rust-rewrite-gap-page-b`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`, then `docs/rust-rewrite/frontend/worker-guide-ui.md`.

## Goal

The Python tests below read or run the hand-written JavaScript of the old page. At the cutover that JavaScript goes, and so do the tests. The page is now Rust compiled to WebAssembly (crates `aiia-ui`, `aiia-ui-core`, `aiia-ui-web`, `aiia-ui-render`, `aiia-ui-lottie`). Each test locks something that the page must still do. A lock that nothing holds goes with the test. Your job gives every case of these 21 files (488 cases) a lock that runs against the Rust page, or records why a case needs none.

A test of the page JavaScript is one of two kinds. Some run the old script in Node and check what it does: the behavior is the oracle, and the old script is the oracle that records it. Others read the source text (`"inert" in source`, a regular expression on a function). A source-form check locks nothing that the Rust page must keep, unless the form stands for a behavior (a focus trap, a timer, an ARIA attribute). For those, read what the check protects and lock the behavior.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_the_test_notification_says_what_happened_r1070.py` | 147 | partial | vector:ui_settings_rules | Bark test outcome is recorded; desktop, sound and fallback outcomes are not |
| `test_new_task_notification_summary_r831.py` | 82 | partial | vector:ui_task_diff | summary and hint text are recorded; the desktop notification call is not |
| `test_custom_sound_works_under_the_pages_csp_r1022.py` | 33 | partial | vector:web_headers;vector:web_access | the policy is recorded; upload, store and decode of the sound are not; guess |
| `test_copy_buttons_one_clipboard_path_r810.py` | 29 | partial | vector:ui_render_passes | copy text per button is recorded; the clipboard path is not |
| `test_new_task_notification_language_r822.py` | 26 | partial | vector:ui_task_diff;vector:ui_i18n_runtime | summary text is recorded; the language of the desktop body is not; guess |
| `test_feat_custom_sound.py` | 18 | gap | none | custom sound upload, store and play contract is not recorded |
| `test_bark_test_page_says_it_opened_r1030.py` | 17 | gap | none | the localized opened toast on the page that a Bark test opens is not recorded |
| `test_feat_one_click_copy_taskid.py` | 17 | gap | none | double click on a task tab copies the id; not recorded |
| `test_a_locked_audio_gives_up_and_unlocks_r1035.py` | 16 | gap | none | locked audio context handling of the notification sound is not recorded |
| `test_copy_code_without_clipboard_api_r808.py` | 13 | gap | none | code copy without the clipboard API is not recorded |
| `test_feat_mining2_session_link_copy.py` | 13 | gap | none | task deep link copy helper and clipboard write are not recorded |
| `test_feat_notification_permission_three_layer_r317.py` | 11 | partial | vector:notify_models;vector:config_sections | the config flag is recorded; the browser permission gate is not; guess |
| `test_notification_fallback_toast_invariant_r214.py` | 10 | gap | none | toast on notification fallback is not recorded |
| `test_copy_button_label_i18n_r773.py` | 9 | gap | none | copy button label and failure text through i18n are not recorded |
| `test_notification_fallback_survives_page_order_r884.py` | 8 | gap | none | English fallback of the desktop notification text; not recorded |
| `test_copy_button_feedback_timer_r744.py` | 7 | gap | none | copy button feedback timers; not recorded |
| `test_custom_sound_takes_m4a_as_browsers_report_it_r963.py` | 7 | gap | none | sound MIME whitelist as browsers report it; not recorded |
| `test_feat_copy_hint_tooltip.py` | 7 | gap | none | task tab title hint for the deep link copy; not recorded |
| `test_programmatic_textarea_writes_notify_r734.py` | 7 | gap | none | programmatic writes to the answer box fire input listeners; not recorded |
| `test_notification_electron_webview_fallback_r714.py` | 6 | gap | none | fallback chain of system notifications on an Electron host; not recorded |
| `test_notify_new_tasks_background_desktop.py` | 5 | partial | vector:ui_task_diff | the new task diff is recorded; the desktop notification call is not |

The last two columns come from a first pass that read test names and docstrings. Treat them as hints. About 1 row in 5 is wrong: the page vectors (`contract/vectors/ui_*.json`), the Rust tests of the five page crates and the browser scripts (`tools/browser/s*_*.mjs`, with the evidence pages in `docs/rust-rewrite/frontend/evidence/`) may lock more than the cells say. `docs/rust-rewrite/frontend/parity-checklist.md` lists rows of the page behavior, and `docs/rust-rewrite/frontend/features.md` says which feature each row belongs to. Read the evidence before you build a new lock.

## How to close one file

1. Read the Python test file in full and the old script it exercises (`src/ai_intervention_agent/static/js/`, `templates/web_ui.html`, `packages/vscode/` for the panel half, which stays unchanged: a case that is only about the VS Code panel has fate `keep` and status `n/a`, with the note "panel half"). List the behaviors that the cases lock. A parametrized test is one behavior with many inputs.
2. Find the Rust code that does it (`rg` in `crates/aiia-ui*`) and the lock that exists: a vector, a Rust test, a browser check. A lock is real only when you have seen it fail on a rule that you broke on purpose (the mutation check: break the rule in Rust, see the replay fail, restore it in the same command).
3. Close what is open with the lock that fits:
   - A **vector** (`tools/golden/js/<name>.mjs` records the old function with `tools/golden/js/_util.mjs`; `contract/vectors/ui_<name>.json`; a replay test in the crate's `tests/` with `aiia_contract::vectors`), when the behavior is a function of its inputs.
   - A **Rust host test** in the crate that owns the behavior, using its fakes (`seams.rs`, `tasks_sync/fakes.rs`, the `Browser` and `Dom` doubles), when it is state, timers or event order that the old script ran in a Node `vm`. It must make the same assertions as the Python test and name the Python test in a comment.
   - A **browser check** in the script of the slice that owns the behavior (or a new `tools/browser/g_page_b.mjs` that you add to `run-all.sh`), when it needs a layout engine: focus and Tab order, `inert`, IME composition, selection, scroll, the clipboard, notification permission, audio. It runs the same steps on the old page and on the Rust page and compares what a person sees (see `s5_composer.mjs` and `s9_settings.mjs` as models). Run it in Chromium and WebKit.
   - Status `n/a`, only for a case that locks nothing the port must keep: an import rule, a check of a source form, a test of another test, the VS Code panel half. Say which in the note.
4. When the Rust page does not do what the old page did, that is a finding. Fix the Rust page in the module that owns the behavior with a small change and a test that fails without it. If the fix is large, or it touches more than one slice, stop and write it under Open questions with the file and the case.
5. Count honestly. A file with 100 cases needs the input space of those 100 cases, not five samples. Read the parameter lists.
6. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-page-b.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock; use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` or `rust:<path>` joined with `;`; a browser check is `rust:tools/browser/<script>.mjs` with the row id in the note.
7. Commit after each file or small group, with the hooks on. Never `git commit --no-verify`.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Before your last commit run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aiia-ui -p aiia-ui-core -p aiia-ui-web -p aiia-ui-render -p aiia-ui-lottie -p aiia-types --no-fail-fast`, and the browser scripts that you changed in both engines. The machine is loaded by other workers, so a timing test can fail on a slow run: run a failing test again alone before you call it a failure. Run browser scripts one after the other, never in parallel: the oracle answers `429` to a client that asks too fast.

## Rules for this slice

- Do not edit the Python baseline `src/ai_intervention_agent/` (it is the oracle) or the extension `packages/vscode/`.
- Another job (`ui-size`) is making the page smaller at the same time. It changes the build settings, `Els::bind_in`, the Markdown pipeline and the JSON parsing of the page. Keep your edits of product code small and local, and do not touch those places. The size gate is not your concern.
- Do not bump the version. Never push. Do not touch the main checkout.
- Each long command runs with `timeout` (for example `timeout 1500`). Never start a command that waits for input. The contract harness claims server ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder. Undo each probe edit of product code with `git checkout -- <file>` in the same shell command that reads its result, and read `git diff --stat` before each commit.
- `AIIA_SLICE=gap-page-b tools/decide.sh ...` writes a row of the decision log `docs/rust-rewrite/decisions/gap-page-b.tsv`. Log each finding and each `n/a` rule that covers more than one file.
- Stop within 150 minutes. Do not start a command that runs longer than 10 minutes in the last 20 minutes. Commit, then write the report, even if a file is open.

## Report

Goal, what changed, the table of files with the status before and after, each finding (with what you did), the open items with the file and the reason, the checks you ran with their results, the branch and the last commit. Write the API page `docs/rust-rewrite/api/gap-page-b.md`: each file, the behaviors, the lock for each. Under 60 lines for the report.
