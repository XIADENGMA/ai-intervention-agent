# `scripts/`: automation entry points

One-line index for every script in this directory. Most run from the `tools` job of
[`.github/workflows/test.yml`](../.github/workflows/test.yml), which `make ci` repeats locally,
or from another workflow in `.github/workflows/`.

> 多数脚本的说明（docstring 和 `--help`）是中文，也有几个是英文；本 README 只用英文列出入口。

The product is Rust. The Rust checks are `cargo` and `cargo xtask` (see the `fmt`, `clippy`,
`test`, `contract` and `ui` jobs); nothing in this directory runs them. What stays here is the
small Python and Node tool set around the product: locale and i18n gates, generated files,
version bump, release notes, packaging of the VS Code extension.

## Makefile shortcuts

| Target | Equivalent |
| --- | --- |
| `make install` | `uv sync --frozen --all-groups` |
| `make lock` | `env -u UV_FROZEN uv lock --default-index https://pypi.org/simple` (the only recipe that locks) |
| `make lint` | `cargo fmt --all` + `cargo clippy --workspace --all-targets -- -D warnings` + `uv run --frozen ruff format .` + `uv run --frozen ruff check .` + `uv run --frozen ty check .` |
| `make test` | `cargo test --workspace --no-fail-fast` + `uv run --frozen pytest -q` (no i18n / minify gates) |
| `make ci` | the six jobs of test.yml in the order of the recipe: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` + `cargo clippy --workspace --exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown --lib -- -D warnings` + `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items` + `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown --no-deps --document-private-items` + `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`, `cargo xtask build-ui` + `cargo xtask size-gate` + `cargo xtask lottie-scan`, `cargo test --workspace --no-fail-fast`, `cargo xtask contract verify` + `cargo xtask contract mcp-verify`, then the Python and Node tools commands (see CI jobs) |
| `make vscode-check` | `npm run vscode:check` |
| `make dependency-audit` | `uv run --frozen python scripts/dependency_audit.py --gate local` + `cargo audit --no-yanked` + `uv run --frozen python scripts/yanked_crates.py` (install cargo-audit first, as the Makefile says) |
| `make pre-commit` | `uv run --frozen pre-commit run --all-files` |
| `make clean` | `cargo clean` and remove `dist/`, coverage files, `.vsix`, ruff cache, etc. |
| `make help` | print targets (default `make`) |

CI runs the commands of each job itself; the Makefile is for local use and runs the same ones.
`make ci` writes no file. It needs the `wasm32` target, a `wasm-bindgen` CLI of the version in
`Cargo.lock` and `wasm-opt` for the `ui` job. The clippy command and the `cargo doc` command with
`--target wasm32-unknown-unknown` check the page crates, whose code the host build does not read.
Both exclude `ai-intervention-agent`, `aiia-contract` and `xtask`, which do not build for wasm32.
A new crate that builds only on the host makes them fail, and the fix is one more `--exclude`.
Both `cargo doc` commands deny warnings and include private items. The last clippy command lints
for Windows. It needs the `x86_64-pc-windows-gnu` target and a mingw-w64 C compiler on the `PATH`.
No recipe but `make lock` writes `uv.lock`: each other `uv` command has `--frozen`, and the
Makefile sets `UV_FROZEN=1` for the `uv` calls that the scripts make. After a dependency
change, run `make lock` first, then `make install`. A plain `uv lock` under a PyPI mirror in
the uv config rewrites every URL of the lock; `make lock` names the public index. The
pre-commit hooks have `--frozen` too.

## CI jobs

The `tools` job of `test.yml` and the last part of `make ci` run these commands, in this order,
after `uv sync`, `ruff` and `ty`: `check_i18n_locale_parity.py`, `check_locales.py`,
`check_i18n_html_coverage.py`, `check_i18n_js_no_cjk.py`, `check_i18n_ts_no_cjk.py`,
`check_i18n_rs_no_cjk.py`, `check_i18n_duplicate_values.py`, `check_i18n_locale_shape.py`,
`check_i18n_orphan_keys.py`, `check_i18n_param_signatures.py`,
`check_brand_color_consistency.py`, then the freshness checks `gen_pseudo_locale.py`,
`gen_i18n_types.py`, `optimize_lottie.py`, `sync_vscode_strip_markdown.py`,
`minify_assets.py`, `precompress_static.py` and `generate_pwa_icons.py` (each with
`--check`), `bump_version.py --check`,
`dependency_audit.py --gate pr`, `red_team_i18n_runtime.mjs`,
`strip_ai_coauthors.py --scan HEAD` (the whole history, after the job has fetched it), and `pytest`.
The other workflows call `release_notes.py`, `package_vscode_vsix.mjs`,
`run_vscode_host_tests.mjs` and `bump_version.py`.

## i18n static gates (run by the `tools` job)

- [`check_i18n_locale_parity.py`](check_i18n_locale_parity.py): keys, value
  types, and `{{placeholder}}` placeholders must match across `en` / `zh-CN` /
  `zh-TW` in both locale dirs. The pseudo locale is checked by
  `gen_pseudo_locale.py --check`.
- [`check_i18n_locale_shape.py`](check_i18n_locale_shape.py): locale JSON is a
  tree of objects with string leaves only.
- [`check_i18n_html_coverage.py`](check_i18n_html_coverage.py): no hardcoded
  CJK in `templates/web_ui.html`. The offline and 404 pages hold their own
  text and are not scanned.
- [`check_i18n_js_no_cjk.py`](check_i18n_js_no_cjk.py): no CJK in string
  literals of the `.js` files under `static/js/` and `packages/vscode/`
  (`--scope all`, subfolders included, build output and tests skipped).
- [`check_i18n_ts_no_cjk.py`](check_i18n_ts_no_cjk.py): no CJK in string
  literals of the `.ts` files under `packages/vscode/` (subfolders included,
  build output and tests skipped).
- [`check_i18n_rs_no_cjk.py`](check_i18n_rs_no_cjk.py): no CJK in string and char
  literals of the Rust page crates `crates/aiia-ui*/src`. Comments, test code, char range
  ends (`'\u{3400}'..='\u{9fff}'`), a line with `// aiia:i18n-allow-cjk` and the one literal of
  the table `KNOWN_LITERALS` are allowed. Exit 2 if no page crate is found.
