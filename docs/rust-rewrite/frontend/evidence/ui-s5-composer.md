# Evidence: ui-s5-composer (slice S5)

Rows D-04 to D-08 and D-25 to D-30 of `parity-checklist.md`, checked in Chromium and WebKit
with `node tools/browser/s5_composer.mjs`.

The harness starts the Python oracle and the dev proxy of `tools/ui-dev/`. It opens the old page
(oracle, old scripts) and the Rust page (proxy, WASM build `f3cbdeb77319`) in one browser context. It
runs the same steps on both and compares what the row names. Playwright 1.64.0, headless,
viewport 1280 by 900, language `en`. The counter rows also run in `zh-CN` and `zh-TW`. The phone
view of D-28 is a mobile emulation of 390 by 700 with touch and a scale of 3. D-05 resizes the
window to phone sizes. Each pair of pages gets a fresh oracle, because the oracle lets one client
make 60 requests a minute.

Result: 761 checks, 383 in Chromium and 378 in WebKit. None fails. This is one run of the build
above, with every section. It takes about seven minutes on a loaded machine. Two merges of
`rust-rewrite` came in after the run (tasks-write and misc). The build after them has the same
version `f3cbdeb77319`, so the run holds for the last commit.

## Rows

| Row | What was compared | Chromium | WebKit |
| --- | --- | --- | --- |
| D-04 | Nine keys (the arrows with and without Shift, Page Up and Down, Home, End, Enter), a drag down and a drag up, a click with no move, a double click, the pin button twice, a height by key, unpin, reload. After each step both pages hold the same grip value, CSS variables, stored height and stored pin flag. The page also follows the rule that the test writes from the brief. Nothing is stored before the reader acts, and only the unpinned choice is stored. | 58 pass | 58 pass |
| D-05 | Windows 1280 by 500, 1280 by 700 and 1280 by 1100, and the phone windows 390 by 700 and 390 by 500. Both pages give the same range and variables. The top of the range is at most 70 percent of the window and at least 96 px. A pinned dock keeps its height and 16 px clear. | 12 pass | 12 pass |
| D-06 | Three option sets: defaults true then false, no defaults, and three defaults with a quote and an angle bracket. The recommended boxes are ticked. The markup and the marks are equal. The placeholder and its key are equal. A click on a label flips its box. The same options drawn again keep the tick of the reader. No console noise. | 24 pass | 24 pass |
| D-07 | A drag of the native grip. Both pages store the same height between 100 and 800 px. A reload gives it back and does not store it again. A narrow window stores nothing. Stored values 5000, 20, 312.5, a wrong schema, text that is not JSON and a string give 800px, 100px, 312.5px and three times no height. A change inside the limits is stored. | 16 pass | 16 pass |
| D-08 | Thirteen texts at a limit of 100 (empty, blank, trimmed, a line break counts two bytes, two and three byte letters, a letter beyond the first plane, a lone surrogate, 79 to 101 bytes), two larger limits, no limit, the class at 79, 80, 100 and 101 of 100, and six limits that are not whole numbers above zero. The text on the page is the same in both pages. In `zh-CN` and `zh-TW` five texts each, with no braces in the text. | 57 pass | 57 pass |
| D-25 | A bare slash lists every valid entry in the order of the catalogue. Filter, the arrow keys with wrap, Enter, Tab, Escape and the dismissal, undo after an accept (one `input` event), a word inside a text, selections, paths, a query of 64 and of 65 letters, hover, click, a press outside, focus loss, a hidden page, the scroll of the list. The request: its address, one request for many callers, an answer that is no list (500, garbage, null, empty, no skills), the back-off of 15 s, the freshness of 60 s, a time-out of 5 s. | 74 pass | 74 pass |
| D-26 | A composition that reads `/de` opens and filters the list. Keys with `isComposing` or the key code 229 do nothing. The list filters again as the composition goes on. Enter after the composition accepts. `compositionstart`, `compositionupdate`, `compositionend` and composing `input` events. In Chromium also a real composition (`Input.imeSetComposition`) with Enter during it. | 9 pass | 5 pass |
| D-27 | The platform key with Enter closes the list and does not take the key. | 2 pass | 2 pass |
| D-28 | The place of the list in five window sizes. A visual viewport that ends 30 px under the box, a keyboard that goes down, a scroll of the visual viewport, a visual viewport that hides the box. The same on a phone view. A row can be accepted there. | 15 pass | 15 pass |
| D-29 | Alt+C with fourteen clipboards and carets: fences of backticks that grow, line breaks before and after, CRLF, an emoji before the caret, a selection, a lone surrogate. One bubbling `input` event each. The toast says "Code inserted". The counter shows after an insert. With permission, Alt+C reads the real clipboard (Chromium only). | 31 pass | 30 pass |
| D-30 | Three blank clipboards. Ten ways a read fails, each with the hint key and text, the focus and the `inert` marks. Tab and Shift+Tab stay in the dialog. A composing Escape does nothing. Escape closes, clears and gives the focus back. A second open keeps the first place to return to. Close, cancel, backdrop and a click inside. Insert with no text, blank text and text. The platform key and Enter once, even held. A read of 0.9 s and of 1.8 s. Late texts and failures. A read in time. The toast says "Type some code first" for an empty insert. | 65 pass | 65 pass |
| teardown | After `teardown()` the page holds no listener, no timer and no resize observer. Each widget does nothing: the grip, the pin, the window size, the box height, the counter, the slash list, the insert button, a clipboard read and a catalogue that end late. | 20 pass | 20 pass |

