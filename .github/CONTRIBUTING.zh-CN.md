# 贡献指南

> [English](./CONTRIBUTING.md) | 简体中文

本文是日常开发的短清单。完整的本地流程见 [`docs/workflow.md`](../docs/workflow.md) 与
[`docs/workflow.zh-CN.md`](../docs/workflow.zh-CN.md)。

## 准备环境

```bash
git clone https://github.com/xiadengma/ai-intervention-agent.git
cd ai-intervention-agent

uv sync --frozen --all-groups    # 等同于：make install
make install-hooks      # 安装 pre-commit 与 pre-push

fnm use 24              # VS Code 扩展和 make ci 里的 i18n red-team 要用；CI 用 Node 24（见 .github/workflows/）
npm install
```

macOS / Linux 推荐 `fnm`；Windows 用 `nvm-windows`。

## 提交前跑门禁

```bash
make ci                                      # 全量门禁：Python 检查、测试、i18n red-team（推荐）
make vscode-check                            # 门禁 + VS Code 扩展打包
make coverage                                # 门禁 + 覆盖率 XML
make help                                    # 所有快捷命令

uv run python scripts/ci_gate.py
uv run python scripts/ci_gate.py --with-vscode

node scripts/red_team_i18n_runtime.mjs       # 仅 i18n 运行时
```

要求：0 warning · 0 error · 测试全绿。`make` 目标是薄封装，源文件是
[`scripts/ci_gate.py`](../scripts/ci_gate.py)。映射表见 [`scripts/README.md`](../scripts/README.md)。

### Pre-commit

`git commit` 被 hook 拒绝时（lint、类型检查、locale 对齐、压缩产物、品牌色护栏等），修根因后重新提交。

- 不要用 `git commit --no-verify` 或 `SKIP=hook-id` 绕过。
- 看 hook 输出，跑它点名的脚本（`scripts/minify_assets.py`、`scripts/precompress_static.py`、
  `scripts/gen_pseudo_locale.py` 等），再 `git add` 后重试。
- 若 hook 本身有误，改 hook 或配置，而不是绕过。

手动跑全部 hook：`make pre-commit` 或 `uv run pre-commit run --all-files`。

## 提交信息

格式：`<emoji> <type>(<scope>): <subject>`

| Emoji  | Type     | 说明                                                                                                |
| ------ | -------- | --------------------------------------------------------------------------------------------------- |
| ✨     | feat     | 新功能（非破坏性）                                                                                  |
| 🐛     | fix      | Bug 修复                                                                                            |
| 📝     | docs     | 仅文档                                                                                              |
| ✅ / 🧪 | test     | 测试（`🧪` 新覆盖；`✅` 修既有测试或做迁移）                                                                |
| 🔧     | chore    | CI、依赖、工具                                                                                      |
| 🔒     | security | 安全相关                                                                                            |
| ♻️     | refactor | 行为不变的重构                                                                                      |
| 💥     | breaking | 破坏性变更（PR 标题须标注）                                                                         |
| 🔖     | release  | 版本 bump                                                                                           |

示例：

```
✨ feat(mcp): expose server metadata, tool annotations, and icons
🐛 fix(notification): route Bark through MCP backend for plugin-only sessions
🧪 test(server-identity): cover icon/version fallback paths
```

## 文档在哪

| 主题 | 路径 |
| --- | --- |
| 架构、MCP 工具、配置 | [`docs/`](../docs/README.md) |
| 完整开发与发布流程 | [`docs/workflow.md`](../docs/workflow.md) |
| i18n key 与 locale | [`docs/i18n.md`](../docs/i18n.md) |
| 脚本入口 | [`scripts/README.md`](../scripts/README.md) |
| VS Code 扩展 | [`packages/vscode/README.md`](../packages/vscode/README.md) |

改了公共 Python API 或 docstring 后跑 `make docs-check`（或 `make docs` 生成 `docs/api/` 与 `docs/api.zh-CN/`）。

## 加测试

```bash
make test                    # 仅 pytest
uv run pytest -q tests/test_your_feature.py
make ci                      # 推送前全量门禁
```

新行为应在 `tests/` 下加测试。不变量与文档对照见
[`docs/contributor-guide-invariant-tests.md`](../docs/contributor-guide-invariant-tests.md)。

## 加翻译

用户可见文案在：

- Web UI：`src/ai_intervention_agent/static/locales/`
- VS Code：`packages/vscode/locales/`、`packages/vscode/l10n/`、`package.nls*.json`

`en`、`zh-CN`、`zh-TW`、`_pseudo` 须对齐。细节见 [`docs/i18n.md`](../docs/i18n.md)。改 locale 后跑
`node scripts/red_team_i18n_runtime.mjs`。

