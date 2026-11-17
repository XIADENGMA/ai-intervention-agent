## MCP tool reference

This page is the human-readable reference for the MCP tools this server exposes.

The server registers one static core tool: `interactive_feedback`.

### Server metadata (v1.5.21+)

The `initialize` response includes:

| Field | Content | Purpose |
| --- | --- | --- |
| `name` | `AI Intervention Agent MCP` | Label in the client tool list |
| `version` | Package version from `importlib.metadata` (e.g. `1.6.0`; `0.0.0+local` when not installed) | Compatibility checks |
| `instructions` | Chinese usage guide (when to call, when not to, behavior contract) | LLM meta-rules at initialize |
| `website_url` | `https://github.com/xiadengma/ai-intervention-agent` | Project home link |
| `icons` | Four base64 data URIs (32/192/512 PNG + SVG) at startup | Server list icon without CDN |

### Tool annotations

`interactive_feedback` in `tools/list` carries:

| Field | Value | Meaning |
| --- | --- | --- |
| `title` | `Interactive Feedback (人机协作反馈)` | Client UI label |
| `readOnlyHint` | `false` | Persists tasks and sends notifications |
| `destructiveHint` | `false` | Does not change source, git, or databases |
| `idempotentHint` | `false` | Each call creates a new task |
| `openWorldHint` | `true` | Talks to a human and notification services |

