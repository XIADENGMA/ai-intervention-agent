# Evidence of slice ui-s3-tabs

Slice S3, tabs and composer parking. It ports F-005, F-006, F-007, F-009, F-010, F-014, the new-task hint of F-008 and the deep links. The rows are B-01 to B-19 and D-01 to D-03 of `parity-checklist.md`. The API map is `docs/rust-rewrite/api/ui-s3-tabs.md`.

## Method

One Python oracle (`tools/golden/serve.py`) serves two pages in turn. The Rust page comes through a proxy that carries the WASM shell. The old page is what the oracle serves, with its own scripts. Each scenario runs the same steps on both pages, on a fresh oracle, and compares what the row names. A row passes when the Rust page equals the old page and the text of the checklist holds for both.

- Script: `tools/browser/ui_s3_tabs.mjs`. Playwright 1.64.0, Chromium 1248 and WebKit 2370, service workers blocked, a window of 1280 by 900 unless the row says otherwise.
- Command: `node tools/browser/ui_s3_tabs.mjs --engine chromium,webkit`. `--only labels,changes,overflow,resize,copy,links,switching,hint,unsent,state,rotation,drafts` runs some sections. `--work DIR` names the folder for the oracle state and the pictures, so that two runs can go at once.
- Page under test: the page that `cargo xtask build-ui` writes for this branch after the merge with `rust-rewrite` (wasm version `d54ec261e32a`). There is no scratch tree and no glue. The tabs and the composer run on the live updates of S2 and on its hooks, and the page has S1, S2, S8 and S10 around them. The base has no S7 (the prompt, the options and the placeholder of a task), and the catalog of S1 has no plural pass. A row that reads one of those two fails, and its line in the table names the cause.
- Final run: 2026-12-03, on the merged tree. 44 of 58 checks pass: 22 of 29 in each engine. The 14 that fail are 7 per engine, and each has a cause outside this slice (next section).
- Reading a failure: a failing line of the log holds both pictures, and a diff of them names every path that differs. That diff is what the "Why it fails" column reports.

## Results

"Compared" says what the script reads. A pass means that the Rust page equals the old page for that row. A row that fails differs from the old page in the paths of its last column and in nothing else.

