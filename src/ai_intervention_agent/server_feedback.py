"""反馈交互层：``interactive_feedback``、任务轮询与上下文管理。

从 ``server.py`` 抽出的反馈逻辑。MCP 在 ``server.py`` 的 ``mcp`` 上注册；这里的
``interactive_feedback`` 未装饰。

``httpx`` 仅在发起 HTTP 的函数里 import（SSE、``launch_feedback_ui``、``interactive_feedback``），
避免冷启动多付约 55 ms transport 初始化。本模块无模块级 ``httpx.*`` 注解，不必
``TYPE_CHECKING``；``service_manager`` 有模块级 ``AsyncClient`` 注解，仍保留该块。
"""

from __future__ import annotations

import asyncio
import atexit
import contextlib
import json
import os
import signal
import threading
import time
import warnings
from collections.abc import AsyncGenerator, Coroutine
from pathlib import Path
from typing import Any, cast
from urllib.parse import quote

from fastmcp.exceptions import ToolError
from fastmcp.server.context import Context as FastMCPContext
from mcp import MCPDeprecationWarning
from mcp.types import (
    ClientCapabilities,
    ListRootsRequest,
    ListRootsResult,
    RootsCapability,
    TextContent,
)
from pydantic import Field

import ai_intervention_agent.bark_options as bark_options
import ai_intervention_agent.i18n as i18n
import ai_intervention_agent.local_images as local_images
import ai_intervention_agent.server_config as server_config
import ai_intervention_agent.service_manager as service_manager
from ai_intervention_agent.config_manager import get_config
from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.exceptions import (
    AIAgentError,
    ServiceConnectionError,
    ServiceTimeoutError,
    ServiceUnavailableError,
    ValidationError,
)
from ai_intervention_agent.text_safety import scrub_lone_surrogates

logger = EnhancedLogger(__name__)


try:
    from ai_intervention_agent.notification_manager import (
        NotificationTrigger,
        notification_manager,
    )
    from ai_intervention_agent.notification_models import NotificationType

    NOTIFICATION_AVAILABLE = True
    logger.info("通知系统已导入")
except ImportError as e:
    logger.warning(f"通知系统不可用: {e}", exc_info=True)
    NOTIFICATION_AVAILABLE = False


_FEEDBACK_COUNTERS: dict[str, int] = {
    "created_total": 0,
    "completed_total": 0,
    "failed_total": 0,
}
_FEEDBACK_COUNTERS_LOCK = threading.Lock()


def _bump_feedback_counter(name: str, by: int = 1) -> None:
    """``_FEEDBACK_COUNTERS[name] += by``（线程安全；未知 key 只记一条 warning）。

    遇到未知 key 不抛异常，也不创建新 key；拼写错误应当被测试捕获，
    而不是在生产里悄悄拉一个新指标。
    """
    if name not in _FEEDBACK_COUNTERS:
        logger.warning(f"_bump_feedback_counter: ignoring unknown counter {name!r}")
        return
    with _FEEDBACK_COUNTERS_LOCK:
        _FEEDBACK_COUNTERS[name] += by


def reset_feedback_counters_for_testing() -> None:
    """仅供测试：把 ``_FEEDBACK_COUNTERS`` 全部归零。

    计数在 pytest 进程内累积；conftest 的 autouse 夹具应在用例边界调用。
    """
    with _FEEDBACK_COUNTERS_LOCK:
        for k in _FEEDBACK_COUNTERS:
            _FEEDBACK_COUNTERS[k] = 0


def get_feedback_counters() -> dict[str, int]:
    """返回 ``interactive_feedback`` 计数器快照（拷贝，不是引用）。

    供 ``aiia://server/info`` 渲染累计值。
    """
    with _FEEDBACK_COUNTERS_LOCK:
        return _FEEDBACK_COUNTERS.copy()


_FAILURE_STREAK_LIMIT = 3
"""连续失败到这个次数后，``interactive_feedback`` 不再回“请立即重调”。

前两次仍回重调提示（Web UI 重启、单次超时等常可自愈）。第三次起写明原因并让 AI 停下：
端口占用、Web UI 起不来之类再试也无效，而失败几乎立刻返回，重调只会让模型空转。"""

_FAILURE_REASON_MAX_CHARS = 400

_TOKEN_WALL_HINT = (
    "Web UI 开着令牌墙，这个 MCP 服务没有被放行。"
    "请检查 network_security.api_token，设好后约 2 秒生效。"
)
"""``401`` 的原因后面接这一句：失败几乎只会来自令牌墙，而用户读到原因时需要知道改哪里。
这句是本服务自己写的固定文字。对方的响应体不能进模型的上下文。"""


class _Streak:
    """连续次数：``hit`` 加一，``clear`` 清零。

    ``_FAILURE_STREAK`` 计调用失败；``_UNANSWERED_STREAK`` 计无人回答轮次。
    只改返回文案，不拦截下次调用。
    """

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._count = 0

    def hit(self) -> int:
        with self._lock:
            self._count += 1
            return self._count

    def clear(self) -> None:
        with self._lock:
            self._count = 0

    @property
    def count(self) -> int:
        with self._lock:
            return self._count


_FAILURE_STREAK = _Streak()

_UNANSWERED_STREAK = _Streak()
"""连续无人回答轮次，用来从 ``resubmit_prompt`` / ``resubmit_followups`` 选文案。

计数在 MCP 进程内，多会话共用 Web UI 时是近似值；重启后归零。"""


def reset_failure_streak_for_testing() -> None:
    """仅供测试：把连续失败的次数清零，让用例互不影响（conftest 的 autouse 夹具调用）。"""
    _FAILURE_STREAK.clear()


def reset_unanswered_streak_for_testing() -> None:
    """仅供测试：把连续没人回答的轮数清零，让用例互不影响（conftest 的 autouse 夹具调用）。"""
    _UNANSWERED_STREAK.clear()


def _one_line(text: str, limit: int) -> str:
    """压成一行并截断：原因要放进一句话里交给 AI。"""
    flat = " ".join(text.split())
    if len(flat) <= limit:
        return flat
    return flat[: limit - 1] + "…"


def _describe_failure(exc: BaseException) -> str:
    """把异常写成一句 AI 和用户都读得懂的原因。"""
    detail = _one_line(str(exc), _FAILURE_REASON_MAX_CHARS)
    name = type(exc).__name__
    if isinstance(exc, AIAgentError):
        # 本项目自己的异常，消息本来就是写给人看的（端口被占用、文件缺失……）。
        return detail or name
    return f"{name}: {detail}" if detail else name


def _giving_up_text(streak: int, reason: str) -> str:
    return (
        f"【interactive_feedback 暂时不可用】已连续 {streak} 次调用失败，"
        "再立刻重试不会有结果。\n"
        f"原因：{reason}\n"
        "请先不要再调用 interactive_feedback：把上面的原因告诉用户，"
        "等用户处理好之后再继续。\n"
        f"(interactive_feedback is unavailable: {streak} consecutive attempts "
        "failed. Do not call it again right away; tell the user the reason "
        "above and wait until it is fixed.)"
    )


def _failed_call_response(reason: str) -> list:
    """interactive_feedback 调用失败时回给 AI 的内容。

    失败可能出在交出问题时，也可能出在等答复时。未达 ``_FAILURE_STREAK_LIMIT``：
    重调提示；否则写明原因，让 AI 停下并告诉用户。
    """
    streak = _FAILURE_STREAK.hit()
    if streak < _FAILURE_STREAK_LIMIT:
        return server_config._make_resubmit_response()
    logger.warning(
        f"interactive_feedback 已连续失败 {streak} 次，这次不再让 AI 立即重试：{reason}"
    )
    return [TextContent(type="text", text=_giving_up_text(streak, reason))]


def _silence_logging_capability_deprecation() -> None:
    """Hide the one SDK warning that ``ctx.info`` is known to raise.

    ``ctx.info`` sends an MCP log notification. The SDK deprecates the logging
    capability as of the 2026-07-28 spec (SEP-2577) and says so on stderr the
    first time it is used. Clients on the handshake protocols still take these
    notifications, and a failed send is swallowed by ``_emit_ctx_info``, so the
    call stays and only this message is filtered; any other deprecation shows.
    """
    warnings.filterwarnings(
        "ignore",
        message="The logging capability is deprecated",
        category=MCPDeprecationWarning,
    )


_silence_logging_capability_deprecation()