## What the rows do not prove

- D-06 and D-27 name a submit. S4 has not landed, so the Rust page cannot send an answer. D-06
  checks the ticks that S4 will read from `#options-container`. D-27 checks that the list closes and
  that the key is left for the page. The old page sends one request and the Rust page none.
- Alt+C belongs to S4 (`handleGlobalKeydown`). The old page gets the key. The Rust page gets the
  call of `insert_code_from_clipboard`, which is what S4 will make of the key. The key binding, the
  rule for a held key and the rule for an open dialog are not covered here.
- Real input methods stay manual (row D-26). Chromium gets a composition from the DevTools protocol.
  WebKit gets the composition events from the test.
- A phone keyboard is a stand-in `visualViewport` that a step resizes. A test browser has no
  keyboard. The phone view itself is a mobile emulation with touch.
- The task, its options and its ticks come in through test exports, because S2 and S3 have not
  landed. A spacer stands in for the task text that S3 will draw, so the answer box sits at the same
  place in both pages. The old page draws the real task.
- The clock of the slash section is a stand-in that a step moves forward. The 15 s back-off and the
  60 s freshness do not wait. The 5 s time-out and the 1.5 s read time-out are real timers.
- The clipboard is a stand-in that is set on the page before its scripts run, and it reaches the
  old code and the Rust code alike. WebKit cannot grant the real clipboard, so that check runs in
  Chromium only.
- In WebKit the native Tab key skips buttons in both pages. The Tab trap is checked from the first
  and the last control, which the test focuses by script.
- The counter labels are compared in `en`, `zh-CN` and `zh-TW`. Other languages use the same code.

## Differences found

| Row | Difference | Cause | State |
| --- | --- | --- | --- |
| D-08 | The counter of the Rust page said `{{size}} bytes`. The old page said `5 bytes`. | The translator of the page hands a template back (`FlatCatalog::render` in `aiia-ui/src/i18n.rs`, S1). The first version of this test read the label through an export and so did not see it. | Fixed in `44e5c0c0`. `char_counter::translated_label` fills the size. A host test has nine labels. The test now reads the page. |
| D-25 | The list did not scroll to the active row. | The `wip` commit held a mutation of `reveal_row` that a check had left (`target.filter(\|_\| false)`). | Fixed in `93783a7f`, before the first run. |
| D-28 | Once, four checks failed in Chromium. `bottom` of the list was 365 px in the old page and 364 px in the Rust page. | The test put both answer boxes at a top of 541.5 px. `Math.round` rounds a half up, so 1/64 px of layout wobble moves the result by a pixel. Both pages follow the same rule. | Fixed in the test. It puts both boxes at the same whole pixel after the resize handlers have settled. |

