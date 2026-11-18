# Contributing

> English | [简体中文](./CONTRIBUTING.zh-CN.md)

This page is the short checklist for day-to-day work. The full local pipeline is in
[`docs/workflow.md`](../docs/workflow.md) and [`docs/workflow.zh-CN.md`](../docs/workflow.zh-CN.md).

## Getting started

```bash
git clone https://github.com/xiadengma/ai-intervention-agent.git
cd ai-intervention-agent

uv sync --frozen --all-groups    # same as: make install
make install-hooks      # pre-commit + pre-push hooks

fnm use 24              # VS Code extension and the i18n red-team of make ci; CI uses Node 24 (see .github/workflows/)
npm install
```

On macOS and Linux, `fnm` is the usual Node manager; on Windows, use `nvm-windows`.

## Run checks before you push

```bash
make ci                                      # full gate: Python checks, tests, i18n red-team (recommended)
make vscode-check                            # gate + VS Code extension build
make coverage                                # gate + coverage XML
make help                                    # all shortcuts

uv run python scripts/ci_gate.py
uv run python scripts/ci_gate.py --with-vscode

node scripts/red_team_i18n_runtime.mjs       # i18n runtime only
```

Requirement: zero warnings, zero errors, all tests green. `make` targets are thin wrappers;
[`scripts/ci_gate.py`](../scripts/ci_gate.py) is the source of truth. See
[`scripts/README.md`](../scripts/README.md) for the mapping table.

### Pre-commit

If `git commit` fails a hook (lint, type-check, locale parity, minified assets, brand-color
guard, and so on), fix the cause and commit again.

- Do not use `git commit --no-verify` or `SKIP=hook-id` to bypass hooks.
- Read the hook output, run the regen script it names (`scripts/minify_assets.py`,
  `scripts/precompress_static.py`, `scripts/gen_pseudo_locale.py`, …), stage, and retry.
- If a hook is wrong, change the hook or its config instead of bypassing it.

Run all hooks manually: `make pre-commit` or `uv run pre-commit run --all-files`.

## Commit messages

Format: `<emoji> <type>(<scope>): <subject>`

| Emoji  | Type     | Notes                                                                                                  |
| ------ | -------- | ------------------------------------------------------------------------------------------------------ |
| ✨     | feat     | New feature (non-breaking)                                                                             |
| 🐛     | fix      | Bug fix                                                                                                |
| 📝     | docs     | Documentation only                                                                                     |
| ✅ / 🧪 | test     | Tests (`🧪` new coverage; `✅` fixes or migrations)                                                    |
| 🔧     | chore    | CI, dependencies, tooling                                                                              |
| 🔒     | security | Security-related                                                                                       |
| ♻️     | refactor | Behavior-preserving refactor                                                                         |
| 💥     | breaking | Breaking change (flag in the PR title)                                                                 |
| 🔖     | release  | Version bump                                                                                           |

Examples:

```
✨ feat(mcp): expose server metadata, tool annotations, and icons
🐛 fix(notification): route Bark through MCP backend for plugin-only sessions
🧪 test(server-identity): cover icon/version fallback paths
```

## Documentation

| Topic | Path |
| --- | --- |
| Architecture, MCP tools, config | [`docs/`](../docs/README.md) |
| Full dev and release pipeline | [`docs/workflow.md`](../docs/workflow.md) |
| i18n keys and locales | [`docs/i18n.md`](../docs/i18n.md) |
| Script entrypoints | [`scripts/README.md`](../scripts/README.md) |
| VS Code extension | [`packages/vscode/README.md`](../packages/vscode/README.md) |

After you change public Python APIs or docstrings, run `make docs-check` (or `make docs` to
regenerate `docs/api/` and `docs/api.zh-CN/`).

## Tests

```bash
make test                    # pytest only
uv run pytest -q tests/test_your_feature.py
make ci                      # full gate before you push
```

New behavior should get a test under `tests/`. Invariant and doc-vs-code checks are described in
[`docs/contributor-guide-invariant-tests.md`](../docs/contributor-guide-invariant-tests.md).

## Translations

User-visible strings live in:

- Web UI: `src/ai_intervention_agent/static/locales/`
- VS Code: `packages/vscode/locales/`, `packages/vscode/l10n/`, `package.nls*.json`

