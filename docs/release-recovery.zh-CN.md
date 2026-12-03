# Release 恢复手册

> **发布暂缓。** 本页描述 Python 包的发布流程。没有工作流发布 Rust 二进制，`.github/workflows/release.yml` 仍然描述 Python 发布。本页作为该流程的记录保留，其中有些命令需要 Python 产品，而切换完成后它会被移除。版本号变更时仍然有效的步骤见 `workflow.zh-CN.md` 的[发布](workflow.zh-CN.md#发布)一节。

`v*.*.*` tag 推送触发 `.github/workflows/release.yml` 后，某个 job 失败或只发布了一部分时按本页操作。英文版：[`release-recovery.md`](release-recovery.md)。

`release.yml` 的 job，以及各自等待的前置 job：

1. **Build (sdist + wheel)**：依次跑 `scripts/bump_version.py --check`、`scripts/ci_gate.py --ci --skip-version-check`、`uv build`、`twine check`、`npm ci`、`scripts/dependency_audit.py --gate release`，以及 `npm run vscode:check`（测试与 VSIX，在 `xvfb-run` 下）。上传 `dist` 与 `vsix`。
2. **Publish to PyPI (Trusted Publisher)**：依赖 Build。上传 `dist/*`，附带 attestation。
3. **Publish VSCode Extension to Open VSX**：依赖 Build，所以和 PyPI job 并行，不在它之后。`npx --yes ovsx@0.10.9 publish`（仅 Open VSX）。
4. **Create GitHub Release**：只依赖 PyPI job，不等 Open VSX。草稿、上传 sdist / wheel / VSIX 与 `ai-intervention-agent-<version>.sigstore.json`，核对 sha256 后发布。说明由两部分组成：`CHANGELOG.md` 里这个 tag 的段落（`scripts/release_notes.py`），后面接 GitHub 自动生成的说明（`--generate-notes`）。没有这个段落时，Release 只有自动生成的说明。

规则：PyPI 或 Open VSX 一旦接收某个版本号，该号即作废，不能重复上传。改为 bump 下一个 patch。

## Build job 失败（未跑任何 Publish）

**现象：** `Build (sdist + wheel)` 红；PyPI、Open VSX、GitHub Release 为 skip；没有 Release。

**处理：** 在 `main` 修好后删 tag 再重打是安全的。

```bash
gh run view <run-id> --log-failed | head -200
uv run python scripts/ci_gate.py

git checkout main
# 提交修复
git push origin main

git push --delete origin vX.Y.Z
git tag -d vX.Y.Z

git tag -a vX.Y.Z -m "release vX.Y.Z (retry after CI fix)"

uv run python scripts/check_tag_push_safety.py
# 可选：make release-check-cve（--check-cve）

git push origin vX.Y.Z
```

## Build 成功，Publish 失败

**现象：** Build 绿；PyPI 和/或 Open VSX 红。GitHub Release 可能有也可能没有。

**处理：** PyPI 已有该版本时不能复用版本号。

**瞬时故障**：只重跑失败 job：

```bash
gh run rerun <run-id> --failed
```

**手动发 Open VSX**（无法重跑时）：

```bash
gh run download <run-id> --name vsix --dir vsix
npx --yes ovsx@0.10.9 verify-pat xiadengma -p "$OVSX_TOKEN"
npx --yes ovsx@0.10.9 publish -p "$OVSX_TOKEN" vsix/*.vsix
```

`OVSX_TOKEN` 放你自己的 Open VSX token。CI 从仓库 secret `OPEN_VSX_TOKEN` 读取它。

**VSIX 本身有问题（非瞬时）**：要么只在 PyPI 发并在 `CHANGELOG.md` 写明 VSIX 缺口，要么 bump 下一 patch、修扩展、重新打 tag。Open VSX `displayName` 与 ovsx 版本见 [`docs/troubleshooting.zh-CN.md`](troubleshooting.zh-CN.md)。

## Publish 全绿，Create GitHub Release 失败

**现象：** PyPI 绿；`Create GitHub Release` 红。Open VSX 可能绿、红或还在跑，因为这个 job 不等它。

**处理：** 重跑该 job；不会再发 PyPI / Open VSX。第一步会查看此 tag 的 Release 状态。

`release.yml` 里步骤名为中文，行为如下：

- 已有草稿：删掉（`gh release delete vX.Y.Z --yes`）再重跑。
- 证明或 bundle 核对失败：直接重跑（尚未发布）。
- 上传或发布前核对失败：删草稿后重跑。
- 发布后清理失败：重跑（跳过证明与发布）。

**手动建 Release**（不能重跑时）：

```bash
gh run download <run-id> --name dist --dir dist
gh run download <run-id> --name vsix --dir vsix

uv run python scripts/release_notes.py vX.Y.Z > release-notes.md
gh release create vX.Y.Z --verify-tag --title vX.Y.Z \
  --notes-file release-notes.md --generate-notes \
  dist/* vsix/*.vsix
```

`release_notes.py` 退出码为 1 时，说明这个 tag 在 `CHANGELOG.md` 里没有可用的段落。去掉第一行和 `--notes-file release-notes.md`。

打开 release immutability 时须一次传齐所有文件。手工 Release 没有 CI 生成的 `ai-intervention-agent-<version>.sigstore.json`。

## Release immutability

仓库设置 **Enable release immutability**（Settings → Releases）后，已发布的 Release 锁定 tag 与 asset。job 先建草稿、传齐文件、核对名称与 sha256，再发布。对已发布的 immutable Release 不要用 `--clobber` 重传。

用 `gh` 核对下载：

```bash
gh release verify vX.Y.Z --repo XIADENGMA/ai-intervention-agent
gh attestation verify ./ai_intervention_agent-X.Y.Z-py3-none-any.whl \
  --repo XIADENGMA/ai-intervention-agent
gh attestation verify ./ai_intervention_agent-X.Y.Z-py3-none-any.whl \
  --bundle ./ai-intervention-agent-X.Y.Z.sigstore.json \
  --repo XIADENGMA/ai-intervention-agent \
  --signer-workflow XIADENGMA/ai-intervention-agent/.github/workflows/release.yml
```

旧版 Release 上 `gh release verify` 可能显示无 attestation，属正常。

## Tag 推送前清单

在 `git push v*.*.*` 前本地执行。`Tests` workflow 在提交推到 `main` 时运行，单推 tag 不会触发它。提交和 tag 一起推时，`Tests` 与 `Release` 同时启动，`Tests` 失败会留下一个 CI 红的 tag（v1.7.2 因 docs 检查未过，将 `36222a3` retag 到 `35f9671`）。

一次性安装：`make install-hooks`（`pre-commit install --hook-type pre-commit --hook-type pre-push`）。pre-push hook 会跑 `check_tag_push_safety.py`。绕过：`git push --no-verify`。

先执行 `export UV_FROZEN=1`，并在这个 shell 里一直保留。设了它，下面每个 `uv` 命令只读 `uv.lock`，不会写它。不设的话，本机的 uv 配置若把 PyPI 镜像设成默认索引，整份锁文件会被改写成镜像地址，`git add -A` 又会把这次改写带进发布提交。`pre-commit` 的 `check-uv-lock-is-public` hook 会拦下这样的提交。

```bash
git fetch --all --tags --prune
git checkout main
git pull --ff-only origin main
git status --short

uv run ruff check .
uv run ruff format --check .
uv run ty check .

uv run python scripts/generate_docs.py --lang en --check
uv run python scripts/generate_docs.py --lang zh-CN --check

uv run pytest -q
env -u UV_FROZEN uv lock --check --default-index https://pypi.org/simple   # --check 不接受冻结；指定公共索引，镜像才不会让锁文件显得过期

uv run python scripts/check_tag_push_safety.py
make release-check-cve   # 可选 CVE 闸门

rg -n -A1 '^## \[Unreleased\]' CHANGELOG.md | head -5

uv run python scripts/bump_version.py X.Y.Z

git add -A
pre-commit run --all-files
git commit -m ":bookmark: chore(release): vX.Y.Z"

git tag -a vX.Y.Z -m "vX.Y.Z: 摘要"

git log --oneline -1 vX.Y.Z
git show vX.Y.Z --stat | head -30

git push --follow-tags origin main

gh run watch
```

### Retag 窗口

仅在 PyPI / Open VSX 均未发布成功、GitHub Release 未**正式发布**（草稿可删）、且距错误 push 不足 **30 分钟** 时，force-retag 才安全。v1.6.3、v1.7.2 均曾这样做。

```bash
git checkout main
# 修复、提交、push

git tag -d vX.Y.Z
git push origin :refs/tags/vX.Y.Z

git tag -a vX.Y.Z -m "vX.Y.Z: 摘要（30 分钟内 retag，未发布）"

git push origin vX.Y.Z
gh run watch
```

超过 **30 分钟** 或任一 Publish 已成功，则 bump patch，在 `CHANGELOG.md` 记录被跳过的版本。

## 安全依赖发布

这里只有 `uv lock` 会写 `uv.lock`。`env -u UV_FROZEN` 为它解除冻结，`--default-index` 不让 PyPI 镜像地址写进文件。

```bash
gh api repos/$OWNER/$REPO/dependabot/alerts --jq \
  '.[] | select(.state == "open") | {pkg: .security_vulnerability.package.name, severity: .security_vulnerability.severity, ghsa: .security_advisory.ghsa_id}'

env -u UV_FROZEN uv lock --default-index https://pypi.org/simple --upgrade-package <pkg>
uv sync --dev
uv run pytest -W error -q
uv run python scripts/ci_gate.py

git commit -m ":lock: security(deps): bump <pkg> ..."
git push origin main
uv run python scripts/bump_version.py X.Y.<Z+1>
```

安全相关的 Dependabot PR 会立即打开，需人工合并；常规版本更新按月检查。没有 workflow 自动合并 Dependabot PR。

## 相关入口

- `make release-check` / `make release-check-cve`：`scripts/check_tag_push_safety.py`（`--check-cve` 可选）
- `scripts/bump_version.py`：版本同步；`[Unreleased]` 为空时警告；从 changelog 标题写 `CITATION.cff` `date-released`
- `scripts/release_notes.py`：打印 `CHANGELOG.md` 里成为 GitHub Release 页正文的那一段
- [`docs/release-checklist.md`](release-checklist.md)：按顺序的发布步骤
