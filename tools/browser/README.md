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
export AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle
export AIIA_ORACLE_PYTHON=/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python
```

`AIIA_ORACLE_PYTHON` is a Python that has the packages of the oracle. A worktree of the tag has no `.venv`, so use the one of the main checkout.

A script that needs the oracle and finds none prints `skipped:` with these steps and exits with status 0. A skip is not a pass. `run-all.sh` lists it as skipped and does not count it as a failure.

`s11_story.mjs` is the one that runs on the Rust server alone. It plays the session of one person from an empty page to a settings change and reads the server after each step.

## Prerequisites

1. `cargo xtask build-ui` writes the build of the page. Then `cargo build -p ai-intervention-agent` makes a binary that holds it. The scripts find the binary through `AIIA_RUST_BINARY`, `--binary` or the debug binary of `CARGO_TARGET_DIR`.
2. Playwright 1.64.0 in `PLAYWRIGHT_DIR`, which is `/private/tmp/aiia-pw` by default. `tools/ui-dev/README.md` has the steps.

## Commands

```text
node tools/browser/s11_story.mjs [--engine chromium,webkit] [--binary PATH] [--out FILE]
node tools/browser/s3_tabs.mjs --engine chromium
tools/browser/run-all.sh [--engines chromium,webkit] [--only s1_foundation,s2_live] [--skip s1b_server] [--work DIR]
```

Every script takes `--engine`. A script gets its own work folder from `AIIA_BROWSER_WORK`, so two runs never share a state directory. The scripts must not run at the same time: the oracle answers 429 to a client that asks too fast.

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
| Console text | It ends a line with ` {file: "…" line: N}`, and it prints an Error argument as its class name. It prints a warning when a page makes an `AudioContext` before a gesture, one when the harness forces a layout, and one when a page that nobody touched plays a sound. Probes: `errtext`, `autoplay`. | `lib.mjs` (`consoleEntry`) cuts the suffix and counts the first two warnings as left out. K-02 prints the count. `s2_live.mjs` names the third with `allowNoise`. `s8_notify.mjs` compares the first words of the old error line (F-08). |
| Color scheme | A page with `Cross-Origin-Opener-Policy: same-origin` sees the light system scheme in its first document, whatever `colorScheme` of the context says. The oracle and the Rust server send that header. Probes: `coop`, `theme2`. | `holdColorScheme` loads the page again with `emulateMedia`. `s9_settings.mjs`, `s10_theme.mjs` and the matrix use it. |
| `route.fetch()` | It forwards `Accept-Encoding` with zstd, the oracle answers in zstd, and Playwright 1.64 cannot decode that. Probe: `zstd`. | `fetchReadable` asks for gzip. |
| `ClipboardEvent` | The constructor ignores `clipboardData` and gives the event an empty `DataTransfer`. Probe: `paste`. | `s6_images.mjs` and the matrix set the property on the event. |
| Paste prompt | One prompt for each browser. While one is open, `readText()` of a second page rejects with `NotAllowedError`. Probe: `clip`. | `s5_composer.mjs` (D-30) reads for one page at a time and leaves it through `about:blank`. `s7_render.mjs` (E-08) reads right after the copy. |
| Canvas PNG | For a page from an http address, `toDataURL()` adds a `deBG` chunk of 16 characters to the PNG. The characters hold for one page and change from page to page, so the same pixels give two data URLs in two pages. A page made with `setContent` gets no chunk. Probes: `png`, `png2`, `png3`, `png4`. | `s10_theme.mjs` hashes the pixels that `getImageData` reads. |
| Offline | `setOffline(true)` stops the fetches of a page (`NS_ERROR_OFFLINE`), but a reload gets through: the server sees the request and the fallback of the worker never runs, so no reload reaches the offline page. Probe: `offline2`. | `s8_notify.mjs` opens both pages through a relay and closes its door (H-03, H-04). |
| Revoked blob address | An `Image` loads it from the image cache when it loaded that address before. Probe: `revoke2`. | `s6_images.mjs` (F-019) adds a fragment of its own to each probe. |
| Smaller things | The first `about:blank` fires `load`. An aborted request says `NS_ERROR_ABORT`. A scroller is a Tab stop that is named by its text. The `:hover` of a control that a scroll moves under the pointer comes late. The text of the TypeError for a JSON null answer is its own, and the Rust page words it as Chromium does (`docs/rust-rewrite/decisions/ui-s9-settings.tsv`, row 13). The IME scenarios of `s4_submit.mjs` use the DevTools protocol, so they run in Chromium only, in WebKit as in Firefox. Home and End do not move the caret of a box on a Mac, in Firefox and in WebKit (probe: `home`). A real paste of a picture gives Firefox a file item with no file behind it, and `getAsFile()` is null (probe: `realpaste3`). | `s2_live.mjs`, `s11_story.mjs` and `s13_a11y.mjs` allow for the first three. `s9_settings.mjs` moves the pointer to the corner before the layout views and leaves the JSON null case out in Firefox and WebKit. `s5_composer.mjs` (D-25) also presses the key that moves the caret on a Mac (Cmd+Left and Cmd+Right). `s6_images.mjs` and the matrix paste a picture with a synthetic event, as the `ClipboardEvent` row says. |

The title flash of `s8_notify.mjs` (F-02) is a test of timing: the last snapshot sits near a tick of the one-second flash, and a slow engine lands on either side. That scenario cuts the flash prefix from the title. F-04 and F-11 test the flash.

Each script ends with the line `K-02 Rust-page console: 0 errors, 0 warnings and 0 page errors that no check allowed`. A script names each console line that it provokes on purpose with `allowNoise(pattern, reason)`. `FAILED_LOAD` stands for the line that Chromium and WebKit write for each failed request. A line that no script names is listed and counts as a finding.

The record of the Firefox run is in `docs/rust-rewrite/evidence/final/firefox/`. Its folder `probes/` has, for most rows of the table above, a short script that shows the difference alone, with its output. `tests/test_browser_scripts_firefox.py` pins the four places that fail in silence: a console listener that a script makes for itself, a `route.fetch()`, a `ClipboardEvent` without the property of the instance, and an `allowNoise` call without a reason.

## Frames in Chromium

Chromium gave a page between 10 and 35 frames a second on the Mac that ran these scripts, and the rate changed from minute to minute. WebKit on the same Mac gave 54 to 60. I did not find what sets the rate of Chromium. `docs/rust-rewrite/evidence/final/s10-frame-rate/` has the measurements.

`s10_theme.mjs` samples the sprout loop at every frame in its checks I-03 and I-04. The loop runs at 12 fps, so a page that gets fewer than about 24 frames a second (twice the rate of the loop) can skip frames. The old page and the Rust page then draw different sets of frames, and the checks fail with no change in either page. Without a flag, the Chromium half of the script failed in each of three runs in a row, and in the full run before them. So `s10_theme.mjs` starts Chromium with `--disable-frame-rate-limit`, in `launchOptions`. A page that draws then gets its frames back to back (7,000 a second in a test page that draws a canvas at every frame).

With the flag, the script passed every Chromium run in the state of the Mac that made it fail: three runs, each with 59 frames in both pages and all 59 equal. Under 12 busy loops and a load of 25 to 30 it passed two of three runs. In the third, the old page lacked one frame in one theme, so a Mac that busy can still make a page or the sampler miss a frame. WebKit starts as before. No other script counts frames, and they start Chromium as before. `tests/test_browser_scripts_frame_rate.py` pins the flag, the single start of the browser and the figures of this section.

## Where the shared code is

`tools/ui-dev/lib.mjs` starts the servers, the proxy in front of the oracle and the browser. `tools/ui-dev/README.md` lists what it gives you.
