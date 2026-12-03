# Brief: finish the test gaps of the notification routes, Bark options and settings (third run: the open rows) (continuation)

Slice name: `gap-notify`. Branch: `rust-rewrite-gap-notify`. This continues `g-notify.md`. Read `g-notify.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Two runs ended on their time limits. The second run wrote 19 judgment rows (12 `covered`, 7 `partial`) and then wrote the locks for the 7 open files, but it ended before it compiled or ran most of them and before it updated the rows. The leftovers are committed in the WIP commit `git log --grep='wip(gap-notify)'`: the tests `tests/gap_notify_click_warning.rs`, `gap_notify_defaults_text.rs`, `gap_notify_health.rs`, `gap_notify_latency.rs`, `gap_notify_shutdown_race.rs`, `vectors_gap_notify_title.rs` with its recorder `tools/golden/vectors/gap_notify_title.py` and vector `contract/vectors/gap_notify_title.json`, `aiia-ui-core/tests/gap_notify_blank_bark_page.rs`, a change of the warning in `notify/providers/bark.rs` (it now logs the rendered template, as Python does) and the helper change in `tests/gap_notify_support/mod.rs`. None of it is known to compile. Step 1: `cargo test -p ai-intervention-agent --test gap_notify_click_warning --test gap_notify_defaults_text --test gap_notify_health --test gap_notify_latency --test gap_notify_shutdown_race --test vectors_gap_notify_title` and `cargo test -p aiia-ui-core --test gap_notify_blank_bark_page`; fix what fails (a failure that shows a difference from Python is a finding: fix Rust with a small change and a test, or list it as pending). Step 2: for each of the 7 files, compare the cases of the Python test with the locks, and update its judgment row to the status that is true. Step 3: close what is still open, the file with the most cases first. Step 4: the API page and the decision rows.

## Files that are left

7 files, 222 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_push_title_language_r830.py` | 126 | partial | vector:i18n; vector:notify_manager | titles are built by the new-task route; needs notify-send; guess |
| `test_blank_bark_url_means_the_default_on_both_pages_r1093.py` | 31 | partial | vector:ui_settings_rules; vector:notify_urls; vector:bark_options | page and panel rules are recorded; the get, update and test-bark routes need notify-settings and notify-send |
| `test_notification_health_streak_r145.py` | 25 | partial | vector:notify_manager | streak fields inside the system health route; needs system-obs |
| `test_notification_latency_histogram_r191.py` | 16 | partial | vector:notify_manager | bucket text in /api/system/metrics is not recorded; needs system-obs |
| `test_latency_invariant_r197.py` | 10 | partial | vector:notify_manager | histogram value in /api/system/metrics is not recorded; needs system-obs |
| `test_bark_click_url_mcp_path_r778.py` | 8 | partial | vector:notify_urls; vector:mcp_urls | base_url metadata of the new-task notification call; needs notify-send |
| `test_notification_shutdown_race_r114.py` | 6 | partial | vector:notify_manager; rust:crates/ai-intervention-agent/tests/notify_shutdown_wait.rs | race between a round and shutdown is not recorded; guess |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-notify.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-notify.md`. Log choices with `AIIA_SLICE=gap-notify tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
