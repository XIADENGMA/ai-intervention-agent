# Workflow

本页说明日常开发与发布流程。`TODO.md` 可能只在本地使用，可复用步骤放在 `docs/`。

## Web UI 冒烟测试

- `uv run python scripts/manual_test.py --port 8080 --verbose --thread-timeout 0`
- 打开（本机）：`http://127.0.0.1:8080`（局域网访问前先把 `network_security.bind_interface` 设成 `"0.0.0.0"`：`http://ai.local:8080` 或 `http://<局域网IP>:8080`，并用 `network_security.api_token` 登录）
- VS Code 扩展（可选）：在设置里把 `ai-intervention-agent.serverUrl` 配成本机的地址（例如 `http://localhost:8080`）

## 提交前（本地 CI gate）

- 一键：`uv run python scripts/ci_gate.py`
  - 默认本地模式依次跑 `uv sync`（可能更新 `uv.lock`；下面的快捷命令不会）、`ruff format`、ruff、ty、i18n 与 locale 检查、品牌色检查、API 文档检查（`docs/api/` 和 `docs/api.zh-CN/`）、版本检查、minify、precompress、pytest，以及 i18n red-team 冒烟测试；确切顺序见 `scripts/ci_gate.py`
  - CI 模式（只检查）：`uv run python scripts/ci_gate.py --ci`（要统计覆盖率就加 `--with-coverage`；CI 工作流只在一个 Python 版本上这样跑）
  - 含 VS Code：`uv run python scripts/ci_gate.py --with-vscode`
  - 快捷命令（不会改写 `uv.lock`；改了依赖先跑 `make lock`）：
    - `make ci` ≡ `uv run --frozen python scripts/ci_gate.py`
    - `make coverage` ≡ `uv run --frozen python scripts/ci_gate.py --with-coverage`
    - `make vscode-check` ≡ `uv run --frozen python scripts/ci_gate.py --with-vscode`
    - `make help` 列出全部快捷命令
- 单项修复时用：
  - `uv run ruff check .`（`--fix` 自动修）
  - `uv run ruff format .`（`--check` 只查）
  - `uv run ty check .`
  - `uv run pytest -q`
  - `uv run python scripts/minify_assets.py`
  - `uv run python scripts/precompress_static.py`
  - `uv run python scripts/check_i18n_locale_parity.py`；`uv run python scripts/check_locales.py` 检查 VS Code 清单文案（`package.nls*.json`）与 Web UI / 扩展共用的 `aiia.*` key（`ci_gate.py` 两个都跑）
  - `uv run python scripts/bump_version.py --check --from-pyproject`
- VS Code：`npm run vscode:check`（无头 Linux：`xvfb-run -a npm run vscode:check`；fnm：`fnm exec --using v24.14.0 -- npm run vscode:check`）
  - 会在 `packages/vscode/` 生成 `.vsix`（已 gitignore）。`ci_gate.py --with-vscode` 前后会自动删。手动跑完后：`rm -f packages/vscode/*.vsix`

## 发布（tag 触发 `.github/workflows/release.yml`）

- 整个发布流程先执行 `export UV_FROZEN=1` 并一直保留：设了它，`uv` 不会改写 `uv.lock`（不设的话，本机的 uv 配置若把 PyPI 镜像设成默认索引，就会改写）。按顺序的步骤见 [`release-checklist.md`](release-checklist.md)。
- 同步版本（参数不带 `v`）：`uv run python scripts/bump_version.py X.Y.Z`
  - 会改 `pyproject.toml`、`uv.lock`、`package.json`、`package-lock.json`、`packages/vscode/package.json`、`.github/ISSUE_TEMPLATE/bug_report.yml`、`CITATION.cff`
  - `CITATION.cff` 的 `version` 和 `date-released` 来自 `CHANGELOG.md` 里 `## [X.Y.Z] - YYYY-MM-DD`（先把 `[Unreleased]` 改成这个版本标题；没有该标题则不动日期并在 stderr 提示）
  - 可选：`--ci-gate --with-vscode`
- `git commit -m "<type>: <message>"`
- `git tag -a vX.Y.Z -m "vX.Y.Z"`
- push 前跑 `make release-check`（对比本地与 `origin` 的 tag；未推送的 `v*.*.*` 达到 4 个则失败）
- `git push --follow-tags origin main`（检查失败则改为逐个 `git push origin vX.Y.Z`）
- 流水线失败：修复后 bump patch 再打 tag。不要对已出现在 PyPI / Open VSX 的版本 force-retag。见 [`release-recovery.md`](release-recovery.md)。

## 发布后验收

- GitHub Actions：`Tests`、`VSCode Extension (Lint/Test)`、`Release` 均为 Success（[Actions](https://github.com/XIADENGMA/ai-intervention-agent/actions)；`gh run list --limit 20`、`gh run watch <run-id> --exit-status`）
- PyPI：`ai-intervention-agent` 最新版为 `X.Y.Z`（[PyPI](https://pypi.org/project/ai-intervention-agent/)）
- Open VSX：`xiadengma.ai-intervention-agent` 为 `X.Y.Z`（[Open VSX](https://open-vsx.org/extension/xiadengma/ai-intervention-agent)）
- GitHub Releases：对应 tag 含 `.whl`、`.tar.gz`、`.vsix`（`gh release view vX.Y.Z`）
