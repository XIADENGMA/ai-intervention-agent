<!--
  GitHub 默认填入 PULL_REQUEST_TEMPLATE.md。中文请复制本文件到 PR 描述（?template= 只认
  PULL_REQUEST_TEMPLATE/ 子目录）。无关章节可删；Dependabot PR 可删注释以下全部内容。
-->

## 变更摘要

<!--
  改了什么？为什么？
-->

Fixes #

## 变更类型

- [ ] 🐛 Bug fix · 缺陷修复（非破坏性）
- [ ] ✨ New feature · 新功能（非破坏性）
- [ ] 💥 Breaking change · 破坏性变更（API / 行为 / 文件布局）
- [ ] 📖 Docs · 仅文档
- [ ] 🔧 Chore / CI · 构建、工具链、流水线
- [ ] ♻️ Refactor · 行为不变的重构

## 本地验证

<!--
  勾选已跑过的项。命令见 docs/workflow.zh-CN.md 与 .github/CONTRIBUTING.zh-CN.md。
-->

- [ ] `make ci` 或 `uv run python scripts/ci_gate.py`
- [ ] `make vscode-check` 或 `uv run python scripts/ci_gate.py --with-vscode`（动扩展或发布前）
- [ ] `node scripts/red_team_i18n_runtime.mjs`（i18n 或 locale JSON）
- [ ] `uv run python scripts/bump_version.py --check`（带版本号的元文件）
- [ ] `make docs-check`（公共 Python API / docstring）

## 影响面

- [ ] Web UI（在 `src/ai_intervention_agent/` 下：`static/`、`templates/`、`web_ui*.py`）
- [ ] VS Code 扩展（`packages/vscode/`）
- [ ] MCP server / runtime（在 `src/ai_intervention_agent/` 下：`task_queue.py`、`web_ui_routes/`）
- [ ] i18n（`src/ai_intervention_agent/static/locales/`、`packages/vscode/locales/`、`packages/vscode/l10n/`、`packages/vscode/package.nls*.json`）
- [ ] CI / 发布（`.github/workflows/`、`scripts/ci_gate.py`、`scripts/package_vscode_vsix.mjs`）
- [ ] 文档（`README*.md`、`docs/**`）

## 截图

<!--
  UI 变更贴前后对比；CLI 贴终端输出。
-->

## 自查清单

- [ ] 风格与既有代码一致；注释只在必要时保留
- [ ] 用户可见文案走 i18n（`t('...')` / `vscode.l10n.t(...)`）；无硬编码的中日韩文字（CJK）
- [ ] 新增 / 修改的 locale key 在所有 locale 对齐（`en`, `zh-CN`, `zh-TW`, `_pseudo`）
- [ ] 已自审并在本地跑过主路径
- [ ] 面向用户的变更 → README / CHANGELOG / docs 已同步
- [ ] 破坏性变更 → 标题已标注；描述里写迁移路径
