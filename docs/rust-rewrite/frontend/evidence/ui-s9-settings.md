# Evidence: ui-s9-settings (slice S9)

Rows G-01 to G-05, G-09 to G-11, G-13, F-01, F-12 and A-11 of `parity-checklist.md`, checked in
Chromium and WebKit with `node tools/browser/s9_settings.mjs`.

The harness starts the Python oracle and the dev proxy of `tools/ui-dev/`. Each flow runs once on
the old page (oracle, old scripts) and once on the Rust page (proxy, WASM build `e7d95789f06e`).
Each run has its own server and an empty home, so both pages start from the same state. The flow
does the same steps on both and compares what the row names: the requests with their bodies, the
state of the panel, the saved copy in the browser, the lines of the config file and the console.
Playwright 1.64.0, headless, viewport 1280 by 900, language `en`.

Result: 302 checks, 151 in each engine. None fails.

## Rows

| Row | What was compared | Checks per engine | Chromium | WebKit |
| --- | --- | --- | --- | --- |
| G-01 | The gear opens the panel. At the same task the panel is shown and the other blocks are `inert`. The panel has `role="dialog"` and `aria-modal="true"`. The focus is on the close button 50 ms later. 70 Tab presses and 8 Shift+Tab presses visit the same elements in the same order. Shift+Tab on the first control goes to the last, and Tab on the last goes to the first. Escape closes, but not while an input method composes (`isComposing`, key code 229). A second click on the gear keeps it open. A click on the backdrop and the close button close it. The focus goes back to the opener, also when the opener is a text box. Escape with the dialog closed does nothing. In Chromium the focus never leaves the panel. | 23 | pass | pass |
| A-11 | With the dialog open a success toast stays 1.5 to 2.4 s, a warning toast the same, and an error toast 5.5 to 6.9 s. Both pages are inside the window and within 250 ms of each other. In Chromium the success toast stayed 1,761 ms in both, the warning toast 1,772 and 1,795 ms, and the error toast 5,981 and 6,002 ms. The texts of the toasts are compared in the steps of G-01 and F-12. | 4 | pass | pass |
| G-02 | 42 changes, one after the other, over every notification box: the seven switches, the volume, and every Bark box, with values that the page refuses or cuts (a Bark volume of -3, a sound that is not a name, a link that is not `http`, a time of 99999999999 seconds, 150 characters in a line). After each change: the requests, the saved copy in the browser, the box and the Bark boxes. Then a reload and a second look at the whole dialog. The body has 25 camelCase keys from `enabled` to `barkRetract`. The `config.toml` of both servers holds the same notification keys. | 51 | pass | pass |
| F-12 | With Bark off its fields are hidden. Ticking it shows them. The level `critical` shows the volume and another level hides it. The action `url` shows the link fields and `none` hides them. The eye button shows and hides the key. A test with no key says so and sends nothing. A test with a key sends one request to `/api/test-bark` and shows the answer as a toast. | 12 | pass | pass |
| G-03 | A reset sends the defaults, keeps the Bark address and key, and sends the notification settings once. After a reload the defaults are still there. | 4 | pass | pass |
| F-01 | The four status rows hold the same markup where the dialog owns the inputs. A second open keeps them. The permission and audio rows are compared by shape (see below). | 4 | pass | pass |
| G-04 | Countdown 90 is saved alone as `{"frontend_countdown":90}`. 5000 is clamped to 3600 in the box and the body. 0 turns the countdown off. A text that is no number goes back and saves nothing. The mode, the prompt and the suffix are saved once, and two boxes within 800 ms make one request. Rows of both lists: a new row saves nothing, rows are typed, added, moved up and down and removed, a preset row has three boxes, and the add button stops at 20 rows. 14 saves were timed in each page. They went out 802 to 1,092 ms after the last edit, inside the window of 760 to 1,150 ms. After a reload the settings come back from the server. The `config.toml` holds the same reply keys. | 25 | pass | pass |
| G-05 | The reply reset (its confirm box is accepted) sends one `POST /api/reset-feedback-config` and then the same requests as the old page, with the same toast and the same state of the boxes. | 2 | pass | pass |
| G-09 | The select goes to `zh-CN`, `zh-TW`, `auto`, `en` and `zh-CN`. After each switch the whole panel has the same text, `<html lang dir>` follows, and the page is not reloaded. A row of the followup list is written again in the new language. | 11 | pass | pass |
| G-10 | Each switch sends one `POST /api/update-language` with the chosen word. The server keeps the last one. A stale switch is ignored: the locale file of `zh-TW` is held while `en` is chosen. When it arrives late, no request for `zh-TW` goes out and the page stays in `en`. Both pages held the file once. | 8 | pass | pass |
| G-11 | `aiia:langchange` fires once per switch. | 1 | pass | pass |
| G-13 | The default page and the addresses `?lang=zh-CN`, `zh-TW`, `en`, `de` and `auto` give the same `lang`, `dir`, title, `AIIA_CONFIG_LANG` and first translated text. | 6 | pass | pass |

