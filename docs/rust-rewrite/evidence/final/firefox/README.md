# Firefox round

The plan asked for a smoke pass in Firefox (row K-06 of `docs/rust-rewrite/frontend/parity-checklist.md`). This round ran more. It ran every browser script and the K matrix in Firefox, on the joined page, the way they run in Chromium and WebKit. It changed no page code.

## What ran

- Firefox 157.0 from Playwright 1.64.0, headless, viewport 1280 by 900. It lives in a browser folder of its own (`PLAYWRIGHT_BROWSERS_PATH=/private/tmp/aiia-pw-browsers`), so the shared cache of the Mac was not touched.
- The scripts of `tools/browser/` and `tools/ui-dev/` as committed in `2a0fa153`. The commit that holds this folder changes no file under `tools/`. The page and the Rust server are the release build of Mac round 9 (`3772a2e8`, 20,378,816 bytes). No Rust source, lock file or packaging file changed since Mac round 8, and `files-since-round9.txt` lists what did change: browser scripts, one test and docs.
- Chromium and WebKit ran the same scripts again, because the scripts changed. Each script has a final log in each engine, and `freshness.txt` shows that no script, `tools/ui-dev/lib.mjs`, `run-all.sh` or matrix file changed after its final log was written. `final-logs.txt` names the work folder and the time of each final log.
- The commands are in the README of `tools/browser/`, section "Firefox".
- `superseded/` keeps three logs of runs that a later fix replaced, because the audit cites them: the first full Firefox run (`A-10` of `s1_foundation` at 156 ms), the Chromium run of `s10_theme` before the copy canvas (`willReadFrequently` warnings) and the Chromium run of `s11_story` before the pause between loads (status 429). `first-firefox-run-summary.txt` is the summary of that first full run: 2,599 of 2,600 checks.

## Result

A script took its row from the last run of it, and `final-logs.txt` names the work folder and the time of each. `freshness.txt` shows that no script or shared file changed after the log of its run.

| Script | Chromium | WebKit | Firefox |
| --- | --- | --- | --- |
| `s1_foundation` | 67/67 | 67/67 | 67/67 |
| `s1b_server` | 85/85 | 85/85 | 85/85 |
| `s2_live` | 45/45 | 45/45 | 45/45 |
| `s3_tabs` | 32/32 | 32/32 | 32/32 |
| `s4_submit` | 168/168 | 164/164 | 164/164 |
| `s5_composer` | 385/385 | 380/380 | 380/380 |
| `s6_images` | 183/183 | 184/184 | 183/183 |
| `s7_render` | 98/98 | 98/98 | 98/98 |
| `s8_notify` | 372/372 | 372/372 | 372/372 |
| `s9_settings` | 345/345 | 344/344 | 344/344 |
| `s10_theme` | 178/178 | 178/178 | 178/178 |
| `s11_story` | 77/77 | 77/77 | 77/77 |
| `s12_pages` | 153/153 | 153/153 | 153/153 |
| `s13_a11y` | 24/24 | 24/24 | 24/24 |
| `g_page_a` | 231/231 | 231/231 | 231/231 |
| `g_page_b` | 103/103 | 103/103 | 103/103 |
| `g_page_c` | 66/66 | 66/66 | 66/66 |
| total | 2612/2612 | 2603/2603 | 2602/2602 |

The K matrix has 108 cells in each engine. Chromium passes 109 of 109 checks (the 108 cells and K-03, the load time, which only Chromium measures), WebKit 108 of 108 and Firefox 108 of 108. The matrix opens no page through `openPage`, so it prints no K-02 line.

K-02 reads `0 errors, 0 warnings and 0 page errors that no check allowed` in the 48 final logs of 16 scripts (3 engines). The script that wrote this folder stops when a log says otherwise. The 17th script, `s12_pages.mjs`, opens no Rust app page through `openPage`: its pages are the offline page, the sign-in page and the not-found page, which the server sends itself, so its logs have no K-02 line (the summaries say `K-02 no Rust page was opened through openPage`). A check of its own compares the console lines of those pages with the lines of the old page.

`cross-engine-diff.txt` compares the check lines of the final Chromium and Firefox logs, script by script. The flagged lines are of two kinds. Some checks run in one engine only: the input method scenarios and the clipboard permission in Chromium. The others are details that the engine decides, and both pages agree inside each engine: the size of a picture that the canvas encoder makes (`s6_images.mjs`), the number of input events for typed spaces (`s5_composer.mjs` D-30), the console line that Chromium writes for a document that answers 404 (`s12_pages.mjs` J-03), the caret after Home on a Mac (`s5_composer.mjs` D-25), and the element lists of a dialog (`g_page_a.mjs` GPA-04: ids that hold a time, and the status icon of the notification permission).

