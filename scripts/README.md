# `scripts/`: automation entry points

One-liner index for every script in this directory. Most run from
[`ci_gate.py`](ci_gate.py) or `.github/workflows/*.yml`.

> 多数脚本的说明（docstring 和 `--help`）是中文，也有几个是英文；本 README 只用英文列出入口。

## Makefile shortcuts

| Target | Equivalent |
| --- | --- |
| `make lock` | `env -u UV_FROZEN uv lock --default-index https://pypi.org/simple` (the only recipe that locks) |
| `make ci` | `uv run --frozen python scripts/ci_gate.py` |
| `make coverage` | `uv run --frozen python scripts/ci_gate.py --with-coverage` |
| `make vscode-check` | `uv run --frozen python scripts/ci_gate.py --with-vscode` |
| `make docs` | `uv run --frozen python scripts/generate_docs.py --lang en` + `--lang zh-CN` |
| `make docs-check` | `uv run --frozen python scripts/generate_docs.py --lang en --check` + `--lang zh-CN --check` |
| `make lint` | `uv run --frozen ruff format .` + `uv run --frozen ruff check .` + `uv run --frozen ty check .` |
| `make test` | `uv run --frozen pytest -q` (no i18n / minify gates) |
| `make dependency-audit` | `uv run --frozen python scripts/dependency_audit.py --gate local` |
| `make pre-commit` | `uv run --frozen pre-commit run --all-files` |
| `make clean` | remove `dist/`, coverage cache, `.vsix`, ruff cache, etc. |
| `make help` | print targets (default `make`) |

CI calls [`ci_gate.py`](ci_gate.py) directly; the Makefile is for local use.
No recipe but `make lock` writes `uv.lock`: each other `uv` command has `--frozen`, and the
Makefile sets `UV_FROZEN=1` for the `uv` calls that the scripts make. After a dependency
change, run `make lock` first, then `make install`. A plain `uv lock` under a PyPI mirror in
the uv config rewrites every URL of the lock; `make lock` names the public index. The
pre-commit hooks have `--frozen` too.

## CI gate orchestrator

- [`ci_gate.py`](ci_gate.py): `uv sync` → `ruff format` → `ruff check` → `ty` →
  i18n gates (below) plus `gen_pseudo_locale.py --check` and
  `gen_i18n_types.py --check` → `check_brand_color_consistency.py` →
  `generate_docs.py --check` (en, zh-CN) → `bump_version.py --check` →
  `minify_assets.py` → `precompress_static.py` → `pytest` (optional coverage) →
  `red_team_i18n_runtime.mjs` → optional `--with-vscode` (`npm run vscode:check`).
  Local mode formats and regenerates the minified and precompressed assets; `--ci` checks only.
  `--skip-version-check` when a workflow already ran `bump_version.py --check`.

## i18n static gates (consumed by `ci_gate.py`)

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
- [`js_source_scan.py`](js_source_scan.py): lexer for the CJK scanners (module,
  not a gate): decodes escapes so regex and comments do not confuse the scan.
- [`check_i18n_param_signatures.py`](check_i18n_param_signatures.py): `t('key',
  { params })` matches locale placeholders (`--strict` in CI).
- [`check_i18n_orphan_keys.py`](check_i18n_orphan_keys.py) _(warn)_: locale
  keys with no call site.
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
  baseline are both `0`. Pre-commit and `ci_gate.py` both run it.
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
- [`generate_docs.py`](generate_docs.py): `docs/api/` (English, signatures only) and
  `docs/api.zh-CN/` (Chinese, with the docstrings) from the Python source; `--check`
  fails on drift (exit 1).
- [`generate_pwa_icons.py`](generate_pwa_icons.py): favicon / PWA / apple-touch
  sizes from `src/ai_intervention_agent/icons/*.svg`; `--check` via pre-commit.

## Asset / packaging pipeline

- [`minify_assets.py`](minify_assets.py): minify `static/js` and `static/css`;
  `--check` verifies `.min` siblings.
- [`precompress_static.py`](precompress_static.py): `.gz` / `.br` siblings for
  static assets so Flask can serve precompressed bundles.
- [`package_vscode_vsix.mjs`](package_vscode_vsix.mjs): build `.vsix` via `vsce`.
- [`run_vscode_host_tests.mjs`](run_vscode_host_tests.mjs): `vscode-test` with
  known VS Code noise filtered from the log (marketplace and chat lookups, a
  launch flag, the file watcher at shutdown, the D-Bus and GPU errors of a
  headless Linux machine); exit code unchanged.
- [`bump_version.py`](bump_version.py): sync version in `pyproject.toml`,
  `uv.lock`, `package.json`, `package-lock.json`, `packages/vscode/package.json`,
  `.github/ISSUE_TEMPLATE/bug_report.yml`, `CITATION.cff`; `--check`, `--dry-run`.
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
- [`dependency_audit.py`](dependency_audit.py): `uv export` + `pip-audit` for the
  locked Python set and `uv pip compile --resolution lowest-direct` + `pip-audit`
  for the declared floors; `npm audit --audit-level=moderate` for npm. Documented
  exceptions (e.g. triaged `brace-expansion` GHSA IDs) live in
  `docs/security/dependency-audit.md`; accepted npm findings trigger a pack
  dry-run to prove they are not shipped. `--gate local|pr|release` labels context;
  all modes fail on unaccepted findings.

## Performance

- [`perf_e2e_bench.py`](perf_e2e_bench.py): Web UI latency benchmark: import,
  start-up until it listens, route setup, HTML render, and API round trips.
- [`perf_gate.py`](perf_gate.py): compares a fresh bench snapshot to committed
  baseline; fails when a benchmark is slower than its tolerance or is missing
  from the fresh snapshot.
- [`perf_report.py`](perf_report.py): JSON report with env metadata;
  `--fail-on-regression` for comparable hardware.
- [`bench_vscode_webview_retain.mjs`](bench_vscode_webview_retain.mjs): summarize
  webview hide/show NDJSON when `AIIA_WEBVIEW_BENCH_OUTPUT` is set.

## Tests / QA

- [`manual_test.py`](manual_test.py): interactive Web UI smoke (config, health,
  feedback workflow, parallel tasks).
- [`test_mcp_client.py`](test_mcp_client.py): auto-reply (countdown resubmit) check
  against a running Web UI over HTTP; `--check-image-return` checks the image
  format of the tool result without a server.
- [`smoke_test_r50.py`](smoke_test_r50.py): live server smoke: SSE stats JSON,
  `config_changed` on `/api/events`, debounce under load.
- [`red_team_i18n_runtime.mjs`](red_team_i18n_runtime.mjs): cross-feature i18n
  red-team on both `i18n.js` copies with frozen time.
- [`silent_failure_audit.py`](silent_failure_audit.py): `except Exception: pass`
  sites via AST; `check` vs baseline, `update-baseline` after review.
- [`audit_todo_status.py`](audit_todo_status.py): match local `TODO.md` items to
  `CHANGELOG.md` (`--md`, `--strict`).

## Coverage

- [`run_coverage.sh`](run_coverage.sh): pytest with `--cov`; optional HTML/XML
  (`--html`, `--xml`, `--open`).

---

Refresh this file when you add or rename a script.
`tests/test_scripts_readme_is_the_index_r1087.py` fails if an entry is missing
or if claims about `ci_gate.py` / the Makefile drift from the code.
