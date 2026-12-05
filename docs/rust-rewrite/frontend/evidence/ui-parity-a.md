# Evidence: ui-parity-a

Every browser script `tools/browser/s*_*.mjs` and `g_page_c.mjs`, run on the joined Rust page in
Chromium 1248 and WebKit 2370 (Playwright 1.64.0, headless, viewport 1280 by 900). The old page
comes from the Python oracle. The Rust page is the WebAssembly build of this branch, served by the
dev proxy or by the Rust server, as each script says in its header. Firefox is not installed in
`~/Library/Caches/ms-playwright`, and no browser was installed in this round. A later round installed Firefox 157.0
in a folder of its own and ran the scripts there (`../../evidence/final/firefox/README.md`).

## Result

| Script | Engine | Before | After |
| --- | --- | --- | --- |
| `s1_foundation` | chromium | 58/60 | 63/64 |
| `s1_foundation` | webkit | 59/60 | 64/64 |
| `s1b_server` | chromium | 82/82 | 85/85 |
| `s1b_server` | webkit | 82/82 | 85/85 |
| `s2_live` | chromium | 45/45 | 45/45 |
| `s2_live` | webkit | 45/45 | 44/45 |
| `s3_tabs` | chromium | 29/29 | 32/32 |
| `s3_tabs` | webkit | 29/29 | 32/32 |
| `s4_submit` | chromium | 168/168 | 168/168 |
| `s4_submit` | webkit | 164/164 | 164/164 |
| `s5_composer` | chromium | 383/383 | 383/383 |
| `s5_composer` | webkit | 378/378 | 378/378 |
| `s6_images` | chromium | 183/183 | 183/183 |
| `s6_images` | webkit | 179/183 | 184/184 |
| `s7_render` | chromium | 98/98 | 98/98 |
| `s7_render` | webkit | 98/98 | 98/98 |
| `s8_notify` | chromium | 370/371 | 369/370 |
| `s8_notify` | webkit | 372/372 | 372/372 |
| `s9_settings` | chromium | 319/345 | 345/345 |
| `s9_settings` | webkit | 318/344 | 344/344 |
| `s10_theme` | chromium | 155/167 | 175/178 |
| `s10_theme` | webkit | 162/167 | 178/178 |
| `s11_story` | chromium | 77/77 | 77/77 |
| `s11_story` | webkit | 77/77 | 77/77 |
| `s12_pages` | chromium | - | 153/153 |
| `s12_pages` | webkit | - | 153/153 |
| `s13_a11y` | chromium | - | 24/24 |
| `s13_a11y` | webkit | - | 24/24 |
| `g_page_c` | chromium | 66/66 | 66/66 |
| `g_page_c` | webkit | 66/66 | 66/66 |

Before is the baseline run of the tree at the start of the job (23:33 to 00:25 CST). After is the run
of the final tree (01:20 CST onward). In both runs the two engines ran at the same time, one script
after another in each engine. That load makes timing rows fail that pass alone, so a failing script
was rerun alone before it was called a failure.

The table shows the raw numbers of the runs. The rows that failed only under that load are in the
next section, with the result of the rerun alone.

New or longer scripts: `s12_pages` is new (J-01 to J-03). `s13_a11y` is new (K-05). `s3_tabs` has the
section `plural` (G-12) and `s10_theme` has the section `first-paint` (A-06). `s1_foundation` and
`s1b_server` have more checks after the teardown and wait changes.

The run of 01:20 did not list `s12_pages` and `s13_a11y`, and it used the `s3_tabs` of that time. The
rows of these three scripts come from `run-all.sh` runs of the final tree (`s3_tabs` and `s13_a11y` at
02:06 CST, `s12_pages` at 02:16 CST).

## Differences found and what was done

Each failing check of the baseline is one of three kinds. A script fault was fixed in the script. A
real difference was fixed in the Rust page. An allowed difference is kept, with the decision that
allows it. The decisions are in `docs/rust-rewrite/decisions/ui-parity-a.tsv`.

