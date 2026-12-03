# Evidence of slice ui-s3-tabs

Slice S3, tabs and composer parking. It ports F-005, F-006, F-007, F-009, F-010, F-014, the new-task hint of F-008 and the deep links. The rows are B-01 to B-19 and D-01 to D-03 of `parity-checklist.md`. The API map is `docs/rust-rewrite/api/ui-s3-tabs.md`.

## Method

One Python oracle (`tools/golden/serve.py`) serves two pages in turn. The Rust page comes through a proxy that carries the WASM shell. The old page is what the oracle serves, with its own scripts. Each scenario runs the same steps on both pages, on a fresh oracle, and compares what the row names. A row passes when the Rust page equals the old page and the text of the checklist holds for both.

- Script: `tools/browser/ui_s3_tabs.mjs`. Playwright 1.64.0, Chromium 1248 and WebKit 2370, service workers blocked, a window of 1280 by 900 unless the row says otherwise.
- Command: `node tools/browser/ui_s3_tabs.mjs --engine chromium,webkit`. `--only labels,changes,overflow,resize,copy,links,switching,hint,unsent,state,rotation,drafts` runs some sections. `--work DIR` names the folder for the oracle state and the pictures, so that two runs can go at once.
- Page under test: a scratch tree, because this branch alone cannot run the page. The tree is this branch, a merge of `rust-rewrite-ui-s2-live` at `6208f3e6`, and a glue file that the lead has to write in the real merge (`api/ui-s3-tabs.md`, "Glue for the lead"). The glue forwards the host calls of S3 to the live updates of S2, forwards the hooks of the board to the composer and the tabs, sends the visual hint from the notifier, stands in for the prompt and the options of S7, and puts an ICU catalog behind `Lookup`. The last part is a stopgap for a gap of the foundation (see Differences).
- Final run: FINAL_RUN

## Results

Every row passes in both engines. "Compared" says what the script reads.

| Row | Chromium | WebKit | Compared |
| --- | --- | --- | --- |
| B-01, B-02, B-06 | pass | pass | Four tasks (a long `header_label`, a long id, an `iteration_label` of ` Round 2 `, a Japanese label). Per tab: label, title, badge, role, `aria-selected`, `tabindex`, ring stroke and the markup. The labels are `A label that is`, `pb-three-lo... abcdef`, `pc 30`. Focus order over Tab and Shift+Tab. |
| B-03 | pass | pass | Answer a middle task: its tab takes `task-tab-exit` and leaves, the other three keep their elements. Answer the active task: the active tab moves to a task that is still open. |
| B-04 | pass | pass | One, two and three changes in one list. The tabs keep their elements for one and two changes and are all new for three. The extra changes come from a patch of `GET /api/tasks`. |
| B-05 | pass | pass | Eight tabs at 420 px: both overflow flags at the start, at the end and back, and a picture of the bar at the start and at the end with the same hash on both pages. Three tabs at 1280, 300 and 1280 px: the right flag follows the width. |
| B-07 | pass | pass | Double-click puts the id on the clipboard. Shift plus double-click puts `<origin>/?task_id=cp-one`. The flash classes come in the same runs and last 450 to 900 ms. |
| B-08 | pass | pass | `?task_id=`, `?taskId=` and `?tid=` open the task, the server holds it as active, and the activate requests match. An id of 201 characters makes no request and the task opened last stays active. `?task=`, `#task_id=` and `#<id>` do nothing, because the old page reads neither (see Differences). |
| B-09 | pass | pass | `?aiia_test=1`, `true` and `yes` show one toast with the word Bark. `0` shows none. |
| B-10 | pass | pass | `writeText` rejects with `NotAllowedError`. The copy goes through the fallback and both texts and the flash match. |
| B-11 | pass | pass | Clicks on b, a, b at 60 ms, then c with its details held. Four activates, each with one details request within 40 ms. The prompt of c shows before the held answer arrives. The later list reads are not compared, because they follow the events of the server. |
| B-12 | pass | pass | Activate answers 500 with `error: "boom"`. The status line says `Could not switch. Try again.`, one `GET /api/tasks` follows, and the console line is `Activate task failed: boom`. |
| B-13 | pass | pass | `taskSwitchStart` then `taskSwitchComplete` on `window`. A listener on `document` sees nothing. |
| B-14 | pass | pass | The text of `#new-task-hint` over time, and the markup of the card as it was built. `Received 1 new question` shows for 2.4 to 3.7 s. Two tasks created together show one hint with 2. The markup (id, `role`, `aria-atomic`, the inline style, the icon) is the same on both pages, in the dark theme and in the light theme (`data-theme="light"` on the root). |
| B-15 | pass | pass | Emulated: the page reports `document.hidden`. A task arrives and no hint shows. The row is marked M in the checklist, so a real hidden tab stays a manual check (see Limits). |
| B-16 | pass | pass | A load with three tasks shows no hint. After three seconds offline, a task created meanwhile announces once as `Received 1 new question` and the two seen tasks do not. |
| B-17 | pass | pass | Text of 154 characters, the task answered from outside. The bar shows, the preview has 80 code points and ends with an ellipsis, restore gives `Z`, a blank line and the text, and the bar hides. A second scenario presses Dismiss: the bar hides, the box keeps `Z`, the focus is in the box, and the bar stays away. |
| B-18 | pass | pass | Text in two tasks, both gone from the list, a new task arrives. The bar offers the text of the task that was on screen. |
| B-19 | pass | pass | Text and option 1 return after switching away and back. The inputs are empty in the other task. Hiding the page stores the draft, and after the answer and one more hide it is gone. A second scenario gives three tasks each their own text and one box, then visits them in order and in reverse order, and each shows what it was given. The image part needs S6 and is covered by unit tests only. |
| D-01 | pass | pass | Typed text lands in `aiia.feedbackDrafts.v1` with the keys `drafts`, `saved_at` and `schema_version`, and `schema_version` is 1. It returns after a reload. An empty text removes the entry. A second scenario types into two tasks, reloads, and each draft comes back in its own task. |
| D-02 | pass | pass | 51 seeded drafts and one of 8 days. After typing, 50 remain: the typed one and the 49 newest seeded ones. The draft of 8 days and the two oldest seeded ones are gone. |
| D-03 | pass | pass | Typing and hiding the page at once leaves the text in the store within 80 ms. |

