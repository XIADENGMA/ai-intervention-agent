# User-facing statements that the cutover makes false

348 statements in 29 documents of the brief. 105 more in 12 documents outside it (the contributor files of `.github/`, `scripts/README.md` and `tools/ui-dev/README.md`).

`CHANGELOG.md` is left out on purpose. Its old entries name Python files and stay as they are.

These documents of the brief have no false statement: `docs/product.md`, `docs/product.zh-CN.md`, `packages/vscode/README.md`, `packages/vscode/README.zh-CN.md`.

A statement is one line. A line is listed when it names a file that `files.tsv` removes, a test that `tests.tsv` drops, or a thing that a rule of `docs-rules.tsv` covers. The last column says what to write instead. `tools/cutover/run.py docs` rebuilds this file, so rerun it after a document or a table changes.

## Count by document

| Document | Statements |
| --- | ---: |
| `README.md` | 13 |
| `README.zh-CN.md` | 13 |
| `docs/README.md` | 2 |
| `docs/README.zh-CN.md` | 2 |
| `docs/architecture.md` | 5 |
| `docs/architecture.zh-CN.md` | 5 |
| `docs/configuration.md` | 14 |
| `docs/configuration.zh-CN.md` | 15 |
| `docs/contributor-guide-invariant-tests.md` | 24 |
| `docs/contributor-guide-invariant-tests.zh-CN.md` | 23 |
| `docs/deployment.md` | 18 |
| `docs/deployment.zh-CN.md` | 18 |
| `docs/i18n.md` | 17 |
| `docs/mcp_tools.md` | 1 |
| `docs/mcp_tools.zh-CN.md` | 1 |
| `docs/noise-levels.md` | 2 |
| `docs/noise-levels.zh-CN.md` | 2 |
| `docs/observability/README.md` | 4 |
| `docs/observability/README.zh-CN.md` | 4 |
| `docs/performance.md` | 39 |
| `docs/performance.zh-CN.md` | 37 |
| `docs/release-checklist.md` | 7 |
| `docs/release-recovery.md` | 18 |
| `docs/release-recovery.zh-CN.md` | 18 |
| `docs/security/dependency-audit.md` | 10 |
| `docs/troubleshooting.md` | 4 |
| `docs/troubleshooting.zh-CN.md` | 4 |
| `docs/workflow.md` | 14 |
| `docs/workflow.zh-CN.md` | 14 |
| `.github/CONTRIBUTING.md` | 20 |
| `.github/CONTRIBUTING.zh-CN.md` | 20 |
| `.github/ISSUE_TEMPLATE/bug_report.yml` | 7 |
| `.github/ISSUE_TEMPLATE/feature_request.yml` | 1 |
| `.github/PULL_REQUEST_TEMPLATE.md` | 6 |
| `.github/PULL_REQUEST_TEMPLATE.zh-CN.md` | 6 |
| `.github/SECURITY.md` | 4 |
| `.github/SECURITY.zh-CN.md` | 4 |
| `.github/SUPPORT.md` | 2 |
| `.github/SUPPORT.zh-CN.md` | 2 |
| `scripts/README.md` | 30 |
| `tools/ui-dev/README.md` | 3 |

## Documents of the brief

### `README.md`