### i18n wrapper 函数

每个调用 `AIIA_I18N.t` 的 JS/TS 辅助函数都必须登记在 orphan-key 扫描正则里。新 wrapper 须同时改下面五处，
否则对应 call site 不再受检。以 `static/` 开头的路径在 `src/ai_intervention_agent/` 下。

| Wrapper | 定义位置 | 用途 |
|---------|----------|------|
| `t` | `static/js/app.js`、`packages/vscode/webview-ui.js`、`packages/vscode/webview-settings-ui.js` | 页面和面板各自的 `t()`，包在 `AIIA_I18N.t` 外 |
| `_t` | `static/js/multi_task.js`、`static/js/feedback_char_counter.js`、`static/js/slash-commands.js`、`packages/vscode/slash-commands.js` | 各文件私有的 `t()` |
| `_tl` | `static/js/settings-manager.js` | 带 fallback 的 `t()` |
| `tl` | `packages/vscode/webview.ts` | 在扩展主机里渲染 HTML，填入 `{{params}}` |
| `hostT` | `packages/vscode/extension.ts` | VS Code 扩展主机（extension host） |
| `__vuT` | `static/js/validation-utils.js` | 本地 helper（避 import 循环） |
| `__domSecT` | `static/js/dom-security.js` | 本地 helper |
| `__ncT` | `packages/vscode/webview-notify-core.js` | 本地 helper |
| `AIIA_I18N.t` | `static/js/i18n.js`、`packages/vscode/i18n.js`（命名空间） | 实现；`multi_task.js` 也直接调用 |
| `_resolveLabel` | `static/js/ios_a2hs_hint.js` | 带 fallback 的 i18n |
| `tOrFallback` | `static/js/notification-manager.js` | 带 fallback 的 i18n |

必须一起更新的文件：

1. `scripts/check_i18n_orphan_keys.py` → `JS_T_CALL_RE`
2. `tests/test_runtime_behavior.py` → `_JS_T_CALL_RE`
3. `scripts/check_i18n_param_signatures.py` → `_T_CALL_RE`
4. `tests/test_i18n_used_keys_exist.py` → `_CALLSITE_RES`
5. `tests/test_i18n_innerhtml_safety_comment.py` → `INNERHTML_T_CALL`

正则模式：

```
(?:(?<![.\w])(?:_?tl?|hostT|__vuT|__domSecT|__ncT|_resolveLabel|tOrFallback|YOUR_NEW_NAME)|AIIA_I18N\.t)\(\s*['"]([a-zA-Z][a-zA-Z0-9_.]+)['"]\s*[,)]
```

在 `(?:...)` 的分支列表里加入函数名，然后运行：

```bash
uv run pytest tests/test_i18n_orphan_keys.py \
              tests/test_runtime_behavior.py::TestI18nDeadKeys \
              tests/test_i18n_param_signatures.py \
              tests/test_i18n_used_keys_exist.py \
              tests/test_i18n_innerhtml_safety_comment.py
```

## PR 流程

1. 从 `main` 拉分支：`git checkout -b feat/<short-name>`
2. 本地 CI 全绿后推到 fork 并开 PR
3. 按 [`PULL_REQUEST_TEMPLATE.md`](PULL_REQUEST_TEMPLATE.md) 填写
4. 自审你动过的主路径
5. 等 PR 上启动的 GitHub Actions 检查。`OSSF Scorecard` 只在 `main` 上跑，不在 PR 上跑。
   - `Dependency Review`：每个 PR 都跑
   - `Tests`：每个 PR 都跑，除非 PR 只改了 issue 模板或 `LICENSE`
   - `CodeQL`：每个 PR 都跑，除非 PR 只改了 Markdown、`docs/`、locale 文件、`.github/` 或 `LICENSE`
   - `VSCode Extension (Lint/Test)`：你改了 `packages/vscode/`、`scripts/` 里的两个 VS Code 脚本、`package.json` 或 `package-lock.json` 时才跑
   - `Workflow Lint`：你改了 `.github/workflows/` 时才跑
6. 维护者 review 通过后 squash 或 `--no-ff` merge

## 安全问题

不要开公开 issue。按 [`.github/SECURITY.zh-CN.md`](SECURITY.zh-CN.md) 报告。

## 提问渠道

- Bug → [bug_report.yml](https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml)
- Feature → [feature_request.yml](https://github.com/xiadengma/ai-intervention-agent/issues/new?template=feature_request.yml)
- 讨论 → [Discussions](https://github.com/xiadengma/ai-intervention-agent/discussions)

## 行为准则

参与即表示同意 [`.github/CODE_OF_CONDUCT.zh-CN.md`](CODE_OF_CONDUCT.zh-CN.md)。
