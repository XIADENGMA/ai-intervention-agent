# Brief PB: the screenshot and DOM matrix of the old page and the Rust page

Slice name: `ui-parity-b`. Branch: `rust-rewrite-ui-parity-b`.

The page (the Web UI that runs in the browser) is written in Rust and compiled to WebAssembly. All ten slices and both joins are merged. The completion criterion 9 of `docs/rust-rewrite/PLAN.md` says: the new page equals the old page in real browsers, in the DOM structure, in screenshots in the light and the dark theme, on a desktop and a phone, in the three languages, and in the interactions. The slice scripts `tools/browser/s*_*.mjs` prove the interactions row by row. Nothing yet compares whole pages as a person sees them. This job builds that comparison. Another job (`ui-parity-a`) makes the slice scripts green. Do not do its work.

## Rules of this job

- Read `docs/rust-rewrite/worker-guide.md`, `docs/rust-rewrite/frontend/worker-guide-ui.md`, `tools/ui-dev/README.md`, `docs/rust-rewrite/frontend/parity-checklist.md` (the rows `K-01`, `K-03`, `K-05`, section 1 "Setup" and the compare methods) and `docs/rust-rewrite/frontend/evidence/ui-join-2.md` first.
- The old page is served by the Python oracle (`startOracle` of `tools/ui-dev/lib.mjs`). The new page is served by the Rust server (`startRust`, `AIIA_WASM_UI=1`). Both get the same data through the same API calls, in the same order. Where a state needs a step that only one server supports, use the proxy of `lib.mjs` and say so.
- A difference is one of three things: a fault of the comparison (a clock, a caret, an animation frame, a scrollbar, a font that loads late), a real difference of the Rust page, or a difference that the user's decisions allow (`docs/rust-rewrite/decisions*`; for example Markdown from `marked.js`, which a size job may bring, can differ from `comrak` in a corner that the vectors name). Find which, with evidence. A fault of the comparison: make the run deterministic (freeze the clock, wait for fonts and `requestAnimationFrame`, stop the caret, stop CSS and Lottie animation at a fixed frame, set `prefers-reduced-motion` only where both pages honor it). A real difference: fix the Rust page in the owner's module with a small change and a test that fails without it. An allowed difference: write it down with its decision. Do not weaken the threshold to make a cell pass.
- The size job is merged. The page is 424,968 bytes of Brotli against the gate of 430,000, so 5,032 bytes are left, and other jobs still add code. Run `cargo xtask build-ui && cargo xtask size-gate` after every change of Rust page code and keep each fix small (a fix that costs more than 1 KB needs a line in the decision log). The page parses Markdown with `marked.js` now (`crates/aiia-ui/src/description/web/marked.rs`); `comrak` stays for the host build and the recorded vectors. Do not raise the size gate. Do not edit the Python baseline `src/ai_intervention_agent/*.py`. Stable Rust only. Never `git commit --no-verify`. Never push. Do not touch the main checkout.
- The machine is loaded by other workers. A cell that fails under load is run again alone before you call it a failure. Run browser jobs one after the other. `AIIA_SLICE=ui-parity-b tools/decide.sh ...` writes a row of the decision log `docs/rust-rewrite/decisions/ui-parity-b.tsv`.

## What to build

`tools/browser/k_matrix.mjs` (and a shared module if it grows past 600 lines). It runs a matrix of cells. A cell is an engine (Chromium, WebKit), a viewport (desktop 1280 by 900, phone 390 by 844), a theme (light, dark), a language (`en`, `zh-CN`, `zh-TW`) and a state. The states are the ones of row `K-01`:

1. the waiting page (no task);
2. one task with a Markdown prompt (a heading, a list, a code block, a link, a table), three options with one ticked, and one image;
3. three tasks (three tabs), the second active, one with a countdown;
4. the composer with typed text, a pasted image and the slash menu open;
5. the settings dialog, one picture for each of its sections (read how `s9_settings.mjs` opens them);
6. the shortcut help;
7. the image viewer (the modal);
8. a toast and an inline status message;
9. the closed card ("service stopped").

For each cell the script records, on both pages:

- the DOM, normalized as the checklist says (attributes sorted, whitespace collapsed, the nonce and `?v=` values removed), reduced to a tree of tag, id, class set, `role`, `aria-*`, `hidden` and `data-*` and the visible text (row `A-02`: the same 145 ids; row `K-05`: the same Tab order and `aria-*` attributes);
- a screenshot of the viewport (and, for the long states, of the full page), light and dark. The pass rule is the one of the checklist: at most 0.1 percent of the pixels differ by more than 48 in any channel. Implement the comparison in the script (a raw RGBA compare with a decoder that needs no new dependency, or `pngjs` installed in `/private/tmp/aiia-pw` only). Write the picture of each page and a difference picture for a failed cell under `/private/tmp/aiia-parity-b/`. Copy at most twelve failing pairs, each at most 200 KB, into `docs/rust-rewrite/frontend/evidence/shots/` for the report; do not commit more;
- the console messages and page errors (row `K-02`).

Then measure row `K-03`: the bytes of the first load and `DOMContentLoaded` of each page, ten loads each, median and worst, in Chromium. The rule is at most twice the 217 ms of the old page. Report the numbers; do not tune for them.

The script prints one line for each cell (`engine viewport theme lang state dom=same|diff shot=0.03%|FAIL`) and a table at the end, and exits 1 when a cell fails. It takes `--engine`, `--only STATE`, `--lang`, `--theme`, `--viewport` and `--out`. A full run is long; keep each state a separate run so that a failure can be repeated alone. Add it to `tools/browser/run-all.sh` only as an optional group (`--only k_matrix`) so that the default run stays as it was.

## What to hand back

`docs/rust-rewrite/frontend/evidence/ui-parity-b.md`: the method, the numbers of the full run (cells, pass, fail, with the engine split), the table of differences with their class (fault, real, allowed) and what you did, the `K-03` numbers, and the rows closed (`K-01`, `K-03`, `K-05`, `A-02`). Then the checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aiia-ui -p aiia-ui-core -p aiia-ui-web -p aiia-ui-render -p aiia-ui-lottie -p aiia-types --no-fail-fast` after each change of Rust code, and at the end `cargo test --workspace --no-fail-fast`, `cargo xtask contract verify`, `cargo xtask contract mcp-verify`.

## Limits

Commit in small verified steps, at least once an hour. Run each long command with `timeout` (for example `timeout 1500`). Never start a command that waits for input. The contract harness claims server ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder. Undo each probe edit of product code with `git checkout -- <file>` in the same shell command that reads its result, and read `git diff --stat` before each commit. Stop within 180 minutes. Do not start a command that runs longer than 10 minutes in the last 20 minutes. Commit, then write the report, even if an item is open, and list each open item with the file and the reason.

## Report

Goal, what changed, the cell counts before and after your fixes, each difference with its class and what you did, the `K-03` numbers, the rows closed and open, the checks you ran with their results, the branch and the last commit. Under 60 lines.
