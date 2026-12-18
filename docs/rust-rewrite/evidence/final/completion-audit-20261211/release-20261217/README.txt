Release 2.0.0: acceptance evidence of 2026-12-17
================================================

What this folder shows: the checks that were run on the 2.0.0 candidate of the Rust rewrite, the commit that carries the tag
v2.0.0 (8fbf5c8b), the three dry runs of the release workflow, the test of the binary of a wheel, the Dependabot work, the
release itself, and the seven Dependabot pull requests that came after it (tested as one candidate, e350cc0d). Plain text,
one file for each topic. The format follows `../port-20261215/`. The order of events and the reason for each commit are in
tag-commit.txt.

Files
  make-ci.txt         `make ci` on a clean detached worktree at e3b4888b ("chore(release): 2.0.0"). Exit 0.
  gates.txt           The remaining gates on the same worktree: pre-commit, e2e, MCP slow, vscode-check, vscode lint,
                      real-notifier run, actionlint, dependency-audit. Every step has its exit code.
  make-ci-8fbf5c8b.txt, gates-8fbf5c8b.txt
                      The same two, run again on 8fbf5c8b, the commit that is tagged. Exit 0 for every step.
  vscode-connect.txt  The connection checks of the VS Code extension (116 checks: 44 host, 32 page, 40 cors) and the three
                      findings that they gave. The files vscode-connect-page-repeats.txt, vscode-connect-3runs-e1d74d3f.txt,
                      vscode-connect-3runs-after-fix.txt and vscode-connect-3runs-8fbf5c8b.txt hold the repeated runs.
  delay-experiment.txt, double-load.cjs, double-load.out
                      The experiment that shows the line "form left untouched" depends on the order of two answers, and the
                      page that loads one script twice (before and after the fix) on Chromium and WebKit.
  dry-run.txt         The three manual runs of release.yml (runs 1 and 2 on the branch release/2.0.0-rc1, run 3 on 8fbf5c8b),
                      the macOS capacity cancel, and what differs between the gated commits and the tag.
  browser-s9.txt      Isolated `s9_settings` rerun after the oracle version record (2b6fc5ad), chromium and webkit.
  browser-run-all.txt The whole browser suite, chromium and webkit, 34 script-engine rows, on 6272db1e. It served the page of
                      the local build.
  wheel-tests.txt     The binary inside a wheel that CI built, run with the page that CI builds (the page that users get):
                      contract, MCP slow, the page step of the connection checks, the browser suite. Side by side with the
                      local run. wheel-tests.sh.txt and wheel-tests-more.sh.txt are the scripts that ran.
  secret-scan.txt     The tracked tree and the five wheels and the VSIX of run 3, searched for secret-looking values of the
                      author's real config files. secret-scan.py.txt is the script. It prints no value.
  release-profile.txt `cargo test --release` of the nine targets that start the real binary, at 62e6361a.
  claims.txt          Nine statements of the 2.0.0 changelog run against the built program in an isolated home.
  mtime-experiment-output.txt, mtime-experiment2-output.txt, mtime-experiment.sh.txt, mtime-experiment2.sh.txt
                      Two experiments on rebuilds of the debug binary. Their first reading (the file times of the embedded
                      files change the debug binary) is withdrawn: binary-compare.txt has the bytes.
  binary-compare.txt  Where two builds of the same sources differ, byte by byte: the release binaries of two CI runs (the checkout
                      times of the embedded files, the build identifier, the code signature) and two debug rebuilds (a token in
                      the names of the object files in the debug map). binary-compare.py.txt is the script; it prints no byte.
  tag-commit.txt      The commit that carries the tag, how the candidate moved, and the page that ships.
  dependabot.txt      The 14 pull requests and the 36 alerts of the start: state before the push, what was done to each,
                      state after. Part 2 (dependabot-part2.sh.txt is its script) shows the state after the first push and the
                      seven pull requests that came after it. alerts-77-112.tsv lists the 36 alerts. code-scanning-open.tsv
                      lists the open code-scanning alerts (a separate list from Dependabot's).
  code-scanning.txt   The 139 open code-scanning alerts sorted by tool, by file, by creation day and by whether the line is test
                      code. Nothing was dismissed. code-scanning-analysis.py.txt is the script.
  release.txt         The push of the tag, the Release run and the checks of PyPI, GitHub Release, Open VSX and uvx.
  release-after.txt   The seven Dependabot pull requests that came after the first push (#150 to #156), one by one.
  published-wheel-tests.txt, uvx-mcp-smoke.txt, uvx-mcp-smoke.py.txt
                      The wheel that PyPI serves for macOS arm64, run through the quick chain (contract, MCP slow, page step of the
                      connection checks), and the MCP handshake with `uvx ai-intervention-agent@2.0.0` on stdio (initialize,
                      tools/list, exit). release.txt, section 7, reads them.
  strip-diff-run1.txt, strip-diff-run2.txt, strip-diff.rs.txt, strip-diff-make_corpus.py.txt, strip-diff-compare.py.txt,
  strip-diff-run.sh.txt, dep155-tests.txt, dep155-tests.sh.txt
                      Pull request #155 (fancy-regex 0.14 -> 0.21): the output of strip_markdown with the two versions on the same
                      343,084 and 343,076 inputs (no difference), and the tests, clippy and fmt of the migration.
  make-ci-e350cc0d.txt, gates-e350cc0d.txt, final-chain.txt, final-chain.sh.txt, pytest-skips-e350cc0d.txt, skip-reasons-full.sh.txt
                      The local gates on the Dependabot candidate e350cc0d in the format of make-ci-8fbf5c8b.txt and gates-8fbf5c8b.txt,
                      the script that ran them, and the pytest run that explains the skipped tests of `make ci` there.
  platform-compat.txt, platform-compat.py.txt
                      What the binary inside each of the five published wheels asks of its system (minimum macOS, glibc symbol versions, PE versions)
                      against the tag of the wheel: none asks for more.
  real-config-smoke.txt, real-config-smoke.py.txt, real-config-compare.py.txt
                      The published binary and the binary of the candidate run with a copy of the author's real config.toml (66 keys, written by
                      1.9.x and later): --version, --print-config, an MCP handshake, and the file compared before and after; and the output of
                      --print-config compared with the one of the Python program 1.9.2 (the oracle): equal. No value is printed.
  page-graph.txt     What is in the page and what changed in its graph between 8fbf5c8b and e350cc0d (comrak, getrandom, indexmap), and the
                      strings of the shipped wasm module (it holds no Markdown parser: the page brings marked).
  actions-pins-e350cc0d.txt, actions-pins.py.txt
                      Every pinned action of the workflows against the commit of the tag that its comment names (16 of 17 equal on
                      e350cc0d; the one that is not is a pin from April with a comment for a tag that does not exist, and it is
                      set right after the merge; the second run in the file is on that tree).
  scorecard-warnings.txt
                      The five warning lines of the Scorecard workflow on main (run 50151992315), and where they come from.
  dry-run-4-logs-scan.txt, scan-run-logs.py.txt
                      The logs of dry run 50173120254 (the candidate) read for lines that look like a warning or an error.
  wheel-tests-e350cc0d.txt, wheel-tests-e350cc0d.sh.txt, wheel-tests-more-e350cc0d.sh.txt, wheel-evidence-e350cc0d.py.txt
                      The chain of wheel-tests.txt on the wheel and the page that dry run 50173120254 built for the candidate,
                      next to the rows of the 2.0.0 wheel; the two scripts that ran it (copies of wheel-tests.sh.txt and
                      wheel-tests-more.sh.txt with another port and other work folders) and the script that wrote the table.
  harness-freshness-check.sh.txt
                      The three cases of the stale-build check of tools/vscode-connect/run.sh (a wheel binary, a stale build, a
                      fresh build); its output is the last section of wheel-tests-e350cc0d.txt.
  vsix-connect.txt, vsix-connect.sh.txt
                      The connection checks of the VS Code extension on the files that users install: the VSIX of the GitHub Release (its
                      own dist/extension.js, dist/webview.js and webview-ui.js) and the binary inside the macOS arm64 wheel that PyPI serves,
                      against the Python program 1.9.2: 116 checks, DIFF 0, known 4, as in the three runs on the checkout.
  mdns-real-e350cc0d.txt, mdns-real.sh.txt
                      The real-socket tests of the mDNS publisher (tests/mdns_real.rs) with mdns-sd 0.23 and if-addrs 0.16, run with --nocapture so
                      that a test that skipped (no multicast on this computer) would show its `skipped:` line: 4 passed, none skipped.
  skip-check-e350cc0d.txt, skip-check.sh.txt
                      The 18 skipped tests of `make ci` in a worktree that has no node_modules yet, named one by one with the reason that pytest
                      gives: 15 need node_modules, 1 needs the oracle, 2 never run in this tree. The two earlier tries of the check are named there.
                      (skip-reasons-full.sh.txt, named above, is the pytest command that it calls.)
  real-config-web.txt, real-config-web.py.txt
                      The Web UI of the Rust program and of the Python program 1.9.2 on the same copy of the author's real config.toml, loopback only:
                      twelve GET routes that depend on the config, answers compared. No value is printed.
  gh-after-push.sh.txt
                      What GitHub shows after the push of main (the seven pull requests, the open alerts, the runs on the pushed commit); its output
                      is in dependabot.txt, part 3.
  ci-pins-followup.txt, rustup-pin-check.txt, rustup-pin-check.sh.txt, rustup-pin-block.sh.txt
                      The rustup installer of the Linux wheel build is pinned by version and sha256 and the smoke test makes its virtual
                      environment with symlinks: why, what changed, the block tried on this Mac (hash ok, hash wrong, other CPU, the name
                      rustup-init), and the two dry runs on a branch (the first one failed in both Linux legs, the second is green).
  run3-logs-scan.txt, main-runs-logs-scan.txt, regroup-run-logs.py.txt
                      The logs of the manual run of release.yml on aaba6698 (run 50192197636, 13 jobs) and of the six push-triggered runs on
                      that commit, read for lines that look like a warning or an error with scan-run-logs.py.txt. The log archives of these
                      runs have no per-step files, so regroup-run-logs.py.txt first writes them in the layout that the scanner reads.
                      The first read of run3 (which found no line to read) is named in the header of run3-logs-scan.txt and not kept.
  gh-after-push-reading2.txt, code-scanning-open-after-push.tsv
                      The second reading of what GitHub shows after the push of aaba6698 (the seven pull requests, the open alerts, the
                      runs; dependabot.txt, part 3 has it in the text) and the list of the 138 open code-scanning alerts at that time.
  tracing-157.txt, dependency-audit-tracing-157.txt, make-ci-tracing-157.txt, tracing-bump.sh.txt, tracing-bump-2.sh.txt
                      Dependabot pull request #157 (tracing 0.1.45, tracing-subscriber 0.3.24): what the update is, the lock file that was
                      tested (aaba6698 plus Cargo.lock), the local checks (make ci, e2e, MCP slow, cargo audit), the dependency audit with
                      the yanked-crates check that failed twice on this Mac and passed with patient numbers (every output and the two small
                      scripts are in dependency-audit-tracing-157.txt), the two scripts that ran the chain, and what GitHub did after the
                      push of 0828fb50. The log of make ci is filtered as "How the logs were filtered" says.
  gh-after-push-157.sh.txt, gh-after-push-157.txt, runs-logs-scan-0828fb50.txt
                      The script that reads GitHub after the push of 0828fb50 and its output (pull request #157, open pull requests, open
                      Dependabot alerts, open code-scanning alerts by tool, the branches of the remote, the runs on the commit; at the end
                      the published 2.0.0 read again with the script of release.txt), and the logs of the runs on that commit (the four
                      push runs and the dry run 50211205895 of the release workflow) read for lines that look like a warning or an error.
                      dependabot.txt, part 4 reads them.
  dependency-audit-tip-ec446945.txt, dep-audit-tip.sh.txt, mirror-probe.py.txt
                      A third run of `make dependency-audit`, unchanged, on the pushed tip ec446945 at 2026-12-18T03:15Z: exit 0, 459
                      packages, 0 yanked, 2 min 53 s (the two runs on the candidate of #157 failed in the yanked step; see
                      dependency-audit-tracing-157.txt). The script is the one background call that ran it. At the end of the file, a
                      probe of the mirror made right after (39 reads at 1, 2, 4 and 8 workers, no error) and the script of the probe.
  uvx-smoke-final.txt The MCP handshake with the published package, made again at 2026-12-18T03:11Z with uvx-mcp-smoke.py.txt
                      (`uvx ai-intervention-agent@2.0.0` from PyPI, in an empty home folder): initialize, tools/list, exit 0 after stdin
                      closes. Its one stderr line is the intentional `WARNING` banner event=server.boot (docs/troubleshooting.md, 18).
                      As in uvx-mcp-smoke.txt, the base64 text of the four icons is replaced by `...` (the only change to the output).
  filter-log.py.txt   The filter that made make-ci*.txt and gates*.txt (see "How the logs were filtered").

Where the runs were made
  Worktree            /Users/xiadengma/Downloads/arch/aiia-accept-b6ff870a, detached. It was at e3b4888b for make-ci.txt and
                      gates.txt, then at 2b6fc5ad and 6272db1e for the browser runs, and at 8fbf5c8b for the files that carry
                      that hash in their name. The commits between change nothing under crates/ and nothing in Cargo.toml or
                      Cargo.lock. They change packages/vscode/strip-markdown.js, one dev tool in each of uv.lock and
                      package-lock.json, release.yml (the two macOS wheel names), the harnesses, six tests and the docs (see
                      dry-run.txt, last section, and tag-commit.txt).
  Binary              target/debug/ai-intervention-agent, `--version` prints "ai-intervention-agent 2.0.0". The hash of a debug
                      binary is not a property of the commit: see binary-compare.txt. The hashes of the runs are in the files.
  Environment         PATH has ~/.cargo/bin first; DYLD_LIBRARY_PATH is the lib folder of the 1.100.1 toolchain; CARGO_TARGET_DIR is
                      unset (the cargo fork warns when it is set); UV_FROZEN=1. From 2026-12-18 09:38 local time (Homebrew moved rustup to
                      1.29.4) the links of ~/.cargo/bin to rustup are dangling, and the two scripts that ran cargo that day
                      (tracing-bump.sh.txt, tracing-bump-2.sh.txt) put /opt/homebrew/opt/rustup/libexec/bin after ~/.cargo/bin in PATH;
                      the home folder was not changed (tracing-157.txt, section 5).
  Browser suite       AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle-final (a worktree of the tag python-oracle-final, version 1.9.2),
                      AIIA_ORACLE_PYTHON=<main checkout>/.venv/bin/python, AIIA_RUST_BINARY=<worktree>/target/debug/ai-intervention-agent,
                      Playwright 1.64.0 in /private/tmp/aiia-pw.

How the logs were filtered
  make-ci*.txt and gates*.txt drop the lines "test NAME ... ok", pytest progress lines, "Running tests/..." lines and the mocha
  lines "✔ NAME". The last line of each file says how many were dropped. The pre-commit hook then trimmed trailing spaces
  (four lines in all). Nothing else was changed. The same hook trimmed trailing spaces in six lines of four other files
  (wheel-tests-e350cc0d.txt 1, mdns-real-e350cc0d.txt 1, actions-pins-e350cc0d.txt 1, dep155-tests.txt 3); they are otherwise as the
  scripts and the tools wrote them.

What changed in the harness during this work, and why
  The oracle reads its number from the installed package and, without one, from its own pyproject.toml (1.9.2). The Rust
  program says what its Cargo.toml says (2.0.0). Both pages show the number in the settings dialog, so the first browser run
  after the bump failed `s9_settings` chromium 327/346: the text of the dialog and the screenshots of it. `startOracle` of
  tools/ui-dev/lib.mjs now puts a package record on the PYTHONPATH of the oracle (a *.dist-info folder in a work directory)
  that says the oracle is the version that `<binary> --version` prints. The code of the oracle is not touched. The same record
  is used by tools/vscode-connect/lib.mjs. tests/test_browser_oracle_says_the_version_of_the_program_under_test.py locks it.
  The connection checks built the extension without strip-markdown.js (8956c76e) and counted a line that depends on the order
  of two answers (8fbf5c8b). The evidence check ignores a file that a run of the program made (e00f5249). See ../CHECK-LEDGER.md,
  rows 16ch and 16ci.

Third-party notices in the logs (none of them comes from a file of this repository)
  - `npm warn deprecated @secretlint/secretlint-rule-preset-recommend@10.2.2` in the VSIX packaging step of the CI run: see
    dry-run.txt.
  - `(node:N) [DEP0005] DeprecationWarning: Buffer() is deprecated`, once in each of the 8 jobs that run the action
    download-artifact (cargo test, contract, the five wheel legs, Build), right after the line "Starting download of
    artifact". It comes from the code that the action bundles.
  - `WARNING: Running pip as the 'root' user ...` in the two Linux wheel legs, inside the manylinux build container: in every run up to the
    Release run 50169855853 and in dry run 50173120254. The commit that pins rustup adds `--root-user-action=ignore`, and the two Linux legs of
    dry run 50188364662 do not print it (ci-pins-followup.txt).
  - `Warning: 'no file associated with this alert' is not a valid URI in 'instance.runs[N].results[M]....uri'`, five lines in the
    Scorecard workflow on main (run 50151992315, scorecard-warnings.txt). They are printed by github/codeql-action/upload-sarif
    while it validates the file that ossf/scorecard-action wrote; the upload then succeeds.
  The actions and the build image are pinned by SHA.
  The local logs (make-ci*.txt, gates*.txt, the browser logs) have no warning line and no error line. The one line of that kind
  in all the test logs is a false positive of the connection harness in the wheel test; wheel-tests.txt, last section, has it
  and the change that removes it.
