# server_feedback

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/server_feedback.md`](../api.zh-CN/server_feedback.md)

## Functions

### `_bump_feedback_counter(name: str, by: int = 1) -> None`

### `reset_feedback_counters_for_testing() -> None`

### `get_feedback_counters() -> dict[str, int]`

### `reset_failure_streak_for_testing() -> None`

### `reset_unanswered_streak_for_testing() -> None`

### `_one_line(text: str, limit: int) -> str`

### `_describe_failure(exc: BaseException) -> str`

### `_giving_up_text(streak: int, reason: str) -> str`

### `_failed_call_response(reason: str) -> list`

### `_silence_logging_capability_deprecation() -> None`

### `async _emit_ctx_info(ctx: FastMCPContext | None, message: str) -> None`

### `async _client_keepalive(ctx: FastMCPContext | None) -> AsyncIterator[None]`

### `async _client_roots(ctx: FastMCPContext | None) -> list[Path]`

### `_read_local_images(setting: Any, client_roots: list[Path], message: str, task_id: str) -> local_images.PreparedPrompt`

### `async _prepare_local_images(ctx: FastMCPContext | None, message: str, task_id: str) -> local_images.PreparedPrompt`

### `_new_request_title(web_ui_config: server_config.WebUIConfig) -> str`

### `_dispatch_new_task_notification(task_id: str, message: str, web_ui_config: server_config.WebUIConfig) -> None`

### `_retract_bark_push(task_id: str, timeout: float | None = None) -> None`

### `_wait_for_bark_retractions(timeout: float) -> bool`

### `async _revive_web_ui(config: server_config.WebUIConfig, task_id: str, watch: _WebUILossWatch) -> None`

### `_track_task(task_id: str, base_url: str) -> None`

### `_untrack_task(task_id: str) -> None`

### `_install_exit_safety_net() -> None`

### `_close_tasks_then_die(signum: int, frame: Any) -> None`

### `_install_sigterm_closer() -> None`

### `reset_inflight_tasks_for_testing() -> None`

### `_retract_pushes_at_exit(task_ids: list[str]) -> None`

### `_close_inflight_tasks_sync() -> None`

### `async _close_orphan_task_best_effort(task_id: str, host: str, port: int, client: Any | None = None) -> None`

### `_retire_detached_cleanup(future: asyncio.Future[None]) -> None`

### `async _run_to_completion(work: Coroutine[Any, Any, None]) -> None`

### `async wait_for_task_completion(task_id: str, timeout: int = 260) -> dict[str, Any]`

### `launch_feedback_ui(summary: str, predefined_options: list[str] | None = None, task_id: str | None = None, timeout: int = 300) -> dict[str, Any]`

### `async interactive_feedback(message: str | None = Field(default=None, description='Question, summary, or proposal to display to the human user. MUST be a non-empty string. Supports CommonMark / GitHub-Flavored Markdown (headings, lists, tables, fenced code blocks, links, inline code). Raw HTML is not rendered: every tag is shown as text, except that `<br>` is a line break, so write formatting in Markdown. To show a screenshot or chart that lives on this machine, embed it as a Markdown image whose destination is the file path, e.g. `![chart](/abs/path/chart.png)` or a path relative to the workspace: png/jpg/gif/webp/bmp/avif files inside the workspace or the temp directory are displayed (max 8 per message, 8 MB each, 16 MB in all); any other local path is replaced by a short note and never read. Recommended length: 1-2000 characters; soft cap 1,000,000 characters (~1 MB UTF-8); inputs longer than the cap are truncated with a trailing ellipsis marker. Best practices: (1) state the question clearly in the first line; (2) include the recommended/default answer when proposing options; (3) escape special characters properly in JSON (use \\" for quotes, \\n for newlines). If omitted, the server falls back to `summary` or `prompt` for cross-tool compatibility.'), predefined_options: list | None = Field(default=None, description='Optional list of predefined choices the user can pick from (rendered as multi-select checkboxes alongside a free-text reply). Two canonical input shapes (the older parallel-array shape `predefined_options_defaults` has been removed; use the dict form below to mark recommended options): (a) **RECOMMENDED** list[dict] of shape {"label": str, "default": bool} — mark the recommended option with `default: true` so the UI shows a pre-checked checkbox; when the countdown expires, a recommendation the user left unchanged is not returned as their choice (field aliases accepted: "label"/"text"/"value", "default"/"selected"/"checked"); (b) list[str] — simple labels, all initially unchecked (use this when no recommendation is needed). Non-string and non-{label,...} items are silently dropped. Each option max length: 10000 characters (longer items truncated). Tips: (1) keep options short, action-oriented and mutually distinguishable; (2) PREFER the dict form for ANY recommended option — `{"label": "Apply", "default": true}`. The UI renders real pre-checked checkboxes, so do NOT use text-prefix hacks (adding marker words to the label) for marking recommendations; (3) the user may also ignore options and reply with free text. If omitted, the server falls back to `options` for cross-tool compatibility.'), summary: str | None = Field(default=None, description='Compatibility alias for `message` (used by noopstudios/Minidoracat interactive-feedback-mcp variants). Ignored when `message` is provided.'), prompt: str | None = Field(default=None, description='Compatibility alias for `message`. Ignored when `message` is provided.'), options: list | None = Field(default=None, description='Compatibility alias for `predefined_options`. Ignored when `predefined_options` is provided.'), project_directory: str | None = Field(default=None, description='Accepted for compatibility with other feedback MCP variants; this server ignores it (project context is taken from the running Web UI / config).'), submit_button_text: str | None = Field(default=None, description='Accepted for compatibility; this server uses its own UI labels.'), timeout: int | None = Field(default=None, description='Accepted for compatibility; this server uses its own configured backend timeout and auto-resubmit countdown.'), feedback_placeholder: str | None = Field(default=None, description="Optional textarea placeholder hint shown to the user when waiting for free-text feedback. Per-task override of the global ``page.feedbackPlaceholder`` i18n string. Examples: 'Paste the error stack trace', 'Describe the visual glitch', 'Reply 'ok' to approve or 'no' + reason to reject'. Length: clamped to 200 characters server-side (single-line placeholders only; longer text is silently truncated and the tool result does not report it). If omitted or empty, the UI uses its default i18n placeholder."), header_label: str | None = Field(default=None, description="Optional short name for the task's tab (e.g. 'Auth', 'DB', 'Layout', 'CSS', 'i18n'), shown instead of the task ID on the web page and in the VS Code panel; the full ID stays in the tab's tooltip. Length: clamped to 16 characters server-side; single-word recommendation, no spaces if avoidable. Especially useful in multi-task mode where the user juggles 3+ concurrent feedback requests — the tab names let them tell the tasks apart at a glance. If omitted or empty, the tab shows the task ID."), loop_id: str | None = Field(default=None, description="Loop engineering: optional stable identifier shared by every feedback round that belongs to the same goal / outer loop (agent-chosen, e.g. 'auth-refactor-2026-07'). Rounds that carry the same loop_id are grouped in the server's loop ledger (GET /api/loops), which records 'which rounds did this objective go through, and what was decided each time'. The page itself does not display it. Length: clamped to 64 characters server-side. Omit for standalone one-shot questions (default behavior unchanged)."), loop_objective: str | None = Field(default=None, description="Loop engineering: optional one-sentence description of the loop's goal (e.g. 'Migrate auth/session.py to PyJWT 2.x with green integration tests'). Pass it on the first round of a loop_id; later rounds may omit it. Stored with the task and the loop ledger, not displayed on the page. Length: clamped to 500 characters server-side."), loop_phase: str | None = Field(default=None, description="Loop engineering: optional free-form phase tag for this round, e.g. 'investigate' / 'implement' / 'verify' / 'review'. Stored with the task and the loop ledger, not displayed on the page. Length: clamped to 32 characters server-side."), success_criteria: str | None = Field(default=None, description="Loop engineering: optional verifiable completion criteria the human should judge the evidence against (e.g. 'pytest all green + no new ruff warnings + docs regenerated'). Stored with the task and the loop ledger but not displayed on the page, so put anything the human must read in `message`. Length: clamped to 500 characters server-side."), iteration_label: str | None = Field(default=None, description="Loop engineering: optional round label such as 'iter-3' or 'attempt-2'. Shown as a small badge on the task's tab so multiple rounds of the same loop are distinguishable at a glance. Length: clamped to 32 characters server-side."), feedback_type: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), priority: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), language: str | None = Field(default=None, description="Accepted for compatibility; UI language follows the user's saved settings."), tags: list | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), user_id: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), timeout_seconds: int | None = Field(default=None, description='Compatibility alias for `timeout` (used by some MCP clients that explicitly suffix the unit). Both fields are accepted for compatibility — this server ignores them and uses its own configured backend timeout / auto-resubmit countdown. When both are provided, this server logs a debug line and discards both, since neither overrides server config.'), task_id: str | None = Field(default=None, description='Accepted for compatibility (some agents pre-generate a trace ID and pass it through); this server always auto-generates an internal task ID and ignores the externally supplied value. Useful when the same `mcp.json` config also points at MCP variants that *do* honour an externally supplied task ID.')) -> list`

## Classes

### `class _Streak`

#### Methods

##### `__init__(self) -> None`

##### `hit(self) -> int`

##### `clear(self) -> None`

##### `count(self) -> int`

### `class _WebUILossWatch`

#### Methods

##### `__init__(self) -> None`

##### `answered(self) -> None`

##### `refusal(self) -> None`

##### `revive_due(self) -> bool`

### `class FeedbackServiceContext`

#### Methods

##### `__init__(self)`

##### `launch_feedback_ui(self, summary: str, predefined_options: list[str] | None = None, task_id: str | None = None, timeout: int = 300) -> dict[str, Any]`
