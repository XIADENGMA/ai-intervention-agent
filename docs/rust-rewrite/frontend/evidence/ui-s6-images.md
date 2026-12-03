# Evidence: ui-s6-images (slice S6)

Rows D-09 to D-15 of `parity-checklist.md` and the object URLs of F-019, checked in Chromium and WebKit with
`node tools/browser/s6_images.mjs`.

The harness starts the Python oracle and the dev proxy of `tools/ui-dev/`. It opens the old page (oracle, old
scripts) and the Rust page (proxy, WASM build `b61ca62691b7`) in one browser context. It runs the same steps on both and
compares what the row names. Playwright 1.64.0, headless, viewport 1280 by 900, language `en`. The oracle holds one task,
so the old page shows its composer and can submit.

Result: 180 checks in each engine. The report holds 363 entries: those checks, one entry `sizes` per engine and
one entry `S6-i18n`. None fails.

Runs, in order: 361 of 361 checks on the first complete build (`98867753a00b`). Then the check for a shrink that ends
after the teardown was added. It failed in both engines (see the differences), and the run with the first guards failed
that check again and one more, which was a harness flake. The numbers above and in the table are those of the last
complete run, on the build named above, after the second fix.

## Rows

| Row | What was compared | Checks per engine | Chromium | WebKit |
| --- | --- | --- | --- | --- |
| D-09 | The picker button opens the chooser (a real click, a real file chooser) and the file becomes a tile. The input is empty after a choice. For eleven kinds of picture and two refused ones: same status lines, same list (name, type, original size), same strip, counter and container class. Four files in one choice go in groups of three, with the same lines and list. A paste of one image with the box focused adds it and is cancelled. Two images at once. Plain text and a text with an image are left to the browser. A drag of files shows the overlay and the box class, and a drop hides them and adds the picture (15 steps compared, one by one). While a big picture shrinks its tile shows the spinner, then the thumbnail. | 51 | pass | pass |
| D-10 | A paste of an image with the box not focused adds nothing and is not cancelled. | 2 | pass | pass |
| D-11 | Eleven pictures in one choice: ten tiles and a refusal with the same words. A duplicate in a second choice. The same file twice in one choice. A GIF and a PNG together. A text file, an SVG, a file that cannot be decoded, a 12 MiB PNG: same refusal lines, same list. A JPEG, a text file and a 12 MiB file together. A drop on a full strip is refused with the same words. The GIF goes up as it was picked. | 26 | pass | pass |
| D-12 | Eleven kinds of picture go through the canvas on both pages: a small JPEG, a wide JPEG, a 3 MB noise JPEG, a 6 MB noise JPEG, a transparent PNG, an opaque PNG, a WebP, a GIF, a tiny PNG, a BMP, a JPEG with an EXIF rotation. For each: same name, type and size in pixels, and a size in the same class (within 5%). The SHA-256 of the bytes is in the report, and the table below counts the cases with equal bytes. The old page's real upload is captured by the route and compared with the file it held (Chromium, in-memory files). Both pages agree on whether the file went up as it was picked. | 58 | pass | pass |
| D-13 | Text that is a PNG data URI becomes an image. A data URI inside `text/html` becomes an image. A data URI of an unsupported type, one that is not base64, and one of more than 15 MiB stay text. | 8 | pass | pass |
| D-14 | A click on a tile opens the view with a picture and a caption. Tab and Shift+Tab stay on the close button. Escape, a click on the background and the close button close it, and the focus returns. Eight snapshots of the DOM (closed, opened, tabs, after Escape, a second open, after the background click, after close, opened from the prompt) are equal in both pages. | 12 | pass | pass |
| D-15 | One tile is removed with its button, then all are cleared with the clear button. Snapshots of tiles, counter and container class are equal. The Delete key belongs to S4 (see below). | 4 | pass | pass |
| F-019 | Object URLs: after add, after a remove, after a pagehide that persists, with the page hidden and shown again, and after the page is gone. The same URLs are tracked and the same interval runs. A removed picture's URL is revoked and the other one still loads. A page that is gone has no URL, no interval and no picture. | 11 | pass | pass |
| S6-park | Rust page only. A task switch parks the list: the composer and the strip are empty and the page state is full. The list that comes back shows the same pictures with tiles. An answer for a parked task waits for a shrink that is still running and sends the shrunk file. | 4 | pass | pass |
| S6-teardown | Rust page only. After the teardown the exports refuse, a choice and a paste add nothing, the paste is not cancelled, and the console shows no error. A shrink that is still running when the page is torn down ends without an error and adds nothing. | 4 | pass | pass |

