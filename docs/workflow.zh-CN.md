# Workflow

本页说明日常开发与发布流程。`TODO.md` 可能只在本地使用，可复用步骤放在 `docs/`。

## Web UI 冒烟测试

- `cargo run -p ai-intervention-agent -- web --port 8080 --prompt "Smoke test" --predefined-options "Yes|||No"`
  - 已构建的二进制用同样的参数：`ai-intervention-agent web --port 8080 --prompt "Smoke test"`。`ai-intervention-agent web --help` 列出全部参数。
- 打开（本机）：`http://127.0.0.1:8080`（局域网访问前先把 `network_security.bind_interface` 设成 `"0.0.0.0"`：`http://ai.local:8080` 或 `http://<局域网IP>:8080`，并用 `network_security.api_token` 登录）
- 页面是 WebAssembly。改了 `crates/aiia-ui*` 下的代码后，先跑 `cargo xtask build-ui`，再重新构建服务端：二进制内嵌 `build-ui` 写出的文件。`build-ui` 需要 `PATH` 上有 `wasm-bindgen`（版本与 `Cargo.lock` 锁定的一致的 CLI）和 `wasm-opt`，缺哪个会直接提示。
- VS Code 扩展（可选）：在设置里把 `ai-intervention-agent.serverUrl` 配成本机的地址（例如 `http://localhost:8080`）

## 提交前（本地 CI）

- 一键：`make ci` 跑 CI 工作流里的各个任务。`make help` 列出全部快捷命令。
- Rust，逐项检查：
  - `cargo fmt --all`（`--check` 只查）
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo clippy --workspace --exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown --lib -- -D warnings`：检查页面 crate，主机构建读不到它们的代码
  - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items`；页面 crate 再加上 `--exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown`，同样跑一遍
  - `cargo test --workspace`
- 契约回放（录制下来的 HTTP 与 MCP 行为；见 [`contributor-guide-invariant-tests.zh-CN.md`](contributor-guide-invariant-tests.zh-CN.md)）：
  - `cargo xtask contract verify` 会构建二进制，回放 `contract/scenarios/` 里的每个场景，并把应答与 `contract/golden/` 对比
  - `cargo xtask contract mcp-verify` 对 `contract/mcp/` 里的 MCP 场景做同样的事（`--slow` 加上要跑很多秒的场景）
  - `contract record` 与 `contract mcp-record` 需要 Python oracle 才能写新的 golden 文件，Python 产品移除后无法运行。已录制的文件保留，作为契约。
