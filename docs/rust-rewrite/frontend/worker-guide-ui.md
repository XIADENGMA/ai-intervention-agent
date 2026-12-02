# Worker guide for the page (frontend slices)

Read `docs/rust-rewrite/worker-guide.md` first. Its rules hold here. This file changes what differs for the page. The page is the Web UI that runs in the browser. It is ported from 24 JavaScript files to Rust compiled to WebAssembly.

## What to read before you write code

1. The part of `docs/rust-rewrite/frontend/` that your brief names. At least `architecture.md` (sections 3 to 6), `slices.md` (your slice), `features.md` (your feature ids), `parity-checklist.md` (your rows) and `risks.md` (your risks). `inventory.md` and `api-usage.md` map files, ids and requests.
2. Every JavaScript line of your slice, in full. The ranges are in `slices.md`.
3. The tests under `tests/` that name your JavaScript files. Most read the source text. A few run it in Node (grep for `node`). The ones that run it show the intended behavior.
4. If your slice has a feature that the unfinished work of the main tree changes, unpack `docs/rust-rewrite/wip-main/main-wip.tar.gz` into `/private/tmp/wip-main` and read the part of the patch for your files. Write what the Rust page will need into your report. Do not copy the patch into code.

## The crates

| Crate | Holds | Rules |
| --- | --- | --- |
| `aiia-types` | Request, response and event types shared with the server | `serde` only |
| `aiia-ui-core` | Pure logic. Time is an argument | Names no `web_sys`, `js_sys` or `wasm_bindgen`. Tested on the host with plain `cargo test` |
| `aiia-ui-web` | Typed wrappers over browser APIs | Every listener, timer and observer is a guard that undoes itself on drop. No `Closure::forget`, no `Box::leak`. One place for the `web-sys` feature list |
| `aiia-ui-render` | The Markdown pipeline | Its string logic builds and tests on the host |
| `aiia-ui-lottie` | The Canvas2D animation player | Draws through a trait, so the drawing code tests on the host |
| `aiia-ui` | The app: Leptos stores and components, boot | The crate that `cargo xtask build-ui` compiles for `wasm32-unknown-unknown` |

Budget: at most 430 KB of brotli for the glue and the module on first load. Do not add the `regex` crate to a page crate (it costs 565 KB). Scan strings by hand, or use `js_sys::RegExp` in `aiia-ui-web`. Avoid `serde_json::Value` in hot types. `std::time` does not work on `wasm32-unknown-unknown`: take the time as an argument.

## Proving behavior: JavaScript vectors

The Python oracle does not run the page. The old JavaScript is the oracle. The method is the same as for Python functions:

1. Write a recorder `tools/golden/js/<name>.mjs`. Start from `tools/golden/js/_util.mjs`. It gives a seeded generator, the tricky characters, `writeVectors` and `loadPageScripts`, which loads the old classic scripts into a Node `vm` context with a stubbed browser. Stub only what the function under test touches.
2. The recorder calls the old function on structured inputs and writes `contract/vectors/ui_<name>.json` (or `.json.gz` above 256 KB, under 400 KB stored). Inputs are generated around each rule of the function, plus random strings. For state machines and timers, the input is a script of events with times, and the output is what the old code did after each one. The recorder must give the same bytes on every run. Check it with `shasum` on two runs.
3. A Rust test in the crate's `tests/` folder loads the file with `aiia_contract::vectors::{load, Replay}` (add `aiia-contract` as a dev-dependency) and compares. Every module has one.
4. Mutation check: break one rule in Rust, see the replay fail, restore. Do it for every rule that you port. Record the result in your decision log.
5. When the old script cannot run in Node because it needs a real layout engine (focus, selection, IME, canvas pixels), say so in your report and cover the behavior in the browser checks below.

## Browser checks

Install Playwright in a temporary folder, for example `npm i playwright` in `/private/tmp/aiia-pw`. The browsers are cached in `~/Library/Caches/ms-playwright` (Chromium and WebKit). Run the oracle with `tools/golden/serve.py` (see the worker guide) and compare the old page with the new one by the rows of `parity-checklist.md`. Use real timers with short timeouts for time-dependent rows. Report each row as pass or fail with the run that shows it.

## What to hand back

The same as the worker guide, with these changes: the API map is `docs/rust-rewrite/api/ui-<slice>.md` and maps every top-level name of your JavaScript files to its Rust path or to "dropped" with a reason; the decision log is `docs/rust-rewrite/decisions/<slice>.tsv`; the report states the brotli size of what your slice adds when `cargo xtask build-ui` exists.
