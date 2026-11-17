# 支持渠道

> [English](./SUPPORT.md) | 简体中文

本文说明各类问题该走哪条渠道。开 issue 前先扫一眼。

## 渠道选择

| 主题 | 渠道 |
| --- | --- |
| 可复现缺陷 | [Bug issue][bug] |
| 功能请求 | [Feature issue][feat] |
| 讨论或提问 | [GitHub Discussions][disc] |
| 安全漏洞 | [私有 advisory][ghsa]，见 [`SECURITY.zh-CN.md`](SECURITY.zh-CN.md) |
| 发布或打包 | GitHub issue，标题加 `[release]` |
| 文档问题 | GitHub issue，加 `documentation` 标签 |

## 开 issue 前

1. 搜索现有 issue 与 discussion。
2. 确认在最新版本（`pip install -U ai-intervention-agent`；VS Code 从 Open VSX 或 [Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest) 安装）。
3. 阅读 [`README.zh-CN.md`](../README.zh-CN.md)、[`docs/troubleshooting.zh-CN.md`](../docs/troubleshooting.zh-CN.md)、[`docs/configuration.zh-CN.md`](../docs/configuration.zh-CN.md)、[`docs/mcp_tools.zh-CN.md`](../docs/mcp_tools.zh-CN.md)。
4. 在发布代码上复现：`uv run python scripts/manual_test.py --port 8080 --verbose`。
5. 准备日志：VS Code 设 `ai-intervention-agent.logLevel = "debug"`；独立 server 设 `AI_INTERVENTION_AGENT_LOG_LEVEL=DEBUG`。

## 响应预期

由维护者驱动的开源项目，尽力而为：

- issue：1–3 个工作日确认。
- 安全：72 小时内（完整时间线见 [`SECURITY.zh-CN.md`](SECURITY.zh-CN.md)）。
- PR：CI 通过后按提交顺序 review；安全修复优先。

某帖两周无回复可礼貌顶一次。

## 不在此处理

- Claude / Cursor / VS Code 怎么用（问厂商）。
- 通用编程教程（更适合 Stack Overflow）。
- 定制承包集成。

## 赞助

暂不接受付费赞助。高质量 bug 报告、范围清晰的 PR 与文档补丁最有帮助。

[bug]: https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml
[feat]: https://github.com/xiadengma/ai-intervention-agent/issues/new?template=feature_request.yml
[disc]: https://github.com/xiadengma/ai-intervention-agent/discussions
[ghsa]: https://github.com/xiadengma/ai-intervention-agent/security/advisories/new