## What the scripts do for Firefox

The scripts allow for the differences of the engine in nine places. The table is in the README of `tools/browser/`, section "Firefox". Each one is a difference of Firefox or of Playwright that the old page shows as well as the Rust page. No page code changed for it. Most rows have a probe in `probes/`: a short script that shows the difference alone, with its output.

| Probe | What it shows | Result in Firefox 157.0 |
| --- | --- | --- |
| `errtext` | The console text of a line with an Error argument | The text carries the class name only (`Play sound failed: Error`). Chromium prints the stack, WebKit prints `Error: boom message`. |
| `autoplay` | The line for a sound that is blocked | `play()` rejects with `NotAllowedError` in all three engines. Only Firefox writes the warning line. |
| `coop` | `Cross-Origin-Opener-Policy` and the color scheme of the context | With `same-origin` or `same-origin-allow-popups` the first script of the page reads light when the context asks for dark. After `emulateMedia` and a reload it reads dark. A page without the header keeps the scheme. |
| `theme2` | The same with the real pages | The old page reads light in its first script. So does a text file that the old server serves, so it is the header and not the page. The Rust page of the static copy (no header) and `about:blank` read dark. |
| `zstd` | `route.fetch()` | The browser sends `gzip, deflate, br, zstd`, the old page answers `/` in zstd (`28b52ffd`), and `route.fetch()` returns the compressed bytes. With `accept-encoding: gzip` the body reads as text in all three engines. |
| `paste` | `new ClipboardEvent("paste", { clipboardData })` | Firefox gives the event no types and no files. Chromium and WebKit keep the text and the file. |
| `clip` | The paste prompt | The read of the first page waits for the prompt. The read of the second page rejects at once with `NotAllowedError`. |
| `png`, `png2`, `png3`, `png4` | The PNG that `toDataURL()` makes | A page made with `setContent` gets no extra chunk (`png`, `png3`). A page from an http address gets a `deBG` chunk of 16 characters in every canvas (`png3`). The characters hold for one page, also two seconds apart (`png4`), and they differ between the old page and the Rust page (`png2`). |
| `offline2` | `setOffline(true)` and a service worker | Chromium and WebKit reach the offline page on a reload. Firefox does not: the page fetch fails with `NS_ERROR_OFFLINE`, but the reload reaches the server (one hit) and the page that comes back is the online one. A closed door in front of the server (the way `s8_notify.mjs` goes offline in Firefox) reaches the offline page in all three. |
| `revoke2` | A revoked blob address | Firefox loads the plain address again when the page loaded it before, and fails with a new fragment. Chromium and WebKit fail both. |
| `home` | The Home key in a textarea on a Mac | Chromium moves the caret to the start. Firefox and WebKit do not. Cmd+Left moves it in all three. |
| `realpaste3` | A real paste of a picture (Cmd+V after `navigator.clipboard.write`) | Firefox hands the page a file item whose `getAsFile()` is null. Chromium hands it `image.png`, 112 bytes. |
| `tabs` | Which elements the Tab key reaches | Chromium and Firefox reach the link, the button, the text box and the checkbox. WebKit reaches the text boxes only. |
| `drag` | A synthetic drop event with a file | The file survives in all three engines, unlike the file of a synthetic paste event. |
| `csp`, `csp-headers`, `csp-real` | The page CSP and WebAssembly | `eval` and `new Function` are blocked in every case. WebAssembly is blocked without `'wasm-unsafe-eval'` and allowed with it, in all three engines. The Rust page sends it, the old page does not. |

## K-02

K-02 counts the console lines of the Rust pages that no check allowed. It reads zero in the three engines now, in each of the 16 scripts that open a Rust app page (the Result section names the 17th). A script names each line that it provokes on purpose (`allowNoise` with a reason). Firefox adds two lines that no page owns: the AudioContext that both pages make before a gesture, and the layout that the harness forces. `lib.mjs` counts both as left out, and the run prints the count (`K-02 left out in firefox`). The warning that Firefox writes for a sound that it blocks (`autoplay`) comes from the page, so `s2_live.mjs` names it with `allowNoise` and a reason.

## Checks that got stricter

