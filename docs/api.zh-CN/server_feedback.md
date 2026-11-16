# server_feedback

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/server_feedback.md`](../api/server_feedback.md)

反馈交互层 - interactive_feedback 工具实现、任务轮询与上下文管理。

该模块从 `server.py` 抽取反馈相关逻辑，避免在 MCP 入口文件里堆积业务代码。
注意：`interactive_feedback` 的 MCP 工具注册由 `server.py` 持有的 `mcp` 实例完成，
本模块内的 `interactive_feedback` 为“未装饰”的实现函数。

R25.2 性能注解：``httpx`` 顶级导入被推迟到使用点
================================================

本模块只在 SSE 监听 (``_sse_listener``) / launch_feedback_ui / interactive_feedback
三处真正发起 HTTP 时才需要 httpx，``server.py`` 顶层 import 本模块时若再 import
httpx 等于把 ~55 ms 的 transport 初始化预热成本绑死在 MCP 进程 cold-start 上。
搭配 ``service_manager`` 的同步改造（同样推迟到使用点），cold-start 总省 ~55 ms
（``httpx`` 只加载一次，两处任意一个先到都会写入 ``sys.modules`` 命中后续 import）。

注意：本模块没有任何模块级 ``httpx.X`` 类型注解（``except httpx.HTTPError`` 与
``httpx.Timeout(...)`` 都在函数体内），因此**不**需要 ``if TYPE_CHECKING: import httpx``
守护块——三个使用点（``_sse_listener`` / ``launch_feedback_ui`` / ``interactive_feedback``）
直接函数体首行 ``import httpx`` 就够了。``service_manager`` 那边因为有 ``_async_client:
httpx.AsyncClient | None = None`` 等模块级注解，所以保留 TYPE_CHECKING 块；这条
路径上的不对称是有意的。

## 函数

### `_bump_feedback_counter(name: str, by: int = 1) -> None`

``_FEEDBACK_COUNTERS[name] += by``（线程安全；未知 key 时静默）。

遇到未知 key 不抛异常 / 也不创建新 key——拼写错误应当被测试捕获，
而不是在生产里悄悄拉一个新指标。

### `reset_feedback_counters_for_testing() -> None`

R352 (cycle-39 #C2) · **Test-only**: 把 ``_FEEDBACK_COUNTERS`` 全
部归零, 用于跨测试隔离 (v3.8 test-isolation 6th 应用)。

**为什么需要这个 helper?**

``_FEEDBACK_COUNTERS`` 是 module-level dict, 一旦某测试调用了
``_bump_feedback_counter`` 或者真实的 ``interactive_feedback()`` 路径
(例如 e2e 测试 / API 集成测试), 计数会在整个 pytest session 内累积,
污染后续测试对 ``get_feedback_counters()`` 的预期。

与 ``NotificationManager.reset_for_testing()`` (R323) /
``ConfigManager._instance`` reset 思路一致 — 给 module-level 可变状态
暴露显式 reset API, 让 conftest 可以在测试边界 (fixture autouse) 调
用以隔离副作用。

**使用方式 (conftest.py)**::

    @pytest.fixture(autouse=True)
    def _reset_feedback_counters():
        from ai_intervention_agent.server_feedback import (
            reset_feedback_counters_for_testing,
        )
        reset_feedback_counters_for_testing()
        yield
        reset_feedback_counters_for_testing()

### `get_feedback_counters() -> dict[str, int]`

返回 interactive_feedback 计数器快照（R47）；永远是拷贝，不是引用。

给 ``server.server_info_resource`` 在 ``aiia://server/info`` 子块里
渲染，运维侧通过 MCP `resources/read` 拉取即可看到累计值。

### `reset_failure_streak_for_testing() -> None`

**仅供测试**：把连续失败的次数清零，让用例互不影响（conftest 的 autouse 夹具调用）。

### `reset_unanswered_streak_for_testing() -> None`

**仅供测试**：把连续没人回答的轮数清零，让用例互不影响（conftest 的 autouse 夹具调用）。

### `_one_line(text: str, limit: int) -> str`

压成一行并截断：原因要放进一句话里交给 AI。

### `_describe_failure(exc: BaseException) -> str`

把异常写成一句 AI 和用户都读得懂的原因。

### `_giving_up_text(streak: int, reason: str) -> str`

### `_failed_call_response(reason: str) -> list`

一次调用没能把问题交给 Web UI 时，回给 AI 的内容（R857）。

连续失败不到 ``_FAILURE_STREAK_LIMIT`` 次：照旧回“请立即重调”；到了：写明
最近一次的原因，让 AI 停下来告诉用户。

### `_silence_logging_capability_deprecation() -> None`

Hide the one SDK warning that ``ctx.info`` is known to raise.

``ctx.info`` sends an MCP log notification. The SDK deprecates the logging
capability as of the 2026-07-28 spec (SEP-2577) and says so on stderr the
first time it is used. Clients on the handshake protocols still take these
notifications, and a failed send is swallowed by ``_emit_ctx_info``, so the
call stays and only this message is filtered; any other deprecation shows.

### `async _emit_ctx_info(ctx: FastMCPContext | None, message: str) -> None`

Best-effort 把 task lifecycle 关键节点回写到 MCP client 端日志。

R44 helper：被 ``interactive_feedback`` 在 ``task.created`` /
``task.notified`` / ``task.completed`` 等关键锚点调用，让
Cursor / Claude Desktop / ChatGPT Desktop 在 chat sidebar 渲染一行
"正在等用户回复" 进度日志。

设计取舍：
- ``ctx`` 为 ``None``：直接 no-op。pytest / CLI / 集成测试 / 直接 Python
  调用时都会走到这条；保证本工具仍可在 MCP 之外被人测。
- ``ctx.info`` 抛异常：吞掉并降级到本地 ``logger.debug``。MCP client
  连接断开 / 协议异常都不应该让业务流程崩。
- 与 ``logger.event``/``logger.info`` 的关系：
    * ``logger.event``：结构化事件日志，落到 server 端 stderr，运维诊断
      走这条；
    * ``logger.info``：人类可读 server 端日志；
    * ``ctx.info``：发到 MCP client，是 *人类用户* 在 chat 看到的进度。
  三条管线各自独立，互不影响——服务器端日志一定有，client 看到的可能
  因为协议错误丢失，这是预期行为。

### `async _client_keepalive(ctx: FastMCPContext | None) -> AsyncIterator[None]`

R820: while the block runs, tell the client every 20 s that the call is still alive.

``interactive_feedback`` waits for a person, which takes longer than the idle timeout
clients put on a tool call (Cursor IDE: 120 s). The server sent nothing in the meantime, so
a question that was not answered, or auto-submitted by an open panel, within two minutes
ended in ``MCP error -32001: Request timed out`` and the reply that came later went to a
request nobody waited for. A client that sent a progress token restarts its idle timer on
every ``notifications/progress``; one that did not, gets nothing (``report_progress`` is a
no-op without a token); one that does not restart on progress is unaffected, and still
gives up at its own limit (Cursor's command-line agent and ``agent acp``: a fixed 60 s).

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

R830 · 给手机和桌面的"新请求"推送的标题，用用户选的语言写。

``web_ui.language`` 明确选了就用它；``auto`` 取操作系统的语言，说不出来是英文
（见 ``i18n.resolve_lang``）。此前它是写死在代码里的中文，``language = "en"`` 的
人在手机上看到的也是中文标题。

### `_dispatch_new_task_notification(task_id: str, message: str, web_ui_config: server_config.WebUIConfig) -> None`

R776 · 通知用户有新任务（system / sound / Bark）；在工作线程里调用，不会抛异常。

``send_notification`` 的 ``IMMEDIATE`` 触发会一直等到每个渠道都答复
（最长 ``bark_timeout`` + 5 秒），``refresh_config_from_file`` 还要读配置文件。
直接写在 ``interactive_feedback`` 里，Bark 服务器一慢，整个 MCP 服务的事件
循环就冻住这么久：ping、别的工具调用、取消通知和这个任务自己的等待都停着
（真实 stdio 复现：``bark_timeout = 3`` 且服务器不应答时，一个 ping 等了
3.01 秒才得到回答）。这里整段跑在线程里，调用方用 ``asyncio.to_thread`` 等它。

R778 · ``metadata["base_url"]`` 是 Bark 点击跳转链接（``bark_url_template`` 里的
``{base_url}``）的来源，``launch_feedback_ui`` 一直会带上，``interactive_feedback``
从没带过：``bark_action = "url"`` 加 ``external_base_url`` 时，真实推送里没有
``url`` 字段，点通知什么也不发生。解析结果是回环地址（手机够不着）时不带，由
Bark 渠道记下"没有可用链接"。

### `_retract_bark_push(task_id: str, timeout: float | None = None) -> None`

R1096 · 任务收场了（答了、超时、取消、退出）：撤回它的 Bark 推送。

``bark_retract`` 没开、这个任务没发过推送时什么也不发生。``timeout`` 为 ``None`` 时只是把活
交给 Bark 渠道自己的守护线程，不会等 Bark 服务器，所以放在任何收场路径里都不会让它多等；
给了秒数时在当前线程里做（退出路径）。从不抛异常。

调用要放在收场路径的**最前面**：取消时每个 ``await`` 都会被再取消一次（见 ``_run_to_completion``），
排在它后面的语句可能一条也跑不到；这个函数是同步的，不会被取消打断。

### `_wait_for_bark_retractions(timeout: float) -> bool`

R1096 · 退出路径：等已经在后台跑的撤回做完，最多 ``timeout`` 秒；返回是否一个也没剩。

撤回线程是守护线程，进程退出时不会等它们：不在这里等，删除可能还没发出去进程就没了。
从不抛异常。

### `async _revive_web_ui(config: server_config.WebUIConfig, task_id: str, watch: _WebUILossWatch) -> None`

R825：Web UI 进程没了，重新起它；失败只记日志，等待照旧。

``ensure_web_ui_running`` 先做健康检查再起进程：另一个窗口抢先起好了就直接用。
新进程启动时会把持久化的任务恢复出来（``TaskQueue._restore``），所以正在等的
任务通常还在。``CancelledError`` 照常往外抛。

### `_track_task(task_id: str, base_url: str) -> None`

R905：登记一个即将在 Web UI 里创建的任务，并确保进程退出时有人来收拾它。

### `_untrack_task(task_id: str) -> None`

R905：任务已经收场（见 ``_INFLIGHT_TASKS``），退出时不用再管它。

### `_install_exit_safety_net() -> None`

R905：让每一种「还有机会运行代码」的退出，都先把还在等的任务关掉（幂等）。

三条路各管一种退出，少一条就有一类退出把任务留在 Web UI 里：

- ``ServiceManager.cleanup_all`` 的退出前回调：Ctrl-C 和异常重试经 ``server.cleanup_services``
  走到那里，而它马上要终止本进程起的 Web UI，任务必须在那之前关掉；
- atexit：IDE 关窗口的正常情形是关 stdin，``mcp.run`` 随后返回，进程走 atexit 退出。
  不能只靠 ``ServiceManager`` 自己的 atexit：直接复用另一个窗口起的 Web UI 的进程里
  它根本不存在；
- SIGTERM：见 ``_install_sigterm_closer``。

这里**不去**构造 ``ServiceManager``。它在主线程里构造会装上自己的 SIGINT / SIGTERM 处理，
那个处理 ``raise KeyboardInterrupt`` 展开主线程，随后解释器退出时 ``threading._shutdown``
要等 anyio 里阻塞在 stdin 上的非守护线程，stdin 没关就永远等下去（真实 stdio 服务复现：
SIGTERM 之后进程不退出）。

### `_close_tasks_then_die(signum: int, frame: Any) -> None`

R905：SIGTERM 的处理——先把还在等的任务关掉，再让进程照原样被这个信号结束。

没有人处理 SIGTERM 时，信号一到进程就地结束，atexit 一个也不跑。``ServiceManager`` 自己的
处理在真实服务里从来没装上：它是在 ``asyncio.to_thread`` 的工作线程里第一次被创建的，
``signal.signal`` 只能在主线程调用，会抛 ValueError，被当成「非主线程，跳过」。

关完任务后把处置恢复成默认，再给自己补发同一个信号：进程仍然以「被 SIGTERM 终止」退出
（退出码 -15 不变），也不像 ``raise KeyboardInterrupt`` 那样要等解释器退出时阻塞在 stdin
上的线程。Web UI 子进程的去留不归这里管，和从前一样不动它。

### `_install_sigterm_closer() -> None`

R905：SIGTERM 还是默认处置时，装上 ``_close_tasks_then_die``（幂等）。

已经有处理的（``ServiceManager`` 的，宿主进程的）或被忽略的（SIG_IGN）都不去覆盖：前者会
走到 ``cleanup_all`` 的退出前回调，后者是启动者的明确要求。非主线程装不了信号处理
（ValueError），静默跳过，下一次登记任务时再试。

### `reset_inflight_tasks_for_testing() -> None`

**仅供测试**：清空退出时要关闭的任务清单，并撤掉为它装的退出路径（conftest 的 autouse 夹具调用）。

清单和退出路径跟着模块活整个 pytest 进程。前一个用例留下的条目会在进程退出时被
``_close_inflight_tasks_sync`` 拿去向某个端口发真实的 HTTP 请求，那个端口上说不定
正跑着开发者自己的 Web UI；装在 pytest 进程上的 SIGTERM 处理同理，不该留给后面的用例。

### `_retract_pushes_at_exit(task_ids: list[str]) -> None`

R1096 · 退出前撤回 Bark 推送，总共最多等 ``_SHUTDOWN_RETRACT_BUDGET_S`` 秒。

两类要处理：``task_ids`` 里的任务还在等（没有人撤过它们的推送），在这里发删除；任务早已
收场的，撤回线程在后台跑着，这里等它们做完。守护线程不会拖住进程，但进程退出时也不会等它们：
不等，删除可能还没发出去进程就没了。

请求可能比预算久（连接重试、对端不答复）：发删除的活放进守护线程，等它一个预算的时间，到点
就不等了，进程照常退出，线程随进程结束。撤不撤成都不能拖住退出。

### `_close_inflight_tasks_sync() -> None`

R905 · 进程退出前，把本进程还在等的任务从 Web UI 里关掉（同步，尽力而为）。

现象（真实 stdio MCP 服务 + 真实 Web UI 子进程复现）：agent 的 ``interactive_feedback``
还在等人回答，用户关掉 IDE 窗口。MCP 客户端关 stdin，SDK 的 anyio 作用域取消 handler，
``wait_for_task_completion`` 的清理（R13·B1，经 R775 的 ``_run_to_completion`` 放进独立
task）刚发出第一个请求，事件循环就结束了，``asyncio.run`` 把还没跑完的 task 全部取消，
close 一次也没发出去；随后 atexit 终止本进程起的 Web UI。任务留在 Web UI 的队列里，
起 Web UI 的窗口先关则留在 ``tasks-<port>.json`` 里，下一个 Web UI 把它恢复出来。
它的调用者已经不存在，没有人会收到答案：用户在页面最前面看到的是旧问题，新问题排在
它后面，回答旧问题的话字打进了空里（R13 docstring 的 T4 / T5）。另一个窗口还开着时同样：
关掉的那个窗口的问题留在共用的 Web UI 里。

这里在退出路径上同步地补上那一步（挂在哪几条路径上见 ``_install_exit_safety_net``）：
不依赖事件循环，在 ``ServiceManager.cleanup_all`` 终止 Web UI **之前**运行，对每个还登记着
的任务 ``POST /api/tasks/<id>/close``。已经 COMPLETED 的任务 close 路由会跳过（答案不会
被误删），不存在的回 404，都算收场。Web UI 连不上、超时、被限流都只记日志：总时长受
``_SHUTDOWN_CLOSE_BUDGET_S`` 限制，退出不会被它拖住。

进程被 SIGKILL、断电这类没有机会运行任何代码的退出，这里无能为力。

### `async _close_orphan_task_best_effort(task_id: str, host: str, port: int, client: Any | None = None) -> None`

R13·B1 · timeout / cancel 路径的 ghost-task 兜底清理。

历史教训：``wait_for_task_completion`` 在 ``TimeoutError`` 路径仅返回
``_make_resubmit_response()`` 给 MCP 客户端，**不**通知 web_ui。
后果：

    T0   AI invokes interactive_feedback → POST /api/tasks 加 task A
         → web_ui task_queue: A=ACTIVE
    T1+  user 离开，超过 backend_timeout（默认 600s）
    T2   server.py 这边 ``asyncio.wait_for`` TimeoutError
         → 返回 resubmit prompt 给 AI
         → web_ui task_queue: **A 仍 ACTIVE**
    T3   AI 收到 resubmit，重新 invoke interactive_feedback
         → POST /api/tasks 加 task B
         → web_ui: A=ACTIVE, B=PENDING
    T4   user 回来在前端看到的是 ``current_prompt``（绑定 active）
         = task A 的 prompt
    T5   user 提交反馈 → /api/submit → ``task_queue.complete_task(A)``
         → A=COMPLETED, B 升级为 ACTIVE 但 server.py 这边等的是 B
            的 SSE，永远等不到 → 又一次 timeout → 死循环。

本函数 fire-and-forget POST ``/api/tasks/<task_id>/close`` 通知
web_ui ``task_queue.remove_task(task_id)``，让 active 槽腾出来。
所有失败（连接错 / HTTP 非 200 / 网络 timeout）一律吞掉只 debug 日志，
因为父协程已经在 timeout / cancel 通道，cleanup 不该把它进一步阻塞。
``CancelledError`` 必须 re-raise，否则父 cancel 语义被吞，asyncio
loop 关闭时会 warn。

``client`` 用于 ``wait_for_task_completion`` 热路径复用已创建的
AsyncClient；留空时保持历史行为，便于单测和旧调用方直接使用本 helper。

R905：得到 200 / 404（任务已经不在队列里）时，把任务从 ``_INFLIGHT_TASKS`` 去掉；
其它结果它还留在清单里，进程退出时 ``_close_inflight_tasks_sync`` 再试一次。

### `_retire_detached_cleanup(future: asyncio.Future[None]) -> None`

### `async _run_to_completion(work: Coroutine[Any, Any, None]) -> None`

R775 · 在独立 task 里跑 ``work``，调用方被取消也不会把它截断。

MCP runner 用 anyio cancel scope 结束一个请求：scope 退出前，handler 的
每个 ``await`` 都会被再取消一次，``finally`` 里的清理连第一个网络请求都发
不出去。独立 task 不在该 scope 内，``shield`` 再挡住调用方自己的取消；
调用方没被取消时照常等它跑完，异常也照常抛给调用方。

### `async wait_for_task_completion(task_id: str, timeout: int = 260) -> dict[str, Any]`

SSE 事件驱动 + HTTP 轮询保底等待任务完成。

双通道并行：SSE 提供 <50 ms 实时检测，HTTP 轮询作为 SSE 断连的安全网。
任一通道检测到完成即终止另一通道。

【R22.1】HTTP 轮询节奏自适应：
    - SSE 已连接 → 30 s safety net（与前端
      ``static/js/multi_task.js::TASKS_POLL_SSE_FALLBACK_MS = 30000``
      同节奏）；
    - SSE 未连接 / 已断开 → 2 s 紧密兜底（与前端
      ``TASKS_POLL_BASE_MS = 2000`` 同节奏）。
    ``_sse_listener`` 进入 stream 主循环时 set ``sse_connected``，
    所有退出路径在 finally 里 clear；``_poll_fallback`` 每周期读
    flag 决定 interval。SSE 健康场景下，单次任务（默认 240 s 倒计时）
    从 ~119 次冗余 fetch 减到 ~7 次（-94%），节省 web_ui 端 ``task_queue``
    锁竞争与网络栈开销。常量见模块顶部 ``_POLL_INTERVAL_FAST_S`` /
    ``_POLL_INTERVAL_SAFETY_NET_S``。
    R766：SSE 退出时还会叫醒正在睡 30 s 的轮询，让它立刻补一次 fetch。

【R13·B1 ghost-task cleanup】timeout / 父 cancel 路径下，本函数会
在 finally 中通过 ``_close_orphan_task_best_effort`` 通知 web_ui
清理 ``task_queue`` 中的孤儿任务，避免重新 invoke 后旧 task 占着
active 槽位让前端展示错乱的 prompt。
R775：清理经 ``_run_to_completion`` 在独立 task 里跑。MCP runner 用 anyio
cancel scope 取消 handler 时，直接写在 ``finally`` 里 ``await`` 的清理会
被再次取消，close 请求发不出去，被放弃的任务就留在 Web UI 上。

【R825 Web UI 中途没了】两个 IDE 窗口共用一个 Web UI，起它的那个窗口一关，
``ServiceManager.cleanup_all`` 就把它终止；``kill`` 掉、崩溃同理。以前这里
只是每 2 s 轮询一次、每次吞掉 ``ConnectError``，页面打不开，调用却要等到后端
超时（默认 280 s，``timeout=0`` 则永远）才返回。现在轮询连续
``_WEB_UI_LOST_PROBES`` 次被拒绝连接，就调用 ``ensure_web_ui_running`` 重新
起 Web UI，它会把持久化的任务恢复出来，等待照常继续；没被恢复就是 404，
马上拿到“请重新调用”的提示。每次中断最多 ``_WEB_UI_REVIVE_MAX`` 次尝试。

【R905 进程退出】上面的清理都靠事件循环，而 stdin 关闭、SIGTERM 时循环马上就结束，
还没发出去的 close 随 ``asyncio.run`` 一起被取消，任务留在 Web UI 里成了没人在等的
幽灵。等待没有拿到答案、close 也没得到确认的任务留在 ``_INFLIGHT_TASKS`` 里，
``ServiceManager.cleanup_all`` 在终止 Web UI 之前由 ``_close_inflight_tasks_sync``
同步地关掉它们。拿到答案时（本函数的返回值）任务从清单里去掉。

### `launch_feedback_ui(summary: str, predefined_options: list[str] | None = None, task_id: str | None = None, timeout: int = 300) -> dict[str, Any]`

废弃：旧版 Python API，推荐使用 interactive_feedback() MCP 工具。

R25.2: 函数体首行 ``import httpx`` 让下面 ``except httpx.HTTPError`` 在运行时
可以解析符号；同时本函数会调用 ``service_manager.update_web_content`` 等
使用 httpx 的接口，``sys.modules['httpx']`` 命中 cache 后零成本。

### `async interactive_feedback(message: str | None = Field(default=None, description='Question, summary, or proposal to display to the human user. MUST be a non-empty string. Supports CommonMark / GitHub-Flavored Markdown (headings, lists, tables, fenced code blocks, links, inline code). Raw HTML is not rendered: every tag is shown as text, except that `<br>` is a line break, so write formatting in Markdown. To show a screenshot or chart that lives on this machine, embed it as a Markdown image whose destination is the file path, e.g. `![chart](/abs/path/chart.png)` or a path relative to the workspace: png/jpg/gif/webp/bmp/avif files inside the workspace or the temp directory are displayed (max 8 per message, 8 MB each, 16 MB in all); any other local path is replaced by a short note and never read. Recommended length: 1-2000 characters; soft cap 1,000,000 characters (~1 MB UTF-8); inputs longer than the cap are truncated with a trailing ellipsis marker. Best practices: (1) state the question clearly in the first line; (2) include the recommended/default answer when proposing options; (3) escape special characters properly in JSON (use \\" for quotes, \\n for newlines). If omitted, the server falls back to `summary` or `prompt` for cross-tool compatibility.'), predefined_options: list | None = Field(default=None, description='Optional list of predefined choices the user can pick from (rendered as multi-select checkboxes alongside a free-text reply). Two canonical input shapes (the older parallel-array shape `predefined_options_defaults` has been removed; use the dict form below to mark recommended options): (a) **RECOMMENDED** list[dict] of shape {"label": str, "default": bool} — mark the recommended option with `default: true` so the UI shows a pre-checked checkbox; when the countdown expires, a recommendation the user left unchanged is not returned as their choice (field aliases accepted: "label"/"text"/"value", "default"/"selected"/"checked"); (b) list[str] — simple labels, all initially unchecked (use this when no recommendation is needed). Non-string and non-{label,...} items are silently dropped. Each option max length: 10000 characters (longer items truncated). Tips: (1) keep options short, action-oriented and mutually distinguishable; (2) PREFER the dict form for ANY recommended option — `{"label": "Apply", "default": true}`. The UI renders real pre-checked checkboxes, so do NOT use text-prefix hacks (adding marker words to the label) for marking recommendations; (3) the user may also ignore options and reply with free text. If omitted, the server falls back to `options` for cross-tool compatibility.'), summary: str | None = Field(default=None, description='Compatibility alias for `message` (used by noopstudios/Minidoracat interactive-feedback-mcp variants). Ignored when `message` is provided.'), prompt: str | None = Field(default=None, description='Compatibility alias for `message`. Ignored when `message` is provided.'), options: list | None = Field(default=None, description='Compatibility alias for `predefined_options`. Ignored when `predefined_options` is provided.'), project_directory: str | None = Field(default=None, description='Accepted for compatibility with other feedback MCP variants; this server ignores it (project context is taken from the running Web UI / config).'), submit_button_text: str | None = Field(default=None, description='Accepted for compatibility; this server uses its own UI labels.'), timeout: int | None = Field(default=None, description='Accepted for compatibility; this server uses its own configured backend timeout and auto-resubmit countdown.'), feedback_placeholder: str | None = Field(default=None, description="Optional textarea placeholder hint shown to the user when waiting for free-text feedback. Per-task override of the global ``page.feedbackPlaceholder`` i18n string. Examples: 'Paste the error stack trace', 'Describe the visual glitch', 'Reply 'ok' to approve or 'no' + reason to reject'. Length: clamped to 200 characters server-side (single-line placeholders only; longer text is silently truncated and the tool result does not report it). If omitted or empty, the UI uses its default i18n placeholder."), header_label: str | None = Field(default=None, description="Optional short name for the task's tab (e.g. 'Auth', 'DB', 'Layout', 'CSS', 'i18n'), shown instead of the task ID on the web page and in the VS Code panel; the full ID stays in the tab's tooltip. Length: clamped to 16 characters server-side; single-word recommendation, no spaces if avoidable. Especially useful in multi-task mode where the user juggles 3+ concurrent feedback requests — the tab names let them tell the tasks apart at a glance. If omitted or empty, the tab shows the task ID."), loop_id: str | None = Field(default=None, description="Loop engineering: optional stable identifier shared by every feedback round that belongs to the same goal / outer loop (agent-chosen, e.g. 'auth-refactor-2026-07'). Rounds that carry the same loop_id are grouped in the server's loop ledger (GET /api/loops), which records 'which rounds did this objective go through, and what was decided each time'. The page itself does not display it. Length: clamped to 64 characters server-side. Omit for standalone one-shot questions (default behavior unchanged)."), loop_objective: str | None = Field(default=None, description="Loop engineering: optional one-sentence description of the loop's goal (e.g. 'Migrate auth/session.py to PyJWT 2.x with green integration tests'). Pass it on the first round of a loop_id; later rounds may omit it. Stored with the task and the loop ledger, not displayed on the page. Length: clamped to 500 characters server-side."), loop_phase: str | None = Field(default=None, description="Loop engineering: optional free-form phase tag for this round, e.g. 'investigate' / 'implement' / 'verify' / 'review'. Stored with the task and the loop ledger, not displayed on the page. Length: clamped to 32 characters server-side."), success_criteria: str | None = Field(default=None, description="Loop engineering: optional verifiable completion criteria the human should judge the evidence against (e.g. 'pytest all green + no new ruff warnings + docs regenerated'). Stored with the task and the loop ledger but not displayed on the page, so put anything the human must read in `message`. Length: clamped to 500 characters server-side."), iteration_label: str | None = Field(default=None, description="Loop engineering: optional round label such as 'iter-3' or 'attempt-2'. Shown as a small badge on the task's tab so multiple rounds of the same loop are distinguishable at a glance. Length: clamped to 32 characters server-side."), feedback_type: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), priority: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), language: str | None = Field(default=None, description="Accepted for compatibility; UI language follows the user's saved settings."), tags: list | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), user_id: str | None = Field(default=None, description='Accepted for compatibility; ignored by this server.'), timeout_seconds: int | None = Field(default=None, description='Compatibility alias for `timeout` (used by some MCP clients that explicitly suffix the unit). Both fields are accepted for compatibility — this server ignores them and uses its own configured backend timeout / auto-resubmit countdown. When both are provided, this server logs a debug line and discards both, since neither overrides server config.'), task_id: str | None = Field(default=None, description='Accepted for compatibility (some agents pre-generate a trace ID and pass it through); this server always auto-generates an internal task ID and ignores the externally supplied value. Useful when the same `mcp.json` config also points at MCP variants that *do* honour an externally supplied task ID.')) -> list`

Ask the human user for interactive feedback through the Web UI.

Use this tool whenever you need a human decision, clarification, confirmation,
plan approval, design review, or final sign-off before continuing — especially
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

一件事连续发生了几次：发生一次 ``hit`` 加一，``clear`` 清零（R857、R1099）。

``_FAILURE_STREAK`` 数连续失败的调用：失败加一，拿到答复或者等待超时就清零。
``_UNANSWERED_STREAK`` 数连续没人回答的轮次：超时或倒计时代答加一，有人答了就清零。

只是个进程内的计数，不拦截任何调用：下一次调用照样真去连 Web UI，所以用户
把问题处理好之后，AI 再调一次就是好的，不会被上一轮的失败挡住。

#### 方法

##### `__init__(self) -> None`

##### `hit(self) -> int`

##### `clear(self) -> None`

##### `count(self) -> int`

### `class _WebUILossWatch`

R825：数轮询“连续被拒绝连接”的次数，决定该不该把 Web UI 重新起起来。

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

反馈服务上下文管理器 - 自动管理服务启动和清理

#### 方法

##### `__init__(self)`

初始化，延迟加载配置

##### `launch_feedback_ui(self, summary: str, predefined_options: list[str] | None = None, task_id: str | None = None, timeout: int = 300) -> dict[str, Any]`

在上下文中启动反馈界面（委托给全局 launch_feedback_ui）
