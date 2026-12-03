# Brief SZ: bring the page under the size gate

Slice name: `ui-size`. Branch: `rust-rewrite-ui-size`.

The page is the Web UI that runs in the browser. It is written in Rust and compiled to WebAssembly. The gate of `cargo xtask size-gate` is 430,000 bytes of brotli for `boot.js`, `app.js` and `app_bg.wasm` together. The user decided on 2026-12-03 that the gate stays and that the page gets smaller first. If the page is still over the gate after every lever below, report the numbers and stop. Do not raise the gate. Do not cut a feature.

## Where the page stands

On `rust-rewrite` at `2d3bf53e` (S1, S2, S5, S6, S7, S8, S9 and S10 merged, S3 and S4 not yet): `app_bg.wasm` 502,337 bytes, `app.js` 15,912, `boot.js` 323, total 518,572. S3 and S4 add more. The join job `ui-join-1` and the merge of S3 and S4 come before this job. Start from the `rust-rewrite` that you get, measure again, and report the numbers before and after each lever.

Per-crate size of the optimized code on that build, brotli of the function bodies of each crate (`tools/ui-dev/wasm-sizes.py`): `aiia_ui` 199 KB, `core` 59 KB, `comrak` 48 KB, `aiia_ui_core` 24 KB, `alloc` 20 KB, `serde_json` 18 KB, `aiia_ui_lottie` 17 KB, `aiia_ui_web` 14 KB, `js_sys` 9 KB, `serde` 7 KB, `aiia_ui_render` 5 KB. The data of the module (strings and tables) adds about 50 KB on top of the code. Inlined generics of Leptos, `web-sys` and `js-sys` count under `aiia_ui`, so that number is an upper bound for the code of the slices. Three single functions are large in the raw module: `aiia_ui_web::els::Els::bind_in` (76 KB raw), `aiia_ui::boot::boot` (64 KB raw) and `WebSurface::render` of the description (57 KB raw).

## Rules of this job

- Read `docs/rust-rewrite/worker-guide.md`, `docs/rust-rewrite/frontend/worker-guide-ui.md`, and the section "Bundle-size budget" of `docs/rust-rewrite/frontend/architecture.md`. Read `tools/ui-dev/README.md` for the browser setup.
- Stable Rust only. No nightly flags, no `RUSTC_BOOTSTRAP`, no `-Z` option. The toolchain is `~/.rustup/toolchains/stable-aarch64-apple-darwin`.
- Behavior stays as the slices proved it. Each lever ends with these checks, in this order: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aiia-ui -p aiia-ui-core -p aiia-ui-web -p aiia-ui-render -p aiia-ui-lottie --no-fail-fast`, `cargo xtask build-ui`, `cargo xtask size-gate`, and `tools/browser/run-all.sh` (Chromium, then WebKit, one script after the other). A lever that breaks a check is undone, and the reason goes into the decision log.
- Log each lever in `docs/rust-rewrite/decisions/ui-size.tsv` (`AIIA_SLICE=ui-size tools/decide.sh ...`): the lever, the size before and after in bytes of brotli, and what you checked.
- The machine is loaded by other workers. A timing test that fails under load is run again alone before you call it a failure. Browser scripts run one after the other, never in parallel.

## Step 0: make the measurement a command

Add `cargo xtask size-report`. It runs the steps of `build-ui` once more with the name section kept (`wasm-bindgen` without `--remove-name-section`, `wasm-opt` with `-g`) into a folder under the target directory. Then it prints the table of `tools/ui-dev/wasm-sizes.py` (code bytes and brotli of the function bodies per crate, and the 25 largest functions). It must not change the files that `build-ui` writes, and it must not change the gate. Use the table to pick the work of the next steps. Print the data section size too (strings and tables), because `wasm-sizes.py` counts only code.

## Levers, in this order

Do the cheap ones that change no behavior first. After each lever run the checks and write the new total in the log.

1. **Single large functions.** `Els::bind_in` binds about 145 ids of the page. A table of ids and one loop is smaller than 145 inlined lookups. `boot::boot` and `WebSurface::render` are large because generic code is inlined into them. Look at what is inlined (`#[inline(never)]` on the shared helpers, a function that takes `&dyn Trait` instead of a generic) and keep a change only if the brotli size drops.
2. **Build settings.** Try `opt-level = "s"` against `"z"` for the whole `release-wasm` profile and then per package (`[profile.release-wasm.package.<name>]`). Try `wasm-opt --converge`, `--low-memory-unused` and other passes that `wasm-opt` offers for size. Keep the pass list in `xtask/src/ui.rs` with a comment that says why. Try brotli window 24 for the module only if the gate measures the same file that the server sends (the server sends the `.br` file that `build-ui` writes).
3. **Dependencies and features.** For each dependency of the page crates, read `Cargo.toml` and turn off every default feature that the page does not use. Look for `format!` and `Debug` on hot paths, for `serde_json::Value` where a typed struct works, for a second JSON parser, for `unicode-*` tables that nothing needs, and for the `fmt` machinery of floats (`core::num::flt2dec`) that a float print pulls in. Keep `float_roundtrip` of `serde_json` unless a test proves that a number in the page is not affected.
4. **Markdown.** The user approved `marked.js` instead of `comrak` when the page is over the gate. `comrak` is 48 KB brotli in the code plus its tables. `marked.js` is 14,417 bytes on the wire today and is third-party code, like Prism and MathJax. Do this lever only if levers 1 to 3 do not bring the page under the gate. First read how `aiia-ui-render` and `description/` use `comrak` and which page rules sit on top of it (math slots, code blocks, link rules, sanitizing). Then call `marked.parse` through `wasm-bindgen` and keep the rules that are Rust. The vectors of the render slice (`contract/vectors/ui_render*.json*`) must stay equal. The file is `src/ai_intervention_agent/static/js/marked.js` (the server embeds it), and the page loads it the way the oracle does. Say in the report which bytes are now third-party JS.
5. **Settings dialog in a second module.** Only if the page is still over the gate. A second WebAssembly module carries its own copy of the runtime, so measure the total before you build it: first load must go down by more than the extra copy costs in total. Do not start this lever without a measured plan in the log. If you start it, `size-gate` must print the first-load files and the lazy files on separate lines, and the gate counts the first-load files only. Say so in the report in plain words.

## Limits

Commit in small verified steps, at least once an hour. Run each long command with `timeout` (for example `timeout 1500`). Never start a command that waits for input. The contract harness claims server ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder. Stop within 180 minutes. Do not start a command that runs longer than 10 minutes in the last 20 minutes. Commit, then write the report, even if an item is open, and list each open item with the file and the reason.

## Report

Goal, what changed, a table of the total size before and after each lever, the final per-crate table, what is third-party JS now (if lever 4 ran), the checks that you ran with their results, open items, and the branch and last commit. Under 60 lines.
