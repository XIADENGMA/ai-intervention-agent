## MCP tool reference

This project currently exposes **one static core** MCP tool:

### Server-level metadata (v1.5.21+)

The `initialize` protocol response advertises the following fields. Clients (ChatGPT Desktop / Claude Desktop / Cursor, etc.) use them to render the server list UI and to surface LLM-facing guidance:

| Field          | Content                                                                                                                | Purpose                                                               |
| -------------- | ---------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| `name`         | `AI Intervention Agent MCP`                                                                                            | Display label in the client's tool list                               |
| `version`      | Current package version (read via `importlib.metadata`; e.g. `1.6.0`; falls back to `0.0.0+local` when not installed) | Client-side compatibility checks and troubleshooting                  |
| `instructions` | Chinese usage guide (when to call / when not to call / behavior contract)                                              | Delivered during `initialize` so the LLM has meta-rules for tool use  |
| `website_url`  | `https://github.com/xiadengma/ai-intervention-agent`                                                                   | Client UI link to the project homepage                                |
| `icons`        | Four base64 data URIs (32/192/512 PNG + SVG) embedded once at server startup                                           | Client server-list icon, fully self-contained without remote CDN deps |

### Tool-level annotations

`interactive_feedback` carries the following annotations in the `tools/list` response so clients understand the tool semantics correctly (e.g. ChatGPT Desktop stops asking for "destructive operation" confirmation on every call):

| Field             | Value                                 | Meaning                                                                             |
| ----------------- | ------------------------------------- | ----------------------------------------------------------------------------------- |
| `title`           | `Interactive Feedback (人机协作反馈)` | Friendly label shown in client UI                                                   |
| `readOnlyHint`    | `false`                               | The tool persists tasks and triggers notifications, so it is not strictly read-only |
| `destructiveHint` | `false`                               | Never modifies source code, git history, or databases — clients can skip confirm    |
| `idempotentHint`  | `false`                               | Each call creates a new feedback task, so it is non-idempotent                      |
| `openWorldHint`   | `true`                                | The tool interacts with a real human and notification services — open-world tool    |

