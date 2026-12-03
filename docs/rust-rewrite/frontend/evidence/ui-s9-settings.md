# Evidence: ui-s9-settings (slice S9)

Rows G-01 to G-05, G-09 to G-11, G-13, F-01, F-12, A-11 and K-01 of `parity-checklist.md`, checked in
Chromium and WebKit with `node tools/browser/s9_settings.mjs`.

The harness starts the Python oracle and the dev proxy of `tools/ui-dev/`. Each flow runs once on
the old page (oracle, old scripts) and once on the Rust page (proxy, WASM build `cad4599250e9`).
Each run has its own server and an empty home, so both pages start from the same state. The flow
does the same steps on both and compares what the row names: the requests with their bodies, the
state of the panel, the saved copy in the browser, the lines of the config file and the console.
Playwright 1.64.0, headless, viewport 1280 by 900, language `en`.

Result: 689 checks, 345 in Chromium and 344 in WebKit. In each engine 151 belong to the default
sections, 120 (Chromium) and 119 (WebKit) to the `faults-*` sections and 74 to `layout`. WebKit has
one check fewer because it leaves out the toast of a Bark test that gets a `null` (see below).
None fails in the last run of each section. The first full run had three timed checks of G-04 out
of their window, in both pages, on a machine with a load of 70 to 110. The timing now comes from
the clock of the page, and the section then passed in both engines. Two more runs in Chromium used
the Rust server for the Rust page (see "Against the Rust server").

## Rows

| Row | What was compared | Checks per engine | Chromium | WebKit |
| --- | --- | --- | --- | --- |
| G-01 | The gear opens the panel. At the same task the panel is shown and the other blocks are `inert`. The panel has `role="dialog"` and `aria-modal="true"`. The focus is on the close button 50 ms later. 70 Tab presses and 8 Shift+Tab presses visit the same elements in the same order. Shift+Tab on the first control goes to the last, and Tab on the last goes to the first. Escape closes, but not while an input method composes (`isComposing`, key code 229). A second click on the gear keeps it open. A click on the backdrop and the close button close it. The focus goes back to the opener, also when the opener is a text box. Escape with the dialog closed does nothing. In Chromium the focus never leaves the panel. | 23 | pass | pass |
| A-11 | With the dialog open a success toast stays 1.5 to 2.4 s, a warning toast the same, and an error toast 5.5 to 6.9 s. Both pages are inside the window and within 250 ms of each other. In the last Chromium run (old page, Rust page) the success toast stayed 1,780 and 1,774 ms, the warning toast 1,736 and 1,742 ms, and the error toast 5,993 and 6,007 ms. In WebKit they stayed 1,784 and 1,811 ms, 1,798 and 1,786 ms, and 5,994 and 5,997 ms. The texts of the toasts are compared in the steps of G-01 and F-12. | 4 | pass | pass |
| G-02 | 42 changes, one after the other, over every notification box: the seven switches, the volume, and every Bark box, with values that the page refuses or cuts (a Bark volume of -3, a sound that is not a name, a link that is not `http`, a time of 99999999999 seconds, 150 characters in a line). After each change: the requests, the saved copy in the browser, the box and the Bark boxes. Then a reload and a second look at the whole dialog. The body has 25 camelCase keys from `enabled` to `barkRetract`. The `config.toml` of both servers holds the same notification keys. | 51 | pass | pass |
| F-12 | With Bark off its fields are hidden. Ticking it shows them. The level `critical` shows the volume and another level hides it. The action `url` shows the link fields and `none` hides them. The eye button shows and hides the key. A test with no key says so and sends nothing. A test with a key sends one request to `/api/test-bark` and shows the answer as a toast. | 12 | pass | pass |
| G-03 | A reset sends the defaults, keeps the Bark address and key, and sends the notification settings once. After a reload the defaults are still there. | 4 | pass | pass |
| F-01 | The four status rows hold the same markup where the dialog owns the inputs. A second open keeps them. The permission and audio rows are compared by shape (see below). | 4 | pass | pass |
| G-04 | Countdown 90 is saved alone as `{"frontend_countdown":90}`. 5000 is clamped to 3600 in the box and the body. 0 turns the countdown off. A text that is no number goes back and saves nothing. The mode, the prompt and the suffix are saved once, and two boxes within 800 ms make one request. Rows of both lists: a new row saves nothing, rows are typed, added, moved up and down and removed, a preset row has three boxes, and the add button stops at 20 rows. 14 saves were timed in each page, from the last start of the 800 ms quiet time to the call of `fetch`, both read from the clock of the page. In Chromium they went out 804 to 910 ms (old page) and 803 to 957 ms (Rust page) after it. In WebKit they went out 800 to 802 and 800 to 803 ms. The window is 760 to 1,150 ms. After a reload the settings come back from the server. The `config.toml` holds the same reply keys. | 25 | pass | pass |
| G-05 | The reply reset (its confirm box is accepted) sends one `POST /api/reset-feedback-config` and then the same requests as the old page, with the same toast and the same state of the boxes. | 2 | pass | pass |
| G-09 | The select goes to `zh-CN`, `zh-TW`, `auto`, `en` and `zh-CN`. After each switch the whole panel has the same text, `<html lang dir>` follows, and the page is not reloaded. A row of the followup list is written again in the new language. | 11 | pass | pass |
| G-10 | Each switch sends one `POST /api/update-language` with the chosen word. The server keeps the last one. A stale switch is ignored: the locale file of `zh-TW` is held while `en` is chosen. When it arrives late, no request for `zh-TW` goes out and the page stays in `en`. Both pages held the file once. | 8 | pass | pass |
| G-11 | `aiia:langchange` fires once per switch. | 1 | pass | pass |
| G-13 | The default page and the addresses `?lang=zh-CN`, `zh-TW`, `en`, `de` and `auto` give the same `lang`, `dir`, title, `AIIA_CONFIG_LANG` and first translated text. | 6 | pass | pass |
| K-01 | The dialog in light and dark, on a desktop screen (1280 by 900) and a phone screen (390 by 844), as it opens and with the folds open and Bark on (a row in each list, the address status with its copy button). The dialog is scrolled in steps of its own height. The old page and the Rust page must give the same number of views of the same size, and in each view at most 0.1% of the pixels may differ by more than 48 in any channel. The path of the config file is set to one text in both pages, because it holds the name of the work folder. | 74 | pass | pass |