| Script and row | Engine | Difference | Kind | Action |
| --- | --- | --- | --- | --- |
| `s1` S1-teardown (2) | both | After `teardown()` 31 glue listeners were still owned by futures parked on a read. | real, test hook only | `Spawner::stop` drops every pending task (`crates/aiia-ui-web/src/spawn.rs`), six host tests, mutation checked. Costs 1,243 bytes. |
| `s1b` S1b-page | both | The check compared the text of two pages before both had shown the waiting card. | script fault | The check waits up to 10 s for both pages. |
| `s2` S2-start, H-07 | both | Three prompt reads before the first list read, a third list read, two list reads after a gap warning. | none at HEAD | The sequences are those of `multi_task.js`. No change. Checks green before and after. |
| `s3` B-14, B-16, B-19 | both | Sections `hint` and `state` had not run after the join. | none | They pass (29 of 29 before the new section). |
| `s6` D-09 | WebKit | `(44.7 KB)` against `(44.6 KB)` after the shrink. | script fault | The WebKit JPEG encoder gives other bytes for the page that encodes second. Swapping the page order swaps the result. The check masks the last digit and compares the tiles. |
| `s6` D-14, D-15, F-019 | WebKit | A console line about a notification prompt without a gesture. | allowed | The old page prints the same line at start. Allowed when the old page printed it. |
| `s7` corpus | both | 12 of 1,447 texts gave another label on the code toolbar. | real | `code_language` in `crates/aiia-ui-render/src/links.rs` reads the class as Prism rewrote it. Four vectors re-recorded (52 cases). The corpus now gives 1,447 equal DOMs in each engine. |
| `s8` H-05 | Chromium | A fixed bound on the fade failed under load. | script fault | The bound follows the delay that the old page shows. |
| `s9` G-02, G-03, S9-open (26) | both | The text held the work folder of each page. | script fault | Any parent of the state folder is replaced by `/WORK/` in both texts. |
| `s10` I-02 (3) | both | `429 Too Many Requests` in the console. | allowed | The oracle limits `/api/get-feedback-prompts` to 60 a minute, and each page asks for it three times at start. Allowed for that route only, for both pages. |
| `s12` J-03 | both | The 404 console line says `NOT FOUND` (Werkzeug) or `Not Found` (Rust server). | allowed | No page script reads a reason phrase, and HTTP/2 has none. The lines are compared in lower case. |
| `s10` A-06 | Chromium | The `theme-color` meta is `#D97757` at the first frame on the Rust page and `#1a1a1f` on the old page. | allowed, open | The Rust page sets it when the WebAssembly page starts. The page itself is dark from the first frame on both pages. See Open questions. |
| `s13` K-05 | both | With the shell of the other scripts the walk lacked one stop (the code block has no `tabindex`). | script fault | That shell strips Prism. `s13` uses the Rust server and its own page. |

## Rows that failed only under load

| Row | Engine | In the run of 01:20 | Alone | Cause |
| --- | --- | --- | --- | --- |
| `s1` A-10, a toast shows within a frame | Chromium | `shown at 161 ms` against a bound of 150 ms | `s1_foundation` 64 of 64 | The bound is tight and three browsers shared the cores. Fixed in round 10: the script now reads the moment of the style change with a `MutationObserver`, so a timer that runs late no longer makes the toast look late (`../../evidence/final/firefox/README.md`). |
| `s2` H-04, a good list read follows the return of the server | WebKit | fail | `s2_live` 45 of 45 | A timed read that the busy machine moved. |
| `s8` F-04 and F-11, the title flash | Chromium | `F-04` failed, the Rust page one phase ahead. A rerun alone failed three rows with the old page one phase ahead. | Fixed in the script. Rows F-03, F-04 and F-11 pass 258 of 258 in both engines. | The snapshots sat 100 ms from a tick of the one second timer of the title flash. |
| `s10` I-03 (a canvas that changes about 12 times a second) and I-04 (the frames of the sprout, pixel for pixel) | Chromium | Both failed, in light and dark. The old page failed its own I-03 row too (51 different frames, no return to the first frame within 7.5 s). | Failed again alone at 02:15 CST: 46 of 49. The Rust page showed 9.0 changes per second and 47 frames against 51. The old page had 8.6 changes per second in the run before. WebKit passes 178 of 178. | The rows sample frames at the rate of a busy machine, and both pages fail them when it is busy. The load average was 20 to 26 for the whole job, because other workers shared the cores. Not confirmed on a quiet machine, so it is open. |