async def _emit_ctx_info(
    ctx: FastMCPContext | None,
    message: str,
    **extra: Any,
) -> None:
    """尽力把任务生命周期节点写到 MCP 客户端日志。

    ``ctx`` 为 ``None`` 时跳过。``ctx.info`` 失败只记 debug，不中断业务。
    ``logger.event`` / ``logger.info`` 走服务端 stderr；``ctx.info`` 是用户侧进度，可能因协议错误丢失。
    """
    if ctx is None:
        return
    try:
        if extra:
            await ctx.info(message, extra=extra)
        else:
            await ctx.info(message)
    except Exception as ctx_exc:
        logger.debug(f"ctx.info 失败（已忽略）: {type(ctx_exc).__name__}: {ctx_exc}")


_PROGRESS_KEEPALIVE_INTERVAL_S = 20.0
"""Seconds between progress notifications while waiting for a person.

The Cursor IDE gives a tool call an idle timeout (120 s by default) that every
``notifications/progress`` for the call restarts, for up to an hour in total; the TypeScript MCP
SDK's own default is 60 s. At 20 s a client with a 60 s idle timeout can lose one beat and still
hold on, and the cost is three tiny messages a minute. Cursor's command-line agent and
``agent acp`` use that 60 s as a fixed timeout that progress does not restart, so no beat helps
there.
"""


@contextlib.asynccontextmanager
async def _client_keepalive(ctx: FastMCPContext | None) -> AsyncGenerator[None]:
    """While the block runs, tell the client every 20 s that the call is still alive.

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
    """
    if ctx is None:
        yield
        return

    started = time.monotonic()

    async def beat() -> None:
        while True:
            await asyncio.sleep(_PROGRESS_KEEPALIVE_INTERVAL_S)
            elapsed = time.monotonic() - started
            try:
                await ctx.report_progress(
                    progress=round(elapsed, 3),
                    message=f"Waiting for human feedback ({int(elapsed)} s)",
                )
            except Exception as exc:
                logger.debug(
                    f"progress keepalive failed (ignored): {type(exc).__name__}: {exc}"
                )

    keepalive = asyncio.create_task(beat(), name="interactive-feedback-keepalive")
    try:
        yield
    finally:
        keepalive.cancel()
        with contextlib.suppress(asyncio.CancelledError):
            await keepalive


_CLIENT_ROOTS_TIMEOUT_S = 3.0
_LOCAL_IMAGES_TIMEOUT_S = 20.0
_PROMPT_IMAGES_POST_TIMEOUT_S = 15


async def _client_roots(ctx: FastMCPContext | None) -> list[Path]:
    """The workspace folders the MCP client declares via ``roots/list``.

    Empty when there is no ``ctx``, the client does not support roots, the
    request times out or fails: the caller then falls back to the other allowed
    folders instead of failing the tool call.

    The request goes through the session: fastmcp 4 dropped ``Context.list_roots``
    and mcp 2 deprecates ``ServerSession.list_roots``, while ``send_request`` is
    the supported way to ask. A connection that cannot carry server-to-client
    requests (the sessionless 2026-07-28 protocol) raises there and ends up in the
    same fallback as a client without roots.
    """
    if ctx is None:
        return []
    try:
        session = ctx.session
        if not session.check_client_capability(
            ClientCapabilities(roots=RootsCapability())
        ):
            return []
        declared = await asyncio.wait_for(
            session.send_request(ListRootsRequest(), ListRootsResult),
            _CLIENT_ROOTS_TIMEOUT_S,
        )
    except Exception as exc:
        logger.debug(f"roots/list 不可用（已忽略）: {type(exc).__name__}: {exc}")
        return []
    paths: list[Path] = []
    for root in declared.roots:
        path = local_images.file_uri_to_path(str(root.uri))
        if path is not None:
            paths.append(path)
    return paths


def _read_local_images(
    setting: Any, client_roots: list[Path], message: str, task_id: str
) -> local_images.PreparedPrompt:
    roots = local_images.resolve_allowed_dirs(setting, client_roots)
    return local_images.prepare_prompt_images(message, task_id, roots)


async def _prepare_local_images(
    ctx: FastMCPContext | None, message: str, task_id: str
) -> local_images.PreparedPrompt:
    """Resolve the local images ``message`` links to; never raises.

    Any failure leaves the prompt as written, which is what was shown before the
    feature existed: a broken image instead of a failed tool call. The file work
    runs off the event loop under a deadline, so an unresponsive mount cannot
    stall the tool call either.
    """
    unchanged = local_images.PreparedPrompt(message)
    if not local_images.has_image_candidates(message):
        return unchanged
    try:
        setting = get_config().get_section("feedback").get("local_image_dirs")
        if not local_images.normalize_image_dirs(setting):
            return unchanged
        client_roots = await _client_roots(ctx)
        prepared = await asyncio.wait_for(
            asyncio.to_thread(
                _read_local_images, setting, client_roots, message, task_id
            ),
            _LOCAL_IMAGES_TIMEOUT_S,
        )
    except Exception as exc:
        logger.warning(
            f"本地图片处理失败，提示词按原文发送: {type(exc).__name__}: {exc}",
            exc_info=True,
        )
        return unchanged
    if prepared.images or prepared.skipped:
        logger.info(
            f"任务 {task_id} 的本地图片: 已附带 {len(prepared.images)} 张，"
            f"跳过 {len(prepared.skipped)} 张"
        )
        for skipped in prepared.skipped:
            logger.debug(f"本地图片被跳过: {skipped.ref!r} ({skipped.reason.value})")
    return prepared


def _new_request_title(web_ui_config: server_config.WebUIConfig) -> str:
    """推送标题，按 ``web_ui.language``（``auto`` 跟系统，失败则英文）本地化。"""
    return i18n.get_locale_message(
        "notify.newRequestTitle", i18n.resolve_lang(web_ui_config.language)
    )


def _dispatch_new_task_notification(
    task_id: str, message: str, web_ui_config: server_config.WebUIConfig
) -> None:
    """通知有新任务（system / sound / Bark）；在线程里调用，不抛异常。

    ``IMMEDIATE`` 会等各渠道答复，Bark 慢时会冻住事件循环，故整段放线程，
    调用方 ``asyncio.to_thread`` 等待。``metadata["base_url"]`` 供 Bark 跳转；
    回环地址时不带，由渠道记“无可用链接”。
    """
    try:
        notification_manager.refresh_config_from_file()

        notification_message = message[:100]
        if len(message) > 100:
            notification_message += "..."

        metadata: dict[str, Any] = {
            "task_id": task_id,
            "source": "interactive_feedback",
        }
        # Bark markdown 需要完整提示词；仅开启时写入元数据，避免 in-flight 文件多存一份。
        if bark_options.as_flag(
            getattr(notification_manager.config, "bark_markdown", False)
        ):
            metadata[bark_options.BARK_FULL_MESSAGE_KEY] = message[
                : bark_options.BARK_FULL_MESSAGE_MAX
            ]
        try:
            base_url = server_config.resolve_external_base_url(
                web_ui_config, for_external_use=True
            )
        except Exception as exc:
            base_url = ""
            logger.debug(f"解析 external_base_url 失败: {exc}")
        if base_url:
            metadata["base_url"] = base_url

        event_id = notification_manager.send_notification(
            title=_new_request_title(web_ui_config),
            message=notification_message,
            trigger=NotificationTrigger.IMMEDIATE,
            types=[
                NotificationType.SYSTEM,
                NotificationType.SOUND,
                NotificationType.BARK,
            ],
            metadata=metadata,
            skip_unavailable=True,
        )

        if event_id:
            logger.debug(f"已为任务 {task_id} 发送通知，事件 ID: {event_id}")
        else:
            logger.debug(f"任务 {task_id} 通知已跳过（通知系统已禁用或没有可用渠道）")

    except Exception as e:
        logger.warning(
            f"发送任务通知失败: {e}，任务 {task_id} 已正常创建",
            exc_info=True,
        )


def _retract_bark_push(task_id: str, timeout: float | None = None) -> None:
    """任务收场（答了、超时、取消、退出）时撤回 Bark 推送。

    ``bark_retract`` 没开、这个任务没发过推送时什么也不发生。``timeout`` 为 ``None`` 时只是把活
    交给 Bark 渠道自己的守护线程，不会等 Bark 服务器，所以放在任何收场路径里都不会让它多等；
    给了秒数时在当前线程里做（退出路径）。从不抛异常。

    调用要放在收场路径的最前面：取消时每个 ``await`` 都会被再取消一次（见 ``_run_to_completion``），
    排在它后面的语句可能一条也跑不到；这个函数是同步的，不会被取消打断。
    """
    if not NOTIFICATION_AVAILABLE:
        return
    try:
        notification_manager.retract_task(task_id, timeout)
    except Exception as exc:
        logger.debug(f"撤回任务 {task_id} 的 Bark 推送失败（已忽略）: {exc}")


