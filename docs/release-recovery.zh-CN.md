# Release 恢复手册

> **发布暂缓。** `.github/workflows/release.yml` 把 Rust 二进制打成 wheel 并发布，但它还没有在 GitHub 上跑过。第一次打 tag 之前，先手动跑一次（见[第一次打 tag 之前](#第一次打-tag-之前)）。`macos-x86_64` 与 `windows-x86_64` 两格在别处也没有跑过。版本号变更时仍然有效的步骤见 `workflow.zh-CN.md` 的[发布](workflow.zh-CN.md#发布)一节。

`v*.*.*` tag 推送触发 `.github/workflows/release.yml` 后，某个 job 失败或只发布了一部分时按本页操作。英文版：[`release-recovery.md`](release-recovery.md)。

`release.yml` 的 job，以及各自等待的前置 job：

1. **Tests (test.yml)**：不等任何 job。它调用整个 `Tests` workflow：fmt、clippy（本机目标、wasm32 目标和 Windows 目标）、rustdoc（本机目标和 wasm32 目标）、test、contract、ui、tools。
2. **ui**：不等任何 job。它不用缓存重新构建页面（`cargo xtask build-ui`、`size-gate`、`lottie-scan`），上传为 `release-page`。wheel 用这份页面，不用 `Tests` 那次运行里的。
3. **Wheel (linux-x86_64, linux-aarch64, macos-arm64, macos-x86_64, windows-x86_64)**：五格，每格等 `ui`。每格构建一个 wheel（Linux 两格在 `manylinux_2_28` 容器里，所以二进制只要求 glibc 2.28），装进新的虚拟环境，再跑 `packaging/pypi/smoke_wheel.py`：`--version`、`--print-config`、页面和它的 WebAssembly 文件，Windows 以外还有一个真实的 MCP 客户端。上传 `wheel-<平台>`。
4. **Build (wheels + VSIX)**：依赖 `Tests (test.yml)` 和全部五格。依次跑 `scripts/bump_version.py --check`、检查 `dist` 里恰好是这个包的五个 wheel 且版本等于 tag、`twine check`、`npm ci`、`cargo-audit audit`、`scripts/dependency_audit.py --gate release`，以及 `npm run vscode:check`（测试与 VSIX，在 `xvfb-run` 下）。上传 `dist` 与 `vsix`。
5. **Publish to PyPI (Trusted Publisher)**：依赖 Build。上传 `dist/*`，附带 attestation。
6. **Publish VSCode Extension to Open VSX**：依赖 Build，所以和 PyPI job 并行，不在它之后。`npx --yes ovsx@0.10.9 publish`（仅 Open VSX）。
7. **Create GitHub Release**：只依赖 PyPI job，不等 Open VSX。草稿、上传五个 wheel / VSIX 与 `ai-intervention-agent-<version>.sigstore.json`，核对 sha256 后发布。说明由两部分组成：`CHANGELOG.md` 里这个 tag 的段落（`scripts/release_notes.py`），后面接 GitHub 自动生成的说明（`--generate-notes`）。没有这个段落时，Release 只有自动生成的说明。

规则：PyPI 或 Open VSX 一旦接收某个版本号，该号即作废，不能重复上传。改为 bump 下一个 patch。

wheel 旁边没有源码包。没有 wheel 的平台（例如使用 musl libc 的 Linux）装不了这个发布：`pip` 和 `uvx` 会不加提示地跳过它，改装更早的 Python 发布 1.9.2，因为那个发布只有一个对所有平台都适用的 wheel。这要求 Python 3.11 或更新，发布 1.9.2 本身就是这个要求：更旧的 Python 会得到错误（pip 写「requires a different Python」，uv 写「No solution found when resolving dependencies」），什么也不装。指名要这个确切版本时会报错。两个命令都不会从源码构建。这样的平台上的用户用 `cargo install` 自己构建二进制（见 README）。

## 第一次打 tag 之前

只做一次。这个 workflow 还没有在 GitHub 上跑过，`macos-x86_64` 与 `windows-x86_64` 两格在别处也没有跑过。手动跑一次不会发布任何东西，因为发布 job 只在 tag 推送时运行。

```bash
gh workflow run release.yml --ref <branch>
gh run watch
```

全绿说明每个 wheel 都能构建、装进新的虚拟环境、启动并提供页面。某一格失败时，那一格的日志会指出停在哪一步。修好原因，推送，再跑一次。全绿之后，自己看一个 wheel：

```bash
gh run download <run-id> --name wheel-linux-x86_64 --dir wheel
uvx --from wheel/*.whl ai-intervention-agent --version
```

再看两个 macOS wheel 的文件名。它们在 Build job 的日志里（`ls -l dist` 那一行），也可以用 `gh run download <run-id> --name wheel-macos-arm64` 下载一个。wheel 集合检查对它们的部署目标（deployment target）不设限（`macosx_*_arm64`、`macosx_*_x86_64`），因为还没有一次 GitHub runner 上的运行显示过 runner 会给出哪一个。标成 `macosx_15_0` 的 wheel 装不进 macOS 14。本机为第一次检查构建的 wheel 是 `macosx_11_0_arm64`。全绿之后，把运行里看到的两个标签写进 `release.yml` 的 `build` job 里检查 wheel 集合那一步（`检查 wheel 的集合与版本`）的 `expected` 列表，也写进 `tests/test_wheel_recipe_and_matrix_agree.py`（它的标签表和示例文件名），然后删掉这一段。

## Tests、某个 Wheel 或 Build 失败（未跑任何 Publish）

**现象：** `Tests (test.yml)`、某个 `Wheel (...)` job 或 `Build (wheels + VSIX)` 红；PyPI、Open VSX、GitHub Release 为 skip；没有 Release。

**处理：** 先看红色 job 的日志。`gh run rerun <run-id> --failed` 重跑失败的 job，它们后面的 job 随之运行：原因在 runner 或网络时用它。冒烟测试失败时，每项检查打印一行，`ok` 或 `FAIL`。`FAIL` 且写着 `GET / answered 503`，说明 wheel 里没有页面：去看 `ui` job 和它的 `release-page` 制品。

原因在代码里时，在 `main` 修好后删 tag 再重打。这是安全的，因为没有发布任何东西。

```bash
gh run view <run-id> --log-failed | head -200
make ci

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

`Cargo.lock` 里有漏洞时，`cargo-audit audit` 会让 Build job 失败。把那个 crate 升上去（`cargo update -p <crate>`），再跑 `make ci`。不是漏洞的提示（不再维护、已撤回）不会让 job 失败。`.cargo/audit.toml` 列出了已读过并接受的两条提示，每条带理由。

## Build 成功，Publish 失败

**现象：** Build 绿；PyPI 和/或 Open VSX 红。GitHub Release 可能有也可能没有。

**处理：** 重跑之前，先看注册表里这个版本有什么。PyPI 和 Open VSX 都不会第二次接收同一个文件或同一个版本，删除之后也不行，而且 `release.yml` 不会跳过已经在那里的文件。重跑某个发布 job，只有在对应的注册表里还没有这个版本的任何东西时才有用。

```bash
curl -fsS https://pypi.org/pypi/ai-intervention-agent/X.Y.Z/json | jq -r '.urls[].filename'
curl -fsS -o /dev/null -w '%{http_code}\n' https://open-vsx.org/api/xiadengma/ai-intervention-agent/X.Y.Z
```

PyPI 为它已有的每个 wheel 列出一个文件名，一个都没有时回 404。Open VSX 在版本已在时回 200，不在时回 404。

如果 PyPI 的 job 红了，先看 PyPI 里有什么：

- **PyPI 一个 wheel 都没有**：job 在上传之前就停了。这是瞬时故障。重跑失败的 job：

  ```bash
  gh run rerun <run-id> --failed
  ```

  这会把每个红的 job 都重跑一遍，Open VSX 的也在内。只有 Open VSX 里同样什么都没有时才用它。Open VSX 回 200 时，单独重跑 PyPI 的 job（见下面的 **单独重跑一个 job**）。

- **PyPI 有五个 wheel 中的一部分**：这个版本号已作废，而且这一套不完整。重跑会以 `File already exists` 失败。在 PyPI 网页上撤回（yank）这个版本（管理项目，打开该版本，Options，Yank），`pip` 和 `uvx` 就会跳过它，继续用上一个完整的版本。然后 bump 下一个 patch，重新发布。
- **PyPI 有全部五个 wheel**：上传已经完成。不要重跑 `Publish to PyPI`。`Create GitHub Release` 等这个 job，所以没有启动。用 `gh release view vX.Y.Z` 查一下；查不到 Release 时，手动做一个（下一节的 **手动建 Release** 命令块）。

如果 Open VSX 的 job 红了，同一条规则适用于它的注册表。它不依赖 PyPI，所以 PyPI 的 job 可以是绿的：

- **Open VSX 回 404**：单独重跑那个 job（见下面的 **单独重跑一个 job**），或者手动发布（见下）。**回 200**：VSIX 已经在那里，不用再做什么。

**两个 job 都红了。** 先定 PyPI 的事，因为那里的部分上传会让这个版本号作废。PyPI 有五个 wheel 中的一部分时，按它的条目撤回（yank）这个版本，bump 下一个 patch，重新打 tag。不要重跑 Open VSX 的 job，也不要手动发旧 tag 的 VSIX：新 tag 会用新版本号再发一次 VSIX。其余两种情况，PyPI 按 PyPI 的条目处理，Open VSX 按 Open VSX 的条目处理。

**单独重跑一个 job。** `gh run rerun <run-id> --failed` 会重跑每个红的 job。要只跑一个，给它的 id（是 `databaseId`，不是 job 页面地址里的那个数字）：

```bash
gh run view <run-id> --json jobs --jq '.jobs[] | {name, databaseId}'
gh run rerun <run-id> --job <job-id>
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
gh attestation verify ./ai_intervention_agent-X.Y.Z-py3-none-manylinux_2_28_x86_64.whl \
  --repo XIADENGMA/ai-intervention-agent
gh attestation verify ./ai_intervention_agent-X.Y.Z-py3-none-manylinux_2_28_x86_64.whl \
  --bundle ./ai-intervention-agent-X.Y.Z.sigstore.json \
  --repo XIADENGMA/ai-intervention-agent \
  --signer-workflow XIADENGMA/ai-intervention-agent/.github/workflows/release.yml
```

旧版 Release 上 `gh release verify` 可能显示无 attestation，属正常。

## Tag 推送前清单

在 `git push v*.*.*` 前本地执行。`Tests` workflow 在提交推到 `main` 时运行，单推 tag 不会触发它。release 的第一个 job 会再调用它一次，它不绿就不发布任何东西，所以有问题的提交不会再到达 PyPI。但仍会留下一次红色的 `Release` 运行和一个要移动的 tag（v1.7.2 因 docs 检查未过，将 `36222a3` retag 到 `35f9671`），这份清单就是为了省掉这件事。

一次性安装：`make install-hooks`（`pre-commit install --hook-type pre-commit --hook-type pre-push`）。pre-push hook 会跑 `check_tag_push_safety.py`。绕过：`git push --no-verify`。

先执行 `export UV_FROZEN=1`，并在这个 shell 里一直保留。设了它，下面每个 `uv` 命令只读 `uv.lock`，不会写它。不设的话，本机的 uv 配置若把 PyPI 镜像设成默认索引，整份锁文件会被改写成镜像地址，`git add -A` 又会把这次改写带进发布提交。`pre-commit` 的 `check-uv-lock-is-public` hook 会拦下这样的提交。

```bash
git fetch --all --tags --prune
git checkout main
git pull --ff-only origin main
git status --short

make ci
cargo xtask contract mcp-verify --slow
make dependency-audit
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

# Rust crate：只把这一个 crate 在 Cargo.lock 里升上去。
cargo update -p <crate>
cargo audit --no-yanked
uv run --frozen python scripts/yanked_crates.py

# Python 开发工具：
env -u UV_FROZEN uv lock --default-index https://pypi.org/simple --upgrade-package <pkg>
uv sync --dev
uv run pytest -W error -q

make ci

git commit -m ":lock: security(deps): bump <pkg> ..."
git push origin main
uv run python scripts/bump_version.py X.Y.<Z+1>
```

安全相关的 Dependabot PR 会立即打开，需人工合并；常规版本更新按月检查。没有 workflow 自动合并 Dependabot PR。

## 相关入口

- `make release-check` / `make release-check-cve`：`scripts/check_tag_push_safety.py`（`--check-cve` 可选）
- `make dependency-audit`：先 npm audit，再 `cargo audit --no-yanked`，再 `scripts/yanked_crates.py`（需要 `cargo install cargo-audit --locked`）
- `scripts/bump_version.py`：版本同步；`[Unreleased]` 为空时警告；从 changelog 标题写 `CITATION.cff` `date-released`
- `scripts/release_notes.py`：打印 `CHANGELOG.md` 里成为 GitHub Release 页正文的那一段
- `packaging/pypi/`：wheel 的配方（`pyproject.toml`）、Linux 容器构建（`build_manylinux.sh`）和冒烟测试（`smoke_wheel.py`）
- [`docs/release-checklist.md`](release-checklist.md)：按顺序的发布步骤
