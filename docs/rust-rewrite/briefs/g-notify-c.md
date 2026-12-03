# Brief: finish the test gaps of the notification routes, Bark options and settings (continuation)

Slice name: `gap-notify`. Branch: `rust-rewrite-gap-notify`. This continues `g-notify.md`. Read `g-notify.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

The first run ended on its 180 minute limit before it wrote any judgment row, any decision row or the API page. Its work is merged into the base and is in your tree: six commits of locks. They are the tests `crates/ai-intervention-agent/tests/gap_notify_*.rs` (Bark address whitespace, the config file that cannot take a change, route logs, the self-test, the test-bark route, the update routes), the vector tests `vectors_gap_notify_bark.rs` and `vectors_gap_notify_sweep.rs`, and their recorders `tools/golden/vectors/gap_notify_bark.py` and `gap_notify_sweep.py`. `git log rust-rewrite-gap-notify --format=%s | head` and the commit messages say which Python test files each lock covers. Step 1 of this run: for each of the 19 files, read the Python test, read the locks that exist now, and write the judgment row (`covered`, `partial` or `gap`) with the names of the locks. Step 2: close what is open, in the order of the table, the files with the most cases first. Step 3: write the API page and the decision rows. Do step 1 for all files before step 2, because the rows are what the inventory needs most.

## Files that are left

19 files, 1256 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_bark_options_r1095.py` | 695 | partial | vector:bark_options; vector:notify_bark_pure; vector:notify_bark_wire; vector:notify_providers | the settings route and the Test route are not recorded; needs notify-settings and notify-send |
| `test_push_title_language_r830.py` | 126 | partial | vector:i18n; vector:notify_manager | titles are built by the new-task route; needs notify-send; guess |
| `test_write_routes_unusable_values_r797.py` | 90 | gap | none | 400 answers of the notification and feedback config write routes; needs notify-settings |
| `test_bark_url_whitespace_r823.py` | 73 | partial | vector:notify_bark_pure; vector:notify_urls; vector:notify_bark_wire | Test route and update route cases are not recorded; needs notify-send |
| `test_notification_config_atomic_r790.py` | 68 | gap | none | a rejected update applies none of its fields; needs notify-settings |
| `test_config_routes_say_when_the_file_cannot_take_the_change_r1065.py` | 42 | gap | none | update routes report a config file that cannot be parsed; needs notify-settings |
| `test_blank_bark_url_means_the_default_on_both_pages_r1093.py` | 31 | partial | vector:ui_settings_rules; vector:notify_urls; vector:bark_options | page and panel rules are recorded; the get, update and test-bark routes need notify-settings and notify-send |
| `test_notification_health_streak_r145.py` | 25 | partial | vector:notify_manager | streak fields inside the system health route; needs system-obs |
| `test_bark_ignores_proxy_environment_r833.py` | 16 | gap | none | the Bark client must ignore HTTP proxy variables; no vector sets them |
| `test_notification_latency_histogram_r191.py` | 16 | partial | vector:notify_manager | bucket text in /api/system/metrics is not recorded; needs system-obs |
| `test_negative_countdown_turns_it_off_r972.py` | 12 | partial | vector:config_sections | update-feedback-config route case; needs notify-settings |
| `test_test_bark_closes_its_provider_r909.py` | 12 | gap | none | Test route closes its client after each press; needs notify-send |
| `test_latency_invariant_r197.py` | 10 | partial | vector:notify_manager | histogram value in /api/system/metrics is not recorded; needs system-obs |
| `test_bark_click_url_mcp_path_r778.py` | 8 | partial | vector:notify_urls; vector:mcp_urls | base_url metadata of the new-task notification call; needs notify-send |
| `test_self_test_reads_the_settings_r1108.py` | 8 | gap | none | self-test route judges by the file settings; needs notify-send |
| `test_test_bark_aiia_test_sentinel_r63a.py` | 8 | partial | vector:notify_template | end to end through POST /api/test-bark; needs notify-send |
| `test_notification_shutdown_race_r114.py` | 6 | partial | vector:notify_manager; rust:crates/ai-intervention-agent/tests/notify_shutdown_wait.rs | race between a round and shutdown is not recorded; guess |
| `test_reset_feedback_config_endpoint.py` | 6 | gap | none | POST /api/reset-feedback-config answers; needs notify-settings |
| `test_feedback_hot_reload.py` | 4 | gap | none | config hot update callbacks and the prompt defaults route; needs service-web and notify-settings |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-notify.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-notify.md`. Log choices with `AIIA_SLICE=gap-notify tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
