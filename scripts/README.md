# `scripts/` — automation entry points

One-liner index for every script in this directory. Most are wired
into [`ci_gate.py`](ci_gate.py) and `.github/workflows/*.yml`; this
README is here so a fresh contributor can grep one file and see
**what** each script does, **when** it runs, and **what** it gates.

> 中文用户：脚本说明的语言是英文以保持与 docstring 一致；用法示例
> 直接读各脚本的 `--help` 或 docstring 即可。

## Makefile shortcuts

For local use the repo root [`Makefile`](../Makefile) wraps the most
common entry points:

| Target              | Equivalent                                                      |
| ------------------- | --------------------------------------------------------------- |
| `make ci`           | `uv run python scripts/ci_gate.py`                              |
| `make coverage`     | `uv run python scripts/ci_gate.py --with-coverage`              |
| `make vscode-check` | `uv run python scripts/ci_gate.py --with-vscode`                |
| `make docs`         | `generate_docs.py --lang en` + `--lang zh-CN`                   |
| `make docs-check`   | `generate_docs.py --check` for both locales                     |
| `make lint`         | `ruff format` + `ruff check` + `ty check`                       |
| `make test`         | `pytest -q` (no i18n / minify gates — fast loop only)           |
| `make dependency-audit` | `dependency_audit.py --gate local`                          |
| `make pre-commit`   | `pre-commit run --all-files`                                    |
| `make clean`        | wipe `dist/` / `.coverage*` / `*.vsix` / `.ruff_cache` / et al. |
| `make help`         | print the full table (also the default `make` target)           |

The `Makefile` is a thin wrapper; CI still calls
[`ci_gate.py`](ci_gate.py) directly so the source of truth never
diverges.

## CI Gate orchestrator

- [`ci_gate.py`](ci_gate.py) — single-entry façade. It runs `uv sync` →
  `ruff format` → `ruff check` → `ty` → the i18n gates (the next section,
  and the `--check` modes of `gen_pseudo_locale.py` and `gen_i18n_types.py`
  from _Generators_) → `check_brand_color_consistency.py` →
  `generate_docs.py --check` (English, then zh-CN) →
  `bump_version.py --check` → `minify_assets.py` → `precompress_static.py`
  → `pytest` (optionally `--with-coverage`) → `red_team_i18n_runtime.mjs` →
  optional `--with-vscode` (npm `vscode:check`). In local mode
  `ruff format` rewrites files and the minify and precompress steps
  regenerate static artifacts; in `--ci` mode all three only check.
  Consumed by both local pre-commit loops and
  `.github/workflows/test.yml`. The `Tests` matrix emits coverage only
  on Python 3.11, the same axis that uploads `coverage.xml`; newer
  Python axes run the same gate without `--with-coverage`. Workflows
  that already ran `bump_version.py --check` as a fast-fail step pass
  `--skip-version-check` to avoid duplicate work; local runs should keep
  the default full gate.

## i18n static gates (consumed by `ci_gate.py`)

- [`check_i18n_locale_parity.py`](check_i18n_locale_parity.py) —
  locale JSON keys + types + ICU placeholders must match across
  `en` / `zh-CN` / `zh-TW` / `_pseudo`.
- [`check_i18n_locale_shape.py`](check_i18n_locale_shape.py) —
  every locale must be a tree of objects with string leaves
  (Batch-3 H13 contract).
- [`check_i18n_html_coverage.py`](check_i18n_html_coverage.py) —
  zero hardcoded CJK in HTML templates.
- [`check_i18n_js_no_cjk.py`](check_i18n_js_no_cjk.py) — zero
  hardcoded CJK in `static/js/*.js` and `packages/vscode/*.js`
  (with `--scope all`).
- [`check_i18n_ts_no_cjk.py`](check_i18n_ts_no_cjk.py) — zero
  hardcoded CJK in `packages/vscode/*.ts` (extension host
  post-G6).
- [`js_source_scan.py`](js_source_scan.py) — the lexer behind both
  checks above (a module, not a gate): string and template literals,
  regex literals and comments, with `\uXXXX` / `\u{…}` / `\xNN` escapes
  decoded, so a quote inside a regex or a `//` inside a URL string does
  not shift the pairing of what follows (R753).
- [`check_i18n_param_signatures.py`](check_i18n_param_signatures.py)
  — `t('key', { params })` call sites must match the placeholder
  set declared in the locale value.
