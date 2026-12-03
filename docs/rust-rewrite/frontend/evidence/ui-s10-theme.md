# Evidence: ui-s10-theme (slice S10)

Rows G-07, G-08, I-01 to I-07 and D-24 of `parity-checklist.md`, checked in Chromium and WebKit
with `node tools/browser/s10_theme.mjs`.

The harness starts the Python oracle and the dev proxy of `tools/ui-dev/`. It opens the old page
(oracle, old scripts) and the Rust page (proxy, WASM build `54b7d233c81f`) in one browser context.
It runs the same steps on both and compares what the row names. Playwright 1.64.0, headless,
viewport 1280 by 900, language `en`.

Result: 334 checks, 167 in each engine. None fails.

## Rows

| Row | What was compared | Checks per engine | Chromium | WebKit |
| --- | --- | --- | --- | --- |
| G-07 | `T` flips the theme in the first tab and stores `theme-preference`. A second tab follows through the `storage` event. The meta `theme-color` matches. `theme-changed` fires with `{theme, mode}` for each change. At the start, and after the same steps, both pages hold the same `data-theme`, meta, stored value and toggle button markup. A click on the button leaves both pages in the same state. Both pages send the same `theme-changed` details. | 14 | pass | pass |
| G-08 | With no stored mode and a dark system the page is dark. A system change flips the page and the meta in both directions. After an explicit choice the system no longer moves the page. | 8 | pass | pass |
| I-01 | With no `aiia_tri_state` the panel is hidden, has `data-state="ready"`, and the same DOM and attributes as the old panel. | 6 | pass | pass |
| I-02 | Eleven address variants: `skeleton`, `loading`, `empty` (default and filtered), `error` (unknown, network, `server_500`, timeout), `ready`, a mode without a state, and values that are not on the lists. For each: same `data-state`, `data-error-mode`, `data-empty-mode`, `role`, `aria-live`, `aria-busy`, visibility and `outerHTML`. The same `[tri-state-panel] mounted` line. One `aiia:tri-state-panel-ready` with the version and the same three frozen lists. No console warning. A click on a retry button calls `window.AIIA_TRI_STATE_PANEL_ACTIONS.retry` once, with the event and the element. | 64 | pass | pass |
| I-02 screenshots | Eight panel screenshots of the visible states (14,080 to 28,160 pixels each). In each, 0 pixels differ by more than 48 in any channel. The pass mark is 0.1%. These are 8 of the 64 checks above. | 8 | pass | pass |
| I-03 | On the waiting page the container holds a 120 by 120 canvas. It changes 12.0 times a second and comes back to its first frame within 7.5 s. No console error or warning. Light and dark, both pages. | 16 | pass | pass |
| I-04 | The loop has 72 frames. Both pages draw the same 59 distinct canvases in light and in dark, and light differs from dark. The samples cover every frame of the loop, so frames 0, 17, 35 and 71 are among them. | 3 | pass | pass |
| I-05 | A blur stops the loop and sets `aiia-ambient-paused`. A focus resumes from the same frame. A hidden page stops it and a shown page resumes it. A click after a blur resumes it. | 12 | pass | pass |
| I-06 | With `sprout.json` blocked, or answered with text that is not JSON, the container holds the fallback SVG and no canvas, and the console says `Sprout animation data failed to load`. The fallback markup is equal in both pages (1,337 characters). | 10 | pass | pass |
| I-07 | A theme change on a paused loop repaints the frame in the other palette. Flipping back gives the same frame, so the frame was kept. The loop stays paused. | 8 | pass | pass |
| D-24 | `?` opens the help with `role="dialog"` and `aria-modal="true"`. Each child of `.container` is `inert`. The focus is on the card. Tab and Shift+Tab stay on the card. `?` while open does nothing. Escape closes it, lifts the marks and gives the focus back. A click outside closes it and a click on the card does not. `?` in a text box is text. Ctrl+`?` and Alt+`?` do nothing. The overlay markup is equal in both pages. The seam of Ctrl+`/` opens the same overlay. | 21 | pass | pass |
| teardown | After `teardown()` the overlay, the `inert` marks and the canvas are gone. The three exports refuse. `?` opens nothing. | 5 | pass | pass |

