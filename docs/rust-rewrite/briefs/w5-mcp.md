# Brief W5: MCP server

Slice name: `mcp`. Branch: `rust-rewrite-mcp`.

## Goal

Port the MCP server process: the stdio MCP server with the `interactive_feedback` tool and the `aiia://server/info` resource, the logic that creates a task in the Web UI and waits for the answer, and the command line of the MCP mode. An MCP client must not be able to tell the Rust server from the Python server: same `initialize` answer, same tool schema and description, same results, same errors.

## Python files to port (read every one in full)

- `server.py` (the `FastMCP` instance, tool registration and annotations, middleware, `server_info_resource`, `main`, `_cli_main`, `--version`, `--help`, `--print-config`, secret redaction, shutdown cleanup)
- `server_feedback.py` (the tool: input validation and aliases, message and option cleaning, image processing and local image embedding, creating the task through HTTP, waiting through SSE with a polling fallback, deadline probing, giving-up and resubmit logic, Web UI loss detection and revival, signal and exit safety nets, retraction of Bark pushes at exit)
- `server_config.py` (`WebUIConfig`, `FeedbackConfig`, backend timeout calculation, prompt suffixes, `clean_predefined_options`, task ids, URL helpers, image block building, `parse_structured_response`)
- `mcp_tool_call_metrics.py`, `process_meta.py` (build info: port it as `crate::process_meta`; the Web UI routes use it too)
- `feedback_types.py` is already in `aiia-types`.
- Read the tests under `tests/` that name these modules.

Already done, use them: `notify/bark_options.rs` (`BARK_FULL_MESSAGE_KEY`, `BARK_FULL_MESSAGE_MAX`, `as_flag`), `constants.rs`, `clock.rs`, `pycompat.rs`, `config/model.rs` (typed sections; the config worker is extending them in parallel, read through `ConfigHandle::snapshot()` and do not copy types), `aiia-types` (`FeedbackResult`, `FeedbackImage`), the clap CLI in `cli.rs` (you may extend it for the MCP mode: `--version`, `--print-config`).

## Rust modules you own

`crates/ai-intervention-agent/src/mcp/`, `src/process_meta.rs` (new), `src/main.rs` (the MCP-mode flow only; the `web` subcommand flow stays), and the harness extension described below.

## Boundaries with slices that run in parallel

- The Web UI process manager (`service_manager.py`: spawning the Web UI, start lock, version replacement, lease keeping) is another worker's later slice. Define a small trait in `mcp/` for what you need from it: ensure a Web UI is reachable and give back its base URL, an authentication header, and a way to keep a lease. Ship one implementation, `AttachOnly`, that reads host, port and token from the config, checks `/api/health`, and fails clearly when nothing answers. Tests run against a Web UI that the test harness starts. The lead adds the spawning implementation later.
- Task creation and result fetching are HTTP calls to the Web UI (`POST /api/tasks`, `GET /api/tasks/<id>`, `/api/events`, and so on). Build a typed client in `mcp/web_client.rs`. The routes are served by the Python oracle now and by the Rust server later. Do not implement them.
- The notification manager is another worker's slice. Call it through a trait (`NewTaskNotifier`) that you define. Provide a no-op implementation for tests.

## Tests you must write

1. Extend the contract harness (`crates/aiia-contract`) with an MCP scenario kind: a script of JSON-RPC messages over stdio, with the ability to run HTTP steps against the Web UI in between (for example submit an answer to the task that the tool call created, while the call is blocked), and to capture ids from earlier answers. Record against the Python MCP server (command: the oracle Python with `-m ai_intervention_agent.server` or the console script), normalize volatile fields (pids, timestamps, uptime, paths), replay against the Rust binary. Both servers talk to the same kind of Web UI: the Python oracle Web UI that the harness starts on a free port with an isolated state directory and a config that points the MCP server at it. Put scenarios in `contract/mcp/`.
2. Scenarios (prefix `mcp_`): `initialize`, `tools/list`, `resources/list`, `resources/read` of `aiia://server/info`, `tools/call interactive_feedback` for: a plain message, aliases (`summary`, `prompt`, `options`), predefined options in each accepted shape, a removed parameter (must fail like Python), blank message, oversize message, answers with text only, with options only, with an image, auto-resubmit timeout, a Web UI that is not running, a Web UI that dies mid-call, and a cancelled call. Unknown tool, bad arguments, unknown resource.
3. Vectors for the pure functions of `server_config.py` and `server_feedback.py`: option cleaning, prompt suffix, timeout calculation, structured response parsing, image mime sniffing, file size formatting, redaction, URL helpers.

## Details that need care

- The tool description and the JSON schema that `FastMCP` generates from the `Field(...)` descriptions are part of the contract. Compare the full `tools/list` answer with a golden. Write the schema by hand if the `rmcp` derive does not give the same JSON.
- MCP protocol version, capabilities, `instructions`, `serverInfo` (name, version, icons, website URL) must match what the client sees now.
- `rmcp` is the official Rust SDK (v3). Check its API on docs.rs before you design.
- The FastMCP middleware (error transformation, rate limiting, timing, logging) changes what a client observes. Port the observable parts.

## Out of scope

The Web UI HTTP routes, spawning the Web UI, the notification providers, config file handling.
