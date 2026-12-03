# Test gaps: page, notifications, sound and copy buttons

Slice `gap-page-b`, branch `rust-rewrite-gap-page-b`. The slice adds no public API. It closes the page test gaps of 21 Python test files (488 cases) that read or run the old page scripts, which go away at the cutover.

A lock is a vector (`contract/vectors/ui_*`, recorded on the old script and replayed by a Rust test), a Rust test that names the Python test it locks, or a browser check that runs the same steps on the old page and on the Rust page in Chromium and WebKit. Each new lock failed when a rule was broken on purpose, and passed again when the rule came back. Locks that were there before are named as they are, and the decision log lists which of them were also broken once (`docs/rust-rewrite/decisions/gap-page-b.tsv`).

## New files

| File | What it is |
| --- | --- |
| `tools/golden/js/ui_gap_page_b.mjs` | Feeds the exact inputs of the Python tests through the old notification manager in the fake world of `_notify_world.mjs`. Writes `contract/vectors/ui_gap_page_b.json.gz`: 142 scenarios, the answer lists, 26 summaries and 8 user agents. |
| `crates/aiia-ui/tests/vectors_ui_notify.rs` | The scenario replay is shared now. A second test replays `ui_gap_page_b`. |
| `crates/aiia-ui-core/tests/vectors_ui_gap_page_b_rules.rs` | Replays the answer words, the summary cut and the Electron user agents. |
| `crates/aiia-ui-core/tests/gap_page_b_words.rs` | Locale, template, style sheet and constant checks of the Python tests. |
| `crates/aiia-ui-core/tests/gap_page_b_board.rs` | The new-task announcement on the board: one request, several, the debounce, the first snapshot. |
| `crates/aiia-ui-core/tests/gap_page_b_insert.rs` | The seven boxes and the three blank texts of r734. |
| `tools/browser/g_page_b.mjs` | The browser check. Sections `code`, `timers`, `tabs`, `submit`, `words`, `markup`, `held`. `run-all.sh` runs every `g_*.mjs` after the slice scripts. Each engine gets a site of its own, and section `held` starts one more with the language `auto`. |
| `crates/aiia-ui/src/settings/tests.rs` | Two tests of the LAN copy button added. |

## Findings

- Old page and Rust page agree in every case that the Python tests state. No product code changed.
- WebKit hands out live ranges. After the copy through a selection, neither page puts the page selection back (`getRangeAt` ranges follow the helper). The Python tests state the restore, and they run in a fake DOM where it works. `g_page_b.mjs` holds the Rust page to the old page in WebKit. A one-line change in `aiia-ui-web/src/clipboard.rs` (`clone_range` when saving) would likely fix both, and it would differ from the oracle.
- The accepted differences of S8 apply to some cases: raw templates, the title of a notification is always the product name, no JS globals, a send that cannot fail.

## `test_the_test_notification_says_what_happened_r1070.py` (147)

Covered. The 147 cases come from situations repeated for the source and the minified file and for the two buttons.

| Behavior | Lock |
| --- | --- |
| The answer of a test notification: delivered, denied, not asked, not asked by setting, insecure, unsupported, refused by the system, master switch off, desktop off with a sound that plays or fails, everything off, no texts | `ui_gap_page_b` scenarios `r1070/<situation>/answer` and `/button` |
| A reason from an earlier call does not leak into a later one | `r1070/reason_does_not_leak` |
| What an answer amounts to: lists of entries, only a real `true` is success, a hint that is not text, a failed desktop entry wins over a sound that played | `rules.describe` (11 lists), `vectors_ui_gap_page_b_rules.rs` |
| The last word of each button is true in every situation, sent is said once, a failure is an error and not a warning, the fallback warning comes first | the same scenarios, line by line |
| The sentence exists in every language, is not a copy, names what to check, has no placeholder | `gap_page_b_words.rs::the_sentence_of_a_test_that_showed_nothing_is_in_every_language` |
| Source forms, a non-answer, a send that throws | n/a: typed seams, the send cannot fail |

## `test_new_task_notification_summary_r831.py` (82)

Covered. Locks: `r831/*` scenarios, `rules.summarize` (26 raw prompts), `gap_page_b_board.rs` (10 tests).

- The words of one new request are the body, not translated, and beat the named sentence: `r831/words_*`.
- White space collapses and the cut at 100 code points: `r831/white_space_*`, `r831/cut_*`, `rules.summarize`.
- Blank or missing words fall back to the count or the named sentence: `r831/blank_*`, `r831/no_summary_*`.
- Several requests are counted whatever the summary says: `r831/several_count_whatever_the_summary_says`, `r831/three_with_ids`, `r831/count_zero`, `r831/count_missing`, and the board test `two_in_one_update_have_no_summary`.
- The page in front gets the hint and the insecure page shows the words in the toast: `r831/visible_page_gets_the_hint`, `r831/insecure_*`, `r831/settings_test_on_insecure_visible_page`.
- The event of the board: first words of the new request wherever the list puts it, none for an old one, none for an unchanged list or the first snapshot, two updates inside the debounce are one event without words, words of a pair never leak into a later request: `gap_page_b_board.rs`.
- n/a: the title that an event asks for (accepted S8 difference), prompts that are not text, source-form cases.