## Rows with no script

| Row | Where | Result |
| --- | --- | --- |
| G-12 | `s3_tabs.mjs`, section `plural`: one new task, then two at once, in en, zh-CN and zh-TW. | 3 checks per engine, both pass. The texts are `Received 1 new question` and `Received 2 new questions`, `收到 1 条新提问` and `收到 2 条新提问`, `收到 1 條新提問` and `收到 2 條新提問`. The old page gives the same text. |
| J-01 | `s12_pages.mjs`: `/offline.html` with and without a stored language, in three languages. | 72 checks per engine, pass. |
| J-02 | `s12_pages.mjs`: the sign-in page, ten wrong tokens, then the 429 with `Retry-After` and the wait text. | 57 checks per engine, pass. |
| J-03 | `s12_pages.mjs`: an unknown path in three languages. | 24 checks per engine, pass, with the reason phrase allowed. |
| A-06 | `s10_theme.mjs`, section `first-paint`. | 11 checks per engine, pass. See below for what could not be captured. |
| A-09 | `s3_tabs.mjs` B-07 and B-10 hold the pill. They now also require `role="status"` and `aria-live="polite"` on it. | Pass on both pages in both engines. |
| K-02 | `run-all.sh` prints, under each script, the Rust-page console errors, warnings and page errors that no check allowed. | Counted, not zero, in this round. See the table below. It reads zero in the final browser runs of Chromium, WebKit and Firefox: `../../evidence/final/firefox/README.md`. |
| K-04 | All scripts in WebKit. | The WebKit rows of the table above. |
| K-05 | `s13_a11y.mjs`: waiting page, one task, three tasks and the open settings dialog. | 24 checks per engine, pass. See below. |
| A-05 | Manual. The address bar cannot be read from a script. | Open. |
| K-06 | Manual. Firefox is not installed. | Open in this round. Closed by the Firefox round (`../../evidence/final/firefox/README.md`). |

### A-06: what could not be captured

A script cannot take a picture of the first frame. A screenshot waits for a frame after the load.
The section reads what the first frame is made from. A script that runs before the page stores
`data-theme`, the colors of `<html>` and `<body>` and `color-scheme` at DOMContentLoaded, at the
first animation frame and at each paint entry, and every value that `data-theme` takes before the
first frame. With `theme-preference` set to `dark`, both pages have `data-theme="dark"` from the
first value, never `light`, and a body of `rgb(31, 30, 29)` at each moment. WebKit reports one paint
entry (`first-contentful-paint`) and Chromium two. What cannot be seen is the pixel content of the
frame and the time between the first frame and the paint on screen.

The `theme-color` meta differs in time in Chromium. At DOMContentLoaded both pages hold `#D97757`.
At the first frame the old page holds `#1a1a1f`, because `theme.js` sets it in a DOMContentLoaded
handler. The Rust page holds `#D97757` until the WebAssembly page starts. After the start both hold
`#1a1a1f`. In WebKit both are `#1a1a1f` at the first frame, so it is a race. The meta colors the
toolbar of a mobile browser, not the page.

### K-05: the walk