| Row | Chromium | WebKit | Compared | Why it fails |
| --- | --- | --- | --- | --- |
| B-01, B-02, B-06 | fail | fail | Four tasks (a long `header_label`, a long id, an `iteration_label` of ` Round 2 `, a Japanese label). Per tab: label, title, badge, role, `aria-selected`, `tabindex`, ring stroke and the markup. The labels are `A label that is`, `pb-three-lo... abcdef`, `pc 30`. Focus order over Tab and Shift+Tab. | Two paths. The ring title of each tab is the raw template `{seconds, plural, one {#s until auto-reply} other {#s until auto-reply}}`, since the catalog of S1 has no plural pass. The Tab key meets no option box, since S7 draws none: the old page goes from the tab to `#option-0` and `#option-1` (in WebKit to the resize handle of the options), the Rust page to `#feedback-text`. The labels, titles, badges, roles, `aria-selected`, `tabindex`, strokes and the rest of the markup are equal. |
| B-02 (tooltips) | pass | pass | A change of language rewrites the tooltips of the tabs, and they come back with the language. | |
| B-03 | pass | pass | Answer a middle task: its tab takes `task-tab-exit` and leaves, the other three keep their elements. Answer the active task: the active tab moves to a task that is still open. | |
| B-04 | pass | pass | One, two and three changes in one list. The tabs keep their elements for one and two changes and are all new for three. The extra changes come from a patch of `GET /api/tasks`. | |
| B-05 | pass | pass | Eight tabs at 420 px: both overflow flags at the start, at the end and back, and a picture of the bar at the start and at the end with the same hash on both pages. Three tabs at 1280, 300 and 1280 px: the right flag follows the width. | |
| B-07 | pass | pass | Double-click puts the id on the clipboard. Shift plus double-click puts `<origin>/?task_id=cp-one`. The flash classes come in the same runs and last 450 to 900 ms. | |
| B-08 | pass | pass | `?task_id=`, `?taskId=` and `?tid=` open the task, the server holds it as active, and the activate requests match. An id of 201 characters makes no request and the task opened last stays active. `?task=`, `#task_id=` and `#<id>` do nothing, because the old page reads neither (see Differences). The board of S2 follows the link through `TabHooks` and `Tabs::switch`. | |
| B-09 | pass | pass | `?aiia_test=1`, `true` and `yes` show one toast with the word Bark. `0` shows none. | |
| B-10 | pass | pass | `writeText` rejects with `NotAllowedError`. The copy goes through the fallback and both texts and the flash match. | |
| B-11 | fail | fail | Clicks on b, a, b at 60 ms, then c with its details held. Four activates, each with one details request within 40 ms. The prompt of c shows before the held answer arrives. The later list reads are not compared, because they follow the events of the server. | One path. The four switches, the request counts and the task that settles are equal. The prompt that shows early and late is `Loading…` on the Rust page and `Prompt of sw-c` on the old page, since S7 draws no prompt. `Switcher` does call `BoardHooks::show_cached`, which a unit test and a test on the real driver see. |
| B-12 | pass | pass | Activate answers 500 with `error: "boom"`. The status line says `Could not switch. Try again.`, one `GET /api/tasks` follows, and the console line is `Activate task failed: boom`. The read goes through `Live::read(ReadReason::ActivateFailed)` of S2. | |
| B-13 | pass | pass | `taskSwitchStart` then `taskSwitchComplete` on `window`. A listener on `document` sees nothing. | |
| B-14 | fail | fail | The text of `#new-task-hint` over time, and the markup of the card as it was built. `Received 1 new question` shows for 2.4 to 3.7 s. Two tasks created together show one hint with 2. The markup (id, `role`, `aria-atomic`, the inline style, the icon) is the same on both pages, in the dark theme and in the light theme (`data-theme="light"` on the root). | One path in each of the two scenarios: the text node of the card. The Rust page shows the raw template `Received {count, plural, one {# new question} other {# new questions}}`, since the catalog of S1 has no plural pass. The timing, the number of cards and the rest of the markup are equal. |
| B-15 | pass | pass | Emulated: the page reports `document.hidden`. A task arrives and no hint shows. The row is marked M in the checklist, so a real hidden tab stays a manual check (see Limits). | |
| B-16 | fail (1 of 2) | fail (1 of 2) | A load with three tasks shows no hint (passes). After three seconds offline, a task created meanwhile announces once as `Received 1 new question` and the two seen tasks do not (fails). | One path: the text of the one announcement, the raw template. That exactly one task announces and that the two seen tasks do not is equal. |
| B-17 | pass | pass | Text of 154 characters, the task answered from outside. The bar shows, the preview has 80 code points and ends with an ellipsis, restore gives `Z`, a blank line and the text, and the bar hides. A second scenario presses Dismiss: the bar hides, the box keeps `Z`, the focus is in the box, and the bar stays away. The text reaches the bar through `BoardHooks::remember_unsent` of the real board. | |
| B-18 | pass | pass | Text in two tasks, both gone from the list, a new task arrives. The bar offers the text of the task that was on screen. | |
| B-19 | fail | fail | Text and option 1 return after switching away and back. The inputs are empty in the other task. Hiding the page stores the draft, and after the answer and one more hide it is gone. A second scenario gives three tasks each their own text and one box, then visits them in order and in reverse order, and each shows what it was given. The image part needs S6 and is covered by unit tests only. | The script ticks `#option-1` (`#option-0` in the second scenario) and times out after 30 s on the Rust page, since S7 draws no option boxes. The park and the load of the text and the options are checked by the tests of `tabs/with_live.rs` and by the vectors of `composer_port` instead. |
| D-01 | pass | pass | Typed text lands in `aiia.feedbackDrafts.v1` with the keys `drafts`, `saved_at` and `schema_version`, and `schema_version` is 1. It returns after a reload. An empty text removes the entry. A second scenario types into two tasks, reloads, and each draft comes back in its own task. | |
| D-02 | pass | pass | 51 seeded drafts and one of 8 days. After typing, 50 remain: the typed one and the 49 newest seeded ones. The draft of 8 days and the two oldest seeded ones are gone. | |
| D-03 | pass | pass | Typing and hiding the page at once leaves the text in the store within 80 ms. | |

Before the join, the same script ran in a scratch tree that stood in for S7 and for the plural pass. Every check passed in both engines there. The 14 checks that fail now are the ones that read exactly those two stand-ins, so the first run after S7 and the plural pass of S1 land should read 58 of 58.

## Other browser scripts on the merged page

The three scripts of the other slices ran on the same page in Chromium and WebKit, as `tools/ui-dev/README.md` says. The logs stay outside the tree, so each failure is described here. The S8 script ran against the Rust server that `cargo build -p ai-intervention-agent` writes, built after the last change of the page.

| Script | Chromium | WebKit | Failing checks |
| --- | --- | --- | --- |
| `s1_foundation.mjs` | 55 of 59 | 55 of 59 | `S1-net` and three `A-10` rows, the same four in both engines |
| `s2_live.mjs` | 45 of 45 | 43 of 45 | `H-04` and `H-11` |
| `s8_notify.mjs` | 341 of 343 | 346 of 346 | `F-04` and `H-05` (two rows) |

None of the failures comes from the tabs or the composer. The causes, one by one:

