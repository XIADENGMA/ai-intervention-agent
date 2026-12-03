# Evidence: ui-s7-render (slice S7)

Rows E-01 to E-12 of `parity-checklist.md`, the load of the task details and the teardown guards,
checked in Chromium and WebKit with `node tools/browser/s7_render.mjs`.

The harness starts the Python oracle and the dev proxy of `tools/ui-dev/`. It opens the old page
(oracle, old scripts) and the Rust page (proxy, WASM build `effae926464e`) in one browser context
each. It runs the same steps on both and compares what the row names. The DOM comparison is the
loose one of `crates/aiia-ui-render/tests/common/mod.rs`: white space between blocks does not
count. Playwright 1.64.0, headless, viewport 1280 by 900, language `en`.

Result: 176 checks, 88 in each engine. None fails.

## Rows

| Row | What was compared | Checks per engine | Chromium | WebKit |
| --- | --- | --- | --- | --- |
| E-01 | The 115 prompts of the corpus, each painted into its own box through `renderMarkdownContent` on the old page and the `Render` seam on the Rust page. 76 give the same tree, 38 give the same tree apart from white space between blocks, 1 is accepted (`edge:html_entities`), 0 differ. The Rust page logs no error or warning that the old page does not log. | 2 | pass | pass |
| E-02 | `<img src=x onerror=alert(1)>`, `<script>`, `<br>` and the three together. Same DOM as the oracle. The image and the script are text, the `<br>` is one line break, and no alert or handler runs. | 8 | pass | pass |
| E-03 | Links with `http`, `https`, `mailto`, `tel`, `#`, `javascript:` and `data:`, and the mixed and obfuscated forms (a tab inside the word `javascript`, `vbscript:`). Same DOM. The first five are links and the rest are text. External links have `target="_blank"` and `rel="noopener noreferrer"`. | 4 | pass | pass |
| E-04 | Images with `data:image/`, a same-origin path, a same-origin address and `http` are kept. `ftp:`, `javascript:` and `blob:` are dropped and the alt text stays. Same DOM and same zoom attributes. | 4 | pass | pass |
| E-05 | The first plain picture has `data-aiia-zoom="1"`, `tabindex`, `role="button"` and the label with its alt text. A picture inside a link and a broken picture have none of them. A click, Enter and Space open the zoom with the address and the alt text. Shift+Enter and Tab open nothing. A picture inside a link opens nothing. A new message closes the zoom that came from the old one, once. | 8 | pass | pass |
| E-06 | CJK emphasis, `~~strike~~`, a table, task lists, bare URLs and hard breaks. Same DOM. The box holds 3 `del`, 1 table, 2 task boxes, 3 links, 2 `<br>` and 2 `strong`. | 2 | pass | pass |
| E-07 | Prompts of 200,000, 200,001 and 250,000 characters. Same DOM. The first is a Markdown paragraph. The other two are the plain-text block (`code-block-container`) with no Markdown. | 3 | pass | pass |
| E-08 | A Python block. Same DOM with the token classes (25 token spans). `prism-python.min.js` loads once on each page and the files come in the same order. The text handed to the clipboard is the code of the block. The copy button shows the copied state, goes back to idle, and the state lasts 2 s (last run, Chromium: 2,151 ms on the Rust page and 2,036 ms on the old page. WebKit: 2,003 and 2,002). A copy that the browser refuses shows the failure state and goes back, as the old button does. With no Clipboard API the code goes through a selection inside the click: one `execCommand("copy")` call while a read-only, fixed helper at -1000 px holds the code, the helper is gone after, and the focus is back on the box that had it. | 10 | pass | pass |
| E-09 | A block with an unknown language. Same DOM and no file loads. The names and aliases of the languages give the same DOM. The two pages load the same component files. A block of 14,400 characters is not highlighted. No console line that the old page does not write. | 6 | pass | pass |
| E-10 | `$E=mc^2$`, `\(x\)`, `$$x$$` and `\[x\]` in two boxes, then a later prompt and the description box. Each box has the typeset output of the oracle (4 of 4 containers). `tex-mml-chtml.js` loads once on each page. The screenshots of the typeset box are equal byte for byte (7,841 bytes in Chromium, 11,479 in WebKit). A later prompt with math is typeset with no second load. The console lines about MathJax are the same. Run twice: with `mathjax-loader.js` cut to its first 68 lines and with the whole file. | 16 | pass | pass |
| E-11 | A prompt without math gives the same DOM and MathJax never loads. Both runs of the loader. | 2 | pass | pass |
| E-12 | "costs $5 and $6" gives the same DOM, and MathJax loads on neither page. Both runs of the loader. | 2 | pass | pass |
| Details load | The old page paints a task from `/api/tasks/ID` and the Rust page does the same through `Details::load`. Same description DOM. One request. The options of the task, the countdown start (`rich-1`, 152 s of 240 s) and the waiting focus request reach their seams. A second load of the same task changes nothing. A task that is not the active one logs nothing when it is missing. The active task that the server does not know logs `Load task details failed: ` and the server text, once, and the description stays. The same prompt twice paints once. | 13 | pass | pass |
| Guards | At the start the description holds two hooks in Prism and nothing else. Thirty paints leave at most one button and one picture held. A paint waits as one held frame. The teardown cancels that frame, empties the held list, makes the exports refuse and takes the plugin out of Prism. A copy button left on the page does nothing after the teardown. | 8 | pass | pass |

