# 贡献指南

> [English](./CONTRIBUTING.md) | 简体中文

本文是日常开发的短清单。完整的本地流程见 [`docs/workflow.md`](../docs/workflow.md) 与
[`docs/workflow.zh-CN.md`](../docs/workflow.zh-CN.md)。

## 准备环境

用 `rustup` 安装 Rust。在仓库里运行 `rustup toolchain install`，它会读取 `rust-toolchain.toml`，
装上 `clippy`、`rustfmt` 和 `wasm32-unknown-unknown` 目标。

```bash
git clone https://github.com/xiadengma/ai-intervention-agent.git
cd ai-intervention-agent

rustup toolchain install
uv sync --frozen --all-groups    # 等同于：make install
make install-hooks      # 安装 pre-commit、pre-push 与 commit-msg

fnm use 24              # VS Code 扩展和 make ci 里的 i18n red-team 要用；CI 用 Node 24（见 .github/workflows/）
npm install
```

macOS / Linux 推荐 `fnm`；Windows 用 `nvm-windows`。`uv sync` 装的 Python 包是开发工具，包括
ruff、ty 和 pytest。产品本身是 Rust 工作区。

## 提交前跑门禁

```bash
make ci                                      # 按顺序跑 CI 的各个 job：fmt、clippy、test、contract、ui、tools（推荐）
make vscode-check                            # VS Code 扩展测试 + VSIX 打包
make help                                    # 所有快捷命令

cargo fmt --all --check                      # 逐项跑 Rust 检查
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask contract verify                  # 回放录制的 HTTP 行为
cargo xtask contract mcp-verify              # 回放录制的 MCP 行为

node scripts/red_team_i18n_runtime.mjs       # 仅 i18n 运行时
```

要求：0 warning · 0 error · 测试全绿。`make` 目标是薄封装，源文件是
[`.github/workflows/test.yml`](workflows/test.yml)，`make ci` 按同样的顺序跑它的各个 job。`make ci`
需要 `cargo xtask build-ui` 用的工具：`wasm-bindgen` 和 `wasm-opt`。脚本清单见
[`scripts/README.md`](../scripts/README.md)。

### Pre-commit

`git commit` 被 hook 拒绝时（格式、lint、类型检查、locale 对齐、压缩产物、品牌色护栏等），修根因后重新提交。

- 不要用 `git commit --no-verify` 或 `SKIP=hook-id` 绕过。
- 看 hook 输出，跑它点名的脚本（`scripts/minify_assets.py`、`scripts/precompress_static.py`、
  `scripts/gen_pseudo_locale.py` 等）或 `cargo fmt --all`，再 `git add` 后重试。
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

### 提交署名

AI 编码工具（Claude Code、Cursor、Codex、Copilot CLI、aider 等）会在提交说明里加一行
`Co-authored-by: <工具名> <邮箱>`，GitHub 据此把工具列进仓库的 Contributors。本项目不要 AI 代理出现在那里。

`make install-hooks` 会装一个 `commit-msg` 钩子，即 [`scripts/strip_ai_coauthors.py`](../scripts/strip_ai_coauthors.py)：
删掉说明里 AI 代理的 `Co-authored-by` 行，并告诉你删了哪几行；作者或提交者本身是 AI 代理的提交会被拒绝，
这时请给仓库配真人的 `user.name` 与 `user.email`。同一个脚本在 `pre-push` 阶段还会检查没推到任何远端的提交，
所以用 `--no-verify` 或跳过钩子的库做出来的提交也会在推送前被拦下。

- 只认 `Co-authored-by` 这一行，因为只有它会让 GitHub 记 Contributor；`Made-with:`、`Assisted-by:` 等行不动。
  自动化机器人（Dependabot）和真人也不动。
- 检查全部历史：`python3 scripts/strip_ai_coauthors.py --scan --all`（有提交带 AI 署名则退出 1）。
- 修未推送的提交：`git rebase <base> --exec 'python3 scripts/strip_ai_coauthors.py --amend-head'`。
- 钩子只在你的机器上运行；`git push --no-verify`，以及在 github.com 上生成的提交（例如应用评审机器人的建议、
  Squash and merge）不会经过它。CI 的 `tools` job 对每次推送和拉取请求跑 `scripts/strip_ai_coauthors.py --scan HEAD`，
  查整条历史，发现这样的行或身份就变红；`make ci` 跑同一行。

## 文档在哪

| 主题 | 路径 |
| --- | --- |
| 架构、MCP 工具、配置 | [`docs/`](../docs/README.md) |
| 完整开发与发布流程 | [`docs/workflow.md`](../docs/workflow.md) |
| 如何测量速度与体积 | [`docs/performance.md`](../docs/performance.md) |
| i18n key 与 locale | [`docs/i18n.md`](../docs/i18n.md) |
| 脚本入口 | [`scripts/README.md`](../scripts/README.md) |
| VS Code 扩展 | [`packages/vscode/README.md`](../packages/vscode/README.md) |