def _wait_for_bark_retractions(timeout: float) -> bool:
    """退出路径：等后台撤回做完，最多 ``timeout`` 秒；返回是否全部结束。

    撤回线程是守护线程，进程退出时不会等它们：不在这里等，删除可能还没发出去进程就没了。
    从不抛异常。
    """
    if not NOTIFICATION_AVAILABLE:
        return True
    try:
        return bool(notification_manager.wait_for_retractions(timeout))
    except Exception as exc:
        logger.debug(f"等待 Bark 推送撤回失败（已忽略）: {exc}")
        return False


_POLL_INTERVAL_FAST_S = 2.0
_POLL_INTERVAL_SAFETY_NET_S = 30.0


_FETCH_RETRY_BACKOFF_S: tuple[float, ...] = (0.0, 0.1, 0.25, 0.5, 1.0)


_WEB_UI_LOST_PROBES: int = 3
"""连续这么多次连接被拒绝（端口无监听）则认定 Web UI 没了。

三次足以把一次瞬间的失败（重启间隙、系统睡眠唤醒后的第一个包）和进程真的退出了区分开；
再大就是在白白拖长用户的等待；这段时间里页面打不开，问题没处回答。轮询每 2 s 一次，
默认配置的 ``http_max_retries=3`` 让每次被拒绝的请求再多花约 1.5 s（httpx 连接重试的
退避），实测从 Web UI 退出到开始重启 8 到 9 s。"""

_WEB_UI_REVIVE_MAX: int = 3
"""一次等待里最多重启 Web UI 这么多次；任意 HTTP 回应即重新计数。

重启失败的常见原因是端口被别的程序占了，再试也不会好；有上限，日志里最多三条错误，
调用照常等到后端超时然后拿到“请重新调用”的提示。"""


class _WebUILossWatch:
    """数连续 ``ConnectError``，决定是否重启 Web UI。

    只有 ``ConnectError`` 算一次拒绝（端口上没有进程在监听）；超时、读错误、HTTP 5xx
    都说明 Web UI 还活着，重启它只会添乱。Web UI 回应了任何 HTTP 状态就整个清零，
    这次中断里已经用掉的尝试次数也重新计。一次中断里每累计 ``_WEB_UI_LOST_PROBES``
    次拒绝才尝试一次（第 3、6、9 次轮询），最多 ``_WEB_UI_REVIVE_MAX`` 次。

    单独成类是为了让 ``wait_for_task_completion`` 里只多出两个分支：策略本身（几次
    算没了、试几次）可以直接单测，不必每次都起一个会死的 Web UI。
    """

    __slots__ = ("refused", "revives")

    def __init__(self) -> None:
        self.refused = 0
        self.revives = 0

    def answered(self) -> None:
        """Web UI 回应了（不论 HTTP 状态）：它还活着，重新开始数。"""
        self.refused = 0
        self.revives = 0

    def refusal(self) -> None:
        """一次连接被拒绝。"""
        self.refused += 1

    def revive_due(self) -> bool:
        """现在该不该重启 Web UI；返回 True 时已把这次尝试记上。"""
        if self.revives >= _WEB_UI_REVIVE_MAX:
            return False
        if self.refused < _WEB_UI_LOST_PROBES * (self.revives + 1):
            return False
        self.revives += 1
        return True


async def _revive_web_ui(
    config: server_config.WebUIConfig, task_id: str, watch: _WebUILossWatch
) -> None:
    """Web UI 无响应时重启；失败只记日志，等待继续。

    ``ensure_web_ui_running`` 先做健康检查再起进程：另一个窗口抢先起好了就直接用。
    新进程启动时会把持久化的任务恢复出来（``TaskQueue._restore``），所以正在等的
    任务通常还在。``CancelledError`` 照常往外抛。
    """
    logger.warning(
        f"Web UI 没有响应（连续 {watch.refused} 次连接被拒绝），"
        f"任务 {task_id} 仍在等待，正在重新启动"
        f"（第 {watch.revives}/{_WEB_UI_REVIVE_MAX} 次）"
    )
    try:
        await service_manager.ensure_web_ui_running(config)
    except asyncio.CancelledError:
        raise
    except Exception as e:
        logger.warning(f"重新启动 Web UI 失败: {e}")


_DEADLINE_EXTENSION_PROBE_MAX: int = 50
"""backend 超时前探测“用户是否延长了倒计时”的次数上限。

手动延长受 ``COUNTDOWN_EXTENDS_MAX``（默认 3）约束；typing auto-extend 不占该配额。
上限主要防 backend 无限看到 ``remaining_time>0``，避免 ``wait_for_task_completion`` 永不返回。"""


_INFLIGHT_TASKS: dict[str, str] = {}
"""本进程创建且未确认收场的任务：``task_id`` → Web UI 基地址。

收场只有四种：答案交给了调用方；关闭请求得到 200 / 404（任务已不在队列里）；创建请求被
Web UI 以 4xx 拒绝，或者连不上（任务根本没建出来）。取消、异常、5xx 等其它出口都把任务
留在这里，进程退出时由 ``_close_inflight_tasks_sync`` 兜底关掉。"""

_SHUTDOWN_CLOSE_BUDGET_S: float = 1.5
"""退出时关闭在等任务的总时间预算。

IDE 先关 stdin 等进程退出，不退出再发 SIGTERM、再过一阵 SIGKILL，宽限期只有几秒；
关任务是尽力而为，拖不起退出。"""

_SHUTDOWN_CLOSE_REQUEST_TIMEOUT_S: float = 1.0
"""退出时每个 close 请求的超时。"""

_SHUTDOWN_RETRACT_BUDGET_S: float = 1.5
"""退出时撤回 Bark 推送的总等待时间（``bark_retract`` 开启时）。"""

_SHUTDOWN_RETRACT_REQUEST_TIMEOUT_S: float = 1.0
"""退出时每个 Bark 撤回请求的超时。"""


_exit_safety_net_installed: bool = False
"""``_install_exit_safety_net`` 已注册 atexit（一次）。"""

_sigterm_closer_installed: bool = False
"""``_install_sigterm_closer`` 已安装 ``_close_tasks_then_die``。"""


def _track_task(task_id: str, base_url: str) -> None:
    """登记待创建任务，并确保退出时会关闭。"""
    _install_exit_safety_net()
    _INFLIGHT_TASKS[task_id] = base_url


def _untrack_task(task_id: str) -> None:
    """任务已收场，从 ``_INFLIGHT_TASKS`` 移除。"""
    _INFLIGHT_TASKS.pop(task_id, None)


def _install_exit_safety_net() -> None:
    """在还能跑代码的退出路径上关掉在等任务（幂等）。

    经 ``cleanup_all`` 钩子、atexit、SIGTERM 三条路；不复用只活在子线程的 ``ServiceManager``
    信号处理，以免主线程 ``KeyboardInterrupt`` 后卡在 stdin 线程上。
    """
    global _exit_safety_net_installed
    service_manager.register_pre_shutdown_hook(_close_inflight_tasks_sync)
    if not _exit_safety_net_installed:
        atexit.register(_close_inflight_tasks_sync)
        _exit_safety_net_installed = True
    _install_sigterm_closer()


def _close_tasks_then_die(signum: int, frame: Any) -> None:
    """SIGTERM：先关在等任务，再还 Web UI 的租约，最后恢复默认处理并重新发送信号。

    无 handler 时 atexit 不跑，``cleanup_all`` 也不会跑，所以租约要在这里还：本进程是最后
    一个持有者时，Web UI 随之退出；还有别的进程在用，它就留着。关任务后退出码仍为 -15，
    不等 stdin 上的阻塞线程。
    """
    del frame
    try:
        try:
            _close_inflight_tasks_sync()
        finally:
            service_manager.release_web_ui_lease()
    finally:
        signal.signal(signum, signal.SIG_DFL)
        os.kill(os.getpid(), signum)


def _install_sigterm_closer() -> None:
    """默认 SIGTERM 处置时装上 ``_close_tasks_then_die``（幂等）。已有 handler 或 SIG_IGN 不覆盖。"""
    global _sigterm_closer_installed
    sigterm = getattr(signal, "SIGTERM", None)
    if sigterm is None or _sigterm_closer_installed:
        return
    try:
        if signal.getsignal(sigterm) is not signal.SIG_DFL:
            return
        signal.signal(sigterm, _close_tasks_then_die)
    except (ValueError, OSError):
        return
    _sigterm_closer_installed = True


