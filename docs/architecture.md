# Architecture

> 中文版：[`architecture.zh-CN.md`](architecture.zh-CN.md)

How AI Intervention Agent (AIIA) fits together: MCP host, Web UI, queue,
persistence, and SSE. Use this page when you wire a new client or debug a
cross-component issue.

## Architecture overview

```mermaid
graph LR
    subgraph Clients["Clients (any MCP host)"]
        A1[LLM Agent<br/>Cursor / Cline / Augment]
        A2[Web browser<br/>multi-task dashboard]
        A3[VS Code extension<br/>sidebar webview]
        A4[CLI<br/>--print-config / --version]
    end

    subgraph Backend["AIIA backend (MCP server process + Web UI subprocess)"]
        B1[MCP server<br/>stdio + interactive_feedback]
        B2[Web UI server<br/>/api/* + SSE bus]
        B3[Task queue<br/>RW-lock + persist]
        B4[Notification manager<br/>system / Bark]
        B5[Config manager<br/>TOML + env override]
    end

    subgraph External["External"]
        E1[File system<br/>config.toml + tasks-PORT.json]
        E2[OS<br/>system notifications]
        E3[Bark API<br/>iOS push]
    end

    A1 -- MCP stdio --> B1
    A2 -- HTTP + SSE --> B2
    A3 -- HTTP + SSE --> B2
    A4 -- reads --> B5

    B1 -- "POST /api/tasks" --> B2
    B2 -- read / mutate --> B3
    B3 -- task_changed event --> B2
    B2 -- "broadcast SSE<br/>heartbeat 25s" --> A2
    B2 -- broadcast SSE --> A3
    B1 -- "notify after<br/>the task is added" --> B4
    B4 -- "system notification" --> E2
    B4 -- POST --> E3
    B5 -- read / watch mtime --> E1
    B3 -- persist on mutate --> E1
```

The MCP server process owns stdio. It adds a task with `POST /api/tasks`. When
the Web UI has accepted the task, the MCP server itself sends the system notification
and the Bark push through the notification manager. The Web UI page shows its own
browser notification and plays its own sound: the MCP server does not send them. The
Web UI subprocess is the same binary, started as `ai-intervention-agent web`. It holds the
`TaskQueue` (`crates/ai-intervention-agent/src/tasks/queue.rs`, RW lock) and serves
HTTP and SSE (`/api/events`: `task_changed`, `config_changed`, `log_level_changed` and
`oversize_drop`, plus a `heartbeat` after 25 s of silence).
Mutations persist to `tasks-<port>.json` in the config folder, next to `config.toml` (one file
per Web UI port); settings live in `config.toml` with env overrides.

