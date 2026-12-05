# Test gaps: page dialogs, focus, keys and the shortcut help

Slice `gap-page-a`, branch `rust-rewrite-gap-page-a`. The slice closes the test gaps of 24 Python test files (225 cases) about the dialogs of the page (settings, code paste, image view), their focus and inert marks, the keys that must stay out of a dialog, and the shortcut help sheet. It adds no public API and changes no product code. The Rust page had no difference from the old page in any of the 225 cases.

A lock is one of four things. A vector (`contract/vectors/ui_*`) is recorded on the old script and replayed by a Rust test. A host test is a Rust test with fakes that makes the assertions of the Python test and names it in a comment. A browser check is a row of `tools/browser/g_page_a.mjs` that runs the same steps on the old page and on the Rust page, compares what a person sees, and asserts the rule on the Rust page too. A case is `n/a` only when it reads the source form of an old script, a tag of the template or a Python file that versions a script, or when it belongs to the VS Code panel (`panel half`).

The count of 225 comes from `pytest --collect-only`, so a parameter list counts once for each value. 188 cases have a lock and 37 are `n/a`. All 24 files are `covered`.

## The browser script

`tools/browser/g_page_a.mjs` has eight rows. It starts the oracle and the proxy of `tools/ui-dev/lib.mjs`, opens both pages in one context, stubs the answers of the submit routes and counts what was sent. It runs in Chromium and WebKit one after the other, and `run-all.sh` runs it after the numbered scripts. A full run has 231 checks and takes about four minutes for each engine. Options: `--engine chromium|webkit`, `--only keys,ime,focus,inert,backdrop,markup,trap,help`, `--out FILE` for the report.

| Row | What it checks |
| --- | --- |
| `GPA-01` | The four keys of the page (platform key and Enter, Alt+C, platform key and U, Delete) do nothing behind the settings panel, the code box, the image view and the help sheet, and work again after the dialog closes. Mac and Windows keys. |
| `GPA-02` | Keys that an input method owns (three marks) leave Escape and Tab alone in the settings panel and the code box. The same key with no mark does its work. |
| `GPA-03` | The focus goes back to what opened a dialog, to the fallback when that element is gone (`#settings-btn`, `#feedback-text`), and to the right opener at a second opening. |
| `GPA-04` | What is inert behind an open dialog and what is not, in three shapes of the page (the real template, a nested dialog, a dialog outside the container), and after it closes. An inert property that throws falls back to the attribute. |
| `GPA-05` | A click on the backdrop closes the settings panel, the code box and the image view. A click inside does not. |
| `GPA-06` | The image view has no inline handler and one labelled close button. Three openings leave one listener. A page with no close button still closes on the backdrop. |
| `GPA-07` | Tab and Shift+Tab stay in the dialog and never reach a hidden control (settings, code, image). |
| `GPA-08` | The sheet opens by `?` although a handler stops the key at the target. It takes the focus when `focus({ preventScroll })` throws. A second opener while it is open leaves one sheet. Two openers in a row each get the focus back. A Tab after the sheet moves on. The shortcut prints nothing. |

WebKit does not move the focus to buttons and boxes with Tab unless the person turns that on. The trap never sees Tab at the true last control, and the focus walks out of the settings panel on the old page too. `GPA-07` asserts "stays inside" in Chromium and in Firefox, which both Tab to buttons and boxes (`docs/rust-rewrite/evidence/final/firefox/probes/tabs.out.txt`). In WebKit the two pages must still walk alike.

## Findings

- The settings backdrop has two handlers on the old page: one on the panel, guarded by `dataset.aiiaBackdropWired`, and one on the document. A click on the backdrop runs `hideSettings` twice. The second run finds no saved opener and puts the focus on `#settings-btn`, even when another element opened the panel. The Rust page keeps this. `GPA-03` has the backdrop case.
- The page handler cancels Escape and the send key behind a dialog even when the key carries an input-method mark. It leaves Tab alone. The Rust handler does the same, and `GPA-02` records it.
- The platform key and `/` is handled in the bubble phase and `?` in the capture phase. A handler that stops the key at the target stops the first and not the second. Both pages agree (`GPA-08`).
- The image view sets no inert mark on the page. Both pages agree (`GPA-04`).
- `showHelp` of the old script has a fallback that prints a table and sends a notification. The Rust page always has the sheet, so it has no fallback. `shortcuts.notifyBody` stays in the locale files, and no Rust code reads it. A host test keeps its text complete.
- A rejected custom sound save and a thrown one are one case in Rust (`Result`), so one host test holds both Python cases.

## `test_keyboard_shortcut_help_r144.py` (31 cases)

Locks: the constants, the table and the text-only construction in `gap_page_a_static.rs`. The locale keys and the CSS rules of the sheet in the same file. The typing targets, the trigger rules and the fallback texts in `vector:ui_shortcut_help`. The capture listener in `GPA-08`, and the open and close of the sheet in `D-24` of `s10_theme.mjs`. 17 cases have a lock. 14 are `n/a` because they read the source form: the file and its IIFE (2), the six names of the API object (6), the script tag with `defer` and a nonce (2), the version key of the template context (1) and the three `innerHTML` checks (3). The file is `covered`.