## 加测试

```bash
make test                    # cargo test --workspace，再跑 pytest
cargo test -p ai-intervention-agent --test static_routes
cargo xtask contract verify  # 只跑一个场景：cargo xtask contract verify health
uv run pytest -q tests/test_your_feature.py
make ci                      # 推送前跑 CI 的各个 job
```

新行为应在它所在的地方加测试。Rust crate 的测试放在 `#[cfg(test)]` 模块和 `crates/<crate>/tests/`
里。HTTP 和 MCP 行为在 `contract/` 下有录制的场景。`tests/` 下的 pytest 文件检查留在 Rust 之外的
文件：样式表、页面模板、locale 文件、Markdown 页面、脚本和 VS Code 扩展。不变量与文档对照见
[`docs/contributor-guide-invariant-tests.md`](../docs/contributor-guide-invariant-tests.md)。

## 加翻译

用户可见文案在：

- Web UI：`src/ai_intervention_agent/static/locales/`
- VS Code：`packages/vscode/locales/`、`packages/vscode/l10n/`、`package.nls*.json`

`en`、`zh-CN`、`zh-TW`、`_pseudo` 须对齐。细节见 [`docs/i18n.md`](../docs/i18n.md)。改 locale 后跑
`node scripts/red_team_i18n_runtime.mjs`。

### 代码里的翻译 key

代码用到的每个 key 都必须在每个 locale 文件里存在，key 的 `{{name}}` 占位符必须和调用处一致。脚本读源码
文本，所以调用里的 key 必须是字符串字面量。

页面（Rust）里，key 是 `t` 调用的第一个参数。经由 translate seam 的调用把占位符的值作为可选的第二个
参数传入。图片规则里的调用把它们作为名称与值的配对传入：

```rust
seams.translate.t("status.loadFailed", None);
words.t("status.sizeLabelKB", &[("name", name), ("size", &number)]);
```

`crates/aiia-ui/src/i18n.rs` 里的 `I18n` 实现了 `crates/aiia-ui/src/seams.rs` 的 translate seam。

扩展（JavaScript 与 TypeScript）里，`packages/vscode/` 的 `t`、`_t`、`tl`、`hostT` 和 `__ncT` 调用
`packages/vscode/i18n.js` 的 `AIIA_I18N.t`。

检查项：

- `scripts/check_i18n_orphan_keys.py` 列出没有任何代码使用的 locale key，只警告，退出码为 0。
- `scripts/check_i18n_param_signatures.py --strict` 在调用传入的占位符名与 key 里的不一致时失败。
- `tests/test_i18n_used_keys_exist.py` 在代码用到某个 locale 文件里没有的 key 时失败。

新增包装 `t` 的辅助函数时，必须让这些脚本和测试认得它。把它的名字加进它们的调用模式，否则它的调用处
不再受检。

## PR 流程

1. 从 `main` 拉分支：`git checkout -b feat/<short-name>`
2. 跑 `make ci` 直到全绿，推到 fork 并开 PR
3. 按 [`PULL_REQUEST_TEMPLATE.md`](PULL_REQUEST_TEMPLATE.md) 填写
4. 自审你动过的主路径
5. 等 PR 上启动的 GitHub Actions 检查。`OSSF Scorecard` 只在 `main` 上跑，不在 PR 上跑。
   - `Dependency Review`：每个 PR 都跑
   - `Tests`：每个 PR 都跑，除非 PR 只改了 issue 模板或 `LICENSE`
   - `CodeQL`：每个 PR 都跑，除非 PR 只改了 Markdown、`docs/`、locale 文件、`.github/` 或 `LICENSE`
   - `VSCode Extension (Lint/Test)`：你改了 `packages/vscode/`、`scripts/` 里的两个 VS Code 脚本、`package.json` 或 `package-lock.json` 时才跑
   - `Workflow Lint`：你改了 `.github/workflows/` 时才跑
   - `RustSec Audit`：你改了 `Cargo.lock`、`.cargo/audit.toml` 或 `.github/workflows/rustsec-audit.yml` 时才跑
6. 维护者 review 通过后 squash 或 `--no-ff` merge

## 安全问题

不要开公开 issue。按 [`.github/SECURITY.zh-CN.md`](SECURITY.zh-CN.md) 报告。

## 提问渠道

- Bug → [bug_report.yml](https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml)
- Feature → [feature_request.yml](https://github.com/xiadengma/ai-intervention-agent/issues/new?template=feature_request.yml)
- 讨论 → [Discussions](https://github.com/xiadengma/ai-intervention-agent/discussions)

## 行为准则

参与即表示同意 [`.github/CODE_OF_CONDUCT.zh-CN.md`](CODE_OF_CONDUCT.zh-CN.md)。