> These fields follow the MCP spec (latest `2025-11-25`, originally introduced in
> `2024-11-05`) and are natively supported by FastMCP 4.x. See
> [MCP changelog](https://modelcontextprotocol.io/specification/2025-11-25/changelog)
> for the spec history.

### FastMCP tool metadata

`interactive_feedback` is registered with FastMCP tags
`human-in-the-loop`, `feedback`, and `approval`, so clients or gateways that
surface tags can group it with human review / approval tools. Its tool-level
`version` matches the package/server version for client diagnostics. It
intentionally does **not** set a FastMCP decorator timeout: this is a
long-running human feedback tool, and wait policy is controlled by the backend
configuration documented below.

### Dynamic tool registration stance

The MCP `2025-11-25` tools spec allows a server to declare
`capabilities.tools.listChanged=true` and send
`notifications/tools/list_changed` when the tool list changes. FastMCP 4.1
supports runtime `add_tool()` / `local_provider.remove_tool()`, but neither
sends that notification by itself (checked inside a request on both protocol
eras); the per-session `ctx.enable_components()` does, and on the sessionless
`2026-07-28` protocol the session's choice does not survive to the next request.

AI Intervention Agent does **not** use dynamic registration as its primary tool
surface. `interactive_feedback` is the long-running human-in-the-loop contract
and must stay statically discoverable for all clients. Dynamic registration is
only a future option for genuinely optional or conditional tools, such as
experimental diagnostics, loop-engineering helpers, or auth/config-gated
capabilities.

Before any dynamic tool ships, it must satisfy these boundaries:

- Keep `interactive_feedback` registered as a static fallback.
- Prove target-client refresh behavior. VS Code documents dynamic tool
  discovery support, but ChatGPT Desktop, Claude Desktop, and Cursor should be
  treated as unproven or inconsistent for mid-session
  `notifications/tools/list_changed` refresh until verified against the exact
  client versions being supported.
- Use stable MCP tool names: 1-128 ASCII letters/digits/`_`/`-`/`.` only.
- Provide explicit annotations, tags, version, input schema, error semantics,
  rate limiting, audit logging, and output sanitization.
- Never treat hiding a dynamic tool as authorization. Tool handlers must still
  validate configuration, auth state, inputs, access control, rate limits, and
  sensitive output redaction.

The local SDK spike is locked by
`tests/test_mcp_dynamic_tools_spike_r457.py`: it verifies FastMCP 4.1 can add
and remove a tool dynamically, preserves annotations/tags/version, rejects
duplicate name+version with `on_duplicate="error"`, and uses the current
`on_duplicate` constructor parameter rather than the older
`on_duplicate_tools` spelling found in some docs.

---

### `interactive_feedback`

Request **interactive user feedback** through the Web UI (browser or VS Code Webview), then return the result back to the MCP client.

#### Parameters

- `message` (string, required)
  - The prompt shown to the user (Markdown supported; raw HTML is shown as
    text, only `<br>` breaks a line)
  - Max length: **1000000** characters (extra content will be truncated). The
    10 MB byte hard limit in `task_queue` still applies as a DoS guard.
  - Local images: a Markdown image whose destination is a file on the machine
    that runs the agent (`![chart](/abs/chart.png)`, a workspace-relative path,
    `~/…`, `<img src>` or a `file:` URL) is read by the MCP server and shown to
    the user (an `<img>` tag is shown as a Markdown image that keeps only its
    `alt` text). Only png / jpg / gif / webp / bmp / avif files inside the
    workspace folders or the temp directory are shown (max 8 per message, 8 MB
    each, 16 MB in all); anything else is replaced by a one-line note and never read. See
    `local_image_dirs` in [configuration.md](configuration.md).
  - Looking closer: the user can click (or focus and press Enter / Space) any
    image the message shows, local or not, to see it larger: a viewer in the
    Web UI, and one with a fit / actual-size switch in the VS Code panel.
    Images inside a link keep opening the link, and an image that failed to
    load is not offered.
- `predefined_options` (array, optional)
  - Predefined choices the user can pick from. **Two canonical input shapes** (v1.6.0+):
    1. **RECOMMENDED** `list[dict]` — objects of shape
       `{ "label": str, "default": bool }`. Mark the recommended option with
       `default: true` to get a real pre-checked checkbox in the UI. Field
       aliases accepted: `label` / `text` / `value`,
       `default` / `selected` / `checked`.
    2. `list[str]` — simple labels, all initially unchecked. Use this only
       when no recommendation is needed.
  - Each option max length: **10000** characters (overflow truncated)
  - Non-string / non-`{label,...}` items are silently dropped
  - `null` / missing / `[]` means no predefined options
  - A recommendation is not an answer: when the countdown ends and the boxes
    stand exactly as recommended, the agent gets the configured
    `resubmit_prompt` (or only the typed text and the attached images, when
    the user left some), never the recommended options as the user's choice.
    Images alone are an answer: they are sent with an empty text, not with the
    `resubmit_prompt`. When the checked boxes differ from the recommendation
    (ticking a box and unticking it again leaves them as recommended), the
    auto-submit sends every checked box with the text and the images. A manual
    Submit sends whatever is checked, recommended boxes included. Every open
    question has its own countdown: one that ends while another question is on screen
    (in the Web UI or the VS Code panel) is answered at once by the same rule, with
    what was saved for it.
  - **Removed in R167 (v1.6.0+)**: the legacy parallel-array shape
    `predefined_options_defaults` (sibling boolean array) has been removed —
    use the `list[dict]` shape above to express "recommended" options.
    Clients still sending `predefined_options_defaults` will get a clear
    `ToolError` from FastMCP's strict schema (`additionalProperties: false`),
    which is intentional: silent acceptance would let LLMs keep sampling the
    obsolete parallel-array shape without learning.

#### Agent-mode parameters (Cursor / Composer / Cline / Augment / Trae)

The following optional parameters, together with `predefined_options`
above, are **purpose-built for high-frequency Agent / Glass-mode
workflows** where the LLM calls `interactive_feedback` many times during
a long autonomous run. They let the agent pre-shape the UI per task so the
human reviewer can decide in < 5 seconds instead of context-switching back
to read the full prompt. All of them are visible to the LLM via the
`tools/list` JSON-Schema description; this doc section is the
human-readable reference.

- `header_label` (string, optional, max **16** chars)
  - Used as the task tab's display name (since R700 it takes priority
    over the machine-flavored task ID; the full ID stays in the
    tooltip). Examples: `"Auth"`, `"DB"`, `"i18n"`, `"CSS"`. Especially
    valuable in **multi-task mode** where the user is reviewing 3+
    concurrent requests — it lets them visually distinguish task
    domains at a glance. Borrowed from `gemini-cli`'s `ask_user.header`
    schema.
  - Single-word recommendation, no spaces if avoidable. Overflow is
    clamped server-side; omit or empty string → the tab falls back to
    the task ID.