## `test_enter_shortcut_stays_out_of_dialogs_r1033.py` (19 cases)

Locks: `gap_page_a_keys.rs` for the page handler on three platforms, the code box handler on three platforms and the ten single cases. The registry in `shortcuts_ui.rs` (`the_registered_send_key_clicks_once_a_dialog_is_gone_and_is_taken_behind_one`). `GPA-01` for the real keys behind each dialog. The one `n/a` case counts one selector in two old files, and Rust has the one constant `OPEN_MODAL_SELECTOR`. The file is `covered`.

## `test_dialogs_leave_ime_keys_alone_r1042.py` (17 cases)

Locks: `settings/tests.rs` for the panel (every mark leaves Escape and Tab to the input method, ordinary keys close and trap, the next plain keys work). `gap_page_a_keys.rs` for the code box on three platforms and three marks. `GPA-02` for the real events in both dialogs. The file is `covered`.

## `test_page_keys_stay_out_of_dialogs_r1063.py` (17 cases)

Locks: `gap_page_a_keys.rs` for Delete, Option+C, the upload key and the paste on three platforms, and for the field and empty strip cases. `GPA-01` for four dialogs. The Python test runs `app.js` and the build `app.min.js`. The Rust page has one source, so each platform is one case. The file is `covered`.

## `test_feat_a11y_cycle1_kshelp_focus.py` (16 cases)

Locks: `D-24` of `s10_theme.mjs` (the inert children of `.container`, the focus on the card, Tab and Shift+Tab, the focus back at Escape) and `GPA-08` (the focus noted before the sheet is built, a second opening, a Tab after the sheet). `vector:ui_shortcut_help` holds the Tab rule. 11 cases have a lock. 5 are `n/a` because they read the source form: the variable of the opener (2), the function of the Tab handler, the test hooks of the script and the attribute fallback of `_safelySetInert`. The file is `covered`.

## `test_modal_inert_nested_dialog_r732.py` (14 cases)

Locks: `GPA-04`, which runs the settings helper and the code box helper on the real template, on a nested tree and on a dialog outside the container, opens and closes each, and checks that the dialog and its path stay interactive and nothing stays inert. `vector:ui_code_paste` holds the targets of the code box on four layouts. The file is `covered`.

## `test_shortcuts_notification_body_completeness_invariant_r228.py` (11 cases)

Locks: `the_notify_body_of_both_languages_is_complete` and `the_notify_body_check_sees_each_fault` in `gap_page_a_static.rs`. They check both languages for every binding, the console, the `{{mod}}` placeholder and the length. One case reads the fallback of `showHelp`, which the Rust page does not have, so it is `n/a`. The file is `covered`.

## `test_image_mime_whitelist_r122.py` (10 cases)

Locks: the page whitelist in `gap_page_a_static.rs` (the list, no SVG, the `image/jpg` alias), `vector:ui_image_rules`, and the backend in `gap_page_a_svg.rs` and `vector:uploads_validator`. `image-upload.js` and `validation-utils.js` are one constant in Rust. The three cases of `webview-ui.js` are the VS Code panel half and are `n/a`. The file is `covered`.

## `test_modal_not_self_inert_invariant_r244.py` (10 cases)

Locks: `GPA-04` (the helper skips the open dialog, open and close paths use it, the container itself is never inert) and `vector:ui_code_paste`. Two cases check that the helper exists in a file and are `n/a`. The file is `covered`.

## `test_feat_a11y_cycle8_image_modal_focus.py` (9 cases)

Locks: `GPA-03` (the focus goes back to the thumbnail), `GPA-06` (three openings leave one listener), `GPA-07` (Tab stays on the close button), and `vector:ui_images_modal` (Tab and Shift+Tab, keys after close). Three cases check that a function or a variable exists and are `n/a`. The file is `covered`.

## `test_feat_a11y_cycle22_focus_capture_upgrade_r264.py` (8 cases)

Locks: `GPA-03` for the settings panel and the code box (the opener, a detached opener, the fallback, a second opening), `vector:ui_code_paste` (the active element in the snapshot) and `settings/tests.rs`. One case checks the state variable and is `n/a`. The file is `covered`.

## `test_feat_settings_backdrop_close_r277.py` (7 cases)

Locks: `GPA-05` for the three dialogs. A click inside stays open, a click on the backdrop closes through the canonical close, and the second click works too. The case of `dataset.aiiaBackdropWired` is `n/a` (source form). The old page has a second handler on the document anyway (see Findings). The file is `covered`.

## `test_feat_ux_cycle22_unify_help_entrypoints_r267.py` (7 cases)

Locks: `the_table_has_the_system_shortcuts` and the other table tests in `gap_page_a_static.rs`, `D-24` (the seam of the platform key and `/` opens the same sheet) and `GPA-08`. The two cases of the literal branches of `_resolveShortcutLabel` are `n/a` (source form). The file is `covered`.