- [`js_source_scan.py`](js_source_scan.py): lexer for the JS and TS CJK scanners (module,
  not a gate): decodes escapes so regex and comments do not confuse the scan.
- [`rs_source_scan.py`](rs_source_scan.py): lexer for the three Rust i18n gates (module,
  not a gate): string, char and raw literals, comments, lifetimes, and test code
  (`#[cfg(test)]`, `#[test]`, test files).
- [`check_i18n_param_signatures.py`](check_i18n_param_signatures.py): `t('key',
  { params })` in the static JS and the i18n calls of the Rust sources
  (`translate.t("key", Some(&args))`, `status("key", level, &[...])`, `Issue::with`) match
  the locale placeholders (`--strict` in CI). A call whose parameters the source does not
  show is skipped.
- [`check_i18n_orphan_keys.py`](check_i18n_orphan_keys.py) _(warn)_: locale
  keys with no use: no `data-i18n` attribute, no `t()` call in the static JS and the
  extension, and no Rust string literal that equals the key.
- [`check_i18n_duplicate_values.py`](check_i18n_duplicate_values.py) _(warn)_:
  same value under multiple keys.
- [`check_locales.py`](check_locales.py): `package.nls.json` / `zh-cn` / `zh-tw`
  manifest strings, shared `aiia.*` keys between Web UI and extension locales,
  and `en` vs `zh-CN` key sets in both locale folders; exit 2 if a file is missing.

## Visual / brand guardrails

