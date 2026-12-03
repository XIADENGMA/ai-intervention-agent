# Evidence of ui-s4-submit

This file holds the browser results of slice S4, the Submit button, the countdown, the closed card and the keys. The script is `tools/browser/s4_submit.mjs`. It starts one Python oracle and a proxy in front of it. The proxy serves the Rust page. The oracle serves the old page with the old scripts. The script runs the same steps on both pages and compares what each one sent and showed.

Most sections stub `/api/tasks/<id>/submit` and `/api/close` with `page.route`, because a real answer ends the task and a real close stops the oracle. The sections `real`, `timeline` and `rust-timeline` use the real routes. The two timeline sections run in real time against an oracle of their own. Their tasks last 10 s, or 3600 s for the task that stays in the background. They record when each answer and each extension request goes out. The old page gives the numbers. The Rust page must give the same.

A pass means that the Rust page gave the result of the old page, or that it met the number that the row names and the old page met it too. A fail carries the difference and the cause. No check failed in the final runs. The fails of earlier runs are listed under "Runs that failed on the way".

## Setup

| Item | Value |
| --- | --- |
| Script | `tools/browser/s4_submit.mjs` at commit `35ce1667`. Every section ran in both engines at that commit |
| Page build | `cargo xtask build-ui`, version `2a27ca854f86`, 536,780 bytes brotli. It holds `rust-rewrite` as merged at commit `cd7c8c63`, and the input listener of this slice |
| Engines | Chromium 156.0.8078.4 and WebKit 27.2, from Playwright 1.64.0 |
| Oracle | The Python baseline of this repository, version 1.9.2, started by `startOracle` of `tools/ui-dev/lib.mjs` |
| Run | `node tools/browser/s4_submit.mjs --engine chromium` and `node tools/browser/s4_submit.mjs --engine webkit`, at the same time on one machine |
| Service workers | Blocked in every context. In WebKit the fetches of a page that a worker controls skip `page.route`, so a real close would stop the oracle |
| Load of the machine | The load average was between 70 and 170 during the final runs. The timeline checks use windows of 2 s to 3 s around the nominal times |
| Checks | 162 in Chromium and 158 in WebKit. 0 failed in Chromium and 0 in WebKit |

## Results

Rows that differ only in the platform (`mac` and `win`) or in the second comparison against the key table of the script are one line. A line passes when all of them pass.

