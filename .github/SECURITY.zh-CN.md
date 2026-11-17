# 安全策略

> [English](./SECURITY.md) | 简体中文

## 支持的版本

只有 `main` 上的**最新 minor**会收到安全修复。新 minor 发布到 PyPI / Open VSX 后，旧 minor 即 EOL。

| 版本                           | 状态        |
| ------------------------------ | ----------- |
| PyPI / Open VSX 上的最新 minor | ✅ 支持     |
| 所有更旧的 minor               | ❌ EOL      |

需要向旧线回移补丁时先开 discussion，我们按 CVSS 与暴露面逐例决定。

## 报告漏洞

**不要在公开 issue 里披露。**

首选：

1. [Security 标签页 → Report a vulnerability][ghsa]（仅维护者可见的 private advisory）。
2. 写明：组件（Web UI / VS Code 扩展 / MCP server / AppleScript executor）、版本、复现步骤、影响（RCE / XSS / 密钥泄漏 / DoS 等）。
3. PoC 二进制或截图放在 advisory 内，不要贴到公开频道。

GitHub 不可用时，通过 `@xiadengma` 主页所列邮箱联系维护者，主题带 `[SECURITY] ai-intervention-agent`。

## 披露节奏

- 确认收到：**72 小时**内。
- 定级与修复 ETA：确认后 **7 天**内给出。
- 协同披露：补丁上线（PyPI / Open VSX）后发布 GitHub Security Advisory；除非要求匿名，会在 advisory 中致谢。

## 非 loopback 部署加固

默认（`uvx ai-intervention-agent`）将 Web UI 绑在 `127.0.0.1`。若设置
`AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0`，下列端点对局域网可达，且响应含用户凭证：

- `GET /api/get-notification-config`：完整 `notification` 配置，含 `bark_device_key`。
- `GET /api/get-feedback-prompts`：已保存的反馈 prompt 库。

HTTP 边界不做 redact，以便 Settings 往返编辑。绑定到 loopback 之外时请：

1. 在 `config.toml` 将 `network_security.allowed_networks` 设为最小可信 CIDR（如 `["192.168.1.0/24"]`）。该 ACL 与 `*_WEB_UI_HOST` 独立，env 不会覆盖它。
2. 优先 `ssh -L 8080:127.0.0.1:8080 user@remote`，而不是绑 `0.0.0.0`（把 8080 换成你的 `web_ui.port`）。
3. 临时排查可用 `ai-intervention-agent --print-config`，会自动 redact 敏感 key（`*_device_key`、`*_token`、`*_secret`、`password`、`*_api_key` 等）；HTTP API 不会。

按威胁模型选择绑定、CIDR 或 SSH 隧道。若需要更严的 API redact（如 kiosk UI），请开 discussion。

## 非受理范围

- 依赖中的漏洞：报上游；本仓 Dependabot 会为 patch 升级开 PR。
- 需本机 shell / 写盘权限才能触发的问题：AppleScript executor 仅本机运行，见 [`packages/vscode/README.zh-CN.md`](../packages/vscode/README.zh-CN.md) **AppleScript executor（仅 macOS）· 安全模型**。
- 针对维护者的社会工程。

[ghsa]: https://github.com/xiadengma/ai-intervention-agent/security/advisories/new