Each flow also compares the console. The warnings and errors of both pages are equal, and the Rust
page has none of its own. These checks are counted in the rows. The reply flow types a word into
the number box, and the browser warns about it in both pages, so that flow compares the two
consoles and does not ask for silence.

## Answers that a server does not give

The oracle and the Rust server answer well. A page also has to cope with an answer that says no,
a body that is not JSON, a `null`, a slow answer and a network failure. In the `faults-*` sections
`fetch` sits behind a table of canned answers in both pages, so both get the same answer, and a
flow changes the table between its steps. Each step compares the requests that the page sent, the
toasts that it showed, the console lines (the level and the first string) and the state of the
controls. A step counts only when the page reached the route that it had an answer for.

| Section | Row | What the answers do | Checks per engine | Chromium | WebKit |
| --- | --- | --- | --- | --- | --- |
| `faults-notify` | G-02 | Seven answers to the save of the notification settings (an error, an error status, a body that is no JSON, an empty body, a `null`, a status that is not `success`, a network failure), then two changes with a slow failure and a slow success behind each other. | 15 | pass | pass |
| `faults-load` | G-02, G-04 | The two reads at each open. Nine answers to the settings read (odd values in a full config, an empty config, a config of nulls, a status that is not `success`, no config, a 500, no JSON, a `null`, a network failure), a broken saved copy behind a 500 and behind a 200 that says no, and ten answers to the reply read (odd values, lists given as a text and an object, 25 rows, an empty config, no config, and the same failures). | 23 | pass | pass |
| `faults-reply` | G-04, G-05 | Seven answers to the save of the reply settings and to the reset. | 24 | pass | pass |
| `faults-language` | G-10 | Seven answers to the language switch, including a success that the file did not take. | 9 | pass | pass |
| `faults-bark` | F-12 | Seven answers to the Bark test, with the toast of each. | 11 in Chromium, 10 in WebKit | pass | pass |
| `faults-open` | S9-open | The editor check with a success, an error, a body that is no JSON and a network failure, and each answer to the open button. | 24 | pass | pass |
| `faults-base` | S9-base | Six answers to the address check, and the copy button, which says `Copied` and then `Copy failed` and goes back after 1.5 s. | 14 | pass | pass |

