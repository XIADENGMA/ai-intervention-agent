# Brief: finish the test gaps of the copy, sound, notification and submit page (second run: the last file) (continuation)

Slice name: `gap-page-b`. Branch: `rust-rewrite-gap-page-b`. This continues `g-page-b.md`. Read `g-page-b.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

The first run ended on its time limit after it closed 20 of the 21 files; they are merged into `rust-rewrite` and folded into `judgments.tsv`. One file is left, `test_copy_button_label_i18n_r773.py` (9 cases). Row `r773` of `tools/browser/g_page_b.mjs` locks 6 cases (the label and the name follow a change of language, the click feedback is read at the click, a switch during the feedback leaves it alone, a failure names itself, a label with markup is text, the keys exist in every language). Three cases are not locked: they build the copy button before the locale arrives. Finish within 60 minutes.

## Files that are left

1 files, 9 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_copy_button_label_i18n_r773.py` | 9 | gap | none | copy button label and failure text through i18n are not recorded |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Extra

The first run wrote that the Rust page never builds a button without a table, because the server writes the page language into the page. That holds for a configured language only. `crates/ai-intervention-agent/src/assets/template.rs` `inline_locale_json` returns `None` for `auto`, so the page fetches `/static/locales/<lang>.json` and a code block can be rendered before the table arrives. Step 1: read the three Python cases (`HARNESS`, the cases that build the button with no locale) and the Rust path (`crates/aiia-ui/src/description/web/copy.rs`, `idle_html`, how the label is set again when the table arrives, `crates/aiia-ui/src/i18n.rs`). Step 2: add the three cases to `tools/browser/g_page_b.mjs` as new checks of row `r773`, run on the old page and on the Rust page: the language is `auto`, the request for the locale file is held with the route interception of Playwright (`page.route`), a task with a code block is shown, the button is read while the file is held (no raw key as text or as `aria-label`), then the file is released and the label and the `aria-label` become the words of the language. Step 3: if the Rust page differs from the old page (a raw key shows, or the label stays empty after the table arrived), that is a product bug: fix it in the Rust UI code, keep the page inside the size budget (`cargo xtask build-ui && cargo xtask size-gate`, budget 430,000 bytes, the page is 424,968) and add a mutation check. Step 4: write the judgment row (status `covered` only when all 9 cases have a lock that you saw fail on a rule broken on purpose, or a stated reason for each case that has none) and the paragraph in `api/gap-page-b.md`. Chromium and WebKit both.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-page-b.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-page-b.md`. Log choices with `AIIA_SLICE=gap-page-b tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
