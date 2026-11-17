# 文档索引

`ai-intervention-agent` 的长文档。按你要做的事挑一组。

> English version: [`README.md`](README.md)

## 使用与配置

- [`product.zh-CN.md`](product.zh-CN.md) · [`en`](product.md)：产品做什么、核心功能有哪些，以及一条提问怎样流转。
- [`configuration.zh-CN.md`](configuration.zh-CN.md) · [`en`](configuration.md)：`config.toml` 的每个配置项，含默认值和生效时机。
- [`deployment.zh-CN.md`](deployment.zh-CN.md) · [`en`](deployment.md)：在桌面上运行，或放在 WSGI 服务器、反向代理后面。含 SSE 缓冲要求和单 worker 队列限制。
- [`troubleshooting.zh-CN.md`](troubleshooting.zh-CN.md) · [`en`](troubleshooting.md)：常见问题，按「现象、原因、修复」组织。
- [`mcp_tools.zh-CN.md`](mcp_tools.zh-CN.md) · [`en`](mcp_tools.md)：服务器元数据，以及 `interactive_feedback` 工具的输入输出。

## 运维

- [`observability/README.zh-CN.md`](observability/README.zh-CN.md) · [`en`](observability/README.md)：Prometheus 指标、健康检查端点、Grafana 看板。
- [`performance.zh-CN.md`](performance.zh-CN.md) · [`en`](performance.md)：MCP 服务器的冷启动，以及 Web 静态资源的构建与缓存。
- [`noise-levels.zh-CN.md`](noise-levels.zh-CN.md) · [`en`](noise-levels.md)：一个事件在各通道（屏幕阅读器、toast、日志、状态栏）上可以多「响」。
- [`security/dependency-audit.md`](security/dependency-audit.md)：依赖审计门禁和 npm 例外（仅英文）。
- [`../.github/SECURITY.zh-CN.md`](../.github/SECURITY.zh-CN.md)：如何报告漏洞，哪些版本会收到修复。

## 参与贡献

- [`architecture.zh-CN.md`](architecture.zh-CN.md) · [`en`](architecture.md)：组件、任务流程和运行时不变量。
- [`workflow.zh-CN.md`](workflow.zh-CN.md) · [`en`](workflow.md)：Web UI 真机验证、本地 CI 门禁和发布流程。
- [`i18n.md`](i18n.md)：`t()` 在运行时怎么工作，每个 `check_i18n_*.py` 门禁检查什么，如何新增 locale（仅英文）。
- [`contributor-guide-invariant-tests.zh-CN.md`](contributor-guide-invariant-tests.zh-CN.md) · [`en`](contributor-guide-invariant-tests.md)：如何编写和维护不变量测试（`tests/test_*_invariant_*.py`）。
- [`api.zh-CN/index.md`](api.zh-CN/index.md) · [`api/index.md`](api/index.md)：由源码生成的 Python 模块参考。重新生成中英两份：`make docs`；检查是否漂移：`make docs-check`。

## 发布

- [`release-checklist.md`](release-checklist.md)：推送发布 tag 之前要跑的步骤（仅英文）。
- [`release-recovery.zh-CN.md`](release-recovery.zh-CN.md) · [`en`](release-recovery.md)：发布流程中途失败时怎么办。

## 语言

面向用户的页面提供英文（`<name>.md`）和简体中文（`<name>.zh-CN.md`）两个版本。只有一种语言的页面：[`i18n.md`](i18n.md)、[`release-checklist.md`](release-checklist.md)、[`security/dependency-audit.md`](security/dependency-audit.md)，都是英文。
