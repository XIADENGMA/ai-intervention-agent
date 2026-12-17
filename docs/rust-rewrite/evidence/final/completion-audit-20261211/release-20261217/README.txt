Release 2.0.0: acceptance evidence of 2026-12-17
================================================

What this folder shows: the checks that were run on the 2.0.0 candidate of the Rust rewrite, the two dry runs of the
release workflow, the Dependabot work, and the release itself. Plain text, one file for each topic. The format follows
`../port-20261215/`.

Files
  make-ci.txt         `make ci` on a clean detached worktree at e3b4888b ("chore(release): 2.0.0"). Exit 0.
  gates.txt           The remaining gates on the same worktree: pre-commit, e2e, MCP slow, vscode-check, vscode lint,
                      real-notifier run, actionlint, dependency-audit. Every step has its exit code.
  dry-run.txt         The two manual runs of release.yml on the branch release/2.0.0-rc1, the macOS capacity cancel,
                      and what differs between the gated commit and the tag.
  browser-s9.txt      Isolated `s9_settings` rerun after the oracle version record (2b6fc5ad), chromium and webkit.
  browser-run-all.txt The whole browser suite, chromium and webkit, 34 script-engine rows (written when the run ends).
  dependabot.txt      The 14 pull requests and the 35 alerts: state before the push, what was done to each, state after.
  release.txt         The push of main, the tag, the Release run and the checks of PyPI, GitHub Release, Open VSX and uvx.

Where the runs were made
  Worktree            /Users/xiadengma/Downloads/arch/aiia-accept-b6ff870a, detached. It was at e3b4888b for make-ci.txt and
                      gates.txt, and was moved to 2b6fc5ad and then to 6272db1e for the browser runs. The commits between
                      change no file of crates/, packages/, the lock files or the manifests (see dry-run.txt, last section).
  Binary              target/debug/ai-intervention-agent, SHA256
                      4e0b70516d84a5163b33afe22ae50f05e531793d4eef518038258286dde368d0, `--version` prints
                      "ai-intervention-agent 2.0.0". The hash is the same before and after the move of the worktree: cargo found
                      nothing to rebuild.
  Environment         PATH has ~/.cargo/bin first; DYLD_LIBRARY_PATH is the lib folder of the 1.100.1 toolchain; CARGO_TARGET_DIR is
                      unset (the cargo fork warns when it is set); UV_FROZEN=1.
  Browser suite       AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle-final (a worktree of the tag python-oracle-final, version 1.9.2),
                      AIIA_ORACLE_PYTHON=<main checkout>/.venv/bin/python, AIIA_RUST_BINARY=<worktree>/target/debug/ai-intervention-agent,
                      Playwright 1.64.0 in /private/tmp/aiia-pw.

How the logs were filtered
  make-ci.txt and gates.txt drop the lines "test NAME ... ok", pytest progress lines, "Running tests/..." lines and the mocha
  lines "✔ NAME". The last line of each file says how many were dropped. The pre-commit hook then trimmed trailing spaces
  (four lines in all). Nothing else was changed.

What changed in the harness during this work, and why
  The oracle reads its number from the installed package and, without one, from its own pyproject.toml (1.9.2). The Rust
  program says what its Cargo.toml says (2.0.0). Both pages show the number in the settings dialog, so the first browser run
  after the bump failed `s9_settings` chromium 327/346: the text of the dialog and the screenshots of it. `startOracle` of
  tools/ui-dev/lib.mjs now puts a package record on the PYTHONPATH of the oracle (a *.dist-info folder in a work directory)
  that says the oracle is the version that `<binary> --version` prints. The code of the oracle is not touched. The same record
  is used by tools/vscode-connect/lib.mjs. tests/test_browser_oracle_says_the_version_of_the_program_under_test.py locks it.

Third-party notices in the logs (none of them comes from a file of this repository)
  - `npm warn deprecated @secretlint/secretlint-rule-preset-recommend@10.2.2` in the VSIX packaging step of the CI run: see
    dry-run.txt.
  - `(node:N) [DEP0005] DeprecationWarning: Buffer() is deprecated`, once in each of the 8 jobs that run the action
    download-artifact (cargo test, contract, the five wheel legs, Build), right after the line "Starting download of
    artifact". It comes from the code that the action bundles.
  - `WARNING: Running pip as the 'root' user ...` in the two Linux wheel legs, inside the manylinux build container.
  Both actions and the build image are pinned by SHA.
  The local logs (make-ci.txt, gates.txt, the browser logs) have no warning line and no error line.