These fields follow the MCP spec (`2025-11-25`; introduced `2024-11-05`). FastMCP 4.x supports them natively. See the [MCP changelog](https://modelcontextprotocol.io/specification/2025-11-25/changelog).

### FastMCP tool metadata

Tags: `human-in-the-loop`, `feedback`, `approval`. Tool-level `version` matches the package. There is no FastMCP decorator `timeout`; wait policy uses server config below.

### Dynamic tool registration

This server keeps `interactive_feedback` statically registered. Runtime `add_tool()` / `remove_tool()` is possible in FastMCP 4.1 but is not the primary surface. Any future optional tool must keep `interactive_feedback` discoverable, use stable ASCII names (1–128 chars), declare annotations and schema, and must not treat hiding a tool as authorization.

---

### `interactive_feedback`

Ask the user for input through the Web UI or VS Code panel, then return text and optional images to the MCP client.

#### Parameters

- `message` (string, required)
  - Prompt for the user (Markdown). Raw HTML is shown as text; only `<br>` breaks a line.
  - Max length **1000000** characters (truncated; `task_queue` still enforces a 10 MB byte cap).
  - Local images: Markdown or `file:` paths on the agent host are read when they point at png/jpg/gif/webp/bmp/avif under workspace or temp dirs (max 8 per message, 8 MB each, 16 MB in all); other paths become a one-line note. See `local_image_dirs` in [configuration.md](configuration.md). An `<img>` tag is shown as a Markdown image that keeps only its `alt` text.
  - Users can click or focus any loaded image for a larger view (Web UI viewer; VS Code fit/actual-size). Images inside links still open the link.
- `predefined_options` (array, optional)
  - Multi-select checkboxes beside free text. Two shapes (v1.6.0+):
    1. `list[dict]`: `{ "label": str, "default": bool }` (aliases: `label`/`text`/`value`, `default`/`selected`/`checked`). Use `default: true` for a pre-checked recommendation.
    2. `list[str]`: plain labels, all unchecked.
  - Each option max **10000** characters. Invalid items are dropped. `null` / missing / `[]` means no options.
  - A recommendation is not an answer: when the countdown ends and checkboxes still match the recommendation, the client gets `resubmit_prompt` (or only typed text and images if the user added any), not the recommended labels. Images alone are an answer: empty text plus images, not `resubmit_prompt`. When selections differ from the recommendation, the auto-reply sends every checked box with text and images. Manual Submit sends whatever is checked. Each open question has its own countdown; one that ends while another question is on screen is answered at once under the same rules.
  - `predefined_options_defaults` was removed in v1.6.0+. The schema is strict (`additionalProperties: false`), so a client that still sends it gets a validation error (`Unexpected keyword argument`).

#### Agent-mode parameters (Cursor / Composer / Cline / Augment / Trae)

Optional fields for frequent agent calls. The LLM also sees them in `tools/list` JSON Schema; this section is for human readers.

- `header_label` (string, optional, max **16** chars)
  - Short tab title (overrides the task ID on the tab; full ID in tooltip). Examples: `"Auth"`, `"DB"`. Borrowed from `gemini-cli` `ask_user.header`. Empty → tab shows task ID.
- `feedback_placeholder` (string, optional, max **200** chars)
  - Per-task textarea placeholder (overrides global `page.feedbackPlaceholder`). Single line; longer text is truncated silently. Borrowed from `gemini-cli` `ask_user`.

There is no per-call countdown parameter. The auto-reply uses `feedback.frontend_countdown` (default **240** seconds, range **[10, 3600]**, **0** disables). `timeout` and `timeout_seconds` are accepted but ignored. A name outside the schema (e.g. `auto_resubmit_timeout=120`) fails `additionalProperties: false` and creates no task.

#### Loop engineering parameters

Plain strings on the task (visible in `GET /api/tasks`, `GET /api/loops`, export APIs; only `iteration_label` appears on the tab badge). Put anything the human must read in `message`.

- `loop_id` (string, optional, max **64** chars): groups rounds in the loop ledger.
- `loop_objective` (string, optional, max **500** chars): overall goal; set on the first round.
- `loop_phase` (string, optional, max **32** chars): e.g. `plan` / `implement` / `verify`.
- `success_criteria` (string, optional, max **500** chars): definition of done.
- `iteration_label` (string, optional, max **32** chars): round badge on the tab.

Normalization matches `header_label` (trim, empty → `None`, clamp, non-string ignored). Ledger keeps up to 20 loops × 50 rounds (verdict truncated to 200 chars).

#### Compatibility parameters

Strict schema: unknown names error.

- `summary`, `prompt`: aliases for `message` when `message` is missing or blank; all empty → `Invalid argument` (no task).
- `options`: alias for `predefined_options` when `predefined_options` is missing.
- `project_directory`, `submit_button_text`, `feedback_type`, `priority`, `language`, `tags`, `user_id`, `task_id`: accepted, ignored (UI and IDs come from the Web UI).
- `timeout`, `timeout_seconds`: accepted, ignored (see [Notes on timeouts](#notes-on-timeouts)).

#### Returns

List of MCP content blocks:

- `TextContent`: `{"type":"text","text":"..."}`: user text and/or selected options.
- `ImageContent`: `{"type":"image","data":"<base64>","mimeType":"image/png"}`: one block per upload. `mimeType` is the type of the upload (`image/png`, `image/jpeg`, `image/webp` …). It is `image/jpeg` when the upload names no type.

#### Runtime behavior

- Starts or reuses the Web UI, then `POST /api/tasks`.
- Waits on SSE `GET /api/events` and polls `GET /api/tasks/{task_id}` as a fallback (every 30s while SSE is healthy, every 2s when it drops).
- Logs the events `task.created`, `task.notified` (the Web UI accepted the task), `task.completed` and `task.failed` (with the fields `stage` and `reason`) on stderr. Sends progress lines to the MCP client with `ctx.info(...)` (for example `Created interactive feedback task <id>`, `Waiting for human feedback on task <id>`, `Received human feedback for task <id>`).
- Middleware chain (in order): `ErrorHandlingMiddleware`, `RateLimitingMiddleware` (10 req/s, burst 20), `ToolCallCounterMiddleware`, `DereferenceRefsMiddleware`, `TimingMiddleware`, `LoggingMiddleware` (live list in `aiia://server/info` → `middleware`).
- On timeout, returns `feedback.resubmit_prompt`. After more unanswered rounds in a row, it returns the next sentence of `feedback.resubmit_followups`, if you set any (see [configuration](configuration.md)). When the call fails (the Web UI does not start, the task is not created, an unexpected error), the first two failures in a row return that same prompt. From the third failure in a row, the result states the reason and tells the agent to stop.

#### Server self-info resource

`aiia://server/info` (`application/json`, tags `diagnostics` / `self-info`) is side-effect free.

| Key | What it holds |
| --- | --- |
| `name`, `version`, `transport` | Server name, version, `"stdio"` |
| `error_stats` | MCP errors by `type:method` |
| `build` | `git_commit`, `git_branch`, `git_dirty` of a source checkout; all three are "unknown" for an installed copy |
| `runtime` | `python_version`, `python_executable`, `platform`, `python_implementation`, `started_at_unix`, `uptime_seconds` |
| `process` | `pid`, `thread_count`, `peak_rss_bytes`, `user_cpu_seconds`, `sys_cpu_seconds`, `open_fds` |
| `fastmcp` | Library `version` |
| `middleware` | Middleware class names in call order |
| `web_ui` | `host`, `port`, `running` (true when the port accepts a TCP connection) |
| `task_queue` | `held_by` ("web_ui" or "this_process"), `total`, `pending`, `active` when readable |
| `interactive_feedback` | `created_total`, `completed_total`, `failed_total` |
| `sse_bus` | Web UI SSE bus counters (same as `GET /api/system/sse-stats`), or `available` / `reason` |
| `recent_logs` | Latest WARNING/ERROR from MCP and Web UI: `entries`, `count`, `mcp_count`, `web_ui_count`, optional `web_ui_meta` |

#### Notes on timeouts

- `feedback.frontend_countdown`: default **240s**, range **[10, 3600]s**; **0** or non-positive disables UI countdown.
- `feedback.backend_max_wait`: default **600s**, range **[10, 7200]s**; it caps the first backend wait, which is the frontend countdown plus 40 s and at least 260 s ([configuration.md](configuration.md)).

#### Examples

```text
interactive_feedback(
  message="Choose the rollout plan:",
  predefined_options=["Rebase", "Merge", "Defer"]
)
```

With a recommended option:

```text
interactive_feedback(
  message="Choose the rollout plan:",
  predefined_options=[
    {"label": "Rebase", "default": true},
    {"label": "Merge"},
    {"label": "Defer"}
  ]
)
```

```text
interactive_feedback(message="Please confirm the next step.")
```

#### Agent-mode example (Cursor / Glass)

```text
interactive_feedback(
  message=(
    "I refactored `auth/session.py::renew_token()` to use the "
    "PyJWT 2.x API. The new code:\n"
    "- Drops the legacy `algorithms` kwarg fallback\n"
    "- Replaces `jwt.PyJWTError` with `jwt.InvalidTokenError`\n"
    "- Adds a 30s clock-skew tolerance\n\n"
    "**Shall I proceed to run the auth integration suite?**"
  ),
  header_label="Auth",
  predefined_options=[
    {"label": "Proceed with tests", "default": True},
    {"label": "Roll back changes"},
  ],
  feedback_placeholder=
    "Reply 'ok' to run tests, or 'no' + reason to roll back",
)
```

The user sees a tab named `Auth`, plus pre-checked options and the placeholder hint. When the user leaves, `feedback.frontend_countdown` (default 4 minutes) sends the configured auto-reply text instead of blocking forever.