## `test_custom_sound_works_under_the_pages_csp_r1022.py` (33)

Covered. `r1022/*` scenarios (27): the upload decodes the exact bytes of the file, a long file is refused before anything is kept, a file that cannot be decoded is refused and nothing is kept, the stored sound decodes the exact bytes, stored nonsense and every non-base64 text are no sound, a new request plays the custom sound once, the sound-off and mute cases stay silent, the built-in sound by name still plays, the round trip. `vector:web_headers` holds the policy with `connect-src 'self'` and no `data:`.

## `test_copy_buttons_one_clipboard_path_r810.py` (29)

Covered. Browser rows `r808` and `r810` of `g_page_b.mjs`.

- The task helper: a working API alone, a refused write falls back, a clipboard object without `writeText` is missing, the copy runs inside the click, the helper is a read-only fixed text area off screen with its text selected, a failed copy leaves nothing, focus and selection come back. Nine clipboard and command cells run on the code button and on the label of a tab.
- The LAN button: copy and "Copied", labels, 1.5 s, no address copies nothing (`settings/tests.rs`, `s9_settings.mjs`). New: `two_copies_in_a_row_end_on_the_idle_label_whatever_each_result_was` (four pairs) and `the_copy_label_comes_back_in_the_language_of_the_moment`.
- n/a: the VS Code panel half (5, fate keep) and the source-form cases (6).

## `test_new_task_notification_language_r822.py` (26)

Covered. `r822/*` scenarios (13), `rules.summarize`, `gap_page_b_words.rs` (the named sentence takes the id, the English counts follow the locale, the translated sentences differ). The `text_or` helper keeps its contract: a translation wins, an empty answer or the key gives way to the fallback. n/a: the branch that has no i18n module, the sentences of the old script.

## `test_feat_custom_sound.py` (18)

Covered. Error codes, duration limit and dispatch: `r1022/*`, `r963/*`. Constants, MIME list, controls of the template, style sheet classes, reduced motion, locale keys: `gap_page_b_words.rs`. Wiring of the three events and the reset: tests of `settings/tests.rs` that were there before (`the_custom_sound_shows_what_the_browser_keeps`, `an_emptied_file_box_only_resets_itself`, `a_reset_keeps_the_bark_url_and_key_clears_the_sound_and_saves_and_sends`). n/a: the five public methods and the default parameter (source form).

## `test_bark_test_page_says_it_opened_r1030.py` (17)

Covered. Browser row B-09 of `s3_tabs.mjs` (every spelling of the marker, no toast for `0`). In-source tests of `tabs/mod.rs`: once, 4 s, waits for a late table, English after 5 s, no toast on an ordinary page. `gap_page_b_words.rs`: the words are in every language file and are English in English. n/a: a toast that throws, a page without a toast, the name of the key in the source.

## `test_feat_one_click_copy_taskid.py` (17) and `test_feat_mining2_session_link_copy.py` (13)

Covered. Rows `taskid` and `link` of `g_page_b.mjs` run a real double click and a real Shift double click on the label of a tab in five clipboard cells. They check what was written, the selection copy inside the double click, the flash (`copy-flash-ok` or `-err`, about 600 ms), the status words, that no double click reaches the document, that the page cancels the default action, and that a single click copies nothing. `s3_tabs.mjs` B-07 and B-10 hold the same on the old page. The cells assert the link text, the origin with `?task_id=` and the id. n/a: helper defined, exposed on `window`, uses `CSS.escape`, uses the URL API.

## `test_a_locked_audio_gives_up_and_unlocks_r1035.py` (16)

Covered. 16 scenarios `r1035/*`: a locked context gives up after 300 ms, an unused page is not asked to resume, a used one is, the first click unlocks, sounds given up do not play together at the click, a context that wakes in time plays, a running one plays at once, an interrupted one is resumed, a refused resume uses the audio element, the synth buffer plays only on a running context and a locked one holds nothing for the unlock, a key that does not count keeps the handlers, a resume that stays locked keeps them, a context that stops is unlocked by the next touch, a running page adds none.

## `test_copy_code_without_clipboard_api_r808.py` (13)

Covered. Row `r808`: nine cells (API works, refuses, throws, no `writeText`, none; command true, false, throws) on the code button of both pages. Each cell checks the result, the helper, the focus and the selection.

## `test_feat_notification_permission_three_layer_r317.py` (11)

