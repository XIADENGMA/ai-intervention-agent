# API map: ui-size

This slice has no Python file. It brings the WASM page under the gate of `cargo xtask size-gate`: 430,000 bytes of Brotli for `boot.js`, `app.js` and `app_bg.wasm`. The log of every choice, with the sizes before and after, is `docs/rust-rewrite/decisions/ui-size.tsv`.

## Sizes

Brotli quality 11, window 22, as the gate counts. The baseline is `rust-rewrite` at 9c062e4f.

| Step | `app_bg.wasm` | `app.js` | Total | Change |
| --- | --- | --- | --- | --- |
| Baseline | 546,166 | 16,284 | 562,773 | |
| Lever 1: ids bound from one table, listeners registered through one function | 539,235 | 16,269 | 555,827 | -6,946 |
| Lever 4: `marked.js` parses, `comrak` stays on the host | 444,877 | 16,509 | 461,709 | -94,118 |
| Lever 2: `wasm-opt` inlining limits at zero and `--low-memory-unused` | 419,141 | 16,509 | 435,973 | -25,736 |
| Lever 3: `Number(text)` reads decimals with `serde_json` | 408,136 | 16,509 | 424,968 | -11,005 |

`boot.js` is 323 bytes in every row. The gate passes with 5,032 bytes to spare. Lever 5, the settings dialog in a second module, was not started, because the gate was met without it.

Third-party JavaScript: the page asks `marked.js` (47,956 bytes, 14,417 on the wire) to parse. The shell loaded it in the wasm mode before this change, so the first load gained no byte. The gate counts glue plus WASM, as `architecture.md` section 12 defines the budget, so these 14,417 bytes are outside the 424,968. `prism.min.js` and the MathJax loader are also outside, as before.

## What the final module holds

`cargo xtask size-report`, code bytes raw and Brotli at quality 9 (the gate uses quality 11).

| Crate | Code | Share | Brotli |
| --- | --- | --- | --- |
| `aiia_ui` | 311,612 | 28.1% | 116,296 |
| `core` | 170,140 | 15.3% | 52,692 |
| `alloc` | 129,975 | 11.7% | 33,735 |
| `aiia_ui_core` | 124,366 | 11.2% | 51,957 |
| `serde_json` | 76,369 | 6.9% | 23,568 |
| `aiia_ui_web` | 46,422 | 4.2% | 15,800 |
| `reactive_graph` | 34,251 | 3.1% | 7,363 |
| `hashbrown` | 31,920 | 2.9% | 8,082 |
| `aiia_ui_lottie` | 30,883 | 2.8% | 13,172 |
| `aiia_ui_render` | 21,137 | 1.9% | 9,958 |
| 17 others (`web_sys`, `wasm_bindgen`, `js_sys`, `futures_util`, ...) | 133,386 | 12.0% | 45,334 |

The data section is 157,705 bytes (59,596 after Brotli), and the 21,999 bytes of imports are 7,754 after Brotli.

## Names that are new or changed

| Rust | Notes |
| --- | --- |
| `aiia_ui_render::render_using(markdown, urls, parse)` | The pipeline with the parser of the caller. `parse` gives the markup of the Markdown, or `None` when the parser failed, and the text then shows as a plain block. The size cap, the math slots and the passes stay in this crate. |
| `aiia_ui_render::render_with(markdown, urls)` | The same signature as before. It is `render_using` over `comrak`, which the host build and the recorded vectors use. |
| `aiia_ui_render::raw_html_as_text(text, block)` | The `renderer.html` hook of `dom-security.js`: the HTML that the author typed shows as text. Fourteen answers recorded from Node check it. |
| `aiia_ui_render::limits::shorten_space_runs(text)` | The `preprocess` hook of `dom-security.js`: a run of 1,024 spaces or more becomes 1,023. |
| `aiia_ui::description::web::marked::parse(text)` | The page side of the parser seam. It sets up `marked` once, with the rules of `dom-security.js` as Rust closures, and calls `marked.parse`. |
| `cargo xtask size-report [--module FILE]` | Builds the page again with the name section kept and prints the sections, the code by crate and by module, and the largest functions and data segments. It writes none of the files of `build-ui`. |
| `WASM_OPT_ARGS` in `xtask/src/ui.rs` | The `wasm-opt` pass list, with the reason for each flag. |
| `AIIA_S7_CORPUS` | Names a file of `{name, text}` for `tools/browser/s7_render.mjs` to replay in place of the 115 prompts. |

## What was tried and left out

Sizes are of the module alone, after Brotli, on the module of lever 4.

| Try | Result |
| --- | --- |
| `opt-level = "s"` for the whole `release-wasm` profile | 43 KB larger |
| LLVM `-inline-threshold` of -20000, -200, -5 and 25 | 25 KB, 25 KB, 3 KB and 9 KB larger |
| `wasm-opt` `-Os`, `-O1`, `-O2`, `-O3` | 1 to 9 KB larger than `-Oz` |
| `--converge`, `--code-folding`, `--merge-similar-functions`, `--gufa-optimizing` | no gain |
| `--remap-path-prefix` for the registry and the workspace | 0.8 KB larger |
| Brotli window 24 | same size as 22, because the module is smaller than the window |

The reason for the inlining limits: Brotli finds fewer repeats in code that `wasm-opt` inlined into its one caller, so the page gets larger by more than the function was worth.
