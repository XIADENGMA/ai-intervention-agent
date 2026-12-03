# cutover-docs-1: user documents for the Rust product

Slice W32 rewrites 19 user documents (English and Chinese twins together) so that each statement is true for the Rust binary. This file records what was checked, with the command and the result. Every command ran in the worktree on the branch `rust-rewrite-cutover-docs-1`, with the debug build of `ai-intervention-agent` unless the row says release.

## Checks by document

| Document (twins) | Command | Result |
| --- | --- | --- |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `ai-intervention-agent web --help` | Flags `--host` (127.0.0.1), `--port` (8080), `--external-base-url`, `--trusted-hosts`, `--mdns-hostname` (ai.local) and `--exit-when-unused` exist with those defaults. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `ai-intervention-agent web --prompt "" --port 8080` while another program holds 8080 | Prints `Port 8080 is in use by another program...` on stderr. Exit status 1. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `AI_INTERVENTION_AGENT_WEB_UI_PORT=18099 AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0 ai-intervention-agent web --prompt ""` | The process still tries port 8080. `web` ignores both variables. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | edit `network_security.blocked_ips` in the config of a running Web UI, then `curl -H 'X-Forwarded-For: 192.168.1.5' /api/tasks` | 200 before the edit takes effect, 403 after 4 s, 200 after the file is restored. No restart. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `curl -H 'Origin: http://evil.example' http://127.0.0.1:<port>/api/feedback` | 403. `GET /api/feedback` counts as a state-changing request. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `rg -n "PUBLIC_PATHS" crates/ai-intervention-agent/src/web/auth.rs` | `/api/health` and `/api/system/health` are open to the token wall. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `xtask contract verify sse webcore_wall webcore_proxy webcore_cross_origin webcore_hosts misc_apidocs system_obs_health` | 46 scenarios: 46 pass, 0 pending, 0 fail. |