Every section also checks that the Rust page logs no console error or warning. Those checks are part of the rows above.

The size of every file that goes up is in the report (entry `sizes`). Each case is in the table below.

## Sizes of the files that go up

Bytes of the file after the page has processed it. Old page, Rust page.

| Case | Type (Chromium) | Chromium | Type (WebKit) | WebKit |
| --- | --- | --- | --- | --- |
| `photo-small` | image/jpeg | 8,026, 8,026 | image/jpeg | 11,178, 11,178 |
| `photo-wide` | image/jpeg | 15,586, 15,586 | image/jpeg | 45,730, 45,720 |
| `noise-3mb` | image/jpeg | 836,913, 836,913 | image/jpeg | 892,145, 892,145 |
| `noise-6mb` | image/webp | 449,140, 449,140 | image/png | 1,875,881, 1,875,881 |
| `alpha-png` | image/png | 1,214,854, 1,214,854 | image/png | 895,671, 895,671 |
| `opaque-png` | image/webp | 7,564, 7,564 | image/png | 442,413, 442,413 |
| `webp` | image/webp | 19,924, 19,924 | image/webp | 28,052, 28,052 |
| `gif` | image/gif | 167, 167 | image/gif | 167, 167 |
| `tiny-png` | image/png | 643, 643 | image/png | 643, 643 |
| `bmp` | image/jpeg | 873, 873 | image/jpeg | 958, 958 |
| `rotated-jpeg` | image/jpeg | 16,234, 16,234 | image/jpeg | 46,170, 46,170 |

Byte for byte equal: 11 of 11 cases in Chromium and 10 of 11 in WebKit. The other pairs are inside the 5% class. The 6 MB noise JPEG leaves the canvas as a WebP in Chromium and as a PNG in WebKit, which cannot encode WebP. Both pages take the same path in each engine.

## What the rows do not prove

- The keys Delete, Ctrl+U and Escape belong to S4 (`keyboard-shortcuts.js`). The Delete half of D-15 is therefore not
  covered here. The test clicks the buttons. The large view is closed with Escape in the test, because the view binds
  its own Escape handler.
- The upload itself belongs to S4. The Rust page has no submit yet. The test compares the files that `image_answer_files`
  gives, which is what S4 will send, with the files that the old page sends. Chromium gives the real body of the old
  page's request for files that live in memory. It gives no bytes for files that live on the disk (the three that the
  page sends as they were picked: the transparent PNG, the GIF and the tiny PNG), so those are marked SKIPPED and the
  held files are compared. WebKit does not stop the request in the route, so all eleven cases are marked SKIPPED in
  WebKit and the held files are compared.
- A click on a picture in the message of the agent belongs to S7, and the task switch belongs to S3. The test drives
  both through exports (`image_modal_open_from_prompt`, `image_park`, `image_unpark`). The old page gets the real call
  of its own functions. The wiring of S3 and S7 to these calls is not covered.
- A paste, a drag and a drop come from the test as `ClipboardEvent` and `DragEvent` objects with a real `DataTransfer`.
  The window system does not send them. The file chooser is real.
- The page language is `en`. The texts that hold a template are not compared as final text (see the first difference).
- The compression test uses the encoders of the engine. The bytes are equal in Chromium. They are equal in WebKit
  except in one case (see the second difference). The oracle and the Rust page run the same encoder with the same
  parameters, so equal bytes show that the parameters are the same.

## Differences found