For each of four states the script presses Tab from the start of the page until the focus comes
back or leaves. At each stop it records the element, its role, its accessible name, its `aria-*`
attributes, its `tabindex` and whether it is disabled. The walks, the list of elements that can take
focus, and the list of every element with a role or an `aria-*` attribute are equal on the two pages.

| State | Stops in Chromium | Stops in WebKit | Elements with role or aria |
| --- | --- | --- | --- |
| Waiting page | 4 | 4 | 76 |
| One task | 15 | 15 | 78 |
| Three tasks | 15 | 15 | 80 |
| Open settings dialog | 25, focus stays in the dialog | 26 | 78 |

WebKit on macOS follows the Safari setting that Tab visits form controls only, so the script walks
it with Option plus Tab. The seconds in the name of a tab are masked, because the two pages load at
two moments. The first run used the shell of the other scripts and failed by one stop, which shows
that the check sees a missing `tabindex`.

### K-02: console noise of the Rust page

| Script | Chromium: errors, warnings, page errors (lines allowed) | WebKit: errors, warnings, page errors (lines allowed) |
| --- | --- | --- |
| `s1_foundation` | 1, 0, 0 (0) | 1, 0, 0 (0) |
| `s1b_server` | 0, 0, 0 (0) | 0, 0, 0 (0) |
| `s2_live` | 54, 28, 0 (0) | 39, 29, 0 (0) |
| `s3_tabs` | 3, 14, 0 (43) final | 3, 14, 0 (43) final |
| `s4_submit` | 14, 31, 0 (0) | 14, 30, 0 (0) |
| `s5_composer` | 21, 16, 0 (0) | 21, 16, 0 (0) |
| `s6_images` | 2, 0, 0 (0) | 2, 0, 0 (1) |
| `s7_render` | 7, 6, 0 (0) | 7, 6, 0 (0) |
| `s8_notify` | 11, 26, 0 (0) | 11, 26, 0 (0) |
| `s9_settings` | 20, 21, 0 (0) | 19, 20, 0 (0) |
| `s10_theme` | 1, 2, 0 (6) | 0, 2, 0 (21) |
| `s11_story` | 0, 3, 0 (6) | 0, 3, 0 (6) |
| `s12_pages` | not counted: the checks compare the whole console of the two pages | not counted: the checks compare the whole console of the two pages |
| `s13_a11y` | 0, 0, 0 (4) final | 0, 0, 0 (4) final |
| `g_page_c` | 0, 0, 0 (0) | 0, 0, 0 (0) |

The cells are errors, warnings and page errors that no check allowed, then the lines that a check allowed. Page errors are 0 in every script. A cell marked final comes from a run of the final tree. The other cells come from the run of 01:20 CST, which is older than commit `ca60fda4`. That commit allows the harness line, so each warnings cell of the older runs still holds some of those lines (`s3_tabs` had 48 warnings then and has 14 now). The two engines agree for almost every script, so the lines come from the failure rows that the scripts inject and from lines that the old page prints too, not from load.

The harness line `Service Worker registration blocked by Playwright` is allowed for every script,
because the harness blocks service workers. Most of the other lines are provoked by the failure
rows that the scripts inject on purpose (a refused read, a held answer, a closed event stream). A
script that provokes a failure can call `allowNoise` for that line. Only `s1` (the page that cannot start on
purpose), `s6` (the lines that the old page prints too) and `s10` (the 429) do so today. The rest is open work, listed below.

## Mutation checks

| Change | What failed | Restored |
| --- | --- | --- |
| The first guard of the spawner, a check of the stop flag at each poll only | `s1` S1-teardown held-read block: 31 glue listeners left, owned by parked futures. This led to the registry that `stop()` empties. | replaced by the fix |
| `WebSpawner::stop` does not drop the task slots | host tests `stopping_drops_a_waiting_task_at_once_with_what_it_holds` and `a_task_that_starts_a_task_as_it_is_dropped_does_not_break_the_stop` | yes |
| `code_language` takes the class as it is | `code_language_matches_the_toolbar_label` and `dom_passes_match_the_old_page` in `vectors_render_rules`, and the target `vectors_render_corpus` | yes |
| The shell of the other scripts, which has no Prism, for the K-05 walk | `s13` one task: the Rust walk lacks the code block stop. This shows that the check sees a missing `tabindex`. | not a product change |