def reset_inflight_tasks_for_testing() -> None:
    """仅供测试：清空退出时要关闭的任务清单，并撤掉为它装的退出路径（conftest 的 autouse 夹具调用）。

    清单和退出路径跟着模块活整个 pytest 进程。前一个用例留下的条目会在进程退出时被
    ``_close_inflight_tasks_sync`` 拿去向某个端口发真实的 HTTP 请求，那个端口上说不定
    正跑着开发者自己的 Web UI；装在 pytest 进程上的 SIGTERM 处理同理，不该留给后面的用例。
    """
    global _exit_safety_net_installed, _sigterm_closer_installed
    _INFLIGHT_TASKS.clear()
    service_manager.unregister_pre_shutdown_hook(_close_inflight_tasks_sync)
    if _exit_safety_net_installed:
        atexit.unregister(_close_inflight_tasks_sync)
        _exit_safety_net_installed = False
    if _sigterm_closer_installed:
        with contextlib.suppress(ValueError, OSError):
            if signal.getsignal(signal.SIGTERM) is _close_tasks_then_die:
                signal.signal(signal.SIGTERM, signal.SIG_DFL)
        _sigterm_closer_installed = False


def _retract_pushes_at_exit(task_ids: list[str]) -> None:
    """退出前撤回 Bark，总预算 ``_SHUTDOWN_RETRACT_BUDGET_S`` 秒。

    对列表里仍在等待的任务发 Bark 删除请求；已在后台跑的撤回在此等待。超预算即停，
    不拖住退出。
    """
    if not NOTIFICATION_AVAILABLE:
        return
    deadline = time.monotonic() + _SHUTDOWN_RETRACT_BUDGET_S
    if task_ids:

        def work() -> None:
            for task_id in task_ids:
                _retract_bark_push(task_id, _SHUTDOWN_RETRACT_REQUEST_TIMEOUT_S)

        worker = threading.Thread(target=work, name="BarkRetractAtExit", daemon=True)
        try:
            worker.start()
        except RuntimeError as exc:
            logger.debug(f"退出前撤回 Bark 推送：不能再建线程（已忽略）: {exc}")
        else:
            worker.join(_SHUTDOWN_RETRACT_BUDGET_S)
            if worker.is_alive():
                logger.debug("退出前撤回 Bark 推送没在预算内做完，不再等")
    if not _wait_for_bark_retractions(max(deadline - time.monotonic(), 0.0)):
        logger.debug("退出前后台撤回 Bark 推送没在预算内做完，不再等")


def _close_inflight_tasks_sync() -> None:
    """退出前同步关闭 ``_INFLIGHT_TASKS`` 中的任务（尽力而为）。

    IDE 关窗口时事件循环先结束，异步 close 可能发不出去，任务会留在 Web UI 队列或持久化文件里。
    在终止 Web UI 之前对每个登记任务 ``POST .../close``；200/404 视为收场。SIGKILL 等无法覆盖。
    """
    pending = list(_INFLIGHT_TASKS.items())
    if not pending:
        # 任务已收场，但 Bark 撤回可能仍在后台，退出前仍要等一轮。
        _retract_pushes_at_exit([])
        return

    import httpx

    from ai_intervention_agent.web_ui_auth import add_token_to_request

    deadline = time.monotonic() + _SHUTDOWN_CLOSE_BUDGET_S
    closed = 0
    try:
        with httpx.Client(
            transport=httpx.HTTPTransport(verify=False),
            trust_env=False,
            event_hooks={"request": [add_token_to_request]},
        ) as client:
            for task_id, base_url in pending:
                left = deadline - time.monotonic()
                if left <= 0:
                    break
                try:
                    resp = client.post(
                        f"{base_url}/api/tasks/{quote(task_id, safe='')}/close",
                        timeout=min(left, _SHUTDOWN_CLOSE_REQUEST_TIMEOUT_S),
                    )
                except httpx.HTTPError as e:
                    logger.debug(f"退出前关闭任务 {task_id} 失败（已忽略）: {e}")
                    continue
                if resp.status_code in (200, 404):
                    _untrack_task(task_id)
                    closed += 1
                else:
                    logger.debug(
                        f"退出前关闭任务 {task_id} 收到非 200: HTTP {resp.status_code}"
                    )
    except Exception as e:
        logger.debug(f"退出前关闭任务出错（已忽略）: {e}")

    # 关任务后撤回 Bark；关失败的也尝试撤。
    _retract_pushes_at_exit([task_id for task_id, _ in pending])

    if closed:
        logger.info(f"进程退出前已关闭 {closed} 个还在等待的任务")
    if _INFLIGHT_TASKS:
        logger.warning(
            f"进程退出前有 {len(_INFLIGHT_TASKS)} 个等待中的任务没能关闭，"
            "它们会留在 Web UI 里"
        )


async def _close_orphan_task_best_effort(
    task_id: str,
    host: str,
    port: int,
    client: Any | None = None,
) -> None:
    """超时或取消时 POST close，关掉占着 active 槽的孤儿任务。

    若只返回重调提示而不关 Web UI 任务，再次调用会堆新任务，用户可能答到旧 prompt 上。

    失败只记 debug；``CancelledError`` 必须上抛。200/404 时从 ``_INFLIGHT_TASKS`` 移除。
    ``client`` 可复用等待路径上的 AsyncClient。
    """
    base_url = server_config.get_target_base_url(host, port)
    close_url = f"{base_url}/api/tasks/{quote(task_id, safe='')}/close"
    try:
        if client is None:
            cfg = service_manager.get_web_ui_config()[0]
            client = service_manager.get_async_client(cfg)

        resp = await client.post(close_url, timeout=2)
        if resp.status_code == 200:
            logger.info(f"超时或取消后，已关闭 Web UI 里的孤儿任务: {task_id}")
        else:
            level = logger.debug if resp.status_code == 404 else logger.warning
            level(f"关闭孤儿任务 {task_id} 时收到非 200: HTTP {resp.status_code}")
        if resp.status_code in (200, 404):
            _untrack_task(task_id)
    except asyncio.CancelledError:
        raise
    except Exception as e:
        logger.debug(f"关闭孤儿任务 {task_id} 失败（已忽略）: {e}")


_DETACHED_CLEANUPS: set[asyncio.Future[None]] = set()


def _retire_detached_cleanup(future: asyncio.Future[None]) -> None:
    _DETACHED_CLEANUPS.discard(future)
    if not future.cancelled() and (error := future.exception()) is not None:
        logger.warning(f"孤儿任务清理出错: {error!r}", exc_info=error)


async def _run_to_completion(work: Coroutine[Any, Any, None]) -> None:
    """在独立 task 里跑 ``work``；``shield`` 避免 handler 取消截断清理逻辑。"""
    task = asyncio.ensure_future(work)
    _DETACHED_CLEANUPS.add(task)
    task.add_done_callback(_retire_detached_cleanup)
    await asyncio.shield(task)


