# AI Intervention Agent API Docs

English API reference (signatures-focused).

- Chinese version: [`docs/api.zh-CN/index.md`](../api.zh-CN/index.md)

## How it works

1. Your AI client calls the MCP tool `interactive_feedback`.
2. The MCP server ensures the Web UI process is running, then creates a task
   via HTTP (`POST /api/tasks`).
3. The browser (or VS Code Webview) renders the task using a **dual-channel**
   transport: SSE (`GET /api/events`, with `Last-Event-ID` resume) for
   real-time updates, and HTTP polling as a safety net when SSE drops.
4. When you submit feedback, the Web UI completes the task in the task queue.
5. The MCP server waits via SSE + a low-frequency HTTP poll
   (`GET /api/tasks/{task_id}`), then returns your feedback (text + images)
   back to the AI client.
6. Optionally, the MCP server triggers notifications (Bark / system / sound /
   web hints) based on your config. Bark URLs that resolve to loopback
   addresses are automatically suppressed and the Web UI surfaces a LAN-IP
   suggestion in the settings panel.

## Architecture

```mermaid
flowchart TD
  subgraph CLIENTS["AI clients"]
    AI_CLIENT["AI CLI / IDE<br/>(Cursor, VS Code, Claude Code, ...)"]
  end

  subgraph MCP_PROC["MCP server process (Python)"]
    MCP_SRV["ai-intervention-agent<br/>(server.py / FastMCP)"]
    MCP_TOOL["MCP tool<br/>interactive_feedback"]
    SVC_MGR["Service manager<br/>(ServiceManager)"]
    CFG_MGR_MCP["Config manager<br/>(config_manager.py)"]
    NOTIF_MGR["Notification manager<br/>(notification_manager.py)"]
    NOTIF_PROVIDERS["Providers<br/>(notification_providers.py)"]
    MCP_SRV --> MCP_TOOL
    MCP_SRV --> CFG_MGR_MCP
    MCP_SRV --> NOTIF_MGR
    NOTIF_MGR --> NOTIF_PROVIDERS
  end

  subgraph WEB_PROC["Web UI process (Python / Flask)"]
    WEB_SRV["Web UI service<br/>(web_ui.py / Flask)"]
    WEB_CFG_MGR["Config manager<br/>(config_manager.py)"]
    HTTP_API["HTTP API<br/>(/api/*)"]
    TASK_Q["Task queue<br/>(task_queue.py)"]
    WEB_FRONTEND["Browser frontend<br/>(static/js/app.js + multi_task.js)"]
    WEB_SRV --> HTTP_API
    WEB_SRV --> TASK_Q
    WEB_SRV --> WEB_CFG_MGR
    WEB_FRONTEND <-->|"SSE /api/events + poll /api/tasks"| HTTP_API
    WEB_FRONTEND -->|submit feedback| HTTP_API
  end

  subgraph VSCODE_PROC["VS Code extension (Node)"]
    VSCODE_EXT["Extension host<br/>(packages/vscode/extension.ts)"]
    VSCODE_WEBVIEW["Webview frontend<br/>(webview.ts + webview-ui.js<br/>+ webview-notify-core.js + webview-settings-ui.js<br/>+ tri-state-panel.js)"]
    VSCODE_EXT --> VSCODE_WEBVIEW
    VSCODE_WEBVIEW <-->|"SSE /api/events + poll /api/tasks"| HTTP_API
    VSCODE_WEBVIEW -->|submit feedback| HTTP_API
  end

  subgraph USER_UI["User interfaces"]
    BROWSER["Browser<br/>(desktop/mobile)"]
    VSCODE["VS Code<br/>(sidebar panel)"]
    USER["User"]
  end

  CFG_FILE["config.toml<br/>(user config directory)"]

  AI_CLIENT -->|MCP call| MCP_TOOL
  MCP_TOOL -->|start/check Web UI| SVC_MGR
  SVC_MGR -->|spawn/monitor| WEB_SRV

  USER -->|input / click| WEB_FRONTEND
  USER -->|input / click| VSCODE_WEBVIEW
  BROWSER -->|load UI| WEB_FRONTEND
  VSCODE -->|render UI| VSCODE_WEBVIEW

  MCP_TOOL -->|"HTTP POST /api/tasks"| HTTP_API
  MCP_TOOL -->|"HTTP GET /api/tasks/{task_id}"| HTTP_API

  WEB_CFG_MGR <-->|read/write + watcher| CFG_FILE
  CFG_MGR_MCP <-->|read/write + watcher| CFG_FILE

  MCP_TOOL -->|trigger notifications| NOTIF_MGR
  NOTIF_PROVIDERS -->|system / sound / Bark / web hints| USER
```

> The diagram intentionally shows top-level processes and the most visible
> modules. Internal helpers — e.g. `state_machine.py` (per-task lifecycle),
> `web_ui_mdns.py` (LAN service discovery via mDNS), `web_ui_security.py`
> (CSRF / origin / token gates), `task_queue_singleton.py` (single-process
> queue access), `server_feedback.py` (the `interactive_feedback` MCP tool
> body), `enhanced_logging.py`, `protocol.py`, etc. — live in the same two
> processes and are documented per-module below.