- `S1-net`, "the page makes no API call in S1". That was true when S1 stood alone. S2 is in the base now, so the page reads `/api/config`, `/api/tasks`, `/api/events` and the prompts.
- `A-10`, task page, warning, info and error. The script puts the page in the task state by setting `display` of `#no-content-container` by hand. S2's board owns that element now (`tasks_sync/driver.rs` writes it), so the page is back in the waiting state when the script shows its status, and the line goes to the box of the waiting page. The success row of the same group passes, because the toast shows on both pages. A trace of the samples in Chromium showed the text in `#no-content-status-message` and none in `#status-message`.
- `H-04` in WebKit, "a good list read follows the return of the server". It failed once and passed in two reruns of the section, 5.2 s and 1.7 s after the start.
- `H-11` in WebKit, "a 401 reloads once". The check wants two loads on both pages. The Rust page counts two, and the old page counts one when its notice is first seen. It fails the same way in a rerun of the section, and in a rerun with a work folder of its own. The script keeps the state of its oracle in a fixed folder, and other workers run it on this machine, so the second rerun used a copy of the script with another folder.
- `F-04` in Chromium, "the test button, permission denied". The Rust page logged one more entry, a title flash with the raw text `[Notification] {{message}}`. The scenario passes alone, 8 of 8. The raw text is the gap of the catalog that the evidence of S8 names.
- `H-05` in Chromium, the two rows that time the hint for iOS. The old page shows it 1.5 s after `DOMContentLoaded`. The Rust page showed it 2.1 to 2.4 s after its start, where the script expects about 1.5 s. The rows fail again when the section runs alone, and the load average was above 150 both times. The other rows of the section pass.

## Mutation checks of the browser rows

These ran in the scratch tree before the join. The new scenarios were tried against a page that had one rule broken on purpose. The scratch tree was a copy of the union tree with its own target folder. The page was rebuilt, the sections `links,hint,unsent,state,rotation,drafts` ran in both engines, and each broken rule failed the row that names it. The rows that no mutation touched passed. 6 of 16 checks passed in each engine, and the 10 that failed are in the table.