## Mutation checks of the browser rows

The new scenarios were tried against a page that had one rule broken on purpose. The scratch tree for this was a copy of the union tree with its own target folder. The page was rebuilt, the sections `links,hint,unsent,state,rotation,drafts` ran in both engines, and each broken rule failed the row that names it. The rows that no mutation touched passed. 6 of 16 checks passed in each engine, and the 10 that failed are in the table.

| Rule broken | Where | Row that failed |
| --- | --- | --- |
| `task` added to the query names of a task id | `tasks_sync/facts.rs` (S2), the reader that the page uses | B-08 |
| `yes` dropped from the values of `aiia_test` | `aiia-ui-core::deep_link` | B-09 |
| `role="alert"` on the hint card instead of `status` | `tabs/hint.rs` | B-14, in the dark and in the light scenario |
| The focus call dropped from Dismiss | `unsent_bar.rs` | B-17, the Dismiss scenario |
| The parked text not restored when a task becomes active | `composer_port/mod.rs` | B-19, both scenarios |
| The draft saved without a task id | `composer_port/drafts.rs` | D-01, both scenarios, and D-02 |

D-03 passed under all of them, as it should: it flushes through the page-exit path and does not use the debounced save.

A caution for anyone who copies a tree to mutate it. `cargo xtask` finds its tree through a path that is fixed when `aiia-contract` is compiled, so with a target folder that another tree has used, `cargo xtask build-ui` builds and writes that other tree. The first try did this. It rebuilt the unmutated tree, and every row passed, which is how the mistake showed. The second try used its own target folder.

## Size

`cargo xtask build-ui` on the merge base of this branch (`4e1ee095`, S1 only) and on this branch, brotli bytes:

| Build | `boot.js` | `app.js` | `app_bg.wasm` | Total |
| --- | --- | --- | --- | --- |
| Base | 323 | 6,384 | 103,831 | 110,538 |
| This branch | 323 | 7,406 | 162,149 | 169,878 |
| Slice adds | 0 | 1,022 | 58,318 | 59,340 |
| Scratch tree (S1, S2, S3, glue) | 323 | 8,004 | 228,707 | 237,034 |

The size gate is 430,000 bytes of brotli. `cargo xtask size-gate` passes on this branch and `cargo xtask build-ui` passes it on the scratch tree. The raw `app_bg.wasm` grows from 324,646 to 479,351 bytes. The slice code is about 5,300 lines, tests included, in `aiia-ui::{tabs, composer_port, unsent_bar, deep_link, host, one_shots}` and `aiia-ui-core::{drafts, unsent, deep_link, switch_lock, focus_request, tab_overflow}`. Only two `web-sys` features were added, `EventInit` and `MouseEvent`. The slice takes 14 percent of the budget on its own, and the scratch tree with S2 takes 55 percent.