- [`check_i18n_orphan_keys.py`](check_i18n_orphan_keys.py)
  _(warn-level)_ — locale keys with no matching call site.
- [`check_i18n_duplicate_values.py`](check_i18n_duplicate_values.py)
  _(warn-level)_ — same string value reused under multiple keys.
- [`check_locales.py`](check_locales.py) — what the parity gate above
  leaves out: the VS Code manifest strings (`package.nls.json` against the
  `zh-cn` and `zh-tw` files, R1072 / R1073) and the `aiia.*` keys that the
  Web UI and the extension must carry alike. It also compares the `en` and
  `zh-CN` key sets of both locale folders, and exits 2 when a file it reads
  is missing.

## Visual / brand guardrails

- [`check_brand_color_consistency.py`](check_brand_color_consistency.py)
  _(R66 / R99 / R103 / R109)_ — fail if `static/css/main.css`
  carries the iOS-system-blue `rgba(0, 122, 255, …)` family **or** the
  iOS-blue hex family `#007aff / #0a84ff / #0056cc / #0045a0`, which the
  project's brand palette (dark-mode `#a855f7`, light-mode Anthropic Orange
  `#d97757`) replaced. Both baselines have been `0` since the R697 theme
  migration, so a single new occurrence fails; a count below a baseline only
  prints a note to lower it. The hex family union covers light-mode
  `#007aff`, dark-mode systemBlue `#0a84ff` and the darker hover variants
  `#0056cc` and `#0045a0` — same drift source, same baseline, mirrors how
  R65's rgba baseline already collapses every alpha channel into one number. Two
  wiring layers (R103): `.pre-commit-config.yaml` for fast staged feedback
  **and** `ci_gate.py` for CI-side fallback so a developer who skipped
  `pre-commit install` still gets the baseline lock enforced before
  merge.
- [`check_css_quote_consistency.py`](check_css_quote_consistency.py)
  _(R174)_ — fail on a bare single-quoted string in `main.css` or
  `tri-state-panel.css` (`url(...)` contents and comments are skipped;
  baseline `0`). `prism.css` is upstream code and stays out. A change to
  one of the two files runs it from `.pre-commit-config.yaml`; `ci_gate.py`
  does not call it, CI sees it through the tests that scan the same files.

## Generators

- [`gen_pseudo_locale.py`](gen_pseudo_locale.py) — synthesise
  `_pseudo/pseudo.json` from `en.json` via accent substitution plus a `·`
  after every 2nd non-space character (about 40 % longer text).
  `--check` enforces "pseudo is in sync" in CI.
- [`gen_i18n_types.py`](gen_i18n_types.py) — emit
  `packages/vscode/i18n-keys.d.ts` from `en.json` so TypeScript
  `hostT(key: I18nKey)` catches typos at build time.
- [`gen_zhtw_from_zhcn.py`](gen_zhtw_from_zhcn.py) — derive the zh-TW
  files from the zh-CN ones: only the keys zh-TW lacks are derived, hand
  edits stay, keys zh-CN no longer has are dropped (`--force` re-derives
  everything and discards hand edits). `--variant web|vscode|nls|l10n`
  picks the Web UI locale, the extension's webview locale or one of the two
  host-string files; `--all` runs every variant; `--check` reports missing
  and extra keys and writes nothing (exit 1 on any), as the release
  checklist uses it.
- [`generate_docs.py`](generate_docs.py) — auto-generate
  `docs/api/*.md` (and `docs/api.zh-CN/*.md` with `--lang zh-CN`)
  from Python source docstrings + signatures. `--check` mode
  detects drift without writing (exit 1 + drift list when
  out-of-sync); ideal as a pre-merge sanity check after
  signature edits.
- [`generate_pwa_icons.py`](generate_pwa_icons.py) — build the
  PWA / favicon / `apple-touch-icon` family from three SVG sources
  (`icon.svg`, `icon-maskable.svg`, `icon-apple-touch.svg` in
  `src/ai_intervention_agent/icons/`) so the multi-size
  `favicon.ico` (16/32/48/256), the full-bleed iOS tile (RGB, no
  alpha channel: iOS paints transparent pixels black) and the
  maskable PWA icons stay in sync. It refuses to write a maskable
  or apple-touch icon whose source renders translucent pixels. Run
  after editing any of the three SVGs; `--check` (the
  `check-pwa-icons-fresh` pre-commit hook) verifies that every file
  exists, has the right size and, where required, is fully opaque.

