# Brief W28: the 2026-07-28 protocol era of the MCP server

Slice name: `mcp-modern`. Branch: `rust-rewrite-mcp-modern`. Read `docs/rust-rewrite/worker-guide.md` first.

## Goal

The Python server uses the `mcp` SDK 2.3.0. That SDK serves two protocol eras on one stdio stream. The handshake era (2024-11-05 to 2025-11-25) starts with `initialize`. The 2026-07-28 era has no handshake: each request carries the protocol version in `_meta`, and `server/discover` describes the server. The Rust server speaks the handshake era only. A client that insists on discovery fails against it. Your slice makes the Rust server answer the 2026-07-28 era with the same bytes as Python, and keeps the handshake era unchanged.

The scenario `mcp_modern_discover` records the difference. It sits in `contract/mcp/pending.txt`. Remove it from the list when it passes.

## Python to port (read every line)

- `.venv/lib/python3.13/site-packages/mcp/server/lowlevel/server.py`: how the server decides the era of a message, what it does with `server/discover`, with a request that has no `_meta` version, with a version it does not support, and with `notifications/*`. Use `rg --no-ignore` here. The `.venv` is ignored by git.
- `.venv/lib/python3.13/site-packages/mcp_types/_v2026_07_28/__init__.py`, `mcp_types/version.py`, `mcp_types/methods.py`: the wire types, the meta keys (`io.modelcontextprotocol/protocolVersion`, `.../clientInfo`, `.../clientCapabilities`, `.../serverInfo`), `resultType`, `ttlMs`, `cacheScope`, `supportedVersions`, and the method list of the era.
- `.venv/lib/python3.13/site-packages/mcp/client/_probe.py` and `client.py`: how a client probes with `server/discover` and falls back to `initialize`. The Rust server must answer the probe in the way that the client expects, so test with this client (below).
- The repository code that sets server info, icons, instructions and capabilities: `server.py` and `server_info`-related code in `src/ai_intervention_agent/`. The Rust side is `mcp/server_info.rs` and `mcp/protocol.rs`.

## What exists

- `crates/ai-intervention-agent/src/mcp/rpc.rs`: the JSON-RPC loop, one message per line. `RpcPeer` sends requests and notifications to the client. The loop decides now that a connection is in the handshake era.
- `mcp/protocol.rs`: protocol versions and the negotiation of `initialize`.
- `mcp/server.rs`, `mcp/tool.rs`, `mcp/server_info.rs`: the methods, the tool list, the description and the resources.
- `contract/mcp/mcp_modern_discover.json` and its golden: the one scenario of the era. The MCP scenario driver is in `crates/aiia-contract/src/mcp/`. Read `docs/rust-rewrite/api/mcp.md` for the seams.

## What to build

1. The era of a message. Find out in the SDK source how Python decides it: by the `_meta` key of the version in each request, by the state of the session, or both. A request in the new era needs no `initialize`. The first message that is not in the envelope of the new era fixes the handshake era for the connection (confirm this in the SDK source and in a scenario, do not assume it).
2. `server/discover`: the reply with `_meta` server info (with the four icons), `ttlMs`, `cacheScope`, `supportedVersions`, `capabilities` (note `extensions`), `instructions`, `resultType`. Compare the golden byte by byte. The icons and the instructions are the same data as the `initialize` reply. Do not copy them.
3. The other methods in the new era: `tools/list`, `tools/call`, `resources/list`, `resources/read`, `prompts/list`, `ping`, `logging/setLevel`, and what the SDK says about subscriptions, progress, cancellation and `resultType` on each reply. Each reply must equal the Python reply. Record scenarios against the Python server first and read what it does, then make Rust match.
4. Errors: a version that the server does not support, a request with a meta that is malformed, a method that the era does not have, a tool call with bad arguments. The error code and the message are part of the contract.
5. A client in auto mode. The `mcp` client probes with `server/discover` and falls back to `initialize`. After your change, the probe must succeed on the Rust server, and the client must reach the tool in both eras.

## Tests you must write

1. MCP scenarios in `contract/mcp/`, recorded from the Python server, named `mcp_modern_<case>`. Cover each method of item 3 and each case of item 4. Keep `mcp_modern_discover` and remove it from the pending list.
2. A mixed-era scenario: a handshake first and then a message in the new envelope, and the reverse. The result is what Python does. Record it.
3. A tool call in the new era that waits for a Web UI answer, with the progress and cancel paths. Use the same fixtures as `mcp_call_*`.
4. An integration test that runs the real `mcp` Python client in auto mode against the Rust binary (it may be a script in `tools/` that `cargo xtask` or a Rust test starts when `AIIA_ORACLE_PYTHON` is set). It must reach the tool and get the same text as the Python server gives.
5. `cargo xtask contract mcp-verify` stays green. Do not edit another slice's golden.

## Out of scope

Local images (`local-images`), the notifier (`mcp-notifier`), the Web UI provider (`service-client`). Another worker changes `mcp/server.rs` in the same period, so keep your edits there small and put new code in new files.

## Report

List every place where the Python era logic has a branch that you did not port, and why. Name every difference that you could not remove. Update `docs/rust-rewrite/api/mcp.md` (the sentence on the 2026-07-28 era) and write `docs/rust-rewrite/api/mcp-modern.md` in the form of the other maps.