Keep `en`, `zh-CN`, `zh-TW`, and `_pseudo` in sync. See [`docs/i18n.md`](../docs/i18n.md). After
locale edits, run `node scripts/red_team_i18n_runtime.mjs`.

### i18n wrapper functions

Every JS/TS helper that calls `AIIA_I18N.t` must appear in the orphan-key scanner regex. Register
new wrappers in all five places below, or call sites stop being checked. A path that starts with
`static/` is under `src/ai_intervention_agent/`.

| Wrapper | Where defined | Used for |
|---------|---------------|----------|
| `t` | `static/js/app.js`, `packages/vscode/webview-ui.js`, `packages/vscode/webview-settings-ui.js` | page and panel `t()` over `AIIA_I18N.t` |
| `_t` | `static/js/multi_task.js`, `static/js/feedback_char_counter.js`, `static/js/slash-commands.js`, `packages/vscode/slash-commands.js` | per-file private `t()` |
| `_tl` | `static/js/settings-manager.js` | `t()` with fallback string |
| `tl` | `packages/vscode/webview.ts` | host HTML render with `{{params}}` |
| `hostT` | `packages/vscode/extension.ts` | VS Code extension host |
| `__vuT` | `static/js/validation-utils.js` | local helper (import cycle) |
| `__domSecT` | `static/js/dom-security.js` | local helper |
| `__ncT` | `packages/vscode/webview-notify-core.js` | local helper |
| `AIIA_I18N.t` | `static/js/i18n.js`, `packages/vscode/i18n.js` (namespace) | implementation; `multi_task.js` also calls it |
| `_resolveLabel` | `static/js/ios_a2hs_hint.js` | fallback-aware i18n |
| `tOrFallback` | `static/js/notification-manager.js` | fallback-aware i18n |

Update these files together:

1. `scripts/check_i18n_orphan_keys.py` → `JS_T_CALL_RE`
2. `tests/test_runtime_behavior.py` → `_JS_T_CALL_RE`
3. `scripts/check_i18n_param_signatures.py` → `_T_CALL_RE`
4. `tests/test_i18n_used_keys_exist.py` → `_CALLSITE_RES`
5. `tests/test_i18n_innerhtml_safety_comment.py` → `INNERHTML_T_CALL`

Regex pattern:

```
(?:(?<![.\w])(?:_?tl?|hostT|__vuT|__domSecT|__ncT|_resolveLabel|tOrFallback|YOUR_NEW_NAME)|AIIA_I18N\.t)\(\s*['"]([a-zA-Z][a-zA-Z0-9_.]+)['"]\s*[,)]
```

Add your function name to the `(?:...)` alternation, then run:

```bash
uv run pytest tests/test_i18n_orphan_keys.py \
              tests/test_runtime_behavior.py::TestI18nDeadKeys \
              tests/test_i18n_param_signatures.py \
              tests/test_i18n_used_keys_exist.py \
              tests/test_i18n_innerhtml_safety_comment.py
```

## Pull requests

1. Branch from `main`: `git checkout -b feat/<short-name>`
2. Run the local CI gate until green, push to your fork, open a PR
3. Use [`PULL_REQUEST_TEMPLATE.md`](PULL_REQUEST_TEMPLATE.md)
4. Self-review the main paths you changed
5. Wait for the GitHub Actions checks that start on your PR. `OSSF Scorecard` runs on `main`, not on PRs.
   - `Dependency Review`: every PR
   - `Tests`: every PR, unless it changes only issue templates or `LICENSE`
   - `CodeQL`: every PR, unless it changes only Markdown, `docs/`, locale files, `.github/` or `LICENSE`
   - `VSCode Extension (Lint/Test)`: when you change `packages/vscode/`, the two VS Code scripts in `scripts/`, `package.json` or `package-lock.json`
   - `Workflow Lint`: when you change `.github/workflows/`
6. Maintainer review; squash or `--no-ff` merge when approved

## Security issues

Do not open a public issue. Follow [`.github/SECURITY.md`](SECURITY.md).

## Getting help

- Bug → [bug_report.yml](https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml)
- Feature → [feature_request.yml](https://github.com/xiadengma/ai-intervention-agent/issues/new?template=feature_request.yml)
- Questions → [Discussions](https://github.com/xiadengma/ai-intervention-agent/discussions)

## Code of conduct

By participating you agree to [`.github/CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).