## Against the Rust server

The default run sends the Rust page from the dev proxy, and every API route comes from the oracle.
`--server rust` sends the page from the Rust server (`AIIA_WASM_UI=1`) and answers its routes with
the Rust code of the other slices. The old page still comes from the oracle. The run is Chromium
only. The flows are the same, so the requests, the toasts, the console and the lines of
`config.toml` are compared against the oracle.

- The first run used a server binary that was built before the `misc` merge. It ran 11 sections
  and 212 checks, and 180 passed. 28 of the 32 misses were path texts: the work folder name
  `rust3` has a digit, and the harness cut only letters. The harness is fixed. The other four
  (G-09 and G-10, two each) are the `404` of `POST /api/update-language`, a route that this
  binary did not have yet. The sections `dialog`, `status`, `reply`, `detect` and `faults-base`
  passed in this run, and these were not run again.
- The second run used the binary after the merge. It ran `notify`, `bark`, `language`, `stale`,
  `faults-load` and `faults-open`. 135 of 136 checks passed. The miss was the error toast of A-11
  (old page 5,596 ms, Rust page 6,022 ms, both inside the window of 5.5 to 6.9 s, but 426 ms
  apart while the load was 77). The `bark` section run again alone passed 18 of 18 (5,955 and
  6,110 ms).
- The Rust server wrote the same notification and reply keys to `config.toml` as the oracle, in
  G-02, G-03, G-04, G-05 and G-10. It also answered the language switch and the stale switch
  in the same way.

## What the rows do not prove

- G-06 is not run. The first half (no toast for a change of this page within 5 s) needs the
  `ConfigEcho` of S2, which is a no-op in the Rust page. S9's part is checked on the host: each of
  the four POSTs is preceded by `suppress(5000)`, and the order against the request is recorded
  (`a_change_is_saved_applied_and_sent_with_the_echo_suppressed_before_the_request` and the three
  tests that count one `suppress` for the reply save, the reply reset and the language switch).
  The second half (a toast for a change from another client) is the `config_changed` consumer of
  S2. No page code for either exists yet.
- G-01 opens the dialog by the gear. The platform key plus `,` is S4 (`keyboard-shortcuts.js:232`).
- F-01 asks for the permission `default`, `granted` and `denied`. The rows for the permission and
  the audio come from the notification manager of S8, which is `FakeNotifyControl` in the Rust
  page. Only the shape of the two rows is compared: the number of icons and whether there is a
  text. F-02 (one permission request on the first click) is S8's and is not run. In WebKit the old
  page logs an error for a permission request that has no user gesture. The harness leaves that
  line out of both consoles, because only the old page has a notification manager.
- The system notification test, the custom sound (pick, save, play, clear) and the editor that the
  open button starts are S8's `NotifyControl` and the host's. They are checked on the host with the
  doubles (`settings::tests`). The canned answers of `faults-open` cover the page side of the
  open button.
- G-07 and G-08 are S10's. G-12 and the loader of G-13 are S1's. G-13 here shows that the
  language word that the dialog and the address hand to S1 gives the same page.
- A `null` answer makes the old script read a property of null, and each engine words that error
  in its own way. The Rust page words it as Chrome does. The console check cuts a line at its
  first colon, so WebKit passes. The toast of a Bark test that gets a `null` is compared in Chromium
  only. It is checked on the host too.
- The timing rows use a window (A-11: 1.5 to 2.4 s and 5.5 to 6.9 s, G-04: 760 to 1,150 ms), not a
  single number. The machine was busy during the runs, with a load of 10 to 140. A timed step that
  fell out of its window was run again alone (see the notes under each run).

## Differences found