Covered. Layer 1: `scenario:notify_settings_flags`, `vector:config_sections`. Layer 2: `vector:ui_settings_rules`. Layer 3: `ui_notify` scenarios `permission/*` and `init/auto_request_off`. The three cross-layer checks of names are n/a: one typed model.

## `test_notification_fallback_toast_invariant_r214.py` (10)

Covered. The fallback status is a warning in every scenario of `ui_gap_page_b` (77 lines, no `info`). `vector:ui_status` holds the 5 s warning toast. `gap_page_b_words.rs::the_five_fallback_sentences_are_in_both_languages_and_say_what_to_do` holds the locale parity, the actionable words and the lengths.

## `test_copy_button_label_i18n_r773.py` (9)

Covered. Row `r773` of `g_page_b.mjs` holds eight cases in Chromium and WebKit, on the old page and on the Rust page. `gap_page_b_words.rs` holds the ninth.

- A button built before the table arrives (3 cases, section `held`). The server language is `auto`, so the page carries no table and asks for the file of the language of the browser. `page.route` holds that request while the code block of a task is drawn. Both pages then show an empty label that is marked with `data-i18n`, and `data-i18n-aria-label` names the key. When the file is let through, the label and the name become the words of the language. A click says `Copied`, and the label comes back in words, never as a key. The section runs in `en` and in `zh-CN`, each with a browser of that language, so the held file is `en.json` or `zh-CN.json`. The Python case of the click registers the table and clicks with no translation pass. The page always runs the pass when the table arrives, so the check clicks after it.
- The label and the name follow a change of language, the feedback of a click is read at the click, a switch during the feedback leaves it alone, a failed copy names itself in words (section `words`, 4 cases).
- A label with markup is text in the idle, copied and failed states, and no element comes of it (section `markup`).
- The keys `page.copyCode`, `page.copied` and `page.copyFailed` exist in every language file: `gap_page_b_words.rs::every_language_has_the_copy_labels_and_the_copy_statuses`.

The accessible name of a button built before the table arrives is the key (`aria-label="page.copyCode"`) on both pages. The Python test states only the empty label and the `data-i18n-aria-label` binding. The Rust page copies the old page, and the check holds the two pages to each other.

## `test_notification_fallback_survives_page_order_r884.py` (8)

Covered. `r822/*_english`, `r822/*_empty_answer`, `r822/several_translated`: the English sentence for one and for several when the translation is missing or empty, a translation wins, the key is never the body. n/a: the three cases of script scope.

## `test_copy_button_feedback_timer_r744.py` (7)

Covered. Row `r744`: a second click starts the 2 s count again and the first timer never restores the label, a failure shows the error, a success right after it replaces the error, and the button goes back to idle. n/a: the VS Code panel half (4).

## `test_custom_sound_takes_m4a_as_browsers_report_it_r963.py` (7)

Covered. `r963/*` scenarios: each browser's own type for m4a, flac and wav variants, files by extension, refused files, the size limit. `gap_page_b_words.rs`: the upload hint and the error name every format in every language.

## `test_feat_copy_hint_tooltip.py` (7)

Covered. Row `hint`: the title is the id and the hint on a second line, the hint is kept in `data-copy-hint-suffix`, both pages agree. `s3_tabs.mjs` B-02: the tooltip follows the language. `gap_page_b_words.rs`: the hint is in every language and differs between them.

## `test_programmatic_textarea_writes_notify_r734.py` (7)

Covered. `gap_page_b_insert.rs`: seven boxes (box after, caret) and three blank texts. `s5_composer.mjs` D-29 and `ui_code_paste`: one bubbling `input`, and the counter follows an insert. Row `r734`: a send that works clears the box with no `input` event and the counter follows, a failed send keeps the text and the counter. `ui_submit`: a send for another task leaves the box alone. n/a: a page without the counter helper.

## `test_notification_electron_webview_fallback_r714.py` (6)

Covered. `rules.electron` (8 user agents), `r714/*` scenarios: Electron skips the service worker, other hosts use it, a notification that the listing does not show falls back to the page, a listing that throws counts as shown. n/a: the detector exists (source form).

## `test_notify_new_tasks_background_desktop.py` (5)

Covered. `background/*` scenarios: a hidden page and an unfocused visible page get a system notification, a focused page keeps the hint. `gap_page_b_board.rs`: the announcement. n/a: the source form and a document without focus members.

## Open questions

- WebKit: the page selection is lost after the copy through a selection, on both pages. Fix or accept.
- `run.py stale` reports every `rust:tools/browser/...` token as gone, because it indexes only paths with `/tests/`. Rows that cite an in-source test name it in the note.
- `task_diff::announced` keeps only open new tasks, and no test fails when the filter goes. None of the 21 files needs it. Add a closed new task to the `ui_task_diff` recorder.
