# Browser tests of the page

These scripts drive the Rust page (`crates/aiia-ui`, built to WebAssembly) in Chromium and WebKit with Playwright, and in Firefox on request (see "Firefox" below). Each script prints one line for each check and a last line `N of M checks pass`. `run-all.sh` runs them all and sums up.

## What a script needs

| Script | Rust server | Python oracle |
| --- | --- | --- |
| `s11_story.mjs` | yes | no |
| `s1b_server.mjs`, `s8_notify.mjs`, `s9_settings.mjs`, `g_page_c.mjs` | yes | yes |
| every other `s*.mjs` and `g_*.mjs` | no | yes |

The Python product is no longer in this branch. The oracle is that product at the tag `python-oracle-final`. A script that compares the Rust page with the old page starts the oracle from a worktree of the tag. Make the worktree once and keep it:

```text
git worktree add /private/tmp/aiia-oracle python-oracle-final
(cd /private/tmp/aiia-oracle && uv sync --frozen --no-install-project --no-dev)
export AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle
export AIIA_ORACLE_PYTHON=/private/tmp/aiia-oracle/.venv/bin/python
```

The `uv sync` line puts the packages of the old product (Flask, FastMCP and others) in `/private/tmp/aiia-oracle/.venv`, and `AIIA_ORACLE_PYTHON` names the Python of that environment. Do not use the `.venv` of this checkout: its lock file holds the development tools only, so `uv sync` here removes the packages of the oracle. Do not edit files in the worktree: the scripts compare the new pages with the old ones, so a page that you changed there makes the result untrue. `startOracle` stops the start when a tracked file of the worktree has a change (`assertOracleUnchanged` in `tools/ui-dev/lib.mjs`) and names the files. (The offline page is the case: its animation does not exist in the old product, so an old product that serves the new page answers 404 for it, J-01 of `s12_pages.mjs` fails, and the comparison of H-03 in `s8_notify.mjs` sets the new page against itself. `tools/golden/README.md` says where to record a vector with a changed page.)

A script that needs the oracle and finds none prints `skipped:` with these steps and exits with status 0. A skip is not a pass. `run-all.sh` lists it as skipped and does not count it as a failure.

`s11_story.mjs` is the one that runs on the Rust server alone. It plays the session of one person from an empty page to a settings change and reads the server after each step.

## Prerequisites