async def wait_for_task_completion(task_id: str, timeout: int = 260) -> dict[str, Any]:
    """SSE 与 HTTP 轮询并行等待任务完成。

    ``_sse_listener`` 进入 stream 后 set ``sse_connected``；``_poll_fallback`` 据此选间隔：
    已连接时 30 s 一次（对齐 ``TASKS_POLL_SSE_FALLBACK_MS``），否则 2 s。SSE 退出时 ``sse_ended``
    可提前唤醒长睡中的轮询。连续 ``ConnectError`` 时 ``_WebUILossWatch`` 可能重启 Web UI。

    ``finally`` 经 ``_run_to_completion`` 运行 ``_settle_unanswered_task``：还没拿到 result 时，
    先重试取回；仍然没有，才调用 ``_close_orphan_task_best_effort`` 关掉任务。
    未收场任务留在 ``_INFLIGHT_TASKS``，由 ``_close_inflight_tasks_sync`` 在进程退出时关闭。
    """
    import httpx

    if timeout > 0:
        timeout = max(timeout, server_config.BACKEND_MIN)

    config, _ = service_manager.get_web_ui_config()
    target_host = server_config.get_target_host(config.host)
    base_url = server_config.get_target_base_url(config.host, config.port)
    api_url = f"{base_url}/api/tasks/{quote(task_id, safe='')}"
    sse_url = f"{base_url}/api/events"

    def _pooled_client() -> Any:
        return service_manager.get_async_client(config)

    start_time_monotonic = time.monotonic()
    effective_timeout: float | None = float(timeout) if timeout > 0 else None

    logger.info(
        f"等待任务完成: {task_id}, "
        f"超时: {'无限等待' if timeout == 0 else f'{timeout}秒'}（SSE + 轮询）"
    )

    completion = asyncio.Event()
    # Set when the wait ends so poll/SSE loops exit on ReadTimeout instead of hanging cleanup.
    stopping = asyncio.Event()

    sse_connected = asyncio.Event()
    sse_ended = asyncio.Event()
    result_box: list[Any] = [None]
    watch = _WebUILossWatch()

    async def _fetch_result() -> dict[str, Any] | None:
        """拉取已完成任务结果；404 返回重调提示。

        每次经 ``_pooled_client()`` 取 client。任意 HTTP 应答算 Web UI 存活；``ConnectError`` 计拒绝。
        """
        try:
            resp = await _pooled_client().get(api_url, timeout=2)
            watch.answered()
            if resp.status_code == 404:
                return server_config._make_resubmit_response(as_mcp=False)
            if resp.status_code == 200:
                data = resp.json()
                if data.get("success") and data.get("task"):
                    task = data["task"]
                    if (
                        isinstance(task, dict)
                        and task.get("status") == "completed"
                        and task.get("result")
                    ):
                        # MCP 边界上再洗孤立代理项，避免 stdio 序列化失败。
                        return scrub_lone_surrogates(task["result"])
        except httpx.ConnectError as e:
            watch.refusal()
            logger.debug(
                f"获取任务结果失败（连接被拒绝，连续 {watch.refused} 次）: {e}"
            )
        except Exception as e:
            logger.debug(f"获取任务结果失败: {e}")
        return None

    async def _sse_listener() -> None:
        """SSE：``task_changed(completed)`` 时完成；复用进程级 httpx 连接池。

        进主循环前 set ``sse_connected``，``finally`` 里 clear。``stream`` 用
        ``httpx.Timeout(None, connect=5.0)``，避免长连接被默认 read 超时切掉。
        完成事件后先退出 ``async with`` 再 ``completion.set()``，避免 cancel 打断
        ``aclose`` 导致连接泄漏。
        """
        import httpx

        completed_via_sse = False
        try:
            stream_client = service_manager.get_async_client(config)
            async with stream_client.stream(
                "GET", sse_url, timeout=httpx.Timeout(None, connect=5.0)
            ) as resp:
                logger.debug(f"SSE 连接已建立: {task_id}")

                sse_connected.set()
                async for line in resp.aiter_lines():
                    if completion.is_set() or stopping.is_set():
                        return
                    stripped = line.strip()
                    if not stripped.startswith("data: "):
                        continue
                    try:
                        ev = json.loads(stripped[6:])
                    except (json.JSONDecodeError, ValueError):
                        continue
                    if (
                        ev.get("task_id") == task_id
                        and ev.get("new_status") == "completed"
                    ):
                        logger.info(f"SSE 检测到任务完成: {task_id}")
                        completed_via_sse = True
                        break
            if completed_via_sse:
                r = await _fetch_result()
                if r is not None:
                    result_box[0] = r
                completion.set()
        except asyncio.CancelledError:
            raise
        except Exception as e:
            logger.debug(f"SSE 监听失败（依赖轮询保底）: {e}")
        finally:
            sse_connected.clear()
            sse_ended.set()

    async def _poll_fallback() -> None:
        """HTTP 轮询：SSE 连接时 30 s，否则 2 s；``sse_ended`` 可提前唤醒。

        达到 ``_WebUILossWatch`` 阈值时调用 ``_revive_web_ui``。
        """
        while not completion.is_set():
            r = await _fetch_result()
            if r is not None:
                result_box[0] = r
                completion.set()
                return
            if stopping.is_set():
                return
            if watch.revive_due():
                await _revive_web_ui(config, task_id, watch)
                if stopping.is_set():
                    return
            sse_ended.clear()
            interval = (
                _POLL_INTERVAL_SAFETY_NET_S
                if sse_connected.is_set()
                else _POLL_INTERVAL_FAST_S
            )
            with contextlib.suppress(TimeoutError):
                await asyncio.wait_for(sse_ended.wait(), timeout=interval)

    sse_task = asyncio.create_task(_sse_listener())
    poll_task = asyncio.create_task(_poll_fallback())

    async def _probe_deadline_extension() -> float | None:
        """backend 超时前探测任务是否仍有剩余倒计时。

        用户延长倒计时或 typing auto-extend 时，返回应继续等待的秒数（含 ``BACKEND_BUFFER``）。
        任务已完成但事件未到则返回短窗口 5 s。否则 ``None``。
        """
        try:
            resp = await _pooled_client().get(api_url, timeout=2)
            if resp.status_code != 200:
                return None
            data = resp.json()
            task = data.get("task") if data.get("success") else None
            if not isinstance(task, dict):
                return None
            if task.get("status") == "completed":
                return 5.0
            remaining = task.get("remaining_time")
            if isinstance(remaining, (int, float)) and remaining > 0:
                from ai_intervention_agent.runtime_constants import BACKEND_BUFFER

                return float(remaining) + BACKEND_BUFFER
        except Exception as e:
            logger.debug(f"探测任务剩余倒计时失败（按超时处理）: {e}")
        return None

    async def _settle_unanswered_task() -> None:
        """没拿到 result 时：先重试取回，仍没有再关掉 web_ui 里的孤儿任务。"""
        if result_box[0] is None:
            for retry_idx, backoff_s in enumerate(_FETCH_RETRY_BACKOFF_S):
                if backoff_s > 0:
                    await asyncio.sleep(backoff_s)
                retry_result = await _fetch_result()
                if retry_result is not None:
                    result_box[0] = retry_result
                    logger.info(
                        f"关闭任务前，第 {retry_idx + 1}/{len(_FETCH_RETRY_BACKOFF_S)} "
                        f"次重试（退避 {backoff_s:.2f}s）取回了结果，"
                        f"不再关闭孤儿任务: {task_id}"
                    )
                    break

        if result_box[0] is None:
            await _close_orphan_task_best_effort(
                task_id, target_host, config.port, client=_pooled_client()
            )

    timed_out = False
    try:
        remaining_wait = effective_timeout
        probes_left = _DEADLINE_EXTENSION_PROBE_MAX
        while True:
            try:
                await asyncio.wait_for(completion.wait(), timeout=remaining_wait)
                break
            except TimeoutError:
                extension = (
                    await _probe_deadline_extension() if probes_left > 0 else None
                )
                probes_left -= 1
                if extension is None or extension <= 0:
                    timed_out = True
                    elapsed = time.monotonic() - start_time_monotonic
                    # 等待期内无人回答是常态，记 INFO 不记 ERROR。
                    logger.info(
                        f"任务在等待时间内没有得到回答，返回重新调用的提示: {task_id}, "
                        f"等待 {elapsed:.1f}s"
                    )
                    break
                remaining_wait = extension
                logger.info(
                    f"任务 {task_id} 倒计时被用户延长，后端继续等待 {extension:.0f}s"
                )
    finally:
        # 收场时先同步撤回 Bark；后续 await 在取消时可能被再次取消。
        _retract_bark_push(task_id)
        stopping.set()
        sse_ended.set()  # wakes a poll that is sleeping
        sse_task.cancel()
        poll_task.cancel()
        with contextlib.suppress(asyncio.CancelledError):
            await sse_task
        with contextlib.suppress(asyncio.CancelledError):
            await poll_task
        await _run_to_completion(_settle_unanswered_task())

    if result_box[0] is not None:
        logger.info(f"任务完成: {task_id}")
        _untrack_task(task_id)
        return cast(dict[str, Any], result_box[0])

    if timed_out:
        return cast(dict[str, Any], server_config._make_resubmit_response(as_mcp=False))

    r = await _fetch_result()
    if r is not None:
        _untrack_task(task_id)
        return r

    return cast(dict[str, Any], server_config._make_resubmit_response(as_mcp=False))


