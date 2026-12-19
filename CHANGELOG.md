# Changelog

All notable changes to this project are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

> Earlier history (versions ≤ 1.5.19) lives in the git log only.

## [Unreleased]

### Changed

- `main` takes a commit only after the check `tools` has passed on it. The ruleset `main protect` of the repository
  requires it, with no bypass, so `git push origin main` of a new commit is refused. Push the commit to `develop`
  first, wait for the green check, then push the same commit to `main`. `docs/workflow.md` has the steps, and the
  release checklist and the recovery page point to it.

### Removed

- The manual workflow `Bump Version` (`.github/workflows/bump_version.yml`) is gone. It had never run. It pushed its commit
  with the token of the run, and `main` refuses such a push now, because a push made with that token starts no workflow and
  so the commit can never carry the check `tools`. Bump the version on your machine with `scripts/bump_version.py`, as step 4
  of `docs/release-checklist.md` says.

## [2.0.1] - 2026-12-19

### Added

- A `commit-msg` Git hook, `scripts/strip_ai_coauthors.py`, removes the `Co-authored-by` lines of AI coding agents (Claude, Cursor,
  Codex, Copilot, aider and others) from a commit message, and refuses a commit whose author or committer is such an agent.
  GitHub lists the name in such a line under Contributors, and this project does not want an AI agent there. `make install-hooks`
  installs the hook. The `pre-push` stage runs the same check on the commits that no remote has yet, so a commit that skipped
  `commit-msg` still stops there. `--scan --all` checks a whole history, and `--amend-head` cleans `HEAD` for
  `git rebase --exec`. Other trailers (`Made-with:`, `Assisted-by:`), automation bots such as Dependabot, and people stay.
  The hook knows the address that Copilot writes in VS Code (`copilot@github.com`) and the address of the Antigravity
  CLI (`antigravity@google.com`). Users of the Antigravity CLI report (google-antigravity/antigravity-cli#230) that
  GitHub links the second one to a private account that has nothing to do with Google, so such a trailer would list a
  stranger under Contributors. A search in the public commits of GitHub (December 2026) found trailers of agents that
  the first list missed, and the hook knows them now: Perplexity, Manus, Hermes Agent, Continue, Qoder, CodeBuddy,
  Lingma, Zed, Bolt, Replit, Tabnine, Amazon Q, Doubao, MiniMax, GLM, Meta AI, Codebuff, the GitHub account of the
  Gemini CLI and a few more. A second search added Ona, Letta Code, Pochi, v0, Roomote, Tembo, Auggie, Lovable, Rovo Dev,
  the address of the OpenRouter gateway (it signs with the name of the model, so the hook looks at the address) and the
  review bots Greptile, cubic, Ellipsis, Sourcery and Qodo (GitHub records the bot as a co-author when someone applies
  its suggestion). Each one was seen in real commits, from a few dozen to over a hundred thousand. The Antigravity
  CLI signs as `agy` (`Agy CLI <noreply@google.com>`), and the hook knows that name now. A GitHub account whose name
  ends in `-agent` counts as an agent as well. A person with the same first name, or an employee of one of these
  companies, keeps the line: the hook looks at the address, not at the name alone. A Dependabot or Renovate bot keeps
  its line too, also when its name looks like a model (`llama-renovate[bot]`).
- The `tools` job of the `Tests` workflow, and `make ci`, scan the whole history for AI attribution
  (`scripts/strip_ai_coauthors.py --scan HEAD`). The local hooks cannot see a push made with `--no-verify`, or a commit
  made on github.com (**Squash and merge**, an applied suggestion); this scan runs on the server, so such a commit turns
  the job red. The checkout holds one commit, so the step fetches the history first, and it fetches no tags: the
  changelog check, which skips when there is no tag, stays as it was.

### Changed

- The default `resubmit_prompt` and `prompt_suffix` are longer texts now, and they are the texts of the owner's own
  configuration. `resubmit_prompt` (what the AI reads when nobody answered, or on an error) says that the user is away,
  that the AI keeps working on its own recommendation, that it does not end the task and does not wait for long, that it
  tests for real before it says that a problem is solved, and that code and test output show no warning or error.
  `prompt_suffix` (added to every answer) forbids subagents and asks the AI to ask only through the MCP server
  `ai-intervention-agent`, to give a recommended answer with each question, to ask for feedback before it finishes,
  and to keep trying when a call fails. A `config.toml` that already holds the two keys
  keeps its values, and the first start writes the new template only where no file exists. To get the new texts, delete the
  two lines or copy them from `config.toml.default`. The recorded answers of the Python oracle were rewritten for the new
  texts with `tools/golden/retext_defaults.py` (see `tools/golden/README.md`). The replay of the configuration manager
  keeps the oracle's hashes and reads the new texts as the old ones before it hashes, so it still proves that the manager
  behaves as the oracle did.
- The offline page (shown when the server is away) has a new look. The crossed-out Wi-Fi icon with its blinking arcs and
  the card are gone. The page plays the "overview" animation of the product above the title (`static/lottie/overview.json`,
  20 seconds at 12 frames per second). A small player in the page draws it on a canvas, with no WebAssembly. It draws
  the same pixels as lottie-web does (59 sampled frames, no pixel differs). The line art has the colour of the text, so
  it is light in the dark theme, and the accent is the brand orange. The last second of each round fades out, so the loop
  has no hard cut. With reduced motion the page shows the last frame and sets no timer. A tab in the background stops the
  animation and goes on from the same frame. If the file is not there, the page shows a still picture and works as before.
  The page asks the server every 5 s as before, and the animation has no part in that. The button has a transparent
  border now, so it still shows as a button in a Windows contrast theme. It no longer takes the focus when the page
  opens, so no ring is drawn around it until a key is pressed (Tab brings the ring back). The words are the same in
  English, Simplified Chinese and Traditional Chinese. The page fits one screen on a phone held sideways (height under
  30rem): the animation and the gaps get smaller, so the title, the button and the name of the product stay in view and
  there is no scroll bar for the last line. When the text is set to twice the size, the column no longer grows wider
  than the window, so there is no sideways scroll, and the button may be as narrow as the column. The worker keeps the
  animation next to the page when it installs (`OFFLINE_ASSET_URLS`) and answers a request for it from the offline cache
  first, so the page looks the same when the server is down. The cache is `aiia-offline-v11`, so a browser that has the
  worker installed fetches the new page and the file when it updates the worker. The file adds 2.5 MB to the package
  (1.8 MB of JSON and the `.br` and `.gz` copies that the server sends). The goldens of the page and of the worker
  script were recorded again from the Rust server, and the vector of the page templates from Jinja2 with the new
  template.
- The history of the repository was rewritten once (2026-12-18) to take the `Co-authored-by` lines that name AI tools out
  of the commit messages. Commit hashes changed, also those of the tags `v2.0.0` and `python-oracle-final`. The tree of
  every commit is the same. A clone from before that day needs a new clone, or `git fetch` and a reset. The
  `Co-authored-by` and `Signed-off-by` lines of Dependabot stay. The files of the 2.0.0 release are not rebuilt: their
  build information names the old hash `8fbf5c8b`.
- The root of the repository holds fewer files and less leftover. `pytest.ini` is gone: its settings are the
  `[tool.pytest.ini_options]` table of `pyproject.toml` now. The root `pyproject.toml` describes the Python tools and
  nothing else: it no longer carries the metadata of a package that nothing builds (classifiers, keywords, URLs, licence,
  authors, readme), and no second copy of the dev dependencies (`[project.optional-dependencies]` held the same list as
  `[dependency-groups].dev`; `uv.lock` drops the copy too). The metadata of the wheel on PyPI is in
  `packaging/pypi/pyproject.toml`, and the tests that read a classifier, a URL or the licence read that file. `.gitignore`
  has 89 lines instead of 250 and `.gitattributes` 52 instead of 86: the rules for Django, Scrapy, Celery, Jupyter,
  PyInstaller, Sphinx and other tools that this repository does not use are gone, and so are the rules for `build/` and
  `*.egg-info/` (the release workflow still collects its wheels in `dist/`, which stays). A tree that has been built and
  tested ignores the same paths as before, and every tracked file has the same line ending.
- Rust dependencies: `fancy-regex` 0.14 → 0.21 (the stripping of Markdown from notification text; the output is the same on
  343,084 test inputs), `mdns-sd` 0.22 → 0.23, `if-addrs` 0.15 → 0.16, `nix` 0.31 → 0.32, and the minor and patch updates
  `brotli` 9.1.6, `chrono` 0.4.46, `comrak` 1.4.0, `getrandom` 0.4.4, `indexmap` 2.15.0, `rmcp` 3.15.0, `similar` 3.3.0 and
  `tokio` 1.54.2 (Dependabot pull requests #151 to #155).
- Rust dependencies: `tracing` 0.1.45, `tracing-subscriber` 0.3.24 and `tracing-attributes` 0.1.32 (patch updates, Dependabot pull
  request #157). Only `Cargo.lock` changes.
- The VS Code extension tests use `@vscode/test-cli` 0.0.16 (Dependabot pull request #150).
- GitHub Actions, pinned by SHA: `actions/setup-node` 7.2.0, `astral-sh/setup-uv` 10.4.2, `github/codeql-action` 4.39.7,
  `reviewdog/action-actionlint` 1.85.1, `step-security/harden-runner` 2.24.0 and `taiki-e/install-action` 2.91.1
  (Dependabot pull request #156). The `upload-sarif` step of the Scorecard workflow now uses the same release of
  `github/codeql-action` as the CodeQL workflow (4.39.7); its old pin carried a comment (`v3.30.11`) for a tag that
  does not exist.
- The Linux wheel build of the release workflow installs a fixed release of rustup (1.29.4) and checks its sha256 before it
  runs it, where it used to run the script that `sh.rustup.rs` serves on the day (Scorecard check `PinnedDependenciesID`). The
  build container no longer prints pip's notice about running as root. The smoke test of a wheel
  (`packaging/pypi/smoke_wheel.py`) makes its virtual environment with symlinks on Linux and macOS, as `python -m venv` does, so
  that it also runs on a Mac whose Python comes from uv. No file of the product changes.

### Removed

- `CITATION.cff` is gone, so GitHub no longer shows the "Cite this repository" box on the page of the project.
  `scripts/bump_version.py` no longer writes or checks the file, and it no longer reads the date of a changelog heading
  to set `date-released`. The files that the script keeps in step are `Cargo.toml`, `Cargo.lock`, `pyproject.toml`,
  `uv.lock`, `package.json`, `package-lock.json`, `packages/vscode/package.json` and the example version in
  `.github/ISSUE_TEMPLATE/bug_report.yml`. No file of the product changes.

### Fixed

- `cargo test` leaves nothing in the temp folder any more. The replay of the configuration manager
  (`tests/vectors_config_manager.rs`) made one directory `aiia-manager-XXXXXX` for each of its 153 scenarios and left it
  there, and the rig of the system routes (`tests/system_host_support/rig.rs`) left a few more (`.tmpXXXXXX`). The manager
  writes a change that still waits for its write when it drops, and the rig's timer writes it after a pause. The test had
  removed the directory by then, so the write made it again. The directory is the last field of the replay's driver now,
  and each scenario checks that nothing of it is left. Dropping a rig makes the manager write and stop its timer first.
  The product is not affected.

## [2.0.0] - 2026-12-17

### Added

- `ai-intervention-agent web` runs the Web UI server in the current process. It takes `--host`,
  `--port`, `--prompt`, `--predefined-options`, `--task-id`, `--auto-resubmit-timeout`,
  `--output-file`, `--external-base-url`, `--mdns-hostname`, `--trusted-hosts` and
  `--exit-when-unused`.

### Changed

- The program is now written in Rust. The MCP server, the Web UI server and the page in the browser
  were rewritten, and the Python code is gone. One native program, `ai-intervention-agent`, replaces
  the Python package and its 15 direct dependencies. It needs no Python and no Node.js when it runs.
  The tool `interactive_feedback`, `config.toml`, the HTTP routes, the event stream and the pages
  behave as in 1.9.2, except for the points below. Recorded sessions of the Python program
  (HTTP, MCP and page scenarios) replay against the new program and give the same answers. The
  complete list of deliberate differences is in `docs/rust-rewrite/audit.md` (in Chinese).
- Breaking: the PyPI package holds the program and no Python code. `import ai_intervention_agent`
  fails, and so does `python -m ai_intervention_agent.server`. Start the server with
  `uvx ai-intervention-agent`, or with the `ai-intervention-agent` command.
- Breaking: PyPI has a wheel for Linux x86_64 and aarch64 (glibc 2.28 or newer), macOS arm64 and
  x86_64, and Windows x86_64. There is no source distribution. On any other platform (Linux with
  musl, Windows on ARM64, FreeBSD, glibc older than 2.28), `pip` and `uvx` skip this release without
  an error and install 1.9.2 when the Python in use is 3.11 or newer. Build the program from source
  there, as the README says.
- The page is a WebAssembly module built from Rust. The `Content-Security-Policy` of `GET /` adds
  `'wasm-unsafe-eval'` to `script-src`, and a browser that cannot run WebAssembly cannot show the
  page. The styles, fonts, icons, sounds, translations and the libraries `marked`, Prism and MathJax
  are carried over.
- `GET /apidocs` and `GET /apidocs/` answer one fixed page that says the API documentation is not
  available. The live Swagger UI is gone, and `AI_AGENT_ENABLE_SWAGGER` only makes the start log one
  `WARNING`.
- A request body with `NaN`, `Infinity` or an integer beyond 64 bits is invalid JSON and gets a 400.
  In `config.toml`, an integer beyond 64 bits makes the whole file unreadable: the program logs an
  `ERROR` with the line and column, runs with the defaults and does not rewrite the file.
- Responses carry no `Server` header, and the dynamic routes no longer compress their answers.
  Static files are still sent as `.br` or `.gz` copies by `Accept-Encoding`.
- Saving a setting keeps every key, value and comment of `config.toml`. The layout of the written
  file can differ in a few shapes, such as dotted keys and inline tables.
- Log lines have no traceback under them. The error is written at the end of the line.

### Removed

- The Python modules, and the 15 Python packages they needed: `fastmcp`, `mcp`, `flask`,
  `flask-compress`, `flask-cors`, `httpx`, `platformdirs`, `pydantic`, `plyer`, `psutil`, `tomlkit`,
  `zeroconf`, `loguru`, `flasgger` and `brotli`.
- The 88 API pages of `docs/api` and `docs/api.zh-CN`. A script generated one page for each Python
  module from its docstrings, and the modules are gone. The two pages `index.md` and
  `config_manager.md` of each language stay as short pointers, because the readme of every older
  release and the header of `config.toml.default` link to them. The pages of 1.9.2 are in the git
  history.

### Fixed

- A code block of more than 12,000 characters is shown without colors. Some input made the Prism
  grammars take quadratic time, so one huge block could freeze the Web UI tab or the VS Code panel.
- Code blocks in Python, Bash, JSON, YAML, TOML, diff, TypeScript and 22 more languages have colors
  again, in the Web UI and in the VS Code panel. Version 1.9.2 colored only JavaScript, CSS and HTML.
- On Windows, saving a setting no longer fails when antivirus, the search indexer or a sync client
  holds `config.toml` for a moment. The save waits up to 0.4 seconds and tries again.
- The `aiia://server/info` resource still lists the recent log lines when one line from the Web UI
  has no usable time. Before, that one line dropped the whole list and showed a `TypeError`.
- In a light theme, the VS Code panel shows variables, built-in names, character literals and removed
  diff lines in readable colors. Before, `$f` in a Bash block was almost white on white.

### Security

- The 15 Python packages of 1.9.2, and every advisory filed against them, are no longer part of the
  program. The release build stops on an advisory for a Rust crate (`cargo audit`), on a yanked
  crate and on an npm advisory.
- `package-lock.json` moves `glob` to 14.0.7 and `cross-spawn` to 7.1.2 (GHSA-qxr8-q827-836c,
  GHSA-ghv9-86vm-4v8m). Both sit in the VS Code dev toolchain only. The dependency audit passes again.
- `package-lock.json` moves `minimatch` to 11.0.10 (GHSA-cf2h-pxjq-68xw, GHSA-c859-jr93-m5j4,
  GHSA-hqmv-qgp3-jx75). It sits in the VS Code dev toolchain only. The dependency audit passes again.
- The root `package.json` holds `semver` at `^7.8.6`, and `package-lock.json` moves `semver` to 7.8.6
  (GHSA-rfgr-cjwv-66j6). It sits in the VS Code dev toolchain only. The dependency audit passes again.
- `uv.lock` moves `filelock` to 4.3.2, which fixes 30 advisories (29 are fixed in 4.3.0, one in
  4.2.12). `pre-commit` pulls it in. It belongs to the development tools of the repository and not
  to the published package, which has no Python dependencies.

## [1.9.2] - 2026-11-28

### Added

- Ten new `[notification]` keys (`bark_level`, `bark_sound`, `bark_group`, `bark_ttl`,
  `bark_markdown` and five more) set the options of the Bark push. Unset keys change nothing.
- With `bark_retract` on, a finished task (answered, timed out or cancelled) sends a silent Bark
  push that deletes its notification. It needs Bark 1.5.2 and bark-server 2.2.5.
- The Bark section of the settings page and of the VS Code panel has a "More options" fold with a
  box for each of the eleven Bark keys. It is closed until you open it and hidden while Bark is off.
- New `[feedback]` keys (`resubmit_followups`, `resubmit_mode`, `prompt_suffix_presets`) vary the
  resubmit prompt by round and the answer suffix by task kind. The defaults keep the old texts.
- The Web UI takes `--exit-when-unused`: it exits when no MCP process holds a lease on it. The MCP
  server sets it; a Web UI that you start by hand never exits by itself. MCP processes hold leases
  with the new `POST /api/lease` and `POST /api/lease/release`.
- A Web UI that listens beyond this computer shows a sign-in page to a browser that has no token. The
  visitor pastes `network_security.api_token`, or opens `http://<address>:<port>/#token=<token>`. The
  new `POST /api/session` then sets a cookie for 30 days.
- The MCP server sends `X-API-Token` when `network_security.api_token` is set and the Web UI is not on
  this computer.
- The Web UI publishes `ai.local` again by itself when the network changes (a Wi-Fi switch, a cable
  plugged in or out, a new IP address) and when the computer wakes from sleep. The new record is out
  within about 10 s. A failed try repeats 10, 20, 40, 80, 160 and 320 s later, then every 10 minutes
  until it works, so a Web UI that runs for days is never left without `ai.local` after a bad hour.
  The first six failures are logged; later ones only go to the debug log.
  `mdns.auto_refresh = false` turns this off.
- `web_ui.replace_older_web_ui` (default `true`) turns the replacement of an idle Web UI of an older
  release on or off. With `false`, the MCP server keeps the old Web UI and logs one `WARNING` that
  names the key. An edit applies at the next feedback request.

### Changed

- Breaking: a Web UI that listens on `0.0.0.0` or a LAN address answers every client that is not on
  this computer with `401` until the client shows `network_security.api_token`. With no token set, it
  refuses all of them. Set the token (on `0.0.0.0`, `POST /api/system/rotate-api-token` makes one).
  A Web UI on `127.0.0.1` is unchanged.
- A Web UI that listens on every address (`0.0.0.0`, `::`) counts the addresses of this computer's
  network cards as this computer. A browser on the computer that opens `http://ai.local:8081` or
  `http://<LAN address>:8081` needs no token. Another device still does, and so does a visitor of a
  reverse proxy that connects by such an address and sends `X-Forwarded-For`, `Forwarded` or
  `X-Real-IP`. A Web UI on one LAN address keeps the strict rule. The routes that start programs or
  change the log level (`rotate-api-token`, `log-level`, `open-config-file`) still need the loopback
  address or the token.
- A request from `127.0.0.1` that carries `X-Forwarded-Proto`, `Forwarded` or `X-Real-IP` but no usable
  `X-Forwarded-For` comes from a reverse proxy that does not say who the visitor is. While
  `trusted_proxy_hops` is 1 or more, the token wall and the routes that start programs or change the
  log level treat that visitor as another computer, and the log has one `WARNING`. Before this, the
  visitor counted as this computer. `trusted_proxy_hops = 0` and a request with no proxy header are
  unchanged.
- An MCP server of a newer release stops the Web UI of an older release on its port and starts one of
  its own, when that Web UI is on this computer and holds no task (none waiting, none shown, none
  answered a moment ago). Before this, the old Web UI answered for as long as it ran, and nothing of
  the new release reached you until you stopped it by hand. The MCP server asks `GET /api/tasks`
  first and stops the Web UI with `POST /api/close`. Each MCP process does this at most once per
  port. A Web UI that has a task (it is replaced once it is idle), is newer, says no version, is on
  another computer or refuses to stop is reused as before, with one `WARNING`. A Web UI that you
  started by hand counts too.
- Breaking: the VS Code extension cannot send a token. Set `ai-intervention-agent.serverUrl` to an
  address of this computer, such as `http://localhost:8080`, or use an SSH tunnel.
- Breaking: `prompt_html` in the answers of `GET /api/config` and `POST /api/update` is always an
  empty string, and `GET /api/config` takes no `?html=` parameter. Read `prompt` and render it as
  Markdown. The field stays for now, marked deprecated; a later release removes it.
- The server no longer renders Markdown. The page and the VS Code panel render it in the browser.
  Both show a message of more than 200,000 characters, or one the browser cannot render, as plain
  text. The `markdown` and `Pygments` packages are no longer dependencies.
- Breaking: `aiia://server/info` reports the process memory as `peak_rss_bytes` (the largest
  resident size) and no longer as `rss_bytes`.
- The settings page has three groups and hides `mobile_optimized`, which stays valid in
  `config.toml`. The VS Code panel has two of them and a "Config file" group.
- Screens say an AI question, your reply and an auto-reply when the countdown ends. The old words
  (auto-resubmit, suffix) are gone from the screens; config keys and API fields keep their names.
- The 404 page uses the language of the main page (English, `zh-CN` or `zh-TW`), like the offline
  page. Its button meets AA contrast in both themes.
- English interface texts use short sentences instead of comma chains: setting hints,
  browser-support notes, notification fallbacks, and Bark, audio and file errors.
- The connection status of the Web UI, the hint after the server stops and the toast of the Bark
  test page no longer use a dash between two clauses, in all three languages.
- Chinese texts use the full-width colon before a value, two lose English jargon, and the Swagger
  texts of the task, feedback and system routes use full-width brackets and commas.
- Docstrings, Swagger blocks, log lines and dialog texts no longer state what the code does not do,
  for example a 404 of `POST /api/tasks/<id>/activate` that the route never returns.
- Swagger and in-code API texts of other routes state the status codes and limits that the code
  uses, for example the three `409` cases of `POST /api/tasks`.
- The parameter texts of `interactive_feedback` and the `HELP` lines of `/api/system/metrics` use
  short sentences and name no internal function or constant.
- A `config.toml` with a syntax error, a repeated key or a wrong encoding now logs three short
  lines with the file path, the position and the next step, not two tracebacks of 60 lines.
- The confirmation of "Reset reply settings" names the three settings that the page does not show
  but the reset also changes: the maximum wait, the skill folders and the local image folders.
- The guides match the code again, from the middleware count and the task queue owner to the health
  output, the diagrams and the fields of `--print-config`.
- `config.toml.default` and the configuration guides say what the program does with a value, such as
  the minimum of 10 for `feedback.frontend_countdown`.
- New pages `docs/product.md` and `docs/product.zh-CN.md` describe the product on one page: what it
  does, its features, the path of one question and the decisions that keep it small.
- The twelve README screenshots show the current screens: Chinese, light and dark theme, desktop and
  phone, with and without a question, and with the settings open.
- Comments, tests, the Web UI, the VS Code panel and `docs/` use plain, short sentences without
  round labels. `docs/` pages that only logged a past round are removed.
- Reader-facing text uses American English spelling, and the editor is written `VS Code` in the
  issue templates, the security policy and the script messages.
- Script help texts say what the code does: `ci_gate.py` lists its steps, and
  `generate_docs.py --format` accepts only `markdown`.
- The texts of `webview.retainContextWhenHidden` say to reload the window after a change, because
  the extension reads the value once at start. `CONTRIBUTING` says which check runs when.
- The keyboard cheat sheet has a row for `Ctrl+/` (`Cmd+/` on macOS), the key that also opens it in
  the reply box, next to `?`. Its subtitle names both keys.
- The hidden +60 s and freeze buttons are removed from the page and the panel. The `/extend` and
  `/freeze` routes stay for the typing hold and for API callers.
- A plain `pytest` run stays quiet (`log_cli` is off); `--log-cli-level=INFO` turns live logging on.
  The root `npm test` runs the VS Code tests too.
- The release workflow puts the `CHANGELOG.md` section of the tag on top of the GitHub Release page;
  `scripts/release_notes.py <tag>` prints it. A missing section does not stop the release.
- Internal: truncated comments are whole sentences again, comments and test docstrings that the code
  did not back are corrected, and the tests drop their round labels.

### Fixed

#### Web UI

- A long or deeply nested message no longer freezes the VS Code panel or hides the question
  (`/api/config` answered 500 when the Markdown library of the server failed). Above 200,000
  characters, the page and the panel show plain text.
- A task that you click stays active, and a box that you tick during a task switch stays with its
  own task, so a countdown no longer sends an option that you never chose.
- When a countdown ends while another task is on screen, the page and the panel answer the ended
  task with what was saved for it, and leave the task on screen as it is.
- When a countdown ends with every box as the AI recommended, that counts as no choice, and the page
  and the panel send `resubmit_prompt` or only the typed text. A changed box is an answer.
- A countdown answer sends the attached images, and images alone count as an answer. On the page, a
  submit with nothing left to send shows a notice and sends nothing.
- One submit sends one answer: Submit stays disabled while it sends, and the submit shortcuts ignore
  key repeat. A submit clears only the feedback checkboxes, not the settings toggles.
- When a question closes before you send, the page keeps your unsent text, with Restore and Discard
  buttons. Delete edits text again in a field that has images attached.
- A submit waits up to 10 s for image compression, then sends each image as it is. A transparent
  WebP stays transparent after compression.
- An image that the browser cannot decode is refused and removed instead of sent (SVG and GIF are
  still accepted). A failed upload shows its reason once.
- Dragging image files onto the page adds as many pictures as fit under the limit of 10, instead of
  refusing the whole drop. A waiting picture keeps its preview after 20 minutes.
- A task that is already `completed` when a client first sees it is not announced or counted. A task
  id with a quote or a backslash no longer breaks the tab bar.
- `POST /api/tasks` cleans `predefined_options` as `interactive_feedback` does: a blank label is
  dropped with its recommendation, and a label over 10 000 characters is cut with `...`.
- The offline page probes every 5 s, also in a hidden tab, and uses the language of the last page.
  When the service returns, the page announces only the tasks that it did not show before.
- Task tabs show only the `header_label` of a task. A tab has a countdown ring only when
  `auto_resubmit_timeout` is positive, and the ring stops at 0.
- The page and the VS Code panel use the same 10 s idle time for the typing hold, and the hold
  belongs to the task that was on screen at the keystroke, not to the next task.
- Task tabs switch with `]` (next) and `[` (previous) instead of Tab. By default, a held key no
  longer repeats its shortcut, so holding `[` or `]` no longer hits `429 rate_limit_exceeded`.
- On macOS, the `?` cheat sheet shows `Cmd` instead of `Ctrl`. `Ctrl+/` (`Cmd+/` on macOS) opens the
  cheat sheet in text fields too; `?` works only outside them.
- Four shortcuts no longer act behind an open dialog (`Cmd/Ctrl+Enter`, Delete, `Cmd/Ctrl+U` and
  `Option/Alt+C`). In the Insert code box, `Cmd/Ctrl+Enter` inserts the code instead of submitting.
- While an input method composes a word (Chinese, Japanese, Korean), Escape and Tab no longer close
  the settings panel or the Insert code box, and `Cmd/Ctrl+Enter` no longer inserts code.
- Late clipboard text from Insert code fills the paste dialog when it is still open, empty and
  unchanged after the 1.5 s wait.
- The custom notification sound accepts m4a, FLAC and WAV files with variant MIME types and is kept
  across visits. A sound that the browser keeps locked is dropped after 0.3 s.
- The answer box keeps the height that you set by dragging. Its counter counts UTF-8 bytes against
  500000, shows amber from 80% of the limit and red above it.
- Agent messages keep single line breaks and show raw HTML as text (except `<br>`). A paragraph of
  unclosed `*`, `_` or `~` no longer freezes the page or the panel.
- Each selected option appears on its own line in the reply, after `选择的选项:`, as a `- ` item. Wrapped
  lines are indented, so a comma inside an option does not merge lines.
- A failed reset of the reply settings shows its own message (a message from the server still wins),
  and a failed load of the active question shows its own message.
- "Reset notification settings" now warns that it reaches every other browser and the VS Code panel,
  and that it switches Bark off but keeps its Device Key and server address.
- A blank Bark Push URL or click-link template counts as empty on load, save and test, and the Test
  button needs only the Device Key. Setting notes align under their fields at every width.
- `GET /api/system/network-base-url-status` uses the host and port of the running Web UI, so
  `effective_base_url` matches `AI_INTERVENTION_AGENT_WEB_UI_PORT` and `--port`.
- The PWA manifest sets `lang` to `en`. On a page that nobody has used yet, the console no longer
  logs "The AudioContext was not allowed to start".
- A page opened from a Bark test link with `aiia_test=1` shows the test toast for 4 s after the
  scripts load. The language box in the settings panel shows the saved preference, `auto` included.
- Text and controls meet WCAG AA contrast in both themes, including the primary controls, status
  messages, placeholders, and the empty and offline pages.
- While the live-update stream is down, the connection pill shows `Reconnecting` and then `Offline`
  in matching colors; it said "Live" in both states. It does not wrap on phones.
- The theme, settings and dialog close buttons show a focus ring for a key press again. In a Windows
  contrast theme (`forced-colors`), focus rings, close crosses and status dots stay visible.
- The strip of chosen pictures and the close button of the picture viewer are readable in the light
  theme. The toast now has a border and a shadow, and the volume row wraps on a phone.
- Notes in Chinese, Japanese and Korean stay upright. On the page, prompt rows are separated by a
  line, and the image preview no longer sends a broken-image request at load.
- Minified and compressed Web UI assets stay valid when an install makes them a few milliseconds
  older than their sources; a copy is stale only when its source is more than 10 s newer.
- After you press "Stop service" and the next question arrives, the page leaves the "Service
  stopped" screen when that question shows, or when the service answers again. Before, the page
  said "Service stopped" again after you answered the new question, and the waiting screen with its
  hourglass and connection badge did not come back. A second press while the first one is still
  sending is ignored.
- A submit that the server refuses with `404` (the question is gone, for instance after a restart)
  or `409` (it was answered in another window) reads the task list at once, so the page stops
  offering that question. Before, it stayed until the next poll, up to 30 s with the stream up.
- When the task list answers `401` (on a Web UI beyond this computer: the token was changed or the
  cookie is gone), the page reloads itself once, to the sign-in form, if no text or image of yours
  would be lost. Otherwise it says that the sign-in has ended, once a minute, and keeps your text.
  Before, the page kept its last question and a "reconnecting" badge until you reloaded it by hand.
- The toast for a refused request (`401` or `403`) now says that what you typed is still on the page
  and that you should copy it before you refresh. Before, it only pointed at the network settings.
- Internal: the Escape shortcut no longer runs a dead branch.

#### VS Code extension

- The extension host announces the first question after the Web UI starts, and finds a restarted Web
  UI within about 5 s. A first task list that does not answer in time counts as an outage.
- In a window where the panel was never opened, the extension notifies new questions again.
- Closing the panel before it reports ready no longer delivers its queued messages to the next
  panel.
- A task that you click in the panel stays active while the activation is pending, and a poll no
  longer takes the server's previous active task over your choice.
- When you switch tasks while a resubmit prompt loads, the panel answers the ended task from its
  saved data and attaches no images of another task.
- Before a countdown answers, the panel asks the server for the task and counts down again if the
  server extended the deadline. It no longer sends a second answer to a task that it just completed.
- The countdown ring of the panel uses the new total when typing makes a countdown longer. It no
  longer stops, empties early and fills from the wrong side.
- Attached images survive a hidden webview: the host keeps up to 10 images per task (20 tasks, 64 MB
  in total) when `retainContextWhenHidden` is off.
- The panel also keeps the unsent text of a question that closed before you sent it. Its bar with
  Restore and Discard appears once the answer box belongs to another question.
- A failed task switch shows the HTTP status (for example `Could not switch: HTTP 503`) or a hint to
  check that the service runs. A failed Insert code and a failed load show their own messages.
- After a language switch, the VS Code panel shows the connection state again, and the settings page
  no longer leaves the four "Notification check" rows on "Detecting…".
- The status bar tooltip takes its count words from the window language. When `config.toml` changes
  on disk, the host shows its own localized message instead of the hint for the browser page.
- On Linux, Remote-SSH, WSL and containers, the Simplified Chinese texts of the extension load again
  (file names with an upper-case `CN` were not found on a case-sensitive file system).
- The extension ships Traditional Chinese texts of its own; before, Traditional Chinese users saw
  English command titles, setting descriptions and host messages.
- When a macOS banner was requested but not delivered and the extension falls back to the status
  bar, it sends the same notification once more to VS Code alone as a toast.
- Code in the panel is readable in light themes: it uses the light token colors of the web page, and
  every token reaches 4.5:1 contrast on the backgrounds of seven editor themes.
- `[` and `]` switch tasks in the panel when no text field has focus and neither the settings nor
  the large picture are open. The tabs have `tablist` and `tab` roles.
- `http://[::]:8080` as `serverUrl` becomes `localhost`, as `0.0.0.0` does. The panel loads the same
  `marked` bundle as the page, so a pathological Markdown input no longer freezes it.
- Insert code fires an `input` event on the answer field, so drafts and the slash menu match a
  keyboard edit. The event stream parser accepts CRLF, LF and CR line ends.

#### MCP server and API

- The Web UI that the MCP server starts stays up while any MCP process uses it, and exits by itself
  after the last one is gone. A killed MCP process no longer leaves a Web UI that never exits, and
  closing one IDE window no longer stops a Web UI that another window uses (macOS and Linux).
- Two MCP processes that ask for a Web UI in the same second, while none runs, start it one after
  the other. A lock file next to `config.toml` (`.web-ui-start-<port>.lock`) makes the second one
  wait and then use the Web UI of the first. Before this, about one such start in four told the
  agent to call the tool again (`port_in_use` or `process_exited`) for a start that was fine.
- `POST /api/close` and the exit of an unused Web UI also work when the program that started the
  Web UI ignores `SIGINT`, as a background job of a shell script does.
- `aiia://server/info` names the process that holds the task queue (`held_by`) and reports its
  `total`, `pending` and `active` counts when the Web UI holds it.
- API error text follows the best supported language of `Accept-Language`; without a supported one,
  it uses the configured language. The page and the panel send their language with each request.
- Only unanswered questions count against the ten queue places; an answer frees its place at once.
- `POST /api/tasks` answers `400` for a task id that is `.` or `..`, holds `/` or a control
  character, or is over 512 characters. `interactive_feedback` rejects a blank `message` at once.
- `interactive_feedback` answers `Invalid argument: message is required` when `message` is missing,
  and `message must be a string, got <type>` when it is not a string. Both are English now.
- The submit routes turn CR LF and a lone CR in the answer text into `\n`. They accept uploads only
  in `image_*` fields: a form with files only in other fields gets `400 invalid_body`.
- `POST /api/tasks/<id>/freeze` keeps a frozen task at 0 s when `feedback.frontend_countdown`
  changes. A task restored after the clock was set back never gets a negative age.
- A wait that ends without an answer logs at INFO, and `POST /api/tasks` `409` refusals log at
  WARNING; both were ERROR. The stderr log of the MCP process redacts keys and escapes line breaks.
- When the Web UI exits during start, the MCP server stops waiting and reports `process_exited` with
  the exit code. A cancelled wait (Ctrl-C) ends the process even after a `ReadTimeout`.
- `GET /api/tasks/export?format=markdown` uses a code fence longer than any backtick run in the
  prompt (at least four), and writes each option on one list line.
- The tool description says that raw HTML shows as text, except `<br>`. Image lookup in long prompts
  runs in linear time, so a prompt near 1,000,000 characters no longer keeps a worker busy.
- The footer tooltip, `/api/health` and `/api/system/health` report the version of this project from
  the installed metadata, not from another tree's `pyproject.toml`.
- The API docs describe what each client does on the `task_changed` event and mark
  `log_level_changed` and `oversize_drop` as server-only events of `GET /api/events`.

#### Configuration

- The settings countdown field shows the value that the server keeps: `0` or less switches the
  countdown off, and other values stay within 10-3600 s, in the Web UI, the panel and the API.
- `mdns.enabled` means the same to the mDNS publisher and to the push links, and both read words
  such as `"true"` and `"off"`. Before, `enabled = "false"` still announced `ai.local`.
- A save no longer overwrites an edit that you or another process made to the config file; a changed
  file is loaded instead. A process that changed nothing no longer writes the config at exit.
- A JSON config file keeps its `network_security` section when the program saves it; before, every
  save removed it and remote access stopped working.
- While `config.toml` cannot be parsed, the routes that save settings answer `"persisted": false`,
  and the page and the panel say that the change is applied but not written.
- A new key that the Web UI saves goes after the last key of its section, so new Bark keys no longer
  appear under `# Web UI Settings`.
- The `rm -rf` command that the macOS legacy-config warning suggests is safe to paste: the path goes
  through `shlex.quote`, so spaces or apostrophes stay in one argument.
- `scripts/manual_test.py --timeout` sets `backend_max_wait` (10-7200, default 600), and its help
  and printed configuration match the loader.
- A save of one setting, and `POST /api/system/rotate-api-token`, no longer rewrite the keys that did
  not change. Before, `allowed_networks` lost its line breaks and the comments between its items,
  and a string in single quotes got double quotes, so the first token made a messy diff.

#### Notifications

- A retry of a failed notification logs only the channels that are retried. A failed Bark push is
  retried on its own, and `retry_count` covers Bark and the system notification.
- The test notification button and `Ctrl/Cmd+Shift+N` show a success toast only when a desktop
  notification shows or, with that channel off, the sound plays; otherwise they show an error.
- The link in a notification names the host that the Web UI publishes. With `mdns.hostname = "ai"`
  it is `http://ai.local:<port>`, as the Web UI publishes `ai.local`; before, it was `http://ai:<port>`,
  which a phone does not resolve. An empty `mdns.hostname` gives `ai.local`.

#### Network and security

- `external_base_url = "http://0.0.0.0:8080"` (or with `[::]`) is no longer taken for an address
  that a phone can open: the status route warns, and Bark leaves the click link out.
- Build info reports `unknown` for an install that is not a git checkout of this project, and no
  longer runs `git` in a parent repository.
- A Web UI on `0.0.0.0` or `::` now lets in a browser that opens it by an IP address of the
  computer (`http://192.168.1.5:8080`), the sign-in included. It answered `400` before, so only
  `ai.local` and `localhost` worked, and a network that blocks mDNS left no way in. The Web UI reads
  the addresses of the network cards for each request, so a Wi-Fi switch needs no restart. A Web UI
  on one address is unchanged, and a domain name that is not trusted is still refused.
- `0:0:0:0:0:0:0:0` and `::0` in `trusted_hosts` no longer become a trusted name, like `::`.
- The Web UI no longer publishes `ai.local` with the address of a tunnel (`198.18.0.1` of Surge,
  Clash or a VPN), of a container or VM bridge (`bridge100`, `docker0`) or of a macOS system card
  (`awdl0`, `llw0`). A phone could not open those addresses. It publishes the address of the card
  that the default route uses. With no such address (no network, or only a VPN) it publishes
  nothing, withdraws the old record, logs one INFO line, and tries again when the network changes.
- A browser that tries `https://` on the Web UI port no longer writes three to eight ERROR lines of
  unreadable bytes (`Bad request version ('\x16\x03...')`) each time you open the page. The Web UI
  closes that connection and writes at most one INFO line in ten minutes. Other bad requests still
  get the usual `400` and the usual log line.
- The sign-in cookie gets the `Secure` flag when a reverse proxy on this computer ends TLS and sends
  `X-Forwarded-Proto: https` (the entry that `trusted_proxy_hops` counts from the right). Before,
  only a Web UI that served HTTPS itself set it, so a browser would also send the cookie over plain
  `http://` to the same host name. A header from any other address is not believed.

#### Docs

- `README.md` and the extension's `README.md` and `CHANGELOG.md` use absolute GitHub addresses, so
  the PyPI and Open VSX pages keep their links and images.
- The `interactive_feedback` tool description says what the countdown returns: typed text, images
  and changed ticks are the answer, and otherwise the resubmit prompt says to call the tool again.
- The troubleshooting guide names the controls as the page shows them (**Test notification**,
  **Mute**, **Volume**) and lists the editors that **Open the config file in an editor** tries.
- The troubleshooting guide has a new section 22: why a long message shows as plain text on the
  page or in the VS Code panel, and which log line names the reason.
- The extension README lists every `contributes.configuration` key, says where each notification
  channel is set, and tells users to allow banners for the bundled notifier app.
- The configuration reference says how an empty `external_base_url` resolves, and that a loopback or
  wildcard result drops the Bark click link.
- The docs describe the typing hold as it works: while you type and 15 s or less remain, the
  countdown adds 60 s (up to 30 times per question) and holds at zero.
- `docs/mcp_tools.md` (and its Chinese copy) documents `aiia://server/info` with its blocks and
  names the routes that the MCP server calls.
- The OpenAPI texts list what routes read and return, such as eight body keys of
  `POST /api/update-notification-config`.
- `SECURITY.md` names the current supported release line, `CONTRIBUTING.md` names the Node major
  that CI uses, and the templates and i18n pages list `zh-TW`.
- `scripts/README.md` lists every script, `make help` and the workflow pages match the Makefile, and
  `SUPPORT.md` promises a 72-hour security response, like `SECURITY.md`.
- The bug report form asks for `ai-intervention-agent --version` or
  `uvx ai-intervention-agent --version` instead of `pip show`, and lists `uvx` first.
- The deployment guide and troubleshooting section 24 say that a client outside `allowed_networks`
  (default: this computer and the private ranges; a VPN such as Tailscale needs its range added) or
  on `blocked_ips` gets `403` before the token wall can answer `401`. The deployment guide says
  which routes take the API token behind a proxy that hides the visitor, and when a proxy's
  `X-Forwarded-Proto: https` makes the cookie `Secure`.
- The quote of the `port_in_use` message in troubleshooting section 1 ends with its full stop, as
  in the log.

#### Build, release and tests

- The pre-commit check that limits edits outside `[Unreleased]` counts a removed list item as a
  change, so a rewrite of `[Unreleased]` no longer counts as an edit of a released section.
- `scripts/ci_gate.py --ci` and the release paths run `uv` with `--frozen`, so a PyPI mirror no
  longer rewrites `uv.lock`; the hook `check-uv-lock-is-public` blocks a lock that a mirror rewrote.
- `scripts/check_tag_push_safety.py` says that GitHub skips workflows only when over three tags are
  unpushed. `pyproject.toml` adds the classifier `Natural Language :: Chinese (Traditional)`.
- A full test run no longer fails when a client drops its connection, and it passes from a clone
  under `/tmp`. The VS Code host test runner hides known Linux noise and prints a short summary.
- `scripts/manual_test.py` ends on Ctrl-C and SIGTERM while a question waits; before, the process
  stayed alive. `smoke_test_r50.py --help` and `silent_failure_audit.py --help` print their usage.
- Tests and scripts follow the focus timing of the extension host and the output of TypeScript 7 and
  npm 12.

### Security

- A Web UI on `0.0.0.0` no longer gives the task text, the settings and the Bark device key to every
  device on the network. A client that sends ten wrong tokens within 60 seconds waits until the
  window ends (`429` with `Retry-After`). A new token ends every sign-in, also an open event stream.
- `GET /api/system/health` stays open to monitors, but a visitor that is not on this computer and
  shows no API token gets `null` for `config_file_path`, `web_ui_env_overrides` and `build`. Before
  this, any device that reached the port read the path of `config.toml` (with the user name in it),
  the `web_ui` environment overrides and the git commit of the build.
- `uv.lock` moves `joserfc` from 1.6.8 to 1.8.0 (GHSA-jpxq-7h8p-2q76, GHSA-9pg5-8c7x-5hfx). The
  server uses stdio without authentication, so the risk was in the locked dev and CI environment.
- The root `overrides` hold `glob` at `^14.0.4` and `minimatch` at `^11.0.5` (GHSA-3g3m-2fjr-6pw4,
  GHSA-g3hv-75wg-m249). Both sit in the VS Code dev toolchain only, not in the wheel or the VSIX.
- `uv.lock` moves `dnspython` (GHSA-vvf4-9x63-8xvv) and `opentelemetry-api` (GHSA-mf5v-w3w3-f6cg) to
  patched versions, so `scripts/dependency_audit.py` passes again.
- `uv.lock` moves `mistune` from 3.3.3 to 3.4.0 (GHSA-ww7q-mxrj-5ffg, GHSA-phmp-hrw4-r36r: crafted
  Markdown costs quadratic CPU time). Only `flasgger` uses it, for the text of the Swagger page; the
  server renders no Markdown of users with it. The dependency audit passes again.
- Text after `<code>` and similar raw HTML tags is escaped in the Markdown rendering of the page and
  the panel.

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
