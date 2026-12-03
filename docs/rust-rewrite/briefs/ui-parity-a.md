# Brief PA: every browser script green on the joined page, and the rows that have no script

Slice name: `ui-parity-a`. Branch: `rust-rewrite-ui-parity-a`.

The page (the Web UI that runs in the browser) is written in Rust and compiled to WebAssembly. All ten slices and both joins are merged. Each slice has a browser script `tools/browser/s*_*.mjs` that runs the same steps on the old page (served by the Python oracle) and on the Rust page, and compares them in Chromium and WebKit. `tools/browser/run-all.sh` runs them one after the other. The completion criterion 9 of `docs/rust-rewrite/PLAN.md` asks for proof that the new page equals the old one in real browsers. This job makes the existing scripts green on the joined page and closes the rows of `docs/rust-rewrite/frontend/parity-checklist.md` that no script proves. Another job (`ui-parity-b`) builds the screenshot and DOM matrix. Do not do that part.

## Rules of this job

- Read `docs/rust-rewrite/worker-guide.md`, `docs/rust-rewrite/frontend/worker-guide-ui.md`, `tools/ui-dev/README.md`, `docs/rust-rewrite/frontend/evidence/ui-join-2.md` and `docs/rust-rewrite/api/ui-join-2.md` first.
- A failing check is one of three things: a fault of the script (a race, a path in a compared text, a timeout), a real difference of the Rust page, or a difference that the user's decisions allow. Find which, with evidence. A fault of the script: fix the script and say why. A real difference: fix the Rust page in the owner's module with a small change, and a recording or a test that fails without the change (the mutation check). An allowed difference: put it in the evidence page with the decision that allows it (`docs/rust-rewrite/decisions*`). Do not weaken a check to make it pass. Do not delete a check.
- The size job is merged. The page is 424,968 bytes of Brotli against the gate of 430,000, so 5,032 bytes are left, and other jobs still add code. Run `cargo xtask build-ui && cargo xtask size-gate` after every change of Rust page code and keep each fix small (a fix that costs more than 1 KB needs a line in the decision log). The page parses Markdown with `marked.js` now (`crates/aiia-ui/src/description/web/marked.rs`); `comrak` stays for the host build and the recorded vectors. Do not raise the size gate. Do not edit the Python baseline `src/ai_intervention_agent/*.py`.
- The machine is loaded by other workers. A check that fails under load is run again alone before you call it a failure. Run browser scripts one after the other, never in parallel: the oracle answers `429` to a client that asks too fast. `AIIA_SLICE=ui-parity-a tools/decide.sh ...` writes a row of the decision log `docs/rust-rewrite/decisions/ui-parity-a.tsv`.
- Stable Rust only. Never `git commit --no-verify`. Never push. Do not touch the main checkout.

## The failures that the baseline of `ui-join-2` showed

`docs/rust-rewrite/frontend/evidence/ui-join-2.md` holds the table. Chromium only; WebKit did not run, and most scripts did not run again after the join. Take them in this order.

1. `s1_foundation`, `S1-teardown`: one `setTimeout` of the glue is left after `teardown()`. Find out whether the page code or the generated glue holds it. If it is the glue, say so, and make the check name what it allows.
2. `s1b_server`, `S1b-page` in en, zh-CN and zh-TW: the check compares the text of the Rust page and of the page behind the proxy at one instant, and the two pages have not both switched to the waiting card. Make the check wait for both with a deadline and a message.
3. `s2_live`, `S2-start` and `H-07`: the Rust page reads the prompts three times before the first list read and reads the list a third time; the old page reads the third prompts after the first list; a gap warning gives two list reads in the Rust page and none in the old page. These are differences of the request sequence. Read `docs/rust-rewrite/frontend/api-usage.md` ("First-load sequence") and the old scripts (`multi_task.js`, `app.js`), and decide for each whether the old page does it (then the Rust page is wrong) or whether the order is only a timing difference that the old page has too under another load.
4. `s9_settings`, 26 rows of `G-02`, `G-03` and `S9-open`: the compared text holds the work folder of each page (`...-old/oracle-state` and `...-new/oracle-state`). Normalize the work folder in the script.
5. `s10_theme`, `I-02`, three rows: the console holds `429 Too Many Requests` from the oracle. Find the request that the page sends too fast. If the old page sends it too, the check must allow that status for that path, with a comment. If only the Rust page does, fix the Rust page.
6. `s3_tabs`: the sections `hint` and `state` did not run after the join (`B-14`, `B-16`, `B-19`).
7. Every other script did not run after the join. Run them all, Chromium first, then WebKit.
8. `s7_render.mjs --only corpus` with the new override `AIIA_S7_CORPUS` replays 1,447 recorded texts through the old page and the Rust page. 1,435 give the same DOM and 12 differ, all in the language label of one code toolbar. The 12 are fences whose info string is upper case (`TEXT`) or holds characters that the language pattern of Prism does not take (`+x`, a Chinese name, `<script>...`, `&quot;...`). The old page shows no label for `TEXT` and the label `NONE` for the others; the Rust page shows `TEXT` and no label. This is a real difference. The fix is in `crates/aiia-ui-render/src/passes.rs` (`push_code_toolbar` and the language read from the class). Fix it, lock it with a recorded case, and run the corpus again.
9. `s6_images.mjs` fails four rows in WebKit and passes 183 of 183 in Chromium. D-09 (`photo-wide`): the strip shows `wide.jpg (44.7 KB)` on the old page and `(44.6 KB)` on the Rust page, the size of the picture after the shrink. Check the quality argument that the Rust page passes to the encoder (a float that arrives as `0.800000011920929` in place of `0.8`, for example) and the order of the calls. D-14, D-15 and F-019 read a WebKit console line about a notification prompt without a gesture as an error of the Rust page. Find out whether the old page makes the same request at start and the line is only a harness matter (then allow the line for both pages, with a comment) or whether the Rust page asks at another time (then fix it).