HTTP access uses `network_security.allowed_networks`, `blocked_ips`, and
same-origin rules for writes (see [`configuration.md`](configuration.md) and
[`deployment.md`](deployment.md)). A Web UI that listens beyond this computer adds
the token wall: a client that is not on this computer shows `network_security.api_token`
first, and the MCP server shows it with the `X-API-Token` header
([`configuration.md`](configuration.md#token-wall)). The MCP server listens on no port: it
speaks stdio and offers the single `interactive_feedback` tool.

Each IDE window has its own MCP server process, and all of them share one Web UI
subprocess. The first process that needs it starts it detached: in a process group of its own on macOS and
Linux, as a detached process on Windows. Processes that need it in the same second take turns through a lock file next to
`config.toml` (`.web-ui-start-<port>.lock`): the second one waits, then uses the Web UI that the
first one started. The others reuse it. Every MCP process holds a lease on the Web UI
(`POST /api/lease`, renewed every 10 s, given back with `POST /api/lease/release`).
The Web UI exits by itself when no lease is left, so one process that exits or is killed
never stops a Web UI that another process uses, and no Web UI stays behind for good. A Web
UI started by hand does not exit by itself. A Web UI of an older release that holds no task is
stopped by the first MCP process of a newer release that finds it, and that process starts a Web
UI of its own release. A Web UI with a task, or one on another computer, is reused. See
[`troubleshooting.md`](troubleshooting.md#1-web-ui-does-not-start-port-already-in-use).

Locked timings and SSE schema:
`contract/vectors/ui_wire.json` and `contract/vectors/sse_bus.json`, which `cargo test --workspace`
replays. More invariants:
[`contributor-guide-invariant-tests.md`](contributor-guide-invariant-tests.md).
Other topics: [`README.md`](README.md).

## Agent / Glass mode workflow

For long-running agent loops (Cursor Composer, Glass mode, Cline, Augment,
Trae), the human should answer each task in **< 5 seconds** so the run does not
stall.

### How a single interaction flows

```mermaid
sequenceDiagram
    participant Agent as LLM Agent<br/>(Cursor / Cline)
    participant MCP as MCP server
    participant AIIA as Web UI subprocess<br/>(HTTP + SSE)
    participant UI as Web UI / VS Code
    participant Human as Human reviewer

    Agent->>MCP: interactive_feedback(message,<br/>header_label, predefined_options, ...)
    MCP->>AIIA: POST /api/tasks
    AIIA->>UI: SSE task_changed (new task)
    MCP->>Human: System notification and Bark push<br/>(when enabled)
    UI->>Human: Browser or VS Code notification<br/>+ countdown timer
    Note over Human: Reads tab name + prompt,<br/>picks options or types a reply
    Human->>UI: Submit
    UI->>AIIA: POST /api/tasks/{id}/submit
    AIIA->>MCP: SSE task_changed (completed)
    MCP->>Agent: ctx.info "Received human feedback ..."
    MCP->>Agent: Returns text + images + selected options
    Note over Agent: Resumes execution<br/>with human input
```

**One answer per task.** The first submit wins. A second
`POST /api/tasks/{id}/submit` or `POST /api/submit` for the same task returns
`409` with `"error": "task_already_answered"`. Missing tasks return `404`.

### Failure & recovery flows

```mermaid
sequenceDiagram
    autonumber
    participant Agent as LLM Agent
    participant AIIA as AIIA backend
    participant UI as Web UI
    participant Human as Human reviewer

    Note over Agent,Human: ① Auto-reply, called auto-resubmit in the code (human stepped away)
    Agent->>AIIA: interactive_feedback
    AIIA->>UI: SSE task_changed (new task)<br/>countdown = feedback.frontend_countdown
    Note over UI: countdown hits 0<br/>(human not typing. A task not on screen is answered<br/>with what was saved for it)
    UI->>AIIA: POST /api/tasks/{id}/submit<br/>(what the human typed, the images attached, and the checked options when they differ from the AI's recommendation:<br/>options the AI pre-checked and nobody touched are no answer,<br/>so with nothing else the configured resubmit_prompt)
    AIIA->>Agent: tool result:<br/>the agent gets the resubmit prompt back

    Note over UI,AIIA: ② SSE drop → degraded poll → reconnect
    UI--xAIIA: SSE disconnect (sleep/network jitter)
    UI->>AIIA: GET /api/tasks (fallback poll: 2s,<br/>backing off to 30s on errors)
    UI->>AIIA: SSE reconnect (exponential backoff: up to 5s while the server<br/>cannot be reached, up to 30s after a stream that opened and dropped,<br/>also while the tab is in the background)
    AIIA-->>UI: SSE resumed
    UI->>AIIA: GET /api/tasks (once, as soon as the stream<br/>is back: subscribe first, then read the list)

    Note over Agent,Human: ③ Typing-hold (human typing: hold the answer back)
    Agent->>AIIA: interactive_feedback
    UI->>Human: countdown ring
    Human->>UI: starts typing feedback
    Note over UI: ≤15s left and typed in the last 10s:<br/>POST /api/tasks/{id}/extend (+60s, reason=typing, max 30 per task)<br/>at 0 while still typing: waits (typing-hold)<br/>refused (cap reached): submits what was typed
    Human->>UI: stops typing + submits
    UI->>AIIA: POST /api/tasks/{id}/submit
    AIIA->>Agent: tool result (full reply)
```

**The first question.** Web UI starts on the first `interactive_feedback` call,
so the first task often lands before the page is listening. The browser page
keeps the IDs of the last task list it showed in `sessionStorage`. The VS Code panel keeps them in
memory. Both reconnect SSE (see backoff above) and notify only tasks they had
not shown. They skip questions already answered elsewhere or by countdown.

### Agent-side parameters (LLM passes these via MCP)

| Parameter | Purpose | Max | Source |
|---|---|---|---|
| `header_label` | Short name on the task's tab (`Auth`, `DB`, `i18n`) | 16 chars | gemini-cli `ask_user.header` |
| `feedback_placeholder` | Per-task textarea hint (overrides global i18n) | 200 chars | gemini-cli `ask_user` |
| `predefined_options` | Multi-select checkboxes with optional `default: true` recommendation | 10000 chars/each | AIIA + upstream parity |
| `loop_id` + 4 loop fields | Group multi-round feedback into one loop: objective, phase, success criteria, iteration label | `loop_id` 64, phase and iteration label 32, objective and criteria 500 chars | AIIA loop engineering |

Full reference:
[`mcp_tools.md#agent-mode-parameters-cursor--composer--cline--augment--trae`](mcp_tools.md#agent-mode-parameters-cursor--composer--cline--augment--trae).

Optional `loop_*` fields persist with the task; completed rounds per `loop_id`
are served by `GET /api/loops`. See
[`mcp_tools.md#loop-engineering-parameters`](mcp_tools.md#loop-engineering-parameters).

### User-side workflow features (built into the Web UI)

- **Multi-task tabs**: parallel requests each get their own tab +
  independent countdown ring
- **Per-task draft autosave**: switching tabs never loses an
  in-progress reply
- **Typing-hold auto-extension**: the countdown extends itself while
  you type instead of sending the answer (up to 30 extensions a task,
  apart from the manual quota of 3; past that, what you typed is
  submitted, not lost)
- **Custom sound**: upload a short audio file to play instead of the
  default alert sound
- **Per-task images**: paste screenshots inline, returned to the agent
  as MCP `ImageContent` blocks
- **SSE liveness badge**: green/orange/red corner indicator shows
  whether the page is in sync

### Recommended LLM system prompt

Append the "Prompt snippet (copy/paste)" block from the
[project README](../README.md#quick-start) to your IDE system prompt or
`.cursorrules` so the agent keeps calling `interactive_feedback`.