- 页面，改了 `crates/aiia-ui*` 下的代码后：
  - `cargo xtask build-ui` 写出页面文件，`cargo xtask size-gate` 在 Brotli 体积超过 430,000 字节时失败
  - `cargo xtask lottie-scan` 在遇到页面播放器画不出来的 Lottie 文件时失败
  - `cargo xtask e2e` 构建二进制并跑端到端测试（`e2e_session`、`e2e_state`、`e2e_stories`）
  - 在 macOS 上，若重建时出现 `rust-objcopy` / `libLLVM.dylib` 相关警告，在跑 `cargo xtask e2e`、`cargo xtask contract …` 或 `cargo build -p ai-intervention-agent` 之前，按[故障排查 §26](troubleshooting.zh-CN.md#26-cargo-xtask-build-ui-停在-the-wasm32-target-is-not-installed) 导出 `DYLD_FALLBACK_LIBRARY_PATH`。
- 保留下来的 Python 工具（检查、生成器和保留文件的测试）。`make` 快捷命令不会改写 `uv.lock`，因为 Makefile 设了 `UV_FROZEN`。直接跑 `uv sync` 和 `uv run` 可能更新它。改了依赖先跑 `make lock`。
  - `make install` ≡ `uv sync --frozen --all-groups`
  - `uv run ruff check .`（`--fix` 自动修）
  - `uv run ruff format .`（`--check` 只查）
  - `uv run ty check .`
  - `uv run pytest -q`
  - `uv run python scripts/minify_assets.py` 与 `uv run python scripts/precompress_static.py` 会在 `src/ai_intervention_agent/static/` 下的文件旁写出 `.min.*`、`.br`、`.gz` 副本。改了那里的 CSS 或 JS 后两个都要跑。pre-commit 钩子会检查副本是否最新。
  - `uv run python scripts/check_i18n_locale_parity.py`；`uv run python scripts/check_locales.py` 检查 VS Code 清单文案（`package.nls*.json`）与 Web UI / 扩展共用的 `aiia.*` key
  - `uv run python scripts/bump_version.py --check`
  - `make dependency-audit` ≡ `uv run --frozen python scripts/dependency_audit.py --gate local`，再跑 `cargo audit --no-yanked`，再跑 `uv run --frozen python scripts/yanked_crates.py`：前者审计 npm 锁文件（见 [`security/dependency-audit.md`](security/dependency-audit.md)），第二步查 `Cargo.lock` 的漏洞（用 `cargo install cargo-audit --locked` 安装；`.cargo/audit.toml` 列出已读过并接受的提示），第三步在锁定的 crates.io 版本已撤回或读不到时失败
- VS Code：`npm run vscode:check`（无头 Linux：`xvfb-run -a npm run vscode:check`；fnm：`fnm exec --using 24 -- npm run vscode:check`）
  - 会在 `packages/vscode/` 生成 `.vsix`（已 gitignore）。手动跑完后：`rm -f packages/vscode/*.vsix`
- 钩子：
  - `make install-hooks` ≡ `uv run --frozen pre-commit install --hook-type pre-commit --hook-type pre-push --hook-type commit-msg`。`commit-msg` 钩子会删掉提交说明里 AI 代理（Claude、Cursor、Codex、Copilot、aider 等）的 `Co-authored-by` 行，并拒绝作者或提交者本身是 AI 代理的提交；`pre-push` 钩子对还没推到任何远端的提交再查一遍。见[提交署名](../.github/CONTRIBUTING.zh-CN.md#提交署名)。
  - `make pre-commit` ≡ `uv run --frozen pre-commit run --all-files`

## 把提交推到 `main`

规则集 `main protect` 没有绕过名单，并要求 `Tests` workflow 的检查 `tools` 通过。`main` 只接收 `tools` 已在同一个提交上通过的提交，所以对新提交直接 `git push origin main` 会被拒绝。先让 workflow 在 `develop` 上跑。`test.yml` 监听 `develop` 和 `main`。

```sh
git push origin HEAD:develop    # 在这个提交上启动 Tests
gh run watch                    # 等 job `tools` 变绿
git push origin HEAD:main       # 同一个提交，检查已经在了
```

- 向 `main` 开拉取请求也行：检查在拉取请求上跑。
- 只改 `LICENSE` 或 `.github/ISSUE_TEMPLATE/` 下文件的提交不会启动 `Tests`（`paths-ignore`），`tools` 永远不会上报，`main` 会拒绝这个提交。同一个提交里再改一个别的文件。
- `develop` 可以留着。不想要就 `git push origin --delete develop`。
- 手动 workflow `Bump Version` 用本次运行的 token，把它的提交推到它所在的分支。在 `main` 上，规则集会拒绝这次推送。GitHub 不会为用这个 token 做的推送启动任何 workflow，所以这个提交在 `develop` 上也不会带 `tools` 检查。版本号在本机改，按发布清单来。

## 发布

`.github/workflows/release.yml` 把 Rust 二进制打成五个平台各一个 wheel，推送 tag 时发布。推送 tag 会再跑一遍 `Tests`，构建并冒烟测试这五个 wheel，然后发布。`gh workflow run release.yml --ref <branch>` 会跑除发布以外的全部步骤（见[不发布地试跑 workflow](release-recovery.zh-CN.md#不发布地试跑-workflow)）。按顺序的步骤见 [`release-checklist.md`](release-checklist.md)。简要如下：

- 先执行 `export UV_FROZEN=1`，整个升版本过程一直保留。设了它，`uv` 不会改写 `uv.lock`。不设的话，本机的 uv 配置若把某个包镜像设成默认索引，就会改写锁文件。
- 同步版本（参数不带 `v`）：`uv run python scripts/bump_version.py X.Y.Z`
  - 会改所有记录版本号的文件。`uv run python scripts/bump_version.py --check` 在其中某个文件不一致时失败。
- `git commit -m "<type>: <message>"`
- `git tag -a vX.Y.Z -m "vX.Y.Z"`
- push 前跑 `make release-check` ≡ `uv run --frozen python scripts/check_tag_push_safety.py`（对比本地与 `origin` 的 tag；未推送的 `v*.*.*` 达到 4 个则失败）
- `git push origin HEAD:develop`，等 job `tools` 在发布提交上变绿（见[把提交推到 `main`](#把提交推到-main)）
- `git push --follow-tags origin main`（检查失败则改为逐个 `git push origin vX.Y.Z`）
- 发布步骤失败时见 [`release-recovery.zh-CN.md`](release-recovery.zh-CN.md)。