- `feedback_placeholder` (string, optional, max **200** chars)
  - Per-task textarea placeholder hint shown to the user (overrides the
    global `page.feedbackPlaceholder` i18n string). Examples:
    `"Paste the error stack trace"`, `"Describe the visual glitch"`,
    `"Reply 'ok' to approve or 'no' + reason to reject"`. Single-line
    placeholders only (longer text is silently truncated, and the tool
    result does not report it). Borrowed from `gemini-cli`'s `ask_user`
    schema.

There is **no per-call countdown parameter**. The auto-resubmit countdown
is one server-side setting, `feedback.frontend_countdown` (default `240`
seconds, range `[10, 3600]`, `0` disables it), and every task follows it.
`timeout` / `timeout_seconds` are accepted but ignored. An argument name
that is not in the schema — `auto_resubmit_timeout=120`, for example —
fails the strict schema check (`additionalProperties: false`) and no task
is created.

These three parameters compose: a typical Agent-mode call combines
`header_label` (context) + `feedback_placeholder` (hint) +
`predefined_options` (multi-select checkboxes). See the full
Agent-mode example below.

#### Loop-engineering parameters (long autonomous runs)

Five optional metadata fields for **multi-round loop workflows** (e.g.
Ralph-loop style "keep iterating until the TODO is done" sessions).
They carry the *why* behind each feedback request. All are plain
strings, stored on the task, persisted across restarts, and returned by
`GET /api/tasks` / `GET /api/tasks/<id>` / `GET /api/config` /
`GET /api/tasks/export` — they do **not** change tool behavior. The page
does not display them: the Web UI and the VS Code panel show only
`iteration_label`, as a small badge on the task's tab, so anything the
human must read belongs in `message`.

- `loop_id` (string, optional, max **64** chars) — stable identifier
  shared by every round of one loop, e.g. `"auth-refactor"`. Lets the
  loop ledger / export group tasks belonging to the same long-running
  objective.
- `loop_objective` (string, optional, max **500** chars) — the loop's
  overall goal, e.g. `"migrate auth to PyJWT 2.x with zero API break"`.
- `loop_phase` (string, optional, max **32** chars) — current stage,
  e.g. `"plan"` / `"implement"` / `"verify"` / `"blocked"`.
- `success_criteria` (string, optional, max **500** chars) — the
  loop's definition of done, e.g. `"pytest green + docs updated"`.
- `iteration_label` (string, optional, max **32** chars) — human-readable
  round marker, e.g. `"iter-3"` / `"round 7/10"`; shown as a small badge
  on the task's tab so loop progress is visible at a glance.