def launch_feedback_ui(
    summary: str,
    predefined_options: list[str] | None = None,
    task_id: str | None = None,
    timeout: int = 300,
) -> dict[str, Any]:
    """废弃：旧版 Python API；请用 ``interactive_feedback`` MCP 工具。

    传入的 ``task_id`` 会被忽略，任务 ID 总是自动生成；``timeout`` 大于 0 时至少按 300 秒算。
    """
    import httpx  # used by `except httpx.HTTPError` below; ruff sees the usage

    if timeout > 0:
        timeout = max(timeout, 300)
    try:
        task_id = server_config._generate_task_id()

        cleaned_summary, cleaned_options = server_config.validate_input(
            summary, predefined_options
        )

        config, auto_resubmit_timeout = service_manager.get_web_ui_config()

        logger.info(
            f"启动反馈界面: prompt_len={len(cleaned_summary)} (自动生成task_id: {task_id})"
        )

        asyncio.run(service_manager.ensure_web_ui_running(config))

        api_url = (
            f"{server_config.get_target_base_url(config.host, config.port)}/api/tasks"
        )

        try:
            client = service_manager.get_sync_client(config)

            response = client.post(
                api_url,
                json={
                    "task_id": task_id,
                    "prompt": cleaned_summary,
                    "predefined_options": cleaned_options,
                },
                timeout=5,
            )

            if response.status_code != 200:
                error_detail = "未知错误"
                try:
                    payload = response.json()
                    if isinstance(payload, dict):
                        error_detail = str(payload.get("error", error_detail))
                    else:
                        error_detail = str(payload)
                except ValueError:
                    try:
                        if response.text:
                            error_detail = response.text[:200]
                    except Exception:
                        pass
                logger.error(
                    f"添加任务失败: HTTP {response.status_code}, 详情: {error_detail}"
                )
                return {
                    "error": f"添加任务失败: {error_detail}",
                }

            logger.info(f"任务已通过API添加到队列: {task_id}")

            if NOTIFICATION_AVAILABLE:
                try:
                    notification_manager.refresh_config_from_file()

                    notification_message = cleaned_summary[:100]
                    if len(cleaned_summary) > 100:
                        notification_message += "..."

                    mcp_types = [
                        NotificationType.SYSTEM,
                        NotificationType.SOUND,
                        NotificationType.BARK,
                    ]
                    base_url = ""
                    try:
                        base_url = server_config.resolve_external_base_url(
                            config, for_external_use=True
                        )
                    except Exception as exc:
                        logger.debug(f"解析 external_base_url 失败: {exc}")

                    notif_metadata: dict[str, Any] = {
                        "task_id": task_id,
                        "source": "launch_feedback_ui",
                    }
                    if base_url:
                        notif_metadata["base_url"] = base_url
                    else:
                        logger.info(
                            "Bark 通知 base_url 为空（host 是回环地址，或未配置 external_base_url）"
                            "；已跳过 url 字段，建议在设置面板配置 web_ui.external_base_url 或 mDNS"
                        )

                    event_id = notification_manager.send_notification(
                        title=_new_request_title(config),
                        message=notification_message,
                        trigger=NotificationTrigger.IMMEDIATE,
                        types=mcp_types,
                        metadata=notif_metadata,
                        skip_unavailable=True,
                    )

                    if event_id:
                        logger.debug(
                            f"已为任务 {task_id} 发送通知，事件 ID: {event_id}"
                        )
                    else:
                        logger.debug(
                            f"任务 {task_id} 通知已跳过（通知系统已禁用或没有可用渠道）"
                        )

                except Exception as e:
                    logger.warning(
                        f"发送任务通知失败: {e}，任务 {task_id} 已正常创建",
                        exc_info=True,
                    )
            else:
                logger.debug("通知系统不可用，跳过通知发送")

        except httpx.HTTPError as e:
            logger.error(f"添加任务请求失败: {e}", exc_info=True)
            return {
                "error": f"无法连接到 Web UI：{e}。请确认 Web UI 服务已启动，并检查地址/端口配置（如 network_security.bind_interface、web_ui.port 或 VS Code 的 serverUrl）。"
            }

        backend_timeout = server_config.calculate_backend_timeout(
            auto_resubmit_timeout,
            max_timeout=max(timeout, 0),
            infinite_wait=(timeout == 0),
        )
        logger.info(
            f"后端等待时间: {backend_timeout}秒 (前端倒计时: {auto_resubmit_timeout}秒, 传入的 timeout: {timeout}秒)"
        )

        result = asyncio.run(wait_for_task_completion(task_id, timeout=backend_timeout))

        if "error" in result:
            logger.error(f"任务执行失败: {result['error']}")
            return {"error": result["error"]}

        logger.info("用户反馈收集完成")
        return result

    except ValueError as e:
        logger.error(f"输入参数错误: {e}", exc_info=True)
        raise ValidationError(f"参数验证失败: {e}", code="invalid_params") from e
    except FileNotFoundError as e:
        logger.error(f"文件未找到: {e}", exc_info=True)
        raise ServiceUnavailableError(
            f"必要文件缺失: {e}", code="file_not_found"
        ) from e
    except (
        ServiceConnectionError,
        ServiceTimeoutError,
        ServiceUnavailableError,
        ValidationError,
    ):
        raise
    except Exception as e:
        logger.error(f"启动反馈界面失败: {e}", exc_info=True)
        raise ServiceUnavailableError(
            f"反馈界面启动失败: {e}", code="start_failed"
        ) from e


