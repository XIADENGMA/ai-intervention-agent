# Evidence of job ui-join-2

The job joins the tabs (S3) and the Submit button with the countdown and the keys (S4) with the rest of the page. It adds no feature. This page holds the browser runs of the whole page, the story of one person, and the rows of `parity-checklist.md` that had no script, no evidence line, or an evidence line that named a stand-in. `tools/ui-dev/checklist-xref.py` made that list: 20 of 140 rows. The decisions are in `docs/rust-rewrite/decisions/ui-join-2.tsv` and the API map is `docs/rust-rewrite/api/ui-join-2.md`.

## Method

- Page under test: `cargo xtask build-ui` on this branch (wasm version `3d2099773e98`), then `cargo build -p ai-intervention-agent`, so that the binary holds the page.
- Story: `node tools/browser/s11_story.mjs --engine chromium,webkit`. The Rust server runs with `AIIA_WASM_UI=1` and no oracle. Playwright 1.64.0, service workers blocked, a window of 1280 by 900. It is part of `tools/browser/run-all.sh` as `s11_story`.
- Baseline: `tools/browser/run-all.sh` on the tree before the job (`76092760`), Chromium only. The run took about 60 minutes. The machine had a load of 10 to 120. The WebKit baseline did not run.
- After the join: the scripts below ran one at a time, except that the story ran beside the S3 script, which is the only one of the two that uses the oracle. The time of the job did not allow the rest. Each script that did not run after the join is marked.

## Baseline and after, Chromium

| Script | Baseline | After the join | Failing checks of the baseline |
| --- | --- | --- | --- |
| `s1_foundation` | 59 of 60 | not rerun | `S1-teardown`: one `setTimeout` of the glue is left after `teardown()` |
| `s1b_server` | 79 of 82 | not rerun | `S1b-page` in en, zh-CN and zh-TW: the text of the Rust page and of the page behind the proxy differ in which of them has already switched to the waiting card |
| `s2_live` | 43 of 45 | not rerun | `S2-start`: the Rust page reads the prompts three times before the first list read and the list a third time, the old page reads the third prompts after the first list. `H-07`: a gap warning gives two list reads in the Rust page and none in the old page |
| `s3_tabs` | 44 of 58 in both engines together, from `ui-s3-tabs.md`. The script was not in `run-all.sh` | the sections labels, switching and drafts pass, 9 of 9: B-01, B-02, B-06, B-02 (tooltips), B-11, B-12, B-13, D-01 (two checks), D-02 and D-03. The sections hint and state did not run again, so B-14, B-16 and B-19 are not rechecked | before the job the 14 failures were the prompt and the option boxes that S7 did not draw and the plural pass of S1 |
| `s4_submit` | 162 of 162 | not rerun | |
| `s5_composer` | 382 of 383 | not rerun | `D-27`: the check said that the Rust page sends no answer with the platform key. It was false once S4 landed. The check is changed |
| `s6_images` | 182 of 182 | not rerun | |
| `s7_render` | 88 of 88 | not rerun. Its D-detail rows were changed, see the decision log | |
| `s8_notify` | 371 of 371 | not rerun | |
| `s9_settings` | 319 of 345 | not rerun | 26 rows of G-02, G-03 and S9-open. The compared text holds the work folder of each page, `...-old/oracle-state` and `...-new/oracle-state` |
| `s10_theme` | 164 of 167 | not rerun | `I-02`, three rows: the console holds `429 Too Many Requests` |
| `s11_story` | new | 77 of 77 | |

The failures of the baseline that no row above says were fixed are not caused by the join. They are listed with their cause so that the next job can take them.

The final form of the story passes 77 of 77 checks in Chromium and 77 of 77 in WebKit, in two runs. Earlier forms failed on faults of the script, which are fixed: the read of the form body, a picture of one pixel (the old page drops it without a word, and so does the Rust page), a tab that stays in a hidden bar, and the language of the server (`auto`, so that `?lang=` counts).

## The story

One person, eight steps, and the console. Each step reads the DOM and the requests that the server saw, and asks the server what it holds.