- [`check_brand_color_consistency.py`](check_brand_color_consistency.py):
  fails on iOS-system-blue `rgba(0, 122, 255, …)` or hex
  `#007aff` / `#0a84ff` / `#0056cc` / `#0045a0` in the CSS under
  `src/ai_intervention_agent/static/css/` (the extension's CSS is not scanned; use brand
  palette `#a855f7` / `#d97757` or variables). The `rgba` baseline and the hex
  baseline are both `0`. Pre-commit and the `tools` job both run it.
- [`check_css_quote_consistency.py`](check_css_quote_consistency.py): no bare
  single-quoted strings in `main.css` or `tri-state-panel.css` (baseline `0`;
  `url(...)` and comments skipped). `prism.css` is vendored and excluded from
  the scan target list but named as out of scope. Pre-commit on those CSS files;
  CI via tests that scan the same paths.

## Generators

- [`gen_pseudo_locale.py`](gen_pseudo_locale.py): build `_pseudo/pseudo.json`
  from `en.json`: letters become accented ones, a `·` follows every 2nd
  non-space character (about 43% longer), and `[!! ` / ` !!]` wrap each value.
  `--check` in CI.
- [`gen_i18n_types.py`](gen_i18n_types.py): emit `packages/vscode/i18n-keys.d.ts`
  from `en.json`. `--check` in CI.
- [`gen_zhtw_from_zhcn.py`](gen_zhtw_from_zhcn.py): merge missing `zh-TW` from
  `zh-CN` (`--variant web|vscode|nls|l10n`, `--all`, `--check`, `--force`).
- [`generate_pwa_icons.py`](generate_pwa_icons.py): favicon / PWA / apple-touch
  sizes from `src/ai_intervention_agent/icons/*.svg`; `--check` in CI and in pre-commit.

## Asset / packaging pipeline

- [`minify_assets.py`](minify_assets.py): minify `static/js` and `static/css`;
  `--check` verifies `.min` siblings.
- [`optimize_lottie.py`](optimize_lottie.py): the lossless size optimizer for five of the
  six no-task animations (`confetti`, `fireworks`, `shapes`, `windows`, `checkmark`; not
  `sprout.json`). It strips editor metadata, merges identical back-to-back frames and
  snaps float noise (at most 5e-10), and refuses a file with expressions.
  `SOURCE DEST [DEST ...]` writes the same bytes to the Web UI and VS Code copies;
  `--check` verifies that the shipped files are its fixed point (pre-commit runs it).
  Run `precompress_static.py` after writing.
- [`sync_vscode_strip_markdown.py`](sync_vscode_strip_markdown.py): rebuilds
  `packages/vscode/strip-markdown.js` from
  `crates/aiia-ui/src/notifications/strip_markdown.inc.js` (R1127). `--check` in CI
  and pre-commit; `--write` after editing the oracle.
- [`precompress_static.py`](precompress_static.py): `.gz` / `.br` siblings for
  static assets so the server can serve precompressed bundles.
- [`package_vscode_vsix.mjs`](package_vscode_vsix.mjs): build `.vsix` via `vsce`.
- [`run_vscode_host_tests.mjs`](run_vscode_host_tests.mjs): `vscode-test` with
  known VS Code noise filtered from the log (marketplace and chat lookups, a
  launch flag, the file watcher at shutdown, the D-Bus and GPU errors of a
  headless Linux machine); exit code unchanged.
- [`bump_version.py`](bump_version.py): sync version in `Cargo.toml` (the workspace
  version), `Cargo.lock` (the workspace crates only), `pyproject.toml`,
  `uv.lock`, `package.json`, `package-lock.json`, `packages/vscode/package.json`,
  `.github/ISSUE_TEMPLATE/bug_report.yml`, `CITATION.cff`; `--check`, `--dry-run`. It fails
  if a workspace crate sets its own version instead of taking the workspace one.
- [`check_changelog_diff_scope.py`](check_changelog_diff_scope.py): pre-commit:
  `CHANGELOG.md` edits outside `[Unreleased]` over `--threshold` (default 100);
  `--allow-massive-changelog-rewrite` logs a warning.