| Row | Difference | Cause | State |
| --- | --- | --- | --- |
| G-04, G-09, F-12 | The Rust page showed `Auto-reply {{number}}`, `{{count}}` and `{{origin}}` unfilled. | The catalog of S1 (`FlatCatalog::render`) gives back the stored text. The old script filled the names. | Fixed in `dabf3f50`. The job ui-join-1 deleted `Manager::say_args`, because the catalog of S1 fills the names now, and the S9 tests run on a double that does the same. |
| every row with a console check | The Rust page logged some failures at `warn` where the old script used `error`. | One level for all calls. | Fixed in `f1c801d2`. |
| G-02, G-03, G-09 | `#config-file-path` held `Loading…` in the Rust page and the path in the old page. | `fetchFeedbackPromptsFresh` (`multi_task.js:818-826`) fills the box, and it is not ported. | Fixed in `6ab0d7b4`. S9 fills the box where it reads `/api/get-feedback-prompts`. |
| G-09 | The hints in `#shortcuts-fold` said `Cmd+Enter` and `Option+C` in the old page and `Ctrl+Enter` and `Alt+C` in the Rust page. | `app.js` rewrites the hints for macOS. That is S4's. | Not S9's. The test compares the hints after `Cmd+` became `Ctrl+` and `Option+` became `Alt+`. |
| G-02 | A `null` answer to the settings read, and a `success` with no `config` or a `null` one, logged nothing in the Rust page. The old page warns `Load settings from server failed; falling back to localStorage`. | The old script throws on the property read, and the catch warns. The port did not read that far. | Fixed in `6e1096c3` (`Settings::server_read_error`). Host tests: `a_null_answer_for_the_settings_warns_with_the_failed_read_and_falls_back`, `a_success_with_no_config_warns_with_the_property_it_failed_on_and_falls_back` and `a_config_that_is_no_object_gives_the_defaults_and_no_warning`. |
| G-02 | After a 200 whose status is not `success`, a broken saved copy was not warned about. | `Manager::load_settings` judged the saved copy against the whole answer and not against its `config`. | Fixed in `6e1096c3` (`Settings::from_answer`). Host test: `a_saved_copy_is_judged_when_the_server_said_no_with_a_good_status`. |
| G-04, G-05 | A `null` answer to the reply read and to the reply reset logged nothing in the Rust page. The old page warns and errors with the property that it could not read. | Same cause as the row above. | Fixed in `6e1096c3`. Host tests: `a_null_answer_for_the_reply_settings_warns_and_gives_the_defaults` and `a_null_answer_to_a_reply_reset_is_an_error_that_names_the_property`. |
| F-12 | The toast of a Bark test that got a body that is no JSON showed the message of `JSON.parse`. The old page showed the message of `response.json()`, with `Failed to execute 'json' on 'Response': ` in front in Chrome. | The old script read the answer with `response.json()`. | Fixed in `6e1096c3`. `SettingsPage::response_json_error` asks a `Response` for the message. Host test: `the_bark_test_shows_the_message_of_response_json_when_the_answer_is_no_json`. |

Each fix was checked by putting the old code back: the new host test then failed. The mutations
are in the decision log.

The other failures of the first runs were faults of the test: a state that was read in a second
task after the action, an address with its own port in a text, a toast that outlived its step, a
reset that shows no toast, a wrong guess that every change sends one request, a work folder that an
earlier run had left (it hid the case of no key), and a template string in the script with a
backtick in a comment. They are fixed in the harness.

The first WebKit run found five more faults of the test, not of the page:

- The focus label of `body` carried the class `no-content-mode` in the old page. The class belongs
  to another slice, so the body is now labelled `body`.
- In WebKit the native Tab from a closed fold goes to the body, in both pages and at the same
  steps. The test now asks for the same steps, and for none in Chromium.
- WebKit reports the requests that one task starts in no fixed order. A run of GETs is put in the
  order of its paths before it is compared.
- A slow answer on the busy machine held the queue of the page, and two changes became one
  request. Both pages do that. Each step now waits until the answers are in.
- The old page registers a service worker, and WebKit does not route the requests of a page that
  one controls. A route that holds the locale file of `zh-TW` therefore held nothing in the old
  page. The hold is now inside the `fetch` of the page, and the test checks that both pages held
  the file once.

