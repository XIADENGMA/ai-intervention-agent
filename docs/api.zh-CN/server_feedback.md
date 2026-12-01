# server_feedback

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/server_feedback.md`](../api/server_feedback.md)

反馈交互层：``interactive_feedback``、任务轮询与上下文管理。

从 ``server.py`` 抽出的反馈逻辑。MCP 在 ``server.py`` 的 ``mcp`` 上注册；这里的
``interactive_feedback`` 未装饰。

``httpx`` 仅在发起 HTTP 的函数里 import（SSE、``launch_feedback_ui``、``interactive_feedback``），
避免冷启动多付约 55 ms transport 初始化。本模块无模块级 ``httpx.*`` 注解，不必
``TYPE_CHECKING``；``service_manager`` 有模块级 ``AsyncClient`` 注解，仍保留该块。

## 函数

### `_bump_feedback_counter(name: str, by: int = 1) -> None`

``_FEEDBACK_COUNTERS[name] += by``（线程安全；未知 key 只记一条 warning）。

遇到未知 key 不抛异常，也不创建新 key；拼写错误应当被测试捕获，
而不是在生产里悄悄拉一个新指标。

### `reset_feedback_counters_for_testing() -> None`

仅供测试：把 ``_FEEDBACK_COUNTERS`` 全部归零。

计数在 pytest 进程内累积；conftest 的 autouse 夹具应在用例边界调用。

### `get_feedback_counters() -> dict[str, int]`

返回 ``interactive_feedback`` 计数器快照（拷贝，不是引用）。

供 ``aiia://server/info`` 渲染累计值。

### `reset_failure_streak_for_testing() -> None`

仅供测试：把连续失败的次数清零，让用例互不影响（conftest 的 autouse 夹具调用）。

### `reset_unanswered_streak_for_testing() -> None`

仅供测试：把连续没人回答的轮数清零，让用例互不影响（conftest 的 autouse 夹具调用）。

### `_one_line(text: str, limit: int) -> str`

压成一行并截断：原因要放进一句话里交给 AI。

### `_describe_failure(exc: BaseException) -> str`

把异常写成一句 AI 和用户都读得懂的原因。

### `_giving_up_text(streak: int, reason: str) -> str`

### `_failed_call_response(reason: str) -> list`

interactive_feedback 调用失败时回给 AI 的内容。

失败可能出在交出问题时，也可能出在等答复时。未达 ``_FAILURE_STREAK_LIMIT``：
重调提示；否则写明原因，让 AI 停下并告诉用户。

### `_silence_logging_capability_deprecation() -> None`

Hide the one SDK warning that ``ctx.info`` is known to raise.

``ctx.info`` sends an MCP log notification. The SDK deprecates the logging
capability as of the 2026-07-28 spec (SEP-2577) and says so on stderr the
first time it is used. Clients on the handshake protocols still take these
notifications, and a failed send is swallowed by ``_emit_ctx_info``, so the
call stays and only this message is filtered; any other deprecation shows.

### `async _emit_ctx_info(ctx: FastMCPContext | None, message: str) -> None`

尽力把任务生命周期节点写到 MCP 客户端日志。

``ctx`` 为 ``None`` 时跳过。``ctx.info`` 失败只记 debug，不中断业务。
``logger.event`` / ``logger.info`` 走服务端 stderr；``ctx.info`` 是用户侧进度，可能因协议错误丢失。

### `async _client_keepalive(ctx: FastMCPContext | None) -> AsyncGenerator[None]`

While the block runs, tell the client every 20 s that the call is still alive.

``interactive_feedback`` waits for a person, which takes longer than the idle timeout
clients put on a tool call (Cursor IDE: 120 s). The server sent nothing in the meantime, so
a question that got no answer within two minutes, from a person or from the auto-reply of an
open panel, ended in ``MCP error -32001: Request timed out`` and the reply that came later
went to a request nobody waited for. A client that sent a progress token restarts its idle
timer on every ``notifications/progress``; one that did not, gets nothing
(``report_progress`` is a no-op without a token); one that does not restart on progress is
unaffected, and still gives up at its own limit (Cursor's command-line agent and
``agent acp``: a fixed 60 s).

Design:

- ``ctx`` is ``None`` (pytest, direct calls): nothing is scheduled.
- A send that fails is logged at debug level and retried at the next beat; it never
  reaches the wait, which is what the human is on.
- Leaving the block, by return, error or cancellation, cancels the beat and waits for it,
  so no notification can follow the tool's result and no task outlives the call. Under an
  anyio cancel scope that wait is itself cancelled; the beat is already cancelled by then.
- The first beat comes one interval after the block starts, ``progress`` is the elapsed
  seconds (strictly increasing, as the spec requires) and there is no ``total``: the wait
  can be extended, so its end is not known.

### `async _client_roots(ctx: FastMCPContext | None) -> list[Path]`

The workspace folders the MCP client declares via ``roots/list``.

Empty when there is no ``ctx``, the client does not support roots, the
request times out or fails: the caller then falls back to the other allowed
folders instead of failing the tool call.

The request goes through the session: fastmcp 4 dropped ``Context.list_roots``
and mcp 2 deprecates ``ServerSession.list_roots``, while ``send_request`` is
the supported way to ask. A connection that cannot carry server-to-client
requests (the sessionless 2026-07-28 protocol) raises there and ends up in the
same fallback as a client without roots.

### `_read_local_images(setting: Any, client_roots: list[Path], message: str, task_id: str) -> local_images.PreparedPrompt`

### `async _prepare_local_images(ctx: FastMCPContext | None, message: str, task_id: str) -> local_images.PreparedPrompt`

Resolve the local images ``message`` links to; never raises.

Any failure leaves the prompt as written, which is what was shown before the
feature existed: a broken image instead of a failed tool call. The file work
runs off the event loop under a deadline, so an unresponsive mount cannot
stall the tool call either.

### `_new_request_title(web_ui_config: server_config.WebUIConfig) -> str`

推送标题，按 ``web_ui.language``（``auto`` 跟系统，失败则英文）本地化。

### `_dispatch_new_task_notification(task_id: str, message: str, web_ui_config: server_config.WebUIConfig) -> None`

通知有新任务（system / sound / Bark）；在线程里调用，不抛异常。

``IMMEDIATE`` 会等各渠道答复，Bark 慢时会冻住事件循环，故整段放线程，
调用方 ``asyncio.to_thread`` 等待。``metadata["base_url"]`` 供 Bark 跳转；
回环地址时不带，由渠道记“无可用链接”。

### `_retract_bark_push(task_id: str, timeout: float | None = None) -> None`

任务收场（答了、超时、取消、退出）时撤回 Bark 推送。

``bark_retract`` 没开、这个任务没发过推送时什么也不发生。``timeout`` 为 ``None`` 时只是把活
交给 Bark 渠道自己的守护线程，不会等 Bark 服务器，所以放在任何收场路径里都不会让它多等；
给了秒数时在当前线程里做（退出路径）。从不抛异常。

调用要放在收场路径的最前面：取消时每个 ``await`` 都会被再取消一次（见 ``_run_to_completion``），
排在它后面的语句可能一条也跑不到；这个函数是同步的，不会被取消打断。

### `_wait_for_bark_retractions(timeout: float) -> bool`

退出路径：等后台撤回做完，最多 ``timeout`` 秒；返回是否全部结束。

撤回线程是守护线程，进程退出时不会等它们：不在这里等，删除可能还没发出去进程就没了。
从不抛异常。

### `async _revive_web_ui(config: server_config.WebUIConfig, task_id: str, watch: _WebUILossWatch) -> None`

Web UI 无响应时重启；失败只记日志，等待继续。

``ensure_web_ui_running`` 先做健康检查再起进程：另一个窗口抢先起好了就直接用。
新进程启动时会把持久化的任务恢复出来（``TaskQueue._restore``），所以正在等的
任务通常还在。``CancelledError`` 照常往外抛。

### `_track_task(task_id: str, base_url: str) -> None`

登记待创建任务，并确保退出时会关闭。

### `_untrack_task(task_id: str) -> None`

任务已收场，从 ``_INFLIGHT_TASKS`` 移除。

### `_install_exit_safety_net() -> None`

在还能跑代码的退出路径上关掉在等任务（幂等）。

经 ``cleanup_all`` 钩子、atexit、SIGTERM 三条路；不复用只活在子线程的 ``ServiceManager``
信号处理，以免主线程 ``KeyboardInterrupt`` 后卡在 stdin 线程上。

### `_close_tasks_then_die(signum: int, frame: Any) -> None`

SIGTERM：先关在等任务，再还 Web UI 的租约，最后恢复默认处理并重新发送信号。

无 handler 时 atexit 不跑，``cleanup_all`` 也不会跑，所以租约要在这里还：本进程是最后
一个持有者时，Web UI 随之退出；还有别的进程在用，它就留着。关任务后退出码仍为 -15，
不等 stdin 上的阻塞线程。

### `_install_sigterm_closer() -> None`

默认 SIGTERM 处置时装上 ``_close_tasks_then_die``（幂等）。已有 handler 或 SIG_IGN 不覆盖。

### `reset_inflight_tasks_for_testing() -> None`

仅供测试：清空退出时要关闭的任务清单，并撤掉为它装的退出路径（conftest 的 autouse 夹具调用）。

清单和退出路径跟着模块活整个 pytest 进程。前一个用例留下的条目会在进程退出时被
``_close_inflight_tasks_sync`` 拿去向某个端口发真实的 HTTP 请求，那个端口上说不定
正跑着开发者自己的 Web UI；装在 pytest 进程上的 SIGTERM 处理同理，不该留给后面的用例。

### `_retract_pushes_at_exit(task_ids: list[str]) -> None`

退出前撤回 Bark，总预算 ``_SHUTDOWN_RETRACT_BUDGET_S`` 秒。

对列表里仍在等待的任务发 Bark 删除请求；已在后台跑的撤回在此等待。超预算即停，
不拖住退出。

### `_close_inflight_tasks_sync() -> None`

退出前同步关闭 ``_INFLIGHT_TASKS`` 中的任务（尽力而为）。

IDE 关窗口时事件循环先结束，异步 close 可能发不出去，任务会留在 Web UI 队列或持久化文件里。
在终止 Web UI 之前对每个登记任务 ``POST .../close``；200/404 视为收场。SIGKILL 等无法覆盖。

### `async _close_orphan_task_best_effort(task_id: str, host: str, port: int, client: Any | None = None) -> None`

超时或取消时 POST close，关掉占着 active 槽的孤儿任务。

若只返回重调提示而不关 Web UI 任务，再次调用会堆新任务，用户可能答到旧 prompt 上。

失败只记 debug；``CancelledError`` 必须上抛。200/404 时从 ``_INFLIGHT_TASKS`` 移除。
``client`` 可复用等待路径上的 AsyncClient。

### `_retire_detached_cleanup(future: asyncio.Future[None]) -> None`

### `async _run_to_completion(work: Coroutine[Any, Any, None]) -> None`

在独立 task 里跑 ``work``；``shield`` 避免 handler 取消截断清理逻辑。

### `async wait_for_task_completion(task_id: str, timeout: int = 260) -> dict[str, Any]`

SSE 与 HTTP 轮询并行等待任务完成。

``_sse_listener`` 进入 stream 后 set ``sse_connected``；``_poll_fallback`` 据此选间隔：
已连接时 30 s 一次（对齐 ``TASKS_POLL_SSE_FALLBACK_MS``），否则 2 s。SSE 退出时 ``sse_ended``
可提前唤醒长睡中的轮询。连续 ``ConnectError`` 时 ``_WebUILossWatch`` 可能重启 Web UI。

``finally`` 经 ``_run_to_completion`` 运行 ``_settle_unanswered_task``：还没拿到 result 时，
先重试取回；仍然没有，才调用 ``_close_orphan_task_best_effort`` 关掉任务。
未收场任务留在 ``_INFLIGHT_TASKS``，由 ``_close_inflight_tasks_sync`` 在进程退出时关闭。

### `launch_feedback_ui(summary: str, predefined_options: list[str] | None = None, task_id: str | None = None, timeout: int = 300) -> dict[str, Any]`

废弃：旧版 Python API；请用 ``interactive_feedback`` MCP 工具。

传入的 ``task_id`` 会被忽略，任务 ID 总是自动生成；``timeout`` 大于 0 时至少按 300 秒算。

### `async interactive_feedback(message: str | None = Field(default=None, description='Question, summary, or proposal to display to the human user. MUST be a non-empty string. Supports CommonMark / GitHub-Flavored Markdown (headings, lists, tables, fenced code blocks, links, inline code). Raw HTML is not rendered: every tag is shown as text, except that `<br>` is a line break, so write formatting in Markdown. To show a screenshot or chart that lives on this machine, embed it as a Markdown image whose destination is the file path, e.g. `![chart](/abs/path/chart.png)`, or a path relative to the workspace. The server displays png/jpg/gif/webp/bmp/avif files inside the workspace or the temp directory (max 8 per message, 8 MB each, 16 MB in all). It replaces any other local path with a short note and never reads it. Recommended length: 1-2000 characters. Maximum: 1,000,000 characters (~1 MB UTF-8). The server cuts a longer message there and adds `...` at the end. Best practices: (1) state the question clearly in the first line; (2) include the recommended/default answer when proposing options; (3) escape special characters properly in JSON (use \\" for quotes, \\n for newlines). If omitted or blank, the server falls back to `summary` or `prompt` for cross-tool compatibility.'), predefined_options: list | None = Field(default=None, description='Optional list of predefined choices the user can pick from (rendered as multi-select checkboxes alongside a free-text reply). Use one of two shapes. (a) **RECOMMENDED**: list[dict] of shape {"label": str, "default": bool}. Mark the recommended option with `default: true` so the UI shows a pre-checked checkbox; when the countdown expires, a recommendation the user left unchanged is not returned as their choice. The server also reads `text` or `value` as "label", and `selected` or `checked` as "default". (b) list[str]: simple labels, all initially unchecked (use this when no recommendation is needed). The older parameter `predefined_options_defaults` is removed, and a call that sends it fails. Items that are not a string, an object, or a `[label, default]` pair are silently dropped. A label has at most 10000 characters. The server cuts a longer label and adds `...` at the end. Tips: (1) keep options short, action-oriented and different from each other. (2) PREFER the dict form for ANY recommended option, for example `{"label": "Apply", "default": true}`. The UI renders real pre-checked checkboxes, so do NOT mark a recommendation with a marker word in the label. (3) The user may also ignore the options and reply with free text. If omitted, the server falls back to `options` for cross-tool compatibility.'), summary: str | None = Field(default=None, description='Compatibility alias for `message` (used by noopstudios/Minidoracat interactive-feedback-mcp variants). Used only when `message` is missing or blank.'), prompt: str | None = Field(default=None, description='Compatibility alias for `message`. Used only when `message` is missing or blank.'), options: list | None = Field(default=None, description='Compatibility alias for `predefined_options`. Ignored when `predefined_options` is provided.'), project_directory: str | None = Field(default=None, description='Accepted for compatibility with other feedback MCP variants; this server ignores it.'), submit_button_text: str | None = Field(default=None, description='Accepted for compatibility; this server uses its own UI labels.'), timeout: int | None = Field(default=None, description='Accepted for compatibility; this server uses its own configured backend timeout and auto-resubmit countdown.'), feedback_placeholder: str | None = Field(default=None, description="Optional textarea placeholder hint shown to the user when waiting for free-text feedback. It overrides the global `page.feedbackPlaceholder` i18n string for this task. Examples: 'Paste the error stack trace', 'Describe the visual glitch', 'Reply ok to approve, or no and a reason to reject'. Use one line. Maximum 200 characters. The server cuts a longer text without a warning, and the tool result does not report it. If omitted or empty, the UI uses its default i18n placeholder."), header_label: str | None = Field(default=None, description="Optional short name for the task's tab (e.g. 'Auth', 'DB', 'Layout', 'CSS', 'i18n'). The web page and the VS Code panel show it instead of the task ID. The full ID stays in the tab's tooltip. Maximum 16 characters; the server cuts a longer value. Use one word, with no spaces if you can. It helps most when the user has 3 or more feedback requests open at once. The tab names tell the tasks apart at a glance. If omitted or empty, the tab shows the task ID."), loop_id: str | None = Field(default=None, description="Loop engineering: optional stable identifier shared by every feedback round that belongs to the same goal / outer loop (agent-chosen, e.g. 'auth-refactor-2026-07'). Rounds with the same loop_id are grouped in the server's loop ledger (GET /api/loops). The ledger records which rounds an objective went through and what was decided each time. It is not displayed on the page. Maximum 64 characters; the server cuts a longer value. Omit it for a standalone one-shot question (the default)."), loop_objective: str | None = Field(default=None, description="Loop engineering: optional one-sentence description of the loop's goal (e.g. 'Migrate auth/session.py to PyJWT 2.x with green integration tests'). Pass it on the first round of a loop_id; later rounds may omit it. The server stores it with the task and the loop ledger. It is not displayed on the page. Maximum 500 characters; the server cuts a longer value."), loop_phase: str | None = Field(default=None, description="Loop engineering: optional free-form phase tag for this round, e.g. 'investigate' / 'implement' / 'verify' / 'review'. The server stores it with the task and the loop ledger. It is not displayed on the page. Maximum 32 characters; the server cuts a longer value."), success_criteria: str | None = Field(default=None, description="Loop engineering: optional verifiable completion criteria the human should judge the evidence against (e.g. 'pytest all green + no new ruff warnings + docs regenerated'). The server stores it with the task and the loop ledger. It is not displayed on the page, so put anything the human must read in `message`. Maximum 500 characters; the server cuts a longer value."), iteration_label: str | None = Field(default=None, description="Loop engineering: optional round label such as 'iter-3' or 'attempt-2'. The task's tab shows it as a small badge, so the user can tell the rounds of one loop apart at a glance. Maximum 32 characters; the server cuts a longer value."), feedback_type: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), priority: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), language: str | None = Field(default=None, description="Accepted for compatibility; ignored by this server. The UI language follows the user's saved settings."), tags: list | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), user_id: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), timeout_seconds: int | None = Field(default=None, description='Compatibility alias for `timeout`, for MCP clients that put the unit in the name. This server ignores both fields and uses its own configured backend timeout and auto-resubmit countdown. It logs one debug line when you pass either of them.'), task_id: str | None = Field(default=None, description='Accepted for compatibility. Some agents pre-generate a trace ID and pass it through. This server always generates its own internal task ID and ignores the value that you send. Useful when the same `mcp.json` config also points at MCP variants that *do* honor an externally supplied task ID.')) -> list`

Ask the human user for interactive feedback through the Web UI.

Use this tool whenever you need a human decision, clarification, confirmation,
plan approval, design review, or final sign-off before continuing, especially
when the next step has multiple valid approaches, irreversible side effects,
or significant trade-offs.

Behavior:
- Renders the resolved message (Markdown) and an optional list of options in
  a Web UI; the user submits text + selected options + optional images.
- The call blocks until the user submits, the auto-resubmit countdown
  expires, or the configured backend timeout is reached.
- When the countdown expires, what the user left is their answer: the typed
  text, the attached images, and the ticked options when they differ from
  the ones you marked `default: true`. A recommendation the user did not
  change is not their choice. With nothing of theirs you get the configured
  resubmit prompt, which means: call this tool again.
- On success, returns a list of MCP content blocks (text + image) that
  include the user reply, selected options, and an optional prompt suffix.
- On parameter validation failure, raises `ToolError` so the agent can
  retry with corrected arguments. On service / task failure, returns a
  configurable resubmit prompt instructing the agent to call this tool
  again, instead of silently dropping the request. After 3 failures in
  a row it returns the cause instead: stop calling and tell the user.

Cross-tool compatibility:
- `summary` / `prompt` are accepted as aliases for `message` so the same
  `mcp.json` config can target other feedback MCP variants without
  retraining the agent.
- `options` is an alias for `predefined_options`.
- `project_directory`, `submit_button_text`, `timeout`, `timeout_seconds`,
  `feedback_type`, `priority`, `language`, `tags`, `user_id`, `task_id`
  are accepted but ignored. They prevent the first-call validation
  failures observed when an agent reuses arguments shaped for a
  different feedback MCP server.

## 类

### `class _Streak`

连续次数：``hit`` 加一，``clear`` 清零。

``_FAILURE_STREAK`` 计调用失败；``_UNANSWERED_STREAK`` 计无人回答轮次。
只改返回文案，不拦截下次调用。

#### 方法

##### `__init__(self) -> None`

##### `hit(self) -> int`

##### `clear(self) -> None`

##### `count(self) -> int`

### `class _WebUILossWatch`

数连续 ``ConnectError``，决定是否重启 Web UI。

只有 ``ConnectError`` 算一次拒绝（端口上没有进程在监听）；超时、读错误、HTTP 5xx
都说明 Web UI 还活着，重启它只会添乱。Web UI 回应了任何 HTTP 状态就整个清零，
这次中断里已经用掉的尝试次数也重新计。一次中断里每累计 ``_WEB_UI_LOST_PROBES``
次拒绝才尝试一次（第 3、6、9 次轮询），最多 ``_WEB_UI_REVIVE_MAX`` 次。

单独成类是为了让 ``wait_for_task_completion`` 里只多出两个分支：策略本身（几次
算没了、试几次）可以直接单测，不必每次都起一个会死的 Web UI。

#### 方法

##### `__init__(self) -> None`

##### `answered(self) -> None`

Web UI 回应了（不论 HTTP 状态）：它还活着，重新开始数。

##### `refusal(self) -> None`

一次连接被拒绝。

##### `revive_due(self) -> bool`

现在该不该重启 Web UI；返回 True 时已把这次尝试记上。

### `class FeedbackServiceContext`

反馈服务上下文：进入时加载配置，退出时清理进程。

#### 方法

##### `__init__(self)`

初始化，延迟加载配置

##### `launch_feedback_ui(self, summary: str, predefined_options: list[str] | None = None, task_id: str | None = None, timeout: int = 300) -> dict[str, Any]`

在上下文中启动反馈界面（委托给全局 launch_feedback_ui）