The 88 checks per engine are the rows above added up: 2 + 8 + 4 + 4 + 8 + 2 + 3 + 10 + 6 + 16 + 2 +
2 + 13 + 8.

## What the rows do not prove

- The viewer of E-05 belongs to S6. The Rust page calls the seam `ImageViewer`, and the test
  stand-in records `viewer-open` with the address and the alt text. The old page opens its real
  modal. The test compares what is handed over, and that the old page shows its modal. The real
  Rust viewer is covered by the slice that owns it.
- The tasks, the active task, the option boxes, the focus request and the countdown belong to S2
  to S5. The Rust page gets stand-ins (`description_probe`) that write to `window.__aiiaProbe`, and
  the tasks and the active task come through `description_set_tasks` and `description_set_active`.
  The details row checks the calls to those stand-ins against the calls that the old page makes.
- WebKit cannot read the clipboard back and rejects the permission names `clipboard-read` and
  `clipboard-write`. The permissions are granted in Chromium only. The check of the copied text
  records the argument of `writeText` through a spy on both engines. The read-back check is real in
  Chromium and passes in WebKit only because both pages read `null`.
- The old page shows its no-task layout because nothing opens a task on it. The test injects two
  rules (`#content-container` shown, `body.no-content-mode` as a block) and paints into boxes in a
  fixed white stage of 672 pixels. The screenshots of E-10 compare the boxes, not the page.
- The label of a picture with an alt text is read through the test stand-in `ProbeTranslate`, which
  fills `{{name}}`. The real `Lookup::render` of S1 hands the template back. The call that S1 has
  to change is in the API map under "What the next slice needs".
- The rows run in the language `en`. The labels of the copy button and of the pictures come from
  the catalogs, which S1 checks.
- The browser row of the details load reaches the happy paths. The branches that it does not reach
  (a stale answer, a refusal, a thrown error, a countdown that runs already, the option set kept
  for a task that is not shown) are replayed against the old function in
  `vectors_ui_task_details`: 209 scenarios, the order across seams included. The one accepted
  difference is the answer with no time.

## Differences found

| Row | Difference | Cause | State |
| --- | --- | --- | --- |
| Details load | The debug line of the first countdown read `total Some(120.0)s` on the Rust page and `total 120s` on the old page. | The first port wrote the `Option` with `Debug`. The line shows only with `window.AIIA_DEBUG`. | Fixed. The first fix (`f95c9783`) used the number rules of `aiia_ui_core::js` and the page grew by 13,234 bytes of brotli. The line now uses plain `Display` for the seconds and `undefined` for a missing total. Two unit tests fail under the form of the first port. |
| Seam | `switchTask` paints the cached prompt with `updateDescriptionDisplay` before the details arrive. The seam `Render` had only the call that waits for the next frame. | `slices.md` lists one call. The two calls skip on different marks, so one cannot stand in for the other. | Fixed: `Render::show_prompt`, the export `description_show`, and the replay of both paths. |

The failures of the first Chromium run were faults of the test: a console line `404 Not Found`
that differs from `404 NOT FOUND` only in the case of the reason phrase (the proxy and Flask
write it differently), a close check on a box that was painted already, the no-task layout of the
old page in the screenshots of E-10, a failed-load check that did not tell the stale task from
the active one, and the permission names that WebKit does not know. They are fixed in the harness
(`c5408546`, `47ff01c1`).

## Accepted differences

None fails a row. These differ from the old page. The decision log is
`decisions/ui-s7-render.tsv`.

| What | Old page | Rust page |
| --- | --- | --- |
| `edge:html_entities` | `&notanentity;` is read by the browser as the legacy entity `&not` and text, and `marked` writes the text unchanged. | The parser writes the text its own way. The case is in `aiia-ui-render/tests/accepted_render_differences.tsv` as `legacy-entity`. |
| White space between blocks | `marked` and the writer of `aiia-ui-render` do not agree on the white space between blocks or on the trailing line break of a code block. | 38 of the 115 cases differ in nothing else. The loose comparison reads a run of white space as one space and drops white space beside a block boundary and the last line break of a code block. |
| Task answer with no time | Starts a countdown with `undefined` seconds. | Starts none. The server always sends both fields. |
| Label of a picture with an alt text | `View larger image: an icon`. | `View larger image: {{name}}` until S1 connects `Lookup::render` to the ICU renderer. |
| Console line of a failed load | `Load task details failed:` and the browser's message. | The same words and the Rust error text. |
| `marked.js`, `window.DOMSecurity`, `configureMarkedSecurityOnce` | Present. | None. The renderer is in the module. |

## Run it again

```sh
cargo xtask build-ui
node tools/browser/s7_render.mjs                       # both engines, every section
node tools/browser/s7_render.mjs --engine webkit --only code,math
```

The sections are `corpus`, `security`, `zoom`, `shapes`, `code`, `math`, `details` and `guards`.
The report is `/private/tmp/aiia-ui-s7-browser/report.json`, or the file that `--out` names. Each
entry has the engine, the row, the name of the check, pass or fail, and the detail. The harness
needs Playwright 1.64.0 in `/private/tmp/aiia-pw` and `AIIA_ORACLE_PYTHON`.
