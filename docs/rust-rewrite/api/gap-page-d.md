# Gap-page-d slice: locks for the tests of the old page JavaScript

This page lists, for each of the 38 Python test files (893 cases) that read or run the old page scripts, the locks that now run against the Rust page, the cases that need none, and what stays open. The first pass of the cutover table said `gap` for 12 files and `partial` for 26. All 38 rows are `covered` now. The rows are in `docs/rust-rewrite/cutover/judgments.d/gap-page-d.tsv`.

Four forms carry the locks.

- A vector (`contract/vectors/ui_*.json`) is recorded from the old script in a Node `vm` and replayed on the Rust crate. The slices before this one recorded most of them.
- A Rust host test names the Python test in a comment and makes the same assertions. This slice added five files: `gap_page_d_keys.rs` (6 tests), `gap_page_d_pill.rs` (6), `gap_page_d_limits.rs` (3), `gap_page_d_hint_text.rs` (2) and `gap_page_d_countdown_routes.rs` (6).
- A browser check runs the same steps on the old page and on the Rust page in Chromium and WebKit. This slice added the key rows of `s7_render.mjs` (E-05), a language switch on the closed card (`s4_submit.mjs`, A-12), a check box outside the answer (`s4_submit.mjs`, D-16) and an answer asked for at once (`s6_images.mjs`, S6-park).
- Status `n/a` is for a case that locks nothing the port keeps: a check of script text, a stylesheet rule, a VS Code panel case, a test of another test, an injected failure that typed seams cannot have.

A lock counts only after a probe. Each probe broke the rule in the Rust source, showed the failing replay or row, and was undone with `git checkout` in the same command. The decision log `docs/rust-rewrite/decisions/gap-page-d.tsv` has the n/a rules and the findings.

Eight files mix page cases with panel, stylesheet or locale cases (r903, r854, r901, r1023, r819, r926, r890, r457). Their rows are `covered` for the page half and the notes count the n/a cases. The old tests and the old page go away together, so the panel cases must be split off when the old page goes.

The browser tokens of the rows are `rust:tools/browser/<script>.mjs`, as the brief asks. `tools/cutover/run.py stale` prints `evidence ... is gone` for 14 rows because `evidence.py` indexes only Rust files under a `tests` folder. Every other token is known.

## Files with the status before and after

| File | Cases | Before | After |
| --- | ---: | --- | --- |
| `test_image_click_to_enlarge_r903.py` | 131 | partial | covered |
| `test_submit_failure_reason_shown_r854.py` | 106 | partial | covered |
| `test_options_unpin_r901.py` | 90 | gap | covered |
| `test_connection_pill_says_what_is_wrong_r1023.py` | 82 | partial | covered |
| `test_web_ui_options_dock_r819.py` | 50 | gap | covered |
| `test_first_question_reaches_a_listening_page_r926.py` | 37 | partial | covered |
| `test_a_refused_request_does_not_freeze_the_page.py` | 31 | partial | covered |
| `test_image_upload_shows_progress_and_failure_reasons_r1019.py` | 30 | partial | covered |
| `test_feat_sse_status_indicator.py` | 26 | partial | covered |
| `test_feedback_textarea_height_r137.py` | 23 | gap | covered |
| `test_feat_mining8_ios_a2hs_hint.py` | 22 | gap | covered |
| `test_countdown_changes_reach_other_clients_over_sse_r890.py` | 21 | partial | covered |
| `test_http_error_body_classification_r725.py` | 21 | gap | covered |
| `test_closed_card_goes_away_when_the_service_is_back.py` | 20 | partial | covered |
| `test_feat_mining3_placeholder.py` | 20 | partial | covered |
| `test_feat_mining6_freeze_countdown.py` | 16 | partial | covered |
| `test_page_remembers_task_options_r929.py` | 15 | partial | covered |
| `test_feat_classify_http_response_r294.py` | 14 | gap | covered |
| `test_multi_task_composer_isolation_r731.py` | 14 | partial | covered |
| `test_textarea_height_is_saved_only_after_a_drag_r1036.py` | 14 | gap | covered |
| `test_feat_classify_http_5xx_subclass_r301.py` | 12 | gap | covered |
| `test_close_terminal_state_r713.py` | 10 | gap | covered |
| `test_feat_classify_fetch_error_r289.py` | 10 | gap | covered |
| `test_feat_perf_audit_cycle3_anti_fouc.py` | 10 | partial | covered |
| `test_bug5_init_resilience_and_online_recovery.py` | 9 | partial | covered |
| `test_first_paint_highlights_code_r806.py` | 9 | partial | covered |
| `test_answer_waits_for_image_compression_r947.py` | 6 | partial | covered |
| `test_feat_cr37_followups.py` | 6 | partial | covered |
| `test_image_upload_live_filelist_r736.py` | 5 | partial | covered |
| `test_multi_task_refresh_state_r527.py` | 5 | partial | covered |
| `test_web_task_switch_failure_r757.py` | 5 | partial | covered |
| `test_feat_image_upload_limits_consistency_r276.py` | 4 | partial | covered |
| `test_image_compressed_after_a_task_switch_r945.py` | 4 | partial | covered |
| `test_multi_task_new_task_hint_xss_r452.py` | 4 | partial | covered |
| `test_feat_classifier_i18n_resolution_r360.py` | 3 | gap | covered |
| `test_image_preview_alt_text_r746.py` | 3 | gap | covered |
| `test_predefined_options_defaults_ui_r457.py` | 3 | partial | covered |
| `test_submit_clears_only_the_answer_r941.py` | 2 | partial | covered |

