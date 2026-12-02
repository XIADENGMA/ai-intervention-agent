# Brief F4: the Lottie player

Slice name: `ui-lottie`. Branch: `rust-rewrite-ui-lottie`. Read `docs/rust-rewrite/frontend/worker-guide-ui.md` first.

## Goal

Build `crates/aiia-ui-lottie`: a player for the static subset of Lottie that the page's animations use, drawn on a Canvas2D, with the same pixels as `lottie-web`. The user decided to ship a hand-written renderer and to drop `lottie.min.js`. The research is in `docs/rust-rewrite/frontend/architecture.md` section 8 and `risks.md` R-01. It built a 146-line prototype that matched `lottie-web` on all 72 frames of `sprout.json` in five canvas setups (`/private/tmp/aiia-frontend-research/exp/` may still hold it, with `lottie_scan.py`). Use it as a start if it exists.

## What to build

1. A parser for the subset: precompositions with in and out frames, shape layers, groups, paths (`sh`), fills (`fl`), merge paths (`mm`), transforms (`tr`), static properties only. A frame number in, draw commands out. The same file at the same frame must give the same path geometry as `lottie-web`.
2. The drawing through a trait (`Canvas2d` with `begin_path`, `move_to`, `bezier_curve_to`, `close_path`, `fill`, `set_fill_style`, `save`, `restore`, `transform`, and so on) so that the drawing code tests on the host with a recording canvas. A `wasm32` implementation of the trait over `web-sys::CanvasRenderingContext2d` goes behind `cfg(target_arch = "wasm32")` or a feature. Add a `Player` that owns the frame clock: loop, pause on hidden page and on blur, resume, the dark-theme color inversion (`app.js:350-375`) and rebuild after a theme change (50 ms), the inline SVG fallback hook (`app.js:433-474`), and the cleanup of its frame request on drop. The pure parts (frame choice from time, loop rule) take time as an argument.
3. A scan: `cargo xtask lottie-scan [files]` (add the subcommand to `xtask/`) that reads every `static/lottie/*.json` and fails if a file uses a feature the renderer lacks (animated properties, masks, mattes, effects, gradients, strokes, repeaters, text, images, time remap, trim paths, rounded corners, and so on). It prints a table per file. `hourglass.json` has animated properties and strokes and no caller: the scan must say that it is not supported, and must not fail the run for files that no page loads (give the scan a list of the files the page loads, or an allowlist with a reason).
4. Pixel parity: a dev tool (a script under `tools/` that uses Playwright in Chromium and WebKit, installed in a temporary folder) that draws every frame of a file with `lottie-web` (`static/js/lottie.min.js`) and with your player (built to WASM, loaded in a test page) on canvases of several sizes, in light and dark mode, at a device pixel ratio of 1 and 2, and reports the number of pixels that differ by more than 48 in any channel and the mean difference. Run it on `sprout.json` (in the repo) and on the five new animations of the owner's unfinished work, read from `/Users/xiadengma/Downloads/arch/ai-intervention-agent/src/ai_intervention_agent/static/lottie/` (`checkmark.json`, `confetti.json`, `fireworks.json`, `shapes.json`, `windows.json`). Do not copy those five files into the repository. The threshold is in `parity-checklist.md` section 1.
5. Size: build for `wasm32-unknown-unknown` with `release-wasm`, run `wasm-opt -Oz` and `brotli -q 11`, report the bytes (the research got about 22 KB br with its own `serde_json`).

## Tests you must write

Host tests with a recording canvas on all six files (the recorded command stream is compared with a stream recorded from `lottie-web` in Node using a canvas mock, if you can do it; otherwise compare geometry in the browser run), a test for the loop and pause rules with a fake clock, the scan on a table of small hand-made files that use each unsupported feature, and the pixel parity report as evidence in your report (do not commit its images).

## Out of scope

The page wiring (`app.js:153-603` outside the Lottie parts: the app worker does it), animated properties.