13 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 16 | `<a href="https://pypi.org/project/ai-intervention-agent/">` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 17 | `<img src="https://img.shields.io/pypi/v/ai-intervention-agent?style=flat-square&logo=pypi&logoColor=white&label=PyPI" alt="PyPI" />` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 22 | `<a href="https://www.python.org/downloads/">` | Remove the Python requirement from install text. Keep it in contributor text only for the tools that stay. |
| 23 | `<img src="https://img.shields.io/badge/Python-3.11%2B-3776AB?style=flat-square&logo=python&logoColor=white" alt="Python 3.11+" />` | Remove the Python requirement from install text. Keep it in contributor text only for the tools that stay. |
| 58 | ``Point your AI tool at the MCP server via `uvx` (installs and runs the latest version automatically):`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 64 | `"command": "uvx",` | Set `command` to the path of the `ai-intervention-agent` binary and drop the `args` entry. |
| 99 | ``Install the package (needs Python 3.11 or newer; remember to `pip install --upgrade ai-intervention-agent` periodically):`` | Remove the pip route. There is no PyPI package. Remove the Python requirement from install text. Keep it in contributor text only for the tools that stay. |
| 102 | `pip install ai-intervention-agent` | Remove the pip route. There is no PyPI package. |
| 135 | `` - command: `uvx` `` | Set `command` to the path of the `ai-intervention-agent` binary and drop the `args` entry. |
| 223 | ``One MCP stdio server per IDE window exposes `interactive_feedback`. A shared Flask process serves the Web UI and SSE event bus; a task queue drives notifications. The VS Code extension embeds the same UI in the sidebar.`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 261 | `uvx ai-intervention-agent` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 276 | ``- API reference: [`docs/api/index.md`](https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/api/index.md)`` | `docs/api/index.md` is removed. Drop the mention. |
| 303 | ``The `interactive_feedback` tool surface builds on [`noopstudios/interactive-feedback-mcp`](https://github.com/noopstudios/interactive-feedback-mcp) and [`poliva/interactive-feedback-mcp`](https://github.com/poliva/interactive-feedback-mcp). Copyright notices remain in [`LICENSE`](https://github.c...`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |

### `README.zh-CN.md`

13 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 16 | `<a href="https://pypi.org/project/ai-intervention-agent/">` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 17 | `<img src="https://img.shields.io/pypi/v/ai-intervention-agent?style=flat-square&logo=pypi&logoColor=white&label=PyPI" alt="PyPI" />` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 22 | `<a href="https://www.python.org/downloads/">` | Remove the Python requirement from install text. Keep it in contributor text only for the tools that stay. |
| 23 | `<img src="https://img.shields.io/badge/Python-3.11%2B-3776AB?style=flat-square&logo=python&logoColor=white" alt="Python 3.11+" />` | Remove the Python requirement from install text. Keep it in contributor text only for the tools that stay. |
| 58 | ``在你的 AI 工具中通过 `uvx` 启动 MCP 服务（自动安装并运行最新版本）：`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 64 | `"command": "uvx",` | Set `command` to the path of the `ai-intervention-agent` binary and drop the `args` entry. |
| 99 | ``先手动安装该包（需要 Python 3.11 及以上；请记得定期执行 `pip install --upgrade ai-intervention-agent` 获取更新）：`` | Remove the pip route. There is no PyPI package. Remove the Python requirement from install text. Keep it in contributor text only for the tools that stay. |
| 102 | `pip install ai-intervention-agent` | Remove the pip route. There is no PyPI package. |
| 135 | `` - command: `uvx` `` | Set `command` to the path of the `ai-intervention-agent` binary and drop the `args` entry. |
| 222 | ``每个 IDE 窗口各有一个 MCP stdio 服务，暴露 `interactive_feedback`；共享的 Flask 进程提供 Web UI 与 SSE 事件总线；任务队列驱动通知。VS Code 扩展在侧边栏嵌入同一套界面。`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 260 | `uvx ai-intervention-agent` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 275 | ``- API 文档：[`docs/api.zh-CN/index.md`](docs/api.zh-CN/index.md)`` | `docs/api.zh-CN/index.md` is removed. Drop the mention. |
| 302 | `` `interactive_feedback` 工具形态源自 [`noopstudios/interactive-feedback-mcp`](https://github.com/noopstudios/interactive-feedback-mcp) 与 [`poliva/interactive-feedback-mcp`](https://github.com/poliva/interactive-feedback-mcp)。版权声明见 [`LICENSE`](LICENSE)。当前维护者：[@xiadengma](https://github.com/xiadengma)（PyP... `` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |

### `docs/README.md`

2 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 11 | ``- [`deployment.md`](deployment.md) · [`zh-CN`](deployment.zh-CN.md): run it on a desktop, or behind a WSGI server or reverse proxy. Includes SSE buffering and the single-worker queue limit.`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 29 | ``- [`api/index.md`](api/index.md) · [`api.zh-CN/index.md`](api.zh-CN/index.md): the Python module reference, generated from the source. Run `make docs` to regenerate both trees. Run `make docs-check` to find drift.`` | `api/index.md` is removed. Drop the mention. `api.zh-CN/index.md` is removed. Drop the mention. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |

### `docs/README.zh-CN.md`

2 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 11 | ``- [`deployment.zh-CN.md`](deployment.zh-CN.md) · [`en`](deployment.md)：在桌面上运行，或放在 WSGI 服务器、反向代理后面。含 SSE 缓冲要求和单 worker 队列限制。`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 29 | ``- [`api.zh-CN/index.md`](api.zh-CN/index.md) · [`api/index.md`](api/index.md)：由源码生成的 Python 模块参考。重新生成中英两份：`make docs`；检查是否漂移：`make docs-check`。`` | `api.zh-CN/index.md` is removed. Drop the mention. `api/index.md` is removed. Drop the mention. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |

### `docs/architecture.md`

5 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 22 | `B2[Flask web server<br/>/api/* + SSE bus]` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 55 | ``Web UI subprocess holds the `TaskQueue` (`task_queue.py`, RW lock) and serves`` | `task_queue.py` is removed. Name `crates/ai-intervention-agent/src/tasks/queue.rs` instead. |
| 83 | `` `test_feat_sse_cross_language_schema_r297.py`, `` | `test_feat_sse_cross_language_schema_r297.py` goes. Name `contract/vectors/ui_wire.json` instead. |
| 84 | `` `test_feat_perf_baseline_const_r296.py`. More invariants: `` | `test_feat_perf_baseline_const_r296.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 100 | `participant AIIA as Web UI subprocess<br/>(Flask + SSE)` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |

### `docs/architecture.zh-CN.md`

5 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 21 | `B2[Flask web server<br/>/api/* + SSE bus]` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 52 | `` `TaskQueue`（`task_queue.py`，读写锁），并提供 HTTP 与 SSE（`/api/events`： `` | `task_queue.py` is removed. Name `crates/ai-intervention-agent/src/tasks/queue.rs` instead. |
| 75 | ``测试锁定的时序与 SSE schema：`test_feat_sse_cross_language_schema_r297.py`、`` | `test_feat_sse_cross_language_schema_r297.py` goes. Name `contract/vectors/ui_wire.json` instead. |
| 76 | `` `test_feat_perf_baseline_const_r296.py`。更多不变量见 `` | `test_feat_perf_baseline_const_r296.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 91 | `participant AIIA as Web UI 子进程<br/>(Flask + SSE)` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |

### `docs/configuration.md`

14 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 19 | ``\| 4   \| `UVX_PROJECT` env (legacy)                  \| Forced **user** \| Set by some uvx runners; back-compat                                                                                                                            \|`` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 20 | ``\| 5   \| Auto-detected isolated runtime              \| **user**        \| `sys.executable` is in `~/.local/share/uv/tools/…` / `~/.local/share/pipx/venvs/…` / `~/.cache/uv/builds-…` / module is under `site-packages` / `dist-packages` \|`` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 21 | ``\| 6   \| Repo-checkout heuristic                     \| **dev**         \| `server.py` next to `config_manager.py`, `pyproject.toml` two directories above it (the repo root), AND your shell `cwd` is inside the repo                     \|`` | `server.py` is removed. Name `crates/ai-intervention-agent/src/mcp/server.rs` instead. Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 48 | `` `PIPX_LOCAL_VENVS` also count: the agent treats the run as installed when `sys.executable` `` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 51 | ``#### uvx / `uv tool install` / pipx mode (recommended for end users)`` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 55 | ``- `~/.local/share/uv/tools/<name>/`, `~/.local/share/pipx/venvs/<name>/`, and`` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 56 | `` `~/.cache/uv/builds-…` are all detected automatically. You do not need to set `` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 107 | ``Web server mode is not env-controlled. Local desktop use still goes through `WebFeedbackUI.run()`.`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 108 | ``For a long-running or remote setup, start `ai_intervention_agent.web_ui_wsgi:create_app` with a WSGI`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 124 | `uvx ai-intervention-agent` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 219 | `` `*_USER_MODE`, `UVX_PROJECT`). See the [lookup table](#config-file-location--lookup-order) above. `` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 239 | `answers with a short page that says how to switch it on and links to the [API docs](api/index.md).` | `api/index.md` is removed. Drop the mention. |
| 376 | ``\| `debug`                \| boolean \| `false`     \| **Currently has no effect**: the value is validated, but nothing reads it. The Web UI never runs in Flask debug mode, whatever this is set to; for more logs raise `log_level`. The notification module has its own `debug` under `[notification]` \|`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 394 | ``\| `trusted_hosts`          \| string[] \| `[]`           \| Extra concrete HTTP `Host` header values to accept (Flask `TRUSTED_HOSTS`). The Web UI already trusts `localhost`, `127.0.0.1`, `::1`, a concrete `bind_interface`, `mdns.hostname` and the host of `web_ui.external_base_url`. When `bind_inter...`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |

### `docs/configuration.zh-CN.md`

15 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 21 | ``\| 4   \| `UVX_PROJECT` 环境变量（旧）                 \| 强制 **user**    \| 部分老 uvx runner 会注入；保留向后兼容                                                                                                                  \|`` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 22 | ``\| 5   \| 自动检测的隔离运行时                         \| **user**         \| `sys.executable` 位于 `~/.local/share/uv/tools/…` / `~/.local/share/pipx/venvs/…` / `~/.cache/uv/builds-…` 或模块位于 `site-packages` / `dist-packages` \|`` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 23 | ``\| 6   \| 仓库 checkout 启发式                         \| **dev**          \| `server.py` 与 `config_manager.py` 在同一目录，`pyproject.toml` 在它上两级（仓库根目录），**且**当前 shell `cwd` 在仓库内 \|`` | `server.py` is removed. Name `crates/ai-intervention-agent/src/mcp/server.rs` instead. Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 47 | ``即使你修改过这些工具的默认安装目录，只要 `sys.executable` 在它们下面，程序`` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 50 | ``#### uvx / `uv tool install` / pipx 模式（推荐给普通用户）`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 54 | ``- `~/.local/share/uv/tools/<name>/`、`~/.local/share/pipx/venvs/<name>/`、`` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 55 | `` `~/.cache/uv/builds-…` 都会自动识别，不需要设置任何环境变量。 `` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 103 | ``为方便 `uvx`、Docker、systemd 等「难以直接修改 `config.toml`」的运行场景，`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 113 | ``Web 服务的运行方式不由环境变量控制。本地桌面使用时，仍然是 `WebFeedbackUI.run()`；需要长期运行或远程访问时，`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 114 | ``请按 [`deployment.zh-CN.md`](deployment.zh-CN.md) 用 WSGI 服务器启动`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 115 | `` `ai_intervention_agent.web_ui_wsgi:create_app`。 `` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 130 | `uvx ai-intervention-agent` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 211 | `` `*_USER_MODE`、`UVX_PROJECT`），详见上面的查找顺序表格。 `` | Rewrite the config directory mode rule for the binary. `docs/rust-rewrite/api/config.md` maps it to `config/paths.rs`. |
| 227 | `写明怎么打开，并链到 [API 文档](api.zh-CN/index.md)。**Web UI 进程启动时读一次**。这个进程继承启动它的` | `api.zh-CN/index.md` is removed. Drop the mention. |
| 346 | ``\| `debug`                \| boolean \| `false`     \| **目前未生效**：值会被校验，但没有任何地方读取它。Web UI 从不以 Flask 调试模式运行，与本项的值无关；想要更多日志请调高 `log_level`。通知模块另有自己的 `[notification]` 下的 `debug` \|`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |

### `docs/contributor-guide-invariant-tests.md`

24 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 8 | `> **What this guide is not.** A general testing tutorial. For day-to-day pytest` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 22 | ``names that appear in `src/ai_intervention_agent/web_ui_routes/system.py`.`` | `src/ai_intervention_agent/web_ui_routes/system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 23 | `Renaming a metric in Python otherwise breaks imported Grafana panels with no` | Replace the Python mention with the Rust equivalent, or drop it. |
| 29 | ``- `scripts/smoke_test_r50.py` `needed` must list every scalar field in the`` | `scripts/smoke_test_r50.py` is removed. Name `cargo xtask contract verify sse` instead. |
| 30 | `` `SSEBusStatsSnapshot` TypedDict in `web_ui_routes/task.py`, so production smoke checks do `` | `web_ui_routes/task.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/tasks/`, `crates/ai-intervention-agent/src/web/routes/events.rs` instead. |
| 43 | `and Python often slips review. A positive integer bound on a config field` | Replace the Python mention with the Rust equivalent, or drop it. |
| 61 | `` **Example:** `tests/test_notification_manager_console_noise_invariant_r216.py` `` | `tests/test_notification_manager_console_noise_invariant_r216.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 62 | ``requires zero `console.log(` calls in `notification-manager.js` (use`` | `notification-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 89 | ``**Example:** `tests/test_sse_event_schemas_r198.py` walks `src/ai_intervention_agent/**/*.py`,`` | `tests/test_sse_event_schemas_r198.py` goes. Name `contract/vectors/tasks_schemas.json` instead. |
| 91 | ``and requires each literal in `EVENT_SCHEMAS` inside `sse_event_schemas.py`.`` | `sse_event_schemas.py` is removed. Name `crates/ai-intervention-agent/src/tasks/schemas.rs` instead. |
| 122 | `` `uid`, panel count, unique titles, and `aiia_*` metric presence in `system.py`. `` | `system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 230 | ``6. Run `uv run pytest path/to/your/test_file.py` on a clean tree.`` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 245 | ``\| `tests/test_notification_manager_console_noise_invariant_r216.py` \| `notification-manager.js` has no `console.log(` calls and keeps at least 20 `console.debug(` calls. \|`` | `tests/test_notification_manager_console_noise_invariant_r216.py` goes. No Rust test or scenario locks it yet. Drop the mention. `notification-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 246 | ``\| `tests/test_static_js_console_log_demotion_invariant_r217.py` \| Listed project JS files keep `console.log(` at zero. \|`` | `tests/test_static_js_console_log_demotion_invariant_r217.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 252 | ``\| `tests/test_sse_event_schemas_r198.py` \| Every `_sse_bus.emit` literal is listed in `EVENT_SCHEMAS`. \|`` | `tests/test_sse_event_schemas_r198.py` goes. Name `contract/vectors/tasks_schemas.json` instead. |
| 258 | ``\| `tests/test_grafana_dashboard_invariant_r220.py` \| Overview Grafana JSON matches `system.py` metric names and layout rules. \|`` | `system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 271 | ``\| `tests/test_smoke_test_r50_field_drift_invariant_r215.py` \| `smoke_test_r50.py` `needed` matches the scalar fields of `SSEBusStatsSnapshot`. \|`` | `tests/test_smoke_test_r50_field_drift_invariant_r215.py` goes. No Rust test or scenario locks it yet. Drop the mention. `smoke_test_r50.py` is removed. Name `cargo xtask contract verify sse` instead. |
| 283 | ``\| `tests/test_outward_text_uses_american_spelling.py` \| Docs, templates, scripts, and Python sources use one (American) spelling. \|`` | Replace the Python mention with the Rust equivalent, or drop it. |
| 298 | ``\| `tests/test_tool_definition_is_for_the_model_r873.py` \| MCP tool description text is written for the model, not operators only. \|`` | `tests/test_tool_definition_is_for_the_model_r873.py` goes. Name `contract/mcp/mcp_tools_list.json` instead. |
| 299 | ``\| `tests/test_log_lines_carry_lengths_not_text_r832.py` \| Log lines record payload lengths, not raw user text. \|`` | `tests/test_log_lines_carry_lengths_not_text_r832.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 305 | ``\| `tests/test_decorative_svgs_aria_hidden_invariant_r230.py` \| Decorative SVGs in `web_ui.html` carry `aria-hidden="true"` and `focusable="false"`. \|`` | `tests/test_decorative_svgs_aria_hidden_invariant_r230.py` goes. Name `contract/vectors/pages_templates.json` instead. |
| 312 | ``\| `tests/test_stale_precompressed_fallback_r710.py` \| Stale `.br` or `.gz` siblings are not served when the source is newer. \|`` | `tests/test_stale_precompressed_fallback_r710.py` goes. Name `contract/vectors/assets_http.json` instead. |
| 314 | ``\| `tests/test_i18n_dynamic_content_guard_r709.py` \| `translateDOM` does not overwrite text that JS wrote (task prompt, placeholders, status lines). \|`` | `tests/test_i18n_dynamic_content_guard_r709.py` goes. Name `contract/vectors/ui_i18n.json` instead. |
| 326 | ``- [`docs/workflow.md`](workflow.md): local dev, pytest layout, and review habits.`` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |

### `docs/contributor-guide-invariant-tests.zh-CN.md`

23 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 7 | ``> **本文不是什么。** 通用测试入门。日常 pytest 习惯见 [`docs/workflow.md`](workflow.md)`` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 20 | ``必须出现在 `src/ai_intervention_agent/web_ui_routes/system.py` 中；否则在`` | `src/ai_intervention_agent/web_ui_routes/system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 21 | `Python 里改名会让 Grafana 面板悄悄失效。` | Replace the Python mention with the Rust equivalent, or drop it. |
| 25 | ``- `scripts/smoke_test_r50.py` 的 `needed` 必须列出 `web_ui_routes/task.py` 里`` | `scripts/smoke_test_r50.py` is removed. Name `cargo xtask contract verify sse` instead. `web_ui_routes/task.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/tasks/`, `crates/ai-intervention-agent/src/web/routes/events.rs` instead. |
| 36 | `2. **评审能否可靠抓住这条规则？** 仪表盘 JSON 与 Python 的指标名对齐常漏；` | Replace the Python mention with the Rust equivalent, or drop it. |
| 51 | `` **例子：** `tests/test_notification_manager_console_noise_invariant_r216.py` `` | `tests/test_notification_manager_console_noise_invariant_r216.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 52 | ``要求 `notification-manager.js` 里不出现 `console.log(`（生产环境用`` | `notification-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 78 | ``**例子：** `tests/test_sse_event_schemas_r198.py` 遍历 `src/ai_intervention_agent/**/*.py`，`` | `tests/test_sse_event_schemas_r198.py` goes. Name `contract/vectors/tasks_schemas.json` instead. |
| 80 | `` `sse_event_schemas.py` 的 `EVENT_SCHEMAS` 中。 `` | `sse_event_schemas.py` is removed. Name `crates/ai-intervention-agent/src/tasks/schemas.rs` instead. |
| 111 | ``面板数量、标题唯一，以及 `system.py` 中是否存在各 `aiia_*` 指标。`` | `system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 213 | ``6. 在干净树上运行 `uv run pytest path/to/your/test_file.py`。`` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 226 | ``\| `tests/test_notification_manager_console_noise_invariant_r216.py` \| `notification-manager.js` 不含 `console.log(`，并保留至少 20 处 `console.debug(`。 \|`` | `tests/test_notification_manager_console_noise_invariant_r216.py` goes. No Rust test or scenario locks it yet. Drop the mention. `notification-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 227 | ``\| `tests/test_static_js_console_log_demotion_invariant_r217.py` \| 所列项目 JS 文件保持 `console.log(` 为零。 \|`` | `tests/test_static_js_console_log_demotion_invariant_r217.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 233 | ``\| `tests/test_sse_event_schemas_r198.py` \| 每个 `_sse_bus.emit` 的字面量都登记在 `EVENT_SCHEMAS` 中。 \|`` | `tests/test_sse_event_schemas_r198.py` goes. Name `contract/vectors/tasks_schemas.json` instead. |
| 239 | ``\| `tests/test_grafana_dashboard_invariant_r220.py` \| 概览 Grafana JSON 与 `system.py` 指标名及布局规则一致。 \|`` | `system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 252 | ``\| `tests/test_smoke_test_r50_field_drift_invariant_r215.py` \| `smoke_test_r50.py` 的 `needed` 与 `SSEBusStatsSnapshot` 的标量字段一致。 \|`` | `tests/test_smoke_test_r50_field_drift_invariant_r215.py` goes. No Rust test or scenario locks it yet. Drop the mention. `smoke_test_r50.py` is removed. Name `cargo xtask contract verify sse` instead. |
| 264 | ``\| `tests/test_outward_text_uses_american_spelling.py` \| 文档、模板、脚本与 Python 源码统一使用美式拼写。 \|`` | Replace the Python mention with the Rust equivalent, or drop it. |
| 279 | ``\| `tests/test_tool_definition_is_for_the_model_r873.py` \| MCP 工具描述面向模型可读，而非仅面向运维。 \|`` | `tests/test_tool_definition_is_for_the_model_r873.py` goes. Name `contract/mcp/mcp_tools_list.json` instead. |
| 280 | ``\| `tests/test_log_lines_carry_lengths_not_text_r832.py` \| 日志记录载荷长度而非原始用户文本。 \|`` | `tests/test_log_lines_carry_lengths_not_text_r832.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 286 | ``\| `tests/test_decorative_svgs_aria_hidden_invariant_r230.py` \| `web_ui.html` 中装饰性 SVG 同时带 `aria-hidden="true"` 和 `focusable="false"`。 \|`` | `tests/test_decorative_svgs_aria_hidden_invariant_r230.py` goes. Name `contract/vectors/pages_templates.json` instead. |
| 293 | ``\| `tests/test_stale_precompressed_fallback_r710.py` \| 源文件较新时不提供陈旧的 `.br` 或 `.gz` 副本。 \|`` | `tests/test_stale_precompressed_fallback_r710.py` goes. Name `contract/vectors/assets_http.json` instead. |
| 295 | ``\| `tests/test_i18n_dynamic_content_guard_r709.py` \| `translateDOM` 不会覆盖 JS 写入的文字（任务提示、占位符、状态行）。 \|`` | `tests/test_i18n_dynamic_content_guard_r709.py` goes. Name `contract/vectors/ui_i18n.json` instead. |
| 307 | ``- [`docs/workflow.md`](workflow.md)：本地开发、pytest 布局与评审习惯。`` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |

### `docs/deployment.md`

18 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 3 | `How to run the Web UI: default desktop process, or WSGI behind a reverse proxy.` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 7 | ``This is the default. `WebFeedbackUI.run()` uses Flask's built-in server with`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 16 | ``Use it for the local CLI, `uvx`, VS Code, Cursor, Claude Desktop and SSH tunnels.`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 18 | `## WSGI / Reverse Proxy Profile` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 25 | `python -m pip install ai-intervention-agent waitress` | Remove the pip route. There is no PyPI package. Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 26 | `waitress-serve --listen=127.0.0.1:8080 --threads=8 --call 'ai_intervention_agent.web_ui_wsgi:create_app'` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 29 | `On POSIX, with long-lived SSE connections, prefer Gunicorn with gevent. Use one` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 33 | `python -m pip install ai-intervention-agent gunicorn gevent` | Remove the pip route. There is no PyPI package. Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 34 | `gunicorn 'ai_intervention_agent.web_ui_wsgi:create_app()' \` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 37 | `--worker-class gevent \` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 54 | `Restart the WSGI server after a change. If the config cannot be read, the app falls` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 122 | `Waitress 3.0+ strips forwarded headers unless you name the proxy:` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 125 | `waitress-serve --listen=127.0.0.1:8080 --threads=8 \` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 127 | `--call 'ai_intervention_agent.web_ui_wsgi:create_app'` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 130 | ``Gunicorn and Flask's built-in server leave `X-Forwarded-For` unchanged.`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 159 | ``- **WSGI**: the wall follows `bind_interface`, not `--listen` or `--bind`. A server that listens on`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 170 | ``- **TLS and the cookie**: the session cookie gets the `Secure` flag when the WSGI server tells the`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 184 | `uv run pytest -q tests/test_web_ui_wsgi_profile_r452.py tests/test_sse_last_event_id_r41.py` | `tests/test_web_ui_wsgi_profile_r452.py` goes. No Rust test or scenario locks it yet. Drop the mention. Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |

### `docs/deployment.zh-CN.md`

18 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 3 | `Web UI 的两种运行方式：默认桌面进程，或反向代理后的 WSGI。` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 7 | ``这是默认方式。`WebFeedbackUI.run()` 使用 Flask 内置 server，`debug=False`、`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 14 | ``适用于本地 CLI、`uvx`、VS Code、Cursor、Claude Desktop 和 SSH 隧道。`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 16 | `## WSGI / 反向代理 Profile` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 23 | `python -m pip install ai-intervention-agent waitress` | Remove the pip route. There is no PyPI package. Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 24 | `waitress-serve --listen=127.0.0.1:8080 --threads=8 --call 'ai_intervention_agent.web_ui_wsgi:create_app'` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 27 | `在 POSIX 上，长连接 SSE 优先用 Gunicorn 加 gevent。只开一个 worker，因为任务队列和 SSE` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 31 | `python -m pip install ai-intervention-agent gunicorn gevent` | Remove the pip route. There is no PyPI package. Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 32 | `gunicorn 'ai_intervention_agent.web_ui_wsgi:create_app()' \` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 35 | `--worker-class gevent \` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 50 | ``改后需重启 WSGI 服务。读不到配置时，应用回退到回环地址与 `ai.local`。`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 110 | `Waitress 3.0+ 会去掉转发头，除非指定代理：` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 113 | `waitress-serve --listen=127.0.0.1:8080 --threads=8 \` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 115 | `--call 'ai_intervention_agent.web_ui_wsgi:create_app'` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 118 | ``Gunicorn 与 Flask 内置 server 不修改 `X-Forwarded-For`。`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 141 | ``- **WSGI**：令牌墙看 `bind_interface`，不看 `--listen` 或 `--bind`。`bind_interface` 是`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 150 | ``- **TLS 与 cookie**：WSGI 服务器告诉 Web UI 这条连接是 HTTPS 时，会话 cookie 带 `Secure`；`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 162 | `uv run pytest -q tests/test_web_ui_wsgi_profile_r452.py tests/test_sse_last_event_id_r41.py` | `tests/test_web_ui_wsgi_profile_r452.py` goes. No Rust test or scenario locks it yet. Drop the mention. Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |

### `docs/i18n.md`

17 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 5 | ``CI gates in `scripts/ci_gate.py`.`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 11 | ``- **Web UI**: `static/js/i18n.js` in the browser; locales at`` | `static/js/i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 32 | ``6. Run `uv run pytest tests/ -k "i18n"` locally.`` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 71 | ``\| `settings-manager.js` \| `settings.customSound.errors.*` \|`` | `settings-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 72 | ``\| `app.js` `_classifyFetchError` \| `status.requestTimeout`, `status.networkError`, … \|`` | `app.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, sample for static tests: `code-highlight.js` instead. |
| 73 | ``\| `app.js` `_classifyHttpResponse` \| `status.unauthorized`, `status.badGateway`, … \|`` | `app.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, sample for static tests: `code-highlight.js` instead. |
| 101 | `` `tests/test_i18n_icu_plural.py` for pinned behavior. `` | `tests/test_i18n_icu_plural.py` goes. Name `contract/vectors/ui_i18n.json` instead. |
| 123 | ``pinned in `tests/test_i18n_intl_cache_lru.py`. Change both `i18n.js` copies`` | `i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 177 | `` `tests/test_i18n_interp_security.py` and `tests/test_i18n_resolve_security.py`. `` | `tests/test_i18n_interp_security.py` goes. Name `contract/vectors/ui_i18n.json` instead. `tests/test_i18n_resolve_security.py` goes. Name `contract/vectors/ui_i18n.json` instead. |
| 183 | ``marker in both `i18n.js` copies. Enforced by`` | `i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 188 | ``throws. See `tests/test_i18n_non_string_resolve_warn.py`.`` | `tests/test_i18n_non_string_resolve_warn.py` goes. Name `contract/vectors/ui_i18n.json` instead. |
| 193 | ``object tree with **string leaves** only. It runs from `ci_gate.py`. Runtime`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 198 | `` `static/js/i18n.js` and `packages/vscode/i18n.js` share one core. ICU, apostrophe rules, `` | `static/js/i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 205 | ``## CI gates (`scripts/ci_gate.py`)`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 207 | ``Static steps (in order inside `ci_gate.py`):`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 224 | `Then docs check, version check, minify/precompress, **pytest** (including` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 226 | ``backend `tests/test_i18n_backend.py`, innerHTML markers, and the rest), and`` | `tests/test_i18n_backend.py` goes. Name `contract/vectors/i18n.json` instead. |

### `docs/mcp_tools.md`

1 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 119 | ``\| `runtime` \| `python_version`, `python_executable`, `platform`, `python_implementation`, `started_at_unix`, `uptime_seconds` \|`` | The fields stay. The Rust server reports `python_version` as `n/a`, `python_executable` as its own path and `python_implementation` as `Rust`. Say so. |

### `docs/mcp_tools.zh-CN.md`

1 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 119 | ``\| `runtime` \| `python_version`、`python_executable`、`platform`、`python_implementation`、`started_at_unix`、`uptime_seconds` \|`` | The fields stay. The Rust server reports `python_version` as `n/a`, `python_executable` as its own path and `python_implementation` as `Rust`. Say so. |

### `docs/noise-levels.md`

2 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 12 | ``> `logError`), and the status bar shows no color state. The Web UI (`app.js`) has its own`` | `app.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, sample for static tests: `code-highlight.js` instead. |
| 58 | ``uses `console.debug`; `multi_task.js` helpers stay silent until `window.AIIA_DEBUG` is`` | `multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |

### `docs/noise-levels.zh-CN.md`

2 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 11 | ``> 状态栏没有颜色状态。Web UI（`app.js`）有自己的 toast 代码：默认 1.8 秒，错误 6 秒。`` | `app.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, sample for static tests: `code-highlight.js` instead. |
| 51 | `` `multi_task.js` 调试辅助在设置 `window.AIIA_DEBUG` 前保持静默。 `` | `multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |

### `docs/observability/README.md`

4 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 3 | ``Ready-to-import Grafana JSON for metrics from `GET /api/system/metrics` (implemented in `src/ai_intervention_agent/web_ui_routes/system.py`). Use with `GET /api/system/health` for liveness (returns `healthy`, `degraded`, or `unhealthy`; HTTP 503 when `unhealthy`).`` | `src/ai_intervention_agent/web_ui_routes/system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 39 | `description: "Emit payloads do not match sse_event_schemas.py. Check server logs and recent schema changes."` | `sse_event_schemas.py` is removed. Name `crates/ai-intervention-agent/src/tasks/schemas.rs` instead. |
| 62 | `` `tests/test_grafana_dashboard_invariant_r220.py` checks JSON parse, `schemaVersion` in 38–40, exactly 7 panels, unique non-empty titles, `${DS_PROMETHEUS}` datasources, and every `aiia_*` name in panel exprs appears in `system.py`. `` | `system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 82 | ``- `src/ai_intervention_agent/web_ui_routes/system.py`: `/api/system/metrics` and `/api/system/health` implementation.`` | `src/ai_intervention_agent/web_ui_routes/system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |

### `docs/observability/README.zh-CN.md`

4 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 3 | ``可直接导入的 Grafana JSON，指标来自 `GET /api/system/metrics`（实现见 `src/ai_intervention_agent/web_ui_routes/system.py`）。存活探测可用 `GET /api/system/health`（`healthy` / `degraded` / `unhealthy`；`unhealthy` 时 HTTP 503）。`` | `src/ai_intervention_agent/web_ui_routes/system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 39 | `description: "emit 负载不符合 sse_event_schemas.py。检查服务端日志与近期 schema 变更。"` | `sse_event_schemas.py` is removed. Name `crates/ai-intervention-agent/src/tasks/schemas.rs` instead. |
| 62 | `` `tests/test_grafana_dashboard_invariant_r220.py` 校验 JSON 可解析、`schemaVersion` 在 38–40、恰好 7 个面板、标题非空且唯一、`${DS_PROMETHEUS}` 数据源，以及面板 expr 中的每个 `aiia_*` 名在 `system.py` 中存在。 `` | `system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |
| 82 | ``- `src/ai_intervention_agent/web_ui_routes/system.py`：`/api/system/metrics` 与 `/api/system/health` 实现。`` | `src/ai_intervention_agent/web_ui_routes/system.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/health.rs`, `crates/ai-intervention-agent/src/web/routes/sse_stats.rs` instead. |

### `docs/performance.md`

39 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 17 | ``- `web_ui_routes/notification.py` checks with `find_spec` that the notification`` | `web_ui_routes/notification.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/` instead. |
| 19 | ``- `notification_providers.py` reaches `httpx` through a proxy (`_LazyHttpx`) that`` | `notification_providers.py` is removed. Name `crates/ai-intervention-agent/src/notify/providers/` instead. |
| 21 | ``- MCP SDK types via `_lazy_mcp_types()` in `server_config.py`.`` | `server_config.py` is removed. Name `crates/ai-intervention-agent/src/mcp/settings.rs` instead. |
| 22 | ``- `WebFeedbackUI._init_swagger_lazy()` imports `flasgger` when the Web UI is built, and only when`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 24 | ``- `httpx` stays off the `service_manager` import path (see `tests/test_lazy_httpx_r25_2.py`).`` | `tests/test_lazy_httpx_r25_2.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 31 | `` `WebFeedbackUI.run()` starts Flask listen before mDNS registration finishes. A daemon `` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 47 | ``changing the model. See `tests/test_task_queue_counter_decision_r452.py`.`` | `tests/test_task_queue_counter_decision_r452.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 55 | `uv run python -X importtime -c "from ai_intervention_agent import web_ui" 2> import.log` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 64 | ``\| `scripts/perf_e2e_bench.py` \| Measures cold import, spawn-to-listen, template render, `/api/health`, `/api/config` \|`` | `scripts/perf_e2e_bench.py` is removed. Drop the mention. |
| 65 | ``\| `scripts/perf_gate.py` \| Compares results to `tests/data/perf_e2e_baseline.json` \|`` | `scripts/perf_gate.py` is removed. Drop the mention. `tests/data/perf_e2e_baseline.json` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 68 | `uv run python scripts/perf_e2e_bench.py --format table` | `scripts/perf_e2e_bench.py` is removed. Drop the mention. |
| 69 | `uv run python scripts/perf_e2e_bench.py --output /tmp/perf.json --quiet` | `scripts/perf_e2e_bench.py` is removed. Drop the mention. |
| 70 | `uv run python scripts/perf_gate.py --results /tmp/perf.json` | `scripts/perf_gate.py` is removed. Drop the mention. |
| 76 | `uv run python scripts/perf_e2e_bench.py --output /tmp/perf.json --quiet` | `scripts/perf_e2e_bench.py` is removed. Drop the mention. |
| 77 | `uv run python scripts/perf_gate.py --results /tmp/perf.json \` | `scripts/perf_gate.py` is removed. Drop the mention. |
| 78 | `--update-baseline --baseline tests/data/perf_e2e_baseline.json` | `tests/data/perf_e2e_baseline.json` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 81 | `` `perf_gate.py` fails when the current median is more than `max(baseline × pct_threshold, abs_floor_ms)` above the baseline median. `` | `perf_gate.py` is removed. Drop the mention. |
| 85 | ``Benchmark names in `perf_e2e_bench.py`:`` | `perf_e2e_bench.py` is removed. Drop the mention. |
| 89 | ``\| `import_web_ui` \| Subprocess `from ai_intervention_agent import web_ui` \|`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 90 | ``\| `web_ui_construct` \| `WebFeedbackUI(...)` after import \|`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 93 | ``\| `spawn_to_listen` \| `python -m ai_intervention_agent.web_ui` until socket listen \|`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 98 | ``Recorded medians in `tests/data/perf_e2e_baseline.json` are a local release gate, not a CI`` | `tests/data/perf_e2e_baseline.json` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 103 | `` `tests/test_feat_cold_start_perf_baseline_r344.py` caps three steps and the full sequence `` | `tests/test_feat_cold_start_perf_baseline_r344.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 113 | `` The full sequence imports `ai_intervention_agent.web_ui` and `ai_intervention_agent.server` `` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 122 | `` `static/js` and `static/css`. Flask prefers the minified file when you request `` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 123 | `` `multi_task.js` or `main.css`. Skips include existing `.min.*`, `prism-*`, `tex-mml-*`, `` | `multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 139 | ``Brotli uses quality 11 when `brotli>=1.2.1` is installed (`pyproject.toml`).`` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 148 | `` `_send_with_optional_gzip` in `web_ui_routes/static.py` serves `br` when the client `` | `web_ui_routes/static.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/static_files.rs`, `crates/ai-intervention-agent/src/web/routes/pages.rs` instead. |
| 166 | ``Flask `send_from_directory` adds an `ETag` on static responses. Clients can send`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 167 | `` `If-None-Match` and receive `304 Not Modified` (`tests/test_static_cache_headers_r56.py`). `` | `tests/test_static_cache_headers_r56.py` goes. Name `contract/scenarios/static_query_versions.json` instead. |
| 171 | `` `src/ai_intervention_agent/templates/web_ui.html` preloads core scripts (for example `app.js`, `multi_task.js`, `` | `app.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, sample for static tests: `code-highlight.js` instead. `multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 172 | `` `i18n.js`, `state.js`) with `<link rel="preload" as="script">`. Preload `href` values must `` | `i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 173 | ``match the later `<script src>` bytes, including `?v=` (`tests/test_critical_preload_r21_1.py`).`` | `tests/test_critical_preload_r21_1.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 177 | `` `static/js/notification-service-worker.js` registers from `notification-manager.js` when `` | `notification-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 218 | ``\| Brotli negotiation \| `tests/test_brotli_precompress_r21_4.py` \|`` | `tests/test_brotli_precompress_r21_4.py` goes. Name `contract/vectors/assets_http.json` instead. |
| 219 | ``\| Gzip / static send \| `tests/test_static_compression_r20_14d.py` \|`` | `tests/test_static_compression_r20_14d.py` goes. Name `contract/vectors/assets_http.json` instead. |
| 220 | ``\| Browser FCP helpers \| `tests/test_browser_perf_r20_12.py` \|`` | `tests/test_browser_perf_r20_12.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 223 | ``\| Perf gate \| `tests/test_perf_gate_r20_14a.py` \|`` | `tests/test_perf_gate_r20_14a.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 224 | ``\| E2E bench \| `tests/test_perf_e2e_bench_r20_14a.py` \|`` | `tests/test_perf_e2e_bench_r20_14a.py` goes. No Rust test or scenario locks it yet. Drop the mention. |

### `docs/performance.zh-CN.md`

37 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 15 | ``- `web_ui_routes/notification.py` 用 `find_spec` 检查通知模块是否存在`` | `web_ui_routes/notification.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/` instead. |
| 17 | ``- `notification_providers.py` 通过代理对象（`_LazyHttpx`）访问 `httpx`，第一次访问属性时才导入这个库。`` | `notification_providers.py` is removed. Name `crates/ai-intervention-agent/src/notify/providers/` instead. |
| 18 | ``- `server_config.py` 的 `_lazy_mcp_types()`。`` | `server_config.py` is removed. Name `crates/ai-intervention-agent/src/mcp/settings.rs` instead. |
| 19 | ``- `WebFeedbackUI._init_swagger_lazy()` 在构造 Web UI 时才导入 `flasgger`，而且只在`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 21 | ``- `service_manager` 导入路径上不放 `httpx`（见 `tests/test_lazy_httpx_r25_2.py`）。`` | `tests/test_lazy_httpx_r25_2.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 27 | `` `WebFeedbackUI.run()` 在 mDNS 注册完成前先进入 Flask 监听。名为 `` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 42 | `` `tests/test_task_queue_counter_decision_r452.py`。 `` | `tests/test_task_queue_counter_decision_r452.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 50 | `uv run python -X importtime -c "from ai_intervention_agent import web_ui" 2> import.log` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 59 | ``\| `scripts/perf_e2e_bench.py` \| 冷 import、spawn-to-listen、模板渲染、`/api/health`、`/api/config` \|`` | `scripts/perf_e2e_bench.py` is removed. Drop the mention. |
| 60 | ``\| `scripts/perf_gate.py` \| 对比 `tests/data/perf_e2e_baseline.json` \|`` | `scripts/perf_gate.py` is removed. Drop the mention. `tests/data/perf_e2e_baseline.json` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 63 | `uv run python scripts/perf_e2e_bench.py --format table` | `scripts/perf_e2e_bench.py` is removed. Drop the mention. |
| 64 | `uv run python scripts/perf_e2e_bench.py --output /tmp/perf.json --quiet` | `scripts/perf_e2e_bench.py` is removed. Drop the mention. |
| 65 | `uv run python scripts/perf_gate.py --results /tmp/perf.json` | `scripts/perf_gate.py` is removed. Drop the mention. |
| 71 | `uv run python scripts/perf_e2e_bench.py --output /tmp/perf.json --quiet` | `scripts/perf_e2e_bench.py` is removed. Drop the mention. |
| 72 | `uv run python scripts/perf_gate.py --results /tmp/perf.json \` | `scripts/perf_gate.py` is removed. Drop the mention. |
| 73 | `--update-baseline --baseline tests/data/perf_e2e_baseline.json` | `tests/data/perf_e2e_baseline.json` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 76 | `` `perf_gate.py` 在当前 median 比基线 median 高出超过 `max(baseline × pct_threshold, abs_floor_ms)` 时失败。 `` | `perf_gate.py` is removed. Drop the mention. |
| 80 | `` `perf_e2e_bench.py` 里各基准项的名称： `` | `perf_e2e_bench.py` is removed. Drop the mention. |
| 84 | ``\| `import_web_ui` \| 子进程 `from ai_intervention_agent import web_ui` \|`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 85 | ``\| `web_ui_construct` \| import 后构造 `WebFeedbackUI(...)` \|`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 88 | ``\| `spawn_to_listen` \| `python -m ai_intervention_agent.web_ui` 至 socket 监听 \|`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 93 | `` `tests/data/perf_e2e_baseline.json` 里的 median 是本地发布门禁，不是 CI 机器契约。数字 `` | `tests/data/perf_e2e_baseline.json` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 98 | `` `tests/test_feat_cold_start_perf_baseline_r344.py` 给三个步骤和完整序列设上限（毫秒）： `` | `tests/test_feat_cold_start_perf_baseline_r344.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 107 | ``完整序列先导入 `ai_intervention_agent.web_ui` 和 `ai_intervention_agent.server`（即`` | Name the binary: `ai-intervention-agent` for MCP on stdio and `ai-intervention-agent web` for the Web UI. |
| 116 | ``Flask 在请求 `multi_task.js`、`main.css` 等时优先返回 min 文件。跳过已有 `.min.*`、`` | `multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 131 | ``gzip 为 level 9、`mtime=0`；已安装 `brotli>=1.2.1`（`pyproject.toml`）时 Brotli`` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 141 | `` `web_ui_routes/static.py` 的 `_send_with_optional_gzip` 按客户端能力优先发 `.br`，其次 `` | `web_ui_routes/static.py` is removed. Name `crates/ai-intervention-agent/src/web/routes/static_files.rs`, `crates/ai-intervention-agent/src/web/routes/pages.rs` instead. |
| 157 | ``Flask `send_from_directory` 为静态响应附带 `ETag`；客户端可发 `If-None-Match` 收`` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 158 | `` `304 Not Modified`（`tests/test_static_cache_headers_r56.py`）。 `` | `tests/test_static_cache_headers_r56.py` goes. Name `contract/scenarios/static_query_versions.json` instead. |
| 163 | `` `app.js`、`multi_task.js`、`i18n.js`、`state.js`）。preload 的 `href` 必须与后续 `` | `app.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, sample for static tests: `code-highlight.js` instead. `multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. `i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 164 | `` `<script src>` 字节一致，含 `?v=`（`tests/test_critical_preload_r21_1.py`）。 `` | `tests/test_critical_preload_r21_1.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 169 | `` `notification-manager.js` 注册。常量： `` | `notification-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 209 | ``\| Brotli 协商 \| `tests/test_brotli_precompress_r21_4.py` \|`` | `tests/test_brotli_precompress_r21_4.py` goes. Name `contract/vectors/assets_http.json` instead. |
| 210 | ``\| gzip / 静态下发 \| `tests/test_static_compression_r20_14d.py` \|`` | `tests/test_static_compression_r20_14d.py` goes. Name `contract/vectors/assets_http.json` instead. |
| 211 | ``\| 浏览器首屏 \| `tests/test_browser_perf_r20_12.py` \|`` | `tests/test_browser_perf_r20_12.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 214 | ``\| 性能门禁 \| `tests/test_perf_gate_r20_14a.py` \|`` | `tests/test_perf_gate_r20_14a.py` goes. No Rust test or scenario locks it yet. Drop the mention. |
| 215 | ``\| E2E bench \| `tests/test_perf_e2e_bench_r20_14a.py` \|`` | `tests/test_perf_e2e_bench_r20_14a.py` goes. No Rust test or scenario locks it yet. Drop the mention. |

### `docs/release-checklist.md`

7 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 28 | `uv run pytest --timeout=60` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 42 | `uv run python scripts/generate_docs.py --lang en` | `scripts/generate_docs.py` is removed. Drop the mention. |
| 43 | `uv run python scripts/generate_docs.py --lang zh-CN` | `scripts/generate_docs.py` is removed. Drop the mention. |
| 58 | ``The script updates `pyproject.toml`, `uv.lock`, `package.json`, `package-lock.json` (three `version` fields: the top one, `packages[""]` and `packages["packages/vscode"]`), `packages/vscode/package.json`, `CITATION.cff` (`version` and `date-released`), and `.github/ISSUE_TEMPLATE/bug_report.yml`...`` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 74 | `uv run pytest --timeout=60` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 93 | ``Watch Actions until `Tests` and `Release` finish green. Confirm PyPI, Open VSX, and the GitHub Release for `vX.Y.Z`. The Open VSX job publishes only when the repository has the `OPEN_VSX_TOKEN` secret. Without it, the job skips and prints a notice.`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 97 | ``Do not delete the public tag. Ship `X.Y.Z+1` with a `### Fixed` entry. Yank on PyPI only when the build is dangerous.`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |

### `docs/release-recovery.md`

18 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 7 | ``1. **Build (sdist + wheel)**: in this order, `scripts/bump_version.py --check`, `scripts/ci_gate.py --ci --skip-version-check`, `uv build`, `twine check`, `npm ci`, `scripts/dependency_audit.py --gate release`, and `npm run vscode:check` (tests and VSIX, under `xvfb-run`). Uploads `dist` and `vsix`.`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 8 | ``2. **Publish to PyPI (Trusted Publisher)**: needs Build. Uploads `dist/*` with attestations.`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 9 | ``3. **Publish VSCode Extension to Open VSX**: needs Build, so it runs next to the PyPI job, not after it. `npx --yes ovsx@0.10.9 publish` (Open VSX only).`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 10 | ``4. **Create GitHub Release**: needs the PyPI job only; it does not wait for Open VSX. Draft, upload sdist, wheel, VSIX, and `ai-intervention-agent-<version>.sigstore.json`, verify sha256, publish. The notes are the `CHANGELOG.md` section of the tag (`scripts/release_notes.py`), then the notes tha...`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 12 | `Rule: once PyPI or Open VSX accepts a version, that number is burned. Do not upload the same version again. Bump the patch instead.` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 16 | ``**Detect:** `Build (sdist + wheel)` is red. PyPI, Open VSX, and GitHub Release show skipped. No Release exists.`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 22 | `uv run python scripts/ci_gate.py` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 41 | `**Detect:** Build green; PyPI and/or Open VSX red. A published Release may or may not exist.` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 43 | `**Fix:** Do not reuse the version if PyPI already has it.` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 61 | ``**Broken VSIX (not transient)**: either ship PyPI-only and document the gap in `CHANGELOG.md`, or bump to the next patch, fix the extension, and tag again. See [`docs/troubleshooting.md`](troubleshooting.md) for Open VSX `displayName` and ovsx pin issues.`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 65 | ``**Detect:** PyPI green; `Create GitHub Release` red. Open VSX may be green, red, or still running, because this job does not wait for it.`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 67 | `**Fix:** Re-run that job. It does not publish to PyPI or Open VSX again. Its first step inspects the Release for this tag.` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 128 | `uv run python scripts/generate_docs.py --lang en --check` | `scripts/generate_docs.py` is removed. Drop the mention. |
| 129 | `uv run python scripts/generate_docs.py --lang zh-CN --check` | `scripts/generate_docs.py` is removed. Drop the mention. |
| 131 | `uv run pytest -q` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 157 | `Force-retag is safe only when no PyPI or Open VSX publish succeeded, no GitHub Release is **published** (drafts can be deleted), and less than **30 minutes** passed since the bad push. v1.6.3 and v1.7.2 used this pattern.` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 184 | `uv run pytest -W error -q` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 185 | `uv run python scripts/ci_gate.py` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |

### `docs/release-recovery.zh-CN.md`

18 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 7 | ``1. **Build (sdist + wheel)**：依次跑 `scripts/bump_version.py --check`、`scripts/ci_gate.py --ci --skip-version-check`、`uv build`、`twine check`、`npm ci`、`scripts/dependency_audit.py --gate release`，以及 `npm run vscode:check`（测试与 VSIX，在 `xvfb-run` 下）。上传 `dist` 与 `vsix`。`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 8 | ``2. **Publish to PyPI (Trusted Publisher)**：依赖 Build。上传 `dist/*`，附带 attestation。`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 9 | ``3. **Publish VSCode Extension to Open VSX**：依赖 Build，所以和 PyPI job 并行，不在它之后。`npx --yes ovsx@0.10.9 publish`（仅 Open VSX）。`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 10 | ``4. **Create GitHub Release**：只依赖 PyPI job，不等 Open VSX。草稿、上传 sdist / wheel / VSIX 与 `ai-intervention-agent-<version>.sigstore.json`，核对 sha256 后发布。说明由两部分组成：`CHANGELOG.md` 里这个 tag 的段落（`scripts/release_notes.py`），后面接 GitHub 自动生成的说明（`--generate-notes`）。没有这个段落时，Release 只有自动生成的说明。`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 12 | `规则：PyPI 或 Open VSX 一旦接收某个版本号，该号即作废，不能重复上传。改为 bump 下一个 patch。` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 16 | ``**现象：** `Build (sdist + wheel)` 红；PyPI、Open VSX、GitHub Release 为 skip；没有 Release。`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 22 | `uv run python scripts/ci_gate.py` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 41 | `**现象：** Build 绿；PyPI 和/或 Open VSX 红。GitHub Release 可能有也可能没有。` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 43 | `**处理：** PyPI 已有该版本时不能复用版本号。` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 61 | ``**VSIX 本身有问题（非瞬时）**：要么只在 PyPI 发并在 `CHANGELOG.md` 写明 VSIX 缺口，要么 bump 下一 patch、修扩展、重新打 tag。Open VSX `displayName` 与 ovsx 版本见 [`docs/troubleshooting.zh-CN.md`](troubleshooting.zh-CN.md)。`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 65 | ``**现象：** PyPI 绿；`Create GitHub Release` 红。Open VSX 可能绿、红或还在跑，因为这个 job 不等它。`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 67 | `**处理：** 重跑该 job；不会再发 PyPI / Open VSX。第一步会查看此 tag 的 Release 状态。` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 128 | `uv run python scripts/generate_docs.py --lang en --check` | `scripts/generate_docs.py` is removed. Drop the mention. |
| 129 | `uv run python scripts/generate_docs.py --lang zh-CN --check` | `scripts/generate_docs.py` is removed. Drop the mention. |
| 131 | `uv run pytest -q` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 157 | `仅在 PyPI / Open VSX 均未发布成功、GitHub Release 未**正式发布**（草稿可删）、且距错误 push 不足 **30 分钟** 时，force-retag 才安全。v1.6.3、v1.7.2 均曾这样做。` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 184 | `uv run pytest -W error -q` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 185 | `uv run python scripts/ci_gate.py` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |

### `docs/security/dependency-audit.md`

10 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 17 | ``\| Local development \| `--gate local` \| Fails on Python vulnerabilities and on npm findings that are not accepted. Accepted npm dev-tool findings print a warning. \|`` | Replace the Python mention with the Rust equivalent, or drop it. |
| 19 | ``\| Release \| `--gate release` \| Fails on Python vulnerabilities and on npm findings that are not accepted, before any artifact is published. Accepted npm dev-tool findings must stay documented here and must not appear in the VS Code package dry-run. \|`` | Replace the Python mention with the Rust equivalent, or drop it. |
| 23 | `## Python audit` | Replace the Python mention with the Rust equivalent, or drop it. |
| 36 | `uvx pip-audit -r <exported-requirements> --format json --no-deps --disable-pip` | Name `cargo audit` once it is set up. `npm audit` stays. |
| 39 | ``Any `pip-audit` finding fails every gate level. The script leaves out the local editable project, because it is not a third-party dependency.`` | Name `cargo audit` once it is set up. `npm audit` stays. |
| 43 | ``The lock holds the versions the tests run on. It does not cover the oldest release that `pyproject.toml` allows. An install into an environment that already holds an older release keeps it, because `pip` does not upgrade a package that still satisfies the range. The script audits that set too:`` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 46 | `uv pip compile pyproject.toml --resolution lowest-direct --no-header --no-annotate` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 47 | `uvx pip-audit -r <compiled-requirements> --format json --no-deps --disable-pip` | Name `cargo audit` once it is set up. `npm audit` stays. |
| 52 | ``To fix it, raise the floor to the first patched release, name the advisories in a comment next to the floor in `pyproject.toml`, and run `make lock`.`` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 90 | ``None. Every affected copy lives in the `packages/vscode` dev toolchain (ESLint, Mocha, c8, the VS Code test runner). The Python wheel ships no `node_modules`. The VSIX is built from an explicit file list with `vsce package --no-dependencies` (`scripts/package_vscode_vsix.mjs`), so no `node_module...`` | Replace the Python mention with the Rust equivalent, or drop it. |

### `docs/troubleshooting.md`

4 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 73 | `uvx ai-intervention-agent --print-config  # same via uvx` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 197 | ``**Symptom**: `uv run python scripts/ci_gate.py` gives a different result from CI.`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 203 | ``- Your time zone differs from CI. Run `TZ=UTC uv run pytest tests/test_i18n_relative_time_thresholds.py`.`` | `tests/test_i18n_relative_time_thresholds.py` goes. Name `contract/vectors/ui_i18n.json` instead. Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 314 | ``**Cause**: This server uses stdio (`uvx ai-intervention-agent`). Cursor adds `mcp_auth` and marks the server as needing authentication when any error text contains `unauthorized` or `401`. For example, another program on the Web UI port can return such an error.`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |

### `docs/troubleshooting.zh-CN.md`

4 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 60 | `uvx ai-intervention-agent --print-config  # uvx 同样适用` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 184 | ``**症状**：`uv run python scripts/ci_gate.py` 的结果和 CI 不一致。`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 190 | ``- 你的时区和 CI 不同：运行 `TZ=UTC uv run pytest tests/test_i18n_relative_time_thresholds.py`。`` | `tests/test_i18n_relative_time_thresholds.py` goes. Name `contract/vectors/ui_i18n.json` instead. Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 296 | ``**原因**：本服务走 stdio（`uvx ai-intervention-agent`）。只要有错误文本含 `unauthorized` 或 `401`，Cursor 就会加上 `mcp_auth`，并把服务器标成需要认证。例如，Web UI 端口上的另一个程序可能返回这样的错误。`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |

### `docs/workflow.md`

14 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 7 | `` - `uv run python scripts/manual_test.py --port 8080 --verbose --thread-timeout 0` `` | `scripts/manual_test.py` is removed. Name `ai-intervention-agent web --prompt ...` (same flags) instead. |
| 13 | `` - One command: `uv run python scripts/ci_gate.py` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 14 | ``- Default local mode runs `uv sync` (it may update `uv.lock`; the shortcuts below never do), `ruff format`, ruff, ty, the i18n and locale checks, the brand-color check, the API docs checks (`docs/api/` and `docs/api.zh-CN/`), the version check, minify, precompress, pytest, and the i18n red-team s...`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 15 | ``- CI mode (check only): `uv run python scripts/ci_gate.py --ci` (add `--with-coverage` to measure coverage; the CI workflow does that on one Python version only)`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 16 | `` - Include VS Code: `uv run python scripts/ci_gate.py --with-vscode` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 18 | `` - `make ci` ≡ `uv run --frozen python scripts/ci_gate.py` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 19 | `` - `make coverage` ≡ `uv run --frozen python scripts/ci_gate.py --with-coverage` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 20 | `` - `make vscode-check` ≡ `uv run --frozen python scripts/ci_gate.py --with-vscode` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 26 | `` - `uv run pytest -q` `` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 29 | ``- `uv run python scripts/check_i18n_locale_parity.py`; `uv run python scripts/check_locales.py` covers VS Code manifest strings (`package.nls*.json`) and shared `aiia.*` keys (`ci_gate.py` runs both)`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 32 | `` - Creates a `.vsix` under `packages/vscode/` (gitignored). `ci_gate.py --with-vscode` removes it before and after. After a manual run: `rm -f packages/vscode/*.vsix` `` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 38 | `` - Touches `pyproject.toml`, `uv.lock`, `package.json`, `package-lock.json`, `packages/vscode/package.json`, `.github/ISSUE_TEMPLATE/bug_report.yml`, `CITATION.cff` `` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 45 | ``- If the release pipeline fails: fix, bump patch, tag again. Do not retag a version already on PyPI or Open VSX. See [`release-recovery.md`](release-recovery.md).`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 50 | ``- PyPI: latest `ai-intervention-agent` is `X.Y.Z` ([pypi](https://pypi.org/project/ai-intervention-agent/))`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |

### `docs/workflow.zh-CN.md`

14 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 7 | `` - `uv run python scripts/manual_test.py --port 8080 --verbose --thread-timeout 0` `` | `scripts/manual_test.py` is removed. Name `ai-intervention-agent web --prompt ...` (same flags) instead. |
| 13 | `` - 一键：`uv run python scripts/ci_gate.py` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 14 | `` - 默认本地模式依次跑 `uv sync`（可能更新 `uv.lock`；下面的快捷命令不会）、`ruff format`、ruff、ty、i18n 与 locale 检查、品牌色检查、API 文档检查（`docs/api/` 和 `docs/api.zh-CN/`）、版本检查、minify、precompress、pytest，以及 i18n red-team 冒烟测试；确切顺序见 `scripts/ci_gate.py` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 15 | ``- CI 模式（只检查）：`uv run python scripts/ci_gate.py --ci`（要统计覆盖率就加 `--with-coverage`；CI 工作流只在一个 Python 版本上这样跑）`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 16 | `` - 含 VS Code：`uv run python scripts/ci_gate.py --with-vscode` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 18 | `` - `make ci` ≡ `uv run --frozen python scripts/ci_gate.py` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 19 | `` - `make coverage` ≡ `uv run --frozen python scripts/ci_gate.py --with-coverage` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 20 | `` - `make vscode-check` ≡ `uv run --frozen python scripts/ci_gate.py --with-vscode` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 26 | `` - `uv run pytest -q` `` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 29 | ``- `uv run python scripts/check_i18n_locale_parity.py`；`uv run python scripts/check_locales.py` 检查 VS Code 清单文案（`package.nls*.json`）与 Web UI / 扩展共用的 `aiia.*` key（`ci_gate.py` 两个都跑）`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 32 | `` - 会在 `packages/vscode/` 生成 `.vsix`（已 gitignore）。`ci_gate.py --with-vscode` 前后会自动删。手动跑完后：`rm -f packages/vscode/*.vsix` `` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 38 | `` - 会改 `pyproject.toml`、`uv.lock`、`package.json`、`package-lock.json`、`packages/vscode/package.json`、`.github/ISSUE_TEMPLATE/bug_report.yml`、`CITATION.cff` `` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 45 | ``- 流水线失败：修复后 bump patch 再打 tag。不要对已出现在 PyPI / Open VSX 的版本 force-retag。见 [`release-recovery.md`](release-recovery.md)。`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 50 | ``- PyPI：`ai-intervention-agent` 最新版为 `X.Y.Z`（[PyPI](https://pypi.org/project/ai-intervention-agent/)）`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |

## Other documents

### `.github/CONTRIBUTING.md`

20 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 17 | `fnm use 24              # VS Code extension and the i18n red-team of make ci; CI uses Node 24 (see .github/workflows/)` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 26 | `make ci                                      # full gate: Python checks, tests, i18n red-team (recommended)` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 27 | `make vscode-check                            # gate + VS Code extension build` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 28 | `make coverage                                # gate + coverage XML` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 31 | `uv run python scripts/ci_gate.py` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 32 | `uv run python scripts/ci_gate.py --with-vscode` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 38 | ``[`scripts/ci_gate.py`](../scripts/ci_gate.py) is the source of truth. See`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 87 | ``After you change public Python APIs or docstrings, run `make docs-check` (or `make docs` to`` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 93 | `make test                    # pytest only` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 94 | `uv run pytest -q tests/test_your_feature.py` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 95 | `make ci                      # full gate before you push` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 119 | ``\| `t` \| `static/js/app.js`, `packages/vscode/webview-ui.js`, `packages/vscode/webview-settings-ui.js` \| page and panel `t()` over `AIIA_I18N.t` \|`` | `static/js/app.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, sample for static tests: `code-highlight.js` instead. |
| 120 | ``\| `_t` \| `static/js/multi_task.js`, `static/js/feedback_char_counter.js`, `static/js/slash-commands.js`, `packages/vscode/slash-commands.js` \| per-file private `t()` \|`` | `static/js/multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. `static/js/feedback_char_counter.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 121 | ``\| `_tl` \| `static/js/settings-manager.js` \| `t()` with fallback string \|`` | `static/js/settings-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 124 | ``\| `__vuT` \| `static/js/validation-utils.js` \| local helper (import cycle) \|`` | `static/js/validation-utils.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 125 | ``\| `__domSecT` \| `static/js/dom-security.js` \| local helper \|`` | `static/js/dom-security.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 127 | ``\| `AIIA_I18N.t` \| `static/js/i18n.js`, `packages/vscode/i18n.js` (namespace) \| implementation; `multi_task.js` also calls it \|`` | `static/js/i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. `multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 128 | ``\| `_resolveLabel` \| `static/js/ios_a2hs_hint.js` \| fallback-aware i18n \|`` | `static/js/ios_a2hs_hint.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 129 | ``\| `tOrFallback` \| `static/js/notification-manager.js` \| fallback-aware i18n \|`` | `static/js/notification-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 148 | `uv run pytest tests/test_i18n_orphan_keys.py \` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |

### `.github/CONTRIBUTING.zh-CN.md`

20 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 17 | `fnm use 24              # VS Code 扩展和 make ci 里的 i18n red-team 要用；CI 用 Node 24（见 .github/workflows/）` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 26 | `make ci                                      # 全量门禁：Python 检查、测试、i18n red-team（推荐）` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 27 | `make vscode-check                            # 门禁 + VS Code 扩展打包` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 28 | `make coverage                                # 门禁 + 覆盖率 XML` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 31 | `uv run python scripts/ci_gate.py` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 32 | `uv run python scripts/ci_gate.py --with-vscode` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 38 | ``[`scripts/ci_gate.py`](../scripts/ci_gate.py)。映射表见 [`scripts/README.md`](../scripts/README.md)。`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 85 | ``改了公共 Python API 或 docstring 后跑 `make docs-check`（或 `make docs` 生成 `docs/api/` 与 `docs/api.zh-CN/`）。`` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 90 | `make test                    # 仅 pytest` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 91 | `uv run pytest -q tests/test_your_feature.py` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 92 | `make ci                      # 推送前全量门禁` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 115 | ``\| `t` \| `static/js/app.js`、`packages/vscode/webview-ui.js`、`packages/vscode/webview-settings-ui.js` \| 页面和面板各自的 `t()`，包在 `AIIA_I18N.t` 外 \|`` | `static/js/app.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, sample for static tests: `code-highlight.js` instead. |
| 116 | ``\| `_t` \| `static/js/multi_task.js`、`static/js/feedback_char_counter.js`、`static/js/slash-commands.js`、`packages/vscode/slash-commands.js` \| 各文件私有的 `t()` \|`` | `static/js/multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. `static/js/feedback_char_counter.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 117 | ``\| `_tl` \| `static/js/settings-manager.js` \| 带 fallback 的 `t()` \|`` | `static/js/settings-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 120 | ``\| `__vuT` \| `static/js/validation-utils.js` \| 本地 helper（避 import 循环） \|`` | `static/js/validation-utils.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 121 | ``\| `__domSecT` \| `static/js/dom-security.js` \| 本地 helper \|`` | `static/js/dom-security.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 123 | ``\| `AIIA_I18N.t` \| `static/js/i18n.js`、`packages/vscode/i18n.js`（命名空间） \| 实现；`multi_task.js` 也直接调用 \|`` | `static/js/i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. `multi_task.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 124 | ``\| `_resolveLabel` \| `static/js/ios_a2hs_hint.js` \| 带 fallback 的 i18n \|`` | `static/js/ios_a2hs_hint.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 125 | ``\| `tOrFallback` \| `static/js/notification-manager.js` \| 带 fallback 的 i18n \|`` | `static/js/notification-manager.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 144 | `uv run pytest tests/test_i18n_orphan_keys.py \` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |

### `.github/ISSUE_TEMPLATE/bug_report.yml`

7 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 22 | ``- label: 我用的是最新版本（PyPI `ai-intervention-agent` 或 VS Code 扩展）· I'm on the latest release.`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 33 | `- Web UI（Flask 服务 / 浏览器界面）` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 45 | ``description: "`ai-intervention-agent --version`（用 uvx 时：`uvx ai-intervention-agent --version`），或 VS Code 扩展设置页显示的版本。"`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 55 | ``- uvx (`uvx ai-intervention-agent`) · README 快速开始的方式`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |
| 56 | ``- PyPI (`uv tool install` / `pipx install` / `pip install`)`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. Remove the pip route. There is no PyPI package. Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 68 | `description: OS、Python、VS Code、Node（若相关）等。` | Replace the Python mention with the Rust equivalent, or drop it. |
| 71 | `- Python: 3.12.2` | Replace the Python mention with the Rust equivalent, or drop it. |

### `.github/ISSUE_TEMPLATE/feature_request.yml`

1 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 31 | `- Web UI（Flask 服务 / 浏览器界面）` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |

### `.github/PULL_REQUEST_TEMPLATE.md`

6 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 30 | `` - [ ] `make ci` or `uv run python scripts/ci_gate.py` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 31 | ``- [ ] `make vscode-check` or `uv run python scripts/ci_gate.py --with-vscode` (VS Code or release)`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 34 | ``- [ ] `make docs-check` (public Python APIs / docstrings)`` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 38 | ``- [ ] Web UI (in `src/ai_intervention_agent/`: `static/`, `templates/`, `web_ui*.py`)`` | Name `crates/ai-intervention-agent/src` for code. The `static`, `icons`, `sounds` and `templates` folders keep their path. |
| 40 | ``- [ ] MCP server / runtime (in `src/ai_intervention_agent/`: `task_queue.py`, `web_ui_routes/`)`` | `task_queue.py` is removed. Name `crates/ai-intervention-agent/src/tasks/queue.rs` instead. |
| 42 | ``- [ ] CI / release (`.github/workflows/`, `scripts/ci_gate.py`, `scripts/package_vscode_vsix.mjs`)`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |

### `.github/PULL_REQUEST_TEMPLATE.zh-CN.md`

6 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 29 | `` - [ ] `make ci` 或 `uv run python scripts/ci_gate.py` `` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 30 | ``- [ ] `make vscode-check` 或 `uv run python scripts/ci_gate.py --with-vscode`（动扩展或发布前）`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 33 | ``- [ ] `make docs-check`（公共 Python API / docstring）`` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 37 | ``- [ ] Web UI（在 `src/ai_intervention_agent/` 下：`static/`、`templates/`、`web_ui*.py`）`` | Name `crates/ai-intervention-agent/src` for code. The `static`, `icons`, `sounds` and `templates` folders keep their path. |
| 39 | ``- [ ] MCP server / runtime（在 `src/ai_intervention_agent/` 下：`task_queue.py`、`web_ui_routes/`）`` | `task_queue.py` is removed. Name `crates/ai-intervention-agent/src/tasks/queue.rs` instead. |
| 41 | ``- [ ] CI / 发布（`.github/workflows/`、`scripts/ci_gate.py`、`scripts/package_vscode_vsix.mjs`）`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |

### `.github/SECURITY.md`

4 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 7 | ``Only the **latest minor** on `main` gets security fixes. Older minors are end-of-life when a new minor ships on PyPI and Open VSX.`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 11 | `\| Latest minor on PyPI / Open VSX     \| ✅ Supported   \|` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 32 | `- Coordinated disclosure: GitHub Security Advisory after the fix ships (PyPI / Open VSX). Reporters are credited unless they ask to stay anonymous.` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 36 | ``Default (`uvx ai-intervention-agent`) binds the Web UI to `127.0.0.1`. If you set`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |

### `.github/SECURITY.zh-CN.md`

4 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 7 | ``只有 `main` 上的**最新 minor**会收到安全修复。新 minor 发布到 PyPI / Open VSX 后，旧 minor 即 EOL。`` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 11 | `\| PyPI / Open VSX 上的最新 minor \| ✅ 支持     \|` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 32 | `- 协同披露：补丁上线（PyPI / Open VSX）后发布 GitHub Security Advisory；除非要求匿名，会在 advisory 中致谢。` | Remove the PyPI badge, link and mention. Name the release page instead. Publishing is deferred. |
| 36 | ``默认（`uvx ai-intervention-agent`）将 Web UI 绑在 `127.0.0.1`。若设置`` | Say how to get the Rust binary: a release download or `cargo install --path crates/ai-intervention-agent`. Publishing is deferred. |

### `.github/SUPPORT.md`

2 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 21 | ``2. Confirm you are on the latest release (`pip install -U ai-intervention-agent`; VS Code from Open VSX or [Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest)).`` | Remove the pip route. There is no PyPI package. |
| 23 | ``4. Reproduce on published code: `uv run python scripts/manual_test.py --port 8080 --verbose`.`` | `scripts/manual_test.py` is removed. Name `ai-intervention-agent web --prompt ...` (same flags) instead. |

### `.github/SUPPORT.zh-CN.md`

2 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 21 | ``2. 确认在最新版本（`pip install -U ai-intervention-agent`；VS Code 从 Open VSX 或 [Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest) 安装）。`` | Remove the pip route. There is no PyPI package. |
| 23 | ``4. 在发布代码上复现：`uv run python scripts/manual_test.py --port 8080 --verbose`。`` | `scripts/manual_test.py` is removed. Name `ai-intervention-agent web --prompt ...` (same flags) instead. |

### `scripts/README.md`

30 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 4 | ``[`ci_gate.py`](ci_gate.py) or `.github/workflows/*.yml`.`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 13 | ``\| `make ci` \| `uv run --frozen python scripts/ci_gate.py` \|`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 14 | ``\| `make coverage` \| `uv run --frozen python scripts/ci_gate.py --with-coverage` \|`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 15 | ``\| `make vscode-check` \| `uv run --frozen python scripts/ci_gate.py --with-vscode` \|`` | `scripts/ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 16 | ``\| `make docs` \| `uv run --frozen python scripts/generate_docs.py --lang en` + `--lang zh-CN` \|`` | `scripts/generate_docs.py` is removed. Drop the mention. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 17 | ``\| `make docs-check` \| `uv run --frozen python scripts/generate_docs.py --lang en --check` + `--lang zh-CN --check` \|`` | `scripts/generate_docs.py` is removed. Drop the mention. Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 18 | ``\| `make lint` \| `uv run --frozen ruff format .` + `uv run --frozen ruff check .` + `uv run --frozen ty check .` \|`` | Name the jobs of the new `test.yml` or the Makefile target that replaces it (see `ci.md`). |
| 19 | ``\| `make test` \| `uv run --frozen pytest -q` (no i18n / minify gates) \|`` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 25 | ``CI calls [`ci_gate.py`](ci_gate.py) directly; the Makefile is for local use.`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 34 | ``- [`ci_gate.py`](ci_gate.py): `uv sync` → `ruff format` → `ruff check` → `ty` →`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 37 | `` `generate_docs.py --check` (en, zh-CN) → `bump_version.py --check` → `` | `generate_docs.py` is removed. Drop the mention. |
| 38 | `` `minify_assets.py` → `precompress_static.py` → `pytest` (optional coverage) → `` | Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 43 | ``## i18n static gates (consumed by `ci_gate.py`)`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 79 | ``baseline are both `0`. Pre-commit and `ci_gate.py` both run it.`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |
| 96 | ``- [`generate_docs.py`](generate_docs.py): `docs/api/` (English, signatures only) and`` | `generate_docs.py` is removed. Drop the mention. |
| 97 | `` `docs/api.zh-CN/` (Chinese, with the docstrings) from the Python source; `--check` `` | Replace the Python mention with the Rust equivalent, or drop it. |
| 107 | `static assets so Flask can serve precompressed bundles.` | Name the Rust server. `ai-intervention-agent web` serves HTTP itself, so there is no WSGI server to choose. |
| 113 | ``- [`bump_version.py`](bump_version.py): sync version in `pyproject.toml`,`` | Name `Cargo.toml` for the product metadata. `pyproject.toml` stays only for the Python tools. |
| 136 | ``- [`dependency_audit.py`](dependency_audit.py): `uv export` + `pip-audit` for the`` | Name `cargo audit` once it is set up. `npm audit` stays. |
| 137 | `` locked Python set and `uv pip compile --resolution lowest-direct` + `pip-audit` `` | Name `cargo audit` once it is set up. `npm audit` stays. |
| 146 | ``- [`perf_e2e_bench.py`](perf_e2e_bench.py): Web UI latency benchmark: import,`` | `perf_e2e_bench.py` is removed. Drop the mention. |
| 148 | ``- [`perf_gate.py`](perf_gate.py): compares a fresh bench snapshot to committed`` | `perf_gate.py` is removed. Drop the mention. |
| 151 | ``- [`perf_report.py`](perf_report.py): JSON report with env metadata;`` | `perf_report.py` is removed. Drop the mention. |
| 158 | ``- [`manual_test.py`](manual_test.py): interactive Web UI smoke (config, health,`` | `manual_test.py` is removed. Name `ai-intervention-agent web --prompt ...` (same flags) instead. |
| 160 | ``- [`test_mcp_client.py`](test_mcp_client.py): auto-reply (countdown resubmit) check`` | `test_mcp_client.py` is removed. Name `cargo xtask contract mcp-verify`, `tools/golden/mcp_client_check.py` instead. |
| 163 | ``- [`smoke_test_r50.py`](smoke_test_r50.py): live server smoke: SSE stats JSON,`` | `smoke_test_r50.py` is removed. Name `cargo xtask contract verify sse` instead. |
| 166 | ``red-team on both `i18n.js` copies with frozen time.`` | `i18n.js` is removed. Name `crates/aiia-ui/`, `crates/aiia-ui-web/`, `crates/aiia-ui-core/` instead. |
| 167 | `` - [`silent_failure_audit.py`](silent_failure_audit.py): `except Exception: pass` `` | `silent_failure_audit.py` is removed. Name cargo clippy instead. |
| 174 | ``- [`run_coverage.sh`](run_coverage.sh): pytest with `--cov`; optional HTML/XML`` | `run_coverage.sh` is removed. Drop the mention. Say `cargo test --workspace` for behavior that moved to Rust. Name `pytest` only for the files that `tests.tsv` keeps. |
| 181 | ``or if claims about `ci_gate.py` / the Makefile drift from the code.`` | `ci_gate.py` is removed. Name the jobs of `.github/workflows/test.yml` (see `ci.md`) instead. |

### `tools/ui-dev/README.md`

3 statements.

| Line | Text | Write instead |
| ---: | --- | --- |
| 3 | ``The Rust page (`crates/aiia-ui`, built to WebAssembly) is not served by the Rust server yet. Until it is, these tools put it in front of the Python oracle. The oracle answers the API. A proxy serves a copy of the oracle's HTML shell with the WebAssembly loader in place of the old scripts. Everyth...`` | Replace the Python mention with the Rust equivalent, or drop it. |
| 16 | ``3. `export AIIA_ORACLE_PYTHON=<repo>/.venv/bin/python` (the Python that can import the baseline). If your worktree has no `.venv`, use the one of the main checkout: `/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python`.`` | Replace the Python mention with the Rust equivalent, or drop it. |
| 33 | ``\| `startOracle({ work, prompt, options, env })` \| Starts the Python Web UI on a free port with a fresh state directory. Returns `{ port, base, state, configPath, render(lang), setLanguage(lang), stop() }`. `prompt` and `options` make the first task. \|`` | Replace the Python mention with the Rust equivalent, or drop it. |