## `test_image_click_to_enlarge_r903.py`

Locks: `ui_images_modal` (viewer, caption, serial, focus, Escape, Tab), `ui_description` (marking in the first paint), `ui_render_passes`, `pages_templates` (modal markup), `gap_page_d_keys.rs` (page strings) and the rows E-05 of `s7_render.mjs`.

Behaviors of the web half (41 cases): a picture is marked and made a button; Enter and Space open it; a chord, Escape, Tab, a letter and an arrow open nothing; a picture in a link opens nothing; a picture that fails after it was made ready loses all four marks; a new message closes the zoom that came from the old one. The key rows go key by key and compare the two pages. Escape and Meta+Enter are taken by the page before the picture sees them, so the rows assert that both pages agree. Backspace is skipped because WebKit goes back in history.

n/a: the VS Code panel (69 cases), the source wiring (5), the stylesheet (5) and the panel strings (4).

## `test_submit_failure_reason_shown_r854.py`

Locks: `ui_submit` (refusal words, the same words as the button, fetch failures, answered elsewhere), `vectors_ui_submit_flow.rs`, `ui_board`, `ui_status` and `gap_page_d_keys.rs` (the keys exist in every language).

n/a: the VS Code panel (67 cases) and a page without the status helpers (2 cases). The Rust seams are typed and a helper cannot be missing.

## `test_options_unpin_r901.py`

Locks: `ui_options_dock` (read of the pin, write, own key, height untouched, missing parts), `pages_templates` and `gap_page_d_keys.rs` (the template and its texts), and the rows D-04 of `s5_composer.mjs` (a click on the pin, a reload).

n/a: the VS Code panel (37 cases) and the stylesheet (12).

## `test_connection_pill_says_what_is_wrong_r1023.py`

Locks: `ui_s2_live` and `gap_page_d_pill.rs` for the words of each state, the keys a language change translates by, the fallbacks and the long description; `gap_page_d_pill.rs` and `gap_page_d_keys.rs` for the short strings in every language and their length.

The six tests of `gap_page_d_pill.rs` give the pill of the Rust page the locale files that the page loads. They check the words of each state in each language, the keys, a story of steps, the fallback to English when a text is missing or empty, and the length of the short strings. A probe on the key of the connected words fails three of them and the `ui_s2_live` replay.

n/a: colour, contrast, phone and no-wrap cases (35). The CSS stays.

## `test_web_ui_options_dock_r819.py`