- [`check_changelog_inline_code_style.py`](check_changelog_inline_code_style.py):
  pre-commit: double-backtick inline code in `CHANGELOG.md`; `--fix` rewrites.
- [`check_changelog_freshness.py`](check_changelog_freshness.py): the latest git tag
  has a section; when HEAD is ahead of the tag, `[Unreleased]` has text under at
  least one `###` heading; `--strict` exits 1.
  CI runs it via `tests/test_changelog_freshness_invariant.py`, not pre-commit.
- [`release_notes.py`](release_notes.py): prints the `CHANGELOG.md` section of a tag
  (`v1.9.2`, or `Unreleased` for a preview) as the body of the GitHub Release. It joins
  wrapped lines, cuts a text over `--max-chars` (default 100000) with a link to the full file,
  and exits 1 when the section is missing or empty. `release.yml` runs it.
- [`check_tag_push_safety.py`](check_tag_push_safety.py): `make release-check`:
  at most three unpushed `v*.*.*` tags locally (GitHub may drop webhooks if more
  are pushed at once). Opt-in `--check-cve` calls
  `gh api repos/{owner}/{repo}/dependabot/alerts` and fails on open
  `critical`/`high` alerts (default severities; tune with `--cve-severity`;
  bypass `--allow-cve` with stderr warning). Without `gh` or Dependabot, passes
  with a log line. `make release-check-cve` passes `--check-cve`.
- [`strip_ai_coauthors.py`](strip_ai_coauthors.py): the `commit-msg` hook of
  `make install-hooks`. It removes the `Co-authored-by` lines of AI agents (Claude, Cursor, Codex,
  Copilot, aider and others) from a commit message and refuses a commit whose author or
  committer is an AI agent. `--scan [RANGE | --all]` lists the commits that carry such a line
  or identity (exit 1; without an argument it checks the commits no remote has, and the
  `pre-push` hook runs it so). `--amend-head` cleans the message of `HEAD` for
  `git rebase --exec`. The `tools` job of `test.yml` and `make ci` run `--scan HEAD`, the layer that
  sees what the local hooks cannot: a push with `--no-verify` and a commit made on github.com
  (Squash and merge, an applied suggestion). Stdlib only. It leaves other trailers, bots such as
  Dependabot, and people alone.
- [`dependency_audit.py`](dependency_audit.py): `npm audit --audit-level=moderate` for
  npm only. It says in its output that `cargo audit` covers the Rust dependencies
  (`make dependency-audit` then runs `cargo audit --no-yanked` and `scripts/yanked_crates.py`,
  and the `build` job of `release.yml` runs `cargo-audit audit`; the accepted
  notices are in `.cargo/audit.toml`). Documented
  exceptions (e.g. triaged `brace-expansion` GHSA IDs) live in
  `docs/security/dependency-audit.md`; accepted npm findings trigger a pack
  dry-run to prove they are not shipped. `--gate local|pr|release` labels context;
  all modes fail on unaccepted findings.

## Extension benchmark

- [`bench_vscode_webview_retain.mjs`](bench_vscode_webview_retain.mjs): summarize
  webview hide/show NDJSON when `AIIA_WEBVIEW_BENCH_OUTPUT` is set.

## Tests / QA

- [`red_team_i18n_runtime.mjs`](red_team_i18n_runtime.mjs): i18n red-team cases on
  the extension's `packages/vscode/i18n.js` with frozen time. The page's runtime is Rust and
  `cargo test` covers it.
- [`audit_todo_status.py`](audit_todo_status.py): match local `TODO.md` items to
  `CHANGELOG.md` (`--md`, `--strict`).

---

Refresh this file when you add or rename a script.
`tests/test_scripts_readme_is_the_index_r1087.py` fails if an entry is missing
or if claims about the CI jobs or the Makefile drift from the code.