The 167 checks per engine are the rows above without the line of the screenshots, which the row I-02 counts already.

## What the rows do not prove

- The keys `T` and Ctrl+`/` belong to S4 (`keyboard-shortcuts.js`). The Rust page is driven through
  the exports `toggle_theme` and `show_shortcut_help`. The old page gets the real key. The key
  binding is therefore not covered here. `?` is bound by the overlay itself and is covered.
- The no-task page belongs to another slice. The test shows `#no-content-container` and calls
  `animation_call("sync_playback")`, which is what that slice will do. The old page gets a stubbed
  `/api/tasks` with an empty list.
- I-04 compares the canvases of both pages after each frame was drawn. The calls of the player
  against lottie-web, frame by frame and for the five owner files, are the evidence of
  `ui-lottie` (`tools/lottie-parity`).
- A blur is the `blur` event on `window`, a hidden page is `document.hidden` and a
  `visibilitychange` event. Both are sent by the test, not by the window system.
- The theme row compares the language `en` only. The label texts come from `locales/*.json`, which
  S1 checks.

## Differences found

| Row | Difference | Cause | State |
| --- | --- | --- | --- |
| G-07 | At the start the toggle button said "Toggle theme" in the Rust page and "Theme: Auto (follow system)" in the old page. | The old page translated before `theme.js` ran. The Rust page translates in a task that starts after the init functions, and it wrote over the label. | Fixed in `0104a01f`. A task queued behind the translation writes the labels again. |
| I-06 | A 200 answer that is not JSON gave no console warning in the Rust page. The old page warned. | The old script parsed the text in the same chain as the fetch. | Fixed in `5b21adb3`. The fetch step parses the text and fails with the cause. |

The other failures of the first runs were faults of the test: the names of the fields of the ready
event, a frame count that I had guessed, a sample that began after the loop had moved on, a key
press that ends a blur, a reply box that is hidden in the old page, and `Shift+/`, which Playwright
sends as the key `/`. They are fixed in the harness.

## Accepted differences

None fails a row. These differ from the old page. They are in the decision log
(`decisions/ui-s10-theme.tsv`) and in the report.

| What | Old page | Rust page |
| --- | --- | --- |
| `aiia:tri-state-panel-ready` | Fires when the dynamic import resolves. The detail holds `TriStatePanelController`. | Fires at boot after the mount. The detail has the version and the three lists, and no controller class. |
| Warning of a failed sprout load | `Sprout animation data failed to load:` and the error object of the engine. | The same words and a text that names the cause (`the request to /static/lottie/sprout.json failed: ...`, `the animation file is not JSON: ...`). |
| Console lines of `theme.js` | Three debug lines, and a warning when the stored theme cannot be read. | None of the four. |
| Globals | `AIIA_CONTENT_SM`, `AIIA_TRI_STATE_PANEL`, `AIIA_TRI_STATE_PANEL_CONTROLLER`, `AIIA_KEYBOARD_SHORTCUT_HELP`, the lottie globals. | None. `AIIA_TRI_STATE_PANEL_ACTIONS` is still read. |

## Run it again

```sh
cargo xtask build-ui
node tools/browser/s10_theme.mjs                       # both engines, every section
node tools/browser/s10_theme.mjs --engine webkit --only sprout,help
```

The report is `/private/tmp/aiia-ui-s10-browser/report.json`. Each entry has the engine, the row, the
name of the check, pass or fail, and the detail. The harness needs Playwright 1.64.0 in
`/private/tmp/aiia-pw` and `AIIA_ORACLE_PYTHON`.