## Asset / packaging pipeline

- [`minify_assets.py`](minify_assets.py) — minify
  `static/js/*.js` and `static/css/*.css` via `rjsmin` + `rcssmin`.
  `--check` validates `.min` is in sync.
- [`precompress_static.py`](precompress_static.py)
  _(R20.14-D / R21.4)_ — pre-compress `static/**/*.{js,css,json}`
  to `.gz` + `.br` siblings so the Flask static handler can
  ship Brotli / gzip for `tex-mml-chtml.js` (1.1 MB),
  `lottie.min.js` (300 KB), and the locale bundles without
  burning CPU on every request.
- [`package_vscode_vsix.mjs`](package_vscode_vsix.mjs) — build the
  VSCode `.vsix` package via `vsce`.
- [`run_vscode_host_tests.mjs`](run_vscode_host_tests.mjs)
  _(R745, R882)_ — run the extension host tests (`vscode-test`) and leave out the
  lines VS Code itself prints when its own marketplace / chat / alert
  lookups fail, and the one line it prints about `--no-cached-data` (a flag
  `@vscode/test-electron` passes to it); each kind is counted and named in a
  note of its own; results, failures and the exit code pass through unchanged.
- [`bump_version.py`](bump_version.py) — bump version across
  `pyproject.toml`, `uv.lock`, `package.json`, `package-lock.json`,
  `packages/vscode/package.json`, `.github/ISSUE_TEMPLATE/bug_report.yml`
  and `CITATION.cff`. `--check` validates cross-file consistency;
  `--dry-run` lists what a bump would change.