## Production-grade middleware

Tool calls pass through a middleware chain, in this order: `ErrorHandling`,
`RateLimiting` (10 req/s, burst 20), `ToolCallCounter`, `DereferenceRefs`,
`Timing`, and `Logging`. The live list is in the `middleware` field of
`aiia://server/info`. The server logs the structured events `task.created`,
`task.notified`, and `task.completed` on stderr. It sends progress lines to
the MCP client with `ctx.info`, so a client that shows MCP log messages can
show the progress of a task.

## Server self-info resource

Clients can read `aiia://server/info` (MIME `application/json`, tags
`diagnostics` / `self-info`) for a JSON snapshot of the running server:
`name` / `version` / `transport` / `runtime` (Python version + executable +
platform) / `fastmcp.version` / `middleware` chain / `error_stats` /
`web_ui` (host + port + reachability) / `task_queue` (initialized + size +
pending). The resource is side-effect free — safe to poll from a status
panel.

## MCP-spec compliance (2025-11-25 protocol)

`interactive_feedback` exposes the full MCP tool annotations (`title`,
`readOnlyHint=false`, `destructiveHint=false`, `idempotentHint=false`,
`openWorldHint=true`) plus FastMCP tags
(`human-in-the-loop` / `feedback` / `approval`) and server identity metadata
(`name` / `version` / `instructions` / `website_url` / `icons`). Clients like
ChatGPT Desktop / Claude Desktop / Cursor render the server natively without
nagging "destructive operation" confirmations. See
[`docs/mcp_tools.md`](../mcp_tools.md) for the full annotation table.

`interactive_feedback` remains a statically registered core tool. Dynamic MCP
tool registration is documented only as a future optional/conditional extension
point, gated on proven client support for `notifications/tools/list_changed`.

## Modules

- [bark_options](bark_options.md)
- [bark_retract](bark_retract.md)
- [config_manager](config_manager.md)
- [config_utils](config_utils.md)
- [dir_settings](dir_settings.md)
- [exceptions](exceptions.md)
- [feedback_types](feedback_types.md)
- [i18n](i18n.md)
- [local_images](local_images.md)
- [mcp_tool_call_metrics](mcp_tool_call_metrics.md)
- [process_meta](process_meta.md)
- [prompt_switching](prompt_switching.md)
- [protocol](protocol.md)
- [remote_environment](remote_environment.md)
- [runtime_constants](runtime_constants.md)
- [rw_lock](rw_lock.md)
- [state_machine](state_machine.md)
- [server](server.md)
- [server_feedback](server_feedback.md)
- [server_config](server_config.md)
- [service_manager](service_manager.md)
- [shared_types](shared_types.md)
- [skill_catalog](skill_catalog.md)
- [sse_event_schemas](sse_event_schemas.md)
- [notification_manager](notification_manager.md)
- [notification_models](notification_models.md)
- [notification_providers](notification_providers.md)
- [task_constants](task_constants.md)
- [task_queue](task_queue.md)
- [task_queue_singleton](task_queue_singleton.md)
- [text_safety](text_safety.md)
- [web_ui](web_ui.md)
- [web_ui_auth](web_ui_auth.md)
- [web_ui_config_sync](web_ui_config_sync.md)
- [web_ui_http](web_ui_http.md)
- [web_ui_lease](web_ui_lease.md)
- [web_ui_lease_keeper](web_ui_lease_keeper.md)
- [web_ui_mdns](web_ui_mdns.md)
- [web_ui_mdns_utils](web_ui_mdns_utils.md)
- [web_ui_rate_limiter](web_ui_rate_limiter.md)
- [web_ui_security](web_ui_security.md)
- [web_ui_validators](web_ui_validators.md)
- [web_ui_wsgi](web_ui_wsgi.md)
- [file_validator](file_validator.md)
- [enhanced_logging](enhanced_logging.md)

## Quick navigation

### Core modules

- **config_manager**: Configuration management
- **exceptions**: Unified exception definitions and error responses
- **notification_manager**: Notification orchestration
- **protocol**: Protocol version, capabilities, and server clock. One source of truth for the front/back contract
- **state_machine**: Connection / content / interaction state machines (mirrors frontend constants in `state.js`)
- **server**: MCP server entry point: `interactive_feedback` tool registration, multi-task queue lifecycle, notification integration, and the `main()` event loop
- **server_feedback**: `interactive_feedback` MCP tool implementation, taken out of `server.py`: task polling, context management, and the undecorated tool function (registration stays on `server.mcp`)
- **server_config**: MCP server configuration and utility helpers (dataclasses, constants, input validation, response parsing)
- **service_manager**: Web service orchestration: process lifecycle, HTTP client, Web UI startup, and health checks
- **task_queue**: Task queue
- **task_queue_singleton**: Lightweight `TaskQueue` singleton accessor, separate from `server.py`, so that the Web UI subprocess does not load `fastmcp` / `mcp` just to reach the queue
- **web_ui**: Flask Web UI main class: multi-task panel, file uploads, notifications, mDNS publishing, security middleware, and browser bootstrapping
- **web_ui_auth**: Rules of the token wall: which clients are on this computer, which paths stay public, the checks of the token and of the session cookie, the count of wrong tokens, and the `httpx` hooks that show the token to a Web UI on another address
- **web_ui_security**: Security policy mixin: IP allow/deny lists, CSP headers, and network-security config loading (mixed into `WebFeedbackUI` via MRO)
- **web_ui_validators**: Pure validation/normalization helpers for network-security configs and timeouts (extracted from `web_ui.py`; safe to call from tests / CLI / hot-reload paths)