async def interactive_feedback(
    message: str | None = Field(
        default=None,
        description=(
            "Question, summary, or proposal to display to the human user. "
            "MUST be a non-empty string. Supports CommonMark / GitHub-Flavored Markdown "
            "(headings, lists, tables, fenced code blocks, links, inline code). "
            "Raw HTML is not rendered: every tag is shown as text, except that `<br>` is a "
            "line break, so write formatting in Markdown. "
            "To show a screenshot or chart that lives on this machine, embed it as a "
            "Markdown image whose destination is the file path, e.g. "
            "`![chart](/abs/path/chart.png)`, or a path relative to the workspace. "
            "The server displays png/jpg/gif/webp/bmp/avif files inside the workspace "
            "or the temp directory (max 8 per message, 8 MB each, 16 MB in all). "
            "It replaces any other local path with a short note and never reads it. "
            "Recommended length: 1-2000 characters. "
            "Maximum: 1,000,000 characters (~1 MB UTF-8). "
            "The server cuts a longer message there and adds `...` at the end. "
            "Best practices: (1) state the question clearly in the first line; "
            "(2) include the recommended/default answer when proposing options; "
            '(3) escape special characters properly in JSON (use \\" for quotes, \\n for newlines). '
            "If omitted or blank, the server falls back to `summary` or `prompt` for cross-tool compatibility."
        ),
    ),
    predefined_options: list | None = Field(
        default=None,
        description=(
            "Optional list of predefined choices the user can pick from "
            "(rendered as multi-select checkboxes alongside a free-text reply). "
            "Use one of two shapes. "
            "(a) **RECOMMENDED**: list[dict] of shape "
            '{"label": str, "default": bool}. Mark the recommended option '
            "with `default: true` so the UI shows a pre-checked checkbox; "
            "when the countdown expires, a recommendation the user left "
            "unchanged is not returned as their choice. "
            'The server also reads `text` or `value` as "label", and '
            '`selected` or `checked` as "default". '
            "(b) list[str]: simple labels, all initially unchecked "
            "(use this when no recommendation is needed). "
            "The older parameter `predefined_options_defaults` is removed, "
            "and a call that sends it fails. "
            "Items that are not a string, an object, or a `[label, default]` pair are silently dropped. "
            "A label has at most 10000 characters. "
            "The server cuts a longer label and adds `...` at the end. "
            "Tips: "
            "(1) keep options short, action-oriented and different from each other. "
            "(2) PREFER the dict form for ANY recommended option, "
            'for example `{"label": "Apply", "default": true}`. '
            "The UI renders real pre-checked checkboxes, "
            "so do NOT mark a recommendation with a marker word in the label. "
            "(3) The user may also ignore the options and reply with free text. "
            "If omitted, the server falls back to `options` for "
            "cross-tool compatibility."
        ),
    ),
    summary: str | None = Field(
        default=None,
        description=(
            "Compatibility alias for `message` (used by noopstudios/Minidoracat "
            "interactive-feedback-mcp variants). Used only when `message` is missing or blank."
        ),
    ),
    prompt: str | None = Field(
        default=None,
        description="Compatibility alias for `message`. Used only when `message` is missing or blank.",
    ),
    options: list | None = Field(
        default=None,
        description=(
            "Compatibility alias for `predefined_options`. "
            "Ignored when `predefined_options` is provided."
        ),
    ),
    project_directory: str | None = Field(
        default=None,
        description=(
            "Accepted for compatibility with other feedback MCP variants; this server "
            "ignores it."
        ),
    ),
    submit_button_text: str | None = Field(
        default=None,
        description="Accepted for compatibility; this server uses its own UI labels.",
    ),
    timeout: int | None = Field(
        default=None,
        description=(
            "Accepted for compatibility; this server uses its own configured backend "
            "timeout and auto-resubmit countdown."
        ),
    ),
    # gemini-cli ``ask_user`` schema; credit here, not in Field description.
    feedback_placeholder: str | None = Field(
        default=None,
        description=(
            "Optional textarea placeholder hint shown to the user when waiting "
            "for free-text feedback. It overrides the global "
            "`page.feedbackPlaceholder` i18n string for this task. "
            "Examples: 'Paste the error stack trace', 'Describe the visual glitch', "
            "'Reply ok to approve, or no and a reason to reject'. "
            "Use one line. Maximum 200 characters. "
            "The server cuts a longer text without a warning, and the tool "
            "result does not report it. "
            "If omitted or empty, the UI uses its default i18n placeholder."
        ),
    ),
    # gemini-cli ``ask_user.header``; credit here only.
    header_label: str | None = Field(
        default=None,
        description=(
            "Optional short name for the task's tab (e.g. 'Auth', 'DB', "
            "'Layout', 'CSS', 'i18n'). The web page and the VS Code panel show "
            "it instead of the task ID. The full ID stays in the tab's "
            "tooltip. Maximum 16 characters; the server cuts a longer value. "
            "Use one word, with no spaces if you can. It helps most when the "
            "user has 3 or more feedback requests open at once. "
            "The tab names tell the tasks apart at a glance. "
            "If omitted or empty, the tab shows the task ID."
        ),
    ),
    loop_id: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional stable identifier shared by every "
            "feedback round that belongs to the same goal / outer loop "
            "(agent-chosen, e.g. 'auth-refactor-2026-07'). Rounds with the "
            "same loop_id are grouped in the server's loop ledger "
            "(GET /api/loops). The ledger records which rounds an objective "
            "went through and what was decided each time. It is not "
            "displayed on the page. Maximum 64 characters; the server cuts a "
            "longer value. Omit it for a standalone one-shot question (the default)."
        ),
    ),
    loop_objective: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional one-sentence description of the "
            "loop's goal (e.g. 'Migrate auth/session.py to PyJWT 2.x with "
            "green integration tests'). Pass it on the first round of a "
            "loop_id; later rounds may omit it. The server stores it with the "
            "task and the loop ledger. It is not displayed on the page. "
            "Maximum 500 characters; the server cuts a longer value."
        ),
    ),
    loop_phase: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional free-form phase tag for this round, "
            "e.g. 'investigate' / 'implement' / 'verify' / 'review'. The server "
            "stores it with the task and the loop ledger. It is not displayed "
            "on the page. Maximum 32 characters; the server cuts a longer value."
        ),
    ),
    success_criteria: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional verifiable completion criteria the "
            "human should judge the evidence against (e.g. 'pytest all "
            "green + no new ruff warnings + docs regenerated'). The server "
            "stores it with the task and the loop ledger. It is not displayed "
            "on the page, so put anything the human must read in `message`. "
            "Maximum 500 characters; the server cuts a longer value."
        ),
    ),
    iteration_label: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional round label such as 'iter-3' or "
            "'attempt-2'. The task's tab shows it as a small badge, so the "
            "user can tell the rounds of one loop apart at a glance. "
            "Maximum 32 characters; the server cuts a longer value."
        ),
    ),
    feedback_type: str | None = Field(
        default=None,
        description="Accepted for compatibility; ignored by this server.",
    ),
    priority: str | None = Field(
        default=None,
        description="Accepted for compatibility; ignored by this server.",
    ),
    language: str | None = Field(
        default=None,
        description=(
            "Accepted for compatibility; ignored by this server. The UI language "
            "follows the user's saved settings."
        ),
    ),
    tags: list | None = Field(
        default=None,
        description="Accepted for compatibility; ignored by this server.",
    ),
    user_id: str | None = Field(
        default=None,
        description="Accepted for compatibility; ignored by this server.",
    ),
    timeout_seconds: int | None = Field(
        default=None,
        description=(
            "Compatibility alias for `timeout`, for MCP clients that put the "
            "unit in the name. This server ignores both fields and uses its own "
            "configured backend timeout and auto-resubmit countdown. "
            "It logs one debug line when you pass either of them."
        ),
    ),
    task_id: str | None = Field(
        default=None,
        description=(
            "Accepted for compatibility. Some agents pre-generate a trace ID "
            "and pass it through. This server always generates its own "
            "internal task ID and ignores the value that you send. "
            "Useful when the same `mcp.json` config also points at MCP "
            "variants that *do* honor an externally supplied task ID."
        ),
    ),
    *,
    ctx: FastMCPContext | None = None,
) -> list:
    """Ask the human user for interactive feedback through the Web UI.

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
    """
    # 工具 docstring 给模型看；维护者说明写在这里。MCP 注册在 ``server.py``。
    # ``import httpx`` 推迟加载。``ctx`` 由 FastMCP 注入，缺省 None 便于直接测试。
    import httpx  # used by `except httpx.HTTPError` below; ruff sees the usage

    resolved_message: Any = message
    if resolved_message is None or (
        isinstance(resolved_message, str) and not resolved_message.strip()
    ):
        for alias_name, alias_value in (("summary", summary), ("prompt", prompt)):
            if isinstance(alias_value, str) and alias_value.strip():
                logger.info(
                    f"interactive_feedback: 收到 '{alias_name}' 别名参数，已映射到 'message'"
                )
                resolved_message = alias_value
                break

    resolved_options: list | None = predefined_options
    if resolved_options is None and isinstance(options, list):
        logger.info(
            "interactive_feedback: 收到 'options' 别名参数，已映射到 'predefined_options'"
        )
        resolved_options = options

    _ignored_compat = {
        name: value
        for name, value in (
            ("project_directory", project_directory),
            ("submit_button_text", submit_button_text),
            ("timeout", timeout),
            ("timeout_seconds", timeout_seconds),
            ("feedback_type", feedback_type),
            ("priority", priority),
            ("language", language),
            ("tags", tags),
            ("user_id", user_id),
            ("task_id", task_id),
        )
        if value not in (None, "", [])
    }
    if _ignored_compat:
        logger.debug(
            f"interactive_feedback: 收到兼容字段（已忽略）: {list(_ignored_compat.keys())}"
        )

    try:
        (
            cleaned_message,
            cleaned_options,
            cleaned_defaults,
        ) = server_config.validate_input_with_defaults(
            cast(str, resolved_message), resolved_options
        )
        if not cleaned_message:
            # 空 message 应在前端就 ``ToolError``，避免建任务后被 400 且连续重调。
            raise ValueError("message is empty (a blank message counts as empty)")
    except (ValueError, ValidationError) as e:
        logger.warning(f"interactive_feedback 参数错误: {e}")
        raise ToolError(
            f"Invalid argument: {e}. "
            "Please ensure 'message' (or alias 'summary'/'prompt') is a non-empty string "
            "and 'predefined_options' (or alias 'options'), if provided, is a list of strings "
            "or {label, default} objects, then retry."
        ) from e

    predefined_options_list = cleaned_options
    predefined_options_defaults = cleaned_defaults

    try:
        task_id = server_config._generate_task_id()

        _task_t0 = time.monotonic()
        logger.event(
            "task.created",
            task_id=task_id,
            message_len=len(cleaned_message),
            options_count=len(predefined_options_list)
            if predefined_options_list
            else 0,
            has_defaults=bool(predefined_options_defaults),
        )
        _bump_feedback_counter("created_total")

        logger.info(
            f"收到反馈请求: prompt_len={len(cleaned_message)} (自动生成task_id: {task_id})"
        )
        await _emit_ctx_info(
            ctx,
            f"Created interactive feedback task {task_id}",
            task_id=task_id,
            message_len=len(cleaned_message),
            options_count=len(predefined_options_list)
            if predefined_options_list
            else 0,
        )

        config, auto_resubmit_timeout = service_manager.get_web_ui_config()
        client = service_manager.get_async_client(config)

        await service_manager.ensure_web_ui_running(config, client=client)

        target_host = server_config.get_target_host(config.host)
        base_url = server_config.get_target_base_url(config.host, config.port)
        api_url = f"{base_url}/api/tasks"

        prepared = await _prepare_local_images(ctx, cleaned_message, task_id)
        task_payload: dict[str, Any] = {
            "task_id": task_id,
            "prompt": prepared.prompt,
            "predefined_options": predefined_options_list,
            "predefined_options_defaults": predefined_options_defaults,
            "feedback_placeholder": feedback_placeholder,
            "header_label": header_label,
            "loop_id": loop_id,
            "loop_objective": loop_objective,
            "loop_phase": loop_phase,
            "success_criteria": success_criteria,
            "iteration_label": iteration_label,
        }
        if prepared.images:
            task_payload["prompt_images"] = local_images.encode_prompt_images(
                prepared.images
            )

        _track_task(task_id, base_url)
        try:
            response = await client.post(
                api_url,
                json=task_payload,
                timeout=_PROMPT_IMAGES_POST_TIMEOUT_S if prepared.images else 5,
            )

            if response.status_code != 200:
                error_detail = "未知错误"
                # 失败原因只引用 Web UI JSON 的 error 字段。
                web_ui_error = ""
                try:
                    payload = response.json()
                    if isinstance(payload, dict):
                        error_detail = str(payload.get("error", error_detail))
                        if isinstance(payload.get("error"), str):
                            web_ui_error = payload["error"]
                    else:
                        error_detail = str(payload)
                except ValueError as e:
                    logger.warning(
                        f"添加任务失败响应不是有效 JSON: {e}",
                        exc_info=True,
                    )
                    try:
                        if response.text:
                            error_detail = response.text[:200]
                    except Exception:
                        pass
                logger.error(
                    f"添加任务失败: HTTP {response.status_code}, 详情: {error_detail}"
                )
                logger.event(
                    "task.failed",
                    task_id=task_id,
                    stage="notify",
                    reason=f"http_{response.status_code}",
                )
                _bump_feedback_counter("failed_total")

                reason = f"Web UI 拒绝了新任务（HTTP {response.status_code}"
                if web_ui_error:
                    reason += f"：{_one_line(web_ui_error, 120)}"
                reason += "）"
                if response.status_code == 401:
                    reason += "。" + _TOKEN_WALL_HINT
                if response.status_code < 500:
                    # 4xx 未建任务则 untrack；5xx 可能已入队，留在 in-flight 清单。
                    _untrack_task(task_id)
                return _failed_call_response(reason)

            logger.info(f"任务已通过API添加到队列: {task_id}")
            logger.event(
                "task.notified",
                task_id=task_id,
                host=target_host,
                port=int(config.port),
            )
            await _emit_ctx_info(
                ctx,
                f"Waiting for human feedback on task {task_id}",
                task_id=task_id,
                web_ui_host=target_host,
                web_ui_port=int(config.port),
            )

            if NOTIFICATION_AVAILABLE:
                await asyncio.to_thread(
                    _dispatch_new_task_notification,
                    task_id,
                    cleaned_message,
                    config,
                )
            else:
                logger.debug("通知系统不可用，跳过通知发送")

        except httpx.HTTPError as e:
            logger.error(f"添加任务请求失败，无法连接到 Web UI: {e}", exc_info=True)
            logger.event(
                "task.failed",
                task_id=task_id,
                stage="notify",
                reason=f"httpx_error:{type(e).__name__}",
            )
            _bump_feedback_counter("failed_total")

            # 读超时可能任务已入队；重调前先 close，避免留下孤儿任务。
            await _run_to_completion(
                _close_orphan_task_best_effort(
                    task_id, target_host, config.port, client=client
                )
            )
            if isinstance(e, httpx.ConnectError):
                _untrack_task(task_id)
            return _failed_call_response(f"连不上 Web UI（{_describe_failure(e)}）")
        except asyncio.CancelledError:
            # 通知线程可能仍在发推送；先登记撤回再关任务。
            _retract_bark_push(task_id)
            await _run_to_completion(
                _close_orphan_task_best_effort(
                    task_id, target_host, config.port, client=client
                )
            )
            raise

        backend_timeout = server_config.calculate_backend_timeout(auto_resubmit_timeout)
        logger.info(
            f"后端等待时间: {backend_timeout}秒 (前端倒计时: {auto_resubmit_timeout}秒)"
        )
        async with _client_keepalive(ctx):
            result = await wait_for_task_completion(task_id, timeout=backend_timeout)

        if "error" in result:
            logger.error(f"任务执行失败: {result['error']}, 任务 ID: {task_id}")
            logger.event(
                "task.failed",
                task_id=task_id,
                stage="wait",
                reason=str(result["error"])[:80],
                duration_ms=int((time.monotonic() - _task_t0) * 1000),
            )
            _bump_feedback_counter("failed_total")

            return _failed_call_response(
                f"等待用户答复时出错：{_one_line(str(result['error']), 200)}"
            )

        if (
            isinstance(result, dict)
            and set(result.keys()) == {"text"}
            and isinstance(result.get("text"), str)
        ):
            logger.event(
                "task.failed",
                task_id=task_id,
                stage="wait",
                reason="timeout_or_task_lost",
                duration_ms=int((time.monotonic() - _task_t0) * 1000),
            )
            _bump_feedback_counter("failed_total")
            # 正常无人回答不算调用失败：failed_total 仍加一，连续失败次数清零；按轮次选重调文案。
            _FAILURE_STREAK.clear()
            resubmit_text = server_config.pick_resubmit_text(
                str(result["text"]), _UNANSWERED_STREAK.hit()
            )
            await _emit_ctx_info(
                ctx,
                f"Task {task_id} timed out or was lost before human feedback arrived",
                task_id=task_id,
            )
            return [TextContent(type="text", text=resubmit_text)]

        logger.info("反馈请求处理完成")
        _completed_duration_ms = int((time.monotonic() - _task_t0) * 1000)
        logger.event(
            "task.completed",
            task_id=task_id,
            duration_ms=_completed_duration_ms,
        )
        _bump_feedback_counter("completed_total")
        _FAILURE_STREAK.clear()
        if isinstance(result, dict) and result.get("auto_resubmit") is True:
            # 倒计时代答：按无人回答轮次换重调文案。
            result = {
                **result,
                "user_input": server_config.pick_resubmit_text(
                    str(result.get("user_input") or ""), _UNANSWERED_STREAK.hit()
                ),
            }
        else:
            _UNANSWERED_STREAK.clear()
        await _emit_ctx_info(
            ctx,
            f"Received human feedback for task {task_id} (took {_completed_duration_ms} ms)",
            task_id=task_id,
            duration_ms=_completed_duration_ms,
        )

        # ``loop_phase`` / ``header_label`` 参与 ``prompt_suffix_presets`` 选后缀。
        suffix_scope = {"loop_phase": loop_phase, "header_label": header_label}

        if isinstance(result, dict):
            if (
                "images" in result
                or "user_input" in result
                or "selected_options" in result
            ):
                return server_config.parse_structured_response(result, **suffix_scope)

            legacy = result.get("interactive_feedback")
            if isinstance(legacy, str) and legacy.strip():
                return [
                    TextContent(
                        type="text",
                        text=server_config._append_prompt_suffix(
                            legacy, **suffix_scope
                        ),
                    )
                ]

            fallback = (
                result.get("text")
                if isinstance(result.get("text"), str)
                else str(result)
            )
            return [
                TextContent(
                    type="text",
                    text=server_config._append_prompt_suffix(
                        str(fallback), **suffix_scope
                    ),
                )
            ]

        return [
            TextContent(
                type="text",
                text=server_config._append_prompt_suffix(str(result), **suffix_scope),
            )
        ]

    except Exception as e:
        logger.error(f"interactive_feedback 工具执行失败: {e}", exc_info=True)
        _bump_feedback_counter("failed_total")

        return _failed_call_response(_describe_failure(e))