All five follow the same normalization as `header_label`: leading and
trailing whitespace stripped, empty string → `None`, overflow clamped
server-side, non-string values silently ignored. Omit them entirely for
normal (non-loop) calls — the tool behaves exactly as before.

`loop_objective` and `success_criteria` belong to the loop, not to one
round: pass them on the first round (and again only when they change). A
later round with the same `loop_id` that leaves one out is stored with the
loop's most recent value (the newest round still in the queue or the
ledger, whichever was supplied last), so every round of the loop carries
the goal and the baseline in `GET /api/tasks` / `GET /api/config`.
`loop_phase` and `iteration_label` describe a single round and are never
carried over.

Completed loop rounds are additionally preserved in a bounded in-memory
ledger (20 loops × 50 rounds; verdict text truncated to 200 chars,
images stored as a count only) that survives the regular 10-second
completed-task cleanup and server restarts. `GET /api/loops` returns
the ledger grouped by `loop_id` together with the loop's still-queued
tasks, so a client can replay "which rounds did this objective go
through, and what did the human say each time" (neither the Web UI nor the
VS Code panel has a view of it).

#### Compatibility parameters

The schema is strict, so an argument name it does not list is an error.
These names are listed so that calls written for other feedback MCP servers
keep working:

- `summary`, `prompt` — aliases for `message`; used only when `message` is
  missing or blank. If `message` and both aliases are missing or blank, the
  call is refused as an invalid argument (`Invalid argument: …`, no task is
  created) rather than answered with the retry prompt.
- `options` — alias for `predefined_options`; used only when
  `predefined_options` is missing.
- `project_directory`, `submit_button_text`, `feedback_type`, `priority`,
  `language`, `tags`, `user_id`, `task_id` — accepted and ignored. Project
  context, UI labels and language come from the running Web UI and its
  configuration; the task ID is always generated by the server.