### Utility modules

- **bark_options**: Options of a Bark push: the value ranges and normalizers of the level, volume, sound, call, group, archive, ttl, subtitle, image and markdown settings, and the one place that writes them into the request body, within the 4096-byte push limit. Standard library only, so the Web UI routes import it without loading the notification stack
- **bark_retract**: The ledger behind taking a Bark push off the phone when its task ends: which task pushed to which server, whether the task is over, and which deletions are owed. State only, no requests, standard library only
- **config_utils**: Configuration utility helpers
- **dir_settings**: Shared handling of directory-list settings (`skill_dirs`, `local_image_dirs`): the `auto` token, normalization and `~` expansion
- **feedback_types**: Lightweight feedback result typing used by Web UI routes without importing Pydantic-heavy configuration modules
- **i18n**: Lightweight back-end i18n (request-language detection + locale-keyed message lookup)
- **local_images**: Local images in a prompt: finds Markdown / HTML image references, reads them only inside the allowed folders (realpath, symlink, type and size checks), and rewrites them to per-task image URLs
- **mcp_tool_call_metrics**: MCP tool call counter middleware. It feeds the `aiia_mcp_tool_calls_total{tool,status}` Prometheus metric in `/api/system/metrics`
- **process_meta**: Process start time and git build info, in a module that uses the standard library only. The MCP server and the `/api/system/health` and `/api/system/metrics` routes of the Web UI share it, so the Web UI process never imports `server` (the whole MCP stack) to answer them
- **prompt_switching**: Which text the AI reads when nobody answered a question (the resubmit prompt and its follow-ups, by how many rounds in a row), and which suffix goes on an answer (by the task's `loop_phase` and `header_label`). It holds the normalizers and pickers behind `resubmit_followups`, `resubmit_mode` and `prompt_suffix_presets`. Standard library only
- **runtime_constants**: Cheap-to-import runtime timeout constants shared by Web UI, task queue, and server config
- **rw_lock**: Lightweight read/write lock primitive shared by queue and compatibility tests
- **shared_types**: Shared TypedDict definitions
- **skill_catalog**: Skill and command catalog behind the `/` picker of the reply box: front-matter reader, bounded directory scan, display-only entries (no absolute paths or file bodies), and a 30 s cache
- **sse_event_schemas**: SSE event schema registry: one definition of every known SSE `event_type` and its payload fields. Tests assert that every `_sse_bus.emit("<literal>", ...)` call site has a matching schema
- **notification_models**: Notification data models
- **notification_providers**: Concrete notification backends (Web Push / system sound / Bark / mobile vibration / macOS native)
- **task_constants**: Cheap-to-import task constants used by task queue and Web UI cold-start paths
- **text_safety**: Replaces lone UTF-16 surrogates in text that came from untrusted JSON, so one unpaired escape in a request cannot stop the MCP server
- **file_validator**: File validation
- **enhanced_logging**: Logging enhancements
- **remote_environment**: SSH / WSL remote-environment detection: pure-function probes that the Web UI startup banner uses to show port-forwarding hints when the server is bound to loopback on a remote host
- **web_ui_config_sync**: Hot-reload callbacks that pass changes of `feedback.frontend_countdown` and of the network-security config to running tasks and Web UI instances
- **web_ui_http**: The request handler of the Web UI's own HTTP server: it closes a TLS handshake (a browser that tries `https://` on the plain HTTP port) without an ERROR line
- **web_ui_lease**: Leases on the Web UI: the book of leases that MCP processes hold, and the rule for when a Web UI started with `--exit-when-unused` exits (standard library only)
- **web_ui_lease_keeper**: The MCP process side of the leases: a background thread that renews this process's lease on the Web UI and gives it back on exit
- **web_ui_mdns**: mDNS / DNS-SD lifecycle mixin: service discovery, registration, deregistration, and publishing again when the network changes
- **web_ui_mdns_utils**: mDNS helpers: hostname normalization, virtual-NIC filtering, IPv4 detection, and the loop that watches the network for changes
- **web_ui_rate_limiter**: Lightweight in-memory Web UI rate limiter. It keeps the Flask-Limiter decorator surface (`limit`, `exempt`) and needs no third-party package
- **web_ui_wsgi**: Optional WSGI application factory for production-style runners while preserving the local Flask dev-server default

---

_Auto-generated under `docs/api/`_
