<!--
  GitHub fills a new PR with this file. For Chinese, paste PULL_REQUEST_TEMPLATE.zh-CN.md
  into the description (?template= only works with files under PULL_REQUEST_TEMPLATE/).
  Delete sections that do not apply. Dependabot PRs may delete everything below.
-->

## Summary

<!--
  What changed and why?
-->

Fixes #

## Type of change

- [ ] 🐛 Bug fix (non-breaking)
- [ ] ✨ New feature (non-breaking)
- [ ] 💥 Breaking change (API / behavior / file layout)
- [ ] 📖 Docs only
- [ ] 🔧 Chore / CI (build, toolchain, pipeline)
- [ ] ♻️ Refactor (behavior preserved)

## Local verification

<!--
  Check what you ran. Commands: docs/workflow.md and .github/CONTRIBUTING.md.
-->

- [ ] `make ci` or `uv run python scripts/ci_gate.py`
- [ ] `make vscode-check` or `uv run python scripts/ci_gate.py --with-vscode` (VS Code or release)
- [ ] `node scripts/red_team_i18n_runtime.mjs` (i18n or locale JSON)
- [ ] `uv run python scripts/bump_version.py --check` (versioned metadata)
- [ ] `make docs-check` (public Python APIs / docstrings)

## Touched areas

- [ ] Web UI (in `src/ai_intervention_agent/`: `static/`, `templates/`, `web_ui*.py`)
- [ ] VS Code extension (`packages/vscode/`)
- [ ] MCP server / runtime (in `src/ai_intervention_agent/`: `task_queue.py`, `web_ui_routes/`)
- [ ] i18n (`src/ai_intervention_agent/static/locales/`, `packages/vscode/locales/`, `packages/vscode/l10n/`, `packages/vscode/package.nls*.json`)
- [ ] CI / release (`.github/workflows/`, `scripts/ci_gate.py`, `scripts/package_vscode_vsix.mjs`)
- [ ] Documentation (`README*.md`, `docs/**`)

## Screenshots

<!--
  Before / after for UI changes, or terminal output for CLI.
-->

## Checklist

- [ ] Style matches existing code; comments only where needed
- [ ] User-visible strings use i18n (`t('...')` / `vscode.l10n.t(...)`); no hard-coded CJK
- [ ] New / modified locale keys are aligned across every locale (`en`, `zh-CN`, `zh-TW`, `_pseudo`)
- [ ] Self-reviewed; exercised the main paths locally
- [ ] User-facing change → README / CHANGELOG / docs updated in this PR
- [ ] Breaking change → title flagged; migration path in the description