## Mutations that the browser test caught

Three rules were broken in one build (version `0c70f34c6f26`). The sections `counter`, `code` and
`slash` ran in Chromium against it: 92 of 253 checks failed. The three files were put back with
`git checkout`. The next build had the version `f3cbdeb77319` again, so the tree is the one that
was committed.

| Break | Where | Checks that failed |
| --- | --- | --- |
| The counter shows the template as the translator gives it. | `char_counter::translated_label` | D-08: 42, every label that has a text, in `en`, `zh-CN` and `zh-TW`. D-29: 1. |
| The toast after an insert takes the text of another key. | `status.codeInserted` in `aiia_ui_core::code_paste` | D-29: 15. D-30: 29, because later snapshots carry the toast too. |
| The list does not scroll to the active row. | `slash_menu::reveal_row` | D-25: 5 (the scroll with 14 Down keys, Up keys, Up from the first row, and the bare slash). |

The failures are the differences that the break makes: `{{size}} bytes` against `5 bytes`, "Type some
code first" against "Code inserted", and a `scrollTop` of 0 against 525. The rules of the other
widgets are broken in the vector tests. Those breaks are the `mutation` rows of the decision log.

## Size

`cargo xtask build-ui` gives these sizes for the build `f3cbdeb77319`. The budget is 430,000 bytes
brotli, and `cargo xtask size-gate` passes.

| File | Raw | Brotli |
| --- | --- | --- |
| `boot.js` | 634 | 323 |
| `app.js` | 78,300 | 10,225 |
| `app_bg.wasm` | 594,362 | 200,015 |
| Total | 673,296 | 210,563 |

The same tree without the line of `composer-widgets` in `registry::INITS` gives 163,770 bytes
(`app.js` 8,793 and `app_bg.wasm` 154,654). So S5 adds 46,793 bytes brotli: 1,432 in `app.js` and
45,361 in the WASM file.

## Accepted differences

None fails a row. These differ from the old page. They are in the decision log
(`decisions/ui-s5-composer.tsv`) and in the API map.

| What | Old page | Rust page |
| --- | --- | --- |
| Listeners of the code dialog and of the place of the slash list | Added when the dialog or the list opens, removed when it closes. | Added once and gated. A guard must not drop the listener that closes the dialog from inside. |
| Console line of a failed clipboard read | `Clipboard read failed:` and the error object. | The same words and the name and message as one text. |
| Globals | `AIIA_FEEDBACK_OPTIONS_DOCK`, `AIIA_FEEDBACK_TEXTAREA_HEIGHT`, `AIIASlashCommands`, `AIIA_FEEDBACK_CHAR_COUNTER`. | None. The seams `OptionsView`, `CounterControl` and `CodeInsert` take their place. |
| Texts with `{{name}}` or a plural block | Rendered. | Raw until `Lookup::render` is connected. The counter fills its own size. No other S5 text has an argument. |

## Run it again

```sh
cargo xtask build-ui
node tools/browser/s5_composer.mjs                       # both engines, every section
node tools/browser/s5_composer.mjs --engine webkit --only counter,slash
```

The sections are `dock`, `options`, `height`, `counter`, `code`, `slash` and `teardown`. The report is
the file of `--out`. Each entry has the engine, the row, the name of the check, pass or fail, and
the detail. The harness needs Playwright 1.64.0 in `/private/tmp/aiia-pw` and `AIIA_ORACLE_PYTHON`.
Do not build while it runs, because it serves the files that the build writes.
