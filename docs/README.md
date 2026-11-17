# Documentation index

Long-form docs for `ai-intervention-agent`. Pick the group that matches what you are doing.

> 中文版：[`README.zh-CN.md`](README.zh-CN.md)

## Use and configure

- [`product.md`](product.md) · [`zh-CN`](product.zh-CN.md): what the product does, its core features, and how one question flows.
- [`configuration.md`](configuration.md) · [`zh-CN`](configuration.zh-CN.md): every `config.toml` setting, with its default and when a change takes effect.
- [`deployment.md`](deployment.md) · [`zh-CN`](deployment.zh-CN.md): run it on a desktop, or behind a WSGI server or reverse proxy. Includes SSE buffering and the single-worker queue limit.
- [`troubleshooting.md`](troubleshooting.md) · [`zh-CN`](troubleshooting.zh-CN.md): common problems, each with symptom, cause, and fix.
- [`mcp_tools.md`](mcp_tools.md) · [`zh-CN`](mcp_tools.zh-CN.md): the server metadata and the input and output of the `interactive_feedback` tool.

## Operate

- [`observability/README.md`](observability/README.md) · [`zh-CN`](observability/README.zh-CN.md): Prometheus metrics, the health endpoint, and the Grafana dashboards.
- [`performance.md`](performance.md) · [`zh-CN`](performance.zh-CN.md): cold start of the MCP server, and how the web assets are built and cached.
- [`noise-levels.md`](noise-levels.md) · [`zh-CN`](noise-levels.zh-CN.md): how loud an event may be on each channel (screen reader, toast, log, status bar).
- [`security/dependency-audit.md`](security/dependency-audit.md): the dependency audit gate and its npm exceptions.
- [`../.github/SECURITY.md`](../.github/SECURITY.md): how to report a vulnerability, and which versions get fixes.

## Contribute

- [`architecture.md`](architecture.md) · [`zh-CN`](architecture.zh-CN.md): components, the task flow, and the runtime invariants.
- [`workflow.md`](workflow.md) · [`zh-CN`](workflow.zh-CN.md): the Web UI smoke test, the local CI gate, and the release flow.
- [`i18n.md`](i18n.md): how `t()` works at run time, what each `check_i18n_*.py` gate checks, and how to add a locale.
- [`contributor-guide-invariant-tests.md`](contributor-guide-invariant-tests.md) · [`zh-CN`](contributor-guide-invariant-tests.zh-CN.md): how to write and keep the invariant tests (`tests/test_*_invariant_*.py`).
- [`api/index.md`](api/index.md) · [`api.zh-CN/index.md`](api.zh-CN/index.md): the Python module reference, generated from the source. Run `make docs` to regenerate both trees. Run `make docs-check` to find drift.

## Release

- [`release-checklist.md`](release-checklist.md): the steps to run before you push a release tag.
- [`release-recovery.md`](release-recovery.md) · [`zh-CN`](release-recovery.zh-CN.md): what to do when a release step fails halfway.

## Languages

User-facing pages exist in English (`<name>.md`) and Simplified Chinese (`<name>.zh-CN.md`). These pages exist in one language only: [`i18n.md`](i18n.md), [`release-checklist.md`](release-checklist.md), and [`security/dependency-audit.md`](security/dependency-audit.md), all in English.
