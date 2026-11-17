# Support

> English | [简体中文](./SUPPORT.zh-CN.md)

This page lists where to send a question so it gets a useful answer. Skim it before opening an issue.

## Choose a channel

| Topic | Channel |
| --- | --- |
| Reproducible defect | [Bug report issue][bug] |
| Feature request | [Feature request issue][feat] |
| Open discussion or question | [GitHub Discussions][disc] |
| Security vulnerability | [Private advisory][ghsa]; see [`SECURITY.md`](SECURITY.md) |
| Release or packaging | GitHub issue with `[release]` in the title |
| Documentation gap | GitHub issue with the `documentation` label |

## Before you open an issue

1. Search existing issues and discussions.
2. Confirm you are on the latest release (`pip install -U ai-intervention-agent`; VS Code from Open VSX or [Releases](https://github.com/xiadengma/ai-intervention-agent/releases/latest)).
3. Read [`README.md`](../README.md), [`docs/troubleshooting.md`](../docs/troubleshooting.md), [`docs/configuration.md`](../docs/configuration.md), [`docs/mcp_tools.md`](../docs/mcp_tools.md).
4. Reproduce on published code: `uv run python scripts/manual_test.py --port 8080 --verbose`.
5. Collect logs: `ai-intervention-agent.logLevel = "debug"` in VS Code, or `AI_INTERVENTION_AGENT_LOG_LEVEL=DEBUG` for the server.

## Response expectations

Maintainer-driven open source, best-effort:

- Issues: acknowledgement in 1–3 business days.
- Security: within 72 hours ([`SECURITY.md`](SECURITY.md) has the full timeline).
- Pull requests: reviewed in arrival order after CI; security fixes go first.

Bump a silent thread once after two weeks.

## Out of scope

- How to use Claude, Cursor, or VS Code (ask the vendor).
- General programming tutorials (Stack Overflow fits better).
- Bespoke contracted integrations.

## Sponsoring

Paid sponsorships are not accepted. High-quality bug reports, scoped PRs, and doc patches help most.

[bug]: https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml
[feat]: https://github.com/xiadengma/ai-intervention-agent/issues/new?template=feature_request.yml
[disc]: https://github.com/xiadengma/ai-intervention-agent/discussions
[ghsa]: https://github.com/xiadengma/ai-intervention-agent/security/advisories/new