| Row | Difference | Cause | State |
| --- | --- | --- | --- |
| all | Every text that holds `{{name}}`, `{{filename}}`, `{{count}}` or an ICU plural shows as the raw template in the Rust page. The tile info line is `{{name}} ({{size}} KB)`. | The translator of the foundation (`FlatCatalog`) is a stopgap that fills no template. S6 passes the parameters (`translate_with`, tests in `images::words`), so the real lookup fills them without a change in S6. | Open, belongs to the lead. The test compares such a text as a template and counts those comparisons (164). |
| D-12 | In WebKit the wide JPEG came out as 45,730 bytes on the old page and 45,720 on the Rust page in both full runs. | Not found. Six repeats of that picture alone (`--cases photo-wide --repeat 6`) gave 45,720 on both pages every time. The old page therefore gives both sizes, and the Rust page gives one of them. The WebKit JPEG encoder seems to depend on earlier work in the page. | Accepted, 0.02%, inside the 5% class. |
| S6-teardown | A shrink that ended after `teardown()` made the page code panic in both engines (`the context was used after the page was torn down`, then `RuntimeError: unreachable`). | The upload loop, the paste task and the drop task went on after their awaits and used the context, which refuses after the teardown. The first fix of `with_parked` was not enough: the summary line of `handle_file_upload` panicked next. | Fixed. `ImagePage::running` is asked after each await. The check `a shrink that ends after the teardown adds nothing and raises no error` failed before the fix and passes now. |
| D-11 | In one full run the old page's captured status list for eleven pictures lacked the summary line `Processed 11 files, 10 succeeded`. The Rust page had both lines. | The harness read the old page before it wrote its last line, on a loaded machine. The four other runs show both lines on both pages, and a rerun of the section passes. | Harness flake, not fixed. A rerun passes. |

The other failures of the first runs were faults of the test: a status line that a mutation observer lost (the test now
captures the `textContent` setter), file bodies that the route cannot see, a route that did not stop the request in
WebKit and let the old page lose its task (the test now probes whether it can capture), `fetch` of a `blob:` URL that
the CSP refuses (the test loads an `Image`), pasted names with a time stamp, a synthetic `click()` that cannot open the
file chooser, an oracle without a task, rate limits of the oracle, and a miscounted EXIF header. They are fixed in the
harness.

## Mutation check of the test

The test must fail when the page is wrong. Three faults were put into the page and `--engine chromium --only
intake,modal,strip` was run. 13 checks failed, and the test is back to green without the faults.

| Fault | What failed |
| --- | --- |
| The canvas always gets `alpha: false` (`codec.rs`). | `alpha-png` and `tiny-png`: size class, and whether the file went up as it was picked. |
| The large view binds no Tab handler (`viewer.rs`). | D-14: `tabs`, `afterEscape` and the Tab check. |
| The container is never hidden (`strip.rs`). | D-09 for four refused pictures, D-15 `cleared` and the removal check. |

The rules have their own mutation checks in the decision log (`decisions/ui-s6-images.tsv`).

## Accepted differences

None fails a row. These differ from the old page, and they are in the API map (`api/ui-s6-images.md`).

| What | Old page | Rust page |
| --- | --- | --- |
| `window.gc` after a clear | Called after 1 s when it exists. | Not called. It exists only in a browser that starts with a flag. |
| `__aiInterventionAgentDragDropCleanup`, `__aiInterventionAgentPasteHandler` | Globals that hold the cleanup and the handler. | None. The listeners end with the page. |
| Debug lines | `Browser compatibility check:`, `Revoked object URL:`, `All images cleared; memory released`. | None. |
| `rafUpdate` without `requestAnimationFrame` | `setTimeout(16)`. | Not ported. |
| Types of `state::ImageItem` | `size` is a `u64`, `last_modified` is an `f64`. | `size` is an `f64`, `last_modified` is an `Option<f64>`, as a `File` gives them. |

## Run it again

```sh
cargo xtask build-ui
node tools/browser/s6_images.mjs                          # both engines, every section
node tools/browser/s6_images.mjs --engine webkit --only intake,urls
```

The report is `/private/tmp/aiia-ui-s6-browser/report.json` (or the path of `--out`). Each entry has the engine, the row,
the name of the check, pass or fail, and the detail. The harness needs Playwright 1.64.0 in `/private/tmp/aiia-pw` and
`AIIA_ORACLE_PYTHON`. A full run takes about five minutes. The oracle limits the requests of one address, so a run may
pause and retry.
