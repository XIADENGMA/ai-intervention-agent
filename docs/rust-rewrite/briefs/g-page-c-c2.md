# Brief: finish the test gaps of settings, language, theme and prompt switching (second run: the last three files) (continuation)

Slice name: `gap-page-c`. Branch: `rust-rewrite-gap-page-c`. This continues `g-page-c.md`. Read `g-page-c.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

The first run closed 14 of the 16 files of `g-page-c.md` and merged. The two files below it were left partial and a third file (`test_language_route_says_when_the_file_cannot_take_the_change_r1069.py`, from `g-routes.md`) joins them: its route half and its locale keys are locked, and the 40 cases of the language save queue of the page have no Rust lock. Read the rows of these files in `docs/rust-rewrite/cutover/judgments.tsv` first: they say what is locked and what is left. For `test_prompt_switching_r1099.py` 138 cases are locked and 72 are open. For `test_bark_loopback_pwa_redirect_r42.py` 31 cases are open. Close what is left, one judgment row per file (replace the old row by a new row in `judgments.d/gap-page-c.tsv`; a row for a file that is already in the overlay replaces it).

## Files that are left

3 files, 348 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_prompt_switching_r1099.py` | 226 | partial | vector:config_prompts;vector:mcp_prompts;vector:ui_answer | round sentence rules are recorded for Python and the resubmit prompt; use by the page and panel is not; guess |
| `test_bark_loopback_pwa_redirect_r42.py` | 40 | partial | vector:ui_settings_rules;vector:notify_urls | URL rules are recorded; the loopback hint on the page is not; the panel half stays |
| `test_language_route_says_when_the_file_cannot_take_the_change_r1069.py` | 82 | partial | vector:ui_i18n_runtime; vector:ui_settings_rules | page half of the language save is recorded; persisted false from POST /api/update-language is in the misc slice |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-page-c.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-page-c.md`. Log choices with `AIIA_SLICE=gap-page-c tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