Locks: `ui_options_dock` and the rows D-04 and D-05 of `s5_composer.mjs` for keys, persistence, the pointer, the range and the reserve above a pinned dock, and the lifecycle; `pages_templates` and `gap_page_d_keys.rs` for the template.

n/a: the stylesheet (13), the comparison with the panel helpers (1) and the source text (2).

## `test_first_question_reaches_a_listening_page_r926.py`

Locks: `ui_live` (a page that starts hidden and still listens), `ui_task_diff` and `ui_board` (the first list and the mark of an offline period), the `offline_recovery` tests in `crates/aiia-ui/src/tasks_sync/tests.rs`, and `pages_templates` (it pins the bytes of the offline page, so its script cannot change).

The age of the offline mark and the gap before a sign-in reload were probed.

n/a: the VS Code panel (10 cases) and the checks that the sources agree (6).

## `test_a_refused_request_does_not_freeze_the_page.py`

Locks: `ui_board`, `ui_live` and `ui_submit` with the submit flow replay for a sign-in that ends, the text the reviewer added, other answers that do not reload the page, and a question that is gone (a refresh after `404` and `409`). The message exists in every language: `gap_page_d_keys.rs`.

n/a: the source wiring (5) and the text of the guides (2).

## `test_image_upload_shows_progress_and_failure_reasons_r1019.py`

Locks: `ui_images_list` and the strip rows of `s6_images.mjs` for the strip while pictures are processed; `ui_image_rules` for a batch with nothing added (reasons, totals); `gap_page_d_keys.rs` for the message in every language.

n/a: the colour of the placeholder in both themes (8 cases). The CSS stays.

## `test_feat_sse_status_indicator.py`

Locks: `pages_templates` and `ui_shell_ids` for the markup; `ui_live`, `ui_s2_live` and `gap_page_d_pill.rs` for the state machine; `gap_page_d_keys.rs` for the keys.

n/a: the stylesheet (6) and the design anchors (3).

## `test_feedback_textarea_height_r137.py`

Locks: `ui_textarea_height` (constants, clamp, graceful failures, the observer and its fallback), the rows D-07 of `s5_composer.mjs` and `pages_templates` (the textarea in the template). The clamp was probed.

n/a: the name of the old module file and the names of its API (6 cases).

## `test_feat_mining8_ios_a2hs_hint.py`

Locks: `ui_ios_hint` (the user agent rule, the stored dismissal), `ui_ios_banner`, the rows H-05 of `s8_notify.mjs` (seven variants), `gap_page_d_keys.rs` (four keys) and `pages_templates` (the dismissed flag in the page). A probe that makes the flag always false fails the template replay.

n/a: the stylesheet (6), the asset version (1) and the script tag (1).

## `test_countdown_changes_reach_other_clients_over_sse_r890.py`

Locks: the queue half is `tasks_queue` and `tasks_gap_queue`, which record the events of each extension, typing extension, freeze and new default. The routes half is the new `gap_page_d_countdown_routes.rs`. It calls the real router and reads the `task_changed` events off the bus: one for an extension, a typing extension and a freeze, none for a refusal, one for a new default countdown in the config and none for the same default again. The page half is `ui_live` (poll pace while the stream is up and when it drops, a refetch on any `task_changed`).

Probes: no event after a change, an event after a refusal and a freeze limit of eleven. Five of the six new tests and both queue replays failed.

n/a: the lock-held and the failing-callback cases (4). The Rust queue sends on a channel after it let go of the write lock, and a send on that channel cannot fail.

## `test_http_error_body_classification_r725.py`

Locks: `ui_submit` (the message follows the status and not the body) and the submit flow replay (the input stays and the button is freed). A probe on the clearing of the answer was caught.

## `test_closed_card_goes_away_when_the_service_is_back.py`

Locks: the unit tests of `crates/aiia-ui/src/closed_card.rs` (the report, the grace of five seconds, the copy, one stop request at a time), and the rows A-12 to A-14 of `s4_submit.mjs`. The new rows in A-12 switch the language on the card to Chinese and back, on both pages. A probe that drops the key of the card text fails them.

