# Security Policy

> English | [简体中文](./SECURITY.zh-CN.md)

## Supported versions

Only the **latest minor** on `main` gets security fixes. Older minors are end-of-life when a new minor ships on PyPI and Open VSX.

| Version                             | Status         |
| ----------------------------------- | -------------- |
| Latest minor on PyPI / Open VSX     | ✅ Supported   |
| Every older minor                   | ❌ End-of-life |

For a backport to an older line, open a discussion first. We decide case by case from CVSS and exposure.

## Reporting a vulnerability

**Do not open a public GitHub issue.**

Preferred channel:

1. [Security tab → Report a vulnerability][ghsa] (private advisory, maintainers only).
2. Include: component (Web UI / VS Code extension / MCP server / AppleScript executor), version, reproduction, impact (RCE / XSS / secret leak / DoS / …).
3. Attach PoC binaries or screenshots inside the advisory, not in public channels.

If GitHub is unavailable, email the maintainer from the address on `@xiadengma`'s profile. Subject: `[SECURITY] ai-intervention-agent`.

## Disclosure policy

- Acknowledgement: within **72 hours**.
- Triage and fix ETA: within **7 days** of acknowledgement.
- Coordinated disclosure: GitHub Security Advisory after the fix ships (PyPI / Open VSX). Reporters are credited unless they ask to stay anonymous.

## Hardening for non-loopback deployments

Default (`uvx ai-intervention-agent`) binds the Web UI to `127.0.0.1`. If you set
`AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0`, these endpoints are reachable on your LAN and return
your private data:

- `GET /api/get-notification-config`: the full `notification` config, including the credential `bark_device_key`.
- `GET /api/get-feedback-prompts`: your saved feedback prompt library.

They are not redacted at the HTTP boundary so Settings can round-trip values. If you bind outside loopback:

1. Set `network_security.allowed_networks` in `config.toml` to the smallest trusted CIDR (e.g. `["192.168.1.0/24"]`). This ACL is separate from `*_WEB_UI_HOST` and is not overridden by it.
2. Prefer `ssh -L 8080:127.0.0.1:8080 user@remote` over binding `0.0.0.0` (use your `web_ui.port` in place of 8080).
3. For ad-hoc inspection, `ai-intervention-agent --print-config` redacts secret-like keys (`*_device_key`, `*_token`, `*_secret`, `password`, `*_api_key`, …). The HTTP API does not.

Pick bind interface, `allowed_networks`, or SSH tunnel to match your threat model. For stricter API redaction (e.g. a kiosk UI), open a discussion.

## Out of scope

- Vulnerabilities in dependencies (report upstream; Dependabot opens patch PRs here).
- Issues that need local shell or filesystem access the user already has (AppleScript executor is local-only; see **AppleScript executor (macOS only) · security model** in [`packages/vscode/README.md`](../packages/vscode/README.md)).
- Social engineering of maintainers.

[ghsa]: https://github.com/xiadengma/ai-intervention-agent/security/advisories/new