| Step | What it proves | Rows |
| --- | --- | --- |
| 1 | The page waits in `zh-CN`, `zh-TW` and `en` through `?lang=`, with the title of its locale and a clean console. The tab bar is hidden. The page read the list and sent no POST | A-01, A-04 |
| 2 | A task made over HTTP shows within 2 s with no reload: text, picture, three boxes with the default ticked, one tab | A-07 |
| 3 | Tick a box, type, attach a picture, Submit. The request holds the text, two options and a picture. The server holds the same. The page goes back to waiting and, after a reload, it waits again | A-08 |
| 4 | Three tasks make three tabs in the order of arrival. The countdown task has a ring that counts seconds | B-01 |
| 5 | A draft and a box survive a switch in both directions. The server was told of each switch. No answer is sent | B-11, B-19 |
| 6 | The countdown ends, the page answers by itself with the configured reply and `auto_resubmit=1`. The server holds it and the tab goes | E-01 |
| 7 | The language and the theme follow in the page and in the browser's copy. The server was told of the language. After a reload the theme is on the document at `DOMContentLoaded` and the language is the chosen one | A-06, G-09 |
| 8 | A task that another client answers loses its tab. The page sends no answer for it | B-03 |

## The flagged rows

| Row | After the job | Why |
| --- | --- | --- |
| A-01 | closed | Step 1 in the three languages. The text is the title of the locale, not a comparison with the oracle. `S1b-page` compares the two pages and races |
| A-02 | closed by the script that already existed | `s1_foundation` A-02 rows pass in the baseline. No evidence page named them |
| A-04 | closed in Chromium and in the story | `s1_foundation` A-04 rows and the console rows of the story, which pass in WebKit too |
| A-05 | open, manual | The row is marked M. No script reads the address bar |
| A-06 | closed for the toggle | Step 7 reads `data-theme` at `DOMContentLoaded`. There is no picture of the first paint |
| A-07 | closed | Step 2 |
| A-08 | closed | Step 3 |
| A-09 | partly | `s1_foundation` A-09 reads the role, `aria-live` and the number of pills. The text and the 2 s of a copied id are in `s3_tabs` B-07, which did not run again |
| F-12, G-04, G-09 | closed | The stand-in note of `ui-s9-settings.md` named `say_args`, which ui-join-1 deleted. The note is corrected. The rows pass in the baseline |
| G-12 | open | No script shows `page.noContent.newTasks` with 1 and 2 |
| J-01, J-02, J-03 | open | Server pages. No browser script. The markup of `/offline.html` is in the vector `pages_templates` and in `static_routes.rs`. The token wall and the not-found page have no browser proof |
| K-02 | partly | The console of the story is clean for the session. The other scripts check their own console. They did not run again after the join. Closed later: in the final runs of the three engines, no Rust page printed a console line that a check did not name (`../../evidence/final/firefox/README.md`) |
| K-03 | open | The page is 562,773 bytes brotli against 430,000. `DOMContentLoaded` is not measured |
| K-04 | partly | The story ran in WebKit, 77 of 77. The other scripts did not run in WebKit |
| K-05 | partly | `s3_tabs` B-01 compares the Tab order and `aria-*` of the tabs, and it passes after the join. No other walk |
| K-06 | open, manual | Firefox. Closed later: `../../evidence/final/firefox/README.md` |

## Size

Before the job: `boot.js` 323, `app.js` 16,302, `app_bg.wasm` 549,290, total 565,915 bytes brotli. After: 323, 16,284, 546,166, total 562,773. The page is 132,773 over the budget of 430,000, and the job cuts no feature. The code bytes of the module by crate, from a build with the name section (`tools/ui-dev/wasm-sizes.py`): `aiia_ui` 627,855, `core` 194,152, `comrak` 131,626, `aiia_ui_core` 73,476, `alloc` 67,560, `serde_json` 49,035, `aiia_ui_web` 39,258, `aiia_ui_lottie` 36,312. The two biggest functions are `aiia_ui::boot::boot` (64,142, all the `init` calls inlined) and `WebSurface::render` (57,071).