## Foundation regression

`node tools/browser/s1_foundation.mjs` on the page of this branch alone (S1 and S3, no S2): 118 of 118 checks pass, 59 in each engine. The `tabs` init does not disturb the status line, the language switch, the teardown or the error screen.

## Limits of the evidence

- The Rust page ran in a scratch tree with the glue. In this branch alone `host::page_host` returns `Standalone`, so the tabs do not tell the live updates about a switch and do not read the list after a failed switch.
- B-19 has no image in the browser test, because the image list is S6's. The park and restore of an image list is covered by `composer_port` unit tests.
- B-15 emulates the hidden tab with an override of `document.hidden` and `document.visibilityState`. A probe in both engines opened a second page in the same context and brought each one to the front in turn. The first page never reported `hidden`, so a headless run cannot make a real background tab.
- The clipboard is checked through a wrapper of `navigator.clipboard.writeText` and `document.execCommand("copy")`. The script does not read the system clipboard.
- The markup compare of the tabs drops what changes with time: the number and the dash offset of the ring, the seconds in the ring title, the class and the delay of the entrance animation. It also drops white space between tags. The Rust page builds the ring with DOM calls, so it has no white space text nodes inside the tab where the old page has some. The markup compare of the hint card drops nothing.
- The number of list reads after a switch is not compared. It follows the events of the server and differs from run to run on the old page too.
- The language is English. The foundation catalog has no plural pass (see Differences), so the scratch tree carries an English ICU wrapper. Tooltips in Chinese were not compared.
- On the scratch page the task of a deep link is switched by the board of S2, and `facts::deep_link_id` of S2 reads the address. S3's `deep_link::read_location` only supplies the Bark flag there. The browser rows of B-08 therefore test S2's reader. S3's rule is pinned by the vectors of the old function (`vectors_ui_deep_link.rs`), and the mutation of `aiia-ui-core::deep_link` is caught by B-09.

## Differences from the old page

None fails a row. These are the known ones.

- Plural messages. The foundation catalog `FlatCatalog::render` returns the raw template, so the hint shows `Received {count, plural, ...}` in the Rust page until the lead puts a `Lookup` over the ICU catalog of `aiia-ui-core::i18n`. The scratch tree has that `Lookup` and B-14 passes with it.
- `Tabs::apply_deep_link` shows the Bark toast in `tabs::init`. S2 does not call it. S2 reads the deep link a second time in `facts::deep_link_id`.
- The limit of 200 characters for the id of a deep link counts UTF-16 units, as `String.length` does in the old page. The old page has no hash form of the deep link and no `?task=`, and neither has the port. The brief names both, and the script proves that they do nothing on both pages.
- The ticked options of a task are a list of flags in `per_task`. The old page keeps an array in one place and an object keyed `option-N` in another and reads both by position.
- A task that closes keeps its text in the store until the next reconcile, as in the old page. Hiding the page is one.
- `PerTask` is a `HashMap`, so the order of draft entries with the same timestamp can differ from the old page when more than 50 drafts exist. Nothing else depends on it.
- `feedback_drafts.js` rebinds its `input` listener when `#feedback-text` is replaced, and `init` can run twice. The old runtime tests cover both (`test_feedback_drafts_runtime_r452.py`). The Rust page has one element for the whole life of the page and one start, so neither case can happen. The other three runtime tests (pagehide flush, pagehide takes the current box, hidden stops the timer and visible starts it) have a Rust unit test each in `composer_port/drafts.rs`.

## Unit and mutation evidence

- `cargo test --workspace --no-fail-fast`: 1,375 tests pass in 144 test binaries. `cargo test -p aiia-ui --lib` runs 120 of them. 37 are in `tabs`, 10 in `composer_port`, 6 in `unsent_bar` and 4 in `one_shots`.
- `aiia-ui-core` replays vectors recorded from the old scripts for `drafts`, `unsent`, `deep_link`, `switch_lock`, `focus_request`, `tab_overflow` and `task_diff` (`tests/vectors_ui_*.rs`).
- Mutation checks are in `decisions/ui-s3-tabs.tsv`. 53 rules of the tabs, the switch, the copy, the hint and the one-shot timers were broken once each and a test failed every time. The composer, the focus request and the tab overflow have their own rows.
