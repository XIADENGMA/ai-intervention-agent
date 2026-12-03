# Brief PL-a: close the page test gaps of dialogs, focus, keys and the shortcut help

Slice name: `gap-page-a`. Branch: `rust-rewrite-gap-page-a`. Read `docs/rust-rewrite/worker-guide.md` first, then `docs/rust-rewrite/cutover/README.md`, then `docs/rust-rewrite/frontend/worker-guide-ui.md`.

## Goal

The Python tests below read or run the hand-written JavaScript of the old page. At the cutover that JavaScript goes, and so do the tests. The page is now Rust compiled to WebAssembly (crates `aiia-ui`, `aiia-ui-core`, `aiia-ui-web`, `aiia-ui-render`, `aiia-ui-lottie`). Each test locks something that the page must still do. A lock that nothing holds goes with the test. Your job gives every case of these 24 files (225 cases) a lock that runs against the Rust page, or records why a case needs none.

A test of the page JavaScript is one of two kinds. Some run the old script in Node and check what it does: the behavior is the oracle, and the old script is the oracle that records it. Others read the source text (`"inert" in source`, a regular expression on a function). A source-form check locks nothing that the Rust page must keep, unless the form stands for a behavior (a focus trap, a timer, an ARIA attribute). For those, read what the check protects and lock the behavior.

## Files (most cases first)

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_keyboard_shortcut_help_r144.py` | 31 | gap | none | the cheatsheet overlay (open, close, focus, content) is not recorded |
| `test_enter_shortcut_stays_out_of_dialogs_r1033.py` | 19 | partial | vector:ui_shortcuts;vector:ui_submit_mode | one aria-modal case is recorded; no vector holds a modal dialog state; guess |
| `test_dialogs_leave_ime_keys_alone_r1042.py` | 17 | gap | none | IME composition keys in the settings panel and the code dialog; no vector holds a modal dialog state |
| `test_page_keys_stay_out_of_dialogs_r1063.py` | 17 | partial | vector:ui_shortcuts | one aria-modal case is recorded; no vector holds a modal dialog state; guess |
| `test_feat_a11y_cycle1_kshelp_focus.py` | 16 | gap | none | focus handling of the cheatsheet overlay is not recorded |
| `test_modal_inert_nested_dialog_r732.py` | 14 | gap | none | open dialogs outside an inert subtree; no vector holds a modal dialog state |
| `test_shortcuts_notification_body_completeness_invariant_r228.py` | 11 | partial | vector:ui_shortcuts;vector:ui_i18n | the registry is recorded; the completeness of notifyBody is not; guess |
| `test_image_mime_whitelist_r122.py` | 10 | partial | vector:ui_image_rules | page whitelist is recorded; backend validator needs the uploads slice; the panel stays |
| `test_modal_not_self_inert_invariant_r244.py` | 10 | gap | none | open modals stay interactive under an inert background; not recorded |
| `test_feat_a11y_cycle8_image_modal_focus.py` | 9 | gap | none | focus return and Tab trap of the image modal are not recorded |
| `test_feat_a11y_cycle22_focus_capture_upgrade_r264.py` | 8 | gap | none | focus snapshot restore of the settings panel and code dialog; no vector holds a modal dialog state |
| `test_feat_settings_backdrop_close_r277.py` | 7 | gap | none | backdrop click closes the settings panel; no vector holds a modal dialog state |
| `test_feat_ux_cycle22_unify_help_entrypoints_r267.py` | 7 | gap | none | the two help entry points share one overlay; the overlay is not recorded |
| `test_feat_a11y_cycle23_escape_handler_delegation_r272.py` | 6 | partial | vector:ui_shortcuts | Escape closing a shown image modal is recorded; the own Escape handler of the settings panel is not |
| `test_image_modal_close_button_csp_r735.py` | 6 | partial | vector:pages_templates;vector:web_headers | markup and policy are recorded; the click wiring is not; guess |
| `test_modal_focus_trap_invariant_r238.py` | 6 | gap | none | Tab trap and focus return of modals; no vector holds a modal dialog state |
| `test_modal_inert_background_invariant_r240.py` | 6 | gap | none | inert background while a modal is open; no vector holds a modal dialog state |
| `test_web_dialog_errors_visible_r759.py` | 6 | gap | none | errors raised under an open modal are shown; no vector holds a modal dialog state |
| `test_help_hint_says_what_the_key_does_r959.py` | 5 | partial | vector:ui_shortcuts | hints of the registry are recorded; the settings panel text is not; guess |
| `test_late_clipboard_fills_the_paste_dialog_r956.py` | 5 | gap | none | late clipboard read fills the paste dialog; not recorded |
| `test_dialog_not_in_inert_subtree_invariant_r245.py` | 3 | gap | none | dialogs outside inert ancestors; no vector holds a modal dialog state |
| `test_ios_a2hs_hint_runtime_r452.py` | 3 | gap | none | iOS add-to-home-screen banner fallbacks; not recorded |
| `test_settings_manager_custom_sound_upload_runtime_r452.py` | 2 | gap | none | custom sound file input cleanup; not recorded |
| `test_keyboard_shortcut_help_focus_fallback_r452.py` | 1 | gap | none | focus fallback of the cheatsheet dialog; not recorded |

The last two columns come from a first pass that read test names and docstrings. Treat them as hints. About 1 row in 5 is wrong: the page vectors (`contract/vectors/ui_*.json`), the Rust tests of the five page crates and the browser scripts (`tools/browser/s*_*.mjs`, with the evidence pages in `docs/rust-rewrite/frontend/evidence/`) may lock more than the cells say. `docs/rust-rewrite/frontend/parity-checklist.md` lists rows of the page behavior, and `docs/rust-rewrite/frontend/features.md` says which feature each row belongs to. Read the evidence before you build a new lock.

## How to close one file

1. Read the Python test file in full and the old script it exercises (`src/ai_intervention_agent/static/js/`, `templates/web_ui.html`, `packages/vscode/` for the panel half, which stays unchanged: a case that is only about the VS Code panel has fate `keep` and status `n/a`, with the note "panel half"). List the behaviors that the cases lock. A parametrized test is one behavior with many inputs.
2. Find the Rust code that does it (`rg` in `crates/aiia-ui*`) and the lock that exists: a vector, a Rust test, a browser check. A lock is real only when you have seen it fail on a rule that you broke on purpose (the mutation check: break the rule in Rust, see the replay fail, restore it in the same command).
3. Close what is open with the lock that fits:
   - A **vector** (`tools/golden/js/<name>.mjs` records the old function with `tools/golden/js/_util.mjs`; `contract/vectors/ui_<name>.json`; a replay test in the crate's `tests/` with `aiia_contract::vectors`), when the behavior is a function of its inputs.
   - A **Rust host test** in the crate that owns the behavior, using its fakes (`seams.rs`, `tasks_sync/fakes.rs`, the `Browser` and `Dom` doubles), when it is state, timers or event order that the old script ran in a Node `vm`. It must make the same assertions as the Python test and name the Python test in a comment.
   - A **browser check** in the script of the slice that owns the behavior (or a new `tools/browser/g_page_a.mjs` that you add to `run-all.sh`), when it needs a layout engine: focus and Tab order, `inert`, IME composition, selection, scroll, the clipboard, notification permission, audio. It runs the same steps on the old page and on the Rust page and compares what a person sees (see `s5_composer.mjs` and `s9_settings.mjs` as models). Run it in Chromium and WebKit.
   - Status `n/a`, only for a case that locks nothing the port must keep: an import rule, a check of a source form, a test of another test, the VS Code panel half. Say which in the note.
4. When the Rust page does not do what the old page did, that is a finding. Fix the Rust page in the module that owns the behavior with a small change and a test that fails without it. If the fix is large, or it touches more than one slice, stop and write it under Open questions with the file and the case.
5. Count honestly. A file with 100 cases needs the input space of those 100 cases, not five samples. Read the parameter lists.
6. After each file, write its row to `docs/rust-rewrite/cutover/judgments.d/gap-page-a.tsv`. The file has the header of `judgments.tsv`. Copy the current row of `judgments.tsv` and change `status`, `covered_by`, `notes` and `seen_cases`. Never edit `judgments.tsv` itself. Use status `covered` only when every behavior of the file has a lock; use `partial` and say what is missing otherwise. Leave `fate` as it is. `covered_by` tokens are `scenario:<name>`, `mcp:<name>`, `vector:<stem>` or `rust:<path>` joined with `;`; a browser check is `rust:tools/browser/<script>.mjs` with the row id in the note.
7. Commit after each file or small group, with the hooks on. Never `git commit --no-verify`.

## Order and limits

Take the files in the order of the table. Do not spend more than 30 minutes on one file. When a file resists, write what blocks it in its row (`partial` or `gap`) and in the report, and go on.

Before your last commit run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aiia-ui -p aiia-ui-core -p aiia-ui-web -p aiia-ui-render -p aiia-ui-lottie -p aiia-types --no-fail-fast`, and the browser scripts that you changed in both engines. The machine is loaded by other workers, so a timing test can fail on a slow run: run a failing test again alone before you call it a failure. Run browser scripts one after the other, never in parallel: the oracle answers `429` to a client that asks too fast.

