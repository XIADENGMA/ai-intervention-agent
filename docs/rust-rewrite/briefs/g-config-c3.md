# Brief: finish the test gaps of the config manager and the Web UI config routes (fourth run: the two big files) (continuation)

Slice name: `gap-config`. Branch: `rust-rewrite-gap-config`. This continues `g-config-c2.md`. Read `g-config-c2.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Three runs ended on their time limits. Eleven of the 13 files are `covered`. Two are `partial`, with the open parts named in their rows (`judgments.d/gap-config.tsv`). `test_config_manager.py`: the one open case was `test_first_write_fails_then_fallback_succeeds`, and the last run added `tests/config_first_run_fallback.rs` for it: check that the row says what is true now. `test_web_ui_config.py`: 41 route-level cases (tasks, static, notify, close) are matched to scenarios by class only. Step 1: list the 41 cases by name from the Python file, and for each one name the scenario, vector or Rust test that holds the same assertion, or write the lock. Do not match by class. Step 2: write the final rows (`covered` only with every case named; `partial` with the cases that are open). Step 3: the API page. Finish within 60 minutes.

## Files that are left

2 files, 465 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_web_ui_config.py` | 247 | partial | vector:config_sections; vector:config_network; vector:mcp_settings | WebUIConfig is covered; the route and API integration cases are not |
| `test_config_manager.py` | 218 | partial | vector:config_manager; vector:config_paths; vector:config_netsec; vector:config_sections | lock and thread-safety cases have no vector, timers and threads are faked |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-config.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-config.md`. Log choices with `AIIA_SLICE=gap-config tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