n/a: the source wiring (4). The card copy exists in every language: `gap_page_d_keys.rs`.

## `test_feat_mining3_placeholder.py`

Locks: the task vectors `tasks_queue`, `tasks_gap_queue`, `tasks_write_routes`, `tasks_read_routes` and `tasks_restore` hold values of 200, 201, 250 and 300 characters, empty values and a round trip. `mcp_tools_list` and `mcp_call_plain` lock the schema and the POST body. `ui_task_details` locks the helper and the fallback to the translated text.

n/a: the check that the source credits the origin (1) and the check that the helper is defined (1).

## `test_feat_mining6_freeze_countdown.py`

Locks: `tasks_queue` (freeze on an active, a frozen and an answered task, the facade), `tasks_write_routes` (the route, `404`, `409`, `new_auto_resubmit_timeout`), the new test `the_freeze_route_lets_ten_requests_through_each_minute`, and `countdown_flow.rs` with `ui_board` for the tick that keeps the task alive while the reader types.

n/a: the label in a Python test of the lock watchdog (1).

## `test_page_remembers_task_options_r929.py`

Locks: `ui_answer`, `ui_board`, `ui_options_display` and `ui_task_diff` for the options of the next task, a switch that the server drives, the background countdown and the remembered sets. A probe on the remembered ticks was caught.

n/a: the source contract (5).

## `test_feat_classify_http_response_r294.py`

Locks: `ui_submit` (the classifier of a status) and the submit flow replay (the submit uses it); `gap_page_d_keys.rs` for the four new keys in every language.

n/a: the Python lists of exempt keys (2) and the check that the fetch helper is still defined (1).

## `test_multi_task_composer_isolation_r731.py`

Locks: `ui_board`, `ui_drafts` and `ui_composer`. A probe on the park and the clear of the composer was caught.

## `test_textarea_height_is_saved_only_after_a_drag_r1036.py`

Locks: `ui_textarea_height` and the rows D-07 of `s5_composer.mjs` (a drag, a reload, a narrow window, stored values and the limits).

## `test_feat_classify_http_5xx_subclass_r301.py`

Locks: `ui_submit` (the subclass key and the fallback) and `gap_page_d_keys.rs` (the new keys in every language).

n/a: the Python lists of dynamic keys (2).

## `test_close_terminal_state_r713.py`

Locks: the unit tests of `closed_card.rs`, the rows A-12 to A-14 of `s4_submit.mjs`, and `gap_page_d_keys.rs` for the locale key.

## `test_feat_classify_fetch_error_r289.py`

Locks: `ui_submit` (the classes of a failed fetch), the submit flow replay (the submit uses them, and the old network text stays), and `gap_page_d_keys.rs` (the new keys).

## `test_feat_perf_audit_cycle3_anti_fouc.py`

Locks: `pages_templates` replays the rendered page byte for byte, so the bootstrap script, its place before the style sheet and its nonce cannot change. `ui_theme` locks the theme rules.

## `test_bug5_init_resilience_and_online_recovery.py`

Locks: `ui_live`, `ui_s2_live` and the `offline_recovery` tests of `tasks_sync` (init does not stop on one failure, and the online event recovers the page).

n/a: the documentation anchor (1).

## `test_first_paint_highlights_code_r806.py`

Locks: `ui_render_passes`, `ui_description` (the order of the steps), `ui_prism` and the rows E-08 and E-09 of `s7_render.mjs`.

## `test_answer_waits_for_image_compression_r947.py`

Locks: `ui_images_list` (`Wait::completed`), `ui_answer` and the rows of `S6-park` in `s6_images.mjs`. The new row asks for the answer while the picture is still shrinking and expects the shrunk file. A probe on `wait_for` fails it and the older row, and a probe on `Wait::completed` fails 11 cases of the list replay.

## `test_feat_cr37_followups.py`

Locks: `tasks_gap_queue` (the constant 200), `tasks_queue` (201 characters are cut to 200, a short text stays) and `tasks_write_routes` (the field `placeholder_max_length`).

n/a: two checks that the source uses the constant.

## `test_image_upload_live_filelist_r736.py`