## Rules for this slice

- Do not edit the Python baseline `src/ai_intervention_agent/` (it is the oracle) or the extension `packages/vscode/`.
- Another job (`ui-size`) is making the page smaller at the same time. It changes the build settings, `Els::bind_in`, the Markdown pipeline and the JSON parsing of the page. Keep your edits of product code small and local, and do not touch those places. The size gate is not your concern.
- Do not bump the version. Never push. Do not touch the main checkout.
- Each long command runs with `timeout` (for example `timeout 1500`). Never start a command that waits for input. The contract harness claims server ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder. Undo each probe edit of product code with `git checkout -- <file>` in the same shell command that reads its result, and read `git diff --stat` before each commit.
- `AIIA_SLICE=gap-page-a tools/decide.sh ...` writes a row of the decision log `docs/rust-rewrite/decisions/gap-page-a.tsv`. Log each finding and each `n/a` rule that covers more than one file.
- Stop within 150 minutes. Do not start a command that runs longer than 10 minutes in the last 20 minutes. Commit, then write the report, even if a file is open.

## Report

Goal, what changed, the table of files with the status before and after, each finding (with what you did), the open items with the file and the reason, the checks you ran with their results, the branch and the last commit. Write the API page `docs/rust-rewrite/api/gap-page-a.md`: each file, the behaviors, the lock for each. Under 60 lines for the report.