| Row | Check | Chromium | WebKit |
| --- | --- | --- | --- |
| D-22 | the hints of the shortcut list and the mode select start the same | pass | pass |
| D-22 | the hints name the platform key | pass | pass |
| S4 | no page error on the Rust page | pass | pass |
| D-22 | T outside a field flips the theme | pass | pass |
| D-22 | the platform key plus comma clicks the settings button | pass | pass |
| D-22 | the other key plus comma does nothing | pass | pass |
| D-22 | the platform key plus slash opens the help | pass | pass |
| D-22 | a question mark opens the help | pass | pass |
| D-22 | the square brackets switch no tab when there are none | pass | pass |
| D-23 | the platform key plus U clicks the upload button | pass | pass |
| D-22 | T inside the box types a letter and flips nothing | pass | pass |
| D-22 | the platform key plus comma inside the box does nothing | pass | pass |
| D-22 | the platform key plus slash inside the box opens the help | pass | pass |
| D-22 | a question mark inside the box is typed and opens nothing | pass | pass |
| D-23 | the platform key plus U inside the box clicks the upload button too | pass | pass |
| D-22 | the square brackets inside the box are typed | pass | pass |
| D-16 | text only: the same request, the same messages and the same box | pass | pass |
| D-16 | text only: one request with the typed text and no options | pass | pass |
| D-20 | the request is a multipart form with the language of the browser | pass | pass |
| D-16 | options only: the same request and the same messages | pass | pass |
| D-16 | options only: the chosen option goes out as a JSON list | pass | pass |
| D-16 | text and option: the same request and the same box | pass | pass |
| D-16 | nothing: no request, the same message and the button still enabled | pass | pass |
| D-16 | nothing: the message asks for a reply and the button is enabled | pass | pass |
| D-16 | spaces only: no request and the same message | pass | pass |
| D-17 | mac, from the box: the platform key sends once and the other key sends nothing | pass | pass |
| D-17 | mac, from the box: one request for the platform key and none for the other | pass | pass |
| D-17 | mac, from the body: the platform key sends once and the other key sends nothing | pass | pass |
| D-17 | mac, from the body: one request for the platform key and none for the other | pass | pass |
| D-17 | win, from the box: the platform key sends once and the other key sends nothing | pass | pass |
| D-17 | win, from the box: one request for the platform key and none for the other | pass | pass |
| D-17 | win, from the body: the platform key sends once and the other key sends nothing | pass | pass |
| D-17 | win, from the body: one request for the platform key and none for the other | pass | pass |
| D-18 | the stored mode has the same shape on both pages | pass | pass |
| D-18 | in enter mode Enter sends the text once and clears the box | pass | pass |
| D-18 | in enter mode Enter sent one request | pass | pass |
| D-18 | in enter mode Shift plus Enter adds a line and sends nothing | pass | pass |
| D-18 | Shift plus Enter made a second line | pass | pass |
| D-18 | a held Enter sends once | pass | pass |
| D-18 | in enter mode Alt plus Enter does not send | pass | pass |
| D-18 | back in ctrl_enter mode a plain Enter sends nothing | pass | pass |
| D-19 | an Enter during a composition sends nothing, and after the commit it sends once | pass | not run |
| D-19 | the Enter of the open composition has isComposing true and sends nothing | pass | not run |
| D-19 | after the commit Enter sends the text once and clears the box | pass | not run |
| D-21 | abort: the same message and the same state of the box and the button | pass | pass |
| D-21 | abort: the answer stays in the box and the button is enabled | pass | pass |
| D-21 | 404: the same message and the same state of the box and the button | pass | pass |
| D-21 | 404: the answer stays in the box and the button is enabled | pass | pass |
| D-21 | 409: the same message and the same state of the box and the button | pass | pass |
| D-21 | 409: the answer stays in the box and the button is enabled | pass | pass |
| D-21 | 500: the same message and the same state of the box and the button | pass | pass |
| D-21 | 500: the answer stays in the box and the button is enabled | pass | pass |
| D-21 | 400: the same message and the same state of the box and the button | pass | pass |
| D-21 | refusal: the same message and the same state of the box and the button | pass | pass |
| D-21 | html200: the same message and the same state of the box and the button | pass | pass |
| D-21 | null200: the same message and the same state of the box and the button | pass | pass |
| D-21 | bare200: the same message and the same state of the box and the button | pass | pass |
| A-12 | before the close both pages show the same waiting card | pass | pass |
| A-12 | a click on close sends one request and shows the same card | pass | pass |
| A-12 | one POST /api/close and the card of a stopped service | pass | pass |
| A-13 | old: a list that comes inside the five seconds leaves the card up | pass | pass |
| A-13 | Rust: a list that comes inside the five seconds leaves the card up | pass | pass |
| A-13 | old: a list that comes after the five seconds takes the card away | pass | pass |
| A-13 | Rust: a list that comes after the five seconds takes the card away | pass | pass |
| A-14 | a failing close shows the same error and reloads | pass | pass |
| A-14 | the page reloads two seconds after the failure | pass | pass |
| A-14 | the old page reloads at the same time | pass | pass |
| D-20 | the oracle takes the multipart answer of the Rust page | pass | pass |
| D-20 | the task of the oracle holds the typed text and the chosen option | pass | pass |
| S4 | the page shows its first task before the scenario begins | pass | pass |
| C-04 | old: an empty box sends one answer at zero, with the resubmit prompt, no option and auto_resubmit=1 | pass | pass |
| C-04 | old: with no prompt nothing goes out at zero | pass | pass |
| C-05 | old: typed text near the end asks for one extension of 60 s at once | pass | pass |
| C-05 | old: the typed text goes out about 70 s in, with no auto_resubmit | pass | pass |
| C-06 | old: the first answer goes out at zero and fails | pass | pass |
| C-06 | old: a new task list inside 30 s of a try starts no second try | pass | pass |
| C-06 | old: a new task list after 30 s starts one more try, no more than one | pass | pass |
| C-08 | old: refused extensions are asked again at least 6 s apart | pass | pass |
| C-08 | old: ten idle seconds end the hold and the typed text goes out | pass | pass |
| C-09 | old: after a 422 extends_limit_reached there is one request and the countdown sends the typed text at zero | pass | pass |
| C-07 | old: a task in the background is answered at zero | pass | pass |
| C-10 | old: typing in task A does not extend task B | pass | pass |
| C-01 | old: the number of the ring falls one a second | pass | pass |
| C-02 | old: a task with no countdown has no ring | pass | pass |
| C-11 | old: the ring is not written while the page is hidden | pass | pass |
| C-03 | old: on return the number has caught up with the deadline | pass | pass |
| C-04 | Rust: an empty box sends one answer at zero, with the resubmit prompt, no option and auto_resubmit=1 | pass | pass |
| C-04 | Rust: with no prompt nothing goes out at zero | pass | pass |
| C-05 | Rust: typed text near the end asks for one extension of 60 s at once | pass | pass |
| C-05 | Rust: the typed text goes out about 70 s in, with no auto_resubmit | pass | pass |
| C-06 | Rust: the first answer goes out at zero and fails | pass | pass |
| C-06 | Rust: a new task list inside 30 s of a try starts no second try | pass | pass |
| C-06 | Rust: a new task list after 30 s starts one more try, no more than one | pass | pass |
| C-08 | Rust: refused extensions are asked again at least 6 s apart | pass | pass |
| C-08 | Rust: ten idle seconds end the hold and the typed text goes out | pass | pass |
| C-09 | Rust: after a 422 extends_limit_reached there is one request and the countdown sends the typed text at zero | pass | pass |
| C-07 | Rust: a task in the background is answered at zero | pass | pass |
| C-10 | Rust: typing in task A does not extend task B | pass | pass |