1. `cargo xtask build-ui` writes the build of the page. Then `cargo build -p ai-intervention-agent` makes a binary that holds it. The scripts find the binary through `AIIA_RUST_BINARY`, `--binary` or the debug binary of `CARGO_TARGET_DIR`. On macOS, if that build prints `rust-objcopy` / `libLLVM.dylib` warnings, export `DYLD_FALLBACK_LIBRARY_PATH="$(rustc --print sysroot)/lib"` first ([troubleshooting §26](../../docs/troubleshooting.md#26-cargo-xtask-build-ui-stops-with-the-wasm32-target-is-not-installed)).
2. Playwright 1.64.0 in `PLAYWRIGHT_DIR`, which is `/private/tmp/aiia-pw` by default. `tools/ui-dev/README.md` has the steps.

## Commands

```text
node tools/browser/s11_story.mjs [--engine chromium,webkit] [--binary PATH] [--out FILE]
node tools/browser/s3_tabs.mjs --engine chromium
tools/browser/run-all.sh [--engines chromium,webkit] [--only s1_foundation,s2_live] [--skip s1b_server] [--work DIR]
```

Every script takes `--engine`. A script gets its own work folder from `AIIA_BROWSER_WORK`, so two runs never share a state directory. The scripts must not run at the same time: the oracle answers 429 to a client that asks too fast.

The limit shows inside one script too. The oracle lets a route answer a fixed number of calls in a window that starts on the wall-clock minute (60 for the route that activates a task). Both pages post an activation at each click on a tab, also on the tab that is already active. `g_page_b.mjs` clicks 60 times in its `tabs` section, so its `submit` section runs on a server of its own, and `tabs` waits for the next window when the calls left in this one would not cover the next page and cell. A script that clicks tabs in a loop has to count its clicks the same way. Without that, the 61st call gets 429, the Rust page writes `Activate task failed: rate_limit_exceeded` and stays on the task that it had, and K-02 counts the lines.

A reload has a cost of the same kind. A page that reloads while requests are in flight loses them. Firefox hands each one to the page as a failed fetch, and the page logs a warning. WebKit reports the cancelled fetch as a page error, and K-02 never allows a page error. A section that makes a page reload has to start the reload from a quiet page. The `sign-in` section of `s2_live.mjs` does this: it opens both pages while the list route answers normally, waits until only the event stream is in flight, and then ends the session, so the 401 answers the one read that is in flight.

The focus of a dialog moves after the call that causes it. A dialog that opens focuses its text area from a timer of 0 ms. A dialog that closes keeps the focus until the next frame of the engine: the rules of HTML move the focus out of a hidden element when the engine updates the rendering, not when the class changes, and a layout read does not bring that forward. A page that gives the focus back to the page body leaves the move to the engine, and the old page and the Rust page both do. The timer and the frame come a few ms later on a quiet machine and several hundred ms later on a busy one, so a read after a fixed wait can find either state. The `snapshots` of `s5_composer.mjs` waits until each page has run its timers and has made two frames, and then reads again while a page shows a closed dialog with the focus inside it. `g_page_a.mjs` does the same in `afterFrames`, `dialogTookFocus`, `focusSettled` and `activeLabel`: a dialog that it opens is waited for until it holds the focus (the settings dialog focuses its control from a timer of 50 ms, which is longer than the frames of a quiet engine), and every read of the focus after a close or a key goes through the frames and the poll. The modal section of `s6_images.mjs` reads the focus of the image view the same way. Other scripts that read the focus after a fixed wait have only the margin of that wait. In 200 rounds in Firefox the focus took 180 ms or more to leave a closed dialog in 1 round on a quiet machine and in 27 rounds with 48 busy loops, so run these scripts on a machine that is not busy.

A draw that waits for a frame has the same problem, and the strip of pictures shows it in Chromium. Both pages draw the tile of a picture on the next frame (`requestAnimationFrame`), but the engine gives the two pages their first frame after a choice at different times. With a picture of 6 MB the old page got it 1 to 2 ms after the choice in Chromium and the Rust page got it 10 to 138 ms after the choice (22 runs on a quiet machine). With 32 busy loops it was 2 to 24 ms and 5 to 148 ms (14 runs). In WebKit it was 8 to 11 ms and 37 to 41 ms, with or without load. In Firefox both pages drew within 5 ms. The strip section of `s6_images.mjs` (D-09) used to read the strip 120 ms after the choice, and the read missed the spinner of the Rust page in 4 of 32 quiet runs in Chromium, in none of 22 quiet runs in WebKit and in none of 17 in Firefox. The section now keeps a `MutationObserver` on the strip and compares the order of the nodes that each page added (`spinner`, then `thumbnail`), so the check does not depend on the frame. The cause of the late frame is not known. In Chromium it is not the order of the pages (the late frame follows the Rust page when that page runs first), not a loop or an animation (neither page has one before the choice, in any of the three engines), and not a blocked main thread (a chain of tasks that runs in the page shows no gap before the first frame). The other reads of the strip do not depend on it: the removal and the clear run at once in both pages, the `sample` of the drop section waits for three frames, and `idle` waits 400 ms after the last shrink.

## Firefox

Chromium and WebKit are the engines that a plain run uses. Firefox runs on request, with the same scripts:

```text
tools/browser/run-all.sh --engines firefox
tools/browser/run-all.sh --engines firefox --only k_matrix
node tools/browser/s8_notify.mjs --engine firefox
```

Firefox must be in the browser folder of Playwright (`npx playwright install firefox` in `PLAYWRIGHT_DIR`). `s6_images.mjs` also needs Chromium: it draws its picture fixtures there. The Firefox of the last run was 157.0, from Playwright 1.64.0. The matrix takes `--engine firefox` too. It is not in its default set, which stays Chromium and WebKit.

Firefox differs from the other two engines in the places below. Each one is a difference of the engine or of Playwright, and the old page shows it as well as the Rust page. The scripts allow for them, and no page code changed for Firefox.

| Place | What Firefox does | What the scripts do |
| --- | --- | --- |
| Console text | It ends a line with ` {file: "…" line: N}`, and it prints an Error argument as its class name. It prints a warning when a page makes an `AudioContext` before a gesture (one for each load of a page), one when the harness forces a layout, and one when a page that nobody touched plays a sound. Probes: `errtext`, `autoplay`. | `lib.mjs` (`consoleEntry`) cuts the suffix and leaves the first two warnings out of the logs. It counts them for each page, and K-02 prints the counts for the Rust pages and for the other pages. The layout warning has a bound of 3 lines in a run, and a line beyond it counts as a finding. The AudioContext warning has the bound `parity`: a Rust page may print as many of them on one page as the most that one other page printed in the run (one, when the run has no other page), and K-02 counts a Rust page that prints more. The old page makes its context at the same moment and plays its sounds in the same way, and `s8_notify.mjs` (S8-init) compares the contexts of the two pages in every engine. `s2_live.mjs` names the third warning with `allowNoise`. `s8_notify.mjs` compares the first words of the old error line (F-08). |
| Color scheme | A page with `Cross-Origin-Opener-Policy: same-origin` sees the light system scheme in its first document, whatever `colorScheme` of the context says. The oracle and the Rust server send that header. Probes: `coop`, `theme2`. | `holdColorScheme` loads the page again with `emulateMedia`. `s9_settings.mjs`, `s10_theme.mjs` and the matrix use it. |
| `route.fetch()` | It forwards `Accept-Encoding` with zstd, the oracle answers in zstd, and Playwright 1.64 cannot decode that. Probe: `zstd`. | `fetchReadable` asks for gzip. |
| `ClipboardEvent` | The constructor ignores `clipboardData` and gives the event an empty `DataTransfer`. Probe: `paste`. | `s6_images.mjs` and the matrix set the property on the event. |
| Paste prompt | One prompt for each browser. While one is open, `readText()` of a second page rejects with `NotAllowedError`. Probe: `clip`. | `s5_composer.mjs` (D-30) reads for one page at a time and leaves it through `about:blank`. `s7_render.mjs` (E-08) reads right after the copy. |
| Canvas PNG | For a page from an http address, `toDataURL()` adds a `deBG` chunk of 16 characters to the PNG. The characters hold for one page and change from page to page, so the same pixels give two data URLs in two pages. A page made with `setContent` gets no chunk. Probes: `png`, `png2`, `png3`, `png4`. | `s10_theme.mjs` hashes the pixels that `getImageData` reads. |
| Offline | `setOffline(true)` stops the fetches of a page (`NS_ERROR_OFFLINE`), but a reload gets through: the server sees the request and the fallback of the worker never runs, so no reload reaches the offline page. Probe: `offline2`. | `s8_notify.mjs` opens both pages through a relay and closes its door (H-03, H-04). |
| Revoked blob address | An `Image` loads it from the image cache when it loaded that address before. Probe: `revoke2`. | `s6_images.mjs` (F-019) adds a fragment of its own to each probe. |
| Network change | When the host reports a network change, Firefox marks each active connection and closes the ones that saw no traffic in the next five seconds (`network.http.network-changed.timeout`, status `NS_ERROR_ABORT`). Loopback is not exempt. The event stream of a page is quiet for up to 25 s at a time (the heartbeat of the server), so the page loses it, and `EventSource` writes `The connection to <url> was interrupted while the page was loading.` to the console as an error. It does not reconnect by itself. macOS reports such a change when it publishes the IP configuration of a service again, which it did about every half hour on the machine of the last run. Probes: `netchange`, `netchange-harness`, `streams-many`. | `loadPlaywright()` starts every Firefox with the preference at 600 s, the most that Firefox takes (`FIREFOX_PREFS` in `lib.mjs`). A stream that has a heartbeat is never quiet for that long. A page that loses its stream anyway opens a new one by itself (`stream_failed` in `live.rs`), as the probe shows. `tools/ui-dev/marionette.mjs` sends the notification on request. |
| Smaller things | The first `about:blank` fires `load`. An aborted request says `NS_ERROR_ABORT`. A scroller is a Tab stop that is named by its text. The `:hover` of a control that a scroll moves under the pointer comes late. The text of the TypeError for a JSON null answer is its own, and the Rust page words it as Chromium does (`docs/rust-rewrite/decisions/ui-s9-settings.tsv`, row 13). The IME scenarios of `s4_submit.mjs` use the DevTools protocol, so they run in Chromium only, in WebKit as in Firefox. Home and End do not move the caret of a box on a Mac, in Firefox and in WebKit (probe: `home`). A real paste of a picture gives Firefox a file item with no file behind it, and `getAsFile()` is null (probe: `realpaste3`). | `s2_live.mjs`, `s11_story.mjs` and `s13_a11y.mjs` allow for the first three. `s9_settings.mjs` moves the pointer to the corner before the layout views and leaves the JSON null case out in Firefox and WebKit. `s5_composer.mjs` (D-25) also presses the key that moves the caret on a Mac (Cmd+Left and Cmd+Right). `s6_images.mjs` and the matrix paste a picture with a synthetic event, as the `ClipboardEvent` row says. |

The title flash of `s8_notify.mjs` (F-02) is a test of timing: the last snapshot sits near a tick of the one-second flash, and a slow engine lands on either side. That scenario cuts the flash prefix from the title. F-04 and F-11 test the flash.

K-02 counts the console errors, console warnings and page errors of the Rust pages that no check allowed. A script that opens a Rust app page ends with the line `K-02 Rust-page console: 0 errors, 0 warnings and 0 page errors that no check allowed; N lines allowed; M Rust pages`. `run-all.sh` writes `K-02 no Rust page was opened through openPage` for `s12_pages` and for the matrix, which open no app page of the Rust server. A page is counted when the script opens it with `openPage`, or opens it with `context.newPage()` and hands it to `trackPage` (the offline page of `s1b_server.mjs` and the `?lang=` pages of `s9_settings.mjs`).

A script names each console line that it provokes on purpose, in the narrowest of three ways: `allowNoise(pattern, reason)` covers every Rust page of the script, `allowNoiseIn(logs, pattern, reason)` covers one page, and `explainNoise(reason, explain)` covers the lines that a function names (`s10_theme.mjs` counts the 429 answers of the limited route). The line that Chromium and WebKit write for a failed request is matched as `<text> @ <route>` (`noiseText` in `lib.mjs`). An allowance for it names the status or the network error and the route that the test makes fail, so the failure of any other request is a finding. Each `K-02 allowed` line of a log shows what an allowance covered, with its reason. A line that no allowance names is listed as `K-02 not allowed` and counts as a finding.

The record of the Firefox run is in `docs/rust-rewrite/evidence/final/firefox/`. Its folder `probes/` has, for most rows of the table above, a short script that shows the difference alone, with its output. `tests/test_browser_scripts_firefox.py` pins the places that fail in silence: a console listener that a script makes for itself, a `route.fetch()`, a `ClipboardEvent` without the property of the instance, an allowance without a reason or with a loose pattern, a pattern for a failed request that names no route, a page that a script opens without `openPage` or `trackPage`, and a Firefox that does not get the preference of the network change (a script that gets Playwright without `loadPlaywright()` or sets a preference of its own).

## Frames in Chromium

Chromium gave a page between 10 and 35 frames a second on the Mac that ran these scripts, and the rate changed from minute to minute. WebKit on the same Mac gave 54 to 60. I did not find what sets the rate of Chromium. `docs/rust-rewrite/evidence/final/s10-frame-rate/` has the measurements.

`s10_theme.mjs` samples the sprout loop at every frame in its checks I-03 and I-04. The loop runs at 12 fps, so a page that gets fewer than about 24 frames a second (twice the rate of the loop) can skip frames. The old page and the Rust page then draw different sets of frames, and the checks fail with no change in either page. Without a flag, the Chromium half of the script failed in each of three runs in a row, and in the full run before them. So `s10_theme.mjs` starts Chromium with `--disable-frame-rate-limit`, in `launchOptions`. A page that draws then gets its frames back to back (7,000 a second in a test page that draws a canvas at every frame).

With the flag, the script passed every Chromium run in the state of the Mac that made it fail: three runs, each with 59 frames in both pages and all 59 equal. Under 12 busy loops and a load of 25 to 30 it passed two of three runs. In the third, the old page lacked one frame in one theme, so a Mac that busy can still make a page or the sampler miss a frame. WebKit starts as before. No other script counts frames, and they start Chromium as before. `tests/test_browser_scripts_frame_rate.py` pins the flag, the single start of the browser and the figures of this section.

## Where the shared code is

`tools/ui-dev/lib.mjs` starts the servers, the proxy in front of the oracle and the browser. `tools/ui-dev/README.md` lists what it gives you.