## Size

The page grew by 1,243 bytes of brotli: 424,968 to 426,211 of 430,000. The gate was not raised.

## Not done and open questions

Every item of the brief was worked. These points are open, or are for the lead to decide.

1. The `theme-color` meta is set after the first frame on the Rust page in Chromium (A-06). The page
   is dark from the first frame, so only the toolbar color of a mobile browser differs for a short
   time. It is recorded as allowed. A short inline script in the shell that sets the meta from the
   stored theme would remove it. The shell is not in the modules of this job.
2. K-02 is measured, and it is not zero. Most scripts inject failures and do not yet call
   `allowNoise` for the lines they provoke. Files: `tools/browser/s2_live.mjs`,
   `s3_tabs.mjs`, `s4_submit.mjs`, `s5_composer.mjs`, `s7_render.mjs`, `s8_notify.mjs`. Once they do, a count above zero is a line to look at. No page error was seen
   in any script. Closed by the Firefox round: every script names the lines that it provokes, with a
   reason (`allowNoise`), and K-02 reads zero in the three engines (`../../evidence/final/firefox/README.md`).
3. `makeShell` in `tools/ui-dev/lib.mjs` strips `prism.min.js`, so every script that uses it shows
   the Rust page without code highlighting. `s7` and `s13_a11y` use shells that keep Prism. The
   real server keeps it. `ui-parity-b` should know this before it compares the DOM of a code block.
4. The Rust server sends the reason phrase `Not Found` and Werkzeug sends `NOT FOUND`. It shows only
   in the console line of a 404 document. Matching it is a one-line change in the server owner's
   module, if the lead wants it.
5. Timing rows fail when two runs share the machine. The final runs used one `run-all.sh` for each
   engine at the same time, to fit the time of the job. One `run-all.sh` for both engines runs them
   in turn and avoids most of the reruns.
6. `s10` rows I-03 and I-04 in Chromium are not confirmed on a quiet machine. They sample the frames of the
   sprout, and they fail on both pages when the load average is above 20. Seeking each frame of the
   animation instead of sampling would remove the dependence on load. File: `tools/browser/s10_theme.mjs`,
   section `sprout`. WebKit passes all 178 checks.
7. A-05 (the address bar) and K-06 (Firefox) are manual. Firefox is not installed and no browser was
   installed. K-06 was closed later (`../../evidence/final/firefox/README.md`). A-05 stays manual.

## Checks of the tree

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Clean. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Clean on the final tree (02:20 CST). |
| `cargo xtask build-ui && cargo xtask size-gate` | 426,211 of 430,000 bytes of brotli. |
| `cargo test --workspace --no-fail-fast` | 366 test result lines. One target failed: `-p ai-intervention-agent --test contract`, scenario `tasks_write_paths`, `$.new_remaining_time` expected 3628 and got 3627. That is a one second clock race between the oracle and the Rust server, and the run was busy. The target passed when it ran alone (1 passed, 63 s). |
| `cargo xtask contract verify` | 278 scenarios: 278 pass, 0 pending, 0 fail. |
| `cargo xtask contract mcp-verify` | 115 scenarios: 115 pass, 0 pending, 0 fail. |

No Rust file changed after commit `0c429d32`. Everything after it is a script, a recorder or a document.

## How to run

```
export AIIA_ORACLE_PYTHON=/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python
cargo xtask build-ui && cargo build -p ai-intervention-agent
tools/browser/run-all.sh                       # both engines, all scripts
tools/browser/run-all.sh --engines webkit --only s12_pages,s13_a11y
```
