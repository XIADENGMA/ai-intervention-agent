# R1127 fixture index (docs only)

Source in the pack: `wip-main-pack/untracked/test_notification_text_has_no_markdown_r1127.py`.
Do not implement yet. Use this list when copying golden vectors into Rust unit tests.

Test methods (21):

- `test_the_names_are_unique`
- `test_each_input_of_a_group_says_what_the_table_says`
- `test_what_is_not_text_is_nothing`
- `test_it_needs_no_instance`
- `test_an_empty_or_blank_text_stays_blank`
- `test_the_private_use_marks_of_the_parser_cannot_be_forged`
- `test_hostile_input_returns_text_quickly`
- `test_the_words_are_plain_and_one_block`
- `test_the_cut_counts_the_words_left_after_the_markers_are_gone`
- `test_astral_characters_are_cut_by_code_point`
- `test_the_ellipsis_follows_the_raw_length_not_the_stripped_one`
- `test_a_marker_the_cut_left_open_does_not_reach_the_banner`
- `test_markup_alone_says_nothing`
- `test_plain_text_is_what_it_was`
- `test_the_method_still_runs_cut_out_of_its_class`
- `test_a_new_task_with_markdown_shows_plain_words`
- `test_the_return_value_carries_the_plain_words_too`
- `test_a_prompt_of_markup_alone_falls_back_to_the_named_request`
- `test_the_test_notification_of_the_settings_is_not_rewritten`
- `test_no_cjk_literal_in_the_rules_or_the_function`
- `test_the_comment_says_why_code_is_held_back`

Also keep the JS `stripMarkdown` implementation from `notification-manager.js` in the packed patch as the behaviour oracle beside these tests.

The full input/expected table is also serialised in `r1127-golden-extract.json` (154 rows across 9 groups).