Each flow also compares the console. The warnings and errors of both pages are equal, and the Rust
page has none of its own. These checks are counted in the rows. The reply flow types a word into
the number box, and the browser warns about it in both pages, so that flow compares the two
consoles and does not ask for silence.

## What the rows do not prove

- G-06 is not run. The first half (no toast for a change of this page within 5 s) needs the
  `ConfigEcho` of S2, which is a no-op in the Rust page. S9's part is checked on the host: each of
  the four POSTs is preceded by `suppress(5000)`, and the order against the request is recorded
  (`a_change_is_saved_applied_and_sent_with_the_echo_suppressed_before_the_request`). The second
  half (a toast for a change from another client) is the `config_changed` consumer of S2.
- G-01 opens the dialog by the gear. The platform key plus `,` is S4 (`keyboard-shortcuts.js:232`).
- F-01 asks for the permission `default`, `granted` and `denied`. The rows for the permission and
  the audio come from the notification manager of S8, which is `FakeNotifyControl` in the Rust
  page. Only the shape of the two rows is compared: the number of icons and whether there is a
  text. F-02 (one permission request on the first click) is S8's and is not run.
- The system notification test, the custom sound (pick, save, play, clear) and the button that
  opens the config file in an editor call S8's `NotifyControl` and the host's editor. They are
  checked on the host with the doubles (`settings::tests`), not in the browser.
- G-07 and G-08 are S10's. G-12 and the loader of G-13 are S1's. G-13 here shows that the
  language word that the dialog and the address hand to S1 gives the same page.
- The null-answer text of the Bark test is the message of Chrome. It is checked on the host only.
- The timing rows use a window (A-11: 1.5 to 2.4 s and 5.5 to 6.9 s, G-04: 760 to 1,150 ms), not a
  single number. The machine was busy during the runs, with a load of 50 to 140.

## Differences found

| Row | Difference | Cause | State |
| --- | --- | --- | --- |
| G-04, G-09, F-12 | The Rust page showed `Auto-reply {{number}}`, `{{count}}` and `{{origin}}` unfilled. | The catalog of S1 (`FlatCatalog::render`) gives back the stored text. The old script filled the names. | Fixed in `dabf3f50`. `Manager::say_args` fills them. It can go when S1 wires `aiia-ui-core::i18n`. |
| every row with a console check | The Rust page logged some failures at `warn` where the old script used `error`. | One level for all calls. | Fixed in `f1c801d2`. |
| G-02, G-03, G-09 | `#config-file-path` held `Loading…` in the Rust page and the path in the old page. | `fetchFeedbackPromptsFresh` (`multi_task.js:818-826`) fills the box, and it is not ported. | Fixed in `6ab0d7b4`. S9 fills the box where it reads `/api/get-feedback-prompts`. |
| G-09 | The hints in `#shortcuts-fold` said `Cmd+Enter` and `Option+C` in the old page and `Ctrl+Enter` and `Alt+C` in the Rust page. | `app.js` rewrites the hints for macOS. That is S4's. | Not S9's. The test compares the hints after `Cmd+` became `Ctrl+` and `Option+` became `Alt+`. |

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

## Run it again

```sh
cargo xtask build-ui
node tools/browser/s9_settings.mjs                        # both engines, every section
node tools/browser/s9_settings.mjs --engine webkit --only stale,dialog
```

The sections are `dialog`, `notify`, `bark`, `status`, `reply`, `language`, `stale` and `detect`.
Run the two engines one after the other. They share the names of the work folders. The report is
`/private/tmp/aiia-ui-s9-browser/report.json` (`--out` names another file). Each entry has the
engine, the row, the name of the check, pass or fail, and the detail. `S9_DUMP=1` keeps the trace
of each flow next to the report. The harness needs Playwright 1.64.0 in `/private/tmp/aiia-pw` and
`AIIA_ORACLE_PYTHON`.
