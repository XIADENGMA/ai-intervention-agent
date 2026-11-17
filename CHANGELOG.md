# Changelog

All notable changes to this project are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

> Earlier history (versions ≤ 1.5.19) lives in the git log only.

## [Unreleased]

### Added

- **Bark pushes can carry the options the Bark app offers (R1095).** The Bark channel sent a title, a body, the
  device key, an icon when one was set and a click action. The level, the sound, the group and the history were the
  app's own defaults, and the notification showed the first 100 characters of the prompt. Ten new keys in
  `[notification]` change that: `bark_level` (`default`, `active`, `timeSensitive`, `passive`, `critical`),
  `bark_volume` (0 to 10, used only with `critical`), `bark_sound`, `bark_call` (ring for 30 seconds instead of once),
  `bark_group`, `bark_is_archive` (`default`, `always`, `never`), `bark_ttl` (seconds, one year at most),
  `bark_subtitle`, `bark_image` and `bark_markdown` (the whole prompt, which Bark renders, in place of the summary).
  Every key has a default that sends nothing, so a push stays byte for byte what it was until a key is set.
  `POST /api/update-notification-config` takes the keys in both spellings (`barkLevel` and `bark_level`) and
  `POST /api/test-bark` sends its test push with the options the request holds. The values go out the way the app
  reads them, which its source decides and its documentation does not: the app reads `level`, `volume`, `call` and
  `isArchive` as strings and ignores a JSON number for `volume` and a JSON boolean for `isArchive`, so `volume` is
  sent as `"7"`, `call` as `"1"` and `isArchive` as `"1"` or `"0"`. A `ttl` of 0 or less makes the app keep the push
  out of its history altogether, so 0 means that the parameter is left out. `volume` is sent only when the level that
  results is `critical`, after the event has had its say: an event can still set its own `group`, `level`, `sound`
  and `isArchive`, as before. APNs loses a push of more than 4096 bytes whole, and bark-server does not check the
  size, so `bark_markdown` is cut to what is left of a budget of 3500 bytes, counted the way bark-server writes the
  push: its JSON encoder (Go) writes `<`, `>` and `&` as six-byte escapes, and `group` is in the payload twice (the
  thread id and the field). A prompt with many `->`, `&&` or `List<str>` costs far more than its length. A prompt that
  does not fit is cut between two characters and ends with `…`, and when not even the summary fits in what is left (a
  long image address with a subtitle and a group made of `<`), no markdown is sent, because it would show less than
  the notification shows without it. A model of bark-server's push that the tests keep, run over eleven hostile
  prompts (plain words, HTML characters, arrows, generics, Chinese, emoji, newlines, quotes, line separators,
  paragraph separators, control characters) with the longest value of every other key, gives 3584 bytes at most, and
  the markdown is sent in all 22 cases. The MCP process hands over up to 4000 characters of the prompt only while
  `bark_markdown` is on: the event is written to the in-flight file, and a setting that is off does not leave 4000
  characters there. A value that cannot be used is handled where it comes from: in `config.toml` it falls back to the
  default, so that one typo does not void the section (R791); on the REST routes it is a 400 `invalid_value` that
  names the field, like the other text settings (R828), and the OpenAPI schemas list the values (the guard of R1092
  has four more enum rows for them). The two configuration pages have a table of the ten keys, and the new module
  `bark_options.py` is in the API reference. The guards of R378 (a documented parameter is read by its route) and
  R380 (a numeric setting has a validator) looked for the names as string literals in the source, which a route or a
  validator that goes through the registry does not contain; they now take the registry's names when the route or
  the validator refers to the registry, and the README test count is 19,700+. 654 tests in
  `tests/test_bark_options_r1095.py` (what each key accepts and gives back; what the provider sends for each key and
  what an event can still override; the size of the push against the model, with the budget measured a second time
  by the tests and the point where the markdown stops being sent checked to the byte; the model, the section, the
  file and the manager; both routes; the hand-over from the MCP process); 84 one-point mutants, all killed.
- **A Bark push is taken off the phone when its task is over (R1096).** The push for a task asks for an answer. Once
  the question was answered, timed out or cancelled, the push stayed on the lock screen and in the Bark history, and a
  tap opened a page with nothing to answer. A new key, `bark_retract` in `[notification]` (off by default; the eleventh
  key of the registry of R1095), makes the Bark channel delete it: a second push to the same server with the same `id`
  and `delete = "1"` is a silent background push that removes the notification and its entry in the history (read in
  `route_push.go` and `apns/apns.go` of bark-server). It needs Bark 1.5.2, bark-server 2.2.5 and "Background App
  Refresh" for Bark on the phone; an older server shows the delete as an empty message, and the settings say so. While
  the key is on, a push that belongs to a task (the event has a `task_id`; the push of the test button does not) carries
  `id = "aiia-"` plus 32 hex digits of the SHA-256 of the task id. The two sides compute it alone, so no state travels
  between the one who pushes and the one who retracts. The `id` is in the payload twice (the collapse id and an extra
  field) and counts in the 3500-byte budget of R1095, so a prompt of `<` that fills the budget still leaves room for it.
  A small ledger (`bark_retract.RetractionLedger`, pure state: 256 tasks with a push, 512 ended tasks for ten minutes)
  records which server may have received each push, so that the delete goes once to every one of them, also when the
  address or the key changed in the meantime, and to none when the push cannot have left (connection refused, no
  connection in time, an address httpx refuses). A 5xx answer counts as "may have reached", because a gateway that
  times out in front of bark-server usually did pass the push on; a 4xx does not. Four orders of events are handled: a
  task that ends before its push starts (a retry timer or a queued event no longer sends it), during its push (the
  thread that sent it sends the delete when the push returns, so the server never gets the delete first), with sends
  that overlap (counted, not flagged) and with a push that failed. The delete is exactly `device_key`, `id` and
  `delete`, takes the timeout of `bark_timeout` and never raises. The MCP server retracts where a task ends: the first
  statement of the `finally` of `wait_for_task_completion` (answered, timed out, cancelled, failed), the cancel branch
  of `interactive_feedback` for a cancel that comes before the wait (before any `await`, because anyio cancels every
  `await` of a cancelled handler again), and when the process exits while a task waits (stdin closed, SIGTERM, Ctrl-C)
  in `_close_inflight_tasks_sync`. The delete leaves from a daemon thread of its own. The notification pool would have
  been simpler, but the interpreter waits for the workers of a pool when it exits, and a Bark server that does not
  answer made a real stdio MCP process wait one whole `bark_timeout` to exit (5.2 s with a timeout of 5). The exit path
  waits for the retractions that are running for 1.5 seconds in all: its first version gave every run of the exit path
  a budget of its own (the hook of `cleanup_all`, then `atexit`) and took 3.2 s; the thread that was waited for once is
  not waited for again, and the same run takes 1.7 s now. It is best effort and the two configuration pages and the
  template say so: iOS may delay or drop a silent push, a process that is killed cannot send it, turning Bark off keeps
  the pushes that are already on the phone, and the pushes of `POST /api/notify-new-tasks` (no task id) are not
  retracted. `POST /api/update-notification-config` takes `bark_retract` and `barkRetract` and `POST /api/test-bark`
  takes and ignores them. 246 tests in `tests/test_bark_retract_r1096.py` (the id; the ledger in each order, its
  bounds and its lack of I/O; the provider with a recording session, which answers and errors count as "may have
  reached", the delete and its timeout, the id in the byte budget; the thread of the retraction, its registration
  and the wait that gives up; the manager; each way the wait of the MCP server can end, the cancel window, the exit
  path and its one budget; a real loopback Bark server; the setting in the template and the documentation); 148
  one-point mutants, all killed. Checked as well on a real stdio MCP server with a real Web UI process and a local
  Bark server: a task answered, cancelled, and left waiting while stdin closed, while SIGTERM came and while SIGINT
  came (the process then waits for its stdin, as it did before; the delete had left), and SIGKILL, which leaves the
  push as documented; and a Bark server that never answers the delete.
- **The settings page of the Web UI edits the options of a Bark push (R1097).** The eleven keys of R1095 and R1096
  could be set in `config.toml` and through the REST routes only; a person who wanted the push to ring in silent mode
  had to edit a file. The Bark section of the settings page has a fold named "Push options" now, above the test
  button, closed until it is opened, inside the part of the page that is hidden while Bark is off. It has three groups,
  each a `<fieldset>` with a legend: alert (level, volume, sound, call), content (subtitle, group, image, Markdown) and
  history (archive, lifetime, retraction). Every box has a label and a hint that the box is described by, the number
  boxes ask for a numeric keyboard, the text boxes switch off the browser's own help, and the volume box is shown only
  while the level is critical, the one level at which Bark reads a volume. One function reads each value, whether it
  comes from a box, from `/api/get-notification-config` or from the copy of the settings that the browser keeps, and it
  does what `bark_options.py` does: the page holds what the server would keep, and it never sends what the server
  would refuse. The second rule matters because the server answers `400 invalid_value` for the whole save when one
  field cannot be read, so one wrong box would have kept every other setting from being saved. A box shows what the
  server will keep at once: a number is cut to its range, a line has its white space folded and its control characters
  dropped and is cut to 100 characters, and the white space is that of Python's `split()` (JavaScript's `\s` differs
  at six code points: U+FEFF, U+001C to U+001F and U+0085). A sound name or an image address that Bark cannot use goes
  back to the value that is stored, and a short warning names the format (a letter or a digit first, 64 characters
  at most; `http://` or `https://`, no spaces, 2048 characters at most). An old server that has none of the keys, a
  server answer or a browser copy with values that cannot be read, and a value that is not a value at all all give
  valid settings. The test button sends the options as the boxes hold them, except the retraction, which belongs to no
  push, and the reset button gives every default back. The configuration pages say where the options are. 170 tests in
  `tests/test_bark_options_page_r1097.py`: each of the eleven readers of the page run in Node against 113 values
  (control characters, the white space that Python and JavaScript see differently, the edge of every limit, things
  that are not text or numbers) and compared with `bark_options.py`, the white space compared for every code point of
  the basic plane, the table of options, the constants, loading, saving, the test push, typing in each box, the
  volume row and the reset run through the real `settings-manager.js`, and the markup, the style, the three locales
  and the documentation read as the browser would; 153 one-point mutants, all killed. Checked as well in a real
  browser at a desktop width and a phone width, with a local Bark server that received the test push.
- **The settings panel of the VS Code extension edits the options of a Bark push (R1098).** R1097 gave the Web UI a
  fold for the eleven keys of R1095 and R1096, and the panel in the editor still had the five old Bark boxes. The Bark
  section of the panel has the same fold now, named "Push options": it sits above the test button, is closed until it
  is opened, and is hidden together with the other Bark fields while Bark is off. It has the same three groups
  (alert, content and history, each a `<fieldset>` with a legend), the same boxes, and the same labels, hints and
  warnings in all three languages as the page, word for word. The boxes ask for a numeric keyboard or switch off the
  browser's help where that fits, and the volume box is shown only at the critical level. The readers and the table
  of options are in `webview-helpers.js`, once: `webview-notify-core.js` reads what the server sent through them, and
  `webview-settings-ui.js` puts it in the boxes. They follow `bark_options.py`, as the page does, so the panel keeps
  what the server would keep and never sends what the server would refuse; the server answers `400 invalid_value`
  for a whole save when one field cannot be read, and the panel saves by itself half a second after a change, so one
  wrong box would have stopped every other setting from being saved. A number is cut to its range and a line is
  folded when the box is left or a choice is made, a sound name or an image address that Bark cannot use goes back to
  the value that is stored with a short warning that names the format, and while a refused text is still in its box
  the save sends the stored value in its place. The test button sends the options as the boxes hold them, except the
  retraction. The two configuration pages and both READMEs of the extension say where the options are. 193 tests in
  `tests/test_bark_options_panel_r1098.py`:
  the readers of the panel run in Node against the 113 values of R1097 and compared with `bark_options.py` and with
  the readers of the page, and the table, the constants, loading, saving, the test push, a change in each box, the
  volume row, the markup, the style, the three locales and the documents read as the webview would; 190 one-point
  mutants, all killed. Checked as well in a real browser with a stand-in for the webview (the real markup, style and
  scripts), against a real Web UI process and a local Bark server that received the test push, in a dark and a light
  theme and in English and Chinese.
- **The sentences of the loop change with the number of rounds nobody answered, and with the kind of task (R1099).**
  Two sentences of the feedback loop were one fixed string each. `resubmit_prompt` is what the AI reads when nobody
  answered (the person is away, the wait ran out, or the countdown of the page or the panel answered): it means
  "call the tool again", and in the fiftieth round the AI read the same words as in the first, which a model that has
  learned to skip them skips again. `prompt_suffix` is added to every real answer, a review round and a coding round
  alike. Three new keys in `[feedback]` change that, and with their defaults (an empty list, `"escalate"`, an empty
  list) every sentence is byte for byte what it was. `resubmit_followups` is a list of up to 20 sentences: round 1
  says `resubmit_prompt`, round k says `resubmit_followups[k-2]`; `resubmit_mode = "escalate"` keeps saying the last
  one, `"rotate"` goes back to the first after the last. The MCP process counts the rounds in a row that nobody
  answered. A round counts when the wait ran out, when the task was lost, and when the countdown of the page or the
  panel answered; any answer from a person starts the count over, and a failure neither counts nor clears. A
  countdown answer looks like any answer to the server, so the page and the panel mark it with `auto_resubmit=1` on
  the submit form, and the route keeps the mark only when the answer is that sentence alone, with no option and no
  image. It is a flag and never a comparison of text: a person who types the very words of `resubmit_prompt` is
  still a person. `prompt_suffix_presets` is a list of up to 20 tables `{ phase, label, suffix }`; the first one
  whose `phase` fits the `loop_phase` of the task and whose `label` fits its `header_label` gives the suffix of the
  answer, and when none fits the answer gets `prompt_suffix`. A condition ignores case and the white space around
  it, is cut at the limits the task side has (32 and 16 characters), and an entry with no condition fits every
  task; an empty `suffix` means no suffix for those tasks. The presets are a list of tables and not a table of
  tables because the settings file engine merges nested tables when it saves, so an entry the person deleted would
  come back; the template and both configuration pages show the inline-array form, because a file that has both
  `prompt_suffix_presets = []` and a `[[feedback.prompt_suffix_presets]]` block is a duplicate key. Bad values (a
  number, a text where a list belongs, a table without a string) are cut or dropped at every door: the file, the
  section model and the reader. 226 tests in `tests/test_prompt_switching_r1099.py` (the pickers, the normalisers,
  the matching, the section model, `FeedbackConfig`, the template and the examples of the docs, a round trip
  through `ConfigManager`, the reset, the three kinds of round, the answers that clear the count and the events that
  leave it, the route, and the two clients read as the browser and the webview run them); 134 one-point mutants, all
  killed. Checked as well on a real stdio MCP server with its real Web UI process: four rounds that nobody answered
  said `FIRST-PROMPT`, `FOLLOW-2`, `FOLLOW-3`, `FOLLOW-3` in `escalate` and `FIRST-PROMPT`, `FOLLOW-2`, `FOLLOW-3`,
  `FIRST-PROMPT` in `rotate`, an answer sent through the REST route started the count over; six tasks of different
  phase and label got the suffix their preset names; and in a real browser the countdown of the page answered four
  rounds in a row with the four sentences, a typed answer started the count over, and the two rounds after it said
  the first and the second sentence again.
- **The settings page of the Web UI edits the sentences of the loop (R1100).** R1099 added three keys to `[feedback]`
  (`resubmit_followups`, `resubmit_mode` and `prompt_suffix_presets`), and only a person who edited `config.toml`
  could use them. The feedback group of the settings page has two folds for them now, closed until they are opened,
  each with a badge on its title that counts the rows. "Follow-up sentences" has a select for what the rounds after
  the last sentence say (say the last sentence again, or start again from the resubmit prompt) and a list of
  sentences. "Suffix by kind of task" has a list of lines, each with a box for `phase`, one for `label` and one
  for `suffix`. A row has a title with its number and three buttons: up, down and remove. The label of a button says
  which row it moves, and a move button at the end of the list is marked `aria-disabled` and not `disabled`, so the
  focus does not leave the button when its row reaches the end. After a move the focus is on the same button, after a
  removal it is on the row that took the place (or on the add button when the list is empty), and a new row is empty,
  takes the focus and saves nothing until something is typed. A list stops at 20 rows and the add button goes off.
  The lists save themselves like the boxes around them, in the same request. The three keys travel through the three
  routes that carry the other feedback settings (`GET /api/get-feedback-prompts`, `POST /api/update-feedback-config`
  and `POST /api/reset-feedback-config`). A value the server cannot read (a list of sentences with a number in it, a
  mode that is neither `escalate` nor `rotate`, a line with a number where text belongs) answers `400 invalid_value`
  with the name of the key, as the Bark options do, and nothing of that request is saved. The page reads every value
  with a function that does what `prompt_switching.py` does (the white space is that of Python's `strip()`, which
  JavaScript's `\s` is not, and a limit counts code points, not UTF-16 units), so a box holds what the server would
  keep, and one box can never keep the other settings from being saved. In the file the lines are
  `[[feedback.prompt_suffix_presets]]` tables again, and an emptied list takes them away. 298 tests in
  `tests/test_prompt_switching_page_r1100.py`: the routes against a recording configuration manager and against a
  real `ConfigManager` round trip, the readers of the page run in Node against the same samples as
  `prompt_switching.py`, loading, drawing, typing, the buttons, the reset and a change of language run through the real
  `settings-manager.js`, and the markup, the style, the three locales and the documentation read as the browser
  would; 323 one-point mutants, all killed except one that no test can tell from the original (the select holds the
  mode that the save sends). Checked as well in a real browser (a desktop width and a phone width, a dark and a light
  theme, reduced motion, a hostile text, the focus after each button), and in a separate stdio MCP process that read
  what the page had written: after the hot reload of the file, four rounds that nobody answered said the first
  sentence, the two typed in the page and the first sentence again (`rotate`, chosen in the page), an answer from a
  person started the count over, and five tasks of different phase and tab name got the suffix of the line that fits
  them (11 checks).
- **The settings panel of the VS Code extension edits the sentences of the loop too (R1101).** R1100 gave the settings
  page of the Web UI two folds for the three keys that R1099 added to `[feedback]` (`resubmit_followups`,
  `resubmit_mode` and `prompt_suffix_presets`). The panel of the extension, the other screen that edits the feedback
  settings, still had the countdown, the resubmit prompt and the suffix only, so a person who works in the editor had
  to leave it for `config.toml` or the browser. The Feedback group of the panel has the same two folds now,
  "Follow-up sentences" and "Suffix by kind of task", closed until they are opened and each with a badge that counts
  the rows. The rows, the buttons and the 28 texts are those of the page, word for word in `en`, `zh-CN` and `zh-TW`
  (and in the pseudo-locale and `i18n-keys.d.ts`): a row has a title with its number and three buttons (up, down and
  remove) whose labels say which row they move, a move button at the end of the list is marked `aria-disabled` and not
  `disabled` so the focus stays on it, a new row is empty, takes the focus and saves nothing until something is
  typed, and a list stops at 20 rows. The readers that decide what a box holds (the white space of Python's
  `strip()`, limits that count code points, the two modes) and the table of the two lists are in
  `webview-helpers.js`, so the panel and the tests have one copy of them, and a test runs them in Node against the
  same samples as `prompt_switching.py` and as the page of the Web UI. Two things differ from the page, because the
  panel saves by itself, in one debounced request together with the boxes around it, and a refused value is a 400 for
  the whole request. The editor is closed until the server has answered once: the add buttons and the mode select are
  off, because a row added to a list that was never read would replace the server's list with that one row at the
  next save. And an answer that arrives after the person changed a list or the mode does not draw over the change,
  while an edit of some other box does not keep the lists from being drawn. Without `webview-helpers.js` (an older
  build) the folds are hidden and nothing is sent, and a list that is not in the page is never saved as "no rows".
  127 tests in `tests/test_prompt_switching_panel_r1101.py`: the three readers against `prompt_switching.py` and
  against the page, sample by sample and for every code point of the basic plane; loading, drawing, typing, the
  buttons, the dialog and a change of language run through the real `webview-settings-ui.js` in Node with a stand-in
  for the elements and for the server; and the markup, the style, the texts and the documents read as the webview
  would; 330 one-point mutants, all killed except one that no test can tell from the original (the select holds the
  mode that the save sends). Checked as well in a stand-in webview (the real markup, style and scripts of the panel
  against a real Web UI process with a `config.toml` of its own): a dark and a light theme, English and Chinese, a
  360 and a 420 pixel width, a hostile text, the keyboard on the row buttons, and the file read back as
  `[[feedback.prompt_suffix_presets]]` tables after the delayed write.

### Fixed

- The web app manifest (`icons/manifest.webmanifest`) names the right language for its own text. Its `lang` was
  `zh-CN`, but `name`, `short_name` and `description` are English, so the file told browsers and screen readers
  that its English text was Chinese. `lang` is `en` now, and a test keeps the two in step.
- The four rows under "Status information" in the settings panel no longer say "Detecting…" after
  a language switch. The page builds these rows by script (browser support, secure context,
  notification permission, audio state) but also marks them with `data-i18n` for the first paint,
  so the switch wrote the generic sentence back into them, and they stayed that way until the
  panel was opened again. The panel now builds the rows again in the new language when the
  language changes. Checked in a real browser with zh-CN, en and zh-TW. 1 test drives the real
  `i18n.js` and the real panel code.
- The page no longer makes the browser log "The AudioContext was not allowed to start" for a
  chime on a page that nobody has used yet. A browser keeps the audio locked until the first click,
  key press or touch, and it logs that warning for every `resume()` before then. The chime was
  given up after 0.3 s anyway, so the try only produced the warning. When
  `navigator.userActivation.hasBeenActive` is `false`, the page now gives the chime up at once,
  records `audio_locked` as before and keeps the unlock handlers for the first gesture. A page that
  has been used, and a browser without `userActivation`, take the old path. Checked in a real
  browser: a page with two tasks and no click logs no warning. 3 tests.
- A countdown that ends while nobody is at the page no longer sends the AI's own recommendation
  back as the user's answer (R924). An option the AI marks with `default: true` is pre-checked on
  the page and in the VS Code panel, and when the countdown ended the auto-submit sent every
  checked box, so an untouched recommendation reached the AI as a choice the user had made: with
  `{"label": "Run the tests", "default": true}` and the user away, the AI was told after four
  minutes that the user agreed. R715 had made it so on purpose: it read the TODO item "nothing
  typed, no option chosen: return the timeout prompt even if the AI has a recommendation" as a bug
  report and reversed v1.8.10, which sent only the options the user had touched. Now boxes that
  stand exactly as the AI recommended count as no choice: the task gets the configured
  `resubmit_prompt`, or only the typed text when something was typed. Any difference from the
  recommendation is the user's doing, and then every checked box is sent, recommended ones
  included, as before. Nothing new is remembered for this: the page marks each recommended
  checkbox (`data-recommended`) when it renders the options and the panel reads the task's
  `predefined_options_defaults`, so a re-render, a task switch or a restored selection keeps the
  comparison right. A manual Submit is unchanged. In a real Chromium against a Web UI with a 10 s
  countdown and the options `同意跑测试` (recommended) and `回滚变更`, leaving the page alone used to
  complete the task with `selected_options: ["同意跑测试"]` and no text; now it completes with the
  resubmit prompt and no options, ticking the second box sends both, and typed text alone is sent
  without options. A new module of 27 tests and the R715 module (22 tests, 6 of them with new
  expectations): 21 of the 49 fail on the old code, the other 28 are controls; 10 one-point
  mutants are all caught. The architecture guides, the MCP tool reference and the READMEs say
  what the countdown sends.
- The first question of a session reaches the browser page and the VS Code panel within
  seconds, also in a background tab (R926). The Web UI is started by the first
  `interactive_feedback` call and stops with the MCP server, so that question always arrived
  while the page and the panel could not reach the server, and four things let it go
  unannounced. While the server was down the service worker showed the offline page, which
  reloaded the page once the server answered, and the reloaded page took its first task list for
  what the user had already seen. In a background tab the offline page did not probe at all, the
  page gave up reconnecting its stream as soon as `document.hidden` was true (polling stops while
  hidden), and a page that started hidden opened no stream and installed no visibility handler,
  so a hidden tab heard of nothing until it was shown again, against the design of 1f1eadcc
  (keep the stream while hidden so that a background tab can show a desktop notification). The
  panel took its first list for the baseline too. And the reconnects backed off to 30 s (stream)
  and 60 s (offline page). Now the offline page probes every 5 s whether the tab is shown or not,
  and when the server answers it writes `aiia:offline-recovered-at` to `sessionStorage` before it
  reloads; the page reads and removes the mark with its first list and, when the mark is at most
  60 s old, announces the tasks of that list that are not completed (without the mark the first
  list stays silent, as before); that announcement waits for `app.js` to apply the user's
  notification settings (3 s at most), so a user who turned notifications or sound off is not
  overruled by the defaults. The stream reconnects while hidden too (the timer is set from the
  stream's `error` handler, which Chrome aligns to 1 s but does not throttle further, even in a
  tab hidden for long); a page that starts hidden, or comes back hidden from the back/forward
  cache, or sees the network return, opens its stream without polling, and starts polling once it
  is shown; a hidden page that joins a tab group as a follower reads the list once. An attempt
  that never reached the server now backs off to 5 s at most on the page and in the panel, while
  a stream that opened and then dropped keeps the 30 s cap of R821 (each such cycle costs a list
  read); the status turns "disconnected" once the back-off reaches 5 s, and its tooltip no longer
  promises "every 30s" ("retrying automatically"). The panel announces the open tasks of its
  first list when a poll failed before it, forgets that failure while it is hidden (the extension
  host announces then), and reads the notification settings before announcing when it never
  managed to read them (they were defaults with a banner switched on). The service worker's
  offline cache is now `aiia-offline-v3`, so an installed worker re-installs and caches the new
  offline page (it did so within 2.8 s of the first page load in the run below). In a real
  Chromium against an isolated Web UI, with the tab's documents reporting hidden: a tab on the
  offline page used to stay there for 40 s after the first question had started the server, with
  no notification; now it reloads 5.4 s after the question and shows the desktop notification
  with the question's words at 5.6 s. A loaded page in the background that saw the server restart
  used to hear nothing for 40 s; now its notification comes 1.0 s after the question. A new
  module of 37 tests and updated R821, offline-page, PWA, status-indicator, online-recovery,
  back/forward-cache and service-worker tests: 38 of them fail on the old code, and 30 one-point
  mutants are all caught. The architecture guides describe how the first question is found.
- The VS Code extension host announces the first question after the Web UI starts, reads the task
  list as soon as its event stream opens, and finds a restarted Web UI within about 5 s (R925).
  The host's status poll took its first successful task list for a baseline, so when the Web UI
  had been started by the first question, that question was absorbed without a notification.
  Opening the event stream only synced the language, and the stream carries only what happens
  after it opened (a restarted server numbers its events from 1 again, so the `last_event_id` the
  host remembers replays nothing): a task created before the stream opened waited for the next
  scheduled poll, 60 s away while the stream is up. And reconnects backed off to 30 s. Now a
  status poll or a stream request that gets no answer at all before the first list marks an
  outage, and that list then counts its open tasks as new (the panel in view still keeps the host
  quiet, the notification centre still dedupes, a Web UI that answered with an error status was
  not down, and a `serverUrl` change starts over); an accepted stream asks for one poll at once,
  joined to a poll already running so that polls stay single-flight; a successful poll no longer
  reopens the stream while a reconnect is scheduled, so the back-off holds for a server that
  accepts the stream and ends it; and an attempt that got no response is retried within 5 s,
  while a stream that was accepted and dropped keeps the 30 s cap (each such cycle costs a poll).
  Drafted by a subagent in its own worktree and finished here. 15 tests run in a real VS Code
  extension host against a fake Web UI on a free port (13 of them fail on the old host): among
  them, a question asked while the Web UI was down is announced once it answers, the host is back
  within 6 s of a Web UI that returns after a longer outage, and a stream accepted and ended at
  once is retried after 1, 2, 4 and 8 s with at most one poll per opening and never two polls at
  once. A source module of 13 tests pins what they rely on; the R718 back-off test follows the
  two caps.
- In a VS Code or Cursor window where the AI Intervention Agent panel was never opened, the
  plugin notifies new questions again (R927). The extension host leaves notifications to the panel
  while the panel is in view (8da85e7a, so that the two do not both notify), and it learns whether
  the panel is in view only from the panel, which reports when it is resolved, shown, hidden or
  disposed; `isViewVisible` started as `true`. A panel that was never opened (another view in the
  side bar, the side bar closed, the chat in front) never reported anything, so the host took it
  for visible and stayed quiet, and there was no panel to notify either: no notification at all.
  `isViewVisible` now starts as `false`, and only the panel's reports change it. The test window of
  the extension-host suite never opens the panel either, so the extension activated there now
  notifies for real: `.vscode-test.mjs` now points its `serverUrl` at a port that refuses (it used
  to poll whatever Web UI runs on the machine at the default `http://localhost:8080`, the one the
  developer is using), and the fake Web UI of the R925 suite switches notifications off. A new
  extension-host test (a panel never opened: the first question after an outage and a later one
  are both announced, nothing is skipped as "panel in view") fails on the old host; the "panel in
  view" test now shows the panel first. A source module of 7 tests pins the default, the only
  writer, the gate, the panel's reports and the isolation of the test window.
- A box ticked while the page or the VS Code panel is switching tasks stays with the task it
  belongs to (R928). Both make the next task the active one first and fetch its details after, and
  until they arrive the boxes on screen are still the previous task's: one `loadTaskDetails` round
  trip on the page, an activation request and a refresh in the panel. A tick in that moment was
  saved for the next task: the page's realtime autosave and the panel's change listener filed
  whatever was on screen under `activeTaskId`, and the panel's `saveLocalStateForTask` did the same
  when a second switch came before the first one's config. The next task's options were then
  rendered with that tick, and since R924 a selection that differs from the recommendation is an
  answer, so its countdown sent an option the user had never chosen. The page's
  `saveComposerState` already saved the boxes only for the task they were rendered for; the
  realtime autosave now follows the same rule (`data-rendered-task-id`), and the panel files ticks
  under `currentConfig.task_id`, the task whose config it rendered last, and only when that task
  has options. In a real Chromium with task A (`a0`, `a1`) and task B (`b0` recommended, `b1`),
  switching to B and ticking `a1` before B's details arrived used to show B with `b1` ticked and
  complete it with `selected_options: ["b1"]`; now B shows its recommendation and completes with
  the resubmit prompt, and the tick stays with A. A new module of 11 tests: 10 fail on the old
  code, 1 is a control; 6 one-point mutants are all caught. The R616 and R452 autosave tests now
  mark their options as rendered for the task they save.
- The page shows the options of the task you switch to, and a task whose countdown ran out while
  another task was on screen is answered with what was ticked on it (R929). The task list
  (`GET /api/tasks`) carries a 100-character preview of the prompt and no options, yet two places
  looked for options in it, so neither ever worked. `switchTask` updated the page from the list at
  once and only managed the prompt: until the next task's details arrived, the previous task's
  boxes stood under its prompt, where a tick or a Submit counted for the next task. A switch made
  by the server (the active task answered, the next one moves up) had the same window. And a task
  the page submits while it is not the one on screen was meant to compare the ticks saved for it
  with its recommendation (R715) but never found its options, so the tick was lost and the task got
  the resubmit prompt. The page does not submit a task whose countdown ends while another task is
  on screen; it submits it when its turn comes, and when the server moves on to it after the task on
  screen is answered, that happens before the page has switched to it. Now the page remembers each
  task's options and recommendations whenever its details arrive, also when the user has moved on
  by then, and forgets them with the task's other local state. Right after the active task
  changes, the options area shows the remembered options with the task's saved ticks, or nothing
  until its details come, and is left alone when it already shows this task; the first task after
  loading keeps the options `loadConfig` drew for it, and a failure while drawing them is logged
  without stopping the switch. A task submitted while it is not on screen compares its saved ticks
  with the remembered recommendation; a task never looked at has nothing ticked and still sends no
  answer. In a real Chromium with task A (`a0`, `a1`) and task B (`b0` recommended, `b1`): ticking
  `a1` and switching to B used to leave A's boxes on screen under B, and switching back to A showed
  B's boxes; now B shows nothing until its details arrive and A comes back at once with `a1`
  ticked. With A's countdown run out while B was on screen and B then answered, the server moved
  on to A and the page answered it with the resubmit prompt (the tick lost); now with
  `selected_options: ["a1"]`. (This entry first said that the countdown sends the ticks when it
  ends in the background. It does not: the run that seemed to show it had A switched back by a task
  list in flight, the race fixed in R931. Corrected in R936.) A new module of 15 tests: 11 fail on the old code, 4 are controls (the
  active tab clicked again, the first task after loading, an untouched or never-seen task in the
  background, a failure while drawing the options); 10 one-point mutants are all caught. Tests in
  the R715, R689 and R574 modules that put options into list entries now give their tasks the
  shape of the real list and remember the options through the page's own function; the fake
  options container of the R452 and R612 switch tests gets a class list.
- A task created with `POST /api/tasks` gets its options cleaned exactly as `interactive_feedback`
  cleans them (R930). CR#10 F-3 requires the two entry points to turn the same options into the
  same task, but its test only ran the MCP side, and the HTTP side was separate code that differed
  twice. It dropped blank labels while it cut or padded the recommendations by their old positions,
  so every recommendation after a blank label moved one option up: `[" ", "Run the tests", "Roll
  back"]` with `[true, false, true]` was stored as `["Run the tests", "Roll back"]` with `[true,
  false]`, recommending the wrong option. And it kept a label longer than 10 000 characters whole,
  where the MCP side cuts it there and adds `...`: ticked, such a label was thrown away by
  `/api/submit` as longer than anything the server stores (the R858 case), and the task was
  answered without it. MCP callers were not affected (their options arrive cleaned). Now both
  paths use `clean_predefined_options`: a blank label goes together with its recommendation, an
  overlong label is cut with the mark, and everything else is as before (labels trimmed,
  recommendations as booleans, `true`/`"yes"`/`1` and the other spellings, a missing one read as
  false, no recommendations stored when none were sent, a non-string option still refused with
  `400`). The route's API description says so instead of "the same length is required", which it
  never enforced. A new module of 15 tests posts real requests and compares the stored task with
  the MCP side: 8 fail on the old code, 7 are controls; 5 one-point mutants are all caught.
- A task you click on the page stays the active one; a task list that was already on its way no
  longer takes the switch back (R931). `switchTask` makes the clicked task active at once and tells
  the server with `POST /activate`; for 200 ms (`isManualSwitching`) the page reads no task list,
  so that a list from before the activation cannot undo the switch. The lock only stopped reads
  that started during those 200 ms. A list asked for just before the click (every stream event
  asks for one, and loading the page asks twice) came back after it, still naming the previous
  task, and the page made that task active again; the new task's details then arrived for a task
  that was no longer active and were dropped. The event the server sends for the activation was
  refused during the lock and never read again, so the page stayed on the previous task, with the
  new task's prompt, until the next event or the 30 s safety poll. And the lock ended after 200 ms
  however long the activation took: on a slow network a list read after that still named the
  previous task. Now every switch is counted and a list that comes back after a switch, or while a
  switch is in progress, is not applied: it is read again once the switch has settled (as a stream
  read when it came from the stream, so a page in the background reads it too), or at once when the
  switch settled while it was on its way. A switch settles when the server has answered its
  activation (accepted or refused) and 200 ms have passed, only the latest switch can settle the
  lock, and after 15 s it opens whatever happened (the activation request gives up after 10 s), so
  something that throws during a switch can no longer leave the page without task lists for good.
  In a real Chromium, with the activation slowed to 400 ms and a list asked for in the same moment
  as the click: the old page was back on the previous task 250 ms later (its tab and options, under
  the clicked task's prompt) and returned to the clicked task only after the activation's event;
  the new page stays on the clicked task throughout. A new module of 13 tests: 9 fail on the old
  code, 4 are controls; 9 one-point mutants are all caught.
- The same in the VS Code panel: a task you click there stays the active one (R932). The panel's
  polls take the server's word for the active task (`pollAllData` sets the task the list marks
  `active`, `pollConfig` sets and draws the task of `/api/config`), so until the server had handled
  the activation, any poll (one asked for before the click, or one that came along) took the
  switch back and drew the previous task again. The refresh the panel asks for once the
  activation succeeds was skipped when that poll had not finished yet (`pollingInFlight`), and then
  the panel stayed on the previous task until the next poll, 30 s while the stream is connected.
  And when two switches came quickly, the first one's failed activation took the active task back
  to the one before it, undoing the second switch. Now the panel counts its switches and remembers
  the one whose activation the server has not answered yet: a poll that started before a switch,
  or runs while one is unanswered, keeps the panel's choice (tabs and the task list are still
  updated) and does not draw the configuration it got, and asks for a fresh poll once the switch
  is answered (while it is unanswered, the switch asks itself when the answer comes). A failed
  activation goes back to the previous task only when no later switch has been made, and asks for
  a fresh poll too. Verified by running the panel's real `pollAllData`, `pollConfig` and
  `switchToTask` with a fake `fetch` and clock (no browser harness exists for the panel): a new
  module of 12 tests, 11 fail on the old panel and 1 is a control (with nothing pending, the panel
  still follows the server, also to a task another client activated); 10 one-point mutants are
  all caught. The two R452 poll harnesses declare the panel's new switch state.
- A page the offline page reloads no longer announces again the tasks it showed before the outage
  (R933). Since R926 the reloaded page takes the open tasks of its first list for new ones, but a
  reload drops everything the page knew: after a network blip the server had not restarted and
  every task was announced again, and a restarted Web UI brings back the tasks it had (R825),
  which the user had already seen. The extension host does not do this (it remembers the tasks it
  knew, R925), nor does the panel once it has had a list. Now the page writes the ids of every
  task list it shows to `sessionStorage` (`aiia:seen-task-ids`, kept by the tab across the
  reload), and the first list of a recovered page announces only the open tasks that are not in
  it. Without that record (a new tab, storage that cannot be read, a damaged value) every open
  task is announced as before, and without the recovery mark the record changes nothing. In a real
  Chromium, a tab that showed tasks A and B lost the server, showed the offline page, and came back
  after a restart that restored A and B and added C: the old page notified "3 new requests", the
  new one notified C alone, with C's words. A new module of 10 tests: 5 fail on the old code, 5
  are controls; 5 one-point mutants are all caught. The architecture guides say so.
- The VS Code panel counts a first task list that does not answer in time as the server being down,
  as the extension host does (R934). Since R926 a panel that failed to reach the server before its
  first list announces the open tasks of that list, but only a refused connection counted: a read
  that timed out was aborted by the poll's own timer and left as if nothing had happened, while the
  host takes a list that did not answer in time for an outage (R925). Now an abort while the poll
  is still the current one (its own timeout: a newer poll or `stopPolling` would have moved the run
  on) marks the outage when no list has been read yet; a superseded poll and a timeout after the
  list was read do not. Running the panel's real `pollAllData` with a fake `fetch` that honours
  the abort signal: a new module of 5 tests, 2 fail on the old panel, 3 are controls (a poll cut
  short by `stopPolling`, a configuration timeout after the list, a refused connection); 3
  one-point mutants are all caught.
- A question nobody answered in time and a task the queue refuses are no longer logged as errors
  (R935, user decision). The MCP server logged `ERROR 任务超时` whenever the wait ended without an
  answer, which is what happens every time the user steps away (the agent gets the resubmit prompt
  and asks again), and MCP clients show a server's errors as failures (Cursor's MCP output in red).
  The Web UI logged `ERROR 添加任务失败` for the `409` of `POST /api/tasks` (queue full or task id
  taken), a conflict for the caller that `task_queue` already logs as a warning with the reason.
  Now the timeout is logged at INFO ("no answer within the wait, returning the resubmit prompt")
  and the refusal at WARNING; real failures (the Web UI cannot be reached, bad parameters, a
  failed start) stay errors. A new module of 2 tests replaces each module's logger and checks the
  level it is called at; both fail on the old code with the old ERROR lines.
- The countdown sends the images the user attached, and only those of the task it answers (R936;
  images alone counting as an answer is a user decision). Images alone used to be no answer: with
  nothing typed and the boxes as recommended, the countdown sent the resubmit prompt and the images
  went along with it. And the page's `submitTaskFeedback` always attached the composer's images,
  whatever task it submitted. The page submits a task that is not on screen when the server moves
  on to a task whose countdown ran out while another one was on screen (it answers it before it has
  switched to it) or when another client makes such a task the active one; that answer carried the
  composer's images (the task on screen's, or none) and never the task's own saved ones. The R928
  page happened to catch the right image there (it waited for the resubmit prompt, and by then had
  switched to the task and restored its composer); since R929 that answer goes out at once and the
  image was lost. Now the page takes the images of the task being answered (the composer's for the
  task on screen, the saved ones for another), `submitTaskFeedback` sends only the images it is
  given, and typed text, ticks that differ from the recommendation and images each make an answer;
  images alone go out with an empty text, and the resubmit prompt never carries images. The VS Code
  panel (which answers only the task on screen) also counts the images that would really go out (a
  data URL that decodes) as an answer. In a real Chromium: task A (tick `a1`, a 40×40 image) ran out
  while B (a 90×60 image) was on screen, then B was answered and the server moved on to A. The R928
  page sent A the resubmit prompt with A's image and without the tick, the R935 page `["a1"]` without
  the image, the new page `["a1"]` with A's image; B got its own image every time. A new module of 12
  tests: 9 fail on the old code (through the real submit, a task not on screen got the resubmit
  prompt with the composer's image), 3 are controls; 6 one-point mutants are all caught. The R575
  submit test passes its images in, the R715 panel harness extracts the image counter and the R809
  one stubs it. The architecture guides, the MCP tool reference and the READMEs say that images
  count. This round also corrects the R929 entry above, which had the countdown send a task's
  ticks the moment it ends in the background.
- The tool description tells the agent what a countdown that runs out returns (R937, user
  decision). It said that the call blocks until the user submits, the countdown ends or the
  backend wait runs out, and nothing about what comes back when the countdown ends: an agent could
  not know that the options it marks `default: true` are not returned as the user's choice when
  nobody changed them (R924), or that the resubmit prompt means "ask again". The Behavior list of
  the description now says that what the user left (typed text, attached images, ticks that differ
  from the recommendation) is the answer, that an unchanged recommendation is not their choice and
  that otherwise the configured resubmit prompt comes back, meaning: call the tool again; the
  `predefined_options` text says it where it explains `default: true`. The API reference is
  regenerated. A new module of 2 tests reads the definition as a client receives it; both fail on
  the old description, and the R873 rules (English, no tracking ids, no source files) still hold.
- A wait whose cancellation gets lost in the HTTP client still ends (R939). The real-process test
  of R905 (Ctrl-C during the wait) failed once in a full CI run with "the child did not exit". A
  stress run under load reproduced it (1 child in 400): the call sat in the clean-up of
  `wait_for_task_completion`, waiting for its poll task to end, and the poll task, cancelled, was
  already asleep in its next round; the close of the task was never sent. When a cancellation
  meets the request's own timeout, httpx (through anyio) raises `ReadTimeout` instead of
  `CancelledError` (anyio 4.14.2, httpx 0.28.1, httpcore 1.0.9, Python 3.11: with the timeout set
  to the server's latency, 6 of 600 cancellations came back as `ReadTimeout`). `_fetch_result`
  takes that for a failed request, and the poll loop, which ended only on a cancellation, went on.
  A wait cancelled once (Ctrl-C through `asyncio.run`) then never ended: the process did not exit
  and the task stayed open; a wait that ran out did not return. The MCP runner's anyio
  cancellation is repeated at every await and also reaches the poll through `await poll_task`, so
  a call the client cancels was not affected. Now the clean-up sets a `stopping` event and wakes a
  sleeping poll before it cancels the two background tasks, and the poll checks the event after
  every request and after reviving the Web UI (the event stream after every line). A new module
  of 3 tests uses a client whose first poll, when cancelled, raises `ReadTimeout`: the cancelled
  wait and the wait that runs out fail on the old code (the first kept polling and never ended,
  the second never returned), and the anyio cancellation is a control. The stress run (800
  children, SIGINT right after the task was created, 24 at a time next to 10 busy processes) had
  no hang.
- A task whose countdown ends while another task is on screen is answered right away (R938, user
  decision). The page only logged "deferring auto-submit" for it and answered it once it was back
  on screen (the reviewer switching to it, or the server moving on to it after the task on screen
  was answered), so a reviewer who stayed on another task kept the agent waiting until the backend
  wait ran out. The VS Code panel answered only the task on screen: a tab countdown that ended just
  removed its timer. Now both answer such a task with what was saved for it: its text, its ticks
  when they differ from the recommendation and its images; with nothing saved, the resubmit
  prompt. On the page `tickTaskCountdown` always calls `autoSubmitTask` (a reviewer who is typing
  still holds the task on screen), and `submitTaskFeedback` answering a task in the background
  requests no focus, does not switch to the next task and only logs a refusal or a failed request:
  nobody is looking at that task. The panel remembers the options and recommendations of every
  task it shows (`rememberTaskOptionSet`, kept with the saved ticks across a reload); when a tab
  countdown ends, `autoSubmitBackgroundTask` posts the task's saved content to
  `/api/tasks/<id>/submit` without touching the composer, the Submit button or the main countdown,
  never falls back to `/api/submit` (that would answer the task on screen), only logs a refusal
  and tries again at most every 30 s (the next task list restarts the tab countdown). The tool
  reference and the architecture guides say it. In a real Chromium: task A (typed text, tick `a1`,
  a 40×40 image) ran out while B (a draft and a 90×60 image) was on screen; the old page still had
  A pending 8 s later, the new page had answered it at zero with `A typed`, `["a1"]` and A's image,
  stayed on B with B's draft and image, and logged no warning or error. A new module of 19 tests:
  15 fail on the old code (the panel ones because the old panel has no background answer), the
  other 4 are 3 controls (the task on screen is still answered, an answer on screen still moves
  on, a refusal on screen is still shown) and the guide check; 16 one-point mutants are all
  caught. Six panel harnesses (R452 twice, R498, R537, R541, R901) declare the new state or stub
  the new hook; R498 and R541 now also check that an ended tab countdown answers its task, and the
  R452 prune test that the option set of a task that left goes with its other caches.
- The panel's countdown answer no longer borrows the images of a task that came on screen while
  the resubmit prompt was on its way (R940). With nothing left on the task, `autoSubmit` first
  awaits `fetchFeedbackPrompts()` and then calls `submitWithData`, which attaches the composer's
  images and stops the main countdown. A reviewer who switched to B during that request had B's
  image sent with A's resubmit prompt, and B's countdown stopped until the next configuration poll
  started it again. The page has no such gap since R936: its resubmit prompt goes out without
  images, and `submitTaskFeedback` decides at that moment whether the task is still on screen. Now,
  when the task whose countdown ended has left the screen by the time the prompt arrives, the panel
  answers it with `autoSubmitBackgroundTask` (R938) from what was saved for it and leaves the
  composer, the Submit button and B's countdown alone. A new module of 2 tests runs the real
  `autoSubmit` with a prompt request during which the reviewer switches to B: on the old panel A's
  resubmit prompt carried `for-B.png`; the other test is the control without a switch. 3 one-point
  mutants are all caught.
- A Submit on the page no longer unticks the settings toggles (R941). After a successful submit
  `submitFeedback` clears the form: the text, the images and the ticks. It took the ticks from
  `document.querySelectorAll('input[type="checkbox"]')`, every checkbox of the page, and the
  toggles of the settings panel (notifications, browser notifications, asking for permission,
  sound, mute, mobile layout, vibration, Bark) are checkboxes as well. In a real Chromium the
  toggles read `11110110` before a submit and `00000000` after it; the settings panel then opened
  with everything off until the settings came back and `updateUI` set them right, and stayed wrong
  when another setting was changed while they loaded (`_refreshSettingsForOpen` returns false). The
  saved settings did not change (each toggle saves itself on its own change event); what the panel
  showed did. Now the clean-up reads the boxes of the options container, the one the ticks were
  collected from. The same check on the new page: `11110110` before and after the submit. A new
  module of 2 tests runs the real `submitFeedback` on a page that has both kinds of checkboxes: the
  first fails on the old code, the other is the control for a task that left the screen during the
  submit. The R578 harness now hands its NodeList-like object to the options container.
- On the page, the answer of a task in the background that did not go through is tried again
  (R942). R938 answers such a task when its countdown ends; the ended countdown keeps its entry
  without a timer. When that answer was refused (a 5xx) or never reached the server (the service
  restarting), the task stayed in the list, but `updateTasksList` looked again only at tasks
  without an entry and at an ended countdown of the server's active task, so the task waited until
  it became the active one, the reviewer switched to it, or the backend wait ran out. The panel
  rebuilds its tab countdowns with the next task list and tries again after 30 s. Now every ended
  countdown is looked at again with each task list: when the server says no time is left, the task
  is answered again (`autoSubmitTask` keeps attempts 30 s apart); when another client extended it,
  the countdown starts again. A countdown that is frozen or switched off
  (`auto_resubmit_timeout <= 0`) is still left alone. In a real Chromium, with the first submit of A
  answered 503: the old page still had A pending after the retry interval and the next task list,
  the new page answered it then with its saved text and stayed on B. A new module of 5 tests: 2
  fail on the old code (the retry, the restart after an extension), 1 guards the retry interval and
  2 are controls (a frozen countdown, the task on screen); 2 one-point mutants are both caught.
- One press sends one answer, and a held key no longer sends the draft of the next task (R943).
  On the page Cmd/Ctrl+Enter calls `submitFeedback()` directly (`handleGlobalKeydown`), whatever
  the state of the Submit button, which is disabled while an answer is on its way so that a second
  click does nothing. In a real Chromium two presses 50 ms apart sent the same task twice, 200 and
  then 409, and the page said "反馈已提交" and right after it "这个任务已经被回答过了，这次的答案没有发送".
  A held key also repeats (`event.repeat`): once the answer has gone out, the button is free again
  and the page has moved to the next task and focused its textarea (R692), so the repeats sent the
  draft saved for that task. The registered shortcut of `keyboard-shortcuts.js`, the Enter mode of
  `feedback_submit_mode.js` and the panel's Cmd/Ctrl+Enter did the same. Now `submitFeedback`
  returns at once while the Submit button is disabled, and the four submit keys ignore repeats (the
  Enter mode still prevents the default, so no newline goes in). The same check on the new page:
  one submit, one "反馈已提交". A new module of 6 tests: 5 fail on the old code (the second press
  while an answer is on its way, a held key in each of the four places), 1 is the control.
- With an image attached, the Delete key in a text field deletes text again (R944). The page's
  `handleGlobalKeydown` listens on the whole document, and for `Delete` with images attached it
  called `preventDefault()` and `clearAllImages()` wherever the focus was. Delete is the key that
  removes the character after the caret (Delete on Windows and Linux, fn+Delete on macOS): in the
  feedback text it deleted nothing and threw every attached image away, and so it did in the
  fields of the settings panel. The key is not in the shortcut help, which speaks of shortcuts
  pressed outside a field. In a real Chromium, with `abc` typed, the caret after the `a` and one
  image attached, Delete left `abc` and no image; on the new page it leaves `ac` and the image.
  Now the key is left to the focused field when that is an input, a textarea, a select or editable
  content (`isEditableTarget`); with the focus elsewhere it still clears the images. A new module
  of 2 tests runs the real `handleGlobalKeydown`: the field case fails on the old code, the other
  is the control.
- An image that is still being compressed when the reviewer switches tasks goes out compressed
  (R945). `addImageToList` lists the image first and then awaits `compressImage(file)`; when the
  item is no longer listed by then (`isImageItemActive`), it returns. A task switch, though, parks
  the composer as copies (`saveComposerState` into `taskImages`) and a switch back restores copies
  of those, so the item being compressed is no longer the listed one: the compressed file was
  dropped and the copies kept the original without a preview URL. In a real Chromium, with a
  6.4 MB image attached to A and a switch to B (and back) before its compression was over, A's
  image was still 6595 KB without a preview, and the server received 6595 KB; the compression
  keeps an image to 2 MB, and model APIs limit the size of an image. Now, when the compression is
  over, every copy with the image's id (in `selectedImages` and in each task's `taskImages`) takes
  the compressed file and a preview URL, and the one on screen is rendered again; when it fails,
  those copies are removed and the failure is shown; an image the reviewer removed meanwhile
  leaves nothing and no message. The same steps on the new page: 637 KB with a preview, also after
  a quick switch back. A new module of 4 tests runs the real `addImageToList`: 3 fail on the old
  code, 1 is the control; 4 one-point mutants are all caught.
- The countdown field of the page's settings shows what the server keeps (R946).
  `/api/update-feedback-config` keeps 0 (the countdown switched off) and clamps any other value to
  `[AUTO_RESUBMIT_TIMEOUT_MIN, AUTO_RESUBMIT_TIMEOUT_MAX]` (10–3600 s), and its answer does not
  carry the value it kept. `settings-manager.js` saved only `0 <= val <= 3600`, as typed: with 5
  typed the server kept 10 and the countdown ran 10 s while the field kept saying 5 until the
  settings were read again; 99999, -5 or no number saved nothing and the field went on showing it.
  The settings of the VS Code panel (R900) already normalise the value by the server's rule before
  they show and save it. Now the page does the same (`_normalizeFeedbackCountdown`): 0 stays 0, any
  other number is rounded and clamped to 10–3600, the field shows the value saved, and no number
  brings the last value back without saving. A negative value becomes 10, as on the server; the
  configuration guide and the MCP tool reference say that any non-positive value switches the
  countdown off, which neither the server nor the panel does (left for a decision). In a real
  Chromium, 5 typed: the old page showed 5 with 10 kept, the new page shows 10. A new module of 4
  tests runs the real change handler of `initEventListeners`: 3 fail on the old code (out of range,
  no number, the bounds against the server constants), 1 is the control; the range parity test now
  reads `FEEDBACK_COUNTDOWN_MAX`.
- An answer sent while an attached image is still being compressed waits for the compression
  (R947). `addImageToList` lists the image and then compresses it; the manual `submitFeedback` and
  the countdown's `submitTaskFeedback` took each image's `file` as it was, the original while the
  compression ran. In a real Chromium, a 6.4 MB image attached and the answer submitted at once
  sent 6595 KB, where the compression keeps an image to 2 MB (model APIs limit the size of an
  image); a full-screen Retina screenshot is often 5–10 MB and takes a second or two to compress.
  The VS Code panel lists an image only once it has been processed. Now an image being compressed
  keeps its compression (`processing`, also on the copies a task switch makes), and
  `waitForImageProcessing` waits for those (at most 10 s) and then takes each image by id as it is
  (R945 hands the compressed file to the copies), leaving out one removed meanwhile or that could
  not be processed, at the same indexes. The manual submit fixes its task before that wait. The
  same steps on the new page send 637 KB. A new module of 6 tests: the four on
  `waitForImageProcessing` (compressed file, failed compression, a compression that never ends,
  nothing to wait for) and the two submits (the manual one keeps its task through a tab click
  during the wait) all fail on the old code. The R576 loop assertion follows the new list name.
- An answer that the wait for its images left empty is not sent (R948). R947 leaves out an image
  removed during the wait or that could not be processed. When that image was the whole answer
  (no text, no tick), the manual submit sent an empty text and no options; the server takes an
  empty answer as a real one (`request_holds_an_answer` looks at which fields are there), so the
  agent read "用户未提供任何内容" where the reviewer had attached an image and then removed it, or
  where its processing had failed (which the page reports). The countdown's `autoSubmitTask` had
  already chosen "answer" because there was an image, and sent an empty answer too instead of the
  resubmit prompt. Now the manual submit, once the wait is over, says "请输入反馈内容" and sends
  nothing when the answer is empty, and the countdown waits for the compression before it chooses
  between an answer and the resubmit prompt. In a real Chromium, with the only image removed right
  after Submit was clicked, the R947 page sent an empty answer and completed the task; the new page
  sends nothing, says so and keeps the task open. A new module of 4 tests: 2 fail on the old code,
  2 are controls (text still goes out without the image, an image processed in time is the answer).
- An image the browser cannot decode is refused instead of being sent to the agent (R949). When
  `decodeImageSource` could not decode a file, the page's `compressImage` returned the original:
  the image went into the composer with "已处理", a broken preview, and out with the answer. In a
  real Chromium a 3 MB file with a PNG header and no image in it was sent as 3072 KB; a model API
  rejects an image it cannot decode. The formats that reach the decoder (JPEG, PNG, WebP, BMP) are
  all ones a browser decodes, so a file it cannot decode is damaged, and the VS Code panel's
  `compressImageToDataURL` already refuses it. Now the page throws "无法读取这张图片，文件可能已损坏"
  (`status.imageUndecodable`, in the three locales and the pseudo locale) and the image takes the
  existing failure path: it is removed and the failure is shown. SVG and GIF are still taken as
  they are, without decoding. The same file on the new page is refused with that message. A new
  module of 2 tests runs the real `compressImage` with an image element that cannot decode: the
  refusal fails on the old code, the GIF is the control.
- When one image fails, the summary says "failed" once (R950). After a one-file upload
  `handleFileUpload` sums up with "处理 {filename} 失败：{reason}" and repeats the reason it showed
  (R736), taken from `_lastImageFailureReason`, the whole message shown. For a refused format that
  message is the reason itself; for a failed compression it is "图片处理失败: {reason}", so the summary
  read "处理 x.png 失败：图片处理失败: 无法读取这张图片……", which R949 makes more frequent. Now
  `_reportImageFailure` takes the reason the summary repeats when the message wraps it, and the
  compression failures pass the reason alone; refused formats are summed up as before. On the new
  page the summary reads "处理 x.png 失败：无法读取这张图片，文件可能已损坏". A new module of 2 tests runs
  the real `handleFileUpload`: the failed compression fails on the old code, the refused format is
  the control.
- The VS Code panel does not answer before the image being added is in it (R951). The panel's
  `processImages` puts an image into the composer once it has been processed; until then only
  `pendingImageUploadCounts` knows of it, and only the image limit looked there. A submit right
  after a paste or a drop sent the answer without the image, and when the image was ready its task
  was answered, so it was thrown away: the agent never saw it. A countdown that ended meanwhile sent
  the resubmit prompt instead of the image. Now the manual submit sends nothing while an image of the
  task on screen is being processed and says "图片还在处理，请稍后再提交" (`ui.image.stillProcessing`,
  in the three locales and the pseudo locale); the countdown and the background countdown (R938)
  send nothing either and keep their retry interval, so the next config poll or task list starts
  them again and the image goes with the answer. An image processed for another task holds nobody
  else's answer. In a real Chromium running the panel HTML of the compiled extension, a 6.4 MB
  screenshot attached and submitted in the same moment: the old panel sent the text alone, completed
  the task and dropped the image; the new panel said so, kept the task open, showed the image, and
  the next click sent text and image (637 KB). A new module of 6 tests runs the real `processImages`
  with the three submits: the three that wait fail on the old code; the controls (nothing being
  processed, an image of another task) and the message in each language pass on both. 13
  one-point mutants (each check removed, on the wrong task, counting every task, after the retry
  interval, without or with another message) are all caught. The six harnesses that run the panel's
  submits (R452, R715, R809, R936, R938, R940) now say that no image is being processed.
- The VS Code panel leaves a task it has answered alone (R952). In a real Chromium running the panel
  HTML of the compiled extension, about a second after a task was answered in the panel, the panel
  sent the resubmit prompt to the same task and the server refused it with `409`. Three things
  added up. `fetchTaskDetailAsConfig` did not look at the status: right after the answer the local
  list still had the task open, `/api/config` had nothing, and `tryFallback` took the answered
  task's details as the config, showed it again, made it the task on screen and started its
  countdown at 0 s, so a poll that came more than a second later let the main countdown answer it a
  second time. `renderTaskTabs` wrote `activeTaskChanged || pruneTaskLocalState(...)`, which skips
  the prune exactly when the task on screen changed, as it does when it is answered, so the answered
  task kept its tab countdown, its deadline and its draft (the prune's own comment says it is there
  to drop them). And the server reports an answered task with 0 s left, so in the list its deadline
  is "now": the tab countdown left behind ended at once and R938's background answer went to the
  answered task. Now a completed task is not taken as the fallback config, the prune runs every
  time, and the background answer goes only to a task the panel's list still has open. The same
  steps in Chromium: one `200`, nothing more; with a second task open, the panel moves to it and its
  countdown keeps running on both versions. A new module of 7 tests: 5 fail on the old code (the
  fallback, the prune with one task and with an empty list, the next task, the countdown left
  behind) and the 2 controls pass (an open task is still a fallback config and its countdown still
  answers it). 9 one-point mutants are all caught. The R938 and R940 harnesses say that their tasks
  are open.
- The image preview of the page starts without a source (R953). `web_ui.html` had
  `<img id="modal-image" src="" alt="" />`; an empty `src` is a broken image by the HTML standard, so
  every page load sent an `error` event to an element nobody looks at (seen in Chromium during
  capture, with the page's own address as the target's `src`), and the design detector reported a
  broken image. `image-upload.js` closes the preview with `removeAttribute("src")`, so the code's
  "no picture" is no attribute at all; the template now starts in that state. In a real Chromium, a
  normal session on the page (two questions, typing, an image, a tab switch, an answer) has no
  error, warning or failed load any more, and the preview still opens with the picture and closes
  back to no source; the VS Code panel had none before either. A new module of 3 tests (no template
  has an empty `src`, `href` or `srcset`; the preview image has no source; closing removes it): the
  first two fail on the old template. Its subtests bring the estimate of R233 to 1503, more than 200
  above the "1,300+ subtests" of the READMEs, which now say "1,500+".
- A countdown that only had the resubmit prompt to send no longer reports a failure when another
  window answered first (R954). With the page open in two tabs, or the page and the VS Code panel
  open together, every window runs the countdown of every question (R938 answers the ones in the
  background too), so at the deadline they all answer: one gets `200`, a later one `409
  task_already_answered`. In a real Chromium with two tabs and a question nobody touched, one run in
  three showed "这个任务已经被回答过了，这次的答案没有发送" in a tab (with a `console.error`), and the
  panel showed it as a red toast, although nothing the reviewer wrote was at stake and the agent had
  its answer. Now `autoSubmitTask` and the panel's `autoSubmit` say when their answer is only the
  resubmit prompt, and `submitTaskFeedback` / `submitWithData` take that refusal quietly (a debug
  line; the page reads the task list when its stream is down, the panel asks for a refresh); the
  panel's `readSubmitFailureReason` became `readSubmitFailure`, which also returns the `error` code.
  A countdown answer that carries text, changed ticks or images is still reported when refused that
  way: what the reviewer left did not reach the agent (R854). In Chromium, with the competing answer
  sent just before the countdown's own (a wrapper around `fetch`), the old page and panel showed the
  error and the new ones show nothing; with a tick left by the reviewer, both still show it. A new
  module of 10 tests: the quiet refusal on the page and in the panel and the panel countdown marking
  its prompt fail on the old code; the controls (the reviewer's answer, another `409`, a `500`, the
  typed answer unmarked) pass on both. 13 one-point mutants are all caught; the R854 harness extracts
  the renamed function.
- The VS Code panel asks the server before its countdown answers (R955). While hidden (the sidebar
  switched to another view, `retainContextWhenHidden`), the panel stops polling and drops its event
  stream, but its countdowns keep running, so it never hears that another window moved a deadline.
  In a real Chromium with the page and the panel on one question and the panel in the background,
  the reviewer typed on the page, which extended the countdown by 60 s (10 s left on the server
  became 69 s); at the old deadline the hidden panel sent the resubmit prompt, the server took it,
  and the answer being written on the page was gone. Now, when a countdown ends, the panel reads
  `GET /api/tasks/<id>` first (`askServerWhetherDue`): when the server gives the task more time, the
  panel moves the deadline and counts down again without answering; when the task is answered, gone,
  or no longer counting down, it sends nothing; when the server has it due, or cannot be asked, it
  answers as before. This holds for the main countdown and for the tab countdowns that answer tasks
  in the background (R938); a reviewer who moved to another task while the server was asked does
  not have that task's composer sent. The same steps in Chromium: the hidden panel logs that the
  server gives the task 59 s more, counts down again, and the text typed on the page stays; the page,
  which keeps its stream while hidden (R926), already followed a deadline moved in the panel. A new
  module of 10 tests runs the real functions against what the server says: the seven cases that do
  not answer fail on the old code; the controls (due on the server, the server cannot be asked, the
  background task due) pass on both. 16 one-point mutants are all caught. The eight harnesses that
  run the panel's countdowns (R715, R809, R936, R938, R940, R951, R952, R954) say that the server has
  their tasks due.
- Code read late from the clipboard fills the paste dialog instead of being dropped (R956). The
  page's "insert code" calls `navigator.clipboard.readText()` and opens the paste dialog when nothing
  came back within 1.5 s; whatever came back after that was thrown away. Chromium asks for permission
  the first time a page reads the clipboard, and Safari (iOS included) shows its Paste button every
  time; both wait for the reviewer, often longer than 1.5 s, so the code they had just agreed to share
  was dropped and the dialog stood empty (in a real Chromium the button brought up the permission
  prompt). Now text that arrives late goes into the dialog when it is still open and the reviewer has
  not written in it yet, ready for Insert; a dialog that was closed, text written by hand, and blank
  text are left alone, and text that arrives in time is still inserted straight into the answer. A new
  module of 5 tests runs the whole `app.js` in a sandbox with a clipboard that answers when the test
  says: the dialog filled late fails on the old code; the other four (written by hand, closed, blank,
  in time) pass on both. 5 one-point mutants are all caught. The permission prompt itself needs a
  person, so the browser was not driven through it.
- Option+C inserts code on macOS, as the page says it does (R957). The shortcuts section of the page
  shows "Option+C" on macOS and "Alt+C" elsewhere (`updateShortcutDisplay`), but
  `handleGlobalKeydown` looked for `event.key === "c"`; on macOS Option+C types "ç", so `event.key` is
  "ç" and the shortcut never fired there, while the "ç" landed in the answer. Now macOS also takes
  the key itself (`event.code === "KeyC"`); elsewhere only the letter counts, as before, so no other
  layout gains a second key for it. A new module of 7 tests runs the real handler: Option+C on macOS
  (inserts, types nothing) fails on the old code; the controls (macOS reporting "c", Alt+C elsewhere,
  the C key of Dvorak on Windows, Option with another key, C without Option, and the "Option+C" the
  page shows) pass on both. 4 one-point mutants are all caught.
- The shortcut cheatsheet says Cmd on macOS (R958). The cheatsheet that `?` opens listed "Ctrl +
  Enter" to submit and "Ctrl + ," to open the settings on every platform. On macOS the bindings are
  Cmd (`keyboard-shortcuts.js` registers `meta+enter` and `meta+,` there, and `handleGlobalKeydown`
  takes only `metaKey`), so Ctrl+Enter as the cheatsheet said did nothing, and the shortcuts section
  of the same page already said "Cmd+Enter". Now the `Ctrl` key caps of the cheatsheet read `Cmd` on
  macOS and stay `Ctrl` elsewhere. A new module of 3 tests runs the whole
  `keyboard_shortcut_help.js` with a small DOM, opens the cheatsheet and reads its key caps: macOS
  fails on the old code; Windows and Linux, and the `meta` bindings it follows, pass on both. 3
  one-point mutants are all caught.
- The shortcut hint in the settings says what the key does (R959). Under "Common shortcuts" the
  settings panel said "Press Ctrl+/ (or Cmd+/) anywhere to print the full keyboard shortcut reference
  to the browser console" (R223). Since R267 that key opens the cheatsheet overlay; the console is
  only the fallback when the cheatsheet script is missing, and the shortcut registry does not answer
  it while the cursor is in a text field, which is where the cursor usually is. The R223 test even
  required the hint to name the console. Now the hint reads "Press ? or Ctrl+/ (Cmd+/ on macOS) to
  open the full keyboard shortcut cheatsheet (not while typing in a text field)" in the three locales
  (the pseudo locale regenerated, the template fallback too), and R223 checks for the cheatsheet
  instead of the console. A new module of 3 tests ties the text to the behaviour: every locale names
  the cheatsheet and the text-field exception and no console (fails on the old texts), and
  `keyboard-shortcuts.js`, run in a sandbox, opens the cheatsheet for Cmd+/ on the page without
  printing anything and does nothing for it in a text field.
- The panel's countdown ring follows a longer countdown (R960). The panel shows a task's countdown
  only as the ring on its tab, drawn as the time left over the countdown's total. The total was
  taken once, when the ring started. When typing (in the panel or in another window) made the
  countdown 60 s longer (R883), the new deadline came through but the total stayed: a 30 s countdown
  extended with 10 s left showed 70 s left of 30, so the ring stood still, then emptied while the
  number still read 60, then filled up again from the other side. The web page updates its total on
  every refresh and every extension; now the panel does too, through `setTabCountdownTotal`, on each
  refresh (`updateTabCountdowns`, and the tab row that `renderTaskTabs` builds again) and when its
  own typing extension succeeds (there also on the task in `allTasks`). A total that is no positive
  number is left alone. A new module of 6 tests: 3 fail on the old code (the refresh, the panel's
  own extension, the rebuilt tab row), the 3 controls pass on both; 6 one-point mutants are all
  caught. R533's harness now includes the new helper.
- When the macOS banner cannot be sent, the VS Code extension raises its toast after all (R961). With
  the banner on and a macOS host, the extension shows a new request in the editor only as the quiet
  status-bar message, which is gone after three seconds, because the banner is the notification
  (R898). When the banner could not be sent (the AppleScript failed or timed out, the provider says
  so), the host only logged it, and the status-bar message was all the user got: the case R898
  set out to remove. Now `WebviewProvider._toastWhenTheBannerFailed` reads the dispatch result:
  when `macos_native` was not delivered for an event that asked for `presentation: "auto"` and was
  given the status bar, the same notification goes out once more to `vscode` alone as a toast, with
  `:no-banner` added to its dedupe key (once per set of tasks within the dedupe window). The test
  button goes the same way. An event that asked for the status bar itself, a dispatch skipped as a
  duplicate, and a banner that was delivered raise nothing more. A banner that macOS itself hides
  (the notification settings of the system) looks delivered to the extension, so it is not covered;
  the README of the extension (both languages) says so. 6 tests in the extension-host suite
  (`host-notification-delivery.test.js`, 3 of which fail on the old host; the suite goes from 144
  to 150 passing) and a module of 6 that pins the host source they rely on (all fail on the old
  sources); 6 one-point mutants of the host are all caught.
- The confirmation of "Reset settings" in the web settings says what the button does (R962). It
  read "Reset all local notification settings to defaults? ... (server-stored feedback config is not
  affected)". The notification settings are kept on the server: the page reads them from
  `/api/get-notification-config` and uses `localStorage` only when that fails, and `resetSettings`
  sends the whole set of defaults to `/api/update-notification-config`, which writes the config file
  and is broadcast as `config_changed`. So a reset reaches every other browser and the VS Code panel,
  switches Bark off and clears its Device Key (to be fetched from the phone again); only the custom
  sound lives in this browser. Now the confirmation says so in the three locales (the pseudo locale
  regenerated), and the English fallback in `settings-manager.js` is the same text (minified and
  precompressed copies rebuilt). What the button does is unchanged. A new module of 4 tests: every
  locale names the server, the VS Code panel, Bark and its Device Key, the three feedback settings
  that stay and the custom sound, and no longer says "local" (fails on the old texts); the fallback
  equals the English text; the real `settings-manager.js` in Node asks with that text and, when
  confirmed, posts the defaults once (Bark off, empty Device Key, no feedback setting) and clears
  the custom sound, and when cancelled does nothing.
- An m4a file can be uploaded as the notification sound in Chrome, Edge and Safari (R963). The
  upload button says "≤ 700 KB, mp3/wav/ogg/m4a/flac", and a refused file is told "Use mp3, wav,
  ogg, m4a, or flac". `saveCustomSoundFromFile` checked only `file.type` against a list, but a
  browser derives that type from the file extension and browsers disagree: Chromium's own table
  (`kPrimaryMappings` in `net/base/mime_util.cc`, which overrides the system) gives `.m4a` as
  `audio/x-m4a`, as Safari does; Firefox asks the system (`audio/x-m4a` or `audio/mp4`) and else
  takes the first entry of its own table, `video/mp4`; FLAC and WAV come as `audio/x-flac` and
  `audio/vnd.wave` too. The list had only `audio/mp4`, so an m4a file picked in Chrome was refused
  with a message naming m4a. Now the list also has `audio/x-m4a`, `audio/m4a`, `audio/x-flac` and
  `audio/vnd.wave`, and a file whose extension is one of the supported formats counts as well
  (a name that is only an extension, like `.m4a`, has none); decoding the file stays the real check
  (`decode_failed` when the browser cannot play it). A new module of 7 tests runs the real
  `notification-manager.js` in Node: m4a under each type browsers report, the FLAC and WAV
  variants and a name without an extension that carries a type are taken (3 tests that fail on
  the old code); mp3 and ogg, other files (a text, an image, an mp4 video, `chime.m4a.exe`, a
  bare name) refused, the 700 KB limit and the texts naming m4a are the controls; 6 one-point
  mutants are all caught. R216's check that the first 80 lines of the file mention `console` and
  `debug` was meant for a banner comment that the comment cleanup (638c9155) removed, and it
  passed only because a `console.debug` call sat on line 77, so this change broke it; it now checks
  the docstring of the R216 module, where the convention has been explained since then.
- `external_base_url = "http://0.0.0.0:8080"` is no longer taken for an address a phone can open
  (R964). Troubleshooting §8 says `0.0.0.0` is not a valid `external_base_url` (it is the wildcard
  a server binds to) and that the diagnostic status rejects it with the loopback warning. But
  `is_loopback_url` knew only `localhost`, `127.0.0.0/8` and `::1`: with that setting
  `/api/system/network-base-url-status` answered `recommendation: "ok"`, the settings said
  "Current base_url: http://0.0.0.0:8080 (Bark notifications open correctly on mobile devices)",
  and Bark pushes carried `http://0.0.0.0:8080/?task_id=…` to the phone, where a tap opens nothing;
  `[::]` the same. Now `is_loopback_url` counts the unspecified addresses `0.0.0.0` and `::` too;
  its three callers (resolving the address for external use, the status endpoint, Bark click
  links) all ask whether another device can open the address. The same section quoted the status
  texts of an older version (`OK: Click target = …`, `Loopback detected — …`, `Cannot detect any
  LAN IP`, and the button as "复制 LAN URL" in Chinese) and named `bark_action = "default"`, which
  is no value (the default is `"none"`); both languages now quote the screen, and the
  configuration reference lists the absolute `http(s)://` URL that `bark_action` also takes; the
  Bark row of §4 lists the wildcard among the suppressed addresses. A new module of 12 tests: the unspecified addresses count and reachable ones do not; the real status
  endpoint answers the wildcard with the LAN suggestion (or asks to bind one) and a LAN address
  with `ok`; Bark leaves a wildcard link out of the push (from the template and from
  `bark_action`) and still sends a LAN one; every status quoted in §8 of both languages begins a
  text of the web page and of the panel, the button is named as on screen, and `bark_action` is
  named by a value it takes, and the Bark row of §4 names `0.0.0.0` and `::`. On the old code and
  docs the wildcard and doc checks fail, the controls pass. The generated `docs/api.zh-CN` page of
  `server_config` follows the docstring.
- Troubleshooting §4 ("No notifications arrive") points at controls the page has (R965). The Web
  row said to click the bell icon on the page and choose "Allow notifications" (the Chinese page:
  the bell at the top right); there is no bell. The browser is asked at the first click or key
  press on the page while "Auto-request browser notification permission" is on (the default), and
  by "Test desktop notification" under "Test functions"; the "Notification permission" row of the
  settings shows the state, `Denied (please allow in browser site settings)` when refused. The Sound
  row said "Settings → Sound → toggle Mute off"; the controls are "Mute mode" and "Volume control"
  under "Sound notifications". Both languages now name them as on screen. A new module of 3 tests:
  every bold name in the Web and Sound rows is a text of the page in that language, the Web row
  names the test button, the permission row and its refused state, and no bell is left (all fail on
  the old docs).
- The README of the VS Code extension says which settings and switches the extension has (R966).
  It said the notification toggles "Web / sound / system / Bark" live in the Notifications section
  of the panel's Settings page; that section has the master switch ("Enable Notifications"),
  "macOS Native Notification" (only on a macOS host) and Bark, while the browser and sound
  channels are set on the Web UI's settings page and the system channel only in `config.toml`
  (`system_enabled`). Its list of settings also missed
  `ai-intervention-agent.webview.retainContextWhenHidden`, which `package.json` declares. Both
  languages now describe the extension as it is. A new module of 4 tests: the list names every key
  of `contributes.configuration`, the note names the panel's switches with their labels and says
  where the other channels are set, it no longer gives the panel the web, sound and system switches,
  and the panel markup indeed has none (3 fail on the old READMEs; the markup check is the control).
- The README of the VS Code extension sends users to the app that really shows the macOS banners
  (R967). It said the extension attributes notifications to the host editor and told users to look
  for Cursor or Visual Studio Code under System Settings → Notifications. The banners come first
  from the notifier the extension bundles (`vendor/terminal-notifier/terminal-notifier.app`, run
  with `-title`, `-message` and `-activate`, no `-sender`), whose bundle name is
  "AI Intervention Agent" (`com.xiadengma.aiinterventionagent.notifier`), so macOS lists them under
  that name; `-activate` only picks the app a click brings to the front. Only when the notifier
  cannot run does the `osascript` fallback inject `__CFBundleIdentifier` to try the editor. Both
  languages now say so. A new module of 5 tests: the section names the notifier by the bundle name
  in its `Info.plist`, the System Settings step looks for it first and names the editor for the
  fallback (both fail on the old READMEs); the provider runs the notifier before the fallback,
  passes `-activate` and no `-sender`, the fallback injects the editor's bundle id, and the bundle
  is this project's notifier (controls). The subtest count in both READMEs is now "1,700+", as
  R233 asks once the estimate is more than 200 ahead.
- The configuration reference says where an empty `external_base_url` falls back to (R968). It said
  mDNS (`http://ai.local:{port}`) and then `http://{host}:{port}`. `resolve_external_base_url` uses
  `http://{mdns.hostname}:{port}` while mDNS is on (`ai.local` is only the default name), else the
  listen address `network_security.bind_interface` (the row for `host` just above says that key is
  ignored once `bind_interface` is set), with `0.0.0.0` read as `localhost`; and for notification
  click links a loopback or wildcard result is dropped, so with the defaults (`127.0.0.1`, mDNS on
  "auto", which is off there) Bark pushes carry no link. Both languages now say so. A new module of
  5 tests: the row names `mdns.hostname`, `bind_interface`, `localhost` and the Bark consequence and
  no longer `http://{host}:{port}` (fails on the old docs), and the real `resolve_external_base_url`
  takes each route the row describes (controls).
- Troubleshooting §6 (the "Open in IDE" button) says what the button and its endpoint do (R969).
  It said a click does nothing, pointed at `.github/SECURITY.md` for three guards that neither
  security policy mentions, called the first guard "loopback only", and gave the editor order as
  environment variable → request `editor` field → cursor / code / windsurf / subl / webstorm /
  pycharm → system opener. The settings page asks `/api/system/open-config-file/info` first and,
  when the button cannot work, greys it out with the reason under it ("only available on the local
  machine", or no editor and no system opener on `PATH`); the endpoint takes this computer or a
  valid API token; it looks at the request's `editor` first (the page sends none) and only then at
  `AI_INTERVENTION_AGENT_OPEN_WITH` and the auto-detect list, which also has code-insiders, zed,
  mate and idea. Both languages now say so, with the button and the reasons quoted as on screen. A
  new module of 6 tests: the button name and both reasons match the locales, no stale SECURITY
  reference, the editors listed are `_AUTO_DETECT_EDITORS` in its order, the request field comes
  before the environment variable and the API token is named (all fail on the old docs); the
  endpoint and the page take that order (control).
- Troubleshooting §1 and §2 give the command and the wait the program has (R970). §1 told users to
  find the config file with `ai-intervention-agent --help` ("version + bin path") or by starting
  `uvx ai-intervention-agent` and reading `config_file_path=...` from its banner: `--help` prints the
  usage, the `event=server.boot` banner has the version, transport, Python and middleware only, and
  that command waits as a stdio MCP server. `--print-config` prints the merged config as JSON, with
  `config_file_path` in it. §2 said the panel polls (every second, in Chinese) and renders within
  about 2 seconds once the Web UI is up; its polling backs off from 2 to 30 s, and its event stream
  reconnects at most 5 s apart while the server cannot be reached (R926) and reads the task list as
  soon as it opens, so it is about 5 seconds. Both languages now say so. A new module of 5 tests:
  §1 uses `--print-config` and `config_file_path`, §2 says about 5 seconds (both fail on the old
  docs); `--print-config` does print `config_file_path`, the boot banner has none, and the panel
  reconnects within 5 s and reads the list on open (controls). The R969 entry had been written
  twice into this changelog and into both catalogues; the copies are gone, and a second module of
  2 tests keeps an identical row out of the catalogues and an identical entry out of [Unreleased].
- The extension's own changelog says where the releases after 1.8.9 are (R971). It is the
  Changelog tab of the Open VSX listing, its last entry is 1.8.9 and its [Unreleased] was empty,
  while the project has shipped up to 1.9.1 and records the extension's changes only in this file;
  a reader of the listing would take the extension for unchanged since July. [Unreleased] there now
  says so and links here. A new module of 2 tests: the note links the root changelog and names the
  last release the file has (fails on the old file), and the root changelog has releases after it.
  Also cleaned up, outside the repository: the R925 worktree (its files were an earlier draft of
  what 3ca8880b committed) went to the Trash and its branch, already contained in main, was deleted.
- A negative countdown turns the countdown off, as the documentation says (R972). The configuration
  reference and the MCP tool reference say `frontend_countdown` = 0 "or any non-positive integer"
  disables it, and reading the config file does that (the section model stores 0), as does the task
  queue. Changing it from the settings did not: the web page's `_normalizeFeedbackCountdown` (R946),
  the panel's `normalizeFeedbackCountdown` (R900), `/api/update-feedback-config` and the validator
  of `FeedbackConfig` took only 0 for off and held -5 to 10, so someone switching the countdown off
  got one that answers after 10 seconds. As decided (5A), all four now take a value that is not
  positive for 0. The negative row of the R946 and R900 tests is now 0; a new module of 10 tests
  covers the route (-5, -1, -3600, "-5" and 0 saved as 0, positive values still held to 10..3600)
  and the model (the negative cases fail on the old code; 0 and positive values are the controls).
- The agent reads the options the user ticked one per line (R973). The reply said
  `选择的选项: A, B`; options are sentences the agent wrote and often hold `, ` themselves ("A, B
  都要", "好的，按方案 C 来"), so two such options joined that way do not say how many were ticked
  or which. As decided (6A), they are now listed one per line after `选择的选项:`, each starting
  with `- `, a line break inside an option indented by two spaces (so a second line that starts
  with `- ` is not read as another option). `web_ui.py` run on its own prints the same way. A new
  module of 6 tests: options with commas stay apart, the order is the order ticked, a line break is
  indented, the text after the options keeps its label and blank line, the standalone run uses the
  same helper (all fail on the old code); "nothing given" is unchanged (control). The generated API
  pages of `server_config` (both languages) list the helper, and R845's check of the tool result
  reads the options one per line.
- The VS Code panel does not send an empty answer, as the web page does not (R974). The page's
  `submitFeedback` stops when there is no text, no ticked option and no image and says "Please
  enter feedback, select an option, or upload an image" (`status.submitEmpty`); the panel's sent the
  empty answer, which reaches the agent as "用户未提供任何内容" and is taken for the reviewer's reply.
  As decided (7A), the panel now stops too when the text (trimmed) is empty, nothing is ticked and
  no image can be read (`countSendableUploadedImages`), and shows `ui.submit.empty`, the page's
  sentence in en, zh-CN and zh-TW (pseudo locale and `i18n-keys.d.ts` regenerated). The countdown's
  answer does not go through there and still sends the resubmit prompt. A new module of 8 tests
  (3 subtests) runs the real `submitFeedback` in Node: nothing, blank text and an unreadable image
  alone are refused with the message (fail on the old panel), a ticked option, text or a readable
  image alone are sent and the countdown still answers (controls), and each language's message
  equals the page's; the mutant that counts unreadable images is caught.
- Ctrl+/ (Cmd+/ on macOS) opens the keyboard shortcut cheatsheet also while typing (R975). The
  shortcut registry skipped it in a text field like every other shortcut, and the answer box is
  where the cursor usually is; unlike `?` on its own, the modified key types nothing, so it is safe
  there. As decided (9), the binding now has `allowInInputs`; `?` still only works outside a text
  field. The settings hint says so in the three locales and the template fallback: "Press Ctrl+/
  (Cmd+/ on macOS) anywhere, or ? outside a text field, to open the full keyboard shortcut
  cheatsheet." R959's runtime test now expects Cmd+/ in a textarea and an input to open the
  cheatsheet (fails on the old registry), and the R223 docstrings follow.
- "Reset settings" in the web settings keeps the Bark Device Key and push URL (R976). The reset
  posts the defaults to the server (R962), which cleared the Device Key, to be copied from the
  Bark app on the phone again, and the push URL, which may be a server of one's own. As decided
  (12), both are now kept; Bark itself and its other fields (icon, click action, link template) go
  back to their defaults. The confirmation says so in the three locales and the English fallback:
  "Bark is switched off, but its Device Key and Push URL are kept" (the labels of the two fields).
  A new module of 3 tests runs the real `settings-manager.js` in Node: the key and URL are posted
  and stored as they were, the confirmation names both with the field labels and "kept" (fail on
  the old code), and the rest of Bark goes back to its defaults (control). R962's confirmed-reset
  test now expects the key kept.
- The web page switches task tabs with `]` (next) and `[` (previous) instead of Tab and Shift+Tab
  (R977). Tab is the key a keyboard user moves the focus with: with more than one task, every Tab
  outside a text field switched the task, so the buttons could not be reached from the keyboard.
  As decided (1), Tab is no longer a shortcut; the brackets keep R733's guards (the default is
  prevented only when a task is switched, nothing happens while a dialog is open), do nothing in
  a text field, where they are typed, and also work with Option or AltGr, which German, French and
  other layouts need for the brackets. The cheatsheet, the table printed to the console and the
  help notification (three locales) name the new keys. R733 and R555 now drive the brackets (and
  check that Tab is always left to the browser); a new module of 6 tests renders the cheatsheet
  and runs `showHelp` without it in Node with the real English locale (all fail on the old code).
  16 one-point mutants, all killed.
- The retired +60s and freeze buttons are deleted from the web page and the VS Code panel (R978).
  R699 / R700 only hid them with `display: none`: the markup, about 500 lines of script, the
  styles and 20 texts per language stayed, and every task-list refresh still worked out the state
  of buttons nobody could see. As decided (2), they are gone; the `/extend` and `/freeze` routes
  stay for the typing extension (`reason: "typing"`) and for API callers, and a typing extension
  no longer copies the manual quota (`extends_used` / `extends_max`) onto the task, which only the
  buttons read. The modules that locked the buttons (countdown extend, freeze, R690, R695, R527,
  the panel language tests) keep their server and countdown checks; R780's scan now expects 11
  task URLs. A new module of 7 tests (69 subtests) checks in source and in Node that no id,
  function, rule or text of the buttons is left on either side, and that a granted typing
  extension still updates the deadline, the countdown and the task (control). 15 one-point
  mutants, all killed.
- White text on the brand orange and the light-theme placeholder of the answer box reach WCAG AA
  (R979). White on #d97757 is 3.12:1 where body text needs 4.5:1: the light-theme submit button
  (hover #c56a4c, 3.79:1) and current task tab, and in both themes the skip-to-content link, the
  custom sound upload button (whose hover faded it to about 3.6:1) and the flash after copying a
  task ID; the round badge in the current tab was 3.2:1 and the placeholder #91918d on #e8e6dc
  2.53:1. As decided (8A-1, P-1), they use the deeper orange the project already had for this,
  `--primary-700` #b35730 (4.86:1) with `--primary-800` #9a4929 (6.25:1) on hover, as the dark
  submit button and `.btn-primary` do; the sound button darkens on hover instead of fading; the
  badge gets a dark wash (about 5.9:1); the placeholder uses `--text-secondary` (5.6:1) like the
  other light-theme fields. A new module of 5 tests resolves the CSS variables per theme and
  computes every pair with the WCAG formula, alpha blending included, and scans every rule for
  white text on #d97757 / #c56a4c (all fail on the old stylesheet); 14 one-point mutants, all
  killed. R65's pressed `.btn:active` state is left as it was.
- Images attached in the VS Code panel survive the panel being hidden (R980). With
  `retainContextWhenHidden` off, the default, VS Code disposes a hidden panel and creates it again
  when it is shown; the text and ticks come back from `setState`, but the images lived only in the
  panel's memory, so a screenshot attached before switching to another view was silently gone. As
  decided (13A), the extension host keeps them per task in memory: whenever the panel saves its
  state it hands the images over (`keepImages`, only when they changed), and a new panel that
  reports ready gets them back (`restoreImages`), into each task and into the answer box of the
  task on screen. Nothing is handed over before the host has answered, or the empty start would
  wipe what it kept; what the panel already has wins; an answered task is dropped. The host takes
  only `data:image/` entries, at most 10 per task, 20 tasks and 64 MB in all. The README and the
  setting's description say what is kept where. 9 tests run the panel's functions in Node and 3
  mocha tests drive the host with a fake panel that is created again (all fail on the old code);
  12 + 5 one-point mutants, all killed. Five older harnesses that run these panel functions
  (R452, R809, R854, R901, R938) get the new dependencies as stubs.
- The web page keeps the text of a question that closed before it was sent and offers it back
  (R981). A question can close while you type: with the countdown off `backend_max_wait` is a
  hard limit, another window may answer it, the server may restart. The page then emptied the
  answer box and dropped the task's saved text, so what was typed was gone and the agent's next
  question started blank. As decided (14A), `updateTasksList` now notes, before it clears the
  closed tasks, the text in the box of the question on screen (the page empties the box when it
  sends an answer itself, so text still there never went out from here) or the saved text of one
  in the background, the one on screen first. A bar above the answer box (`role="status"`) shows
  a one-line preview with Restore, which puts the text back (after a blank line when something
  was typed since) and fires `input`, and Dismiss. The README and the configuration guide say so.
  A new module of 12 tests runs the real `multi_task.js` in Node through `updateTasksList` (all
  fail on the old code); 13 one-point mutants, all killed. R22.3's harness gets a stub.
- The VS Code panel does the same (R982). It dropped a closed question's saved text in
  `pruneTaskLocalState`, emptied all of it when the server listed no task, and its answer box took
  the next question's content when that question's config arrived. Now both clean-ups first note
  the text in the box of the question on screen (the panel empties the box when it sends an
  answer) or the saved text of one in the background, the one on screen first, each question
  once. The box still holds the closed question's text until the next config arrives, so the bar
  (`#unsentTextBar`, `role="status"`) and Restore wait until the box belongs to another question;
  `updateUI` looks again when it changes question. Texts in three languages; the configuration
  guide names both front ends. A new module of 12 tests runs the panel's real functions in Node
  (all fail on the old code); 14 one-point mutants, all killed. Five harnesses that run
  `pruneTaskLocalState`, the poll or `updateUI` (R452 x3, R537, R952) get stubs.
- The flash after a failed copy of a task ID is readable in the dark theme (R983). It put white
  text on the dark theme's `--error-500`, the light red #f87171 meant for text on dark
  backgrounds: 2.77:1. As decided (15A), both themes use #b03d38 (the light theme's error red,
  5.88:1), as `--error-700`. A new module generalises R979: every rule with white text on a
  solid background reaches 4.5:1 in each theme (the scan sees all of them, and on the old
  stylesheet finds exactly this one); 3 one-point mutants, all killed. R979's variable resolver
  now matches parentheses, so a fallback such as `var(--x, rgba(...))` is resolved instead of the
  rule being skipped (a mutant hiding the light orange behind such a fallback is caught).
- The web page and the VS Code panel count typing as recent for the same time (R984): R883 checks
  that `TYPING_HOLD_IDLE_MS` is equal in both and is the 10 s of `docs/architecture.md`, next to
  its checks of the trigger window and the minimum gap (a panel at 8 s is caught).
- The countdown number in the ring of a task tab reaches WCAG AA in both themes (R985). It is
  7 px; in a tab in the background the light theme wrote #d4a27f on the tab's #faf9f5, 2.15:1, and
  the dark theme a 95% brand orange on the translucent tab, about 4.0:1, while the README says
  WCAG 2.1 AA. As decided (16A), the palette's `--primary-400` (dark, 5.1:1) and `--primary-700`
  (light, 4.6:1); the ring is unchanged. A new module computes the number against the background
  it really sits on, blending the page, `.container`, the tab bar and the tab of each theme
  (desktop rules only), for tabs in the background and the current one; 4 one-point mutants, all
  killed.
- The VS Code panel stops the countdown of a task frozen through the API, as the web page does
  (R986). The panel rebuilds its tabs only when a task's status changes, which a freeze does not,
  and `updateTabCountdowns` looked only at countdowns above 0, so the ring and its state kept
  counting and at zero asked the server whether to answer (R955 made it decline). As decided
  (17A), `updateTabCountdowns` and the rebuild hand such a task to `stopTabCountdownOf`, which drops
  its state (an old-style interval too), lets the shared ticker stop when idle and removes the
  ring. A new module of 7 tests runs the panel's functions in Node, including that the ticker no
  longer answers the task (all fail on the old code); 6 one-point mutants, all killed. R817's and
  R952's harnesses get a stub.
- What the server writes back is in the language on screen (R987). Refusals and setting errors
  follow the request's `Accept-Language`, but neither front end said which language it speaks,
  so an English browser showing the Chinese page got English reasons, and the server read only
  the first entry: `fr-FR,zh-CN;q=0.9` gave English. As decided (18A), the server now takes the
  supported language with the highest q (the earlier one on a tie, `q=0` meaning no), and a list
  without one counts as no header (the configured language, then the default; before, `fr-FR`
  gave English without looking at the configuration); the web page (`i18n.js`) and the VS Code
  panel add their language to the requests for their server's `/api/`, keeping a language a
  request already names and the headers of a `Request`. R658's and the backend i18n tests follow
  the new reading. A new module of 6 tests (12 subtests) checks the parsing, a real route, the
  page's whole `i18n.js` and the panel's `installRequestLanguage` in Node (all fail on the old
  code); 11 one-point mutants, all killed. API docs regenerated. The subtest count in both
  READMEs is now "1,900+", within R233's distance of the estimate.
- `aiia://server/info` calls the process memory `peak_rss_bytes` (R988). The field was
  `rss_bytes`, which reads as the current size, but its value is `ru_maxrss`, the largest resident
  size so far. As decided (19A) it is renamed; R60's tests follow, and three new ones replace
  `getrusage` with a known value: macOS bytes as given, Linux kilobytes times 1024, and no
  `rss_bytes` any more (6 of R60's 12 tests fail on the old code; 2 one-point mutants, both
  killed).
- `aiia://server/info` says which process holds the task queue (R989). It reported the MCP
  process's own queue singleton, which that process never creates, so `task_queue` was always
  `{"initialized": false}` while the Web UI process held the queue. As decided (20A), `held_by`
  is `web_ui` or `this_process`; with the queue in a Web UI that is up, `total` / `pending` /
  `active` come from the `stats` of its `GET /api/tasks` (1 s timeout, `probe_error` when that
  fails); a local queue is read as before. The server info now probes the Web UI through
  `_web_ui_up`, and a `conftest` fixture makes it count as down in tests that do not replace
  `server.is_web_service_running`: the test configuration uses port 8080, where the
  developer's own Web UI may run, and tests that did not stub the probe were asking it for its
  SSE stats and recent logs. R44's check follows. A new module of 5 tests (3 subtests), all
  failing on the old code; 8 one-point mutants, the fixture's included, all killed. API docs
  regenerated.
- The Escape shortcut of the web page loses a branch that could not run (R990). It closed the
  settings panel when that had the class `show`, which the panel never gets (it opens by losing
  `hidden`); the panel closes itself on Escape through the `_settingsEscHandler` that
  `showSettings` adds and `hideSettings` removes. As decided (21A), the branch is deleted and
  the image-preview branch stays. R272's module, which locked the dead branch, now checks that
  the shortcut has no settings branch, that the panel's own handler calls `hideSettings()`, and
  that the image-preview branch delegates and returns (1 of 6 fails on the old code; 3
  one-point mutants, all killed).
- The tool description and `docs/mcp_tools` give all three limits of the local images a message
  can show (R991): at most 8, 8 MB each and 16 MB in all (`local_images.MAX_TOTAL_BYTES`); they
  left out the total, which the configuration guide had, so 8 images of 8 MB read as fine. A new
  module ties the numbers in the description and in both languages of the tool docs to the
  constants (2 of 3 tests fail on the old text; 4 one-point mutants, all killed). The
  configuration guide's `language` row also
  says that what the server writes back follows the language of the page or panel (R987).
- Colours that measured below WCAG AA in the browser now reach it (R992). Retaking the README
  screenshots, every element of the page was measured in both themes:
  - In the light theme, "Upload audio" and "Test" (custom sound) showed dark text on the deep
    orange of R979, at 3.79:1. A light-theme rule for every label and button outranks the one
    class that asks for white. They now show white, at 4.86:1.
  - "Remove" is #b03d38 with white text in both themes. It was 3.13:1 in the light theme and
    2.77:1 in the dark theme. When hovered it now turns a deeper red instead of orange.
  - The volume percentage is plain text. The light theme uses `--text-secondary` (it was a grey
    gradient at 2.09:1). The dark theme uses `--primary-400` (the end of its gradient was about
    3.2:1).
  - Code highlighting uses the nearest shades that reach AA. In the light theme, #9a4929,
    #a85234 and #5c6670 replace oranges and a grey at 2.79–4.30:1. Nine token types that the
    light theme did not cover, including `entity` and `url` in near-white, now have light
    colours. In the dark theme, #ff6188 replaces #f92672 (4.01:1).

  A new module works out which colour each of these elements actually gets: it resolves the
  cascade (importance, specificity, order, inheritance and layered backgrounds), using ancestor
  chains taken from the page. The R979 check of the light theme now reads the light rule.
  40 checks fail on the old CSS, and 8 one-point mutants are all killed.
- The button that drops the unsent text of a closed question says "Discard" in English (R993),
  on the page and in the VS Code panel. It said "Dismiss", the word of the iOS install hint's
  close button, so the duplicate-value check of the gate warned on every run. The Chinese
  wording stays.
- The README screenshots show the current page (R994). The four shots of the feedback page
  still had the orange from before R979 / R985 and no options pin, and the four settings shots
  had the old sound buttons and volume number. They were retaken with the colours of R992,
  under the same conditions as the last set: 1280×900 at 2× and 393×852 at 3×, zh-CN, and the
  same demo questions. They are losslessly optimised. The four empty-page shots did not change
  and stay as they were.
- The empty page and the offline page reach WCAG AA too (R995). After R992, more states of the
  page were measured in the browser: the empty page, toasts, in-page notifications, the
  shortcut help, the round badge, the code paste dialog, the unsent-text bar and the offline
  page. Two still fell short:
  - On the dark empty page, the line under the title was a fixed iOS grey (#8e8e93), at 4.16:1.
    It now uses `--text-secondary` (6.6:1). The light theme already showed it in the main text
    colour.
  - The "Try again" button of the offline page was 80 % brand orange with white text, at 2.48:1
    (light) and 4.19:1 (dark). Its comment said it matched the buttons of the main page, but
    since R979 those are a solid #b35730. It now uses that colour, with #9a4929 when hovered or
    pressed.

  The service worker keeps the offline page in a cache, so `OFFLINE_CACHE_NAME` goes to
  `aiia-offline-v4`. Without that, installed browsers would keep showing the old page. A new
  module checks these colours, the status line and the product name of the offline page. It
  also ties the digest of `offline.html` to the cache name, so changing the page without a new
  name fails. The runtime test of the service worker now reads the cache name from the script
  instead of repeating it. The two dark empty-page README shots were retaken. 8 checks fail on
  the old files, and 6 one-point mutants are all killed.
- The offline page speaks the language the page last showed (R996). The offline page already
  followed the page's theme, but for the language it only looked at the browser. With
  `language = "zh-CN"` in the configuration and an English browser, the page was in Chinese and
  the offline page in English. The offline page usually comes from the service worker's cache,
  so it cannot ask the server. Instead, `setLang` of the page's `i18n.js` now writes the
  language it settled on to `localStorage['aiia-page-language']`. The offline page uses that
  value when it is one of its three languages, and falls back to the browser otherwise.
  `OFFLINE_CACHE_NAME` goes to `aiia-offline-v5`. A new module runs the page's `i18n.js` and
  the offline page's script in Node: 5 of its 8 tests fail on the old files, and 5 one-point
  mutants are all killed.
- The documentation describes typing-hold the way it works (R997). The README said that the
  countdown extends while you type and "never fires mid-input" (Chinese: 归零也绝不打断), and
  the architecture guides said the same, next to the cap. What R883 does:
  - While a key was pressed within the last 10 seconds and 15 or fewer seconds are left, the
    page or the panel adds 60 seconds, and holds at zero instead of submitting.
  - This happens at most 30 times per question (`COUNTDOWN_TYPING_EXTENDS_MAX`), apart from
    the 3 manual extensions.
  - Once the server refuses, both front ends submit what has been typed.

  The READMEs and the architecture guides now say so, and the configuration guide gives the
  numbers. A new module ties these passages to the constants of the server, the page and the
  panel, and keeps the absolute wording out. 7 checks fail on the old documents, and 6
  one-point mutants are all killed.
- `header_label` is described as what it is: the short name of the task's tab (R998). Since
  R699 / R700, the web page and the VS Code panel use it as the tab's name, with the full ID
  in the tab's tooltip. The "chip" above the prompt is hidden by CSS on both. Several texts
  still described the chip:
  - the tool description the agent reads ("rendered above the prompt in the task pane",
    "no chip is shown");
  - the README ("context chips");
  - the example and "UX result" of `docs/mcp_tools`;
  - the parameter table and sequence diagram of the architecture guides.

  They now say "tab name; the tab shows the task ID when it is omitted". A new module ties the
  description and the six documents to the code that names the tabs. 14 checks fail on the
  old wording, and 4 one-point mutants are all killed.
- The hidden header chip is gone from the page and the panel (R999). R699 / R700 retired the
  row above the prompt, but only hid it. The page kept its `#task-header-chip` inside the
  hidden `.header-info-container`, and the panel kept a `#taskHeaderChip` whose rule was
  `display: none`. Both sides still updated them on every task switch through
  `updateHeaderChip`, and that left-over code is what kept "chip" alive in the descriptions
  R998 corrected. The markup, the CSS rules and `updateHeaderChip` are removed on both sides,
  along with the stubs that test harnesses kept for it. The tests that pinned the chip
  (mining-3, R691, R695, R896) now check that the tab is named after `header_label` and that
  no chip is left; R901's model of the panel's DOM no longer has one. In a real browser,
  switching between three tasks raised no error. These checks fail on the old code in 6
  places. The README's count of subtests becomes "2,100+", because R233 found the old
  "1,900+" more than 200 behind.
- The rest of the retired header row is gone from the page (R1000). Besides the chip, the
  hidden `.header-info-container` held the task ID and a countdown text. Every second,
  `updateCountdownDisplay` still wrote the time into that `display: none` element, and every
  task switch wrote the ID into it. Removed:
  - the markup of the row, together with its `page.taskLabel` text in three languages;
  - its CSS, including `.countdown-text` in the light theme's text-colour rule;
  - `updateCountdownDisplay` and its three calls, and the two task-ID writers;
  - `window.remainingSeconds`, which only that function read.

  The tab ring is the countdown's only display, as R700 decided, and its title still comes
  from `page.countdown`. The tests that pinned the hidden row (R546, R695, R696, R709) now
  check that it is gone; they fail on the old code in 6 places. In a real browser the rings
  kept counting down, switching between three tasks raised no error, and the page looked the
  same.
- Status messages and the other red and green texts reach WCAG AA and take their colours from
  the tokens (R1001). The page's status message (saved, submit failed, image errors), the
  config file path's status line and "Clear all images" used fixed iOS colours: green
  #34c759 and red #ff453a. When cycle-2 (R257b) raised the status colours to AA, it changed
  the tokens, and these rules never used them. Measured in the browser:
  - light theme: success 1.98:1, error 2.93:1;
  - dark theme: error 3.68:1;
  - "Clear all images" showed dark text on its red tint in the light theme, because the light
    theme's rule for every button outranks it.

  Earlier scans had missed these because the message text sits directly on the scanned
  element. Success now uses `--success-500`. Errors use `--error-500` (#b03d38) in the light
  theme and a new `--error-300` (#fca5a5) in the dark theme, because #f87171 on the red tint
  is about 4.2:1. The settings close button's hover icon uses `--error-500`. No iOS colour is
  left in `main.css`. A new module checks every kind of status message on both pages, the
  path status and the clear button (also hovered), in both themes, with the R992 resolver.
  19 checks fail on the old CSS, and 4 one-point mutants are all killed.
- Code in the VS Code panel is readable in light themes (R1002). The panel's code blocks take
  the editor background of the VS Code theme, but their token colours come from the dark
  okaidia theme of `prism.min.css`, and the panel had no colours of its own for light themes.
  Rendered with Light+ values:
  - punctuation and operators were #f8f8f2 on white (1.07:1, all but invisible);
  - functions were 1.42:1, strings 1.55:1, keywords 1.65:1, numbers 2.84:1, comments 3.19:1
    and properties 3.79:1;
  - every glyph had a dark `text-shadow`.

  In the dark themes, properties (#f92672) were 4.4:1 on Dark+. Under `body.vscode-light` and
  `body.vscode-high-contrast-light`, the panel now uses the web page's light token colours
  (R992) and no shadow. Properties become #ff6188 in the dark themes, as on the web page. A
  new module resolves the panel's own `prism.min.css` and `webview.css` with the R992 resolver
  against the editor backgrounds of Light+, Quiet Light and Solarized Light, and of Dark+,
  Dark Modern, Monokai and High Contrast. Every token that the panel colours and its Prism can
  produce reaches 4.5:1 in every one of them. 178 checks fail on the old CSS, and 4 one-point
  mutants are all killed.
- Saving the config no longer overwrites an edit made to the file by hand or by another
  process (R1003). The agent keeps the config in memory and writes it 3 s after a change. The
  file watcher looks at the file every 2 s; when the file changed, it loads it and drops what was
  not saved yet ("the external edit wins", R876). The save itself never looked at the file: it
  wrote the in-memory config onto the text this process had last read. When the save came first,
  a hand edit made in the last two seconds, or a setting saved by another process on the same
  file, was overwritten with the old copy, comments included. A process that exited with an old
  copy did the same to a change saved a moment before. The network-security save (API token
  rotation, the access-control settings) did it every time: it patched its section into the text
  it had last read. A hand edit to any other section that the watcher had not loaded yet was
  reverted, and a file that was empty at load and filled in by hand afterwards was written back
  empty. In a probe, a page setting waiting to be saved overwrote a hand edit, the
  network-security save put `sound_volume = 33` back to 80, and a second process that exited
  without changes of its own undid the first one's saved `bark_url`. Both saves now compare the
  file with what this process last read or wrote:
  - the debounced save and the save at exit write nothing when the file changed, and load it
    instead; the file watcher still sees the change and tells the other components;
  - the network-security save loads the file first and then changes only its own section, all
    inside the lock;
  - a file that no longer parses is refused, as at load time (R783).

  The comparison is by content, so a touched file, a BOM, CRLF line endings and a deleted file
  are not edits. A test that expected the network-security save to replace a file that had
  become invalid JSON with only its own section now expects the refusal, and the two R119 tests
  that call the save on a bare host give that host a lock. A new module of 25 tests: 18 fail on
  the old code, the other 7 are controls; 11 one-point mutants are all caught.
- A JSON config file keeps its `network_security` section when the agent saves it (R1004). The
  in-memory config never holds that section; it is read from the file when it is needed. A TOML
  save writes into the text it last read, so the section stays, but the JSON save wrote only the
  in-memory config. Every save of a JSON config file removed the API token, the allowed networks,
  the blocked addresses and the access-control switch from the file: a setting changed on the
  page, a language switch, even a process that exited without changes (the text without the
  section never equals the file, so the save at exit always wrote). The next read fell back to
  the defaults (loopback only, no token), so remote access stopped working. JSON is used only
  when the config path is given explicitly; an auto-discovered `config.json` is migrated to TOML.
  The JSON save now carries the section over from the text this process last read or wrote, as
  it was written and in its place; a file without the section does not get one. A new module of
  8 tests: 6 fail on the old code, the other 2 are controls; 5 one-point mutants are all caught.
- A process that changed nothing leaves the config file alone when it exits (R1005). Every
  process (the MCP server, the Web UI) saved the config at exit. R751 skipped that write when the
  text equalled the file, but the text is the file plus the defaults it lacks: for a short
  hand-written config, or a config from an older version without the keys added since, it
  always differed. A three-line hand-written file came back with fifty lines of defaults the
  first time a process exited, the other processes reloaded it, and the Web UI announced a
  configuration change nobody had made. The exit now writes only what was waiting to be saved:
  a change from the page or the API whose 3 s delay had not run out. `force_save()` and a save
  from the page still write every setting, defaults included. The configuration guide described
  the write-back at exit as expected (R795's note); it now says the exit writes only a change
  that was not saved yet. The R795 test that looked for the write-back in the file after a real
  process exited now checks that the file is as the user wrote it, and the R1003 test of a
  process exiting with an old copy gives that process a change of its own, since an exit without
  one no longer saves. A new module of 13 tests: 7 fail on the old code and docs, the other 6
  are controls; 4 one-point mutants are all caught.
- `POST /api/tasks` refuses task IDs that the page and the VS Code panel cannot address
  (R1006). The MCP server makes every ID it uses (a cleaned project name, `-` and a UUID), but the
  route took any non-blank string from any client that can reach the API. The page and the panel
  ask for a task at `/api/tasks/<encoded id>/…`:
  - a task called `a/b` was created and then answered 404 to its details, its answer and its
    closing, because the server decodes `%2F` before it picks the route: a question nobody could
    answer or remove, kept across restarts and taking one of the ten places of the queue;
  - `.` and `..` are not encoded, and a browser resolves them as path steps: the answer to a task
    called `..` went to `/api/submit`, which gives an answer without a task to the active task,
    so it reached another question;
  - a 100 000-character ID was created, and no URL could name it.

  The route now answers 400 for `.`, `..`, an ID with `/` or a control character, and one longer
  than 512 characters, and says which. Every other ID is taken as before, and every ID it takes
  can be reached from the page. Found by a malformed-input sweep of 16 of the 20 mutating routes
  against a real Web UI (about 3,200 requests; apart from this, no 5xx and no logged error); the
  two that send real notifications, the one that opens an editor and the one that stops the
  server were left out. A new module of 41 tests: 25 fail on the old code, the other 16 are
  controls; 7 one-point mutants are all caught.
- An answered question no longer takes one of the ten places of the queue (R1009). An answered
  task stays in the queue until the cleanup removes it (10 s after the answer; the cleanup
  thread looks every 5 s), so that the MCP server can still fetch the answer, while the page and
  the VS Code panel no longer show it. For those 10 to 15 s it counted against the ten places: with several agents asking at once, a new question could be
  refused as "queue full" while the user saw fewer than ten questions, and the AI got an error.
  Only unanswered questions count now. An answer frees its place at once; the answered task stays
  until the cleanup, with its answer, and its ID stays taken; ten unanswered questions still
  refuse the eleventh. In the counts, `total` can be above `max` while answers wait. The R911
  promise "the queue never holds more than `max_tasks`" now says unanswered tasks, and its model
  follows. A new module of 8 tests: 6 fail on the old code, the other 2 are controls; 3 one-point
  mutants are all caught.
- Two extension-host tests no longer fail at random (R1010). In one gate run the test window had
  the AI Intervention Agent view open (the extension was activated by `onView`, not by the
  tests, against what R927 assumes), so the panel's page was running too: it followed
  `serverUrl` to each fake Web UI, opened its own stream and polled the task list with its own
  back-off. The tests counted every request, so the two back-off tests saw two streams each time
  (8 openings in 12 s instead of at most 6; 6 instead of 5), while the host itself backed off
  exactly as it should. Opening the panel before the tests made them fail every time, and the
  agent of each request showed the second stream was the panel's browser page. The three host
  tests that point the real extension at a fake Web UI now close the side bar first (the page of
  a closed panel is disposed, so the host polls at the pace of a hidden panel) and count only
  requests without a browser user agent; the panel's requests are counted apart and named in the
  failure text. With the panel forced open, all 153 tests pass.
- No client announces a question that was already answered when it first saw it (R1011). A
  question can be answered before a client reads it: from another client, or by its countdown.
  For that client the task is `completed` the first time it appears. R925 and R926 left such
  tasks out of the first list after an outage; in every other list the page, the VS Code panel
  and the extension host announced every task they had not seen before, the answered one too.
  The page counted it in "N new requests" and, when it was the only one, put its first words
  into the notification; the panel passed it to its notification; in a real extension host, a
  `completed` task that appeared once tracking had started made the host call
  `dispatchNewTaskNotification`. The user opened the notification and found nothing to answer.
  A task that is `completed` when a client first sees it is now not announced, in any list, and
  not counted; a question announced while open and answered later is announced once. Open
  questions, the count for several, the baseline of a first list and the first list after an
  outage are as before. The panel's helper loses its `openTasksOnly` argument, the exception for
  the first list. A new module of 23 tests: 16 fail on the old code, the other 7 are controls;
  one test in a real extension host fails on the old condition; 8 one-point mutants are all
  caught. R925, R531 and R606 pinned the old rule and now state the new one.
- `http://[::]:8080` as the extension's `serverUrl` becomes `localhost`, as `0.0.0.0` does
  (R1012). The extension replaces a listening address with `localhost`: `0.0.0.0` and `::` are
  addresses a server listens on, not ones a client connects to. The check for the IPv6 form
  compared the host name with `::`, but `URL` reports an IPv6 host with its brackets, `[::]`, so
  it never matched and `http://[::]:8080` was used as written. It is compared with `[::]` now, and
  so are the spellings `URL` turns into it (`[0:0:0:0:0:0:0:0]`, `[::0]`). The function moved to
  its own module, `server-url.ts`, and has its first tests: 4 tests, one of them for the listening
  addresses in 11 spellings; it fails on the old comparison at `http://[::]:8080`, and 8 of 9
  one-point mutants are caught (the ninth drops a `.toLowerCase()` that changes nothing, since
  `URL` lowercases the host itself). A check in `extension.test.js` matched the source text
  `host === "::"`, which kept the dead comparison in place; it now checks that the configured
  value goes through the function.
- A long question ends in an ellipsis in the notifications of the VS Code panel and the extension
  host, as it does on the page (R1013). `GET /api/tasks` keeps the first 100 characters of every
  prompt, and the page reads a prompt of that length as cut by the sender and ends its words in an
  ellipsis (R831); the push the server sends does the same. The panel and the host cut the words
  of a notification at 120 characters and ended only longer words in an ellipsis, which the list
  never delivers: a question of 300 characters reached the editor and the macOS desktop as its
  first 100 characters, with nothing to say that more had been asked. They now say a prompt as the
  page does: 100 characters counted by code point (a surrogate pair is never split), an ellipsis
  when the words were cut or the prompt has the length the list keeps, white space collapsed,
  nothing to say for a blank prompt. The host also names a request whose prompt is not text; it
  used to drop that notification. One table of 15 prompts goes through the host, the panel and
  the page's own function, so the three cannot drift apart without a test failing (4 of the 5
  tests fail on the old code, the page is the control; 14 one-point mutants of the host and the
  panel are all caught). A new module of 10 tests pins what no client can see: at the real route
  the list keeps 100 code points of a prompt, and the number in each client is that one (1 test
  fails on the old code, 9 are controls; 5 one-point mutants are all caught).
- A Bark push that fails is retried also when the web and sound channels are on (R1014).
  `retry_count` and `retry_delay` did nothing for it in the default configuration. The notification
  manager retried a notification only when every channel had failed, and counted it as delivered as
  soon as one channel had succeeded. The web and sound channels write the data a page would show or
  play into the event's metadata, nothing in the project reads that, and they cannot fail, so with
  both on, which is the default, a Bark push that failed was tried once, counted as delivered and
  never tried again, and neither `events_failed` nor `delivery_success_rate` showed it. With a Bark
  that always failed and `retry_count = 3`, Bark alone was tried 4 times and the event failed; with
  sound or web beside it, once, and the event was delivered. Bark and the system notification now
  decide whether a notification was delivered (web and sound only when neither was asked for), and a
  channel that did not get through is retried on its own: one that sent is not sent again, so a
  retry of Bark does not show the desktop banner a second time. A channel that raised, or had not
  answered when the wait ended, counts as not sent. Bark failing on every try beside a system
  notification that went out leaves the notification delivered, and the log names the channel that
  never got through. `config.toml.default` and the configuration guides say that `retry_count`
  covers Bark and the system notification. A new module of 13 tests: 10 fail on the old code, the
  other 3 are controls; 16 one-point mutants are all caught.
- A Web UI process that exits while it is being started is reported at once, with its exit code
  (R1015). `start_web_service` waited 15 seconds for `/api/health` whatever became of the process
  it had started. A process that died (an import error, a port taken between the pre-flight check
  and the bind, a crash while the app was built) could never answer, so the call failed after
  15.2 seconds with "Web 服务启动超时 (15秒)，请检查端口 N 是否被占用" (measured with a Web UI
  script that exits at once): a hint about the port, while the reason sat in `logs/web_ui.log`,
  a file the message never named. The AI passes that message on as the reason it stops calling, so
  the user was sent looking at the port. The wait loop now looks at the process after every health
  check that fails. A process that has exited ends the wait; one last health check still decides,
  because with two MCP servers starting together the Web UI that answers may be the other one's
  (the log says so instead of announcing a start); and when nothing answers, the call fails with
  `ServiceUnavailableError(code="process_exited")`, which names the exit code and the log file (no
  file when the log could not be written). The same script is now reported after 0.2 seconds. A
  process that is alive but never answers is still the 15 second timeout. A new module of 14 tests:
  10 fail on the old code, the other 4 are controls; 16 one-point mutants are all caught. Three tests
  in `tests/test_server_functions.py` that used a bare mock as a live process now set its `poll()`
  to `None`, and a mock that stands for a live process is now terminated and waited for like a real
  one: the manager waits for the port of a process it has terminated to be released by connecting
  to it again and again, and with `time.sleep` mocked and something listening on port 8080 (the
  usual state of a development machine) that wait made some 16,000 connections a second, used up
  the loopback ports, and failed the tests that were running at the same time. The tests that end
  in a failed start now stub that wait, and the one named for a failing cleanup now makes the
  cleanup fail (it never had).
- A transparent WebP is still transparent after the page and the VS Code panel have compressed it
  (R1016). Both draw an image on a canvas before they export it, and created that canvas with an
  alpha channel for PNG only. A canvas without one starts out black, so every transparent pixel
  drawn on it became black: a WebP sticker, or a screenshot with its background cut out, reached
  the agent as a picture on a black background, although a WebP is exported as a WebP and can carry
  the transparency (a PNG always kept it). Measured in Chromium through the real upload of the
  page, with an 800 x 600 WebP whose corners are transparent: the corner pixel of what the page
  keeps for the answer was `[0,0,0,255]` before and is `[0,0,0,0]` now (the same for the panel's
  `compressImageToDataURL`), and the image the server stores for the answer is an RGBA WebP with
  those corners transparent. JPEG and BMP cannot carry transparency and keep their opaque canvas.
  A WebP without any transparent pixel comes out at exactly the same size as before (21,372
  bytes for the one measured). A new module of 8 tests (the page and the panel each: a WebP asks
  for an alpha channel, and three controls for PNG, JPEG and BMP): the two WebP tests fail on the
  old code; 10 one-point mutants are all caught.
- A task whose countdown is switched off no longer has a countdown ring on its tab (R1017). A task
  made with `auto_resubmit_timeout: 0` has no countdown: the server never auto-resubmits it, and
  the page starts none for it (`loadTaskDetails`, the added-task path and the list pass all read a
  timeout that is a number and not positive as off). `createTaskTab` did not read it: every tab of
  a task that was not completed got a ring, so with the countdown off each tab showed a small ring
  with a `0` in the middle and, when hovered, the tooltip "0 秒后自动重调" ("0 seconds until
  auto-resubmit"), a promise of a resubmit that never comes (seen on the real page in Chromium: a
  21 x 21 px ring reading 0 on every tab of a task made with `auto_resubmit_timeout: 0`; with the
  change, the same page shows no ring on those tabs, and the tab of a task with a 120 second
  countdown keeps its ring, reading 110 a few seconds in). The tooltip of such a ring was also the
  one string that a pseudo-locale sweep of the page still found in the old language after a
  language switch, because a ring that never ticks is never rewritten (a running ring writes its
  tooltip every second). The VS Code panel has always drawn its tab countdown only for a positive
  timeout; the page now does the same, so a tab has a ring exactly when a countdown runs for it.
  A new module of 15 tests (the real `createTaskTab` in a node vm): 6 fail on the old code, the
  other 9 are controls (a running countdown, a task in the background, one that has run out and
  still reads 0, a one-second countdown, a missing and a `null` timeout, a ring that reads a
  countdown already running, a completed task, and the panel's own rule); 11 one-point mutants are
  all caught.
- The language box in the settings panel shows the language preference that is saved (R1018).
  `updateUI()` runs every time the panel is opened, and it set the box from `window.AIIA_CONFIG_LANG`,
  the value the template wrote into the page when it was loaded, and for `auto` it put the language
  the page had resolved to. Measured on the real page in Chromium: a page switched from 简体中文 to
  English (the server saved `en`, the whole page was English) showed 简体中文 in the box after the
  panel was closed and opened again, and a saved `auto` was never shown: after a reload the box read
  简体中文, so "自动检测" could not be seen as the setting in force, and the language the box showed
  could not be pinned (choosing it fired no `change`, because the value did not change). The box now
  shows the saved preference, `auto` included. `_handleLanguageSelectChange` keeps
  `AIIA_CONFIG_LANG` current at the point where the choice is queued for saving, which only a
  selection that is still the newest reaches: one that a newer selection has overtaken never becomes
  the preference, and a switch that could not be applied leaves the preference as it was. A saved
  value that the box does not offer (a hand-edited config file; a real `<select>` shows nothing for
  it) gives way to the language the page shows, and to `auto` if that is not offered either. With the
  change the same page shows English after the switch, "自动检测" for a saved `auto` before and after
  a reload, and choosing 简体中文 from there is saved as `zh-CN`. One visible difference follows: a
  default configuration (`auto`) shows "自动检测" the first time the panel is opened, where it showed
  the resolved language. A new module of 16 tests (the real `settings-manager.js` in a node vm, with
  a `<select>` that shows nothing for a value it does not offer): 9 fail on the old code, the other
  7 are controls (a saved language, a language the page does not show, a box without an option
  list, a switch that could not be applied, and the call that saves the choice); 12 one-point
  mutants are all caught.
- Picking pictures shows that something is happening, and a batch of which nothing could be added
  says why (R1019). On the page of the Web UI, `addImageToList` puts a placeholder with a spinner
  into the strip, but the strip (`#image-preview-container`) was brought up only by
  `updateImagePreviewVisibility()`, which an upload called when the whole batch was finished (the
  end of `handleFileUpload`), so for the second or more that shrinking a large photo takes, and for
  several seconds with ten of them, the spinner sat in a hidden container and a picked file looked
  as if nothing had happened. Measured on the real
  page in Chromium with a 4032 px photo: the strip was `display: none` until the picture was done;
  it is `display: block` 9 ms after the picture is picked. The strip is now shown as soon as the
  placeholder is in it; a refused picture never shows it, and a picture that cannot be processed
  takes it away again when it was the only one. The placeholder itself had been drawn for the dark
  theme only (a white tile, a near-white label, a white ring), so on the light card the label was
  1.02:1 and the ring 1.01:1, and all that showed was a small orange arc; the light theme now has
  its own tile, a label of 6.05:1 (WCAG AA asks for 4.5:1) and a ring of 1.4:1, and the dark theme
  is unchanged. Second, every refused picture shows its reason for an instant and the summary then
  replaces it, so five PDFs, or a full gallery, ended in the same unexplained "Processed: 0/5 files
  successful". `addImageToList` now remembers why it refused each file, by file (a `WeakMap`
  replacing the module variable `_lastImageFailureReason`, so uploads that overlap cannot mix up
  their reasons), and a batch of which nothing was added names the distinct reasons, at most three,
  in the order of the files, with an ellipsis after the third: the new message `status.batchFailed`
  ("None of the {{total}} files could be added: {{reasons}}", in English, 简体中文 and 繁體中文). A
  batch with at least one picture added keeps "Processed: n/m", and so does a batch that was only
  cancelled, which has no reason to give. A single file works as before (R736, R950), now from the
  same per-file reasons. Checked on the real page: five files that cannot be added gave "5 个文件都没能添加：
  不支持的文件格式：text/plain; 不支持的文件格式：image/svg+xml; 文件太小（0 字节），可能为空或已损坏; …", and
  3 files for a full gallery gave "3 个文件都没能添加：最多只能上传 10 张图片". A new module of 30 tests
  (the real `image-upload.js` in a node vm, with a strip that records every state it takes, and the
  colours of `main.css` worked out for each theme as R979 does): 19 fail on the old code, the other
  11 are controls (a refused picture that never shows the strip, a batch with one picture added, a
  batch that was only cancelled, a file picked again, the dark theme, the orange arc); 30 one-point
  mutants (22 in `image-upload.js`, 8 in `main.css`) are all caught.
- The text of an answer reaches the agent with `\n` line breaks only (R1020). A browser encodes
  every line break of a text field in a `multipart/form-data` body as CR LF (Node's `fetch` does
  the same), and the page and the VS Code panel both post their answer as `FormData`, while the
  text area itself holds `\n`. An answer typed on two lines therefore arrived at
  `POST /api/tasks/<id>/submit` as `first line\r\nsecond line`, was stored like that and was handed
  to the agent like that: the block the agent reads had the server's own line breaks in `\n`
  (`选择的选项:\n- a`, the blank line between the parts) and the user's in `\r\n`, and the carriage
  returns followed the text into the files the agent writes, the regular expressions it runs and
  the commit messages it makes. Measured on the real page in Chromium: `line one`, `line two`, an
  empty line and `line four` typed into the box were stored by the old server as
  `"line one\r\nline two\r\n\r\nline four"` and by the new one as `"line one\nline two\n\nline four"`
  (the page itself trims the text first, which is why the trailing spaces are gone in both). The
  server now turns CR LF and a lone CR into `\n` where it takes the text in: one helper,
  `normalize_line_breaks` in `web_ui_routes/_request_body.py`, used by `POST /api/tasks/<id>/submit`
  and by the three ways `POST /api/submit` reads the text (a form with files, a form without, a
  JSON object, also under its old name `user_input`). Nothing else about the text changes: the task
  route still does not trim it and the legacy route still does (after the line breaks are turned),
  the other Unicode line separators (U+2028, U+2029, U+0085, VT, FF) are left alone, and the
  pictures and the ticks are not touched. Checked as well with Node's `fetch` and `FormData`, which
  is how the extension host talks to the server (CR LF on the wire, `\n` stored), and with `curl` on
  each of the three legacy readings (a form with an image kept its image). A new module of 41 tests
  (the Flask routes in process, sent the bytes a browser sends; `parse_structured_response` on the
  stored answer; the helper against a regular expression for every text of up to seven characters
  from CR, LF, a letter and a space): 31 fail on the old code (14 of them only because the helper is
  not there), the other 10 are controls (a text with no CR, the other line separators, the layout of
  the block the agent reads, the picture and the ticks, the task route not trimming, the legacy
  route trimming); 17 one-point mutants are all caught.
- A picture that was shrunk is still recognised as already added when it is picked again (R1021).
  On the page of the Web UI `addImageToList` refuses a file that is already in the strip (same
  name, size and date), but the `size` of an item is replaced by the size of the shrunk picture
  once that is ready, and the comparison looked at it: a picture picked again after it had been
  shrunk, which every large photo is, was not seen to be the same file and went in a second time
  (picked again while it was still being shrunk, the placeholder still had the original size and
  the second one was refused, so whether it worked depended on how long the shrinking took).
  Measured on the real page in Chromium with the old code: a 9,017,503-byte photo picked twice
  gave two items of 226,968 bytes; with the change the second pick is refused with "该图片已经添加过了"
  and the list keeps one item. The other way round, a different file with the same name and date
  whose size happens to be the size an earlier picture was shrunk to was refused as a duplicate;
  it is added now. The item remembers the size of the file as it was picked (`originalSize`) and
  the check compares that one, falling back to `size` for an item that has none; what the
  thumbnail shows (the size that will be sent) is unchanged. A new module of 12 tests (the real
  `image-upload.js` in a node vm, with a compression stand-in that returns a picture of a chosen
  size): 3 fail on the old code, the other 9 are controls (picked again while still being shrunk,
  a picture that needed no shrinking, another date, size or name, the same file twice in one pick,
  a picture removed and picked again, the size shown, an item without the original size); 11
  one-point mutants are all caught.
- The custom notification sound can be uploaded, is kept across visits and is the sound a new
  request plays (R1022). Settings has an "Upload audio" control under the name "Custom notification
  sound", and none of it worked in a browser: `saveCustomSoundFromFile` read the chosen file into a
  `data:` URI and then `fetch`-ed that URI to get the bytes back for a trial decode, and
  `loadCustomSoundFromStorage` did the same for the copy in `localStorage`. A `fetch` is a
  connection and the page's Content-Security-Policy says `connect-src 'self'`, so the browser
  refused it and the `catch` reported "无法解码此音频文件。" for every file, a good WAV included
  (real Chromium on a throw-away server: the violation was reported, nothing was kept, and decoding
  the same bytes taken out of the data URI by hand worked on the same page). No test could tell,
  because each of them stubbed `fetch` to always succeed. The bytes now come out of the data URI
  itself (`customSoundBytes`, with `atob`), no connection is made and the policy is unchanged
  (`connect-src` stays `'self'`). Second, a sound that was in place was not the one a new request
  played: `notifyNewTasks` asked for `playSound('default')`, the built-in chime, while "Test" and an
  ordinary notification ask for no sound by name and get the custom one (real Chromium with a
  custom buffer in place: a new request played `default`, the test notification `custom`). It asks
  for no sound by name now; `playSound('default')` still means the built-in sound, and without an
  upload the built-in sound still plays. Checked on the real page: a file that is not audio, one
  longer than 30 seconds and one larger than 700 KB are each refused with their own message and
  leave the sound that was already kept alone, 30 seconds exactly is taken, the kept sound is
  loaded again on a new visit, a new request (through the page's own `showNewTaskNotification`),
  the test notification and the Test button play the custom sound, Remove brings the built-in sound
  back, and no policy violation was reported in any of it. A new module of 33 tests (the real
  `notification-manager.js` in a node vm; `fetch` refuses what the page's real `connect-src`
  refuses; the audio stand-in only decodes bytes that start with `RIFF`, insists on an
  `ArrayBuffer` and records which buffer is started): 17 fail on the old code, the other 16 are
  controls (a file that is not audio, text that is not a sound, no custom sound, sound off or muted,
  an ordinary notification, a sound asked for by name, Remove); 17 one-point mutants are all
  caught. The harness of R963 now gets the page's `atob` and no longer stubs `fetch`.
- The connection pill in the header of the Web UI says what is wrong, in the colour of what is
  wrong (R1023). The pill is drawn only while the live-update stream is down (`reconnecting`, then
  `disconnected`), and its words were the label of the connected state, `Live` ("实时"), in both:
  the badge that told you the stream was gone said "Live". The tooltip and the screen-reader name,
  which `_setSseStatus` did keep current, said the right thing (real Chromium on a throw-away
  server, language changed through the Settings box: `disconnected` in English showed `Live` under
  the tooltip "Disconnected — retrying automatically"). The colours were wrong as well: the dot and
  the words are `span`s and the light theme has a catch-all
  `[data-theme="light"] span { color: var(--text-primary) }` that beats the colour they would
  inherit from the pill, so in the light theme both came out black in every state, and in the dark
  theme the hand-made amber and red were 3.74:1 and 2.94:1 on their own tint (AA asks 4.5:1;
  resolved through the cascade, and 3.74:1 measured in the browser). The words are now `Live`,
  `Reconnecting…` and `Offline` ("实时", "正在重连…", "已断开"; "即時", "正在重新連線…", "已中斷"):
  `_setSseStatus` writes them together with the `data-i18n` key of the state, so a change of
  language translates the words that belong to the state the pill is in (checked through the real
  language box, in all three languages, with the pill shown). Reconnecting reuses
  `page.sseStatus.reconnecting`, offline has a new short string, `page.sseStatus.labelDisconnected`,
  in the three locale files, and a translation that is missing or empty falls back to English.
  The colours are the theme's own (`--warning-500` on `--warning-bg`; `--error-300` in the dark
  theme and `--error-500` in the light one, on `--error-bg`) and the dot and the words take the
  colour of the pill: amber 5.20:1 in both themes, red 6.22:1 in the dark theme and 4.51:1 in the
  light one. Longer words must not break the header of a phone, so the pill no longer wraps or
  shrinks (`white-space: nowrap`, `flex-shrink: 0`; the old two-character label, "实时" or "即時",
  broke into two lines inside its 24 px pill at 390, 360 and 320 px), and at 480 px and below it is
  a little tighter (padding 4px 8px) and the words of the reconnecting state, which lasts a few
  seconds, are taken out of the flow without being taken from the screen reader (a one-pixel
  clipped box, not `display: none`): the pulsing dot stays, in a 24 px circle. `Offline` keeps its
  words. Measured in Chromium at 390, 360 and 320 px in the three languages, the header is never
  taller than it was with the old pill (at 390 px 64 px high while reconnecting where it was 77 px,
  77 px when offline as before; at 320 px 77 px while reconnecting where it was 103 px), the words
  never break and nothing overflows sideways. A real stop and start of the server gave the pill
  hidden, then `正在重连…` within a second of the stop, `已断开` about seven seconds later, and the
  pill hidden again once the restarted server was up. A new module of 79 tests (the real
  `_setSseStatus` in a node vm over the real locale files; the cascade resolver of R992 for the
  colours; the phone rules read from the stylesheet): 44 fail on the old code, the other 35 are
  controls (the long description in the tooltip and the aria label, a page without the words
  element, the strings that already existed, `Live` while connected, the words of `Offline` on a
  phone); 35 one-point mutants are all caught.
- The volume row of the Settings panel no longer squeezes its title on a phone (R1024). The row was
  one flex line, `title | slider | value`; a range input cannot be made narrower than the 129 px the
  browser gives it and the title had `flex: 1` (a basis of zero), so the title got what was left.
  Measured in Chromium on a throw-away server with the panel open: at 390 px the title was 53 px
  wide and broke into two lines (in English "Volume" did not fit in its 56 px and the row
  overflowed sideways), at 360 px the Chinese title "音量调节" was 23 px wide on four lines of one
  character each, and at 320 px it was 16 px wide and the value "80%" was cut off to "8". A
  breakpoint would only have moved the problem (the panel is 85 % of the screen between 481 and
  768 px and the whole screen below, so the row is narrower at 520 px, 305 px, than at 480 px,
  378 px, and a longer translation needs more room again), so the row wraps by itself: the title
  and the slider with its value each ask for a width of their own (`flex: 1 1 14rem`), and when the
  two do not fit side by side the slider and its value move to a line below the title. An item of
  a wrapping line is only made narrower than its basis when it is alone on its line, so the title
  is never squeezed. The slider and its value now sit in one wrapper, `span.volume-control`
  (the page script finds them by `#sound-volume` and `.volume-value`, which are unchanged), so that
  a wrap cannot part them (without the wrapper the value could be left alone on a line); the row
  carries `has-slider`, and the slider has no margin on its left, so it lines up with the title
  when it has a line of its own. Measured again at 1280, 768, 520, 480,
  390, 360 and 320 px in English, 简体中文 and 繁體中文: the title is one line everywhere, the
  slider is at least 152 px wide and nothing overflows; the row is one line from 768 px up and two
  below that (59 px high at 520 px, 70 px at 480 px and below, where the slider keeps its 44 px
  touch height). A new module of 17 tests (the page template parsed as a tree, the stylesheet): 13
  fail on the old code, the other 4 are controls (the slider is still inside the label, the ids and
  classes the script uses, no other row wraps, the value keeps its box); 20 one-point mutants are
  all caught.
- The strip of chosen pictures under the answer box is drawn for the light theme too (R1025). The
  strip (the container with the count and "Clear all", and for each picture a tile with a caption and
  a remove button) had been drawn with layers of translucent white and a near-white caption, for the
  dark theme only. In the light theme, resolved through the cascade and read in Chromium on a
  throw-away server with a white, a colourful and a dark picture: the caption was `#f5f5f7` on a 30 %
  black layer over a white tile, 2.02:1 (AA asks 4.5:1; the dark theme has 12.1:1); the remove button
  is a `button`, so the light theme's catch-all text colour for buttons (`var(--text-primary)`)
  beat its white glyph and made it dark on the button's own dark disc, 3.87:1 over a white picture,
  1.61:1 over a grey one and 1.14:1 over a dark one, where the "×" was simply not there; and the
  frame of the container, the line under its header and the border of each tile were white at 10 to
  12 %, 1.01:1 on the light card: a white screenshot had no edge, the header had no line, and the
  panel and the tiles were 1.003:1 and 1.002:1 from the surface under them, so the strip did not
  read as a panel at all. The light theme now has rules of its own, all under `[data-theme="light"]`:
  the panel is a raised surface (`--bg-elevated`, the theme's white, as the dark theme's panel is
  lighter than its card) with a frame (`--border-primary`) and the theme's small shadow, the header
  has its line, a tile is a cream surface (`--bg-secondary`) with the same frame, the caption is
  `--text-secondary` on a 5 % dark layer, the "×" is white again, and the hovered button is the
  theme's own red (`--error-500`) with a glow of the same colour (the orange-red glow of the dark
  theme would have sat round a dark-red disc). Resolved through the cascade: caption 6.02:1; "×"
  4.76:1, 11.44:1 and 21.0:1 over a white, a grey and a black picture (the same numbers as in the
  dark theme) and 5.88:1 when hovered (the dark theme's 3.41:1 is as it was); frame of the panel
  1.22:1, line under the header 1.29:1, frame of a tile 1.34:1 (and the same against a white
  picture, which now has an edge); the panel and the tiles are 1.05:1 from the surface under them.
  A darker panel (`--bg-tertiary`) was tried first and dropped: the "Clear all" button is a tint
  of red over whatever lies under it, and on that panel it fell to 4.34:1 when hovered, which the
  contrast test of R1001 caught; on the white panel it is 5.18:1 at rest and 4.86:1 hovered, a
  little better than before (4.95:1 and 4.65:1). The dark theme is untouched and pinned to its
  numbers (within 1 %), so that a rule written for the light theme cannot leak into it. Looked at
  in Chromium at 1280 and 390 px in both themes, with the pointer over the button, and with a
  placeholder tile of R1019 next to the pictures. A new module of 27 tests (the real stylesheet
  through the cascade of R992, the glyph over a white, a grey and a black picture): 10 fail on the
  old code, the other 17 are controls (the dark theme's numbers, the glyph keeping its colour on
  hover); 28 one-point mutants are all caught.
- The picture viewer's close button and caption can be seen in both themes (R1026). Clicking a
  thumbnail opens the viewer: a dark overlay in both themes, the picture, a round close button and
  a caption. A sweep of the real page in both themes (every visible text against the colour under
  it, in Chromium on a throw-away server, with two pictures chosen, the Settings panel open and
  the viewer open) found one element under AA: the "×" of the viewer in the light theme. Resolved
  through the cascade (the colours read in the browser are the same): the button is a `button`, so
  the light theme's catch-all text colour for buttons made its glyph dark (`#141413`) on the dark
  overlay, 1.98:1 (AA asks 4.5:1; the dark theme's white glyph is 11.96:1). A second problem sat
  behind it: at 768 px and below the button is moved onto the picture (`top: 10px; right: 10px` of
  the box that hugs it), where a 20 % white disc and a white glyph are whatever the picture makes
  them: over a white picture the "×" of the dark theme was 1.00:1, which is nothing (on a phone, a
  white screenshot had no close button to be seen), over a grey one 2.83:1, and over a black one
  the dark "×" of the light theme was 1.46:1. The caption, white text on a 50 % black layer, lies
  on the picture on a phone as well: 3.98:1 over a white one. The light theme's button now has a
  white glyph (`[data-theme="light"] .image-modal-close`); at 768 px and below the disc is dark
  (55 % black, 75 % when hovered), which keeps the white "×" at 4.76:1 over a white picture,
  11.44:1 over a grey one and 21.0:1 over a black one, in both themes; and the layer under the
  caption is 60 % black (5.74:1 over a white picture). The look on a desktop, where the button
  sits on the overlay beside the picture (a light disc), is unchanged except that the glyph is white
  in the light theme too (9.30:1). Looked at in Chromium at 1280 and 390 px in both themes with a
  white and a dark picture. A new module of 26 tests (the real stylesheet through the cascade of
  R992, in the layout of a desktop and in the one of a phone, the glyph and the caption over a
  white, a grey and a black picture): 10 fail on the old code, the other 16 are controls (the dark
  theme's glyph on a desktop, the caption on the overlay, the size of the button on a phone, the
  cases that were already fine); 13 one-point mutants are all caught.
- The toast has a border and a shadow, and the page no longer names a theme token that nobody
  defines (R1027). `_showToast` in `app.js`, the pill that says "Submitted" or "Copied" or shows a
  warning, was styled inline with `box-shadow: 0 4px 16px var(--shadow-color)` and
  `border: 1px solid var(--border-color)`, and neither variable exists anywhere in the page's
  files (the theme's tokens are `--shadow-*` and `--border-primary`). A declaration that uses an
  undefined variable is invalid at computed-value time, so the browser throws the whole
  declaration away: in Chromium the computed style of the toast was `border: 0px none` and
  `box-shadow: none`. Its fill is `--bg-tertiary`, the colour of the page header that the pill
  slides over from the top of the window, so on a phone the pill melted into the header, with its
  text floating over the theme and settings buttons and no edge to say it was a layer (the same in
  both themes). The toast now uses `border: 1px solid var(--border-primary)` and
  `box-shadow: var(--shadow-lg)`: the frame is 1.24:1 against the fill in the light theme and
  1.61:1 in the dark one, and the shadow is the theme's own (two layers in the light theme, one in
  the dark). A scan of every first-party stylesheet, script and template of the web page (30
  files; the extension's webview takes its `--vscode-*` variables from the editor) for a
  `var(--name)` with neither a fallback nor a definition found these two uses and no others.
  Looked at in Chromium at 1100 and 390 px in both themes: the computed border and shadow are set
  and the pill stands off the header. A new module of 9 tests (the real inline style of the toast
  read out of `app.js` and resolved through the real stylesheet's tokens in both themes, and the
  scan above): 6 fail on the old code, the other 3 are controls (the text of the pill reaches AA
  on its fill, 16.30:1 in the light theme and 12.55:1 in the dark one; the scan sees the tokens);
  13 one-point mutants are all caught.
- A tab can leave the bar whatever characters its task id holds (R1028). When a task leaves the
  list while other tabs stay, `renderTaskTabs` in `multi_task.js` finds the tab that has to go with
  `tabsContainer.querySelector('[data-task-id="<id>"]')`, and the id went into that selector as it
  was. A task id is whatever the caller of `POST /api/tasks` chose (R1006 refuses only what a URL
  cannot carry, and its own test accepts an id with a backslash), so it can hold a double quote or
  a backslash. With a quote the selector is not valid, `querySelector` throws a `SyntaxError`, and
  the throw came before the bar was updated and before the details of the task that became active
  were asked for: the stale tab stayed, the list the page had just taken over no longer held its
  task, so every later list (every 2 s, or every 30 s while the event stream is up) threw at the same
  line and the page stopped following the queue until it was reloaded. With a backslash the
  selector is valid but names another id (`\b` is an escape for a vertical tab), so no tab was
  found, nothing was marked as leaving, and the tab stayed as a ghost. The id is now escaped for a
  quoted attribute value: `CSS.escape`, and where that does not exist (an old webview, a test
  runtime) the escapes a quoted value needs, written by hand: the quote and the backslash, and
  every control character as a hex escape, because a raw line break ends a CSS string. The ids the
  MCP server makes have been cleaned since R780, so for them nothing changes; the ones at risk are
  the ids a client sends to the route and the ones an older version made. The other lookup of a
  task id in a selector, the flash of the copied id, already used `CSS.escape`; a scan of every
  first-party script (the web page's and the extension's webview) for a selector put together at
  run time found these two and the data-attribute binding of the two `i18n.js` copies (a
  constant), and no others. A new module of 18 tests runs the real script in Node over a fake tab
  bar whose selector parser refuses what a browser refuses (an unescaped quote, a raw line break; a
  control proves it), and has every id that the test of R1006 accepts leave the bar, with and
  without `CSS.escape`: 13 fail on the old code, the other 5 are controls (4 of the 8 ids tried
  leave fine on the old code too: a plain one, one that starts with a digit, a bracket, an
  apostrophe; of the 13 ids the route's test accepts, only the one with the backslash failed);
  9 one-point mutants are all caught. The lock of R607 now expects the escaped call.
- A picture that is still attached keeps its preview (R1029). Every picture the reviewer attaches
  gets a blob URL (`URL.createObjectURL` of the shrunk file, `previewUrl` of the item) that the
  thumbnail and the large view load. `image-upload.js` keeps a list of the URLs it made and revokes
  every one older than `OBJECT_URL_MAX_AGE_MS` (20 minutes), once every 5 minutes and when the page
  becomes visible again, and that net never asked whether the URL was still in use. A picture that
  had been attached for more than 20 minutes (a screenshot attached, then a long read before the
  answer, or one parked behind another task) lost its preview: the thumbnail on screen kept its
  pixels, but drawn again (switching to another task and back draws the whole strip again) it was a
  broken image, the large view of a click on it had nothing to load, and picking the same file
  again was refused as a duplicate, so the reviewer had a broken thumbnail they could not replace
  without removing it first. The picture itself was fine: the file is what goes out with the
  answer, and revoking a URL frees nothing while the item holds the file. The pass now leaves alone
  every URL that is the `previewUrl` of a picture in the composer or parked for another task
  (`taskImages`), and still reclaims the others: the pictures of a task that closed and a composer
  that was emptied without revoking. The pictures are looked at only once a URL is old enough to
  go, and the scan skips holes, empty slots and entries that have no preview. A new module of 12
  tests runs the real script in Node: 10 fail on the old code, the other 2 are controls (a URL
  that nobody uses still goes, one that is not old enough stays); 12 one-point mutants are all
  caught.
- The page that a Bark test notification opens now says so, in the page's language (R1030). The
  Bark test button sends a notification whose link carries `aiia_test=1` (R63a), and the page that
  link opens is meant to show the toast "Bark test notification opened — UI is working.", so that
  whoever taps it on a phone sees that the whole way works. The toast never appeared. The check for
  the marker runs while `multi_task.js` is being evaluated (one of the first statements of the
  file), and the page loads that file before `app.js`, which is where `_showToast` is defined: the
  guard around the call (`typeof _showToast === "function"`) was false at that moment and the call
  was skipped, in every browser and every language. The words were English in the source, with no
  entry in the language files. The check now only remembers that a test opened the page, and
  `initMultiTaskSupport`, which `app.js` calls once the configuration is loaded (every script is
  there by then), shows the toast once, with the new `status.barkTestOpened` of the language files
  (English, Simplified and Traditional Chinese, and the pseudo-locale) and the English words as the
  fallback. It stays 4 s instead of the 1.8 s of a plain toast, because it is the only sign of the
  whole test and comes up while the page is still drawing itself. A start that finds no
  `_showToast` keeps the toast for the next one, and a toast that throws does not stop the page
  from starting. A new module of 17 tests runs the real script in Node in the order of the page
  (the file first, `_showToast` defined after it): 12 fail on the old code, the other 5 are
  controls (a page that no test opened says nothing, also with `aiia_test=0`, `no` and an empty
  value; a test link still does not send the page after its made-up task id; a real link is still
  followed; a page whose scripts came the other way round showed exactly one toast before and still
  does; a toast that throws does not stop the start); 21 one-point mutants are all caught.
- A held key fires a keyboard shortcut once (R1031). A key that is held down repeats
  (`event.repeat`, about 30 times a second after half a second). R943 made the four submit keys
  ignore the repeats; the other shortcuts of the page did not, and each does something that is
  wrong thirty times a second: `t` toggled the theme on every repeat (the page flickered between
  the two themes, every toggle starting a 1.5 s transition, and stopped in whichever one the parity
  of the repeats left), `Ctrl/Cmd+,` clicked the settings button on every repeat (the panel opened
  and closed again and again), `Alt/Option+C` read the clipboard and inserted it as one more code
  block on every repeat (and asked the browser for the clipboard again each time),
  `Ctrl/Cmd+U` opened the file chooser again and `Ctrl/Cmd+Shift+N` sent a test notification
  again. `keyboard-shortcuts.js` now skips a repeat for every shortcut whose registration does not
  say `allowRepeat: true` (a new option, `false` by default), and `handleGlobalKeydown` of
  `app.js` does the same for the three keys it handles itself. The default is still prevented on
  a repeat, so a held `Ctrl/Cmd+U` does not open the page source of the browser and a held key
  types nothing. `[` and `]`, which switch the task, are registered with `allowRepeat: true` and
  keep running through the tabs while held, as the tab keys of other programs do. A new module of
  14 tests runs the real scripts in Node (the registry of `keyboard-shortcuts.js` and the real
  `handleGlobalKeydown`, on macOS and on Windows keys): 12 fail on the old code, the other 2 are
  controls (a text field is still left alone by `t`; the brackets still run through the tabs
  while held); 16 one-point mutants are all caught.
- A held `[` or `]` switches the task once (R1032, the user's decision). R1031 left the two task
  keys out, so holding one kept running through the tabs about 30 times a second. Every step makes
  the page ask the server to activate the task (`POST /api/tasks/<id>/activate`, 60 a minute at
  most): holding a bracket for about two seconds used up the minute, and for the rest of it every
  switch was answered with `429 rate_limit_exceeded`, which the page reports as "switching the
  task failed". The three spellings of the keys (plain, with Option/Alt, with Ctrl+Alt) now act
  once per press; to go on through the tabs, press again. No default shortcut asks for repeats
  any more (`allowRepeat` stays an option of the registry). The two bracket tests of the R1031
  module were turned round (a held bracket switches once; no default shortcut asks to repeat):
  both fail on the R1031 code; 6 one-point mutants are all caught.
- Cmd/Ctrl+Enter no longer sends the answer from behind a dialog (R1033, the user's decision). The
  page has four dialogs over the answer: the settings panel, the "Insert code" box, the large view
  of a picture and the list of keyboard shortcuts. While one is open the rest of the page is inert,
  yet Cmd/Ctrl+Enter stayed a page-wide shortcut: the handler of `app.js` called `submitFeedback()`
  and the shortcut of `keyboard-shortcuts.js` clicked the Submit button (a click from a script goes
  through an inert button). In the "Insert code" box, where the key is the natural way to say
  "done", it sent the answer instead; in a settings field (the Bark address, the device key) it
  sent whatever was in the answer box. Both now ignore the key while a dialog is open (they ask the
  question the task keys of `keyboard-shortcuts.js` already ask: an `aria-modal` element that is not
  hidden), and the key still has its default prevented there. In the "Insert code" box the key now
  inserts the code, as the Insert button does: a held key inserts once, and an empty box says so
  once and stays open. A new module of 19 tests runs the real scripts in Node (the page handler,
  the registry, the key handler of the box, and the whole `app.js` with each dialog opened and
  closed the way the page does it): 16 fail on the old code, the other 3 are controls; 13
  one-point mutants are all caught. An older test that runs the page shortcut of `app.js` on its
  own (R943) learned the one new helper it calls.
- An extension-host test no longer fails when the window changes focus (R1034). "a page that has
  not reported ready hears nothing, then hears how things stand when it does" reads the state of
  the real VS Code window twice: the page hears it when it reports ready, inside `reportReady()`,
  and the test compared that with the state read 50 ms later. The provider of the test is not
  wired to the window events (only the one of the extension is), so a change of focus in those
  50 ms (the test window losing focus to another application) made the comparison fail, as in one
  gate run (heard `focused: true`, window now `false`) while the extension did what it should.
  The test now reads the state in the same tick as `reportReady()`, as the test of a panel shown
  again already does.
- A sound that cannot play yet is given up, not held until the first click (R1035, the user's
  decision). A browser keeps an `AudioContext` locked until the person has used the page, and
  `resume()` before that is a promise that does not settle. `playSound` awaited it, so on a page
  nobody had clicked yet (a request arrives while the tab is open in the background: the usual way
  this page is used) the chime of every new request waited for the first click and then played,
  late and together with every other chime that had piled up behind it; the fallback called
  `resume()` without waiting and started its buffer on the locked context, which held the sound and
  played it at the unlock too. Now a sound waits 0.3 s for the context to run and is given up when
  it does not (recorded in the page's event log as `audio_locked`; the page still tells the person
  of the request in the other ways it has), the fallback starts its buffer only on a context that
  is running, and `interrupted`, Safari's word for a context another app has taken the audio from,
  is resumed like `suspended`. The first click, key press or touch on the page unlocks the context
  for the sounds after it: the handlers belong to the notification manager, which owns the
  context, go away once it runs and come back when it stops running again. The one-shot unlock
  that lived in `app.js` is gone: the first gesture of any kind used it up, among them a touch on
  iOS (where only the end of a touch unlocks audio), an Escape key press and a click before the
  context existed (it is created only after the settings are loaded and the service worker is
  registered), and none of those unlocked anything. A new module of 13 tests runs the real
  `notification-manager.js` in Node against a browser stand-in (a context that starts locked,
  settles `resume()` only inside a counted gesture and plays at the unlock what was started while
  locked): 9 fail on the old code, the other 4 are controls; 22 one-point mutants are all caught.
  Three tests of the button wiring of `app.js` (R452) now say that the page script adds no audio
  handlers of its own, and the finally-block audit (R279) lists the timer cleanup.
- The answer box remembers a height only after the person has dragged it (R1036, the user's
  decision). `feedback_textarea_height.js` saved the height of the box whenever the box changed
  size, for whatever reason: the `ResizeObserver` reports the first size of the box at load, so
  every person who never touched the grip had the default height saved, and it reports again every
  time the page lays the box out anew (a narrower window, a turned phone, the `max-height` of the
  narrow-screen layout, a tab that shows the box again). The next visit applied that number as an
  inline height: a size nobody chose, now overriding the style sheet, and worse, a height the
  person had chosen (600 px, say) was overwritten by the 250 px a small window allowed the box for
  a moment. The browser writes the dragged height into the style attribute of the box (the native
  grip leaves its result nowhere else) and layout never does, so the module now remembers the
  inline height it has accounted for (the one the box had when it was bound, the one it applied
  from the store, the last one it saved) and saves the height of the box only when the inline
  height has become something else; without a `ResizeObserver` the same check runs when the mouse
  is released, so a click in the box saves nothing. A height that an earlier version saved is
  kept: it cannot be told from a chosen one. A new module of 14 tests runs the real script in Node
  (a box whose inline and rendered heights are separate things: a drag sets both, a layout change
  only the second): 9 fail on the old code, the other 5 are controls; 15 one-point mutants are all
  caught.
- The counter under the answer box counts bytes, against the limit the server states (R1037, the
  user's decision). `feedback_char_counter.js` counted characters and turned amber at 800,000 and
  red at 1,000,000: numbers that follow the limit of the agent's *question*
  (`MAX_MESSAGE_LENGTH`). The server refuses an answer whose text field is larger than 500,000
  *bytes* (Werkzeug's `MAX_FORM_MEMORY_SIZE`, applied to each text field of the form), and a
  browser sends every line break of a text field as CR LF. So a 300,000-character Chinese answer,
  900,000 bytes, showed a calm "300,000 chars" and was refused with a 413, and the counter would
  have turned red only far beyond anything the server takes. The limit is now stated once
  (`MAX_TEXT_FIELD_BYTES`, the same 500,000 that Flask used by default), configured as
  `MAX_FORM_MEMORY_SIZE`, and written on the counter by the page as `data-max-bytes`; the counter
  measures the trimmed text, which is what is sent, as the request carries it (UTF-8 bytes, a line
  break as two), reads "N bytes", from 80 % of the limit "N / LIMIT bytes" in amber, above the
  limit in red (a field of exactly the limit is taken), and with no usable limit on the page it
  only counts. The translation key is now `feedback.byteCounter` (`{{size}}`; the old
  `feedback.charCounter` is gone). The panel in VS Code has no counter and is not changed. A new
  module of 31 tests runs the real script in Node and the server through the Flask test client
  (600 random strings against the size of the field Node's `FormData` builds; the counter and the
  server agree at 499,999, 500,000 and 500,001 bytes): 29 fail on the old code, the other 2 are
  controls; 37 one-point mutants are all caught. The counter tests of R138, R452 and R734 now say
  bytes.
- The tests of the configuration writer no longer take one tomlkit version's defect for the right
  answer (R1038). `pyproject.toml` allows any `tomlkit>=0.14.0` and the lock holds 0.14.0, so
  everything the gate runs is tomlkit 0.14.0; the whole suite run on the newest versions the ranges
  allow (a copy with `uv lock --upgrade`, tomlkit 0.15.2 among them) failed five tests, all of them
  in the module of R917 and nothing else. tomlkit 0.14 replaces an inline table by a `[web_ui]`
  heading where the table stood, which puts the dotted keys written after it inside that table
  (`network_security.bind_interface` ends up in `web_ui`), so the writer's check of what it wrote
  sent those files to the rebuild. tomlkit 0.15 moves the heading after those keys and the edit in
  place says what it should: the product is right with both, the check passes the text, and there
  is no rebuild and no warning. The tests that counted one rebuild (and 30 of 200 random layouts)
  as the only good outcome were failing on the fix, not on a fault. They now ask the installed
  tomlkit first whether the edit in place changes the meaning (the same check, run on the text the
  writer would have written) and count the warnings accordingly; what matters (the listen address
  and the block list stay at the top level, every section keeps its values, a token update leaves
  the other sections alone) is asserted whichever way it goes. The rebuilt file, which tomlkit 0.15
  no longer reaches on those layouts, is looked at in two new cases that make the check say no. The
  mutation run for this turned up a branch with no test, a written text that is not TOML at all,
  now covered. 32 tests (30 before, five of them failing on tomlkit 0.15.2), all passing on both
  0.14.0 and 0.15.2; 24 one-point mutants of the writer are all caught except one that cannot
  change behaviour (`whole.get(key)` for `key in whole`: TOML has no null). No product code
  changed.

- The number beside the volume slider follows the slider while it is dragged (R1039).
  `#sound-volume` is the only slider on the page and its `80%` was written by the `change` handler
  alone. A slider fires `change` once, when it is let go (or at each arrow-key step), so with the
  mouse or a finger on it the number stayed at the value it had before the drag and jumped to the
  new one on release: the person dragging could not see where they were. The number is now also
  written by an `input` handler, which the slider fires at every step of a drag. Storing the
  setting and sending it to the server stay with `change`, so a drag that fires `input` dozens of
  times still makes one save and one request. A new module of 5 tests runs the real
  `settings-manager.js` and the `settings-manager.min.js` the page loads in Node: 2 of the 5 (4 of
  the 10 checks) fail on the old code, the other 3 are controls (letting go stores and sends the
  final value once, an arrow key makes one step and one save, other fields leave the number
  alone); 6 one-point mutants of both files are all caught. The module's five `subTest` blocks
  took the estimate of R233 (nine runs for each `subTest` in `tests/`) past the 200 it allows
  away from the READMEs' "2,100+ subtests", so the positioning paragraph of both READMEs now says
  "16,900+ tests + 2,300+ subtests" (16,983 collected, so the old floor of 16,500 was 483 below
  them and the limit is 500).

- A tab name that holds an emoji is cut to 16 characters the way the server cuts it, and is no
  longer left with half an emoji (R1040). `header_label` is the short name on a task's tab. The
  server strips it and keeps 16 code points (`HEADER_LABEL_MAX_LENGTH`); the page and the VS Code
  panel then cut it once more with `label.trim().slice(0, 16)`, and `slice` counts UTF-16 units,
  of which an emoji takes two. So a name the server had kept whole lost its last character when it
  held one emoji (`"🔧 "` and fourteen characters is 16 code points and showed 15), and when the
  sixteenth unit fell in the middle of an emoji the tab showed half of it, a lone surrogate that
  the browser draws as `�` (`"x"` and eight 🔧 is 9 code points and showed seven 🔧 and a `�`).
  Both now use `clampTabHeaderLabel`: strip, then cut at 16 code points, the server's own measure.
  A name without emoji comes out as before. A new module of 6 tests (87 checks) runs the real `createTaskTab`
  of `multi_task.js` (and the `multi_task.min.js` the page loads) and the panel's function in Node
  against `label.strip()[:16]` in Python, on 13 chosen names and 300 random ones: on the old code
  the page cut 6 of the 13 and 176 of the 300 differently from the server (2 and 27 of them with a
  lone surrogate), now none; 8 one-point mutants are all caught. The five assertions in four older
  modules (R691, R896, R998 and the header-chip module) that pinned the text of the old
  expression now pin the call of the new function.

- A pytest process now leaves without a warning, without a wait and without a temp directory
  behind (R1041). Running the whole suite once with `PYTHONDEVMODE=1` (which prints the
  `ResourceWarning` Python hides otherwise) and then asking each xdist worker what it was doing at
  exit turned up two things that only happen at interpreter exit. `tests/conftest.py` left its
  session temp directory to the finalizer of `tempfile.TemporaryDirectory`, which cleans at exit and
  says `ResourceWarning: Implicitly cleaning up ...` in every pytest process; the nine subprocess
  tests of R798 that require an empty stderr failed under dev mode. And `ServiceManager` hands the
  `cleanup_all` of every instance to `atexit`, which keeps the instance; tests reset the singleton
  and build a new one all the time, so one worker ended with 55 managers holding nine fake
  `MagicMock` processes that no test had unregistered, eight of them on the default port 8080. At exit each one ran `terminate_process`, then `_wait_for_port_release`, which connects to
  the real `127.0.0.1:8080` and waits up to 10 seconds while something answers there. On a
  developer machine something often does: `pytest tests/test_server_functions.py::TestServiceManager`
  ran its 22 tests in 0.92 s and its process exited after 11.4 s. With `-n 4` the xdist master
  waited its full 10 seconds for that worker and killed it, and the worker's temp directory stayed
  in `$TMPDIR`: one per full run, 940 of them on the machine where this was found. A clean CI
  machine has nothing on 8080, so none of it showed there. Now `conftest.py` removes the directory
  itself in `atexit` (registered first, so it runs after the product's own exit handlers), and a
  session fixture lets every `ServiceManager` forget the `unittest.mock` processes registered in it
  before the interpreter exits; a real `subprocess.Popen` stays registered and is still terminated
  at exit. A new module of 8 tests checks the temp directory in a fresh interpreter with
  `-W always::ResourceWarning`; runs a test that leaves a fake process behind in a new pytest
  process and watches `socket.connect_ex` once `pytest.main` has returned (a control run without
  the repository's conftest must probe the port, so the check cannot pass by doing nothing, and the
  port is a free one taken for the run, never a developer's service); and tests the forgetting
  itself (mocks go; a real process and a lookalike stay; older instances and a reloaded class are
  covered). On the old conftest 7 of the 8 fail (the eighth is the control); 7 one-point mutants are
  all caught. The whole suite under `PYTHONDEVMODE=1` now prints no warning and leaves no
  directory, and the process ends about a second after pytest's last line instead of ten.

- The settings panel and the "Insert code" box no longer act on the keys of an input method
  (R1042). Chinese, Japanese and Korean are typed through an IME. While it composes a word, Escape
  cancels the composition, Tab moves among the candidates, and the browser still sends those keys to
  the page as `keydown` events, marked `isComposing` (in Safari: with the key code 229, right after
  `compositionend`). The page already let them pass in the Enter that submits and in the slash menu,
  and the VS Code panel does so in every handler; two page handlers did not. The settings panel
  closed on any Escape and trapped any Tab, and two of its boxes (the resubmit prompt and the suffix
  added to every answer) are exactly where a Chinese user types, so cancelling a half-typed word
  closed the whole panel. The "Insert code" box did the same, and took Cmd/Ctrl+Enter as "insert"
  with a word still unconfirmed. Both handlers now return first for such an event, as the panel
  does; the next Escape, with nothing left to compose, closes the dialog as before. 17 new tests run
  the shipped handlers in Node (the settings one together with the real shared focus trap) for the
  three ways a browser marks such a key and for the ordinary keys; 13 fail on the old scripts (the
  other 4 are the controls) and 10 one-point mutants are all caught.

- The Markdown export keeps every task in its own block, whatever the prompt says (R1043).
  `GET /api/tasks/export?format=markdown` wrote each prompt inside a fence of four backticks. That is
  enough for most prompts, but a prompt that shows an example of Markdown carries a four-backtick
  fence of its own: the first of those lines closed the export's fence, the text after it was read as
  Markdown, and the last line opened a fence that never closed, so every task after it, headings and
  all, came out as one block of code. A task id with a backtick in it (the id starts with the name of
  the workspace folder, which may be called anything) cut the code span of its heading short in the
  same way. Now the fence is one backtick longer than the longest run of backticks in the text, four at
  least as before, and the id goes into a code span whose delimiter is longer than any run in it,
  padded with a space when it starts or ends with a backtick or a space (the CommonMark rules). 19
  new tests read the export back with markdown-it: each prompt comes out as one code block with exactly
  the text that was put in, every task keeps its heading, ids with backticks come back whole, and two
  checks run 400 strings each through the two helpers. On the old code 15 of them fail (the other 4 are
  the controls) and 12 one-point mutants are all caught.

- An empty or blank `message` is refused as an argument error instead of being answered with "call
  again" (R1044). The `interactive_feedback` schema says `message` MUST be a non-empty string, and since
  BM-1 a wrong argument is a `ToolError`, so that the model can see the same call will not work. Only
  a message that was not text at all (nothing, a number) was refused that way. An empty or
  whitespace-only string passed the check, got a task id, started the Web UI if it was down, and was
  turned away by `POST /api/tasks` with HTTP 400; the model was told to call `interactive_feedback`
  again immediately, with the same empty message, twice before the third failure in a row said why
  (R857), and the attempt counted as one created and one failed task in `aiia://server/info`. Now
  the tool raises `Invalid argument: message is empty ...` before a task is made, the Web UI is
  contacted or a counter moves. `summary` and `prompt` still stand in for a blank `message`, and
  `validate_input("")` itself still returns an empty text for the callers that rely on it. 9 new
  tests: 5 fail on the old code (the other 4 are the controls) and 5 one-point mutants are all caught.

- An option with a line break in it can no longer forge a task in the Markdown export (R1045).
  `GET /api/tasks/export?format=markdown` lists the options of a task as `- [x] text` lines. The prompt
  is fenced (R1043), the result is JSON text and the task id cannot hold a control character, so the
  option was the one text that went into the document as it came, and nothing forbids a line break in
  an option (the tool only strips the ends and cuts the length). The line after the break is a line of
  its own for Markdown: an option such as `Later\n## Task ... - completed` came out as the heading of
  a task that does not exist, `---` as a rule, a line of backticks as a fence that swallowed the tasks
  after it. Now the line breaks of an option (`\n`, `\r\n` and `\r`, the three CommonMark knows)
  become single spaces, so an option is exactly one list item of one line; an ordinary option is
  written as before (`- [x] A`), and the JSON export still keeps the text exactly. 7 new tests read
  the export back with markdown-it and run 500 strings through the helper; 5 fail on the old code (the
  other 2 are the controls) and 7 one-point mutants are all caught.

- Tests that need the compiler API of TypeScript 6 no longer fail, or skip under a reason that cannot
  help, on the TypeScript 7 the lock installs (R1048). `typescript` 7.0.2, the native compiler the
  lock has held since 2026-10-25 (6.0.3 before), gives `require` its version and nothing else: no
  `createSourceFile`, no `lib/typescript.js`. A tree made by `npm ci` therefore failed the two
  tests of `tests/test_js_source_scan_r753.py` that compare the lexer with the TypeScript scanner
  (the package resolved, so the probe said "installed", and `ts.createSourceFile` then was not a
  function) and skipped the 80 tests of `tests/test_terminal_notifier_value_escape_r824.py` under a
  reason that told the reader to run `npm ci`, which cannot help. The `node_modules` of the author
  was still a tree from before the bump, which hid both; CI never meets them, since its Python
  gate runs before any `npm ci`. The probe of R753 now asks for `createSourceFile`, and both skip
  reasons say what is needed. On a tree made from the lock the two files give 39 passed and 82
  skipped (the old probe: 2 failed); on a TypeScript 6 tree they give 121 passed, so nothing that
  ran before stops running. Those 82 checks stay unable to run on a tree made from the lock until
  the tests stop depending on TypeScript's JavaScript API.

- The dependency audit reads the package check of every npm that prints it (R1049).
  `scripts/dependency_audit.py` lets an accepted dev-only npm finding through only after
  `npm pack --workspace ai-intervention-agent --dry-run --json` shows that no `node_modules` path
  would be packed, and it read that JSON as a list of package objects: npm 11 (the npm of Node 24 on
  CI) prints exactly that, npm 12 prints an object keyed by the workspace name, and the check ended
  with `returned non-list JSON` instead of a verdict. No finding has been accepted since R1047, so
  nothing met it yet; the next one, checked with npm 12 on a developer's machine, would have. The
  check now takes the list, the object keyed by workspace and a lone package object (the list and the
  object were run for real, 69 files each). The reverse mistake is closed too: an answer that lists no
  file at all, which gave an empty list and so passed, is an error now, and so is a root that is
  neither a list nor an object. 16 new tests; 12 fail on the old code (the other 4 are the controls)
  and 12 one-point mutants are all caught.

- "Insert code" in the VS Code panel now counts as editing the answer box (R1050). The page raises one
  `input` event after it writes the box (R734), so the typing marker of the countdown, the draft
  stores and the character counter learn about the change. The panel's function of the same name
  assigned `textarea.value` and copied the draft, the height and the saved state by hand, but not the
  typing marker, and the slash-command popup, which listens to `input`, was not told either. A draft
  changed that way was sent as it stood when the countdown reached zero, while the same code pasted
  with the keyboard (which raises `input`) held the countdown and extended the task by a minute. The
  function now raises one bubbling `input` once value, caret and focus are final, as the page does and
  as `restoreUnsentText` of the panel already did, and copies nothing by hand. 6 new tests run the
  real functions and the real listener (cut out of `setupEventListeners`) in Node; 2 fail on the old
  code (the other 4 are the controls) and 7 one-point mutants are all caught.
- The `rm -rf` that the macOS legacy-config warning suggests is now safe to paste (R1051). When
  `~/.config/ai-intervention-agent/` and the Apple standard directory both hold a config and the two
  differ, `find_config_file` keeps the standard one and logs a warning that names the leftover and
  gives a command in backticks to delete it. The command wrote the path as it is, while the other
  advice of the same function (the `mkdir`, `mv` and `rmdir` of a failed migration) goes through
  `shlex.quote`. A home directory with a space in it (`/Users/Jo Doe`) turned the pasted command into
  one that removes `/Users/Jo` and `Doe/.config/ai-intervention-agent`, and an apostrophe left a quote
  open. The path now goes through `shlex.quote`, so the command reads back by shell rules as exactly
  `rm -rf <the leftover directory>`; a path that needs no quotes still gets none. 4 new tests run the
  real `find_config_file` over throwaway homes (a space; a space and an apostrophe; `$`, `;`, double
  quotes and `&`; an ordinary one); 3 fail on the old code (the ordinary one is the control) and 6
  one-point mutants (no quoting, the file quoted instead of the directory, hand-made double or single
  quotes, `rm -r` without `-f`, the parent directory) are all caught.
- The three waiting dots of the VS Code panel keep moving when the system asks for less motion
  (R1052). R712, the maintainer's on-device decision, exempts the two waiting hints of the no-task
  state (the sprout and the dots) from Reduce Motion; `main.css` carries that exemption on
  `.no-content-progress-dot`. `webview.css` never got it: the panel's sprout is drawn by script and
  kept looping, but the global rule of the stylesheet (`animation-iteration-count: 1 !important`,
  0.01 ms) ran the dots once and left three solid ones, so with Reduce Motion on the same state
  looked alive on the page and half frozen in the panel. R894's test of the exemption looked at the
  page's style sheets only. `webview.css` now has the same rule as `main.css` (1.8 s, `infinite`,
  both `!important`; the class wins over `*` by specificity) and the test runs over all three style
  sheets. 1 test fails on the old code (the other 35 are the controls) and 6 one-point mutants (no
  exemption, another cycle, no `!important` on either property, only the second dot, a finite
  count) are all caught.
- The test suite refuses to run against a config file outside a temporary directory (R1053).
  `tests/conftest.py` gives every pytest process a config file in a temporary directory of its own, but
  it leaves alone a value of `AI_INTERVENTION_AGENT_CONFIG_FILE` that is already set (R798: pointing
  the suite at a config of your own keeps working) and resets the file only while it lies in its own
  directory. A shell that had the variable exported for another reason (the MCP server of the same
  checkout is usually started that way, with the real config) therefore ran all the tests against the
  real config: `ConfigManager.reload()` before every test, and the tests that save settings, rotate the
  API token or edit the notification section wrote to it, with no warning. A scratch config of a probe
  that was left exported in a persistent shell was changed that way. `pytest_configure` now stops with a
  usage error (exit code 4; the message names the variable and the path, nothing is collected, no
  fixture runs) when the value does not resolve to a place inside a temporary directory
  (`tempfile.gettempdir()`, `/tmp`, `/var/tmp`). The path is resolved first, so `..`, a symlink out of
  the temporary directory, a sibling such as `/tmp-elsewhere`, a `~` and a directory merely called `tmp`
  do not get through. Nothing set, an empty value and a path inside a temporary directory work as
  before. 19 new tests (12 on the check, 7 with fresh pytest processes that load the real conftest under
  a throwaway `HOME`); 15 fail on the old code (the other 4 are the controls) and 12 one-point mutants
  are all caught (one breaks the whole run, one is equivalent: the import-time code already replaces an
  empty value).
- **A package folder that cannot be written to is warned about once, not at every Web UI start (R1054).**
  R755 made a read-only install (a system-wide install run by another user, a container with a read-only
  root, a read-only store) harmless: the Web UI starts without a log file and says so. It said so at every
  start, and the Web UI is started again whenever it was closed or crashed; MCP clients show the stderr
  of a server as errors, so one more red line appeared in the log pane each time for a folder that nobody
  can change from where the server runs. `EnhancedLogger` gets `warning_once(cause, message, ...)`: the
  first message for a cause is a WARNING and every later one for the same cause is a DEBUG line, still
  there for whoever looks. The two read-only messages (`logs` folder cannot be created, log file cannot be
  opened) use it, with the failure kind and the path as the cause: another folder, or the other kind of
  failure, warns again. The test conftest forgets the causes before each test. 15 new tests; 11 fail on
  the old code (the other 4 are the controls) and 16 one-point mutants are all caught (a lock-free
  version is caught by a set that is slow to answer, so every thread gets its "not seen yet").
- **The status bar tooltip of the VS Code extension labels its task counts in the language of the window (R1055).**
  Every label in the tooltip came from the host locale files except the three words of the counts: the
  line read `任务：Active 1  Pending 2  Total 3` in a Chinese window, and `任務：…` in a Traditional
  Chinese one. They are now the keys `statusBar.active`, `statusBar.pending` and `statusBar.total` of the
  `en`, `zh-CN` and `zh-TW` locales (the pseudo locale and `i18n-keys.d.ts` regenerated), and
  `buildStatusBarTooltip` asks `hostT` for them; `serverUrl` stays as it is, it is the name of the setting.
  A new host test activates the compiled extension a second time in the real extension host, once per
  language, and compares the tasks line of the tooltip it writes with the locale file (3 tests; 2 fail
  once the keys exist but the code still holds the words, `en` is the control), and 13 Python tests pin
  the sources, the locale files and the generator (12 fail on the old code). The zh-TW generator
  `scripts/gen_zhtw_from_zhcn.py` had no entry for `进` (only the word `进度`), so a fresh derivation of
  `进行中` stayed Simplified, which the R738 check of the shipped zh-CN text reported; the character is in
  `CHAR_MAP_v2` now. 22 one-point mutants are all caught.
- **A single line break in the agent's message is a line break on the web page, as it is in the panel (R1056).**
  The same message is drawn by two renderers. The VS Code panel shows the HTML that the server makes with
  Python-Markdown and `nl2br` (its fallback `marked` has `breaks: true`). The browser page renders `prompt`
  itself with `marked`, and that was configured with `mangle` and `headerIds` only, so `breaks` stayed `false`:
  a message written as three lines ("Step one", "Step two", "Step three") was three lines in the panel and
  one run-on paragraph on the page. Both places that configure `marked` for the page
  (`configureMarkedSecurity` in `app.js`, `configureMarkedSecurityOnce` in `multi_task.js`) now pass
  `breaks: true`. A blank line is still a new paragraph, two trailing spaces are still one line break, and
  code fences, lists, tables and headings gain none. 20 new tests run the real functions against the real
  `marked.js` and compare the lines with what Python-Markdown makes of the same text; 16 fail on the old
  code (the other 4 are the controls) and 6 one-point mutants are all caught.
- **Bold and italic work next to Chinese, Japanese and Korean text on the web page, as they do in the panel (R1057).**
  CommonMark lets a run of `*` close only when it is right-flanking, and a run with punctuation on one side and a
  letter on the other is flanking on one side only. These languages put no spaces between words, so
  `**说明：**内容` (a bold label that ends in a full-width colon), `这是**“重点”**内容` and
  `**이 용어(This term)**를` were never emphasis: the page printed the asterisks. The VS Code panel normally shows
  the HTML that the server makes with Python-Markdown, which has no flanking rule, so it was right there; only the
  page and the panel's own fallback renderer (`marked` again) were wrong. The CJK-friendly amendment to CommonMark
  (commonmark-spec#650) lets a Han, Hiragana, Katakana, Hangul or Bopomofo letter count as the other side of that
  punctuation, and `DOMSecurity.cjkFriendlyEmphasis` (page) and a copy of it in `webview-ui.js` (panel) now do
  that as a `marked` extension that only rewrites the argument given to `emStrong`. Text with no such letter next
  to a run of `*` goes to `marked` unchanged, strikethrough and underscores are untouched, and raw HTML is still
  dropped. It also removes a freeze: `marked` searches the rest of the text for the closing run of every opener it
  cannot close, which is quadratic, and 80,000 characters of `。**中` took 84 s (50,000 characters of
  `**说明：**内容` took 20 s); they take 40 ms and 15 ms now. 84 new tests run the real functions against the real
  `marked` files in Node (the page's 18.1.1, and the panel's bundled 15.0.12 as well as 18): 30 written cases,
  17 controls that must not change, 1,400 random strings, a `marked` that refuses the extension, and agreement
  with the words that Python-Markdown emphasises for the same text. 29 fail on the old code (the other 55 are
  the controls) and 31 one-point mutants are all caught.
- **Raw HTML in the agent's message is shown as text on the page, in the panel and on the server, and only `<br>` is a line break (R1058).**
  The same message is drawn by three renderers, and each had its own idea of raw HTML. The web page and the
  panel's fallback `marked` dropped inline tags (`html() { return '' }`: `Press <kbd>Esc</kbd> to stop` came out as
  `Press Esc to stop`) and swallowed a block of HTML together with the lines after it, up to the next blank line:
  `<div class="x">hi</div>` vanished. The server's Python-Markdown (with
  `md_in_html`) let raw HTML through into `prompt_html`: `<script>`, `<img onerror>`, `<meta http-equiv=refresh>`.
  Now every tag, comment, declaration and processing instruction is text, shown as the author wrote it, and the
  Markdown around it works as before; only `<br>`, `<br/>` and `<br />` (any case) are a line break, and
  `<br class=x>` is text. On the page and in the panel's fallback that is a `marked` extension
  (`DOMSecurity.rawHtmlAsText`, and a copy in `webview-ui.js`): the block-level `html` tokenizer is turned off,
  so a line that starts with a tag is an ordinary paragraph and the Markdown inside it works, and the `html`
  renderer escapes the inline tags. On the server `md_in_html` (Markdown inside `<div markdown="1">`) is replaced
  by `web_ui_markdown.RawHtmlAsTextExtension`: it removes the `html_block` preprocessor, replaces the inline
  `html` pattern by one with the same expression that keeps a tag as one piece of text (so `*x*` or `&lt;`
  inside a tag stay as written, as they do in `marked`), and adds a `<br>` pattern; fenced code is not affected.
  A line of block HTML starts a new paragraph in `marked` and not in Python-Markdown, so the spacing around
  such a line can differ; the text is the same. 97 new tests run the real helpers, extracted from the sources and
  the minified files, on the real `marked` files in Node (the page's 18.1.1; the panel's bundled 15.0.12, and 18)
  and on the real server: 41 written cases, a 400-text corpus that may produce only Markdown's own elements, 300
  plain texts that keep every `<`, 500 inline texts that the page, the panel and the server must show as the same
  text, a `marked` that lacks the helper or refuses part of it, and the shipped files. 73 fail on the old code (the
  other 24 are the controls) and 47 one-point mutants are all caught. The baselines of the R688 and R1057 tests now
  include the new configuration, and the positioning paragraph of both READMEs says "17,200+ tests" (17,325
  collected, so the old floor of 16,900 was 425 below them and the limit is 500).
- **The VS Code panel bundles the `marked` release that the lockfile pins, and a test keeps it there (R1059).**
  `packages/vscode/marked.min.js` was `marked` 15.0.12 while `package-lock.json` resolved 18.1.1: R768 moved the page's
  copy to the lockfile and left the panel's alone, because the panel sanitises everything it renders, and nothing
  watched the panel's afterwards, so Dependabot's bumps reached the page and stopped there. The panel draws the
  agent's message itself whenever the server sends no HTML, and the three majors in between fix two things that
  matter there. An image's alt text ended the attribute and added others (`![a" onerror=x y="](p.png)` came out as
  `<img src="p.png" alt="a" onerror=x y="">`; the sanitiser removes the handler, but it was the only thing in the
  way), and two inputs froze the panel: `a[b](c` repeated 1,000 times (6 kB) took 2.2 s, and `[a](` followed by 4,000
  em spaces took 21 s (5 ms or less on 18.1.1). The bundle is now `lib/marked.umd.js` of 18.1.1, byte for byte the
  file the page loads (39,903 bytes became 47,956). 8 new tests pin its version to the lockfile's and its bytes to the
  page's copy, and check that, loaded as the webview loads it (a plain script), it defines a global `marked`, escapes
  alt text and parses those two inputs within 2 s; 7 fail on the old bundle (the 8th is the control) and 5 mutants of
  the bundle are all caught. The R1057 and R1058 tests now run the panel's code on that one bundle instead of on 15
  and on the page's 18 (13 and 14 cases fewer; 25 of 71 and 63 of 83 fail on the old code; the workaround for a
  masking bug that 15 had after a backslash and an emoji is gone), and their 31 and 47 mutants are all still caught.
- **The tool description tells the agent that raw HTML is shown as text (R1060, user decision).**
  The `message` parameter said "Supports CommonMark / GitHub-Flavored Markdown" and nothing about HTML, so an agent
  that writes what a README has (`<kbd>Esc</kbd>`, `<details>`, `<div align=center>`) could not know that since R1058
  every such tag is shown to the user as text on the page, in the panel and on the server, and that only `<br>` is a
  line break. The description now has one sentence for it, right after the list of what Markdown supports: "Raw HTML
  is not rendered: every tag is shown as text, except that `<br>` is a line break, so write formatting in Markdown."
  The API reference is regenerated. 4 new tests read the definition as a client receives it and hold the sentence to
  the server's renderer: 2 fail on the old description (the other 2 are the controls) and 7 one-point mutants (the
  sentence reworded, moved behind the image sentence, naming another tag, saying HTML is rendered or removed; the server
  letting raw HTML through again or dropping the break tag) are all caught.
- **A message that Markdown cannot finish quickly no longer freezes the page or the panel (R1061, user decision).**
  `marked` finds the end of `*a`, `_a` or `~~a` by searching the rest of the paragraph for a closer, and does it again
  for every opener that finds none, so a paragraph full of openers that cannot close (`*args`, `_private`, `~/path`, a
  list of globs, a pasted log) costs the square of its length: `*a ` repeated 20,000 times (60,000 characters) took
  21 s and `~~a ` 20,000 times 13 s (`marked` alone is just as slow), and one realistic paragraph (names with
  underscores, `*args`, globs, `~/path`, a link, Chinese text with bold) took 66 ms at 480 kB with `marked` alone, and
  with the CJK emphasis extension of R1057 1.1 s at 120 kB and 17 s at 480 kB. The text rule has two more quadratic
  cases that need no closer: a run of letters and digits with `*`, `_` or `!` in it and no space (100,000 asterisks
  and a letter 26 s, 150,000 characters of `x_y_z_` 12 s) and a run of spaces (200,000 of them 16 s). A model that
  loops can write any of these, and the page and the panel stood still while `marked` worked. R892's size limit cannot
  guard it (a paragraph that costs a second is a few thousand characters long, and 48,000 characters of ordinary
  Markdown take 9 ms), so the extension of R1057 (`DOMSecurity.cjkFriendlyEmphasis` on the page, its copy in
  `webview-ui.js` in the panel) now bounds the work itself: every call that searches adds the length of what it
  searched to a count that starts again with each `marked.parse`, and once the count passes 10,000,000 characters (a
  third of a second) the `*`, `_` and `~` in the rest of that text are plain characters; a space-free run of 1,024
  characters or more of the text rule's run characters is taken whole as text; a run of 1,024 spaces or more is cut to
  1,023. Headings, lists, tables, links and code are untouched, and a text without such a run that stays below the
  limit renders byte for byte as before (120,000 random texts, and the READMEs, the guides in `docs/` and this
  changelog at a tenth of the limit). All 17 shapes now take 5 to 350 ms; the realistic paragraph takes 0.3 s at any
  length, and past the limit the rest of such a paragraph shows its delimiters as typed. 157 new tests run the shipped
  configuration of `app.js`, `app.min.js` and the panel (two shapes also `multi_task.js` and `multi_task.min.js`) and
  the three copies of the extension with budgets small enough to see what is counted, each pathological text in a
  worker that is stopped when it takes too long: 130 fail on the old code (the other 27 are the controls) and 78
  one-point mutants (26 edits on each of the three copies) are all caught.
- **A local `<img>` tag that was read is shown as a picture again (R1062).**
  The docs promise `<img src="chart.png">` next to `![chart](chart.png)` as a way to show a local picture (R726), and
  the MCP server read the file and rewrote only the `src` to `/api/tasks/<id>/images/<n>`. Since R1058 shows raw HTML
  as text, the message then held a tag that nothing draws: the page, the panel and the server all showed the text
  `<img src="/api/tasks/…/images/0">` and no picture. The MCP server now replaces the whole tag by a Markdown image,
  `![alt](/api/tasks/<id>/images/<n>)`, and keeps the tag's `alt` text: found attribute by attribute (an `alt=` inside
  the value of `title` is not an alt text, the first of two wins), with entities decoded, on one line, cut at 300
  characters, and with `\`, a backtick, `[`, `]`, `*` and `_` escaped so that the label can neither end early nor turn
  into emphasis, code or a link; `width`, `height`, `title` and the other attributes are dropped, because a message
  that shows HTML as text has no use for them. A tag that follows an odd number of backslashes is text, as an escaped
  `![` already was, and a tag that cannot be read still becomes the one-line note. The docs (`docs/mcp_tools*.md`,
  `docs/configuration*.md`) say what happens to the tag, and `docs/mcp_tools*.md` now also say that raw HTML is shown
  as text. Two limits remain: `marked` reads a label as text (CommonMark), so a `~~` pair or a nested link or image
  inside an alt text is flattened to its words on the page and in the panel (the server keeps it as written, and
  Python-Markdown has no escape for `~`), and a tag with a raw `<` or `>` inside it is not recognised (the scanner reads
  `<img` up to the first `>`) and stays text. 262 new tests read the rewritten message back through `app.js`,
  `multi_task.js`, their minified copies, the panel and the server renderer (one picture with the `src` and the alt text
  written, no link, no text left over: 14 ordinary alt texts agree to the letter and 5 that `marked` flattens keep the
  structure), and check the label, the attribute reader and 256 hostile tags in one pass: 251 fail on the old code (the
  other 11 are the controls) and 22 one-point mutants are all caught; the 3 R726 tests that pinned the in-place rewrite
  now pin the Markdown image. The positioning paragraph of both READMEs says "17,700+ tests" (17,729 collected, so the
  old floor of 17,200 was 529 below them and the limit is 500).
- **Delete, Cmd/Ctrl+U and Option/Alt+C no longer act on the answer behind a dialog (R1063, user decision).**
  R1033 stopped Cmd/Ctrl+Enter from sending the answer that sits behind a dialog (the settings panel, the "Insert code"
  box, the large picture, the list of shortcuts: all `aria-modal`), and three more keys of the page's `keydown` handler
  acted behind a dialog the same way. Delete cleared every picture of the answer, with no question and no way back,
  whenever the focus was not in a field: on the button that had just opened the settings, for instance. Cmd/Ctrl+U opened
  the file picker, and what was picked went into the answer behind the dialog. Option/Alt+C put the clipboard into the
  answer box behind the dialog as a code block (or, when the browser could not read the clipboard, opened the "Insert
  code" box on top of the settings). All three now ask the question of R1033, `_isAriaModalOpen()`. Cmd/Ctrl+U and
  Option/Alt+C still take their key while a dialog is open (without that the browser shows the source of the page, and on
  a Mac Option+C types a `ç`); Delete is not taken, so it keeps deleting a character wherever the focus can;
  Cmd/Ctrl+Shift+N (the test notification), which touches nothing behind a dialog, is unchanged. 17 new tests run the
  handler of `app.js` and of `app.min.js` on their own, and the whole `app.js` with the settings panel, the large
  picture and the shortcut list opened and closed the way the page does it, with the keys of macOS, Windows and Linux:
  13 fail on the old code (the other 4 are the controls) and 11 one-point mutants are all caught. The harnesses of R452,
  R944, R957 and R1031, which run the handler on its own, now say that no dialog is open.
- **Dropping more pictures than fit now adds the ones that fit (R1064, user decision).** The page of the Web UI treated
  a number of pictures above the limit of 10 differently depending on how they came: the file dialog and the paste added
  as many as fit, but a drop added the number of pictures in the strip to the number of files dropped and, above 10,
  refused the whole drop with "at most 10 images": eight pictures in the strip and five dropped, none of the five came
  in although two fitted; twelve files dropped on an empty strip, none came in although ten fitted. A drop now goes
  through the same upload as a pick, so what fits is added, and once the summary is shown ("Processed: 2/5 files
  successful") the limit is said once if a file was refused because the strip was full. A file refused for its own
  reason (a PDF, a file that is too large) does not make the limit the thing to say: a drop of three PDFs and two
  pictures that fit says nothing about a limit. A strip that is full says so at once and processes nothing, as before.
  The list of a drop is read at once, because the browser empties it when the event is over. The panel of the VS Code
  extension has no drop target for pictures, so it is unchanged. 26 new tests run the real `image-upload.js` and its
  minified copy with the listeners that `initializeDragAndDrop` puts on the document: 18 fail on the old code (the other
  8 are the controls) and 13 one-point mutants are all caught.
- **A config file that cannot be parsed no longer gets an "updated" for a change it cannot hold (R1065, user
  decision).** `config.toml` is edited by hand, and a slip makes it unparseable. The running server copes (R783): it
  keeps the last good configuration and skips every write, so that the person's file is never overwritten with
  defaults. But the three routes that change the configuration, `POST /api/update-notification-config`, `POST
  /api/update-feedback-config` and `POST /api/reset-feedback-config`, still answered `200 {"status": "success"}`; the
  page said "Feedback config saved", and after the next restart the change was gone, with a line in a log as the only
  word about why. While the file cannot be parsed the three answers now carry `"persisted": false`, and the log says
  that the change is in memory only (a WARNING, instead of the line that says it was written). The page of the Web UI
  and the panel of the VS Code extension say, in the same words, "Applied, but not written to the config file: it
  cannot be parsed. Fix the file, then save again." (new keys `settings.configNotPersisted` and
  `settings.hint.notPersisted`, in English, Simplified and Traditional Chinese): after a notification setting, after a
  feedback setting and after a reset of the feedback settings (the panel has no reset). The field is only ever sent as
  `false`, so every client that does not know it reads an answer exactly as before; an answer in which nothing was
  changed (no field it knows, or a value refused with 400) does not carry it; a run of queued notification snapshots
  speaks once, for the last answer. `ConfigManager.on_disk_config_invalid` is the public form of the flag. Not
  covered, as decided: a read-only folder or a full disk is known only to the background writer, three seconds later,
  and the answer to the change is still "saved". 82 new tests (42 on the three routes, with a real `ConfigManager` on
  a throw-away file; 40 that run the real `settings-manager.js`, its minified copy and the real
  `webview-settings-ui.js` with a scripted `fetch`, and read the locale files): 47 fail on the old code (the other 35
  are the controls) and 32 one-point mutants are all caught.
- **The VS Code panel can be driven from the keyboard and read by a screen reader (R1066, user decision).** The Web UI
  page has had `[` and `]` for the previous and the next task since R977, its task tabs are tabs and the button that
  removes a picture has a name; the panel had none of the three. The only way to another task was the mouse (the tabs
  were `div` elements that could not take the focus), the tabs did not say that they were tabs or which one is
  selected, and the cross that removes a picture from the answer was a button whose only text is `×`: a screen reader
  said "times, button", and there was no tooltip. Now `[` and `]` switch the task in the panel as they do on the page:
  not in a text field (where they are typed), not while the settings or the large picture are open, once per press
  (every switch asks the server to activate the task, which that route allows 60 times a minute), and also with Alt or
  Ctrl+Alt (the layouts that type a bracket with Option or AltGr), but not with Shift, Ctrl alone or Cmd. The strip of
  tabs is a `tablist`, every tab is a `tab` with `aria-selected`, and the selected one is the one in the tab order
  (`tabindex` 0, the others -1), as on the page; the list of tabs is rebuilt whenever it changes, so a tab that held
  the focus gets it back on its successor. One thing found on the way: after a rebuild, the server's own idea of the
  active task (status `active`) made a second tab look selected when it disagreed with the task on screen (the quick
  path and every switch already went by the task on screen alone); the selected tab is now the task on screen only,
  and the dot keeps showing the server's status. The remove button has a name and a tooltip, the new key
  `ui.image.remove` ("Remove image", "删除图片", "刪除圖片": the page's own words), in the attributes the language switch
  re-translates. Left as it is: the tablist has no label of its own (there is only one, and a second key was not asked
  for), and a tab that is not selected is not in the tab order (as on the page; the brackets are the way from one task
  to another). 75 new tests run the real functions of `webview-ui.js` in Node with a small DOM, and the real `i18n.js`
  for the language switch: 67 fail on the old code (the other 8 are the controls) and 40 one-point mutants are all
  caught.
  Three older tests that cut `renderTaskTabs` out of the panel to run it (R817, R952, R960) now cut the three new
  helpers out with it, and the small DOM of R952 knows `classList.toggle` (the full gate found R952 and R960; the
  first run of the new tests had found R817).
- **82 tests that skipped on every tree installed from the lock run again (R1067, user decision).** Since the lock
  holds TypeScript 7 (the native compiler, 2026-10-25), `require('typescript')` gives nothing but a version: no
  `transpileModule`, no `createSourceFile`. Two groups of tests needed them and skipped on every tree installed from
  the lock, CI's Python job included, which showed as 82 "skipped" in the summary line of every run: the 80 tests of
  `test_terminal_notifier_value_escape_r824.py` that run the provider's TypeScript with a fake `vscode` and a fake
  `execFile` (which arguments does the macOS banner really get), and the 2 comparisons of
  `test_js_source_scan_r753.py` between the i18n scanner and a real tokenizer. The first group now lets Node take the
  types out (`module.stripTypeScriptTypes`, Node 22.13 and newer: no `node_modules` needed, so it also runs on CI's
  Node 24), turns the `import` and `export` lines of the stripped source into `require` calls and no keyword (any
  other module syntax is refused, not guessed at), and runs the provider as before; a mutant provider that passes the
  message unescaped fails 78 of them. The second compares the scanner with the tokenizer of `acorn` (the parser ESLint
  is built on, so any tree that ran `npm ci` has it) literal for literal and line for line: on the fixture of the
  tricky cases and on all 86 JS/TS sources of the repository there is no difference. 25 one-point mutants of the
  scanner showed two things the fixture could not tell apart, a `/` after a string and a `/` after a template literal
  read as the start of a regular expression, so the fixture has two lines more (`'10' / "2" / 5` and `` `a${1}b` / "x"
  / 3 ``); 23 of the 25 are now caught by the comparison alone and the other two (a hashbang that is not skipped, a
  regular expression that may span a line) by other tests of the file. Two guards keep the 82 from skipping unseen
  again: with Node 24 or newer a missing `stripTypeScriptTypes` fails a test, and so does an installed ESLint whose
  `acorn` cannot be found. The summary line of the gate went from 83 skipped to 1: the soft check of the VSIX size,
  which has nothing to look at before the package step has run.
- **The English tooltip of the VS Code status bar item has no full-width punctuation any more (R1068).** The title and
  the task and reason lines of the tooltip were written with the full-width brackets and colon of Chinese typography
  in every language: an English window read `AI Intervention Agent（Connected）` and `Tasks：Active 1  Pending 2  Total
  3`. R1055 had moved the labels into the locale files, and the host test of it wrote the full-width colon into the
  line it expects for English too, so the test held the oddity in place. `tooltipPunctuation` now picks the
  punctuation: `zh-CN` and `zh-TW` keep the full-width colon and brackets, every other language gets `: ` and ` (…)`,
  so a language added later does not inherit Chinese typography by default; `Language: …` and `serverUrl: …`, which
  were ASCII already, stay. The host test (the real VS Code extension host) expects the new text in each of the three
  languages and has a second case for each, a server that refuses the first poll, for the `Reason:` line: the two
  English cases fail on the old code, the Chinese ones are the controls. 52 new tests run the real
  `tooltipPunctuation` and `buildStatusBarTooltip` in Node (the functions cut out of `extension.ts`, their types taken
  out by Node itself as in R1067) against the real locale files, for the three languages and a fourth that has none of
  its own, in nine states each, with the expected lines written out in the test; 20 one-point mutants (each line
  written full-width, the old behaviour, ASCII for all, only one of the two Chinese languages, `!== "en"`, a missing
  space or bracket, the language and `serverUrl` lines taking the colon, a full-width character written anywhere else
  in the host) are all caught.
- **Choosing a language says "not written to the file" when the server could not write it (R1069, user decision
  71A).** R1065 made the three configuration routes answer `"persisted": false` while `config.toml` cannot be parsed;
  the language menu of the page is the fourth thing that writes to that file, and `POST /api/update-language` still
  answered `200 {"status": "success", "language": …}` in that state. The page is in the new language at once and in
  the old one after the next restart, and nothing said why (the page logged a status code with `console.warn` and
  nothing else). Now the answer carries `"persisted": false` in that one state, the log says that the language is in
  memory only (a WARNING), and the page says, in the words of R1065 (`settings.configNotPersisted`, no new key),
  "Applied, but not written to the config file: it cannot be parsed. Fix the file, then save again.", once, after the
  last answer of a run of selections. A request that failed says nothing, as before; an answer that cannot be read is
  a normal answer; the field is only ever sent as `false`. The judgement moved into one function, `persistence_note`
  (`web_ui_routes/_config_persistence.py`), so the four routes cannot disagree about when a change counts as not
  written. `POST /api/system/ios-a2hs-dismiss` stays as it is (decision 72A): a hint that comes back once more is no
  loss worth a message. The VS Code panel has no language menu and posts nothing to this route. 82 new tests (the
  route with a real `ConfigManager` on a throw-away file; the real `settings-manager.js` and its minified copy with a
  scripted `fetch`; one test that feeds the answer of the real route to the real page): 29 fail on the old code (the
  other 53 are the controls) and 22 one-point mutants are all caught.
- **Web UI: the "test notification" button and `Ctrl/Cmd+Shift+N` said "Test notification sent" whatever had
  happened** (decision 73A). Both awaited `NotificationManager.sendNotification`, which never throws (it answers with
  one `{type, success}` entry per channel), and then showed the success toast unconditionally: a browser that had
  refused notifications, a page opened over plain HTTP (no Notification API at all, the usual case for the Web UI on a
  phone or another machine), a master switch that was off and a system that refused to show the notification all got
  "sent". The fallback had just raised a warning that said why ("Notification permission denied; ..."), and the second
  toast replaced it in the single toast element within the same tick. Now `sendNotification` adds `reason` (and
  `hint`, the translated sentence the fallback showed) to the web entry when the system notification failed and a
  fallback spoke during that very call, and the new `NotificationManager.describeTestResult` turns the answer into
  `{ok, hint}`: `ok` when the system notification was shown or, with that channel switched off, when the sound played;
  a system notification that was tried and failed is never "sent", not even when the sound played. The two buttons
  show "sent" when `ok`, and otherwise an error with the fallback's own sentence or, when it had none, the new
  `status.testNotifyNotShown` ("No desktop notification was shown. Check that notifications are switched on in
  Settings and that your browser allows them for this site."; en, zh-CN, zh-TW). The VS Code panel's test button is
  unchanged (it already tells the in-app and the macOS-native case apart). The README test-count floor moved from
  17,700+ to 18,200+ (the lag rule of R233). 147 new tests (the real manager and the real `testNotification` of both
  pages, source and minified copies, with a fake browser, in twelve situations): 131 fail on the old code (the other
  16 are the controls) and 40 one-point mutants are all caught.
- **Submit routes: a file only counts in an `image_*` field, and the docs now say so** (decision 74A). The upload
  reader (`extract_uploaded_images`) has always read only the files of fields whose name starts with `image_`
  (`image_0`, `image_1` ...: what the page, the VS Code panel and the auto-resubmit send), but the OpenAPI text of
  `POST /api/tasks/<id>/submit` and `POST /api/submit` documented a file field called `images`, and the rule of R912
  ("the form holds an answer: `feedback_text`, `selected_options` or a file") counted any file at all. A script
  written from the Swagger page sent `images=@shot.png`: the server read no file, completed the question with an empty
  answer and said `200`, and the agent got "the user gave no content" (the files branch of `/api/submit` did not even
  ask the rule). Now both routes document `image_0` (any name that starts with `image_`, case-sensitive; at most 10
  pictures, 10 MB each, 100 MB together; files in other fields are not read), `request_holds_an_answer` counts only
  `image_*` files, a request whose only files sit in other fields is `400 invalid_body` and the question stays open,
  the files branch of `/api/submit` asks the rule too, and a file in another field next to `feedback_text` or
  `selected_options` still answers (the text is the answer, the file is left out, with a WARNING that names the
  field). What an image field is has one definition now (`IMAGE_FIELD_PREFIX` and `is_image_field` in
  `_upload_helpers.py`, used by the reader and by the rule). The log line of the refusal lists the file fields (names
  only, at most five, cut at 40 characters), and `feedback.bodyMustBeForm` names `image_0, image_1` in en, zh-CN and
  zh-TW. The R378 guard (documented request fields are read by the handler) had two holes: it skipped parameters
  written as `- name: X` (all of `task.py`), and any string constant in the handler satisfied it (the answer's own
  `"images"` key did). It now reads `parameters` as YAML and checks `type: file` parameters against the upload rule.
  187 new tests (95 fail on the old source, and the R378 guard fails on the old docs) and 56 one-point mutants are all
  caught.
- **VS Code extension: the Chinese texts of the host were English on Linux, Remote-SSH, WSL and containers.** VS Code
  lower-cases the display language (`zh-CN` becomes `zh-cn`) and then looks for `package.nls.zh-cn.json` (command
  titles, the view container title, setting descriptions) and `l10n/bundle.l10n.zh-cn.json` (the strings of
  `vscode.l10n.t`). The extension shipped both with an upper-case `CN`; macOS and Windows do not tell the two
  spellings apart, so the files were found there, but a case-sensitive file system, which includes the Linux machine
  the extension host runs on in a remote session, never found them and a Chinese user saw English everywhere. Measured
  on VS Code 1.110.0 on a case-sensitive volume with the official Simplified Chinese language pack
  (`vscode.env.language` is `zh-cn`): with the old names the command title, `Webview ready` and the other strings
  stayed English, with the new names they come out in Chinese. The two files are renamed, and `package.json`
  (`files`), the VSIX packaging script, `check_locales.py` and the display-name test name the new ones. Nothing could
  have caught it: `check_locales.py` asks `Path.exists()`, which does not tell the spellings apart on macOS, and no
  test compared the host bundles at all. Looking at them turned up a second gap: the message `Failed to open config
  file: {0}` (shown when the config file cannot be opened) had no entry in either bundle and so could never be
  translated; both bundles have it now. The new guard reads file names with `os.listdir`, requires every
  `package.nls.*.json` and every bundle to carry a lower-case language tag and to be listed by `package.json`, the
  VSIX script and `check_locales.py`, requires every translated file to have the keys of the English one (and every
  bundle string the same `{n}` placeholders), and requires the strings passed to `vscode.l10n.t` and the entries of
  the bundle to be the same set. 15 new tests (5 fail on the old tree, the other 10 pin what was already right) and 28
  one-point mutants are all caught.
- **VS Code extension: Traditional Chinese users saw English in the extension's own texts.** Only the Simplified
  Chinese host files existed, so with the Traditional Chinese language pack (`vscode.env.language` is `zh-tw`) the
  command titles, the setting descriptions and every string of `vscode.l10n.t` (the status bar, the host log lines,
  the command messages) stayed English, while the panel itself, which reads its own `locales/zh-TW.json`, was
  Traditional. Measured on VS Code 1.110.0 on a case-sensitive volume with the official Traditional Chinese language
  pack, through the shipped files: `AI Intervention Agent: Open Panel` and `Failed to open config file: /tmp/x.toml`
  before, `AI Intervention Agent: 打開面板` and `無法打開設定檔：/tmp/x.toml` after. The extension now ships
  `package.nls.zh-tw.json` and `l10n/bundle.l10n.zh-tw.json`; VS Code 1.110.0 maps an operating system set to zh-HK,
  zh-MO or zh-Hant to the same `zh-tw` tag, so two tags cover every Chinese language it resolves. `package.json`
  (`files`), the VSIX script, `check_locales.py` and the display-name test list them, and
  `scripts/gen_zhtw_from_zhcn.py` has two new variants, `nls` and `l10n` (plain key-to-text maps, so no `_meta`
  block), which the release checklist's `--all --check` covers. Deriving the texts exposed three gaps in the
  generator, now fixed: 11 characters had no table entry (`别 杂 档 级 编 觉 译 销 报 毁 脚`), the phrase `断开` fired inside
  `诊断开关` and produced `診中斷關` (`判断开始` came out as `判中斷始`), and `复杂` was left half converted as `复雜`; the terms `脚本` →
  `指令碼`, `内存` → `記憶體` and `文档` → `文件` came with them. The R737 scan of Simplified-only text and the R738 generator
  checks now read the new files, the R1072 guard covers them, and a new guard pins the file names and the tags VS Code
  resolves for Chinese, the generator variants and the `check_locales.py` checks. 57 new tests (40 fail on the old
  tree, and 5 existing tests that now read the new files fail there too) and 31 one-point mutants are all caught.
- **`[web_ui] debug` was documented as "Debug mode" and does nothing.** `config.toml.default` and both configuration
  pages described the key as a debug mode, but nothing reads it: `WebFeedbackUI.run` starts Flask with `debug=False`
  and `use_reloader=False` whatever the config says (the `[notification] debug` key is a different one and does work).
  Someone who turned it on to get a debug mode got nothing, and had reason to expect more than log lines, since
  Flask's debug mode is the Werkzeug debugger, a console that runs code for whoever can reach the page. The key stays
  valid, so existing config files keep loading; the template comment and the `debug` row of the `web_ui` table in both
  pages now say that it currently has no effect, the way `http_retry_delay` already does, and point at `log_level` for
  more logs. A new test sets `web_ui.debug = true`, runs the Web UI and checks that Flask still gets `debug=False` and
  `use_reloader=False` (if the key ever becomes effective, the test fails and the documentation has to change with
  it), and pins the three pieces of documentation while the `[notification] debug` row stays as it is. 8 new tests (3
  fail on the old tree, the other 5 pin what was already right) and 11 one-point mutants are all caught.
- **A VS Code panel that was closed before it was ready left its queued messages for the next one.** The host keeps
  what it wants to send to a panel that has not reported `ready` in a queue and posts the lot when the page does. Of
  the three places that let go of a page, `dispose()` and `updateServerUrl` emptied the queue; the handler of
  `onDidDispose`, which VS Code fires when the view is closed or moved to another container, did not. What had been
  queued for the closed view (a `switchToTask` for a notification that was clicked, a `refresh`, a `force-repaint`)
  stayed and went to the next view VS Code resolved, the moment that one reported ready. The close handler now empties
  the queue, and `resolveWebviewView` empties it when it takes the new view, before the visibility callback it calls
  can queue something for that view, so a view starts with nothing from an earlier one even if the earlier one never
  reported its close. 7 new tests play it in a VS Code 1.110.0 extension host (5 fail on the old build) and 8 tests
  pin the source (5 fail there); 9 one-point mutants are all caught, 8 of them by the host tests, the ninth (the reset
  in `dispose()`, which nothing can observe after it) by the source pins.
- **Pages that tell a reader what to do named things the repository does not have.** `SECURITY.md` called `1.6.x` the
  supported line (the project is at 1.9) and `make run` the default deployment (the Makefile has never had that
  target); `CONTRIBUTING.md` said the authoritative Node version is `engines.node` of the extension's `package.json`
  (there is no such key; CI uses Node 24); the pull-request templates, `docs/i18n.md`, `docs/perf-mcp-cold-start.md`
  (now part of `docs/performance.md`) and `scripts/README.md` listed the locales as `en` and `zh-CN` although `zh-TW` is shipped, and the steps for adding
  a string never said that a script derives `zh-TW` from `zh-CN`, so a contributor who followed them left Traditional
  Chinese users with an English string; `docs/i18n.md` said the panel follows `vscode.env.language` where it follows
  the Web UI's `language` first; a lessons-learned page told the reader to pipe warnings into a `make verify-warnings`
  that does not exist. All of it is corrected, in both languages where a page has a twin. A new test module checks
  facts, not wording: every Makefile target a page tells the reader to run exists, a fixed supported line in
  `SECURITY.md` is the current minor of `pyproject.toml` (and an end-of-life row leaves no minor unlisted),
  `CONTRIBUTING.md` names only the Node major that the workflows use and no `engines.node` that nobody declares, and
  each list of locales is the set of files in `static/locales/`; its scanners are tested on samples, so a pin that
  matches nothing cannot pass. 28 new tests (14 fail on the old tree); 28 one-point mutants of the pages and of the
  scanners are all caught.
- **The VS Code host told its user in English that the configuration file changed.** When `config.toml` changes, the
  Web UI puts a `config_changed` event on its stream and the extension host shows a message in the status bar for six
  seconds. It showed the `hint` the server sends along, "Configuration file changed. Reload the page to see the latest
  values.": English in every language, and written for the browser page, where there is a page to reload (the page
  translates it itself). Every other text the host shows goes through its locale files or `vscode.l10n.t`. The host
  now shows `statusBar.configChanged` from `en`, `zh-CN` and `zh-TW`, in the language it has once the language of the
  server is known, since the file that changed may be the one that sets the language: the message waits for the
  language sync that the event starts (the provider bounds it at one second, and a failed sync does not hold the
  message back). 9 new tests play it in a VS Code 1.110.0 extension host (7 fail on the old build); 14 tests pin the
  source and the three texts (4 fail on the old tree); 18 one-point mutants of the code and of the locale files are
  all killed. The older R717 pin, which read the call in this branch as the literal statement `syncHostLanguage();`,
  now asks that the branch starts the sync, however the call is written.
- **The extension README said when a request is announced, not when the extension is running to announce it.**
  `package.json` starts the extension only when its view is first shown or one of its two commands runs (no `*`, no
  `onStartupFinished`; a VS Code 1.110.0 extension host confirms that it is not active at startup, nor four seconds
  later, and that the command and the view each start it), so a window where none of that has happened announces
  nothing, while the README said that each new request "is announced by a regular VS Code notification" with no
  condition. It did not say either that every window whose extension is running announces on its own (the poll and the
  notification state live in `activate()`, so a request gives one toast, and on macOS one banner, per window), nor
  that a request announced by a macOS banner while the window is not in front opens the panel when the window comes
  back within 30 seconds (`_armRevealPanelOnNextFocus`). Both READMEs now have a paragraph, "Which windows announce,
  and when". 15 new tests tie it to the manifest and the code (10 fail on the old tree): it says "only when something
  asks for it" exactly while the manifest has no activation event beyond the view and its commands, it names the view
  and every command that starts the extension by the titles the manifest gives them in that language, its 30 seconds
  are the ones in `webview.ts`, and nothing in the extension keeps state that windows share; 19 one-point mutants are
  all killed.
- **The package metadata did not list Traditional Chinese.** `pyproject.toml` carries the `Natural Language ::`
  classifiers that PyPI shows on the project page and lets people filter by. The Web UI has had three languages since
  1.7.11 (`en`, `zh-CN`, `zh-TW`), and the classifiers named two: `Chinese (Simplified)` and `English`. `Natural
  Language :: Chinese (Traditional)` is now listed, spelled as the `trove-classifiers` package lists it (PyPI refuses
  an upload with a classifier that is not on its list). 7 new tests keep a table from each shipped locale to its
  classifier and compare it with the metadata both ways (1 fails on the old tree); 8 one-point mutants of the metadata
  and of the set of locales are all killed.
- **The bug report form told reporters to read the version with a command that does not work for the install the
  README leads with.** `.github/ISSUE_TEMPLATE/bug_report.yml` said to take the version from `pip show
  ai-intervention-agent` (or from the extension's settings page). The README's quick start is `uvx
  ai-intervention-agent`, which installs into no environment that `pip` can see, so there `pip show` answers
  `Package(s) not found` (or gives the version of some other copy), and the form's list of install channels had no
  entry for `uvx`. The CLI has a `--version` flag for exactly this: the form now names `ai-intervention-agent
  --version` (and `uvx ai-intervention-agent --version`), and the list starts with `uvx`. 7 new tests parse the form
  and run the parser of the CLI (3 fail on the old tree): the version field names both commands, each as a span of its
  own, and not `pip show`; the CLI prints its name and version and exits 0; the first channel is the one the README
  leads with; 9 one-point mutants of the form, the README and the CLI are all killed.
- **The build info of the health page, the metrics and the server-info resource could be that of someone else's
  repository.** `process_meta.resolve_build_info()` runs `git` with the package directory as its working directory,
  and `git` finds a repository by walking up from there. An installation that sits inside another working tree
  therefore answered for that tree: after `pip install` into a `.venv` in the root of a project that is under git
  (`<project>/.venv/lib/python3.x/site-packages/ai_intervention_agent`), `/api/system/health` (`build`), the
  `aiia_build_info` metric and the `aiia://server/info` resource reported that project's commit, branch and dirtiness
  (a probe copy under a scratch project answered its commit, `main` and `yes`), where the documented answer for an
  installation is `unknown`. That is wrong, it hands the name of a private branch to whatever can reach the Web UI,
  and the first request ran three `git` processes (two seconds each at most) in a repository that has nothing to do
  with the tool. `process_meta` now asks `git` only when it is the source of this project's own checkout:
  `<root>/src/<package>` next to a `pyproject.toml` whose `project.name` is this project (compared the way pip does)
  and a `.git` (a file in a linked worktree or a submodule); any other copy (in `site-packages`, a cache directory, an
  application directory, vendored into another project, an archive without `.git`) reports `unknown` three times and
  starts no `git`. 27 new tests build real git trees and load a copy of the module from each place (20 fail on the old
  tree; the other 7 are controls: a checkout, a dirty checkout, a linked worktree, two spellings of the name, this
  checkout, and the answer being found once); 17 one-point mutants are all killed.
- **The API reference described the feedback payload twice.** `shared_types.py` (the Pydantic models of `config.toml`)
  still carried a `FeedbackImage` and a `FeedbackResult` `TypedDict` that had been copied into the
  standard-library-only `feedback_types.py` when the Web UI's hot paths were made light, and never removed. Nothing
  imported the copies, yet the generated API page of `shared_types` presented them as the contract of `/api/feedback`,
  next to the real pair on the `feedback_types` page. Two definitions of one payload drift apart without anyone
  noticing, because the type checker only sees the pair a module imports. `shared_types` now re-exports the two names
  from `feedback_types` (code that imported them from there keeps working and gets the same objects) and its API pages
  no longer list them. 4 new tests pin the identity and that no module of the package, in a sub-package or not,
  defines a class with either name except `feedback_types` (2 fail on the old tree; the other 2 check the scanner);
  the direction of the import is pinned by the existing cold-start guard, and 11 one-point mutants, the reversed
  direction among them, are all killed.
- **A copy without installed metadata could announce the version of another project.** `web_ui.get_project_version()`
  asks `importlib.metadata` first and, when a copy has no `dist-info` (it runs from source, or it is vendored into
  another project's tree), reads `project.version` from the `pyproject.toml` two directories above the module without
  asking whose file that is. A copy vendored as `<project>/vendor/ai_intervention_agent/` therefore gave the version
  of `<project>` as its own, in the tooltip of the page footer, in `/api/health` and in `/api/system/health` (a probe
  copy next to a project at `7.7.7` answered `7.7.7` in all three), where the honest answer is `unknown`. The regex
  that reads a `pyproject.toml` that cannot be parsed was as careless: it took the first `version = "..."` anywhere in
  the text, so the `target-version` of a `[tool.ruff]` table or the `version` of `[tool.commitizen]` could pass for
  the version. Now only a file whose `[project]` names this project is believed (`process_meta.is_this_project`, which
  compares the way pip does and is what the build info of R1081 uses too), and the regex reads whole lines of the
  `[project]` table only. 42 new tests (30 fail on the old tree, 13 of them because the helper is missing; the rest
  are controls: this project's file under three spellings, an inline table, a version that is a number, the installed
  metadata coming first) and 22 one-point mutants are all killed; the existing regex-fallback test accepted `unknown`
  as a success and now pins the version.
- **The SSE event registry described clients that do not exist.** `sse_event_schemas.EVENT_SCHEMAS` said that the
  subscribers of `task_changed` "update the activity dashboard and PWA status bar" and that those of
  `log_level_changed` "render a top-of-dashboard banner"; there is no such dashboard or banner. What the clients do is
  this: the page and the VS Code panel re-read the task list (the payload only reaches their debug logs), the
  extension host shows `stats` in its status bar at once and then polls, and nothing in this project handles
  `log_level_changed` or `oversize_drop`, which are for outside subscribers of `GET /api/events`. The descriptions now
  say that. Nothing could have noticed: the cross-language test of the registry reads the page's script only. 5 new
  tests (they pass on the old tree: the facts were right and the words wrong) check that the events the panel and the
  extension host listen for are ones the server sends, so a typo or a leftover handler fails, and that the registered
  events no client handles are exactly the two the registry calls server-only, so a client that starts to handle one
  of them has to update the description; 11 one-point mutants are all killed.
- **The server-info resource was documented in a shape it no longer has, and two diagnostic endpoints named clients
  that never call them.** `docs/mcp_tools.md` (and the zh-CN copy) described `aiia://server/info` with a `task_queue`
  of "initialized + size + pending"; since R989 the block is `held_by` plus the counts `total`, `pending` and
  `active`, and five blocks (`build`, `process`, `interactive_feedback`, `sse_bus`, `recent_logs`) were in no doc, nor
  in the description that MCP clients are given. Both docs now have a table of the keys, and the description names
  them all. The OpenAPI text of `GET /api/system/sse-stats` said it serves the VS Code status bar and a Web UI status
  panel, and that of `GET /api/system/recent-logs` said a "PWA / VS Code status panel" can use it; no page, panel or
  extension calls either (the activity panel that did was removed), and the caller they have is the MCP server, which
  takes the `sse_bus` block and the Web UI's part of `recent_logs` from them. The texts now say so. 18 new tests: the
  table lists exactly the keys of the resource's real answer (given with a Web UI behind it, in three states), the
  keys named inside a block are that block's, both languages agree, the description names every key, the resource
  really asks for both endpoints, and no client names either (9 fail on the old tree); 26 one-point mutants are all
  killed.
- **`scripts/manual_test.py --timeout` wrote a key nobody reads, and the texts around it named retired config keys as
  live ones.** The option wrote `feedback.timeout`, the old name of `backend_max_wait` (R795): the loader merges the
  defaults first, so the new key is always there and the old one is never read, and the script printed that it had set
  the feedback timeout while the app kept its 600 seconds. It also printed the Web UI client's HTTP request timeout
  under "feedback timeout", said in its help that the default is 300 (it is 600), and accepted `--timeout 5`, which
  the key turns into 10. The option now writes `backend_max_wait`, accepts the key's own range (10-7200), the help
  names the key, the range and the default, and the printed configuration shows the feedback timeout and labels the
  HTTP settings as HTTP. Around it, the clamp warnings of `FeedbackConfig` and `WebUIConfig` named `feedback.timeout`,
  `feedback.auto_resubmit_timeout`, `timeout`, `max_retries` and `retry_delay` (they now name
  `feedback.backend_max_wait`, `feedback.frontend_countdown`, `web_ui.http_request_timeout`, `web_ui.http_max_retries`
  and `web_ui.http_retry_delay`), and the docstring and debug line of the countdown's hot-reload callback and the API
  index named `feedback.auto_resubmit_timeout`. 40 new tests: each option of the script changes the value the app then
  reads (real config loader), the range it accepts and the default are the key's at load and in the template, the help
  and the printed configuration say what is true, no `.py` file of the package or of `scripts/`, no page script,
  template, locale or panel file names a retired dotted key, and the dotted label of a `clamp_value` call is a key the
  template has (16 fail on the old tree); 47 one-point mutants are all killed.
- **`scripts/README.md` was "the index of every script" but named 33 of the 39 files, and the texts around the gates
  described code that had changed.** The CSS quote guard, the two CHANGELOG checks (inline-code style, freshness), the
  zh-TW generator, the silent-failure audit and the TODO audit were missing from it. Around that gap: the `ci_gate.py`
  entry and `make help` said "8x i18n parity gates" (it runs eleven i18n steps, the brand-colour guard, both API-doc
  checks and the version check besides); `check_locales.py` was a "minimal smoke ... kept for legacy invocations" in
  the README and "key-only ... kept for backward compatibility" in both workflow pages, though it is the only check of
  the VS Code manifest strings (`package.nls*.json`) and of the `aiia.*` keys the Web UI and the extension share, and
  `ci_gate.py` runs it; the brand-colour guard was documented as "baseline 34 + 9, known debt" in its docstring, the
  README and a pre-commit comment, and as three hex colours (the regex has four), while both baselines have been 0
  since R697; `bump_version.py` was said to bump "README badges" (it writes seven other files); `gen_pseudo_locale.py`
  to lengthen text by "35 %" (it is 43 %); `check_changelog_freshness.py` to be called by pre-commit and CI (CI
  reaches it through a test); the CSS quote guard to scan `static/css/*.css` (it scans two files); `docs/i18n.md` to
  gate "HTML coverage >= threshold" (there is no threshold); and `ci_gate.py` and `check_locales.py` carried comment
  fragments left over from a removed block. All of it now says what the code does. 34 new tests: every file in
  `scripts/` is named in the index and every script it names exists; the scripts the README lists as consumed by
  `ci_gate.py` are run by it, in the order its entry gives (read from the `_run` calls); no count of i18n gates; the
  Makefile table, the workflow pages' `make X` lines and `make help` match the real recipes and `.PHONY` targets; the
  texts that name `check_locales.py` say what its `main()` covers; the README and the docstring give the constants as
  the brand-colour baselines and name all four hex colours; the CSS quote guard's entry names the files it scans
  (which have no bare single quote); the pseudo-locale step and the `bump_version.py` file list are the code's (16
  fail on the old tree); 66 one-point mutants are all killed.
- **Comments, docstrings and pages cited source lines that had moved, and named code that does not exist.** The lock
  rationales of `web_ui.py` (R331) and `config_manager.py` (R336) explained why the locks must be re-entrant by a call
  chain R702 had removed (the callback registration no longer calls the callback; its own nested `with` is what
  re-enters) and by one of the chains that exist (`set` / `update` / `update_section` -> `_save_config` ->
  `_schedule_save`), leaving out the reads (`set` and `update` call `get` under the lock, `update_section` calls
  `get_section`, which calls `get`). The R314 page said the five-step backoff retries the orphan close; it retries the
  re-fetch of the answer inside `_settle_unanswered_task`, within a 600 s default budget (the page said 240 s), and
  the page listed telemetry that does not exist; its test locked the wrong consumer by text match. The
  `_classify_last_error` docstring and the R145 test named `NotificationManager._send_to_provider` (the method is
  `_send_single_notification`) and listed two kinds of `last_error`, Bark's details and `provider_not_registered`: an
  exception writes its class name and message too, and Bark's details are kept only for a test event or in debug mode.
  The lock-watchdog page and the constant's docstring promised a dump after 5 seconds (the real one comes 30 to 35
  seconds after the wait began). The pre-commit comments for R236 and R242 and the Pygments comment in
  `pyproject.toml` pointed at lines of `ci_gate.py`, `web_ui.py` and `.gitignore` and at `scripts/check_unused_deps`,
  which does not exist, and called the minified assets untracked (they have been tracked since v1.8.1). The
  noise-levels pages named `updateIndicators` (it is `applyStatusBarPresentation`) and cited lines of the webview
  script as code references, the cold-start pages cited lines of `_resolvePath`, and the asset-pipeline pages named a
  test file that never existed. All of it now names the function, not its line, and says what the code does. 101 new
  tests: no living page and no comment in code, config or the Makefile cites a source line (colon, `L`, word and
  code-reference forms; vendored and minified files, test docstrings and dated records are out of scope, each for a
  stated reason); every repo path a living page names in backticks is a file or glob git knows; a recording `RLock`
  proves each reentry the rationales name (the registration holds the callback lock twice at once, the callback once,
  `ConfigManager` re-enters through `get`, `get_section` and `_schedule_save`, and the network-security setters write
  at once without it); `last_error` is `provider_not_registered`, the exception's class and message cut at 800, or
  Bark's details, nothing else; the scanners are checked on synthetic input (3 of the 101 fail on the old tree, as do
  3 checks of the R314 test); 98 one-point mutants are all killed and the 11 that stay outside a stated scope go
  unnoticed.
- **Comments, docstrings and pages named routes, helpers, functions and library calls that do not exist, and counts
  that had drifted.** `web_ui_routes/static.py` named a route `/api/locales/` (the locales are served at
  `/static/locales/`) and a helper `_send_with_optional_compressed` (it is `_send_with_optional_gzip`); the debug text
  of the Bark route named `/api/notification/test-bark` (the route is `/api/test-bark`); a docstring of
  `notification_manager.py` named `_create_event` (it is `send_notification`); `scripts/silent_failure_audit.py` named
  a `module_level` that is `<module>`; four test docstrings had the same kind of slip (`serve_locale`,
  `/api/feedback-config`, FormatJS's `maxCacheSize`). The R321 lock-watchdog page justified its 30 s threshold with
  functions that do not exist (`append_task_to_queue`, `finalize_task_completion`, `atomic_write`), a P99.9 nobody
  measured, a user study nobody ran, an `auto_resubmit_timeout` default of 120 s (it is 240 s) and an HTTP-timeout row
  taken from gunicorn; it now says what the timer covers (the wait for the write lock plus the hold, which does only
  in-memory work) and when the dump comes (30 to 35 s after the request). The cold-start pages called the SSE event
  `task_status_change` (it is `task_changed`). The i18n page gave ICU4J a `MessageFormatter.formatWithBidiIsolate`
  (MessageFormat 2 has `Builder.setBidiIsolation`, a draft API since ICU 78), FormatJS a cache option `maxCacheSize`
  it does not have, day.js, luxon and date-fns-tz the relative-time thresholds of moment.js (only day.js's plugin
  keeps them) and an example comment naming `DOMPurify.sanitize` (the project does not use DOMPurify). The MCP tools
  pages shortened the middleware chain to four names (it has six, `ToolCallCounterMiddleware` and
  `DereferenceRefsMiddleware` among them), and the R308 page gave the suite of June as today's. Counts: the perf pages
  gave the number of tests in eight places, a glob and seven files (19, 24, 25, 22, 26, 27, 35 and 43; there are 86,
  45, 26, 23, 27, 28, 37 and 48); the release checklist put the version in 2 places of `package-lock.json` (it is 3)
  and listed four files for a manual bump (the script updates and checks six, and `uv.lock`);
  `docs/release-recovery.md` and its zh-CN twin spoke of six failure patterns (there are three) and of four Publish
  jobs after a failed build (three jobs follow it); the docs index called the troubleshooting page nine common
  problems (it has 21); the VS Code README said log lines are cut to 160 characters (the stdout preview is cut to
  240). The R416 invariant had the blind spot of the checklist: it compared 2 of the 3 version fields of
  `package-lock.json`, so a stale `packages/vscode` entry passed it and only `bump_version.py --check` noticed; it
  compares all three now. 134 new tests: every route a comment, a string of the code or a living page names is served
  by the real URL map (placeholders stand for any segment, a trailing slash or star names a family) and every asset
  file it names exists; every `_private` name in backticks is defined or used in the code (a short list of names that
  are not ours, each with its reason, and an entry that is a name of the repo after all, or that nothing writes any
  more, fails); every compound identifier in backticks is a word of the code, of the config and data files (a comment
  inside a data file does not count), of the tests, or is on a list of external names, each with its reason and, where
  the library can answer, checked in the library (`Context.enable_components` is importable, `Context.list_roots` is
  gone); the scanners are checked on synthetic input (4 of the 134 fail on the old tree, which holds 3 stale route
  mentions, 2 stale helpers and 16 stale identifiers); 244 one-point mutants, the 199 that bring a stale name back or
  break a check all killed and the 45 that stay outside a stated scope unnoticed.
- **Pages and templates named things the repository, or GitHub, does not have (R1090).** The README gave the suite as
  18,700+ tests and 2,300+ subtests across 40 audit cycles; at R1089 the suite ran 18,969 tests and 3,721 subtests,
  and `docs/code-reviews/` had closed cycle 52. The test that guards those numbers (R233) estimated subtests as 9 per
  `subTest` call site, the ratio of an old release (it is 14), so the README stayed 38% low with the guard green, and
  it did not look at the cycle count at all. The figures are 18,900+, 3,700+ and 50+ now, the estimate uses the
  measured ratio and says how to recalibrate it, and five tests keep the cycle claim at or below the newest closed
  cycle and at most 10 behind it (12 one-point mutants, all killed). The troubleshooting example that times the
  request the VS Code panel makes used port 8081, and the iOS Shortcuts example used `ai.local:8081`; the Web UI
  listens on 8080 unless told otherwise. `SUPPORT.md` promised an answer to a security report the same day while
  `SECURITY.md` promises 72 hours, and said that pull requests are tagged `needs-review` and that security-tagged ones
  go first, but the repository has neither label and nothing applies one (its labels are `bug`, `documentation`,
  `duplicate`, `enhancement`, `good first issue`, `help wanted`, `invalid`, `question`, `wontfix`, `dependencies` and
  `python:uv`); both pages say 72 hours now, and that pull requests are reviewed in the order they arrive, security
  fixes first. The header of `.github/release.yml` said its categories use the repository's labels; `security`,
  `breaking-change` and `ignore-for-release` are not among them and nothing creates them, and Dependabot's pull
  requests are left out by author, not sorted by label; it says so now. The two pull request templates told
  contributors to append `?template=PULL_REQUEST_TEMPLATE.zh-CN.md` to the URL, or to pick the file on the creation
  page; GitHub reads that parameter only from a `PULL_REQUEST_TEMPLATE/` subdirectory, so the file in `.github/` could
  not be selected, and the headers now say to copy the Chinese text into the description. The bug report form's
  example VS Code version (1.96.4) was below the extension's minimum (1.105.0). The i18n wrapper table of CONTRIBUTING
  sent a contributor to `static/js/i18n.js` for `_t`, `t` and `_tl`: `i18n.js` holds the `AIIA_I18N` namespace, `t` is
  the one of `app.js`, `_t` the one of `multi_task.js` (three more files keep a private copy), `_tl` is a
  fallback-string helper of `settings-manager.js`, and the wrapper that fills in locale parameters is `tl` of
  `webview.ts`, which the table did not list at all. The table now names every file, and 30 new tests check that the
  regex of the scanner recognises each wrapper and each wrapper is defined, outside comments, in every file its row
  lists, that both pages agree, that every registered wrapper some script defines is in the table, that the regex
  printed on the page is the scanner's, and that each `file` and `NAME` pair a living page points at names something
  the file defines (25 one-point mutants, all killed).
- **The docs said things the Web UI does not do, and left out things it does (R1091).** The page the Web UI serves at
  `/apidocs/` while Swagger is off (the default) linked to `#api-docs`, an anchor the README never had, and sent the
  reader to the README for "the complete API reference", which it does not hold; it links to `docs/api/index.md` now
  and says what that holds. `GET /api/capabilities` described `build_id` as the git short SHA, but nothing computes
  one: it is the value of the `AIIA_BUILD_ID` variable, empty when unset. `AIIA_BUILD_ID` and
  `AI_AGENT_ENABLE_SWAGGER` (the switch for `/apidocs/`) were on neither configuration page; both are in the 'Ops /
  debug env vars' section of both now. Five GET routes answered with fields their OpenAPI schema did not list:
  `/api/config` (`language`, `persistent`, `remaining_time`, `server_time`, `deadline` and seven label fields),
  `/api/system/sse-stats` (five fields), `/api/system/open-config-file/info` (`primary_path`), `/api/tasks` (the `max`
  of `stats`) and `/api/tasks/{task_id}` (seven label fields). `GET /api/tasks` documented a `completed_at` that no
  task carries, which is gone, while `GET /api/tasks/export`, the one route that does return it, had no schema for its
  JSON answer at all (R368 had been satisfied by the line the list never honoured); the export has one now, nine
  fields around the tasks and twenty per task. The request schema of `POST /api/tasks` listed none of the seven label
  keys the MCP server sends (`feedback_placeholder`, `header_label`, `loop_id`, `loop_objective`, `loop_phase`,
  `success_criteria`, `iteration_label`), nor the limits the route applies to them (200, 16, 64, 500, 32, 500 and 32
  characters). Three new guards: 18 tests ask every JSON `GET` route in two states and compare the answer with its
  schema in both directions, check the keys the MCP server sends against the request schema, and check that no string
  enum lists a value that YAML read as a boolean (an unquoted `off`); 14 tests check that every link into the
  repository (written in a file, built by the code, or on the page served at `/apidocs/`) lands on a file git knows
  and an anchor the file has; 12 tests check that every variable name with the project's prefixes that the package
  spells out is on both configuration pages, that the pages name nothing the package does not know, and that the two
  agree (35 one-point mutants, all killed).
- **The OpenAPI document left out keys the routes read, and got three sentences wrong (R1092).** `POST
  /api/update-notification-config` reads eight settings its schema never listed (`webIcon`, `webTimeout`,
  `autoRequestPermission`, `soundFile`, `soundMute`, `mobileOptimized`, `mobileVibrate`, `barkUrlTemplate`), takes
  every key in a second spelling (the snake_case of the config file; the camelCase one wins when both are given),
  ignores the five settings only the config file can change (`debug`, `system_enabled`, `retry_count`, `retry_delay`,
  `bark_timeout`) and answers 200 without changing anything when it knows none of the keys; all of that is written
  down now, with the clamping of `webTimeout` and `soundVolume`. `GET /api/get-notification-config` described its
  `config` as 'the complete configuration' and listed no property; it names its 23 settings now. `POST /api/test-bark`
  read `bark_url_template`, `POST /api/notify-new-tasks` read `task_ids` (an alias of `taskIds`; only the first 50 ids
  of at most 200 characters count, and `count` falls back on their number), `POST /api/tasks` still honours four old
  key names (`id`, `message`, `options`, `timeout`), `POST /api/submit` reads a JSON body (`task_id`, `feedback_text`
  with the old name `user_input`, `selected_options`, `images`) when the request has no form fields or files, and `GET
  /api/events` resumes after `last_event_id` (or the `Last-Event-ID` header a browser sends), replays the last 128
  events and says `gap_warning` when the gap is wider: none of that was in the document. Three sentences were wrong:
  `barkAction` sent the reader to the Bark documentation for values (`url`, `copy`, a full address) that are this
  project's own, `barkUrl` was said to default to `https://api.day.app/push` (the default is empty; that address is
  only the placeholder of the settings page), and the description of `POST /api/system/notifications/test` said
  `/api/test-bark` takes its parameters from a form (it reads a JSON body); a debug line of `/api/notify-new-tasks`
  named `/api/test-bark`. A new guard calls the 12 write routes that read a JSON body with a body that holds every key
  they can read, records the keys they ask for, and compares them with the schema in both directions (an unnamed key;
  a documented key nobody reads), checks that no route walks its whole body, that no write route escapes the scan,
  that every query parameter, header and form field a route reads is a parameter of its schema, and that every value a
  request enum lists is accepted while a value outside it is refused (36 tests; 44 one-point mutants, all killed). The
  longer docstrings broke `tests/test_notification_lazy_import.py`, whose three source checks looked for the lazy-load
  call within a fixed number of characters after each route's `def` (73 characters from failing at HEAD): they read
  the calls of the function from its syntax tree now, so a call that a comment or the docstring only mentions no
  longer counts (10 one-point mutants, all killed).
- **The Web UI settings page and the VS Code panel disagreed about a blank Bark Push URL or click-link template
  (R1093).** The panel showed, tested and saved `https://api.day.app/push` and `{base_url}/?task_id={task_id}` for an
  empty box; the page loaded the empty value, posted it and tested with it, and its Test button refused to run ('enter
  the Push URL and the Device Key first') although the box shows `https://api.day.app/push` as its placeholder. So one
  screen gave a working Bark and the other a silent 'Bark配置不完整', and a setting written by one screen was read
  differently by the other. The page now takes a blank or whitespace-only Push URL or template for the default when it
  loads the settings (from the server and from its copy in the browser), when it saves them and when it tests; its
  Test button asks for the Device Key alone and the warning (`status.configureBark`, all three languages) names only
  the key. The panel trims the two boxes and the two loaded values as well, so a URL of spaces is blank on both
  screens. The server is unchanged: a client that calls the REST route gets what it writes (an empty `bark_url` still
  means that Bark is not set up, and an explicit empty `bark_url` sent to `POST /api/test-bark` still cannot be sent,
  whereas an absent key means the day.app instance); the configuration pages and the schemas of
  `POST /api/update-notification-config` and `POST /api/test-bark` say so. A new guard runs the real
  `settings-manager.js`, `webview-settings-ui.js` and `webview-notify-core.js` in Node through 'loaded', 'saved' and
  'tested' with the same four inputs and requires the two screens to answer alike, checks the Test button, the copy in
  the browser and the reset, the behaviour of the server, that every spelling of the two defaults in code, locales,
  `config.toml.default` and the documentation is the same text, and the documentation (31 tests; 54 one-point mutants,
  all killed).
- **A guard of the build info passed only where Python was told not to write bytecode (R1094).** One test of R1081
  commits a copy of `process_meta.py` in a temporary repository and then loads the copy; loading wrote `__pycache__/`
  beside it, so `git status` listed an untracked directory and `git_dirty` was `yes` where the test wants `no`. It
  passed on a machine that sets `PYTHONDONTWRITEBYTECODE` and failed on one that does not (a CI runner), on every
  Python version. The loader of the guard now keeps Python from writing bytecode while it loads the copy, and a new
  test requires that loading a committed copy leaves no `.pyc` and no change in its repository. The product code is
  unchanged: in a real checkout `__pycache__/` is in `.gitignore` (28 tests; the two that fail on the old loader are
  the clean-tree test and the new one; 1 one-point mutant, killed).
- **Placeholders could not be read, three buttons showed no ring to a key press, and the headings skipped a level
  (R1102).** The page was used in a real browser (Chromium through CDP, dark and light theme, four widths, the
  emulated settings of the system), and three faults of the style turned up that a test of the markup cannot see.
  The grey of a placeholder is text, and the examples in the Bark fold (`https://api.day.app/push`, `minuet`) are the
  only hint of what a field takes, yet the six Bark fields had 3.9:1 (dark) and 3.5:1 (light) on their box, and 3.5:1
  on the lighter box of a field that has focus, where WCAG asks for 4.5:1; the textarea of the code dialog had no rule
  in the dark theme and showed the grey of the browser (2.7:1); and the panel of the extension never coloured a
  placeholder, so each one was the grey of the browser (2.4:1 on the input of a dark theme) although the theme has a
  colour for it. The Bark fields are now 68% (dark) and 65% (light) of the text colour, which is above 4.5:1 on the
  lightest box a placeholder meets and still lighter than a value that was typed; the code dialog has the rule of the
  feedback box; and the panel uses `--vscode-input-placeholderForeground`, with a mix of the text colour for a host
  that does not send it (an unset variable would make the placeholder as dark as typed text). The theme button, the
  settings button and the close button of a dialog set `outline: none` in a rule outside `@layer a11y`, and a rule
  outside a layer beats the layer, so the ring of the layer never showed on them. What a key press got was a halo of
  30% to 50% of the brand colour (1.9:1 against the header) and, for two of the three buttons in the light theme, the
  blue of `--border-focus` (2.3:1 to 2.9:1, a colour that is nowhere else on the page). The halo is now for a click or
  a tap (`:focus:not(:focus-visible)`, drawn as before, so R65 still holds) and a key press gets the ring of the layer
  (3.6:1 to 4.8:1); the dismiss button of the iOS banner had a ring of 55% (1.8:1 to 2.4:1) and gets the same ring.
  The page went from `h1` to `h3` (the three state panels), and a dialog began at `h3` and went on with `h4` and `h5`,
  so the list of headings of a screen reader had no second level and a checker reports a skipped level; the panel of
  the extension had three `h3` and nothing above them. The state panels and the two dialog titles are `h2` now, the
  sections `h3` and the groups `h4`. Each of these titles gets its size, margin and weight from a class, so what is
  drawn does not change (the computed style of the sixteen headings of the page was compared before and after in the
  browser and is the same), and the two selectors that named `h3` name `h2`. The new test computes the contrast from
  the colours of the style sheets and shows that it would fail for the old values, looks the rules of the rings up in
  the parsed sheet, reads the heading levels of both screens in document order, and checks that its reader of style
  sheets finds every rule (28 tests; 29 one-point mutants, all killed).
- **Under a Windows contrast theme the rings, the cross of the close button, the grip of the dock and the tab on show
  were gone (R1103).** The pages were opened in a real browser with the media feature `forced-colors: active`
  emulated through CDP. The browser then paints every text, border and background in the palette of the system and
  draws no shadow; a system colour such as `ButtonText` or `Highlight` is kept, an author colour is not. Four things
  were lost. Many controls take their outline away and draw the ring with a border colour or a shadow (the fields,
  the textareas, the buttons of the header), so a field with the focus looked like a field without it. The cross of
  the close button of a dialog (two bars with `background: currentColor`), the grip of the dock, the dot of the
  connection and the dots of the wait are backgrounds, and a background takes the colour of the page, so all of them
  were gone; the extension has the same grip and dots, and a light of the server whose three states (queued, passed,
  failed) were told apart by a grey, a green and a red that a contrast theme replaces by one colour, so the only sign
  of the server on its tab bar was gone as well. The tab of the task on show was told from the others by a tint and a
  border colour, and both are forced. A block `@media (forced-colors: active)` at the end of `main.css` and of
  `webview.css` now sets the style and the colour of the `:focus-visible` outline and nothing else (the width stays
  what `@layer a11y` gave, so the thick ring of a high contrast setting is kept), gives each of these shapes a system
  colour (the three states of the light get `ButtonText`, `Highlight` and `GrayText`, which differ in every contrast
  theme), and gives the tab on show a `Highlight` border and an underlined title (the underline does not rely on a
  colour at all). Every declaration is important, because the rules that it has to beat (the ring of a field, the
  colours of the light theme, a state class) are more specific. Nobody who does not use a contrast theme sees the
  block: the computed style of the shapes in the normal mode was compared with and without it in the browser and is
  the same. The new test finds the shapes in the parsed sheets by what they are (a pseudo-element with content and a
  background colour, or a small box with a background colour), so a shape that is added later and drawn the same way
  fails it until it has a forced colour; it reads the rules of the block back by selector, and it checks that the
  block holds no other selector (26 tests; 39 one-point mutants, all killed).
- **Notes were slanted in Chinese, Japanese and Korean, the prompt rows were a card inside a card, a press on a row
  button was not answered, and a bar had a stripe on one side (R1104).** The settings of the page and of the panel were
  looked at in a real browser (dark and light, 1100 and 390 px, Chinese and English), and four faults of the style
  turned up. The notes under a setting (`.setting-description`), the status of the custom sound, the preview of the
  text that was not sent and the hint of the shortcut help are set in `font-style: italic`. A font of these three
  languages has no italic, so the browser slants the upright glyphs by a shear, which breaks the strokes and the even
  grid of the characters, and every Chinese note of the settings was drawn that way. They are upright now for
  `:lang(zh)`, `:lang(ja)` and `:lang(ko)`; a language that has an italic keeps it, and the `em` of a markdown text is
  not touched, because it is the emphasis that the author of the text chose. The two prompt folds (R1100) drew a card
  around the fold and another around each row, so one group had two frames and two backgrounds, and the panel (R1101)
  already told its rows apart by a line. A row of the page is now told from the one before it by a line
  (`.prompt-row + .prompt-row`, in the light theme and on a phone too), and the first row has none. The buttons of a row
  have the tap highlight of the browser off and had no `:active` rule, so a click or a tap changed nothing until the
  action ran. The button now goes down by one pixel and its fill is stronger than on a hover (the transform is not
  animated, so the answer comes at once); a button that is off does neither; the panel buttons get the stronger fill.
  The bar that offers back the text that was not sent (R981) had a 3 px stripe of the brand colour on its left edge in
  both screens, which a detector of templated interfaces names first; the colour is on all four sides now (a blockquote
  of a markdown text keeps its bar, which is the convention of that element). The new test finds each italic in the
  parsed sheets and requires an upright rule for the three languages that wins the cascade (specificity and order are
  computed, and a test shows that the helper ranks selectors as the browser does), reads the rows by selector in each
  theme and width, compares the press rules with the hover rules, and lists every side border of 3 px or more with the
  reason that it stays; three tests of R1100 that locked the card were changed to lock the line (41 tests; 61 one-point
  mutants, all killed). In the browser the computed style was read for ten document languages, the rows were captured
  in four sizes and themes, the bar in both themes, and the press was held down with the mouse.
- **A keystroke in one task kept the next task alive (R1105).** While somebody types, the page and the panel keep the
  countdown alive: when 15 s are left they ask the server for 60 s more, and at zero they hold instead of sending the
  draft (R689, R883). "Somebody types" was one time stamp, the time of the last keystroke, and it was valid for 10 s
  whatever task was on screen. In a real run with a countdown of 10 s, a person typed an answer and sent it, the next
  task came up one second later, and its countdown took 69 s (8 s, then 60 s more) although nobody typed in it. The
  same happened when the person typed in one task and clicked the tab of another, and a task at zero was held for up
  to 10 s for the same reason. Only short countdowns were hit: the default of 240 s starts far above the 15 s of the
  trigger. The stamp has an owner now, the task that was on screen at the keystroke (`lastFeedbackTypingTaskId`, in the
  page and in the panel), and `isUserActivelyTyping()` is false while another task is on screen. It reads the task on
  screen when it is asked, so no hook is needed at the many places where the task changes, and a person who goes back
  to the task within 10 s still has the hold that was earned. A keystroke made when no task was on screen has no owner
  and counts for the task that comes next. In a real browser (task A typed in, then the tab of task B with a countdown
  of 20 s) B was extended to 80 s at once and was still open after 30 s; now B keeps 20 s and is answered at 19 s,
  while typing in a task itself still extends it (16 s left became 75 s). The tests run the real functions of the page
  and of the panel in Node (16 tests; 16 one-point mutants, all killed); the harnesses of R883 and R1050 declare the
  new variable.
- **The panel host read a stream framed with CRLF as one endless event (R1106).** The host of the VS Code extension
  reads the Web UI's event stream (`/api/events`) with its own parser, and that parser ended a line only at LF. The
  rules for server-sent events (WHATWG HTML) allow three line ends, CRLF, LF and a lone CR, and a proxy or a
  hand-written server may use CRLF. With CRLF every line kept a CR at its end, so the empty line that ends an event
  was never seen: no `task_changed`, `heartbeat` or `gap_warning` reached the host, the id of the last event was never
  remembered (a reconnect started from the beginning), and the `data:` lines of all events piled up in one pending
  event until the 1 MiB limit closed the stream. With the stream open, the host then learnt about new tasks only from
  its fallback poll, every 60 s. A byte order mark in front of a stream had a smaller effect of the same kind: it made
  the name of the first field unknown, so the first event lost its `id` and its type. The Web UI's own stream uses LF
  and the page reads it with the browser's `EventSource`, so the bundled server never showed the fault. `SseParser`
  (`packages/vscode/sse-parser.ts`) now ends a line at CRLF, LF or CR, remembers a CR at the end of a chunk so that the
  LF at the start of the next chunk is its second half and not an empty line, and drops one byte order mark in front of
  the stream (a mark inside the stream is still part of a field name). The limits and the speed are as before. A frame
  that is cut at any byte, also between the CR and the LF, gives the same events (27 parser tests, 16 of them new; the
  random streams of the existing test now also use CRLF, CR and mixed line ends; 21 one-point mutants, all killed),
  and a test in the real extension host sends a CRLF frame with `id: 7` and ends the stream: the second connection now
  asks to continue after 7 (it asked after nothing before).
- **A frozen task got its countdown back at the next settings change, and a restored task could get extra time
  (R1107).** Two small faults of the task queue. `POST /api/tasks/<id>/freeze` turns the countdown of one task off for
  good (neither front end has a button for it, so scripts and API callers use it). The task kept
  `auto_resubmit_timeout_explicit` false when it had been created without a timeout of its own, and the settings hot
  reload (`update_auto_resubmit_timeout_for_all`) writes the new default into every unanswered task that is not
  explicit. In a real run (default 240 s, one task frozen, `feedback.frontend_countdown` then changed to 120 in the
  config file) the frozen task had a countdown of 120 s again. The countdown counts from the creation of the task, so on
  an older task it is often over already and the page then sends the answer at once. A freeze is a value set for that
  one task, which is what the flag means (R702), so `Task.freeze_deadline()` now sets it; a refused freeze (already
  frozen, already answered) changes nothing, and the flag is saved and restored as before. The same run now keeps the
  frozen task at 0 s and moves the other task to 120 s. The second fault: when the queue is restored from its file, the
  age of a task is `now - created_at`. If the clock of the machine had been set back after the file was written,
  `created_at` is in the future and the age was negative, so the task got its timeout plus the size of the jump (a task
  dated one hour ahead showed 3 839 s of a 240 s countdown, one dated a day ahead 86 639 s). The age is never less than
  zero now, and the log line that says how long ago the file was saved no longer says "-3600s". The tests run the real
  queue on real files (11 tests; 13 one-point mutants, all killed).
- **The notification self-test judged by the old settings (R1108).** `POST /api/system/notifications/test` is the
  support route a user calls with `curl` to see what would be sent now. It read the notification settings from
  memory, and only the senders refresh that copy from the config file (`/api/notify-new-tasks`, and the MCP server for
  each new task). In a Web UI process that had sent nothing since the file was edited, the self-test therefore
  answered for the old file: with Bark switched on in the file it said that no provider was enabled, with Bark
  switched off it still sent. In a real run (Bark off at the start, switched on in the file, five seconds later) the
  old route answered `success: false, providers_dispatched: []` and the new one answers `success: true,
  providers_dispatched: ["bark"]`. The route now refreshes the settings from the file first, as the other sending
  routes do; when the refresh fails, the settings in memory stay in force and the self-test is not an error. The
  tests run the real route with a real `ConfigManager` on a real file (8 tests, 5 of them failing on the old code;
  8 one-point mutants, all killed).
- **Log lines of the MCP process: keys were written in full, and a line break could forge a log line (R1109).** The
  Web UI process cleans every log message before it writes it: NUL, line break and carriage return become `\x00`,
  `\n` and `\r`, and keys, passwords and URL credentials become `***REDACTED***`. The MCP process did not do this for
  the modules that log through the standard library (`task_queue`, `config_manager`, `config_utils`,
  `file_validator`, `i18n` and the FastMCP middleware loggers), because `server.py` replaces the route to loguru with a
  plain stderr handler. In a real run of the start-up path, a record with an `sk-` key wrote the key in full, and a
  task id with a line break wrote a second line that looked like an `ERROR` line. The stderr of the MCP process is the
  log panel of the MCP client. That handler now has a filter (`SanitizingFilter`) that applies the same cleaning step
  as the loguru path (`sanitize_log_text`) after the arguments are filled in. A record whose arguments do not fit is
  written as its template and the name of the error, never with the raw arguments. The traceback of `exc_info` is
  written as before. The tests also found a fault in the cleaning step on both paths: it escaped the line break first,
  so the letter `n` of `\n` stood in front of `sk-`, `ghp_`, `AKIA`, `hf_` or `eyJ`, the word boundary in the key
  rules failed, and a key at the start of a line was never redacted. The step now redacts first and escapes
  afterwards. 66 tests; 17 one-point mutants, all killed.
- **Bark settings: the note under a field sat too far to the right (R1110).** The note under the device key, the
  sound, the subtitle, the group and the other fields was indented as far as the words of a check box, so it started
  about 3 rem to the right of the field it explains. Only a phone had a rule against that, and only inside the
  "Push options" fold. The notes under the check boxes were off as well: 8 px on a wide screen and 16 px on a phone,
  because the box and the gap are smaller than the indent assumed. Every note now starts where it belongs at every
  width: under the edge of its field, under the words of its check box, or under the title for the base-URL check.
  Measured in a real browser at 1280, 768, 600, 481, 480, 360 and 320 px, in the light and the dark theme: all 14
  notes within 0.6 px. 8 tests tie each indent to the padding, the box and the gap of the label, so a later change of
  one of them is caught; 22 one-point mutants, all killed.
- **A fresh install served a third of its scripts without the minified copy, and many assets without the compressed
  copy (R1111).** The page takes the `.min` copy of a script or style sheet, and a `.br` or `.gz` copy of an asset,
  only when the copy is not older than its source. An installer writes the files of a wheel one after another, and
  `uv` writes them in parallel, so each file gets the time of its own write; about a third of the copies came out a
  few milliseconds older than their source (at most 96 ms in six installs of the wheel with `uv pip install`). They
  counted as stale. In a real run of the installed wheel, 8 to 12 of the 28 minified scripts and style sheets went
  out as the plain source, with one `stale minified asset` warning each in the log of the Web UI (the warning names
  `scripts/minify_assets.py`, which an installed package does not have), and 15 to 20 of the 72 checked assets
  went out without their compressed copy. Which files it hit changed with every install. A copy now counts as stale
  when its source is more than 10 seconds newer (`COPY_MTIME_SLACK_SECONDS`, one rule for both checks); a developer
  who edits a script and forgets to rebuild still gets the source and one warning. The same run on the fixed wheel:
  0 of 28 scripts served as source, 0 of 72 assets without their copy, no warning, in three installs with
  10 to 13 inverted minified copies each. 21 tests (the real css, js and locale files of the package, every copy 71 ms
  older than its source; the edges of the slack; a copy of unknown age); 19 one-point mutants, 18 killed, and the one
  that lives sets the slack to 2 s, which the stated range allows.
- **The CI gate rewrote `uv.lock` on a machine that uses a PyPI mirror (R1112).** The user-level uv config of such a
  machine names the mirror as the default index. Under that config `uv lock --check` calls the committed lock
  outdated, and a `uv run` without `--frozen` locks again: all 127 registry entries and every download URL turned into
  mirror URLs, the `size` and `upload-time` fields disappeared, and about 3000 lines of the working tree changed. The
  gate gave `--frozen` only to its `uv sync`; the 21 `uv run` commands after it had none, although the help text
  of `--ci` says the mode uses `--frozen`. One run left the rewrite in the working tree, and the next `git add -u`
  committed it. `--ci` now exports `UV_FROZEN=1`, which every `uv` command of the gate inherits; a local run without
  `--ci` stays as it was, because a developer who changes a dependency needs `uv run` to lock again. A real
  `uv run` against the committed lock under the mirror config changed 3184 lines before and 0 lines with
  `UV_FROZEN=1`. 10 tests: the real gate function with every command recorded (all 22 of its `uv` commands see
  the freeze, also the coverage run that builds its own environment; a local run does not force it; the freeze
  does not leak out of the call), and three checks that the committed lock names only `pypi.org` and
  `files.pythonhosted.org` and keeps the `size` and `upload-time` of its files (all three fail on the mirror rewrite
  from the earlier commit). 5 one-point mutants of the gate, all killed.
- **A key that is new to the config file landed under the banner of the next section (R1113).** A new version adds
  keys to an existing `config.toml` the first time the Web UI saves a setting. tomlkit writes a new key at the very
  end of the section, and that end holds the blank line and the banner comment of the next section. In a copy of a
  real config file, the 11 new Bark options came out between the `# Web UI Settings` banner and `[web_ui]`. The parser
  still read them as `[notification]` keys, but a person who opened the file took them for Web UI settings. The writer
  now puts a new key straight after the last key of its section, and the banner stays above its own header. A
  section with a sub-table, an indented section, a section made of dotted keys, and a value that is a table or a list
  of tables go to tomlkit as before. 4000 random layouts, written with the old and with the new code: the lines and
  the parsed data are the same in all of them; the old code had moved a banner in 757 of them, the new code in none
  that the old code had kept. 28 tests: the written text of 11 layouts, a real template saved by `ConfigManager`
  (no banner moves, the keys end up in `[notification]`, a second save changes nothing), and the fallback when
  tomlkit has no `_insert_at`. 14 one-point mutants, all killed.
- A full test run no longer fails when a test client drops its connection (R1114). One run of the CI gate ended with
  `1 error`: a handler thread of a test HTTP server got `ConnectionResetError` when a child process exited, the
  standard library printed its traceback to `sys.stderr`, that print failed with `Bad file descriptor`, and pytest
  recorded the dead thread as an error of the test that was ending. The same test file passed alone 3 times, and 25
  times under CPU load. `tests/conftest.py` now replaces `socketserver.BaseServer.handle_error` for the session: a
  `ConnectionError` is not printed, any other exception goes to the standard library version as before. 6 tests (3
  kinds of dropped connection print nothing; a `ValueError` and a `PermissionError` are still printed; the original
  stays reachable) and 7 one-point mutants, all killed.
- The CI gate printed five `WARN` blocks about locale values that repeat (R1115). The plain-language pass over the
  interface texts gave one value to two keys: `Open settings` (the settings button and the shortcut list), `Send reply`
  (the send button and the shortcut list, in the Web UI and in the extension) and `Test notification` (the test button
  and the title of the test notification, in both). `scripts/check_i18n_duplicate_values.py` keeps a list of values
  that repeat on purpose. That list still held `Submit feedback`, the old name of the second one, so the gate printed 5
  groups and exited with 0. The list now names the 3 new values and drops 7 entries that repeat nowhere (`Cancel`,
  `Retry`, `Submit feedback`, `Test notification failed`, `Test notification sent` and two Chinese texts). Two new
  tests keep it exact: a value that repeats must be on the list, and a value on the list must still repeat. A third
  runs the command on the real locale files and expects the single line `OK: no duplicate locale values above
  threshold`. The two exit-code tests had accepted any outcome; they now run on a sample with a duplicate and check
  the output and the code of both modes. 6 new tests and 18 one-point mutants, all killed.
- The test suite no longer fails in a checkout under `/tmp` (R1116). A worktree or a clone in `/private/tmp` is a
  normal place for a gate run, and 4 of the 19 tests in `tests/test_pytest_refuses_a_config_outside_temp_r1053.py`
  failed there, on Python 3.12, 3.13 and 3.14 alike. They used the checkout itself as the example of a place that is
  not temporary: `config.toml` and `tmp/config.toml` below it, a symlink that leads to it, and a relative
  `config.toml` with the checkout as the working directory. The samples now start at the root of the disk, which is
  never temporary. A new test runs the same checks from a copy that sits in a temporary directory, so a sample that
  leans on the checkout again fails in a normal run, not only in a run from `/tmp`. The whole file passes from a
  clone in `/private/tmp` (20 tests, as in place). 7 one-point mutants: 6 killed; the seventh deletes the assertions
  of the new test itself.
- The host test wrapper leaves out the line that VS Code prints about its file watcher when it quits (R1117). One run
  of the VS Code job in a Linux container ended with a red `crashed with code 15 and reason 'killed'` for the process
  of type `fileWatcher`, after the last test and with exit code 0. A second run of the same code did not print it. VS
  Code ends the watcher with SIGTERM when it quits and calls that a crash. `scripts/run_vscode_host_tests.mjs` now
  drops exactly that line, counts it and says so at the end, as it does for the network and launch-option lines. The
  pattern is anchored at both ends and names the process type, the code and the reason, so another process, another
  code, another reason or any added text still shows. 14 new tests (the real line, also in colour; 38 look-alikes that
  stay; both output streams; the plural; three kinds counted apart; a failing run keeps its exit code; the line ends a
  stack pass) and 26 one-point mutants, all killed.
- The VS Code job on Linux printed nine red `ERROR:` lines before its first test (R1118). The log of the v1.9.1 run on
  `ubuntu-latest` shows them: six `Failed to connect to the bus`, two `Failed to call method` and one `Exiting GPU
  process due to errors during initialization`. A runner has no D-Bus session and no GPU, Chromium logs every failed
  try, and none of it touches the tests. A bare container printed up to twenty such lines, and one more message:
  `Failed to send GpuControl.CreateCommandBuffer`. `scripts/run_vscode_host_tests.mjs` now drops exactly those
  messages (six forms in four patterns). The process id, the time and the source line of the Chromium log prefix may
  differ; the rest of each line must match from the first to the last character. The wrapper counts the lines and ends
  with `(left out N lines VS Code printed about a Linux machine with no D-Bus and no GPU)`. Every other Chromium line
  stays, such as a handshake failure, a GPU process that exited, or another D-Bus method. 19 new tests (the six real
  lines, with and without the space that GitHub's log trims; 174 look-alikes that stay; the start of the real
  `ubuntu-latest` log; the four kinds counted apart; a failing run keeps its exit code) and 70 one-point mutants, all
  killed.
- The Makefile and the pre-commit hooks no longer rewrite `uv.lock` on a machine that uses a PyPI mirror (R1119). R1112
  fixed the CI gate only. The commands that a developer starts had the same flaw: the 16 `uv run` lines of the
  Makefile, its `uv sync` and the 13 local hooks all ran without `--frozen`. A hook runs during `git commit`, so the
  rewrite landed in the working tree while a person committed. The real hook `check-brand-color-consistency`, started
  through `pre-commit run` under the mirror config, changed 1304 lines of `uv.lock` before and 0 lines now. Every
  `uv run` and `uv sync` of both files has `--frozen` now. A flag on one command does not reach the `uv` calls that a
  script makes, and the gate makes 21 `uv run` calls, so the Makefile also exports `UV_FROZEN=1`. `make ci` in a
  clean clone, with no `UV_FROZEN` in the environment and the mirror config in place, ran the whole gate (21498 tests
  passed) and left `uv.lock` as it was. `scripts/ci_gate.py` itself stays free to lock again when a developer calls it
  directly. A frozen recipe cannot take a new dependency, so a new target, `make lock`, runs
  `uv lock --default-index https://pypi.org/simple` with the freeze lifted for that one command. The flag matters: when
  `pyproject.toml` asked for one more package, a plain `uv lock` under the mirror config rewrote about 3200 lines of
  `uv.lock` into mirror URLs, and with the flag 11 lines were added (the package and its files). The Makefile, the
  workflow pages and the scripts README say to run `make lock` after a change to a dependency, and the troubleshooting
  page sends a drifted environment to `make install`. `scripts/dependency_audit.py` also called `uv export` without
  `--frozen`. An export locks again first, so the audit covered a lock that nobody had committed. It now reads the
  committed lock. 15 new tests (every `uv` command of the Makefile and of the hooks; the dry run of `make` itself; the
  variable that `make` exports to a recipe; `make lock`, `make install` and `make test` run against a stand-in for
  `uv`, which records the freeze variable and the arguments it got; the lock recipe is the only line that lifts the
  freeze; the export on a copy of the project whose lock is out of date on purpose: it exits with 0, lists no new
  package and leaves the lock alone; the scanner on sample lines with a modifier, a chain, a pipe, `uvx` and a quoted
  `uv run`). Three older tests that quoted the old command text now quote the new one. 66 one-point mutants, 65 killed;
  the one that lives lowers a floor on the command count, and the real files clear that floor by a wide margin.
- A stop of the config file watcher that a change callback undoes no longer leaves a second watcher thread behind
  (R1120). The web UI registers change callbacks that call `get_config()`, and `get_config()` starts the watcher when it
  is not running. All watcher threads shared one stop signal, and every start cleared it. So when the watcher was
  stopped while such a callback was still running, the callback started a new watcher, the signal was clear again, and
  the old thread never saw its stop: it ran on beside the new one, and both reloaded the file and ran the callbacks.
  Each start now makes a stop signal of its own for its thread, and the loop ends when its own signal is set. A stop
  reaches the thread it was meant for, and the call that stops the watcher returns as soon as that thread has left. A
  probe with a callback that calls `get_config()` and a config file that changes all the time stopped the watcher 400
  times: before, each stop waited out the one-second join and the run took about seven minutes; now the same run takes
  about 25 s and leaves no thread behind. The watcher still starts again when a callback calls `get_config()`: that is
  what the call is for. A full test run failed once on this: `test_start_stop_file_watcher` stopped the watcher of the
  process-wide config manager and then expected it to stay stopped. In that run, four `xdist` workers shared one
  config file (`AI_INTERVENTION_AGENT_CONFIG_FILE` was set to a path of its own), a write by one worker started the
  callbacks that earlier tests had left on the manager of another, and a callback started the watcher again. Under the
  same stress, the old test body failed in 200 of 200 rounds and a body that uses its own `ConfigManager` in 0 of 200.
  Two tests (`test_start_stop_file_watcher` and `test_file_watcher_start_stop`) now use their own `ConfigManager`. 6
  new tests (the stop that a callback undoes, with an interval that nobody waits for; a stop that nothing undoes; a
  new signal for each start that leaves the old one set; a loop whose signal is already set does not look at the file,
  given as argument and as the signal of the manager; the loop waits one interval between two checks). 12 one-point
  mutants, all killed, and 30 runs of the new file under eight busy processes without a failure.
- The release path keeps `uv.lock` as it is on a machine that uses a PyPI mirror (R1121). R1119 closed the Makefile
  and the hooks, and four places were left. `bump_version.py X.Y.Z --ci-gate` started `ci_gate.py` with a plain
  `uv run`, right after the version sync had changed `uv.lock`. `scripts/run_coverage.sh` made up to three plain
  `uv run` calls. The fix commands that the CVE check prints (`uv lock --upgrade-package <pkg>`, `uv sync`,
  `uv run pytest`) rewrote the lock under the mirror config. The release checklist, the recovery pages and the
  workflow pages listed `uv` commands without a freeze, and a `git add -A` after them carries the rewrite into the
  release commit. A probe with the real `bump_version.py 1.9.2 --ci-gate` and a gate stand-in that makes one plain
  `uv run` call, under the mirror config, changed 1305 lines of `uv.lock` before and changes 1 line now (the version).
  The gate command has `--frozen` now, and its child process gets `UV_FROZEN=1`, because a flag does not reach the
  `uv` calls that `ci_gate.py` makes. `run_coverage.sh` exports the variable. The CVE hint prints the frozen `uv sync`
  and `uv run`, and a `uv lock` that lifts the freeze (`env -u UV_FROZEN`) and names the public index. The release
  pages say to run `export UV_FROZEN=1` first. Two commands cannot run frozen, `uv lock` and `uv lock --check`, so the
  recovery pages lift the freeze for them. Both name the public index: without it, `uv lock --check` calls a good lock
  outdated under the mirror config, and with it the check resolves 124 packages and exits with 0. A new pre-commit
  hook, `check-uv-lock-is-public`, runs when `uv.lock` is staged. It runs the CI tests that require public hosts and
  sources in the lock, so a commit of a rewritten lock stops on the developer's machine instead of in CI. The hook
  passes on the committed lock and fails with the message of the CI test on a rewritten one. `scripts/ci_gate.py`
  itself stays free to lock again when a developer calls it directly. 27 new tests (the gate command, the environment
  of its child and the environment of the caller; the coverage script against a stand-in for `uv`, with each
  combination of the two report flags; the CVE hint; the export note on five release pages and every `uv lock` line on
  them; the file pattern and the command of the hook, and a run of its selector). One older test that quoted the old
  gate command now quotes the new one. 37 one-point mutants, all killed.
- The short page that the server writes when it cannot render `not_found.html` says `lang="en"` over its English text.
  It said `zh-CN`, so a browser or a screen reader was told that the English text was Chinese. A test covers both 404
  pages.
- A compressed static response closes its file. When a browser asked for the notification service worker or an SVG icon,
  Python warned about an unclosed file in development mode (`ResourceWarning`). flask-compress swaps the body of a
  response that it compresses, and the swap dropped the only call that closes the file. `StaticRoutesMixin` now hangs
  the close call on the response before flask-compress runs. A test asks for every static URL with `Accept-Encoding:
  zstd, br` and checks that no file stays open.
- A full test run leaves quietly. In some `xdist` workers, a test that reloads `enhanced_logging` put the `stderr` sink
  back, and the exit callback of the service manager then printed four `DEBUG` and `INFO` lines to the terminal after
  the last test (two of six full runs showed them). The session fixture of `tests/conftest.py` now removes the sinks
  again when the session ends. `tests/test_pytest_default_run_is_quiet.py` starts a fresh pytest process with such a
  test, with and without the fixture.

### Security

- Refresh `uv.lock` so the Python half of the dependency gate (`scripts/dependency_audit.py`, which
  the pull-request and the release workflow both run) passes again (R1046). `pip-audit` passed on
  the 1.9.1 lock on 2026-10-28 and now reports two advisories in it, both in `joserfc` 1.6.8:
  GHSA-jpxq-7h8p-2q76 (CVE-2026-119283, fixed in 1.7.5: `jwe.decrypt_json()` took a `recipients`
  list of any length and ran one private-key decryption per entry) and GHSA-9pg5-8c7x-5hfx
  (CVE-2026-119284, fixed in 1.7.6: the size limits of a compact JWS were checked only after
  `bytes.split()` had copied the segments). `uv lock --upgrade-package joserfc` moves exactly that
  package, 1.6.8 → 1.8.0: `uv.lock` changes by 6 lines and `pyproject.toml` is unchanged. This
  project does not call `joserfc`; `fastmcp` loads it at start-up, but only its authentication
  providers (JWT verification, OAuth proxy) hand it a token, and this server runs over stdio
  without authentication, so nothing here was exposed: it was the locked development and CI
  environment that was behind. `pip-audit` finds no known vulnerability in the 110 packages again.
- Hold `glob` and `minimatch` at their patched majors so the npm half of the dependency gate passes
  again (R1047). Two advisories published on 2026-10-30, two days after 1.9.1, stop the audit step
  of the `Tests` workflow on the Python 3.11 job of every pull request since: all four Dependabot
  runs of 2026-11-01 and 2026-11-04 end there. GHSA-3g3m-2fjr-6pw4 is an AbortSignal cancellation
  bypass in `glob` 9.0.0 to 14.0.1 that allows filesystem traversal after the timeout;
  GHSA-g3hv-75wg-m249 is a potential denial of service through globparts amplification in
  `minimatch` 7.0.0 to 11.0.0. Both sit in the dev toolchain of `packages/vscode` (ESLint, Mocha,
  c8, the VS Code test runner) and in no shipped artifact: the wheel has no `node_modules`, and the
  VSIX is staged from a file list and packed with `--no-dependencies`. No update could move them:
  the latest `@vscode/test-cli`, `mocha`, `test-exclude` (under `c8`) and `eslint` still ask for
  `glob` 13 or `minimatch` 10 at the newest, the first patched copies are `glob` 14.0.2 and
  `minimatch` 11.0.1, and `npm audit` offers no fix but a downgrade of ESLint. The root `overrides`,
  which already hold `flatted`, `serialize-javascript` and `diff`, now also hold `glob` at
  `^14.0.4` and `minimatch` at `^11.0.5`: the lock goes from 13.0.6 / 10.5.0 and 10.2.5 / 9.0.9 to
  one copy each (14.0.4 and 11.0.5) and 25 dev packages fewer (26 leave, Mocha's private `glob` 10
  tree and what only it needed; `@isaacs/nonrecursive-glob-match`, which `minimatch` 11 asks for,
  joins); nothing else in it moves but `path-scurry` 2.0.2 to 3.0.0 and `lru-cache` 11.5.2 to
  11.5.3. The tree was tried before it was kept: `npm ci` and `npm audit` are clean with npm
  12.2.2 and with npm 11.19.1 (the npm of Node 24 on CI), `tsc` and ESLint 10.13.0 print nothing,
  the 162 host tests pass inside VS Code (2 pending, as before), and Mocha's glob lookup, `c8` and
  both libraries' own APIs work with the new copies. `docs/security/dependency-audit.md` has
  the triage and the condition for dropping the two entries again.
- Close a hole in `marked`'s raw-block handling and stop passing raw HTML through on the server (R1058).
  `marked` escapes the text of a message, except after a tag that opens a raw block (`<code>`, `<pre>`, `<kbd>`,
  `<script>`, ...): it marks the text that follows `escaped` and emits it as it is, expecting that tag to come out
  as HTML. The page and the panel's fallback dropped the tag but kept the flag, so `t <code><img src=x onerror=alert(1)
  more` put a real `<img>` with a handler into the document. The page's content-security policy (no inline
  scripts or handlers) and, in the panel, `sanitizePromptHtml` were all that stood between that text and the
  document; no exploit was built, but the renderer itself did not limit what a message could create. A
  `walkTokens` hook in the three `marked` configurations (`app.js`, `multi_task.js`, `webview-ui.js`) now clears
  the flag, so the text is escaped as everywhere else. The server's Python-Markdown passed raw HTML through into
  `prompt_html` (read only by the panel, which cleans it again); it now shows all of it as text, `<br>` aside, and
  the docstring of `render_markdown`, which said that the library takes care of it, says what is true: the output
  has no raw HTML, but `attr_list` can still give an element attributes, so whoever reads `prompt_html` still
  sanitises it.
- Refresh `uv.lock` again so the Python half of the dependency gate passes (`scripts/dependency_audit.py`). `pip-audit`
  now reports two advisories in the lock. `dnspython` 2.9.0: GHSA-vvf4-9x63-8xvv (CVE-2026-128089, fixed in 2.9.2),
  a `WKS` record with a service number above 65535 in zone-file text makes the parser allocate far too much memory.
  `opentelemetry-api` 1.45.1: GHSA-mf5v-w3w3-f6cg (CVE-2026-126360, fixed in 1.45.2), a crafted `traceparent` value
  makes the W3C trace-context parser run in quadratic time. `uv lock --upgrade-package dnspython --upgrade-package
  opentelemetry-api` moves exactly these two packages: `uv.lock` changes by 12 lines and `pyproject.toml` is
  unchanged. This project does not import either package. `dnspython` arrives through `email-validator` (the `email`
  extra of `pydantic`, asked for by `fastmcp`), `opentelemetry-api` through `mcp` and `fastmcp`. Both audit gates
  (`--gate pr` and `--gate release`) pass again.

### Changed

- Rewrite the outward-facing text of the project in plain, short sentences. This covers the comments and
  docstrings of the source, the scripts and the tests, the assertion messages, the wordy strings of the Web UI and
  the VS Code panel, and the pages under `docs/`. Process labels (`R123`, `CR#12`, `cycle-N`) no longer appear in
  comments, docs or test descriptions; this file and the test file names keep them. Pages under `docs/` that only
  recorded how a past round went (cycle records, decision records, code reviews, triage notes, dated security
  snapshots) are removed, and the git history keeps them. The contributor guide lists the invariant tests as ten
  families, not as one row per round. The released sections of this file are shorter. Only wording changes; the logic is the same.
- Make the output of the tests and the tools free of warning and error lines. A plain `pytest` run no longer prints
  the `WARNING` and `ERROR` log lines (and the tracebacks) that tests write on purpose when they walk a failure path:
  `log_cli` is off in `pytest.ini`, as it already was in `scripts/ci_gate.py`. A test that fails still prints its log,
  and `--log-cli-level=INFO` turns the live log on. `test_returns_float_when_healthy` no longer depends on the order
  of the tests (run alone, the process had just started and the uptime rounded to `0.0`). `npm test` in the root of
  the repository runs the VS Code tests; it used to print `Error: no test specified`. The size line of the VSIX build
  says `提醒线` and `上限` and no longer says `warn threshold`.
- Fix statements in the docs that the code did not back. The docs said that four middleware run where six do; that
  the MCP server adds a task to its own queue (the Web UI process holds the queue); that a bad language in the
  environment keeps the value of the file (it falls back to `auto`); that `AI_INTERVENTION_AGENT_CONFIG_FILE` stops
  the migration of a JSON config (it does not); that the skill picker scans `.cursor`, `.claude` and `.codex` (it
  scans `.agents` too); that `release.yml` runs PyPI, Open VSX and the GitHub Release one after another (Open VSX runs
  next to PyPI, and the Release waits for PyPI only); and that the `Tests` workflow runs on a tag push (it runs when a
  commit reaches `main`). `tests/test_docs_say_what_the_code_does.py` keeps these facts true.
- Fix more statements in the docs that the code did not back. `AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE` sets the language
  of the push titles that the MCP server sends, and the `language` that `--print-config` shows. The Web UI page does not
  read it, but the configuration guide, both READMEs and the `--help` text said that it sets the language of the page.
  The health endpoint does not show merged values: it shows the path of the config file and the env vars that are set,
  and the guide said that both views show merged values. The architecture diagram drew the call to the notification
  manager from the task queue; the MCP server makes it, after the Web UI has accepted the task. The performance guide
  named `_HAS_*` flags that do not exist; it names `NOTIFICATION_AVAILABLE` and `_LazyHttpx` now. The dev-mode rule of
  the configuration guide said that `pyproject.toml` sits next to `config_manager.py`; it sits two directories above.
  The English configuration guide now says, as the Chinese one did, that a bare `-p 8080:8080` exposes the page that
  shows the Bark device key. The Chinese contributor guide says that `✅` also covers migrations, as the English one
  does, and the Chinese README of the VS Code extension names the `Cmd+Shift+P` shortcut for macOS. A second check of
  the other docs found more. The MCP tools guide showed `image/png` as the type of every returned image; the type is
  the type of the upload, and `image/jpeg` when the upload names none. It left out that a timeout follows
  `resubmit_followups` after the first unanswered round, and that the third failure in a row stops the agent. The
  workflow guide showed `--ci --with-coverage` as the CI mode; the CI workflow measures coverage on one Python version
  only. The deployment guide told you to send the API token "where required" to the local-only routes; only the last
  three of the five routes accept it. The release recovery page left out the version check and the dependency audit of
  the build job. The release checklist did not say that Open VSX publishes only when `OPEN_VSX_TOKEN` is set, and its
  note on an empty `[Unreleased]` section left out that the freshness check fails only while commits exist after the
  latest tag. The troubleshooting guide pointed to the `DEBUG` log for a line that the code writes at `ERROR`
  level, and gave the task snapshot path without the package directory. The noise levels page gave toast times without
  saying that they hold for the VS Code panel only, and named key namespaces that do not exist. The README of the VS
  Code extension told you to press `F5` in the repository root; the repository has no `launch.json`, so it now says to
  compile, open `packages/vscode`, and pick **VS Code Extension Development**. The scripts index listed the targets
  `make docs`, `docs-check`, `lint`, `test`, `dependency-audit` and `pre-commit` without the commands that the Makefile
  runs. It said that `perf_e2e_bench.py` times the `interactive_feedback` tool (it times the Web UI), and that the
  changelog freshness check needs a non-empty `[Unreleased]` section (it needs text under at least one `###` heading).
  A comment in `dependabot.yml` gave Python packages as examples for the runtime dependencies of the npm group; neither
  `package.json` has any. The configuration guide and the template said that `notification.debug` applies with the other
  `notification.*` keys. The notification manager sets its log level once, when it starts, so that key needs a restart.
  The contributor guide named a constant that does not exist (`KNOWN_SSE_EVENTS`; the registry is `EVENT_SCHEMAS`). Its
  table said that documented commands run (the test checks that they exist), that the link test follows relative links
  (it checks absolute GitHub links), that the reference test resolves symbols (it resolves paths), and that the contrast
  test covers brand colors only (it covers every opaque background). It also left out parts of four other tests. The
  README of the VS Code extension said that the pseudo-locale works "without leaving English"; it now says what the
  settings page says. The architecture diagrams drew a "Web Notification API" edge and listed the browser among the
  channels of the notification manager. The manager sends the system notification and the Bark push. The page shows its
  own browser notification and plays its own sound. The sequence diagrams showed a Yes/No choice (the page has none),
  an SSE event that reaches the agent (the agent gets the tool result), and `ctx.info` on the wrong arrow. The English
  failure-and-recovery diagram did not render: a semicolon in one note ends a statement in Mermaid, so the line was a
  parse error. The performance guide gave budgets for two imports that the cold-start test never checks. The test and
  the guide now list the three steps and the full sequence. The dependency audit page now says that the three gate
  levels run the same checks, and that `mocha` keeps only the exception for the `brace-expansion` chain. The same test
  file keeps these facts true.
- Use one spelling, American English, in the text that readers see: the docs, the GitHub templates, the `Makefile` and
  its help text, the scripts, and the Python docstrings (`behavior`, `catalog`, `color`, `normalize`, `serialize`).
  Two strings that a program can read change with it: the log line `Skill catalog scan failed` and the description of
  the `task_id` field of `interactive_feedback`. The header of the `Makefile` and the last lines of `make help` are
  shorter now. `tests/test_outward_text_uses_american_spelling.py` keeps the text in this form.
- Write the editor as "VS Code" (not "VSCode") in the issue templates, the security policy, and the messages and help
  texts of the scripts. The error `VS Code 缺少 aiia.* key` of `check_locales.py` and the `[VS Code]` label of the locale
  scripts change with it. The workflow `VSCode Extension (Lint/Test)` and the job `Publish VSCode Extension to Open VSX`
  keep their names, because GitHub shows them as check names. The docs and the API index also write "frontend" and
  "startup" in one form. The same test file keeps the text in this form.
- Fix statements in docstrings, Swagger blocks, log lines and dialog texts that the code did not back. The Swagger
  block of `POST /api/tasks/<id>/activate` listed a 404 that the route never returns, and the block of `/api/update`
  said that it checks the task ID (it does not). The `extends_max` field of the deadline routes is the quota of manual
  extensions, not the cap of the typing path. The `task_changed` event no longer lists the states `failed` and
  `cancelled`, which a task does not have. The `HELP` line of the SSE heartbeat metric describes the frame that the
  server sends. The `TaskQueue` docstring warns that a write lock taken while a read lock is held waits forever. The
  confirmation dialog of "Reset to defaults" in the three Web UI languages now names the three settings that the reset
  also writes and that the page does not show (backend max wait, skill folders, local image folders). Only text
  changes; the logic is the same. `tests/test_texts_in_the_code_say_what_the_code_does.py` keeps three of these facts
  true.
- Fix more comments and docs that the code did not back, and repair comments in which an earlier label removal left
  half a sentence. `docs/noise-levels.md` now says that it is a convention for new code (the VS Code panel has no
  shared `notify()` function, no rate caps and no escalation breaker). `docs/configuration.md` describes the probes
  of the MCP server at the end of the first wait (up to 50, each waits the rest of the countdown plus 40 s).
  `docs/troubleshooting.md` says that `web_ui.log_level = "ERROR"` hides the `server.boot` line only after a restart
  of the MCP server. `docs/architecture.md` names `data/tasks-<port>.json` and says that the MCP server listens on
  no port. `scripts/README.md` says that the locale parity gate compares `en`, `zh-CN` and `zh-TW` (the pseudo
  locale is checked by `gen_pseudo_locale.py --check`), and the README says that mDNS publishes for every bind
  address that is not a loopback address. The comments in the page scripts and the VS Code panel now say what the
  code does (toast times, image size limits, resubmit prompts, the iOS banner flag, the theme). Two comments that
  stopped in the middle of a sentence are whole again, in `process_meta.py` and `system.py`.
- Plainer status texts. The connection status of the Web UI ("Connected. Live updates are on."), the hint after the
  server stops, and the toast of the Bark test page no longer use a dash between two clauses (the three languages;
  the Chinese texts use a comma). The module lines of the generated API index, the descriptions of two SSE events,
  and the fallback page for disabled API docs read the same way. The two Grafana dashboard files carry a plain
  `__comment` field in place of `__comment_r220` and `__comment_r224`.
- Fix docs and comments that stated a rule the code does not follow. With the countdown on, `backend_max_wait` only
  caps the first backend wait; the probes that follow keep the MCP server waiting until the countdown ends. The
  config template, `docs/configuration.md`, `docs/mcp_tools.md` and the `calculate_backend_timeout` docstring said
  that the 260 s floor and the cap apply in every case. Other fixes: the macOS row of the notification table (the
  server's system channel needs `pyobjus`, and the VS Code extension uses `macos_native_enabled`), the host and origin
  lists that `create_app` builds, the proxy check in `docs/deployment.md`, the example timeout (`超时: 280秒`) in the
  troubleshooting guide, the rule of `perf_gate.py` (a rise over the baseline, not the median itself), the cold-start
  budgets (the two import steps are not timed alone), the precompress hook (it does not watch `static/lottie`), the
  `mocha` exception in `docs/security/dependency-audit.md`, the placeholder bullet in the release checklist, the MCP
  wait loop (it sends no `Last-Event-ID`), the SSH tunnel port in `SECURITY.md`, the i18n parity paragraph (language
  detection differs on purpose), and the comments of five scripts (`check_tag_push_safety.py` named an unrelated tool
  in its CVE hint, `ci_gate.py` runs both i18n report scripts, and its coverage help named the wrong path).
  The help text of `--print-config` now lists everything the JSON has (`using_defaults`, the other config sections
  with secret values redacted, `env_overrides`). The two PR templates no longer list the VS Code AppleScript file under
  the MCP server.
  Three comments in the Python notification code named things that do not exist there (a DingTalk channel, and
  `osascript` in the server; the VS Code extension shows the macOS banners), and the API description of
  `macosNativeEnabled` said that the backend delivers them. They are fixed.
  The two 400 texts for a bad JSON request body now say what to send: valid JSON with `Content-Type: application/json`,
  and a JSON object, not an array or a single value. The `error` codes did not change. The text for a notification
  update that has no fields to change now says so ("No notification config fields to update were found in the request").
- Finish the comments that an old comment cleanup cut off after their first line. Twelve comments stopped in the
  middle of a sentence: the six metric and token comments in `system.py`, the log ring buffer in `enhanced_logging.py`,
  the latency histogram in `mcp_tool_call_metrics.py`, the `AIIA-XSS-SAFE` note in both `i18n.js` files, the ESLint
  override in `packages/vscode/eslint.config.mjs`, and a comment in `web_ui_routes/static.py`. They now say what the removed lines said, in whole sentences. Only
  comments changed; the precompressed copy of `static/js/i18n.js` follows its source.
- Use Chinese punctuation in the Swagger descriptions of the task, feedback and system routes: full-width brackets and
  commas, and `最多 32 个字符` in place of `≤32 chars`. 68 description lines changed. The spec keeps the same shape.
- Use Chinese punctuation in the Chinese comments and docstrings of the tests: full-width brackets, commas, semicolons,
  colons and full stops. Code spans, tuple notation and brace groups keep their ASCII marks. 332 comments and
  docstrings in 119 test files changed. No code and no assertion changed.
- Plainer English in the interface texts: the three hints under the feedback settings, the notes about browser
  support, the notification fallback messages, the "could not stop the service" messages, the Bark, audio and file
  errors, the Bark base-URL notes of the VS Code panel, and the three Bark test messages of the server. Short sentences
  replace the comma and semicolon chains. The three hints keep the same text in the HTML of the Web UI, so the page
  reads the same before the script starts. In Chinese, five texts that put an ASCII colon before a value use the
  full-width colon now, with their zh-TW copies and the Bark push for a new task.
- Readable `--help` output for the scripts. Four scripts (`check_changelog_freshness.py`, `check_i18n_orphan_keys.py`,
  `check_i18n_param_signatures.py` and `gen_pseudo_locale.py`) print their description with its line breaks, not as
  one run-on paragraph. The Chinese help of eight scripts uses full-width brackets and plain Chinese in place of
  English fragments such as `exit 1 if 任意文件 stale`.
- The check of the test count in the README runs `uv run --frozen pytest`. Without `--frozen`, `uv` re-locked the
  project on every test run, and a package index other than the one in `uv.lock` (a mirror, for example) made it
  rewrite `uv.lock`.
- Remove `FORCE_JAVASCRIPT_ACTIONS_TO_NODE24` from seven workflows (`actionlint`, `bump_version`, `codeql`,
  `dependency-review`, `release`, `test` and `vscode`). The setting tried Node 24 before GitHub switched to it. GitHub
  made Node 24 the default for JavaScript actions in June 2026 and removed Node 20 on 2026-09-23, so the setting does
  nothing now, and its comment was out of date. The comment in `scorecard.yml` lost its sentence about the Node 24 check.
- Two Chinese interface texts lose their English jargon. The subtitle of the keyboard cheat sheet said "在任意
  input/textarea 之外按 ?", and the Bark URL template hint said "事件 metadata 未提供具体 URL". They read "在输入框之外按
  ?" and "事件没有提供具体 URL" now, in zh-CN and zh-TW. The VS Code panel already used the second wording. The
  precompressed copies of the two locale files follow their sources.
- The 404 page of the Web UI speaks the language of the main page. It was English only. A short inline script now
  reads the language that the main page saved (or else the language of the browser) and shows the page in zh-CN or
  zh-TW. The HTML stays English, so the page still works when the script cannot run. The script uses the same rules as
  `offline.html`, and a test runs it in Node for each rule.
- One plain vocabulary on every screen. A question is what the AI sends. A reply is what you send back. An auto-reply is
  the reply that the page sends when the countdown ends. The screens no longer say "auto-resubmit" or "suffix", and
  they say "question" where they said "task". This holds for the Web UI, the VS Code panel, the notifications, the 404
  and offline pages, the extension manifest, the READMEs and the guides, in English, Simplified Chinese and Traditional
  Chinese. Config keys and API fields keep their names, so old files and scripts work as before.
  `tests/test_the_screens_use_one_vocabulary.py` keeps the retired words out of the locale files.
- The settings follow what you want to do. The Web UI has three groups: **Notifications**, **Replies** and **General**.
  The VS Code panel has the first two. Rows that you rarely need sit in folds: the Bark options, the wording from the
  2nd auto-reply, the different text for some questions, the notification check and the keyboard shortcuts. Rows that
  an ordinary user cannot act on are gone. One of them is the control for `mobile_optimized`, which no code reads (the
  key stays valid in `config.toml`). The labels of the select boxes are short enough to show in full on a 360 px
  screen.
- New pages `docs/product.md` and `docs/product.zh-CN.md` describe the product on one page: what it does, a map of its
  features, the path of one question as a flowchart, and the decisions that keep it small. The READMEs and the docs
  index link to both. The configuration guide and the config file call the text added to every reply by the name that
  the settings use.
- The 404 page and the offline page drop their em dashes. The button of the 404 page reaches AA contrast in both
  themes. The offline cache is named `aiia-offline-v7`, because the page changed, and the service worker deletes
  `aiia-offline-v6` when it activates. The toast that shows when the browser blocks system notifications joins its two
  sentences with a full stop and keeps the text of the question as it is.
- The twelve README screenshots show the new screens: Chinese, light and dark theme, desktop and phone, with a
  question, with no question, and with the settings open.
- Fix texts that named things the code does not have or do. The OpenAPI text of six task routes said that
  `header_label` shows as a chip above the prompt. It is the name of the task tab, as the tool description says. The
  tool description of `interactive_feedback` said that `summary` and `prompt` are ignored when `message` is given. The
  server also uses them when `message` is blank, and the text says so now. It said that an item of
  `predefined_options` that is not a string or an object is dropped. A `[label, default]` pair is valid too, and the
  text names it. Both architecture guides called the options chips; they are checkboxes. The product pages said that a
  user can add time to a countdown by hand, 3 times. Neither screen has a control for it: the Web UI and the VS Code
  panel send only the typing extension, and `POST /api/tasks/{id}/extend` takes the 3 manual extensions. The pages say
  so now. They also said that both settings screens fold **Notification check** and **Keyboard shortcuts**; only the
  web page has them, and the VS Code panel has **Config file** instead of **General**. The troubleshooting page said
  that the AI is asked to call again after two failed calls. The first two failures in a row get that prompt, and the
  third gets the reason and a stop, as the tools guide says. The text area is the reply box in the configuration
  guides, `config.toml.default`, the skill picker texts and the API reference; they said feedback box. The zh-TW files
  of the Web UI and the VS Code panel carried a `translationNote` that pointed at an internal planning section. The
  note and the generator that writes it no longer do. Thirteen test files lose work-package labels (`T1`, `C10a` to
  `C10d`) and the name of a planning file that is not in the repository, from their docstrings and assertion messages.
  A test keeps every page text free of a bell icon, which the page does not have. New tests keep the facts true:
  `tests/test_tool_description_says_what_blank_and_odd_inputs_do.py` (served tool text, the blank-message fallback and
  the pair shape), and new cases in `tests/test_notification_troubleshooting_names_the_controls_r965.py`,
  `tests/test_header_label_said_as_a_tab_name_r998.py` and `tests/test_docs_say_what_the_code_does.py`.
- Fix more text that did not match the code. `config.toml.default` put the comment "Kept for old configs, no effect"
  above `mobile_vibrate` as well as `mobile_optimized`, but the page does vibrate when `mobile_vibrate` is on; each
  key has its own comment now. The performance guides named the offline cache `aiia-offline-v6`; it is
  `aiia-offline-v7`. The alert example of the observability guides named a file `aiia_sse_event_schemas.py` that does
  not exist; the file is `sse_event_schemas.py`. The docs index said that the workflow page covers branches; it covers
  the smoke test, the CI gate and the release. The table of i18n wrapper functions in the contributing guides lists
  paths that start with `static/`, and the guides say now that these sit under `src/ai_intervention_agent/`. New cases
  in `tests/test_docs_say_what_the_code_does.py` keep these true: each mobile key has its own comment, the cache name
  in the guides is the one in the service worker, every Python file that the observability guides name exists, and the
  docs index names only what the workflow page covers.
- Fix seven more texts that did not match the code. `config.toml.default` said that `bark_ttl = 0` means no expiry. The
  agent sends no `ttl` then, because Bark reads a `ttl` of 0 or less as "do not save this push", and the Bark app
  decides how long a push stays. The configuration guides listed four variables that mark an installed runtime; the
  code checks five, and `UV_PYTHON_INSTALL_DIR` was missing. They also said that the `AI_INTERVENTION_AGENT_WEB_UI_*`
  variables override the file once, at start. The settings loader applies them on every load, for as long as the
  process runs. The release recovery guides gave `scripts/ci_gate.py --ci` for the build job; the workflow adds
  `--skip-version-check`, because the step before it checks the version. The overview diagram of both architecture
  guides named the task snapshot `tasks-PORT.json`; the file sits in the `data` folder of the package. The docs index
  said that `scripts/generate_docs.py` regenerates the API reference, but without `--lang` it writes only the Chinese
  tree, so the index names `make docs` now. The contributor guide row of the vocabulary test named one product page,
  and the test reads both. New cases in `tests/test_docs_say_what_the_code_does.py` keep these true.
- Fix more texts inside the code that did not match the code. The Swagger text of `POST /api/update` did not mark
  `prompt` as required, called the options chips (they are checkboxes) and named no error codes. It left out the field
  `predefined_options_defaults` of the answer, and it described `task_id` as a string, but the answer holds `null`
  when the request has no `task_id`. It also said that the 500 message can hold exception details; the details go to
  the log only. Six system routes (`network-base-url-status`, `sse-stats`, `log-level` GET and POST, `api-token-info`
  and `recent-logs`) answer 500 on a failure and did not document it. The help text of
  `aiia_notification_send_duration_seconds` said that its buckets match the MCP tool metric; they run from 0.05 s to
  10 s, and the MCP buckets run from 0.1 s to 600 s. The docstring of `_format_prom_metric` said that the formatter
  writes only counters and gauges, but it writes histograms too. `sanitize_log_text` removes secrets first and then
  escapes line breaks; its first line said the reverse. The skills route said that a failed scan is a 500, but
  `GET /api/skills` answers 200 with an empty list then. The docstring of `_get_template_context` did not name
  `ios_a2hs_dismissed`, and a comment in it had lost its subject. The text of `GET /api/capabilities` says now that
  `server_version` comes from the package metadata first. Smaller fixes: the `barkMarkdown` text, the test
  notification text that named a `stats` key that does not exist, the docstrings of `reset_for_testing`, `Task`,
  `HEADER_LABEL_MAX_LENGTH` and the hook registration, and a dead `import atexit` with a false reason in its comment.
  New cases in `tests/test_texts_in_the_code_say_what_the_code_does.py` keep these true. One of them checks that every
  route documents each error status that it returns.
- Fix texts in the page code, the extension and the scripts that did not match the code. A comment in `app.js` said
  that links in the agent message follow the same policy as the VS Code panel. They differ in two cases: the panel
  links a relative path such as `src/app.py` to the server and drops `mailto:` and `tel:` links, and the Web UI does
  neither. The comment and a test docstring say so now, and a new test keeps it true. The keyboard cheat sheet listed
  only `?` for "Show this help". The key that also works inside the reply box, Ctrl+/ (Cmd+/ on macOS), has its own
  row now, and the subtitle of the sheet names both ways in all three languages. The status bar comment of the
  extension used the label "Tasks" where the English label is "Questions", and it quoted a server hint that reads
  differently. Comments in `notification-manager.js`, `image-upload.js`, `dom-security.js` and `multi_task.js` made
  claims that the code does not back: the i18n fallback chain, the Notification API on plain HTTP, the size of a
  closed image, the work of the `online` handler and the quota of typing extensions. Comments of `multi_task.js` that
  had lost the start of their sentence are whole sentences again, and 28 comment lines start with a capital letter.
  The scripts guide and the script docstrings said that the gates scan `static/js/**/*.js`, `packages/vscode/*.js` and
  "the HTML template". The code scans one level of `static/js` for orphan keys, all subfolders of `packages/vscode`
  for CJK, and `web_ui.html` only. The changelog gate counts any `###` subsection, not only three. The tag push check
  exits 2 for a negative threshold and only warns when the CVE query cannot run. The help of `make ci` says that it
  runs the local gate, which fixes the format and rebuilds the assets. Two CSS comments said "feedback box" for the
  reply box. The docstrings of two cheat sheet test files lose counts and key names that were out of date.
- Fix texts in the Web UI, the READMEs and the guides that did not match the code. The hint for the fallback that
  shows when the browser has no permission and the automatic request is off said that desktop notifications are off in
  Settings. It names the switch "Ask for browser permission automatically" now, in all three languages. The English
  hint of the test notification named the switch "Receive notifications", and the page calls it "Get notifications".
  The language row of the configuration guide said "within about 2 s" and left out that a Web UI page that is already
  open only shows a toast and keeps its language until you refresh it, while the VS Code panel switches by itself.
  Both READMEs named the key `bind_interface` without its section, and the block of environment variables called the
  host a `web_ui` setting. The contributor guide said that the SSE test walks `src/**/*.py`, gave no folder for
  `SSEBusStatsSnapshot`, and said that the smoke test lists all its fields, where it lists the scalar fields. New
  tests keep each of these true.
- Fix comments, docstrings and Swagger texts in the source that the code did not back. `POST /api/tasks` answers `409`
  for three reasons, not two: a repeated task ID, too many unanswered tasks, and a prompt of more than 10 MB (UTF-8
  bytes). The Swagger text names all three and says that the `error` string is the same for all of them. The text of
  `auto_resubmit_timeout` says where an omitted value comes from (`feedback.frontend_countdown`, factory value 240).
  The 422 text of the extend route says that the typing extension has no button and that the response does not return
  its count. The static routes claimed that CSS and JavaScript files pass a CSP nonce; the CSP allows `'self'` for
  both, and only inline scripts get a nonce. `soundVolume` said that 0 equals `soundEnabled=false`; 0 keeps the sound
  channel on and only makes it silent. The docstring of `_web_ui_up`, the description of the server info resource and
  the MCP tools guide said that `web_ui.running` shows that the Web UI answers; it shows that the port accepts a TCP
  connection. In `config_manager.py` the lock comment said that `update()` and `update_section()` save through `set()`
  (they call `_save_config()` themselves), and the `cache_epoch` docstring left out that a write to `network_security`
  moves it. `rw_lock.py` read as if the config manager used the lock; it only re-exports the name. The docstrings of
  `NotificationTrigger`, `NotificationPriority` and `reset_for_testing` now say that the manager handles two triggers,
  never reads the priority and does not use `_worker_thread` and `_stop_event`. The close helper names the
  `httpx.Client` of Bark, not a `requests.Session`. The first debug log line of the VS Code panel said `Webview ready`
  when the page had only been created; it says `Webview page created; waiting for its script` now, and `Webview script
  ready` stays for the moment the script reports. The help texts of three scripts (`bump_version.py --ci-gate`,
  `silent_failure_audit.py check`, `audit_todo_status.py --strict`) and two lines of `scripts/README.md` name what the
  scripts really do. Work-package labels such as `round-16.3` and `L3·G1` are gone from test descriptions.
  `tests/test_runtime_texts_say_what_the_code_does.py` keeps each of these true.
- Fix more texts that the code did not back, and some that were wrong or unclear. The drop zone of the Web UI named
  JPG, PNG, GIF and WEBP, and the page also takes BMP; the three languages and the template default name it now. The
  language list of the zh-TW locale showed `繁體中文` twice, because a rule of the zh-TW generator turned `简体中文` into
  `繁體中文`; every language shows its own name now, and the generator leaves `简体中文` as it is. It also knows `创` and
  `创建` (`建立`). The discard button of the unsent text bar said `忽略` (ignore); it deletes the text, so it says `丢弃`
  (zh-CN) and `丟棄` (zh-TW). zh-TW says `請求逾時` in all places, the extension setting of the pseudo-locale says
  `偽在地化` (`偽本機化` means "local machine"), and the word `benchmark` in the extension settings and in the Chinese
  performance guide is plain Chinese. `GET /api/system/recent-logs` was documented with a cap of 200 for `limit`; a value
  outside 1 to 200, or one that is not an integer, falls back to 50, and the text says so. The health text counts
  `CRITICAL` records as errors and says that the SSE back-pressure count is a total since the start. The metrics text
  lists the MCP tool call, the notification duration and the SSE delivery series that the route writes, and no longer
  says that it shows the same data as the health route. The default list in the answer of `POST /api/update` is a list
  of booleans, like in the other routes. The error text of `POST /api/system/log-level` for a bad level was a mix of
  Chinese and English while the Swagger text promised English; it is English now. `include_images` and
  `auto_resubmit` document every word they accept (`yes`, `on`, `no` and `off` too). The success answer of
  `POST /api/tasks` documents the three `placeholder_*` fields it returns when the placeholder is cut. The countdown
  text of `POST /api/tasks` and `POST /api/update` names `frontend_countdown` of the other route, not "the same field".
  The `409` text of the freeze route had an ASCII comma inside Chinese text. The message for a port that is in use
  points to the section "Web UI does not start" of the troubleshooting guide, not to `#1`. Comments and docstrings
  of `server.py`, `system.py` (which routes check the caller), `server_config.py` (`FeedbackConfig`),
  `config_manager.py` (`_is_uvx_mode`), `config_utils.py`, `config_modules/network_security.py` (two garbled
  sentences), `web_ui_routes/_task_answer.py`, `_request_body.py` and `_upload_helpers.py` (one warning per cap and
  request, not per field name) say what the code does. The Chinese configuration guide says what the English one says
  about `api_token` (a token under 16 characters is dropped), and the Chinese workflow guide has no English word
  `promoted` in its text. The new tests in `tests/test_runtime_texts_say_what_the_code_does.py` keep each of these
  true; the zh-TW guard tests accept the one Simplified name that must stay.
- Fix five more texts. The help text of `web_ui.py --auto-resubmit-timeout` and the Swagger text of the countdown
  field in `GET /api/tasks` give the real range, `[10, 3600]`; they named a constant of the code, and the list text
  gave no range at all. The docstring of `dir_settings.normalize_dir_list` names the rules it applies: one string
  counts as a list of one, blank, over-long and NUL-holding entries are dropped, and 32 entries is the most. A comment
  in `notification_providers.py` said the scheme rule twice in one broken sentence. `scripts/README.md` no longer says
  that it matches the language of the script docstrings (they are Chinese), and its pseudo-locale entry names the
  accented letters and the `[!! ` / ` !!]` wrapper. The new tests in
  `tests/test_runtime_texts_say_what_the_code_does.py` keep each of these true; the guard test of the performance
  guide looks for `基准测试` in the Chinese text.
- Fix the checklist of `scripts/manual_test.py` and the name of the countdown. The checklist told the tester to look
  for `📋 任务: xxx` and `⏰ XX 秒后自动重调` on the page. The page shows a task tab (its tooltip holds the full task ID)
  and a countdown ring on that tab, and the checklist says so now. The MCP instructions and two log lines called the
  countdown `自动重调`; the page, the settings and the docs say `自动回复`, and now these texts do too. The Python tests,
  the Mocha tests, the workflow step names and two config comments write `VS Code`, never `VSCode` (the names of the
  workflows and jobs stay, because they are the names of the checks on GitHub). Four comments say `Web UI` where they
  said `网页端`. The Chinese texts called the VS Code extension `插件` in some places and `扩展` in others. VS Code
  says `扩展` in its Chinese interface, and now the Chinese READMEs, the guides, the script messages, the workflow step
  names and the Mocha test titles do too; the heading of the README section and the link to it changed with the word.
  New tests in `tests/test_runtime_texts_say_what_the_code_does.py` and
  `tests/test_outward_text_uses_american_spelling.py` keep each of these true.
- Finish the same clean-up in the tests. The comments, docstrings and messages of 25 test files say `扩展` (or
  `extension`) where they said `插件` (or `plugin`), and the labels `BUG3` to `BUG6` and `IG-1`, `IG-2` and `IG-8` are
  gone from them; each text now says what the code does. The names of the test files stay. The label of the locale
  check in `scripts/check_locales.py` is `VS Code extension`. `scripts/test_mcp_client.py`, `scripts/manual_test.py`,
  the tool guides (`docs/mcp_tools.md` and its Chinese twin) and two docstrings use the word of the page for the
  answer that the countdown sends: `自动回复` (`auto-reply`), not `自动提交`, `自动重新调用` or `auto-submit`. A new test
  in `tests/test_runtime_texts_say_what_the_code_does.py` keeps this true.
- Fix the help text of `scripts/check_tag_push_safety.py --cve-severity`. It said that `--cve-severity medium` makes the
  check stricter. The option replaces the default (`critical` and `high`), so `medium` alone stops `critical` and
  `high` alerts from blocking; the text says that and shows the three options that add `medium` to the default. The
  note in `scripts/README.md` said that every script has a Chinese `--help` and docstring; most have, three have an
  English docstring, and it says "most" now. New tests in `tests/test_runtime_texts_say_what_the_code_does.py` run the
  option and keep both texts true.
- Show the screenshots of the empty state and of the settings page in both READMEs again, in a collapsed block under
  the screenshot of the question page. The README rewrite had dropped the block, so eight current screenshots in
  `.github/assets` were not in use. The one-line summary of the package (`description` in `pyproject.toml`, shown on
  PyPI) and the abstract of `CITATION.cff` say what the tool does, in the words of the README. The warning of
  `scripts/audit_todo_status.py` for a missing `TODO.md` is plain Chinese (it mixed in `user scratchpad`), and the
  table of the script says `(no anchor found)` in the same language as its other cells.
- Fix help texts and docstrings of the scripts that said something other than the code does. The OK line of
  `check_changelog_freshness.py` no longer names the Unreleased section when there are no new commits. `ci_gate.py`
  lists the steps it runs, and it no longer says that CI does not read `AIIA_SKIP_NODE_REDTEAM` (the script reads it in
  every mode; no workflow sets it). `check_tag_push_safety.py` prints the remote you pass with `--remote`, not
  `origin`. `perf_gate.py` says that a benchmark missing from the current results fails the gate. The help of
  `check_i18n_locale_shape.py --json` says that the lines on stderr stay. `check_i18n_ts_no_cjk.py`,
  `check_i18n_locale_parity.py`, `check_locales.py`, `check_css_quote_consistency.py`,
  `check_brand_color_consistency.py`, `generate_pwa_icons.py --check`, `perf_e2e_bench.py --quick` and
  `test_mcp_client.py` now describe the streams, exit codes, checks and options they really have, and the paths in
  these texts start at the repository root. `precompress_static.py` tells you to run `uv sync` when Brotli is missing,
  not `uv add brotli` (it is a dependency already). `generate_docs.py --format` accepts only `markdown`: `html` and
  `text` wrote no file and still reported a pass. The index in `scripts/README.md` describes `generate_docs.py`,
  `manual_test.py` and `test_mcp_client.py` as they behave. New tests in
  `tests/test_runtime_texts_say_what_the_code_does.py` run each script and keep the texts true.
- Fix six runtime texts that the code did not back. The docstring of the feedback wait says that `finally` runs
  `_settle_unanswered_task`, which closes the task only when it still has no result. `history_snapshot` copies the list
  but not the payload dicts, and its docstring says so. The task export says that `since` includes the boundary
  (`created_at` or `completed_at` not earlier than it). The docstring of `/api/update-language` says that an
  unsupported language is a 400 without an `error` field. The self-test of the notification system names
  `notification.sound_mute` when only a muted sound channel is left. The comment on `notification.debug` in
  `config.toml.default` and its row in the configuration guide say that the key sets the log level once, when the
  manager starts (restart to apply), and that while it is on a failed Bark push also puts its error detail into the
  event metadata, with no restart.
- Fix texts of the contributor guide, the CI steps and the VS Code extension that did not match the code. The list of
  checks to wait for in `CONTRIBUTING` (English and Chinese) says which workflow starts on which PR:
  `Dependency Review` on every PR, `Tests` and `CodeQL` unless the PR changes only ignored paths,
  `VSCode Extension (Lint/Test)` and `Workflow Lint` only for their own paths, and `OSSF Scorecard` on `main` only.
  The step names of the CI gate in `test.yml` and `release.yml` list the i18n and API documentation checks that
  `ci_gate.py` also runs. The setting `webview.retainContextWhenHidden` is read once when the extension starts, so its
  texts (the three `package.nls` files and both extension READMEs) now say to reload the window after a change. A
  comment in `image-upload.js` quotes the text of the batch result as the page shows it. Both READMEs say `21,500+`
  tests: the suite had grown past the lag that the README check allows for the old floor of 21,000.
- Fix texts of the configuration guide, the architecture diagram, the GitHub templates and the build files that did not
  match the code. `mdns.enabled = true` does not publish on a loopback `bind_interface` (the agent logs a warning), and
  the click-link fallback of `web_ui.external_base_url` still uses the mDNS name then; the guide and the template say
  so. The OpenAPI text of `mobile_optimized` says that the key does nothing, as the guide does. The first sequence
  diagram of `architecture.md` shows the SSE event before the system notification (the Web UI emits it while it adds
  the task, and the MCP server notifies after the answer) and calls the Flask process `Web UI subprocess`, as the text
  does. The PR templates point to `.github/CONTRIBUTING.md`, the security policy quotes the real heading of the
  extension README, and the root `package.json` no longer names an `index.js` that does not exist. The sdist comment in
  `pyproject.toml` lists what the sdist includes, and the comment on `fail_under = 88` says that the threshold dates
  from v1.5.22 (the suite reached about 91% then) and that the suite reaches about 96.9% now. The step names of the
  CI gate end with "等" ("and so on"): the gate also runs the precompress step and the i18n red team. The comment
  in `theme.js` names both attributes that `translateDOM()` rewrites. The hint for a hostname conflict at the mDNS
  start gives `ai-mymac.local` as the example name (the old example held Chinese characters, which a host name
  does not use), and the zh-CN configuration guide now states the mDNS rules in prose, as the English guide does.
  The docstrings of the PWA icon tests no longer carry round labels. They say that iOS fills the transparent pixels
  of the apple-touch icon with black (not black or white), and that the maskable test samples eight points: the four
  corners and the four points 5 pixels inside them.
- Make tests check what their docstrings claim. The poll-cadence test now measures when each GET happens: the fast poll
  while the SSE stream is down, the slow poll while it is up. The preload test covers every version variable of the
  template. The tests of `config.toml.default` read the tracked file, so they no longer skip on a clean checkout. The
  VS Code checks of `t()` keys, routes and `postMessage` types scan all six extension sources, not two. Test classes,
  functions and variables no longer carry round labels (the test file names keep them), and the test notes no longer
  point at source line numbers that moved.
- Fix texts that the code did not back, found by a new read of the guides against the code. The configuration guide says
  that `web_ui.host` in the output of `--print-config` is the address that the next start listens on
  (`network_security.bind_interface`, or the env var when it is set), not the `host` key of the file, and its Prometheus
  sentence says what to scrape. The MCP tools page names the fourth task event, `task.failed` (with `stage` and
  `reason`), and says that `task.notified` means that the Web UI accepted the task. The troubleshooting guide says that
  the server sends progress lines when the client sent a progress token with the call. The deployment guide says in plain
  words what a `trusted_proxy_hops` above the real count of proxies does. The release checklist no longer says that
  pre-commit checks zh-TW, and names the three `version` fields that `bump_version.py` writes into `package-lock.json`.
  `i18n.md` gives the full path of the English Web UI locale file. New tests run `--print-config` and check the host
  rule, and check that the MCP tools page names all four task events.
- Fix texts in the source that the code did not back. The `timeout_seconds` tool description said that the server logs a
  debug line only when both timeout fields come in; it logs one when either comes in. The `/apidocs/` page said "reload
  this page" after you set `AI_AGENT_ENABLE_SWAGGER`; the Web UI reads the switch once at start-up, so the page now says
  to set it in the `env` of the MCP server entry and restart. The tool-call counter and its Prometheus help text say that
  `failure` means an exception and that a normal reply, even one that tells the agent the call failed, counts as
  `success`. A route comment no longer points at a section of `sse_event_schemas.py` that does not exist, and the
  `web_ui.host` model field says that it does not choose the listen address. New tests call the tool with each ignored
  field, call the counter with a failure reply, and fetch the `/apidocs/` page before and after the variable is set.
- Fix comments in the page and panel scripts that the code did not back, found by a read of every script against the code.
  A comment no longer quotes the old tooltip "0 seconds until auto-resubmit" (the page says "0s until auto-reply"); the
  Bark history comments name every word that the server accepts (`yes`, `y`, `on`, `no`, `n` and `off` besides `true`,
  `false`, `1` and `0`); the Push URL comment says that the page puts the default into the input; `i18n.js` says that
  the page stores its language for `offline.html` to read, and that only fetch requests carry `Accept-Language`. A new
  test checks the tooltip quote against `en.json`.

## [1.9.1] - 2026-10-28

### Added

- Message images in the Web UI and VS Code panel open in a lightbox (`View larger
  image`, keyboard reachable).
- A pin control on the option list unpins choices to the end of the message (saved
  in `aiia.feedbackOptionsPinned.v1` / `optionsPinned`).

### Changed

- The countdown ring animates stroke color only, not `stroke-dashoffset`, so the
  tab uses less CPU.
- The browser page calls `/api/config?html=0` so the server skips rendering
  `prompt_html` it never uses.
- Over 200,000 characters, `prompt_html` is escaped plain text in
  `<pre class="aiia-plain-prompt">` (VS Code and other `html` clients).
- Pooled loopback `httpx` transports use `verify=False` and skip loading certifi.
- The empty-task view uses stepped opacity dots and copy such as "All quiet for
  now"; `offline.html` is friendlier and `OFFLINE_CACHE_NAME` is `aiia-offline-v2`.
- The loop-context card under the tab bar is gone in the Web UI and panel; MCP
  still accepts `loop_*` fields. Code blocks no longer gain a hover shadow.
- The VS Code settings footer version link matches the Web page grey hover style.
- No-task CSS animations pause while the tab or window is hidden (panel uses
  `window-focus` from the host).
- Breaking: with no `bind_interface` in `config.toml`, the Web UI listens on
  `127.0.0.1` (not `0.0.0.0`). Set `bind_interface = "0.0.0.0"` or
  `AI_INTERVENTION_AGENT_WEB_UI_HOST` for LAN or Docker; guides add a container
  example.
- Configuration and troubleshooting docs match real defaults, Docker publish,
  `backend_max_wait`, freeze, and IDE timeouts.

### Fixed

- Typing during a countdown uses `POST .../extend` with `reason=typing` (30 max)
  without spending the manual extension quota.
- The Web UI keeps notification fallbacks as `tOrFallback` after `app.js` loads.
- After a language change in the VS Code settings page, tab tooltips and dynamic
  labels refresh without reload.
- The Web UI drops disallowed `img` sources the same way the panel does.
- Finished `interactive_feedback` calls no longer leave an open SSE stream in the
  pool.
- The MCP server probes the Web UI port before HTTP health, so the first task shows
  sooner when nothing is listening.
- With SSE connected, the Web UI poll stays at 30 s; extend, freeze, and countdown
  hot reload emit `task_changed`.
- With notifications on but macOS native off, VS Code shows an in-app toast;
  settings are grouped, act as a dialog, and validate countdown input.
- Tall or narrow images in the Web UI modal fit within the viewport; captions lay
  out correctly.
- `/api/system/health` and `/api/system/metrics` no longer import the MCP stack;
  `uptime_seconds` counts from Web UI process start.
- Closing the IDE or SIGTERM closes inflight `interactive_feedback` tasks in the
  Web UI.
- Bad Bark URL templates log a warning and still send the push; `POST /api/test-bark`
  closes its `httpx` client.
- Submit routes return `400 invalid_body` when the form lacks answer fields.
- Wrong, unreadable, or duplicated `config.toml` network settings fail closed (LAN
  blocked, last good rules kept, saves guarded); dotted-key layouts survive saves.
- Rate limiting returns `429` when either the per-minute or per-second cap is hit.
- The Chinese troubleshooting guide links to the feedback section in
  `configuration.zh-CN.md` (correct GitHub heading anchor).
- Contributor-guide catalog tables and generated API Markdown render as tables again.

### Security

- `uv.lock` bumps `authlib` to 1.9.1 and `dnspython` to 2.9.0 for known GHSA
  issues in transitive dependencies.

## [1.9.0] - 2026-10-25

### Added

- Long request options stay reachable in the Web UI (pinned tray, up to 40% height,
  resizable, remembered) and in the VS Code panel (dock above the feedback box).
- Type `/` in the feedback box (Web UI and VS Code) to pick a skill or custom
  command. The server lists entries from `GET /api/skills` (Agent Skills dirs and
  `[feedback] skill_dirs`, default `["auto"]`; `[]` turns it off).
- Local image paths in agent messages (markdown or `<img>`) load in the Web UI and
  the VS Code panel when the file is png, jpg, gif, webp, bmp, or avif inside
  workspace, temp, or `[feedback] local_image_dirs` (default `["auto"]`). Refused
  refs show a one-line note; bytes are served from `GET /api/tasks/<id>/images/<n>`.

### Changed

- Python 3.14 is in the CI matrix and `pyproject.toml` classifiers;
  `requires-python` stays `>=3.11`.
- Configuration guides add "When an edit takes effect" (MCP and Web UI poll every
  2 s for many keys; bind, port, mDNS, and `web_ui.log_level` need a restart). Docs
  fix stale keys (`notification.sound_mute`, SSE route, VS Code webview events).
- Breaking: Docs and hints now tell you to set `network_security.bind_interface`
  (or `AI_INTERVENTION_AGENT_WEB_UI_HOST`) to restrict the Web UI. `web_ui.host`
  alone does not restrict listening.
- `fastmcp>=4.1.1,<5` and `mcp>=2.3.0,<3`; code uses snake_case SDK fields and
  session roots. Sessionless clients use cwd, temp, and `local_image_dirs` for
  local images.
- Dependabot runs monthly; patch and minor pull requests merge by hand after CI.
- Docs and install text describe Open VSX and GitHub VSIX only (not Marketplace).
  `release.yml` has four jobs.
- Bark settings collapse until enabled; Device Key is a masked password field with
  clearer i18n labels on Web UI and VS Code.
- The config-path "open in IDE" control is a compact icon button; it shares layout
  rules with the Device Key show/hide control.
- Failed submits (including auto countdown submit) show the server reason in the Web
  UI and a clearer message in the VS Code panel; drafts are kept.
- The MCP server treats only `/api/health` JSON with `status: "ok"` as this Web UI;
  a foreign program on the port logs once and raises `port_in_use`. `/api/health`
  includes `version` and warns on version mismatch.
- After two consecutive Web UI handoff failures, `interactive_feedback` tells the
  agent to stop retrying and explain to the user (from the third failure).
- `POST /api/submit` keeps options the MCP server stored at
  `MAX_STORED_OPTION_LENGTH` (cut mark included), not only 10 000 characters.
- `GET /api/loops` and `POST /api/update-language` no longer put exception text in
  500 JSON responses.
- OpenAPI route docstrings match real success and error JSON bodies.
- `GET /api/system/metrics` and markdown task export send a single `charset` in
  `Content-Type`.
- Invalid `mdns.service_name` values log a warning and skip publish instead of
  killing the mDNS thread.
- Wrong HTTP method on `/api/*` returns JSON `method_not_allowed` with `Allow`.
- `GET /api/events` omits the `Connection` header so Waitress can serve SSE. HEAD on
  the stream no longer leaves ghost subscribers.
- Deployment guides set proxy headers for SSE and document Waitress trusted-proxy
  flags for client IP and `blocked_ips`.
- The WSGI `create_app()` factory applies the same host, trusted hosts, and URL
  settings as the MCP-started Web UI.
- Notifications with no enabled channel return `""` and leave no in-flight event.
- Docs, observability text, and the `interactive_feedback` tool description drop
  dead commands, fix scrape paths (`/api/system/metrics`), and remove dev-only notes.
- `uv.lock` and `package-lock.json` take advisory fixes; `ConfigManager.reload()` and
  `restore_config()` cancel a pending debounced save so reload does not rewrite the
  file with defaults.
- Uploads accept file names with `..` and no longer drop images for bare `<?=` in
  bytes; only empty or all-dot names, `/`, and `\` are refused.

### Removed

- `static/js/mathjax-config.js` and its minified/compressed copies (config is inline
  in `mathjax-loader.js`).
- Dead Web UI and VS Code JS, orphan CSS rules, unused `validation-utils.js` helpers,
  `closeTask`, legacy browser shims, and unused `DOMSecurity` helpers.
- `.github/workflows/dependabot-auto-merge.yml`, the Marketplace `release.yml` job,
  unused `flask-limiter`, obsolete Dependabot `reviewers:`, and stale npm audit
  waivers.

### Fixed

- A question hung until the backend timeout when the Web UI died under a second IDE
  window on the same port. After three refused polls the wait calls
  `ensure_web_ui_running`, restarts the page when needed, and restores or resubmits
  the task.
- macOS banners from `terminal-notifier` stalled 2.5 s when the title or message
  started with `-`, `[`, quotes, or similar. Values are escaped so the banner
  shows at once.
- `bark_url` and related fields are trimmed and accept `http`/`https` in any case.
  Blank-only device keys on the test route return `400` instead of `500`.
- Background browser notifications use the page locale. On plain HTTP LAN origins
  the fallback toast names the new request, not only the secure-context warning.
- `/api/events` sends a comment frame on connect and backs off reconnects when a
  stream drops quickly, so idle clients connect at once and flaky links stop
  polling every second.
- `interactive_feedback` sends MCP progress every 20 s while it waits so Cursor's
  idle timeout does not end the call before the backend countdown finishes.
- In a narrow VS Code panel, task tabs no longer cover the settings gear. Tabs
  scroll in their own strip; the gear stays fixed in the bar.
- Link and inline code colours and underlines in the Web UI and panel meet contrast
  rules in light and dark themes.
- The "Insert code" dialog is readable in the light theme on first load. Its theme
  rules live in `main.css` instead of a one-off injected style.
- Code blocks and the volume slider show a visible `:focus-visible` ring. Settings
  and code-paste fields use 16 px type on phones so iOS Safari does not zoom on
  focus.
- Long tokens, URLs, tables, display formulas, and option labels wrap or scroll
  inside the message card on narrow Web UI and panel widths.
- Task id, LAN URL, and settings copy buttons use `DOMSecurity.writeTextToClipboard`
  and honest success or failure labels. Code-block copy on insecure origins falls
  back to `execCommand('copy')`.
- Submitting one task in the VS Code panel no longer clears another task's draft or
  auto-submits the wrong task when its tab is not active.
- Fenced code blocks no longer show inline-code borders in the dark theme. The
  first paint of a prompt runs Prism highlighting before the first tab switch.
- A task with no options no longer keeps the previous task's options separator.
- MCP and architecture docs match the live `interactive_feedback` schema, routes,
  SSE events, and poll cadence. Removed the fictional `auto_resubmit_timeout`
  parameter.
- Later rounds in a loop inherit the latest `loop_objective` and `success_criteria`.
  The Rounds panel does not duplicate rows or stay stale after a new round.
- MathJax no longer autoloads `html` or `bbox`, blocking DOM clobbering and overlay
  macros in agent messages.
- Prompt links in the Web UI follow the same policy as the VS Code webview: safe
  schemes open in a new tab; risky `href` values render as plain text.
- Oversize bodies, unreadable `selected_options`, and bad JSON on write routes
  return `400` or JSON `413 payload_too_large` instead of `500` or HTML errors.
- Bad values on feedback and notification write routes return `400 invalid_value`
  with field names; huge numeric limits clamp like `1e999`.
- Legacy config keys apply before defaults merge. A UTF-8 BOM loads, one bad key
  falls back alone, and a file that fails to parse is not overwritten on exit.
- In-flight notification persistence uses `config_file`, writes UTF-8, and appears
  beside the config while delivery is pending.
- `AI_INTERVENTION_AGENT_CONFIG_FILE` paths that cannot be stat'd are ignored with
  a warning so startup still searches the default location.
- Notification settings reload tracks `cache_epoch` as well as mtime. A refused
  `POST /api/update-notification-config` rolls back partial changes.
- Non-ASCII API tokens are compared as bytes. Cross-origin form posts to
  state-changing routes get `403 cross_origin_write_blocked` unless policy allows
  the `Origin`. Set `web_ui.external_base_url` behind a rewriting proxy.
- The Web UI child uses `PYTHONIOENCODING=utf-8:backslashreplace` so narrow
  console encodings do not kill startup. `--print-config` emits valid JSON on those
  consoles.
- Local `httpx` clients use `trust_env=False`. Web UI URLs bracket IPv6 hosts so
  health checks work with `bind_interface = "::1"`.
- Task ids sanitize folder names with `#` or `?`, work when the cwd is gone, and
  are percent-encoded in polls and submits. Flask skips loading project `.env`.
- Rejected `POST /api/tasks` responses increment `failed_total` like other failure
  exits from `interactive_feedback`.
- Bark pushes from `interactive_feedback` now include a tap URL when
  `bark_action = "url"` and `web_ui.external_base_url` are set. The event carries
  `metadata["base_url"]` like the settings test route already did.
- A slow or unreachable Bark server no longer blocks the MCP event loop. New-task
  notifications run in a worker thread, and cancel during send still closes the
  task promptly.
- Notification retries during process exit log one DEBUG line instead of ERROR
  with a traceback when the interpreter or thread pool is already shutting down.
- An MCP cancel (`notifications/cancelled`) closes the Web UI task through a
  shielded cleanup task, so abandoned questions do not stay active.
- Concurrent `interactive_feedback` calls no longer start multiple Web UI processes
  or hit "port already in use" on a cold start. `start_web_service` runs one call
  at a time.
- A config reload while a call waits no longer drops the user's answer. The HTTP
  client closes on the event loop thread, and polling resumes at 2 s.
- The page ships missing MathJax extensions and fonts, scans `$...$` with Pandoc
  rules, uses marked 18.1.1, and paints through client render so TeX and raw
  HTML cannot break or flash on load.
- Failed static responses use `no-store` instead of long cache headers, and code-
  block copy buttons use `data-i18n` so locale keys never appear as labels.
- `POST /api/submit` and `POST /api/tasks/<id>/submit` read HTTP status before JSON,
  so HTML 403/502 pages show the right message and keep the draft.
- Invalid JSON or wrong field types on submit return `400` and leave the task
  waiting. List values on `POST /api/update-notification-config` return `400`
  instead of being saved as Python `repr`.
- Submit routes answer `404` when the task is gone and `409 task_already_answered`
  on a second answer. They report success only when the queue accepts the reply.
- A failed `POST /api/tasks` during `interactive_feedback` closes any task that was
  created, so a ghost question cannot queue behind the next call.
- Task snapshots use `tasks-<port>.json` per Web UI port. Writes hold a persist lock,
  and extend/freeze deadline changes are written to disk.
- After SSE reconnect to a restarted Web UI, the page and panel fetch the task list
  once so new tasks are not hidden for 30 s.
- Web UI: per-task drafts, working paste-code and image-preview controls, Tab focus
  without spurious task switches, up to ten images per pick, and countdown
  auto-submit sends pre-checked options then clears the form.
- Web UI toasts report failed notification saves, task switches, and errors hidden
  by overlays; submit clears stale status on a good retry.
- The Web UI skips Werkzeug's reverse-DNS bind delay on macOS, starts when the
  package directory is read-only, and serves `http://[::1]:port/` on Werkzeug 3.1.9.
- Unchanged `config.toml` is not rewritten on exit. Startup honors `web_ui.log_level`
  and `AI_INTERVENTION_AGENT_LOG_LEVEL`. `network_security` edits reach a running
  Web UI. The wheel ships the commented template on first run. Docs match
  `backend_max_wait`, busy-port MCP behavior, per-port snapshots, and Bark ignoring
  proxy env vars.
- Breaking: `system_enabled = false` (the default) now disables desktop
  notifications. Set `system_enabled = true` if you still want them.
- VS Code: the panel follows Web UI language when idle, caps SSE parser buffers,
  fixes reconnect backoff, strips Pygments inline styles for CSP, and trusts
  MathJax stylesheets via a per-load nonce.
- VS Code: protocol-relative prompt links resolve off-server; `img-src` no longer
  allows arbitrary remote `https:` images; host new-task notifications use the
  panel locale.
- Logging: bad standard-library format strings no longer raise through the loguru
  bridge; ring-buffer and duplicate checks use rendered messages, not templates.
- zh-TW UI strings no longer mix Simplified characters or mistranslate "module".
- The sprout wait animation uses the canvas renderer and pauses on hide. Home-screen
  and new-task notifications use the chosen language; 401/403 text describes access
  control, not sign-in.
- `scripts/precompress_static.py` writes `.gz` and `.br` siblings with mode 0644.

### Security

- `uv.lock` refreshes `certifi` (GHSA-6q48-6c7w-9gw2), `opentelemetry-api`
  (GHSA-xcq7-p3pf-p88h), `virtualenv` (several GHSAs), and bumps `limits` for
  `packaging` 26.3.
- Loguru tracebacks use `diagnose=False`. INFO and WARNING lines record lengths,
  not prefixes of prompts, answers, or option text.
- New and rewritten secret-bearing files (`config.toml`, migration output, backup
  JSON, notification in-flight state) are created mode `0600`.
- JSON bodies nested deeper than 32 levels return `400 invalid_json` on all Python
  versions. Lone UTF-16 surrogate escapes in JSON are replaced with U+FFFD so
  submit cannot crash the MCP stdio server.
- The Web UI reads the client IP `network_security.trusted_proxy_hops` entries
  from the right of `X-Forwarded-For`. Loopback-only routes
  (`rotate-api-token`, `open-config-file`, and similar) use that judged address, not
  the proxy connection.

## [1.8.12] - 2026-09-07

### Fixed

- `set_network_security_config` and `update_network_security_config`
  now call `invalidate_all_caches()` before updating the in-memory
  cache. Saved values no longer read as stale defaults on disk.

## [1.8.11] - 2026-09-07

### Security

- Upgrade `cryptography` 49.0.0 to 50.0.1 (CVE-2026-69247,
  PYSEC-2026-3552, Bleichenbacher oracle in PKCS#7 EnvelopedData).
- Upgrade `brace-expansion` 5.0.8 to 5.0.9 and 2.1.2 to 2.1.4
  (GHSA-rgw5-rvv9-x895).
- Upgrade `eslint` 9.39.5 to 10.9.1 to remove vulnerable 1.x
  `brace-expansion` copies from the ESLint dependency tree.

## [1.8.10] - 2026-09-07

### Changed

- README, `docs/mcp_tools`, architecture docs, and API references
  now describe current parameter semantics without `yesno`.

### Removed

- The `yesno` / `question_type` UI is removed from the Web UI, VS
  Code webview, backend, and locales. `question_type` is still
  accepted on the API but ignored.

### Fixed

- `taskUserOptionInteracted` clears after a successful task submit.
- `handleRealtimeOptionsAutosave` null-checks `taskUserOptionInteracted`.
- `pruneTaskLocalState` in `webview-ui.js` also prunes
  `autoSubmitAttempted` entries.

## [1.8.9] - 2026-07-28

### Changed

- Yes/No questions accept an optional note (Web UI and VS Code). The
  choice toggles on repeat click; Submit sends `yes` / `no` or
  `yes\n\n<note>` when a note is present.
- The empty-state shutdown control is labeled "Stop service" instead
  of "Close Web UI"; related status strings match full backend
  shutdown (all locales).

### Fixed

- Desktop notifications in the Cursor / VS Code built-in browser use a
  page-level `Notification()` fallback when the service worker path
  resolves without showing a banner.
- Mobile hover styling on "Stop service" and option cards uses the
  control's real border radius (scoped `.settings-content .btn` rules).

## [1.8.8] - 2026-07-26

### Added

- Task tabs show edge fade masks when the tab strip overflows
  (dark/light aware).

### Changed

- Dark-theme checkboxes, volume slider, and readout use brand-orange
  `--primary-*` tokens instead of legacy blue `#517fae`.
- Settings panel close button matches shared icon-button styling
  (neutral at rest, red on hover).
- README content moved into `docs/architecture` and
  `docs/configuration` (EN and zh-CN). Landing README is shorter.
- `release.yml` keeps only the three latest stable GitHub Releases
  (tags and CHANGELOG history unchanged).

### Fixed

- After `/api/close`, the page shows an in-place "Web UI closed" card
  instead of an offline error or useless Retry loop.
- LaTeX `\(...\)` and `\[...\]` math survives `marked.parse` and
  typesets in MathJax on both render paths.
- HTML navigations get the branded 404 page; `/api/` and `/metrics`
  still return JSON.
- Empty-state Lottie loops play even when system "Reduce Motion" is
  on (small decorative animations only).

## [1.8.7] - 2026-07-26

### Changed

- Bump the VS Code extension lint toolchain to ESLint 10.8.0. The
  existing flat `eslint.config.mjs` runs on CI without changes.

### Fixed

- Add `globals@^17.7.0` to `packages/vscode` devDependencies so
  `eslint.config.mjs` resolves after ESLint 10 drops the transitive
  `globals` package.

## [1.8.6] - 2026-07-26

### Fixed

- Document a dev-only exception for residual `brace-expansion`
  advisories in `docs/security/npm-audit-2026-07-26.md`. Patched 5.x
  exports break ESLint's CJS `require("brace-expansion")` contract;
  unrelated future advisories on the same packages still fail the gate.

## [1.8.5] - 2026-07-26

### Fixed

- Refresh `package-lock.json` for ReDoS/DoS fixes in dev dependencies:
  `brace-expansion` 1.1.14 to 1.1.16 (CVE-2026-13149) plus `eslint`
  and `@eslint/eslintrc` patch bumps. Same code as v1.8.4 with a
  lockfile that passes the release-gate `npm audit`.

## [1.8.4] - 2026-07-26

### Added

- VS Code settings open `config.toml` in the editor; background
  notifications for new tasks when the tab is hidden (SSE stays up).

### Changed

- Code blocks use a flat panel; empty-state copy and dark progress bar
  styling updated (en / zh-CN / zh-TW).

### Removed

- Quick Phrases panel, assets, locale keys, and shortcuts.

### Fixed

- Locale switches no longer replace the task prompt with "Loading…".
- Compressed static siblings serve only when newer than source bytes.
- Drag overlay, predefined options on first paint, and detail-load
  retry behave correctly (no `hidden` / `!important` traps).
- `bark_url_template` accepts non-http schemes such as Shortcuts deep
  links; iOS A2HS dismiss persists via
  `POST /api/system/ios-a2hs-dismiss`.
- Empty-state Lottie honors reduced motion; VS Code follows live
  `web_ui.language`; notifications use `icon-192.png`; code blocks
  reserve toolbar padding.

## [1.8.3] - 2026-07-20

### Changed

- Shorten both READMEs: compress feature bullets, link the invariant
  list to the contributor guide, and tighten the related-projects
  section.

### Fixed

- On macOS with `XDG_CONFIG_HOME` set, config migration no longer
  treats the same file as legacy and wipes settings on every startup.
  macOS standard config dir stays
  `~/Library/Application Support/...`; set
  `AI_INTERVENTION_AGENT_CONFIG_FILE` for custom paths.

## [1.8.2] - 2026-07-19

### Fixed

- Refresh `package-lock.json` so security `overrides` pin
  `serialize-javascript` 7.0.7 (CVE-2026-34043, GHSA-5c6j-r48x-rmvq)
  and `diff` 8.0.4 in the mocha chain. v1.8.1 failed the release-gate
  audit on older resolved versions.

## [1.8.1] - 2026-07-19

### Fixed

- Track generated `.min.js` and `.min.css` in git so `ci_gate.py
  --ci` (`minify_assets.py --check`) can verify artifacts on a fresh
  checkout. v1.8.0 tag builds failed before publish for missing mins.

## [1.8.0] - 2026-07-19

### Added

- Loop context on `interactive_feedback` and task APIs
  (`loop_id`, objective, phase, criteria, iteration); UI timeline;
  `GET /api/loops` ledger across restarts.
- Countdown extends while typing; zero countdown submits feedback and
  options; VS Code matches web countdown, chips, placeholders, yes/no.
- INFO log fingerprint on each feedback submit (client metadata
  preview).

### Changed

- Warm charcoal dark theme and terracotta accent; offline page matches
  UI tokens.
- Manual +60s/freeze header controls removed; tabs prefer
  `header_label`.

### Fixed

- Explicit per-task countdown survives config hot-reload and restart
  (no ghost auto-submit).
- `POST /api/system/log-level` affects `EnhancedLogger` loggers; VS
  Code markdown and config-fallback fields work on marked v15.
- Web header extend/freeze visible; freeze no longer auto-submits;
  macOS migrates legacy config; zh-TW first paint; queue depth in
  `aiia://server/info`.

## [1.7.13] - 2026-06-19

### Added

- Spike for FastMCP dynamic tool registration against the local SDK.

### Changed

- Remove low-value bundled comments from VS Code and Web UI assets.

### Fixed

- Predefined option defaults apply correctly across the Web UI.
- Web UI rate limiter cold path stays valid after module pruning.
- Harden Web UI and VS Code lifecycle handling for stale state and
  bundled assets.

## [1.7.12] - 2026-06-19

### Fixed

- v1.7.12 has no published PyPI, VS Code, or GitHub Release artifacts.
  Install and use v1.7.13 instead.

## [1.7.11] - 2026-06-08

### Added

- Task extend/freeze APIs and UI; multi-task SSE viewer; connection
  badge; settings panel; image upload; cross-tab theme sync.
- `zh-TW` and `_pseudo` locales; strict CSP/CORS security headers.
- Bilingual docs (methodology, troubleshooting, config, contributor
  guide); GitHub bug report template.

### Changed

- CI uses `pytest-xdist -n 4`; README refresh; Dependabot bumps for
  `starlette`, `zeroconf`, `idna`, and minor npm deps.

### Removed

- Settings export-task UI (export API remains).

### Fixed

- CSP nonce alignment; `/api/tasks` exposes task metadata fields;
  notification test isolation; lazy-init leaks under mocks; xdist-safe
  i18n and logger tests.

## [1.7.10] - 2026-06-07

### Added

- SSE status badge; countdown extend API; `zh-TW`; custom notification
  sound upload; task-tab copy and `?task_id=` deep link; settings
  export UI.
- MCP fields `feedback_placeholder`, `question_type`, `header_label`;
  `placeholder_truncated` response; themed HTML 404; version footer
  links.

### Changed

- BUG1-6 UX fixes (notifications, version string, SW cache, offline
  recover, config path in settings); prompt length 100k on web and VS
  Code; settings reset confirm; header download removed.

### Fixed

- Race-safe extend; VS Code `zh-TW.json`; custom sound duration cap;
  error color tokens.

### Performance

- Restart polling and SSE after BFCache restore.

## [1.7.9] - 2026-05-15

### Added

- Cascade invariant test fails when a `role="dialog"` sits under a
  selector that sets `inert` without the sibling-inert helper.

### Changed

- `_safelySetInert` in `app.js` and `settings-manager.js` replaces
  four duplicated try/catch `inert` blocks.

### Fixed

- Modal open uses `_setContainerSiblingsInert` instead of
  `container.inert = true`, so open dialogs stay interactive.
- `_get_minified_file()` skips stale `.min.js`/`.min.css` when source
  mtime is newer and logs a warning once per file pair.
- Pre-commit hook `check-static-minified-fresh` runs
  `scripts/minify_assets.py --check` on changed static assets.

## [1.7.8] - 2026-05-14

### Added

- While a modal is open, `.container` gets `inert` (try/catch with
  `setAttribute` fallback on older engines).
- README star-count "last reviewed" dates must be within 12 months;
  override with env `R239_STAR_COUNT_MAX_AGE_MONTHS`.
- `_modalFocusTrap` and settings trap keep Tab inside
  `#code-paste-panel` and `#settings-panel`; close restores focus.
- Every `role="dialog"` in `web_ui.html` must have `aria-modal="true"`,
  a valid accessible name, and start hidden.
- Pre-commit hook `ty-check` runs `uv run ty check .` on `*.py`
  changes; `ci_gate.py` still runs `ty` in CI.

## [1.7.7] - 2026-05-14

### Added

- Invariant test requires `aria-label` or `aria-labelledby` on every
  icon-only button in `web_ui.html`.

### Fixed

- Web UI form controls have accessible names; hidden
  `#file-upload-input` uses `aria-hidden="true"` and `tabindex="-1"`.
- New i18n keys `page.feedbackTextareaAriaLabel` and
  `page.codePasteTextareaAriaLabel` label the feedback and paste
  textareas.
- Disabled `.feedback-textarea` styling lives in CSS for light and
  dark themes; JS only toggles `disabled`.
- README test and subtest counts and release job count match reality;
  an invariant guards EN and zh-CN parity.

## [1.7.6] - 2026-05-14

### Changed

- Invariant-test guide catalogue test fails when a recent
  `test_*_invariant_r*.py` file is missing from the guide.

### Fixed

- v1.7.6 supersedes tag v1.7.5: Release CI failed on `ty` before any
  publish.
- `test_submit_btn_disabled_visible_invariant_r229.py` uses
  `assert match is not None` so `ty` narrows `re.Match` types.

## [1.7.5] - 2026-05-14

### Added

- `docs/contributor-guide-invariant-tests.md` and `.zh-CN.md` document
  the invariant-test pattern and catalogue.
- Pre-commit hook `check-static-precompress-fresh` runs
  `scripts/precompress_static.py --check` for `static/css`, `js`, and
  `locales`.

### Fixed

- Every decorative `<svg>` in the Web UI has `aria-hidden="true"` and
  `focusable="false"`.
- `#submit-btn` and `#insert-code-btn` disabled styles are in CSS with
  `!important`; JS no longer sets inline colors on them.
- `shortcuts.notifyBody` lists all registered shortcuts and points to
  the DevTools console for the full table (en + zh-CN).

## [1.7.4] — 2026-05-14

### Added

- `remote_environment.py` detects SSH and WSL; localhost startup banner
  hints at `ssh -L` or `AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0`.
- Grafana dashboard
  `docs/observability/grafana-dashboard-notification-providers.json`
  (uid `aiia-notification-providers-r224`) breaks metrics down by
  `provider`.
- Settings panel shows i18n hint `settings.shortcutsFullHelpHint` for
  `Ctrl+/` (`Cmd+/` on macOS) full shortcut help in the console.
- Invariant test keeps zero `console.log` in project-owned
  `packages/vscode/*.js` files.

### Changed

- README and README.zh-CN "Related projects" sections are comparison
  tables with positioning text and a link to observability docs.

## [1.7.3] — 2026-05-14

### Added

- Sample Grafana dashboard `docs/observability/grafana-dashboard.json` (7 panels)
  with a `DS_PROMETHEUS` datasource variable and bilingual import docs.
- `aiia_sse_schema_violation_total` on `/api/system/metrics`; omitted when
  `AIIA_SSE_SCHEMA_VALIDATE` is `off`.
- `AIIA_SSE_SCHEMA_VALIDATE=off|warn|strict` toggles SSE payload checks at emit
  time (default `off`).
- `aiia_token_age_seconds` Prometheus gauge exposes API token age for alerts.
- `aiia_sse_emit_by_type_total{event_type="..."}` counts SSE emits per type.
- `_SSEBus` caps distinct `event_type` labels at 100; overflow uses `__other__`.
- Pre-push pre-commit hook runs `scripts/check_tag_push_safety.py`; `make
  install-hooks` installs commit and push hooks.
- `docs/release-recovery` adds a pre-tag-push checklist and retag window guidance
  (bilingual).
- `docs/configuration` documents `AIIA_SSE_SCHEMA_VALIDATE` under Ops / debug
  env vars (bilingual).

### Changed

- Pre-commit hook `check-changelog-inline-code-style` flags bad double-backtick
  spans in `CHANGELOG.md`.
- Project-owned static JS uses `console.debug` instead of `console.log`;
  `multi_task.js` logs through `_debugLog` when `window.AIIA_DEBUG` is true.
- Token age for metrics and `GET /api/system/api-token-info` shares
  `_compute_age_seconds_from_iso`.

### Fixed

- `scripts/smoke_test_r50.py` checks all scalar fields on `SSEBusStatsSnapshot`,
  including schema validation stats.
- Denied notification permission shows a warning toast with i18n hints instead of
  a silent info status.

## [1.7.2] — 2026-05-14

### Changed

- authlib 1.7.0 → 1.7.1 (Dependabot patch, no API changes).

### Fixed

- CI `uv run ty check .` passes after type fixes in four source and
  twelve test files (no runtime behavior change).
- `enhanced_logging.get_current_log_level` return type is
  `dict[str, str | list[str]]` to match `valid_levels`.
- `test_hot_reload_network_security_r193` calls
  `ConfigManager.get_section("web_ui")` instead of a missing API.

## [1.7.1] — 2026-05-13

### Added

- `GET /api/system/metrics` exposes Prometheus 0.0.4 text with `aiia_*` metrics.
- `GET /api/system/api-token-info` (loopback) reports token presence,
  `rotated_at`, and `age_seconds`; config stores `api_token_rotated_at`.
- `POST /api/system/rotate-api-token` (loopback, 5/hour) mints a token and
  hot-reloads auth.
- `[network_security].api_token` enables `Authorization: Bearer` or
  `X-API-Token` on selected admin routes; loopback still works with no token.
- `GET` and `POST /api/system/log-level` read or set runtime root log level
  (POST loopback-only).
- MCP middleware adds `aiia_mcp_tool_calls_total{tool,status}` and
  `aiia_mcp_tool_call_duration_seconds` on `/metrics`.
- `aiia_notification_send_duration_seconds{provider}` histogram on `/metrics`
  supports notification latency percentiles.
- `sse_event_schemas.py` registers known SSE event types and `validate_payload`
  for tests and tooling.
- A successful `POST /api/system/log-level` emits a `log_level_changed` SSE
  event.

### Changed

- `.gitignore` ignores `*.tmp.*`; archived reviews live under `docs/code-reviews/`
  and `docs/triage/`.
- Notification latency histogram buckets use 50 ms–10 s ranges instead of MCP
  tool buckets.

### Fixed

- Clearing `api_token` in config clears `api_token_rotated_at` so age metrics
  do not report a stale rotation timestamp.

## [1.7.0] — 2026-05-13

### Added

- `AI_INTERVENTION_AGENT_WEB_UI_HOST`, `_PORT`, and `_LANGUAGE` override
  `config.toml` `web_ui.*`. Invalid port values WARN and fall back.
- `ai-intervention-agent` supports `--version`, `-V`, `--help`, and `-h`.
  Unknown flags exit 2 instead of blocking on stdio.
- `--print-config` writes merged config JSON to stdout and exits 0. Output
  includes `sections`, `using_defaults`, and `env_overrides`. Secrets are
  redacted.
- `/api/system/health` adds `web_ui_env_overrides` for active Web UI env vars.
- `check_tag_push_safety.py` adds `--check-cve`, `--cve-severity`, and
  `--allow-cve`. `make release-check-cve` runs the opt-in Dependabot gate.
- `invalidate_web_ui_config_cache()` clears the Web UI config TTL cache.

### Changed

- `port_in_use` errors list env override, `config.toml`, and `lsof` recovery
  steps. README covers env overrides and CLI inspection.
- `check_changelog_diff_scope.py` pre-commit hook limits large
  `CHANGELOG.md` edits outside `[Unreleased]`.

### Security

- `SECURITY` and `docs/configuration` describe hardening when the Web UI binds
  beyond loopback. Sensitive keys never appear in `--print-config` output.

## [1.6.4] — 2026-05-12

### Added

- `scripts/bump_version.py` warns on stderr when `CHANGELOG.md`
  `[Unreleased]` looks empty (`--warn-empty-unreleased`, default on).
- Bilingual `docs/release-recovery.md` documents failed release recovery and a
  security-release shortcut. README and `docs/README` link to it.

### Changed

- `.github/workflows/test.yml` runs on `**/*.md` and `docs/**` commits again.
- Release-recovery docs describe `automated-security-fixes` and Dependabot CVE
  workflow.

### Fixed

- Changelog housekeeping tests check feature persistence across the full
  changelog, not only `[Unreleased]`.

### Security

- Upgraded `pytest` to 9.0.3 (GHSA-6w46-j5rx-g56g) and `mistune` to 3.2.1
  (GHSA-8mp2-v27r-99xp, GHSA-v87v-83h2-53w7).
- GitHub repo setting `automated-security-fixes` is enabled.

## [1.6.3] — 2026-05-12

### Added

- Settings Activity Dashboard polls tasks, SSE, health, and recent logs
  (`/api/system/*`, `/api/tasks`).
- Dashboard logs row reads `entries`, supports inline expand, and toggles 5 vs
  50 lines.
- Notification self-test uses a pre-dispatch health baseline and stores the last
  five results in localStorage.
- English `docs/noise-levels.md` pairs with the Chinese doc. `.github/`
  governance docs split into EN and `*.zh-CN.md` files.

### Changed

- Breaking: MCP `interactive_feedback` drops `predefined_options_defaults`. Use
  `predefined_options` as `list[dict]` with `label` and optional `default`.
- Message, prompt, and option length caps are 1_000_000, 100_000, and 10_000.
  UI `maxlength` and MCP schema text match.
- README drops deep architecture sections. They live in `docs/api/index.md`.
  Header badges shrink to five; Open VSX badges move to the extension section.
- `release.yml` pins `ovsx@0.10.9` for verify and publish.
- `generate_docs.py` `generate_index(..., existing_path=)` keeps hand-written
  API index prefixes. `ci_gate.py` runs clean with zero warnings.
- `tri-state-panel.css` uses double-quoted attribute selectors; quote checker
  covers both project CSS files.
- Docs link-rot scan skips links inside inline and fenced code.
- Notification self-test client cooldown is 1500 ms.

### Fixed

- `wait_for_task_completion` retries result fetch with backoff so timeout does
  not drop user feedback.
- `POST /api/tasks/<id>/close` skips `remove_task` when the task is already
  completed.

## [1.6.2] — 2026-05-10

### Added

- The notification self-test button waits 1.5s after dispatch, then reads
  `GET /api/system/health` and shows a per-provider delivery line under the
  button.

### Fixed

- `packages/vscode/package.json` `displayName` is the literal
  `AI Intervention Agent` so `ovsx publish` matches `extension.vsixmanifest`.

## [1.6.1] — 2026-05-10

### Added

- `GET /api/tasks/export` exports the full task queue as JSON or Markdown with
  an attachment download. Rate limit 30/min.
- The Web UI header has an Export Tasks link that downloads a Markdown session
  snapshot.
- `GET /api/tasks/export` accepts `include_images` (default true). When false,
  images omit base64 `data` and the payload sets `images_stripped`.
- `GET /api/tasks/export` accepts `since=<ISO>` for incremental sync. Invalid
  values return 400 with `invalid_since`.
- The Quick Phrases panel above feedback stores up to 20 chips in
  `localStorage`.
- Quick phrase chips can be edited in place. A click inserts text at the cursor.
- Quick phrases support JSON import and export for cross-browser backup.
- Quick phrase chips sort by recent use (`last_used_at`, `use_count`).
- `Alt+1` through `Alt+9` insert the first nine quick phrases from the feedback
  textarea.
- Quick Phrases layout adapts at 768px and 480px breakpoints.
- Feedback textarea height persists in `localStorage` (100-800px) across reloads.
- A character counter on the feedback textarea warns at 8000 and 10000
  characters.
- Per-task feedback drafts autosave to `localStorage` (7-day TTL, 50 tasks max).
- Settings include a submit mode: `Ctrl/Cmd+Enter` (default) or `Enter` to send.
- Press `?` when not typing in a field to open a keyboard shortcut cheatsheet.
- `NotificationManager` writes in-flight events to `notification_inflight.json`
  (5 min TTL). `get_status()` reports counts after restart without auto-resend.
- `POST /api/system/notifications/test` triggers a live notification self-test.
  Rate limit 6/min. Optional `provider`, `title`, and `message` body.
- Settings Test functions include Send system self-test with a status line for
  success, rate limits, and errors.
- `GET /api/system/health` adds `version`, `uptime_seconds`, `config_file_path`,
  a `notification` sub-check, and `degraded` when delivery success is below 80%.
- `GET /api/system/health` adds top-level `build` with `git_commit`,
  `git_branch`, and `git_dirty`.
- `checks.notification.per_provider` on health exposes per-provider stats without
  raw error text (`last_error_present` only).
- Each provider entry adds `last_error_class` (six stable categories) for
  dashboards.
- Each provider entry adds `success_streak` and `failure_streak` counters (only
  one non-zero at a time).
- `GET /api/system/sse-stats` includes `latency_ms` with P50, P95, and sample
  count for emit-to-deliver delay.
- `scripts/silent_failure_audit.py` blocks new `except Exception: pass` sites in
  `src/` unless the reviewed baseline JSON is updated.

### Changed

- `docs/troubleshooting.md` and the zh-CN mirror add §11 on the Cursor
  "Extension host terminated" banner and how to triage it.
- Troubleshooting docs use `network_security.bind_interface` for LAN
  reachability, not `web_ui.bind_interface`.
- Configuration docs show a TOML newline in the `[feedback].prompt_suffix`
  default so copy-paste matches `config.toml.default`.
- README screenshot tags use `height="320"` instead of inline `style` so
  GitHub keeps sizing; logo paths point at `src/ai_intervention_agent/icons/`.
- `.gitattributes` linguist rules target `src/.../locales` and
  precompressed assets under `src/ai_intervention_agent/static/`.
- CodeQL `paths-ignore` lists `src/ai_intervention_agent/static/locales/**`.
- The pull request template "Touched areas" list matches paths under
  `src/ai_intervention_agent/`.
- `scripts/README.md` indexes v1.6.0 maintenance scripts (brand color,
  perf bench, precompress, PWA icons, tag-push safety, smoke tests).
- `.github/SECURITY.md` supported versions read `1.6.x`; lessons-learned
  titles and root `package.json` metadata match v1.6.0.
- `scripts/ci_gate.py` runs `check_brand_color_consistency.py` on every
  CI pass.
- `check_brand_color_consistency.py` also baselines iOS-blue hex forms
  `#007aff`, `#0a84ff`, and `#0056cc`.

### Fixed

- Web UI, `validation-utils.js`, and the VS Code webview share one image
  MIME whitelist (six types). SVG uploads are rejected at every layer.
- Task countdown timers skip DOM updates in a hidden tab and resync rings
  on `visibilitychange`; expiry still triggers auto-submit while hidden.
- `multi_task.js` stores the 30s health-check interval id and clears it
  on tab hide and `beforeunload`.
- `NotificationManager` treats `RuntimeError` from `_executor.submit`
  during `shutdown()` as a benign race instead of a provider ERROR.
- On macOS, `find_config_file` warns when a legacy
  `~/.config/ai-intervention-agent/` config copy exists.
- `/fonts/<file>` and `/icons/<file>` return 404 unless the extension is
  on each route whitelist.
- Python `LogSanitizer` and VS Code `logger.ts` redact fine-grained GitHub
  PATs matching `github_pat_...`.
- `AI_INTERVENTION_AGENT_LOG_LEVEL` overrides `[web_ui] log_level`; the
  key is declared in `config.toml.default` and the configuration tables.
- Bare `except Exception: pass` sites in notification test push, mDNS
  cleanup, network security save, Bark `close()`, notification stats, and
  service-manager cache or HTTP client cleanup now log at DEBUG.
- i18n guard scripts strip `//` comments before block comments so orphan-key
  and no-CJK scans do not swallow following source.
- The VS Code `normalizeLang` parity test resolves `AIIA_I18N` from
  `globalThis` exports, not only `window`.
- Node 21+ i18n test harnesses mock `navigator.language` with
  `Object.defineProperty` because the built-in accessor is read-only.
- `scripts/package_vscode_vsix.mjs` and the brand-color pre-commit hook
  point at `src/ai_intervention_agent/static/` after the layout move.
- Locale, HTML-coverage, i18n CJK, and param-signature scanners exit 2
  with path diagnostics when a core file is missing.
- Tests for locales, CSS state tokens, `extension.ts`, and server imports
  fail loudly when a pinned file or public symbol is absent.
- `scripts/perf_e2e_bench.py` imports and spawns
  `ai_intervention_agent.web_ui` so all five benchmarks run again.
- Dead tombstone comments were removed from `static/js/app.js`; runtime
  behaviour is unchanged (`stopContentPolling` kept for `closeInterface`).

## [1.6.0] — 2026-05-08

### Added

- `interactive_feedback` accepts `timeout_seconds` (alias for `timeout`)
  and ignores client `task_id` (server always generates IDs).

### Changed

- Breaking: Python package and assets move under `src/ai_intervention_agent/`
  (PyPA `src/` layout). Update imports, patches, and coverage paths.
- `CONTRIBUTING.md`, `SECURITY.md`, `SUPPORT.md`, and
  `CODE_OF_CONDUCT.md` move to `.github/`.
- Coverage parallel-run data files write to `.coverage_data/coverage`
  via `pyproject.toml` `[tool.coverage.run].data_file`.

### Removed

- Sample `config.jsonc.default` template (TOML is default; existing
  JSONC configs still auto-migrate at startup).

### Fixed

- Relative markdown links in `.github/CONTRIBUTING.md`, `SECURITY.md`,
  and `SUPPORT.md` use `../` so GitHub resolves them.

### Security

- CodeQL log-injection findings: stdlib logs sanitize at the loguru
  boundary. System routes return generic errors instead of tracebacks.
- Locale-set endpoint gets CSRF protection.

## [1.5.45] — 2026-05-08

### Added

- Flask-Limiter sets `headers_enabled=True`. Rate-limited responses
  expose `X-RateLimit-*` and `Retry-After` on 429. Static assets stay
  exempt.
- `_SSEBus.emit` drops payloads above 256 KB and fans out an
  `oversize_drop` event with size metadata. `oversize_drops` appears in
  `stats_snapshot()` and `/api/system/sse-stats`.

## [1.5.44] — 2026-05-08

### Changed

- Static `Cache-Control` is consistent between `add_security_headers`
  and route handlers. `/static/locales/*` follows the same v=hash /
  no-v policy as JS and CSS instead of hourly refetch only.

## [1.5.43] — 2026-05-08

### Added

- `server_info_resource()` `recent_logs` merges WARNING/ERROR entries
  from the MCP host and Web UI subprocess, tagged `source: mcp` or
  `web_ui`. Cross-process fetch uses `_fetch_recent_logs_cached` with
  a 1.0 s TTL to respect `/api/system/recent-logs` rate limits.

## [1.5.42] — 2026-05-08

### Added

- `_fetch_sse_stats_cached` caches cross-process `/api/system/sse-stats`
  for 1.0 s so `aiia://server/info` polling does not exhaust the 60/min
  limiter.

### Security

- `LogSanitizer` redacts OpenAI `sk-proj-` / Anthropic `sk-ant-` keys,
  GitHub token forms, Slack `xox*`, AWS keys, Stripe, JWT, and URL
  basic-auth passwords. The old `sk-` pattern missed hyphenated scopes.

## [1.5.41] — 2026-05-08

### Added

- `task_queue.add_task` warns above 6 MB UTF-8 prompt size and returns
  `False` above 10 MB before taking the write lock.
- `GET /api/system/health` returns `{status, ts_unix, checks}` for
  liveness/readiness (`healthy` / `degraded` / `unhealthy` with 503).
  Rate limit 120/min, no loopback gate, no secrets in the payload.

## [1.5.40] — 2026-05-08

### Added

- `GET /api/system/recent-logs` returns sanitized WARNING/ERROR lines
  from the ring buffer (`?limit=N`, default 50). Rate limit 30/min.
  No loopback gate.

### Changed

- Every `task_queue` write path uses `_watched_write_lock(...)` with
  a diagnostic label, not only `add_task`.

## [1.5.39] — 2026-05-08

### Added

- `server_info_resource` exposes `sse_bus` from `/api/system/sse-stats`
  when the Web UI is up (0.5 s timeout, degrades when offline).
- `task_queue.add_task` uses `_watched_write_lock(...)` with a 30 s
  watchdog that dumps thread stacks on slow holds.
- SSE keep-alive is a named `heartbeat` event; counters flow to
  `/api/system/sse-stats` and MCP self-info.
- WARNING+ lines land in an `enhanced_logging` ring buffer (200 entries,
  sanitized) and surface as `recent_logs` in MCP self-info.

### Changed

- `_emit_config_changed_to_sse_bus` debounces editor save bursts at
  250 ms leading edge so clients get one `config_changed` event.

## [1.5.38] — 2026-05-08

### Added

- `_SSEBus.stats_snapshot()` and `get_feedback_counters()` expose SSE
  and `interactive_feedback` totals. `GET /api/system/sse-stats` (60/min,
  not loopback-gated) and `aiia://server/info` include them.
- Config hot reload emits a `config_changed` SSE event (`reason`, `hint`
  only). Web UI toast and VS Code status bar show the hint.

### Changed

- VSIX pack script default warn/fail packed size thresholds are 3 MB /
  5 MB (was 4 / 6). Overrides: `AIIA_VSCODE_VSIX_WARN_PACKED_MB` and
  `AIIA_VSCODE_VSIX_MAX_PACKED_MB`.

## [1.5.37] — 2026-05-08

### Added

- MCP middleware chain adds `RateLimitingMiddleware` (10 req/s, burst
  20) between `ErrorHandling` and inner handlers.
- `interactive_feedback` accepts optional FastMCP `ctx` and emits
  `task.created` / `task.notified` / `task.completed` progress events.
- `aiia://server/info` adds `runtime`, `fastmcp.version`, `middleware`,
  and `task_queue` blocks without starting the Web UI.
- `AI_INTERVENTION_AGENT_DEV_MODE` and `AI_INTERVENTION_AGENT_USER_MODE`
  override config path resolution; `_is_isolated_install_runtime()`
  detects uv/pipx tool installs.

### Changed

- README and docs describe SSE + HTTP transport, Bark loopback handling,
  and the middleware stack; MCP spec comment is 2025-11-25.
- `find_config_file()` warns when multiple config formats exist in one
  directory; `_is_uvx_mode()` uses a six-step priority chain with a
  cwd guard against false dev mode.
- Troubleshooting adds Bark deep-link issue #8; configuration docs list
  the env-override priority table.

## [1.5.36] — 2026-05-06

### Changed

- The VS Code status bar skips a write when `/api/tasks` leaves the
  presentation unchanged.
- VSIX packaging logs omit `WARN`/`FAIL` budget labels unless a
  threshold is actually exceeded.

## [1.5.35] — 2026-05-06

### Fixed

- The Web UI multi-task SSE debug logger no longer throws when
  `console` is missing unless `window.AIIA_DEBUG` is enabled.

## [1.5.34] — 2026-05-06

### Fixed

- Release tag `v1.5.34` ships the release-workflow notice downgrade
  and Web UI SSE console-noise fix from `v1.5.33`.

## [1.5.33] — 2026-05-06

### Fixed

- GitHub Releases again use a tag-based release after
  `workflow_dispatch` runs that only build artifacts.
- Optional Marketplace/Open VSX token skips log as `notice` instead
  of successful-run `warning` annotations.
- Multi-task SSE connection logs run only when `window.AIIA_DEBUG`
  is set.

## [1.5.32] — 2026-05-05

### Changed

- `ty` is 0.0.34 (was 0.0.7). `# type: ignore` comments migrate to
  `# ty: ignore` across production and test sources.

### Performance

- `httpx` and the notification manager load lazily in
  `service_manager` / `server_feedback`; `import service_manager`
  cold start is about 69 ms (was about 149 ms).
- `flask_limiter` imports defer until `WebFeedbackUI` construction.
- `_get_template_context` uses module-level RTL `frozenset`,
  cached `stat()` mtimes, and a stored `static_dir` path (~41 µs/call,
  was ~70 µs).
- `markdown` and its plugin instance initialize on first
  `render_markdown()` under `self._md_lock`, not at import time.

## [1.5.31] — 2026-05-05

### Performance

- `WebviewProvider._preloadResources` reads locale JSON, SVG, and
  Lottie in parallel via `Promise.all`. Cold-open wall time drops from
  about 52 ms to about 16 ms with no warm-cache behavior change.

## [1.5.30] — 2026-05-05

### Performance

- `server_feedback._sse_listener` uses the pooled `httpx.AsyncClient` from
  `service_manager.get_async_client`. The SSE `stream` call sets
  `httpx.Timeout(None, connect=5.0)` so the shared client idle limit does not
  close the event stream.

- `web_ui_mdns_utils` imports `psutil` inside `_list_non_loopback_ipv4`, so
  loopback-only binds skip the cost on every `web_ui` cold start.

- Swagger via flasgger loads only when `AI_AGENT_ENABLE_SWAGGER` is `1`, `true`,
  `yes`, or `on`. Otherwise `/apidocs/` serves a short HTML page with setup
  steps.

- `GET /api/tasks` calls `TaskQueue.get_all_tasks_with_stats()` for one
  `read_lock` pass so `len(tasks)` matches `stats["total"]`.

- Per-response CSP headers use `SecurityMixin._CSP_PREFIX`, `_CSP_SUFFIX`, and
  `_build_csp_header(nonce)` instead of rebuilding the full directive string each
  time.

## [1.5.29] — 2026-05-05

### Performance

- `server_feedback.wait_for_task_completion` polls every 30 s when SSE is
  connected and every 2 s when SSE is down, cutting redundant
  `GET /api/tasks/<id>` traffic during long tasks.

- `TaskQueue` uses `config_manager.ReadWriteLock` instead of
  `threading.Lock`, so concurrent reads do not block each other.

- `initMultiTaskSupport` in `multi_task.js` loads feedback prompts and the
  task list in parallel via `Promise.all`, shortening Web UI cold start.

## [1.5.28] — 2026-05-05

### Performance

- `templates/web_ui.html` preloads `app.js`, `multi_task.js`, `i18n.js`, and
  `state.js` in `<head>` so the browser fetches them before body scripts run.

- `notification-service-worker.js` cache-serves whitelisted static paths
  (`aiia-static-v1`). Registration no longer depends on the Notification API,
  so caching works on iOS 16 and privacy-locked browsers.

- Static responses prefer Brotli (`.br`), then gzip (`.gz`), then identity.
  `scripts/precompress_static.py` writes `.br` siblings; `brotli>=1.2.0` is a
  direct dependency.

## [1.5.27] — 2026-05-05

### Added

- `scripts/perf_e2e_bench.py` and `scripts/perf_gate.py` compare runtimes to
  `tests/data/perf_e2e_baseline.json` for local perf regression checks.

### Changed

- `.gitignore` un-ignores `tests/data/` so the perf baseline ships in the repo.
  `.gitattributes` marks `static/**/*.gz` as generated binary.

### Performance

- Notification routes in `web_ui_routes/notification.py` lazy-load
  `notification_manager` and providers after a `find_spec` gate at import.

- mDNS registration runs on a daemon thread so `app.run` binds the listen
  socket without waiting on Zeroconf probes (~1922 ms to ~203 ms spawn-to-listen).

- Web UI HTML defers `mathjax-loader.js`, inlines locale JSON for fixed
  `en`/`zh-CN`, and `image-upload.js` uses `createImageBitmap` when available.

- VSCode extension lazy-loads `BUILD_ID` without `git` when `.git` is absent,
  passes `extensionVersion` into the webview, and parallelizes locale reads.

- SSE `task_changed` events include `stats` from `get_task_count` so the
  extension status bar updates before the debounced `/api/tasks` fetch.

- `_SSEBus.emit` pre-serializes JSON and holds the bus lock only for subscriber
  snapshots.

- Precompressed `.gz` static siblings ship in-repo; routes serve gzip when
  `Accept-Encoding` allows (total static wire size about 2.5 MB to 796 KB).

## [1.5.26] — 2026-05-05

### Added

- `scripts/check_tag_push_safety.py` and `make release-check` fail before push
  when more than three version tags would hit GitHub's tag webhook limit.

### Fixed

- `fetchAndApplyTasks` in `multi_task.js` aborts `/api/tasks` polls after 6 s
  (`TASKS_POLL_TIMEOUT_MS`), matching the VSCode webview guard so stale polls
  recover.

### Performance

- `cleanup_completed_tasks_throttled` limits hot-path cleanup on
  `GET /api/tasks` and task detail to once per 30 s.

- `EnhancedLogger.log` checks `isEnabledFor` before dedup, fixing ghost dedup
  hits on filtered debug lines.

- `WebFeedbackUI.render_markdown` caches up to 16 prompts under `_md_lock`.

- `get_task_queue` lives in `task_queue_singleton.py` so `import web_ui` no
  longer loads `fastmcp` via `server.py` (roughly 425 ms to 271 ms cold
  import).

- `server_config` lazy-loads `mcp.types` at runtime; Web UI subprocess startup
  no longer pays the full import cost up front.

## [1.5.24] — 2026-05-05

### Fixed

- VSCode `updateServerUrl` skips work in its `finally` when the captured
  webview is no longer active (`this._view !== view`), avoiding disposed-
  webview errors and false `webview.ready_timeout` warnings.

- `scripts/check_i18n_orphan_keys.py` matches Prettier-style multi-line
  `_tl(...)` calls (`\(\s*['"]` after the opening paren). The same regex
  update applies to the copy in `tests/test_runtime_behavior.py`.

## [1.5.23] — 2026-05-04

### Changed

- Top-level `Makefile` adds `make test`, `make ci`, `make docs`, `make lint`,
  `make coverage`, `make vscode-check`, `make pre-commit`, and `make clean`.
- `scripts/bump_version.py` updates `CITATION.cff` version. `--check` covers
  eight version-bearing files including `CITATION.cff`.
- VSIX packaging warns at 4 MB packed and exits at 6 MB. Override with
  `AIIA_VSCODE_VSIX_WARN_PACKED_MB` and `AIIA_VSCODE_VSIX_MAX_PACKED_MB`.
- `scripts/ci_gate.py` fails on bilingual `docs/api` drift. It runs
  `check_locales.py` and `bump_version.py --check`.
- `scripts/generate_docs.py --check` compares generated API pages to disk.
  API reference now covers all 23 root `*.py` modules in English and
  zh-CN.
- `docs/configuration` and `docs/mcp_tools` quote the same timeout ranges as
  runtime `_clamp_int` (for example `frontend_countdown` up to 3600s).
- New docs: bilingual `docs/troubleshooting.md`, `docs/README.md`,
  `scripts/README.md`, and `packages/vscode/CHANGELOG.md`. README drops the
  obsolete `ai-intervention-agent.enableAppleScript` setting row.
- PyPI `Development Status` is `5 - Production/Stable`. Coverage reports use
  `fail_under = 88` in `pyproject.toml`.
- `/api/events` uses `@limiter.limit("300 per minute")` instead of the global
  60/min default.

### Fixed

- Web UI config cache no longer serves stale values after a concurrent
  `config.toml` edit invalidates the cache.
- OpenAPI for `GET /api/tasks` lists `deadline` under each task item again.
- `LogDeduplicator` uses `time.monotonic()` so clock steps back no longer
  suppress ERROR logs indefinitely.
- On MCP wait timeout or cancel, the server closes the Web UI task via
  `POST /api/tasks/<id>/close`. It retries `_fetch_result()` once before
  close when SSE completion races a failed fetch.
- `ConfigManager.reload()` clears pending in-process edits when the file
  changes on disk, with a warning listing discarded keys.
- mDNS startup failures log a warning and degrade to IP access instead of
  stopping the Web UI.
- VS Code surfaces `APPLE_SCRIPT_OUTPUT_TOO_LARGE` when osascript output
  exceeds `maxBuffer`, not a timeout.
- `server_config.py` clamp ranges match Pydantic for feedback and HTTP
  settings. Web UI and VS Code inputs allow `frontend_countdown` up to
  3600s.
- `POST /api/reset-feedback-config` also resets `backend_max_wait`.
- Bark no longer delivers duplicate pushes when `bark_timeout` is above 15s.
- Slow or backgrounded EventSource clients get an SSE disconnect so the
  browser reconnects instead of freezing the task list.
- Feedback settings debounce merges pending fields before save in the Web UI
  and VS Code webview.
- SIGTERM and SIGINT on the MCP server raise `KeyboardInterrupt` after
  cleanup so the process exits instead of hanging on stdin.

### Security

- Web UI sends `X-XSS-Protection: 0` and `Cross-Origin-Opener-Policy:
  same-origin`. CSP stays nonce-based.
- VS Code webview CSP nonce uses `crypto.randomBytes` instead of
  `Math.random`.
- Upload filenames containing NUL are rejected. `GET /sounds/<filename>`
  returns 404 unless the extension is `.mp3`, `.wav`, or `.ogg`.
- Upload handling caps 10 images and 100 MB total per request. Flask
  `MAX_CONTENT_LENGTH` matches the total cap plus 1 MB. Each part read stops
  at 10 MB plus one byte.

## [1.5.22] — 2026-05-04

### Changed

- `docs/mcp_tools.md` documents all three `predefined_options`
  shapes and normalization rules.
- `pyproject.toml` adds PyPI `Changelog` and `Release notes`
  project URLs; VS Code `package.json` adds license, homepage,
  bugs, and keywords; `CITATION.cff` and bilingual `SUPPORT.md`
  complete GitHub Community Standards links.

### Security

- Runtime dependencies upgraded to clear 17 production CVE/GHSA
  findings (`fastmcp` 3.2.4 and related chain). Pre/post
  `pip-audit` snapshots sit under `docs/security/`.
- `scripts/test_mcp_client.py` imports `_convert_to_content` from
  `fastmcp.tools.base` on 3.2+ with an `ImportError` fallback for 3.1.

## [1.5.21] - 2026-05-04

### Added

- MCP `initialize` returns server `name`, `version`, Chinese
  `instructions`, `website_url`, and embedded `icons` (no CDN).
- `interactive_feedback` has MCP tool annotations so desktop clients
  skip spurious destructive-operation prompts.
- `CONTRIBUTING.md` and `CODE_OF_CONDUCT.md` (Contributor Covenant
  2.1, bilingual).

### Changed

- `docs/mcp_tools.md` and zh-CN twin document server metadata and tool
  annotations; README files link MCP 2025-11-25 compliance docs.
- `.editorconfig` and `.gitattributes` standardize indentation and LF
  line endings for text sources.

## [1.5.20] - 2026-05-04

### Added

- `interactive_feedback` accepts drift aliases for `summary`, `prompt`,
  `project_directory`, `submit_button_text`, `timeout`, and related
  fields without failing Pydantic validation on first call.
- Full PWA icon set in `manifest.webmanifest` passes Lighthouse
  installability checks.
- `predefined_options` supports default selection in `str`, `dict`,
  and `list` shapes.
- Settings page adds loopback-only Open in IDE for the active config
  and `config.toml.default` via `subprocess` with `shell=False`.
  Editor order: `AI_INTERVENTION_AGENT_OPEN_WITH`, request `editor`,
  then auto-detect.
- `bark_url_template` supports `{task_id}`, `{event_id}`, and
  `{base_url}` for notification deep links.

### Changed

- `PROMPT_MAX_LENGTH` default is 10 000 characters (was 500).
- The `interactive_feedback` registration docstring and VS Code
  `engines.vscode` align with MCP client and `@types/vscode` baselines.

### Security

- `dependabot.yml` ignores `@types/vscode` bumps that conflict with
  the manually aligned `engines.vscode` field.