class FeedbackServiceContext:
    """反馈服务上下文：进入时加载配置，退出时清理进程。"""

    def __init__(self):
        """初始化，延迟加载配置"""
        self.service_manager = service_manager.ServiceManager()
        self.config = None
        self.script_dir = None

    def __enter__(self):
        """加载配置并返回 self"""
        try:
            self.config, self.auto_resubmit_timeout = (
                service_manager.get_web_ui_config()
            )
            self.script_dir = Path(__file__).resolve().parent
            logger.info(
                f"反馈服务上下文已初始化，自动回复倒计时: {self.auto_resubmit_timeout}秒"
            )
            return self
        except Exception as e:
            logger.error(f"初始化反馈服务上下文失败: {e}", exc_info=True)
            raise

    def __exit__(self, exc_type, exc_val, exc_tb):
        """清理所有服务进程（退出上下文时）"""
        del exc_tb
        try:
            self.service_manager.cleanup_all(shutdown_notification_manager=False)
            if exc_type is KeyboardInterrupt:
                logger.info("收到中断信号，服务已清理")
            elif exc_type is not None:
                logger.error(f"异常退出，服务已清理: {exc_type.__name__}: {exc_val}")
            else:
                logger.info("正常退出，服务已清理")
        except Exception as e:
            logger.error(f"清理服务时出错: {e}", exc_info=True)

    def launch_feedback_ui(
        self,
        summary: str,
        predefined_options: list[str] | None = None,
        task_id: str | None = None,
        timeout: int = 300,
    ) -> dict[str, Any]:
        """在上下文中启动反馈界面（委托给全局 launch_feedback_ui）"""
        return launch_feedback_ui(summary, predefined_options, task_id, timeout)