- [`check_changelog_diff_scope.py`](check_changelog_diff_scope.py)
  _(CR#16 F-4)_ — pre-commit governance. Fails the commit if
  `CHANGELOG.md` has > 100 lines of changes outside the
  `[Unreleased]` section. Catches "I accidentally rolled in
  markdownlint normalization of historical release sections"
  before code review. Default threshold tunable via
  `--threshold N`; emergency escape hatch
  `--allow-massive-changelog-rewrite` for the rare case of
  intentional history cleanup (emits WARNING to stderr).
- [`check_changelog_inline_code_style.py`](check_changelog_inline_code_style.py)
  _(R219)_ — pre-commit governance. Fails the commit if `CHANGELOG.md`
  writes inline code with double backticks (reStructuredText style) where
  one pair is enough; `--fix` rewrites them in place.
- [`check_changelog_freshness.py`](check_changelog_freshness.py)
  _(cr36)_ — `CHANGELOG.md` must have a section for the latest git tag,
  and an `[Unreleased]` section with content when `HEAD` is past that tag.
  Warns by default; `--strict` exits 1. Not a pre-commit hook: CI runs it
  through `tests/test_changelog_freshness_invariant.py`, and the release
  checklist (`docs/release-checklist.md`) has you run it by hand.

- [`check_tag_push_safety.py`](check_tag_push_safety.py)
  _(R19.1 + R185)_ — fail `make release-check` if more than three
  unpushed `v*.*.*` tags exist locally. Works around an
  undocumented GitHub rule that drops `push.tags` webhook events
  when 4+ tags are pushed in one go, which would silently skip
  the `release.yml` workflow.
  **R185 extends with an opt-in `--check-cve` CVE gate**: when
  passed, queries `gh api repos/{owner}/{repo}/dependabot/alerts`
  and fails the check if ≥ 1 open Dependabot alert at
  `critical`/`high` severity exists. Tune with `--cve-severity
{critical,high,medium,low}` (repeatable, defaults to
  `{critical,high}`) or emergency-bypass with `--allow-cve`
  (emits `WARNING (R185)` to stderr, recommend recording rationale
  in the commit message). Default is OFF — adding the gate to a
  release pipeline is opt-in, so existing callers stay
  byte-identical. Failure modes (missing `gh` CLI, `gh` not logged
  in, Dependabot disabled, non-GitHub remote) degrade gracefully:
  pass with a log line, never hard-fail, so contributor onboarding
  doesn't regress.
- [`dependency_audit.py`](dependency_audit.py) — reproducible
  dependency security gate. Exports locked third-party Python
  requirements with `uv export --all-groups --all-extras
  --no-emit-project`, audits the pinned requirements with
  `uvx pip-audit --no-deps --disable-pip`, then runs
  `npm audit --audit-level=moderate --json`. No npm finding is
  accepted today; the only exception the script still knows is the
  GHSA-pinned `brace-expansion` dev-toolchain valve triaged in
  `docs/security/npm-audit-2026-07-26.md`. When that valve accepts
  something, the script also runs
  `npm pack --workspace ai-intervention-agent --dry-run --json` to
  verify that the accepted packages are not shipped in the extension
  package. Use `--gate local|pr|release` to label the context; all
  modes fail on Python vulnerabilities and unaccepted npm findings.

## Performance

- [`perf_e2e_bench.py`](perf_e2e_bench.py) _(R20.14-A)_ — single
  source of truth for "how fast is `interactive_feedback` →
  Web-UI today?" Captures the four-stage E2E latency the R20.4
  → R20.13 sprints drove from 1980 ms to 360 ms. Quick API benches
  stay below the Web UI's default limit of 10 requests per second and skip the
  default-run throttle sleeps.
- [`perf_gate.py`](perf_gate.py) _(R20.14-A)_ — regression gate
  that compares a fresh `perf_e2e_bench.py` snapshot against the
  committed baseline and fails CI if regressions exceed the
  configured budget. Bench-and-gate are kept strictly separate;
  the bench never bakes in thresholds.
- [`perf_report.py`](perf_report.py) _(R453)_ — machine-aware JSON
  report wrapper around the existing bench/gate pair. It records
  environment metadata, benchmark summaries, and an optional baseline
  verdict; numeric regressions are report-only by default and become a
  non-zero exit only with `--fail-on-regression`, which is intended for
  known-comparable hardware.
- [`bench_vscode_webview_retain.mjs`](bench_vscode_webview_retain.mjs)
  _(R452)_ — summarize VS Code Webview hide/show probes emitted when
  `AIIA_WEBVIEW_BENCH_OUTPUT=/tmp/aiia-webview-retain.ndjson` is set.
  Reports restore round-trip, two-`requestAnimationFrame` paint latency,
  and Chromium heap fields when available, so `retainContextWhenHidden`
  decisions are data-backed instead of guesswork.

## Tests / QA

- [`manual_test.py`](manual_test.py) — interactive end-to-end
  smoke for the Web UI (config, health, the feedback workflow with Markdown
  rendering, multi-task). Used for pre-release real-machine verification.
- [`test_mcp_client.py`](test_mcp_client.py) — MCP client
  regression for resubmit timer + image-return wire format.
- [`smoke_test_r50.py`](smoke_test_r50.py) _(R50)_ — out-of-mock
  smoke that boots a real server and asserts (1)
  `/api/system/sse-stats` returns valid JSON,
  (2) `_emit_config_changed_to_sse_bus` actually makes
  `/api/events` emit `event: config_changed`, and (3) 5 emits
  inside 250 ms collapse into 1 frame (R50-B debounce).
- [`red_team_i18n_runtime.mjs`](red_team_i18n_runtime.mjs) —
  cross-feature red-team for both `i18n.js` copies (Web +
  VSCode) under a frozen `Date.now()`. Enforces ICU / apostrophe
  / nested `#` / LRU / miss-key / prototype-pollution /
  byte-parity edges.
- [`silent_failure_audit.py`](silent_failure_audit.py) _(R120)_ — finds
  every `except Exception: pass` site with `ast`. `list` prints them,
  `check` compares them with the committed baseline
  (`tests/data/silent_failure_baseline_r120.json`) and exits 1 on a new one,
  `update-baseline` rewrites the baseline after a human review.
  `tests/test_silent_failure_regression_guard_r120.py` runs the same check
  in CI.
- [`audit_todo_status.py`](audit_todo_status.py) _(R286)_ — reads the
  maintainer's local, gitignored `TODO.md` and `CHANGELOG.md` and prints
  which TODO items the changelog has answered (`--md` for a Markdown table,
  `--strict` exits 1 when one has no answer).

## Coverage

- [`run_coverage.sh`](run_coverage.sh) — wrapper that runs pytest
  with `--cov`, optionally emits HTML / XML reports and `open`s
  the HTML one (`--html`, `--xml`, `--open`).

---

_Refresh this file when you add or rename a script so the index
never lies:
`tests/test_scripts_readme_is_the_index_r1087.py` fails when a file in
`scripts/` is not named here, or when a claim here about what
`ci_gate.py` runs or what the `Makefile` does stops being true._
