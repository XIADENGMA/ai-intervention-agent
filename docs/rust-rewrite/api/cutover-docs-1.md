# cutover-docs-1: user documents for the Rust product

Slice W32 rewrites 19 user documents (English and Chinese twins together) so that each statement is true for the Rust binary. This file records what was checked, with the command and the result. Every command ran in the worktree on the branch `rust-rewrite-cutover-docs-1`, with the debug build of `ai-intervention-agent` unless the row says release.

## Checks by document

| Document (twins) | Command | Result |
| --- | --- | --- |
| `README.md`, `README.zh-CN.md` | `cargo xtask build-ui` | Builds the page into `crates/ai-intervention-agent/assets/wasm/` with `wasm32-unknown-unknown`, `wasm-bindgen` 0.2.130 and `wasm-opt`. Exit 0. |
| `README.md`, `README.zh-CN.md` | `cargo install --locked --path crates/ai-intervention-agent --root <dir>` | Exit 0. Installs `<dir>/bin/ai-intervention-agent`. `--version` prints `ai-intervention-agent 1.9.2`. |
| `README.md`, `README.zh-CN.md` | `cargo build --release -p ai-intervention-agent` | `Finished` after the install (the artifacts were reused). The binary is `target/release/ai-intervention-agent` of the target folder. |
| `README.md`, `README.zh-CN.md` | `xtask contract mcp-verify --binary <installed binary>` | 115 scenarios: 115 pass, 0 pending, 0 fail. The binary with no argument is the MCP stdio server. |
| `README.md`, `README.zh-CN.md` | `ai-intervention-agent web --port <p>` and `curl /` on the installed binary, without and with `AIIA_WASM_UI=1` | Without: the page loads `static/js/app.js`. With: the page loads `boot.js`. |
| `README.md`, `README.zh-CN.md` | `AIIA_WASM_UI=1 ai-intervention-agent web` on a build with no `assets/wasm/manifest.json` | Exit 1 with `AIIA_WASM_UI asks for the WebAssembly page, but the folder assets/wasm has no manifest.json: run cargo xtask build-ui and build the server again`. |
| `README.md`, `README.zh-CN.md` | `ai-intervention-agent --print-config` with a fresh `HOME` on macOS | Creates `~/Library/Application Support/ai-intervention-agent/config.toml` with mode 600. The Windows row follows `user_config_dir` in `config/paths.rs`. |
| `README.md`, `README.zh-CN.md` | `curl https://pypi.org/pypi/ai-intervention-agent/json` and the latest GitHub release of the repository | PyPI has 1.9.2 as a `py3-none-any` wheel and an sdist (`requires_python >=3.11`). The release `v1.9.2` has the wheel, the sdist, a VSIX and a sigstore bundle. No Rust binary. The README says that no binaries exist and that the PyPI package is the earlier Python release. |
| `README.md`, `README.zh-CN.md` | Python script that rebuilds the two install links | Same encoding as the old links (base64 of compact JSON; the VS Code link is URL-encoded twice). The new links carry `command` `ai-intervention-agent` and no `args`. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `ai-intervention-agent web --help` | Flags `--host` (127.0.0.1), `--port` (8080), `--external-base-url`, `--trusted-hosts`, `--mdns-hostname` (ai.local) and `--exit-when-unused` exist with those defaults. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `ai-intervention-agent web --prompt "" --port 8080` while another program holds 8080 | Prints `Port 8080 is in use by another program...` on stderr. Exit status 1. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `AI_INTERVENTION_AGENT_WEB_UI_PORT=18099 AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0 ai-intervention-agent web --prompt ""` | The process still tries port 8080. `web` ignores both variables. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | edit `network_security.blocked_ips` in the config of a running Web UI, then `curl -H 'X-Forwarded-For: 192.168.1.5' /api/tasks` | 200 before the edit takes effect, 403 after 4 s, 200 after the file is restored. No restart. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `curl -H 'Origin: http://evil.example' http://127.0.0.1:<port>/api/feedback` | 403. `GET /api/feedback` counts as a state-changing request. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `rg -n "PUBLIC_PATHS" crates/ai-intervention-agent/src/web/auth.rs` | `/api/health` and `/api/system/health` are open to the token wall. |
| `docs/deployment.md`, `docs/deployment.zh-CN.md` | `xtask contract verify sse webcore_wall webcore_proxy webcore_cross_origin webcore_hosts misc_apidocs system_obs_health` | 46 scenarios: 46 pass, 0 pending, 0 fail. |