| Rule broken | Where | Row that failed |
| --- | --- | --- |
| `task` added to the query names of a task id | The reader that the page used then (S2's own copy of the rule) | B-08 |
| `yes` dropped from the values of `aiia_test` | `aiia-ui-core::deep_link` | B-09 |
| `role="alert"` on the hint card instead of `status` | `tabs/hint.rs` | B-14, in the dark and in the light scenario |
| The focus call dropped from Dismiss | `unsent_bar.rs` | B-17, the Dismiss scenario |
| The parked text not restored when a task becomes active | `composer_port/mod.rs` | B-19, both scenarios |
| The draft saved without a task id | `composer_port/drafts.rs` | D-01, both scenarios, and D-02 |

D-03 passed under all of them, as it should: it flushes through the page-exit path and does not use the debounced save.

The first rule is now one rule in `aiia-ui-core::deep_link`, which S2 calls too. The recording of the old function did not catch that mutation when it was tried again after the join, because no case held a name like `task`. The recording has ten more cases now: eight names that look like a task key but are not, and two with a real key beside one. With them the same mutation fails `an_address_asks_for_the_same_task_as_in_the_old_page`.

A caution for anyone who copies a tree to mutate it. `cargo xtask` finds its tree through a path that is fixed when `aiia-contract` is compiled, so with a target folder that another tree has used, `cargo xtask build-ui` builds and writes that other tree. The first try did this. It rebuilt the unmutated tree, and every row passed, which is how the mistake showed. The second try used its own target folder.

## Size

`cargo xtask build-ui` on the merge base of this branch before the join (`4e1ee095`, S1 only), on this branch before the join, and on the merged tree, brotli bytes:

| Build | `boot.js` | `app.js` | `app_bg.wasm` | Total |
| --- | --- | --- | --- | --- |
| Base | 323 | 6,384 | 103,831 | 110,538 |
| This branch before the join | 323 | 7,406 | 162,149 | 169,878 |
| Slice adds | 0 | 1,022 | 58,318 | 59,340 |
| Scratch tree (S1, S2, S3, glue) | 323 | 8,004 | 228,707 | 237,034 |
| Merged tree (`rust-rewrite` and this branch) | 323 | 11,273 | 295,034 | 306,630 |

The size gate is 430,000 bytes of brotli. `cargo xtask size-gate` passes on the merged tree with 306,630 bytes, 71 percent of the budget. The raw `app_bg.wasm` of the merged tree is 891,313 bytes. The slice code is about 5,700 lines, tests included, in `aiia-ui::{tabs, composer_port, unsent_bar, deep_link, one_shots}` and `aiia-ui-core::{drafts, unsent, deep_link, switch_lock, focus_request, tab_overflow}`. Only two `web-sys` features were added, `EventInit` and `MouseEvent`. The slice took 14 percent of the budget on its own when it was measured alone.

## Limits of the evidence

- S7 and the plural pass of S1 are not in the base, so 7 checks per engine fail for the causes in the table. The rest of each of those pictures is equal. The scratch run before the join, which had stand-ins for both, passed all of them.
- B-19 has no image in the browser test, because the image list is S6's. The park and restore of an image list is covered by `composer_port` unit tests.
- B-15 emulates the hidden tab with an override of `document.hidden` and `document.visibilityState`. A probe in both engines opened a second page in the same context and brought each one to the front in turn. The first page never reported `hidden`, so a headless run cannot make a real background tab.
- The clipboard is checked through a wrapper of `navigator.clipboard.writeText` and `document.execCommand("copy")`. The script does not read the system clipboard.
- The markup compare of the tabs drops what changes with time: the number and the dash offset of the ring, the seconds in the ring title, the class and the delay of the entrance animation. It also drops white space between tags. The Rust page builds the ring with DOM calls, so it has no white space text nodes inside the tab where the old page has some. The markup compare of the hint card drops nothing.
- The number of list reads after a switch is not compared. It follows the events of the server and differs from run to run on the old page too.
- The language is English. Tooltips in Chinese were not compared.
- Other builds loaded the machine during the run. None of the 14 failures is a matter of timing: the diff of each one names only the paths of the table.

## Differences from the old page

The first one fails rows (B-01, B-14 and B-16), and the others fail none. These are the known ones.

- Plural messages. `FlatCatalog::render` of the foundation returns the raw template, so the hint and the ring titles show `{count, plural, ...}` and `{seconds, plural, ...}` in the Rust page until a catalog runs the plural pass of `aiia-ui-core::i18n`. That needs an `Intl` backed `PluralRules` and `NumberFormat` in `aiia-ui-web`, and it is a change of S1. The scratch tree before the join had that catalog, and B-14 and the ring titles passed with it.
- `Tabs::apply_deep_link` shows the Bark toast in `tabs::init`. S2 does not call it. The task of a link is read by one rule, `aiia_ui_core::deep_link`, for the board of S2 (`from_params`) and for the Bark flag (`read`).
- The limit of 200 characters for the id of a deep link counts UTF-16 units, as `String.length` does in the old page. The old page has no hash form of the deep link and no `?task=`, and neither has the port. The brief names both, and the script proves that they do nothing on both pages.
- The ticked options of a task are a list of flags in `per_task`. The old page keeps an array in one place and an object keyed `option-N` in another and reads both by position.
- A task that closes keeps its text in the store until the next reconcile, as in the old page. Hiding the page is one.
- `PerTask` is a `HashMap`, so the order of draft entries with the same timestamp can differ from the old page when more than 50 drafts exist. Nothing else depends on it.
- `feedback_drafts.js` rebinds its `input` listener when `#feedback-text` is replaced, and `init` can run twice. The old runtime tests cover both (`test_feedback_drafts_runtime_r452.py`). The Rust page has one element for the whole life of the page and one start, so neither case can happen. The other three runtime tests (pagehide flush, pagehide takes the current box, hidden stops the timer and visible starts it) have a Rust unit test each in `composer_port/drafts.rs`.

## Unit and mutation evidence

- `cargo test --workspace --no-fail-fast`: 2,330 tests pass in 214 test binaries, with none failed or ignored. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` are clean. `cargo xtask contract verify` gives 242 scenarios, 233 pass, 9 pending and none fail. `cargo xtask contract mcp-verify` gives 68 scenarios, 67 pass, 1 pending and none fail. The pending ones belong to the server slices.
- `cargo test -p aiia-ui -p aiia-ui-core` runs 701 of those tests. `cargo test -p aiia-ui --lib` runs 292 of them. 48 are in `tabs` (9 of them in `with_live`), 11 in `composer_port`, 6 in `unsent_bar` and 4 in `one_shots`.
- `aiia-ui-core` replays vectors recorded from the old scripts for `drafts`, `unsent`, `deep_link`, `switch_lock`, `focus_request`, `tab_overflow` and `task_diff` (`tests/vectors_ui_*.rs`). The deep link recording has 376 cases, and the same rule answers the 539 cases of S2's recording.
- `tabs/with_live.rs` runs the real driver of S2 with the real tabs, composer and hooks: the first list, the ring time, the park and the load of a switch, the cached prompt before the details, a read held back by the lock, a refused activation, the unsent text before the record is dropped, a pending focus and a link.
- Mutation checks are in `decisions/ui-s3-tabs.tsv`. Before the join, 53 rules of the tabs, the switch, the copy, the hint and the one-shot timers were broken once each and a test failed every time. After the join, 16 rules of the new calls were broken once each: 15 were caught, and the survivor drops the future of `Live::load_details`, which S2's driver runs when the method is called, so it changes nothing. The composer, the focus request and the tab overflow have their own rows.