- `timeout`, `timeout_seconds` — accepted and ignored. The wait is governed
  by `feedback.frontend_countdown` and `feedback.backend_max_wait` (see
  [Notes on timeouts](#notes-on-timeouts)).

#### Returns

`interactive_feedback` returns a **list of MCP Content blocks**:

- `TextContent`: `{"type":"text","text": "..."}`
  - Contains the user's input and/or selected options
- `ImageContent`: `{"type":"image","data":"<base64>","mimeType":"image/png"}`
  - One item per uploaded image (when provided)

#### Runtime behavior (high level)

- Ensures the Web UI service is running
- Creates a task via the Web UI HTTP API (`POST /api/tasks`)
- Waits for completion using a **dual-channel** transport: SSE (`GET /api/events`,
  with `Last-Event-ID` resume to recover missed events when the connection drops)
  as the primary path, plus a low-frequency HTTP poll (`GET /api/tasks/{task_id}`)
  as a safety net (`30s` while SSE is healthy, falling back to `2s` when SSE drops)
- Forwards `task.created` / `task.notified` / `task.completed` events to the MCP
  client via `ctx.info(...)`, so chat-style clients (Cursor / Claude Desktop /
  ChatGPT Desktop) can render a live progress entry in the sidebar
- Subject to the production middleware chain, in call order:
  `ErrorHandlingMiddleware`, `RateLimitingMiddleware` (10 req/s, burst 20),
  `ToolCallCounterMiddleware` (the counters behind the tool-call metrics),
  `DereferenceRefsMiddleware` (added by FastMCP itself), `TimingMiddleware` and
  `LoggingMiddleware` (the live list is the `middleware` field of the server-info
  resource)
- On failure/timeout, returns a configurable prompt (see `feedback.resubmit_prompt`)
  to encourage the client to call the tool again

#### Server self-info resource

Clients can read `aiia://server/info` (MIME `application/json`, tags
`diagnostics` / `self-info`) to obtain a JSON snapshot of the running server.
In the table, a name in backticks is a key of the answer, and a value such as
"web_ui" is written in plain quotes. A block that cannot be read says why in an
error field instead of its values.

| Key | What it holds |
| --- | --- |
| `name`, `version`, `transport` | the server's name, its version, and "stdio" |
| `error_stats` | the MCP errors counted so far, per "error type:method" pair (empty until one happens) |
| `build` | `git_commit`, `git_branch`, `git_dirty` of a source checkout; all three are "unknown" for an installed copy |
| `runtime` | `python_version`, `python_executable`, `platform`, `python_implementation`, `started_at_unix`, `uptime_seconds` |
| `process` | `pid`, `thread_count`, `peak_rss_bytes`, `user_cpu_seconds`, `sys_cpu_seconds` (these three are missing on Windows), `open_fds` (a count on Linux, -1 elsewhere) |
| `fastmcp` | the `version` of the FastMCP library |
| `middleware` | the middleware chain, as class names in call order |
| `web_ui` | `host`, `port`, and `running`: whether the Web UI answers there |
| `task_queue` | `held_by` ("web_ui": the Web UI process holds the queue, the usual case; "this_process": this one does) and, when the queue can be read, its counts `total`, `pending`, `active` |
| `interactive_feedback` | `created_total`, `completed_total`, `failed_total` of the tool's calls; created minus the other two is what is still waiting |
| `sse_bus` | the event bus counters of the Web UI, the same as `GET /api/system/sse-stats` answers, plus `cached` and `cache_age_s` when the answer came from a 1-second cache; `available` and `reason` instead when the Web UI is not running |
| `recent_logs` | the latest WARNING / ERROR lines of this process and of the Web UI: `entries` (each tagged with its source, "mcp" or "web_ui"), `count`, `mcp_count`, `web_ui_count`, and `web_ui_meta`, which is there only when there is something to say about the Web UI's part (it is not running, the fetch failed, or the answer came from a 1-second cache) |

The resource is **side-effect free** — it never wakes the Web UI process or
constructs a new task queue, so it is safe to poll.

#### Notes on timeouts

`interactive_feedback` is intentionally **long-running**.

- The frontend countdown is controlled by `feedback.frontend_countdown` (default **240s**, range **[10, 3600]s**; `0` or any non-positive integer disables it).
- The backend wait time (`feedback.backend_max_wait`, range **[10, 7200]s**) is derived from the frontend countdown + a buffer (see `docs/configuration.md` for the exact rule).

#### Examples

Simple prompt (no recommended option needed — `list[str]`):

```text
interactive_feedback(
  message="Choose the rollout plan:",
  predefined_options=["Rebase", "Merge", "Defer"]
)
```

Prompt with a **recommended** option pre-selected (use the recommended
`list[dict]` shape):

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

Simple prompt without options:

```text
interactive_feedback(message="Please confirm the next step.")
```

#### Agent-mode example (Cursor / Glass)

A long-running Cursor agent refactoring authentication code asks for
sign-off on a specific PR section. Combine **all three Agent-mode
parameters** to get a sub-5-second human decision:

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
  header_label="Auth",                      # short name on the task's tab
  predefined_options=[                      # multi-select checkboxes
    {"label": "Proceed with tests", "default": True},
    {"label": "Roll back changes"},
  ],
  feedback_placeholder=                     # textarea hint for free-form
    "Reply 'ok' to run tests, or 'no' + reason to roll back",
)
```

UX result: the user sees a tab named `Auth` + a clear 1-paragraph summary
+ pre-checked option checkboxes + a free-text area with a task-specific
hint. If the user steps away, the countdown (`feedback.frontend_countdown`,
4 minutes by default) ends and the agent gets the configured resubmit
prompt back automatically instead of blocking indefinitely. For the
semantics of `header_label` / `feedback_placeholder` see the
[Agent-mode parameters](#agent-mode-parameters-cursor--composer--cline--augment--trae)
section above.