### Values that the checks measured

The numbers are from the same runs. Each cell gives the Rust page first and the old page second. Times are seconds from the moment that the oracle made the first task. The page shows the task about 0.2 s later.

| Value | Chromium | WebKit |
| --- | --- | --- |
| Empty box: the resubmit answer goes out at (s) | Rust 9, old 9.7 | Rust 8.3, old 8.1 |
| Typed near the end: the extension request goes out at (s) | Rust 1.2, old 1.9 | Rust 1.1, old 1.3 |
| Typed near the end: the typed text goes out at (s) | Rust 69.2, old 68.9 | Rust 68.3, old 69.3 |
| Failing answer: the tries (s) | Rust [9.3, 40.2], old [9.5, 40.2] | Rust [8.1, 40.1], old [8.1, 40.1] |
| Failing answer: seconds between the two tries | Rust 30.9, old 30.7 | Rust 32, old 32 |
| Refused extensions: the requests (s) | Rust [1.7, 7.6, 14.6, 20.6, 26.6], old [1.9, 8.8, 15.8, 22.7, 28.8] | Rust [1.1, 7.1, 13.1, 19.1, 25.2, 31.2], old [1.1, 7.1, 13.1, 19.1, 25.2, 31.2] |
| Last key, then the typed text goes out (s) | Rust 22.8 then 33.6, old 22.8 then 33.8 | Rust 21.4 then 32.2, old 21.9 then 32.3 |
| After 422 `extends_limit_reached`: the one request, then the send (s) | Rust 1.3 then 9.3, old 1.6 then 9.6 | Rust 1.1 then 8.1, old 1.1 then 8.1 |
| Task in the background: the answer goes out at (s) | Rust 9.1, old 8.4 | Rust 8.1, old 9 |