The probes and the cross-engine diff showed three checks that were lax where they did not need to be. Each now asserts more, in the engines that bear it.

- `D-25` of `s5_composer.mjs` (the list of slash commands). On a Mac, Home and End do not move the caret in WebKit and Firefox (`probes/home.out.txt`), so those keys compared two pages that did nothing. The keys that move the caret go in as well (Cmd+Left and Cmd+Right, Ctrl+Left and Ctrl+Right elsewhere).
- `G-01` of `s9_settings.mjs` and `GPA-07` of `g_page_a.mjs` (the focus never leaves an open dialog). They asserted it in Chromium only, because WebKit does not Tab to buttons. Firefox does (`probes/tabs.out.txt`), and its traces already showed the focus inside. The checks now assert it in Chromium and Firefox, and WebKit keeps the comparison of the two pages. The WebKit traces are the natural control: the same measure gives a non-empty list there (`outside: ["10:body", ...]` in `g_page_a.mjs`, `[10, 21, ...]` in `s9_settings.mjs`).

## Controls

A check that cannot fail proves nothing, so each change of a test has a control that makes it fail.

- `A-10` of `s1_foundation.mjs`. A copy of the script that shows the status 300 ms late (`controls/s1-control.diff`) fails A-10 with the style change at 374 ms against a bound of 150 ms (`controls/s1-control-chromium.log`). The real script reads 6 to 49 ms in the three engines.
- `I-04` of `s10_theme.mjs`. A run in which the Rust page gets a `sprout.json` with another red channel (`controls/s10-control.diff`) passes 173 of 178 checks. I-04 fails in both themes with none of 59 frames equal, and three checks of I-06 fail because they route the same file (`controls/s10-control-chromium.log`).
- The K matrix in Firefox with `--control`. All 108 cells fail: `0 of 108 checks pass` (`k-matrix-control-firefox.txt`).
- The guard test `tests/test_browser_scripts_firefox.py`. Each rule turns the test red when the form that it forbids is put back, and each restore is exact (`mutation-proof.txt`).
- `D-25` of `s5_composer.mjs`. With the new key the list closes and the caret goes to 0 in all three engines. The plain Home and End leave the caret at 3 in WebKit and Firefox, where the pages do nothing. The final logs say so:
  - chromium: Home with the list open does what it does in the old page  (closed, 0 rows, selected -1, "/re" caret 0-0)
  - chromium: End with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - chromium: Meta+ArrowLeft with the list open does what it does in the old page  (closed, 0 rows, selected -1, "/re" caret 0-0)
  - chromium: Meta+ArrowRight with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - webkit: Home with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - webkit: End with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - webkit: Meta+ArrowLeft with the list open does what it does in the old page  (closed, 0 rows, selected -1, "/re" caret 0-0)
  - webkit: Meta+ArrowRight with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - firefox: Home with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - firefox: End with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)
  - firefox: Meta+ArrowLeft with the list open does what it does in the old page  (closed, 0 rows, selected -1, "/re" caret 0-0)
  - firefox: Meta+ArrowRight with the list open does what it does in the old page  (open, 2 rows, selected 0, "/re" caret 3-3)

## Limits

- Firefox is not in the CI legs and not in the default set of `run-all.sh` or of the matrix. A run needs Firefox in the browser folder of Playwright.
- One version (157.0), headless only. A real Firefox has no color scheme override, and its paste prompt belongs to a person.
- A real paste of a picture gives this Firefox no file (`realpaste3`), so the picture checks in Firefox paste with an event of their own. Whether the Firefox of a user hands over a screenshot is not checked.
- `s6_images.mjs` draws its picture fixtures in Chromium, so a Firefox-only browser folder is not enough for it.
- The title flash of `s8_notify.mjs` (F-02) is a test of timing. Its last snapshot sits near a tick of the flash, so that scenario cuts the flash prefix from the title. F-04 and F-11 test the flash.
- WebKit does not Tab to buttons and checkboxes (`tabs`), so `G-01` and `GPA-07` compare the walks of the two pages there and assert the trap in Chromium and Firefox.
- The input method scenarios use the DevTools protocol and run in Chromium only.
- Nothing here ran on Windows or on a real phone.
- The pre-commit hook `trim trailing whitespace` removed trailing spaces in six files of this folder: the three `logs/*/k_matrix.log`, `k-matrix-control-firefox.txt`, `controls/s1-control.diff` and `controls/s10-control.diff`. A context line of a diff that was a single space is now empty. `git diff --ignore-space-at-eol` showed no other change.