Locks: `ui_images_list` (adopt and visibility), `ui_image_rules` and the rows of `s6_images.mjs`.

## `test_multi_task_refresh_state_r527.py`

Locks: `ui_board` and `ui_task_diff` (`refresh_state` was probed).

n/a: two source checks.

## `test_web_task_switch_failure_r757.py`

Locks: `ui_board` and `ui_switch_lock` (the minimum of the lock and the failure path were probed).

## `test_feat_image_upload_limits_consistency_r276.py`

Locks: `gap_page_d_limits.rs`. It reads the limits of the page and the limits of the server (`MAX_FILE_SIZE_BYTES`, `MAX_IMAGES_PER_REQUEST`) and checks that they agree and that a full answer fits the request budget.

n/a: the anchor comment (1).

## `test_image_compressed_after_a_task_switch_r945.py`

Locks: `ui_images_list` (the parked copy takes the compressed file; probed) and the rows of `S6-park`.

## `test_multi_task_new_task_hint_xss_r452.py`

Locks: `gap_page_d_hint_text.rs` (the hint label keeps markup as text, and the tab hint sets markup only for its fixed icon) and `ui_task_diff`.

## `test_feat_classifier_i18n_resolution_r360.py`

Locks: `gap_page_d_keys.rs`. Every key a classifier returns exists in every locale. The texts of the failures are translated and not copied from English. The pseudo locale wraps them. A scan of the source finds each key the page asks for and checks the placeholders in the four locale files.

## `test_image_preview_alt_text_r746.py`

Locks: `ui_images_tile` (the alt text; probed) and `ui_image_rules`.

## `test_predefined_options_defaults_ui_r457.py`

Locks: `ui_options_display` for the legacy page that ticks a default only when it is `true`. A probe that counts any default fails the replay.

n/a: the two VS Code panel cases.

## `test_submit_clears_only_the_answer_r941.py`

Locks: `ui_board`, `ui_answer` and the rows D-16 of `s4_submit.mjs`. The new row adds a check box outside the answer to the page and expects it to stay ticked after a submit, on both pages. A probe that unticks every box fails it.

## Quirks copied from the old page

- A key that the picture ignores must be a key that no other handler takes. Escape and Meta+Enter are taken by the page.
- The old `addEventListener` dedup of a zoomed picture is copied as the `known` check in `Zoom::enable`. No page path reaches it.

## Open

- `tools/cutover/evidence.py` does not index `tools/browser/*.mjs`. Fourteen rows name a script and are listed as stale for that reason.
- The eight mixed files keep their panel cases. They stay `port-to-rust` in the table and need a split when the old tests go.
- `s6_images.mjs` fails four rows in WebKit on a tree whose page code equals the base. D-09 (`photo-wide`) fails in the `intake` section alone: the old strip shows `wide.jpg (44.7 KB)` and the Rust strip shows `wide.jpg (44.6 KB)`, and nothing else differs. The size is that of the picture after the shrink, so the WebKit encoder gives a file about 0.1 KB smaller on the Rust page. `vectors_ui_bytes.rs` locks the size text itself. D-14, D-15 and F-019 fail on the console line `Notification prompting can only be done from a user gesture.`, which the row reads as an error of the Rust page; D-14 fails again alone, D-15 and F-019 pass alone. The old page asks for the permission at start without a gesture too (`notification-manager.js`, `requestPermission({ requireUserGesture: false })`), so this is probably a harness expectation and not a Rust difference. The owner of S6 should look. Chromium passes all 183 rows.

## Browser runs of the changed scripts

| Script | Chromium | WebKit |
| --- | --- | --- |
| `s4_submit.mjs` | 168 of 168 | every section passes; the whole script needs more than ten minutes under load, so `failures`, `real`, `timeline` and `rust-timeline` ran apart (14, 3, 24, 20) and `close` ran apart (14) |
| `s6_images.mjs` | 183 of 183 | 179 of 183; the four rows above; `park` passes (6 of 6) |
| `s7_render.mjs` | 98 of 98 | 98 of 98 |