The old page alone gave the numbers of the ring, in both engines. The number of the ring falls with the clock. A page that was hidden for 8 s wrote nothing to the ring while it was hidden, and its number had caught up with the deadline on return (3595 while hidden, 3587 after).

## What the checks do

- `start` and `keys` open both pages once with a Mac platform and once with a Windows platform. They compare the hints that name the platform key, and then press each key of the table. The keys are T, the platform key with comma, slash and U, the question mark and the square brackets. Each key is pressed outside the box and inside it. The result is compared with the other page and with the table in the script, which follows `keyboard-shortcuts.js`.
- `answer` sends text only, an option only, both, nothing and spaces only, and compares the requests, the messages and the box. It also presses the platform key with Enter in the box and in the body, with the right and the wrong key.
- `modes` stores the submit mode and checks Enter, Shift with Enter, Alt with Enter and a held Enter in both modes.
- `ime` sets a composition through the Chrome DevTools protocol and presses Enter before and after the commit. It runs in Chromium only.
- `failures` answers the request with an abort, 404, 409, 500, 400, a refusal, an HTML page, `null` and an empty body. It compares the message and the state of the box and the button.
- `close` clicks the close button. It checks the card of the stopped service, the five seconds of grace before a list takes the card away, and the 500 that reloads the page after 2 s. Both pages see the same empty task list, through a route of the context.
- `real` sends a real answer from the Rust page and reads the task in the oracle.
- `timeline` and `rust-timeline` run the scenarios of rows C-04 to C-10. One scenario has an empty box at zero, one has no resubmit prompt, one has typed text near the end, one has a failing answer and new lists at 18 s and 40 s, one refuses the extension, one answers 422 `extends_limit_reached`, and one has a second task in the background. The old page also has the ring scenario of rows C-01 to C-03 and C-11.

## Rows that were not checked

| Row | Reason |
| --- | --- |
| C-01 to C-03 and C-11 on the Rust page | The ring sits in the tab bar of S3, which has not landed. The old page gave the numbers. The draw and the ticker are S2's, and the host tests of the board cover them. |
| D-19 in WebKit | The composition events come from the Chrome DevTools protocol, which Playwright does not give for WebKit. The host test of the Enter decision covers the same cases. |
| The options of a task in an answer | The Rust page does not draw the options of a task yet, because `BoardHooks::show_details` has no implementer. The script ticks them on both pages by script, so the request carries them. |
| An answer with pictures, and Escape on the picture of the prompt | The host tests cover both with the `Images` and `ImageViewer` doubles. No row of this script sends a picture or presses Escape. |

## Differences that the checks accept

- The timeline numbers of the two pages differ by up to 1 s. The countdown ticks once a second, and each page started its tick at another moment. For example, in Chromium the empty box sent its answer at 9 s in the Rust page and at 9.7 s in the old page.
- A try after a failed answer comes only with the next task list. The check makes lists at 18 s and 40 s, so the second try comes about 32 s after the first, and the old page does the same.

## Runs that failed on the way

Five fails turned up before the final results. One showed a defect of the page, a call that nobody made. Four were limits of the script.