## `test_feat_a11y_cycle23_escape_handler_delegation_r272.py` (6 cases)

Locks: `vector:ui_shortcuts` (Escape closes a shown image view and returns), `vector:ui_images_modal`, `settings/tests.rs` (the panel closes itself), `GPA-06` and `GPA-03` on the real page. The `typeof` guard and the fallback branch are `n/a`: the viewer seam always exists in Rust. The file is `covered`.

## `test_image_modal_close_button_csp_r735.py` (6 cases)

Locks: `GPA-06` (no inline handler on the page, one labelled button in the dialog, one close for each path, one listener after three openings, and a page with no close button that still closes on the backdrop), `GPA-03` (the focus goes back), `vector:pages_templates` and `vector:web_headers`. The file is `covered`.

## `test_modal_focus_trap_invariant_r238.py` (6 cases)

Locks: `GPA-07` (real Tab keys, with controls that are hidden or have a hidden parent), `GPA-03` (the focus goes back), `vector:ui_settings_dialog` (the Tab selector is equal to the old one), `vector:ui_code_paste` and `settings/tests.rs`. The file is `covered`.

## `test_modal_inert_background_invariant_r240.py` (6 cases)

Locks: `GPA-04` (the siblings are inert while the panel or the code box is open and free after it, and an inert property that throws falls back to the attribute) and `vector:ui_code_paste`. The file is `covered`.

## `test_web_dialog_errors_visible_r759.py` (6 cases)

Locks: `vector:ui_status` (181 scenarios with a dialog open or closed, the duration of an error, the dropped info) and its toast style test (`width: max-content`, the maximum width). The file is `covered`.

## `test_help_hint_says_what_the_key_does_r959.py` (5 cases)

Locks: `the_settings_hint_says_what_the_key_does_in_every_language`, `the_subtitle_of_the_cheat_sheet_names_both_ways_to_open_it` and `the_table_lists_the_slash_binding_as_a_row` in `gap_page_a_static.rs`. The real keys in a text box and on the page in `D-22` and `D-23` of `s4_submit.mjs` and in `GPA-08` (the shortcut prints nothing). The file is `covered`.

## `test_late_clipboard_fills_the_paste_dialog_r956.py` (5 cases)

Locks: `vector:ui_code_paste` (a late read fills an empty open box, keeps what was typed, ignores a closed box, ignores blank text, and a timely read goes straight into the answer). The file is `covered`.

## `test_dialog_not_in_inert_subtree_invariant_r245.py` (3 cases)

Locks: `GPA-04` (the dialogs of the real template stay interactive with the page behind them inert). Two cases check that the helper exists and are `n/a`. The file is `covered`.

## `test_ios_a2hs_hint_runtime_r452.py` (3 cases)

Locks: `vector:ui_ios_banner` (198 scripts) and the host tests of `ios_hint/mod.rs`. The banner shows without `requestAnimationFrame`, the dismiss persists and removes the banner without `Element.remove`, and the labels prefer the page namespace. The file is `covered`.

## `test_settings_manager_custom_sound_upload_runtime_r452.py` (2 cases)

Lock: `a_save_that_fails_still_empties_the_file_box_and_says_generic` in `settings/tests.rs`. A save that fails empties the file box and says the generic text. Python has two cases (a rejected save and a thrown one). Rust has one error path. The file is `covered`.

## `test_keyboard_shortcut_help_focus_fallback_r452.py` (1 case)

Lock: `GPA-08` (the card takes the focus when `focus({ preventScroll })` throws). The file is `covered`.

## Mutation checks

A lock counts only after the rule was broken in Rust, the test failed, and the file was restored in the same command. Each break below was seen to fail:

- Settings panel: the input-method check, the error path of the sound picker (host tests).
- Page keys: Delete behind a dialog, the `prevented` flag, the code box key code 229, the composition flag, the held key, the platform key (host tests).
- Static files: the `{{mod}}` placeholder, the card rule of the CSS, the 480 pixel rule, the table, the whitelist, the locale keys, the notify body (host tests).
- Backend: an SVG entry in the table, an SVG that the sniff accepts.
- Image view and code box: the modal rules, the late clipboard, the iOS banner, the status line and its toast style (vectors).
- Shortcut help vector: the platform label, the echoed key, a typing target, the alt key, Esc, the Tab rule.
- Registry: the send key ignores an open dialog (`shortcuts_ui.rs`).
- Browser rows: two batches of breaks in the page code, each seen to fail in Chromium and restored with `git checkout`. The batches broke `modal_open` of the real DOM (`GPA-01`), the composition flag of the settings panel and of the code box (`GPA-02`), the focus fallback of the settings panel and of the code box (`GPA-03`), the nested walk of the settings panel and the inert mark of the code box (`GPA-04`), the backdrop target test (`GPA-05`), an inline handler in the template (`GPA-06`), the backdrop of a view with no close button (`GPA-06`), the visibility test of the Tab ring (`GPA-07`), the capture phase of the `?` listener and the guard of a second opening (`GPA-08`).