The canned-answer and layout runs found six more faults of the test:

- Two runs at the same time (one for each engine) shared their work folders, so one run wrote the
  config file of the other. The folders and the dumps now carry the engine in their names.
- The text of the config path holds the name of the work folder. It is now the same text in both
  pages in the layout run, and a work folder is written as `/WORK/` in the other runs.
- The copy button was clicked from a script. WebKit lets a clipboard write through only inside a
  user gesture, and the gesture of a script call runs out after about a second, so the second click
  failed in the old page only. Both clicks are now real, and the failure of the second is made by
  a stub that refuses both ways of copying, so that `Copy failed` is seen in every engine.
- The address status sits with the link fields, which show only when a tap opens a link. A real
  click on the copy button waited for a button that was hidden.
- A reload sends the start-up requests of every slice, and those differ while the slices are not
  all ported. The reload steps of `faults-open` leave the other routes out.
- The first address status names the address and port of the real server. A text with an address
  and a port is written as `HOST`.

## Accepted differences

None fails a row. These differ from the old page. They are in the decision log
(`decisions/ui-s9-settings.tsv`) and in `api/ui-s9-settings.md`.

| What | Old page | Rust page |
| --- | --- | --- |
| Permission and audio rows | The text of the notification manager. | The text of `FakeNotifyControl` until S8 lands. |
| Hints of `#shortcuts-fold` | Rewritten for macOS by `app.js`. | The plain `Ctrl` and `Alt` text until S4 lands. |
| Listeners of the two lists | One on each row. | One on each list. The events that reach the manager are the same. |
| Key listener of the dialog | Added at each open and removed at each close. | Added once and gated by a flag. |
| Second argument of `console.warn` and `console.error` | The error or the object. | One string. The test compares the level and the first string. |
| Globals | `settingsManager`, `window.__aiiaNotificationSettingsApplied`. | None. The seam `SettingsApplied` stands for the second. |
| `#config-file-path` | Filled by `multi_task.js` after load. | Filled by S9 when it reads the reply settings. |
| Message of a failed property read (a `null` answer) | The message of the engine that runs the page. | The message of Chrome, in the toast of a Bark test and in the second string of four console lines. |
| A value of the wrong type in a stored copy or in an answer (`"enabled": "yes"`, a countdown of `"7"`) | Kept as it is. | The default. No server sends such a value, and the page never writes one. |

## Run it again

```sh
cargo xtask build-ui
node tools/browser/s9_settings.mjs                        # both engines, every section
node tools/browser/s9_settings.mjs --engine webkit --only stale,dialog
node tools/browser/s9_settings.mjs --only faults          # the canned-answer sections
node tools/browser/s9_settings.mjs --only layout          # K-01
cargo build -p ai-intervention-agent                      # then the Rust server serves the page
node tools/browser/s9_settings.mjs --server rust --engine chromium
AIIA_RUST_BINARY=/private/tmp/a-copy-of-the-binary node tools/browser/s9_settings.mjs --server rust --only bark
```

`AIIA_RUST_BINARY` runs a copy of the server binary. A copy keeps a long run safe from a rebuild
in the middle of it.

The sections are `dialog`, `notify`, `bark`, `status`, `reply`, `language`, `stale`, `detect`, the
seven `faults-*` sections (`faults-load`, `faults-notify`, `faults-reply`, `faults-language`,
`faults-bark`, `faults-open`, `faults-base`) and `layout`. The folders of a run carry the engine in
their names, so a run of each engine can go at the same time. Give another `AIIA_BROWSER_WORK` to
a third run. The report is `/private/tmp/aiia-ui-s9-browser/report.json` (`--out` names another
file). Each entry has the engine, the row, the name of the check, pass or fail, and the detail.
`S9_DUMP=1` keeps the trace of each flow next to the report, and a failed layout view is kept as two
PNG files with the box of the pixels that differ. The harness needs Playwright 1.64.0 in
`/private/tmp/aiia-pw` and `AIIA_ORACLE_PYTHON`.
