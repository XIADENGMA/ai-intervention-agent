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

- [ ] `make ci` (the jobs of the CI workflow)
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` (Rust code)
- [ ] `cargo xtask contract verify` and `cargo xtask contract mcp-verify` (HTTP routes, MCP tools, config)
- [ ] `cargo xtask build-ui` and `cargo xtask size-gate` (page code)
- [ ] `make vscode-check` (VS Code extension or release)
- [ ] `node scripts/red_team_i18n_runtime.mjs` (i18n or locale JSON)
- [ ] `uv run python scripts/bump_version.py --check` (versioned metadata)

## Touched areas

- [ ] Web UI server (`crates/ai-intervention-agent/src/web/`, `crates/ai-intervention-agent/src/assets/`)
- [ ] Web UI page (`crates/aiia-ui/`, `crates/aiia-ui-core/`, `crates/aiia-ui-web/`, `crates/aiia-ui-render/`, `crates/aiia-ui-lottie/`, `src/ai_intervention_agent/static/`, `src/ai_intervention_agent/templates/`)
- [ ] MCP server / runtime (`crates/ai-intervention-agent/src/mcp/`, `crates/ai-intervention-agent/src/tasks/`, `crates/ai-intervention-agent/src/service/`)
- [ ] Contract and test tools (`contract/`, `crates/aiia-contract/`, `xtask/`, `tools/`)
- [ ] VS Code extension (`packages/vscode/`)
- [ ] i18n (`src/ai_intervention_agent/static/locales/`, `packages/vscode/locales/`, `packages/vscode/l10n/`, `packages/vscode/package.nls*.json`)
- [ ] CI / release (`.github/workflows/`, `scripts/package_vscode_vsix.mjs`)
- [ ] Documentation (`README*.md`, `docs/**`)

## Screenshots

<!--
  Before / after for UI changes, or terminal output for CLI.
-->

## Checklist

- [ ] Style matches existing code; comments only where needed
- [ ] User-visible strings use i18n (`translate.t("...")` in the page crates, `vscode.l10n.t(...)` in the extension); no hard-coded CJK
- [ ] New / modified locale keys are aligned across every locale (`en`, `zh-CN`, `zh-TW`, `_pseudo`)
- [ ] Self-reviewed; exercised the main paths locally
- [ ] User-facing change → README / CHANGELOG / docs updated in this PR
- [ ] Breaking change → title flagged; migration path in the description