## Rows that have no script

`python3 tools/ui-dev/checklist-xref.py` lists the rows of the checklist with no script, no evidence line, or an evidence line that names a stand-in. The join job named these:

- `G-12`: `page.noContent.newTasks` with 1 and with 2 (no script shows it).
- `J-01`, `J-02`, `J-03`: the offline page, the token wall (wrong token, then the limit with `Retry-After`), the not-found page. Write `tools/browser/s12_pages.mjs`. It opens each page on the oracle and on the Rust server, with a real browser, and compares the markup and the text in the three languages, the answers of the token wall and the wait text. The Rust server needs the token wall to be on: read how `s1b_server.mjs` starts it and how `contract/scenarios` turn the token on.
- `A-06`: the first paint with the dark theme stored. Capture the page at `DOMContentLoaded`, before the first frame if the engine allows it, on both pages, and compare. Say what you could not capture.
- `A-09`: the "copied" pill of a task id. `s3_tabs` B-07 holds it; run it.
- `K-02`: no console error and no page error in any row of any script. Make `run-all.sh` print, for each script, the number of console errors and warnings of the Rust page that no check allowed.
- `K-04`: all scripts in WebKit. The result of the run above.
- `K-05`: the Tab order and the `aria-*` attributes. `s3_tabs` compares the tabs. Add a walk of the whole page (every focusable element, in order, on both pages, with role, name and `aria-*`) in a new script `tools/browser/s13_a11y.mjs`, for the waiting page, one task, three tasks and the open settings dialog.
- `A-05` and `K-06` are manual rows (the address bar; Firefox). Say so in the evidence page. Run `K-06` in Firefox only if a Playwright Firefox is installed (`ls ~/Library/Caches/ms-playwright`); do not install a browser.

## Check the whole page

1. `cargo xtask build-ui`, `cargo build -p ai-intervention-agent`, then `tools/browser/run-all.sh` for Chromium and WebKit. Write the result into `docs/rust-rewrite/frontend/evidence/ui-parity-a.md` as a table of script, engine and passed/total, before and after your fixes.
2. After each fix of Rust code: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aiia-ui -p aiia-ui-core -p aiia-ui-web -p aiia-ui-render -p aiia-ui-lottie -p aiia-types --no-fail-fast`, and the script of the slice in both engines.
3. At the end: `cargo test --workspace --no-fail-fast`, `cargo xtask contract verify`, `cargo xtask contract mcp-verify`.

## Limits

Commit in small verified steps, at least once an hour. Run each long command with `timeout` (for example `timeout 1500`). Never start a command that waits for input. The contract harness claims server ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder. Undo each probe edit of product code with `git checkout -- <file>` in the same shell command that reads its result, and read `git diff --stat` before each commit. Stop within 180 minutes. Do not start a command that runs longer than 10 minutes in the last 20 minutes. Commit, then write the report, even if an item is open, and list each open item with the file and the reason.

## Report

Goal, what changed, the table of scripts with the numbers before and after, each difference with its class (script fault, real, allowed) and what you did, the rows that are closed and the rows that are open (with the reason), the checks you ran with their results, the branch and the last commit. Under 60 lines.