| Run | Check | What the run showed | Cause and change |
| --- | --- | --- | --- |
| Both engines, build `1d32ecd215ee` | `real` | The script waited 10 s for a response from `/api/submit` and none came. | Both pages send to `/api/tasks/<id>/submit`. The script waited for the wrong address. It now waits for the right one. |
| Both engines, build `eb4a1a644eef` | `real` | The script waited 10 s for the box of option A. | The Rust page does not draw options yet, because `BoardHooks::show_details` has no implementer. The script now ticks the option by script, as the other sections do. |
| Both engines, the same build | C-05, C-08 and C-09 of the Rust page | No extension request went out. The typed text left at 8 s to 9 s with the countdown, and the hold of ten idle seconds never started. | Nothing called `Live::typed`. The old page does it in `handleRealtimeTextareaAutosave`, which belongs to S3. S4 now listens to `input` of the box and calls it. The unit test is `typing_in_the_box_stamps_the_typing_hold_of_the_countdown`. |
| Both engines, build `2a27ca854f86`, script before `478e8cc5` | A-13 of the Rust page | The card of the stopped service left at once. | The script stubbed the task list on the old page only, so the Rust page read the real list. A route of the context now gives both pages the empty list (commit `478e8cc5`). The rerun of `close` passed in both engines. |
| WebKit, the same run | D-16, nothing typed | The old page still showed the toast `Stub accepted` of the step before. The Rust page showed none. | The script did not clear the toast of the step before, and the two pages hide it at their own moments. Each reset now hides the toast on both pages (commit `35ce1667`). The rerun passed. |

The final results are the full runs of build `2a27ca854f86` at commit `35ce1667`. The earlier full runs of that build, before commit `478e8cc5`, failed only in the two rows above.

## Other scripts

These scripts ran in both engines against the same build, at the same time as the runs above.

| Script | Chromium | WebKit | Fails and what they are |
| --- | --- | --- | --- |
| `s2_live.mjs` | 43 of 45 | 42 of 45 | S2-start, the order of the first requests: the Rust page asks for the prompts a third time before the first list read, and the old page asks after it. F-040, the id after a gap: both pages hold id 153 and the script expects 88, so the pages agree and the expectation is stale. H-11 in WebKit: the Rust page had reloaded twice and the old page once when the watch ended, with the load average above 150. The evidence of S2 names this row as late on a busy machine too. The code is S2's in all three |
| `s8_notify.mjs` | 333 of 335 | 338 of 338 | F-04 in Chromium: after the test button with the permission denied, the Rust page writes the title `[Notification] {{message}}` and the old page writes none. H-05 in Chromium: the iPhone hint came 1829 ms after DOMContentLoaded in the Rust page and 1456 ms in the old page, where the check says about 1.5 s. Both rows are S8's, and H-05 passed in WebKit |
| `s1_foundation.mjs` | 37 of 45 | 51 of 59 | S1-net says that the page makes no API call in S1, and the merged page does. A-10 finds no toast or no inline status on the task page (two rows in Chromium, three in WebKit). S1-status stops on a null element in Chromium. S1-diff (four languages) finds that two or three slots of `settings.detecting` hold the status of the settings panel and not the placeholder `Detecting…`. The join brief names S1-net and the A-10 rows as known fails, and the other rows come from slices that fill the page after S1 |
| `ui_s3_tabs.mjs` | not run | not run | The script does not exist, because S3 has not landed |

The three scripts ran at the same time as the runs above and as the builds of the gates, with a load average between 110 and 200.

## Size

`cargo xtask build-ui` wrote the page at build `2a27ca854f86`. The brotli sizes are:

| File | Bytes |
| --- | --- |
| `boot.js` | 323 |
| `app.js` | 16,097 |
| `app_bg.wasm` | 520,360 |
| Total | 536,780 |

The budget is 430,000 bytes, so the page is 106,780 bytes over it. The brief of the join says that the sum of the slices is over the budget. The share of S4 was measured once, in the first run of this slice: 57,756 bytes of brotli, from base `28c27529` to S4 at `4cad118b`. The input listener of the last change adds 571 bytes. The share was not measured again, because a build of the base takes about 7 min on this machine and the machine was busy.

The last line of `cargo xtask build-ui` for this build says `budget 430 KB = 430000 bytes brotli: OVER`.
