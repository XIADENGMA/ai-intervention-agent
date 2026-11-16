"""反馈交互层 - interactive_feedback 工具实现、任务轮询与上下文管理。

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
from collections.abc import AsyncIterator, Coroutine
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
    """``_FEEDBACK_COUNTERS[name] += by``（线程安全；未知 key 时静默）。

    遇到未知 key 不抛异常 / 也不创建新 key——拼写错误应当被测试捕获，
    而不是在生产里悄悄拉一个新指标。
    """
    if name not in _FEEDBACK_COUNTERS:
        logger.warning(f"_bump_feedback_counter: ignoring unknown counter {name!r}")
        return
    with _FEEDBACK_COUNTERS_LOCK:
        _FEEDBACK_COUNTERS[name] += by


def reset_feedback_counters_for_testing() -> None:
    """R352 (cycle-39 #C2) · **Test-only**: 把 ``_FEEDBACK_COUNTERS`` 全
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
    """
    with _FEEDBACK_COUNTERS_LOCK:
        for k in _FEEDBACK_COUNTERS:
            _FEEDBACK_COUNTERS[k] = 0


def get_feedback_counters() -> dict[str, int]:
    """返回 interactive_feedback 计数器快照（R47）；永远是拷贝，不是引用。

    给 ``server.server_info_resource`` 在 ``aiia://server/info`` 子块里
    渲染，运维侧通过 MCP `resources/read` 拉取即可看到累计值。
    """
    with _FEEDBACK_COUNTERS_LOCK:
        return _FEEDBACK_COUNTERS.copy()


_FAILURE_STREAK_LIMIT = 3
"""R857：连续失败到这个次数，``interactive_feedback`` 就不再回“请立即重调”。

前两次照旧回重调提示：一次失败不等于永久失败（Web UI 刚好在重启、一次请求超时），
让 AI 再调一次通常就好了。第三次起说明原因并让 AI 停下：端口被别的程序占着、
Web UI 起不来这类失败再试多少次都一样，而每次失败几乎是立刻返回的（真实 stdio
MCP 服务上实测 0.00 秒），重调提示等于让 AI 以模型的速度原地空转，永远没有人看到。"""

_FAILURE_REASON_MAX_CHARS = 400


class _Streak:
    """一件事连续发生了几次：发生一次 ``hit`` 加一，``clear`` 清零（R857、R1099）。

    ``_FAILURE_STREAK`` 数连续失败的调用：失败加一，拿到答复或者等待超时就清零。
    ``_UNANSWERED_STREAK`` 数连续没人回答的轮次：超时或倒计时代答加一，有人答了就清零。

    只是个进程内的计数，不拦截任何调用：下一次调用照样真去连 Web UI，所以用户
    把问题处理好之后，AI 再调一次就是好的，不会被上一轮的失败挡住。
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
"""R1099：连续几轮没人回答（等待超时、任务丢了，或者倒计时代答了），决定 AI 这一轮读到
``resubmit_prompt`` 还是 ``resubmit_followups`` 里的哪一句。有人回答了就清零。

数在 MCP 进程里，不数在 Web UI 进程里：一个 MCP 进程是一个 AI 会话，而一个 Web UI 进程可以同时
服务好几个会话。一个进程里同时开着几个对话时它们共用这个计数，是近似；进程重启后从头数。"""


def reset_failure_streak_for_testing() -> None:
    """**仅供测试**：把连续失败的次数清零，让用例互不影响（conftest 的 autouse 夹具调用）。"""
    _FAILURE_STREAK.clear()


def reset_unanswered_streak_for_testing() -> None:
    """**仅供测试**：把连续没人回答的轮数清零，让用例互不影响（conftest 的 autouse 夹具调用）。"""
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
        f"【interactive_feedback 暂时不可用】已连续 {streak} 次没能把问题交给 Web UI，"
        "再立刻重试不会有结果。\n"
        f"原因：{reason}\n"
        "请先不要再调用 interactive_feedback：把上面的原因告诉用户，"
        "等用户处理好之后再继续。\n"
        f"(interactive_feedback is unavailable: {streak} consecutive attempts "
        "failed. Do not call it again right away; tell the user the reason "
        "above and wait until it is fixed.)"
    )


def _failed_call_response(reason: str) -> list:
    """一次调用没能把问题交给 Web UI 时，回给 AI 的内容（R857）。

    连续失败不到 ``_FAILURE_STREAK_LIMIT`` 次：照旧回“请立即重调”；到了：写明
    最近一次的原因，让 AI 停下来告诉用户。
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
    """Best-effort 把 task lifecycle 关键节点回写到 MCP client 端日志。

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
"""Seconds between two progress notifications while a person is being waited for (R820).

The Cursor IDE gives a tool call an idle timeout (120 s by default) that every
``notifications/progress`` for the call restarts, for up to an hour in total; the TypeScript MCP
SDK's own default is 60 s. At 20 s a client with a 60 s idle timeout can lose one beat and still
hold on, and the cost is three tiny messages a minute. Cursor's command-line agent and
``agent acp`` use that 60 s as a fixed timeout that progress does not restart, so no beat helps
there.
"""


@contextlib.asynccontextmanager
async def _client_keepalive(ctx: FastMCPContext | None) -> AsyncIterator[None]:
    """R820: while the block runs, tell the client every 20 s that the call is still alive.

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
    """R830 · 给手机和桌面的"新请求"推送的标题，用用户选的语言写。

    ``web_ui.language`` 明确选了就用它；``auto`` 取操作系统的语言，说不出来是英文
    （见 ``i18n.resolve_lang``）。此前它是写死在代码里的中文，``language = "en"`` 的
    人在手机上看到的也是中文标题。
    """
    return i18n.get_locale_message(
        "notify.newRequestTitle", i18n.resolve_lang(web_ui_config.language)
    )


def _dispatch_new_task_notification(
    task_id: str, message: str, web_ui_config: server_config.WebUIConfig
) -> None:
    """R776 · 通知用户有新任务（system / sound / Bark）；在工作线程里调用，不会抛异常。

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
        # R1095：Bark 的 markdown 要完整的提示词。只在开着的时候才放进事件：事件会写进
        # in-flight 持久化文件，没人要的 4000 个字符不该在那里多留一份。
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
    """R1096 · 任务收场了（答了、超时、取消、退出）：撤回它的 Bark 推送。

    ``bark_retract`` 没开、这个任务没发过推送时什么也不发生。``timeout`` 为 ``None`` 时只是把活
    交给 Bark 渠道自己的守护线程，不会等 Bark 服务器，所以放在任何收场路径里都不会让它多等；
    给了秒数时在当前线程里做（退出路径）。从不抛异常。

    调用要放在收场路径的**最前面**：取消时每个 ``await`` 都会被再取消一次（见 ``_run_to_completion``），
    排在它后面的语句可能一条也跑不到；这个函数是同步的，不会被取消打断。
    """
    if not NOTIFICATION_AVAILABLE:
        return
    try:
        notification_manager.retract_task(task_id, timeout)
    except Exception as exc:
        logger.debug(f"撤回任务 {task_id} 的 Bark 推送失败（已忽略）: {exc}")


def _wait_for_bark_retractions(timeout: float) -> bool:
    """R1096 · 退出路径：等已经在后台跑的撤回做完，最多 ``timeout`` 秒；返回是否一个也没剩。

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
"""R825：轮询连续这么多次被拒绝连接（端口上没有任何进程在监听），就认定 Web UI 没了。

三次足以把一次瞬间的失败（重启间隙、系统睡眠唤醒后的第一个包）和进程真的退出了区分开；
再大就是在白白拖长用户的等待——这段时间里页面打不开，问题没处回答。轮询每 2 s 一次，
默认配置的 ``http_max_retries=3`` 让每次被拒绝的请求再多花约 1.5 s（httpx 连接重试的
退避），实测从 Web UI 退出到开始重启 8 到 9 s。"""

_WEB_UI_REVIVE_MAX: int = 3
"""R825：一次中断里最多重启 Web UI 几次。Web UI 回应过（任何 HTTP 状态）就重新计数。

重启失败的常见原因是端口被别的程序占了，再试也不会好；有上限，日志里最多三条错误，
调用照常等到后端超时然后拿到“请重新调用”的提示。"""


class _WebUILossWatch:
    """R825：数轮询“连续被拒绝连接”的次数，决定该不该把 Web UI 重新起起来。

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
    """R825：Web UI 进程没了，重新起它；失败只记日志，等待照旧。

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
"""R689（TODO#13）：backend 超时前允许探测"任务倒计时是否被用户延长"的
最大次数。

手动 extend 受 ``COUNTDOWN_EXTENDS_MAX``（默认 3）约束，所以靠手动延长
探测最多个位数。R883 起 typing auto-extend（``reason="typing"``）不占这
份配额：用户只要还在输入，页面在剩余 ≤15 s 时续 60 s，也就是约每 60 s 续一次，
任务就一直活着，这正是本探测要看到的 ``remaining_time>0``。连续输入时每次
探测落在剩余 14–75 s 之间，等待 ``remaining + BACKEND_BUFFER`` = 54–115 s，
50 次合计 45–96 分钟。输入延长自己另有上限（``COUNTDOWN_TYPING_EXTENDS_MAX``，
30 次 ≈ 30 分钟连续输入），比这里短，所以总是页面先收到拒绝、转而提交已输入的
内容，而不是 backend 先放弃任务；这个探测上限只防御 pathological 场景
（例如自定义 backend 无限返回 remaining_time>0），确保
``wait_for_task_completion`` 不会变成永不返回的僵尸协程。"""


_INFLIGHT_TASKS: dict[str, str] = {}
"""R905：本进程在 Web UI 里建出来、还没确认收场的任务：``task_id`` → 那个 Web UI 的基地址。

收场只有四种：答案交给了调用方；关闭请求得到 200 / 404（任务已不在队列里）；创建请求被
Web UI 以 4xx 拒绝，或者连不上（任务根本没建出来）。取消、异常、5xx 等其它出口都把任务
留在这里，进程退出时由 ``_close_inflight_tasks_sync`` 兜底关掉。"""

_SHUTDOWN_CLOSE_BUDGET_S: float = 1.5
"""R905：退出时关闭所有还在等的任务，总共最多花这么久。

IDE 先关 stdin 等进程退出，不退出再发 SIGTERM、再过一阵 SIGKILL，宽限期只有几秒；
关任务是尽力而为，拖不起退出。"""

_SHUTDOWN_CLOSE_REQUEST_TIMEOUT_S: float = 1.0
"""R905：退出时每个关闭请求的超时；Web UI 在本机，正常几毫秒。"""

_SHUTDOWN_RETRACT_BUDGET_S: float = 1.5
"""R1096：退出时撤回 Bark 推送，总共最多等这么久（只有开了 ``bark_retract`` 才会用到）。

Bark 服务器在公网上，比本机的 Web UI 慢得多，也可能根本连不上；退出等不起。"""

_SHUTDOWN_RETRACT_REQUEST_TIMEOUT_S: float = 1.0
"""R1096：退出时每个撤回请求的超时。"""


_exit_safety_net_installed: bool = False
"""R905：``_install_exit_safety_net`` 已经把 atexit 回调挂上了（只挂一次）。"""

_sigterm_closer_installed: bool = False
"""R905：``_install_sigterm_closer`` 已经装上了 ``_close_tasks_then_die``。"""


def _track_task(task_id: str, base_url: str) -> None:
    """R905：登记一个即将在 Web UI 里创建的任务，并确保进程退出时有人来收拾它。"""
    _install_exit_safety_net()
    _INFLIGHT_TASKS[task_id] = base_url


def _untrack_task(task_id: str) -> None:
    """R905：任务已经收场（见 ``_INFLIGHT_TASKS``），退出时不用再管它。"""
    _INFLIGHT_TASKS.pop(task_id, None)


def _install_exit_safety_net() -> None:
    """R905：让每一种「还有机会运行代码」的退出，都先把还在等的任务关掉（幂等）。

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
    """
    global _exit_safety_net_installed
    service_manager.register_pre_shutdown_hook(_close_inflight_tasks_sync)
    if not _exit_safety_net_installed:
        atexit.register(_close_inflight_tasks_sync)
        _exit_safety_net_installed = True
    _install_sigterm_closer()


def _close_tasks_then_die(signum: int, frame: Any) -> None:
    """R905：SIGTERM 的处理——先把还在等的任务关掉，再让进程照原样被这个信号结束。

    没有人处理 SIGTERM 时，信号一到进程就地结束，atexit 一个也不跑。``ServiceManager`` 自己的
    处理在真实服务里从来没装上：它是在 ``asyncio.to_thread`` 的工作线程里第一次被创建的，
    ``signal.signal`` 只能在主线程调用，会抛 ValueError，被当成「非主线程，跳过」。

    关完任务后把处置恢复成默认，再给自己补发同一个信号：进程仍然以「被 SIGTERM 终止」退出
    （退出码 -15 不变），也不像 ``raise KeyboardInterrupt`` 那样要等解释器退出时阻塞在 stdin
    上的线程。Web UI 子进程的去留不归这里管，和从前一样不动它。
    """
    del frame
    try:
        _close_inflight_tasks_sync()
    finally:
        signal.signal(signum, signal.SIG_DFL)
        os.kill(os.getpid(), signum)


def _install_sigterm_closer() -> None:
    """R905：SIGTERM 还是默认处置时，装上 ``_close_tasks_then_die``（幂等）。

    已经有处理的（``ServiceManager`` 的，宿主进程的）或被忽略的（SIG_IGN）都不去覆盖：前者会
    走到 ``cleanup_all`` 的退出前回调，后者是启动者的明确要求。非主线程装不了信号处理
    （ValueError），静默跳过，下一次登记任务时再试。
    """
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
    """**仅供测试**：清空退出时要关闭的任务清单，并撤掉为它装的退出路径（conftest 的 autouse 夹具调用）。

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
    """R1096 · 退出前撤回 Bark 推送，总共最多等 ``_SHUTDOWN_RETRACT_BUDGET_S`` 秒。

    两类要处理：``task_ids`` 里的任务还在等（没有人撤过它们的推送），在这里发删除；任务早已
    收场的，撤回线程在后台跑着，这里等它们做完。守护线程不会拖住进程，但进程退出时也不会等它们：
    不等，删除可能还没发出去进程就没了。

    请求可能比预算久（连接重试、对端不答复）：发删除的活放进守护线程，等它一个预算的时间，到点
    就不等了，进程照常退出，线程随进程结束。撤不撤成都不能拖住退出。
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
    """R905 · 进程退出前，把本进程还在等的任务从 Web UI 里关掉（同步，尽力而为）。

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
    """
    pending = list(_INFLIGHT_TASKS.items())
    if not pending:
        # R1096：任务都收场了，但它们的 Bark 撤回可能还在后台跑，进程不能抢在删除发出去之前退出。
        _retract_pushes_at_exit([])
        return

    import httpx

    deadline = time.monotonic() + _SHUTDOWN_CLOSE_BUDGET_S
    closed = 0
    try:
        with httpx.Client(
            transport=httpx.HTTPTransport(verify=False), trust_env=False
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

    # R1096：任务关掉之后，它的 Bark 推送留在手机上也没有意义；关任务失败的同样要撤。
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
    """R13·B1 · timeout / cancel 路径的 ghost-task 兜底清理。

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
    """
    base_url = server_config.get_target_base_url(host, port)
    close_url = f"{base_url}/api/tasks/{quote(task_id, safe='')}/close"
    try:
        if client is None:
            cfg = service_manager.get_web_ui_config()[0]
            client = service_manager.get_async_client(cfg)

        resp = await client.post(close_url, timeout=2)
        if resp.status_code == 200:
            logger.info(f"timeout/cancel 路径已清理 ghost task: {task_id}")
        else:
            level = logger.debug if resp.status_code == 404 else logger.warning
            level(f"清理 ghost task {task_id} 收到非 200: HTTP {resp.status_code}")
        if resp.status_code in (200, 404):
            _untrack_task(task_id)
    except asyncio.CancelledError:
        raise
    except Exception as e:
        logger.debug(f"清理 ghost task {task_id} 失败（已忽略，best-effort）: {e}")


_DETACHED_CLEANUPS: set[asyncio.Future[None]] = set()


def _retire_detached_cleanup(future: asyncio.Future[None]) -> None:
    _DETACHED_CLEANUPS.discard(future)
    if not future.cancelled() and (error := future.exception()) is not None:
        logger.warning(f"孤儿任务清理出错: {error!r}", exc_info=error)


async def _run_to_completion(work: Coroutine[Any, Any, None]) -> None:
    """R775 · 在独立 task 里跑 ``work``，调用方被取消也不会把它截断。

    MCP runner 用 anyio cancel scope 结束一个请求：scope 退出前，handler 的
    每个 ``await`` 都会被再取消一次，``finally`` 里的清理连第一个网络请求都发
    不出去。独立 task 不在该 scope 内，``shield`` 再挡住调用方自己的取消；
    调用方没被取消时照常等它跑完，异常也照常抛给调用方。
    """
    task = asyncio.ensure_future(work)
    _DETACHED_CLEANUPS.add(task)
    task.add_done_callback(_retire_detached_cleanup)
    await asyncio.shield(task)


async def wait_for_task_completion(task_id: str, timeout: int = 260) -> dict[str, Any]:
    """SSE 事件驱动 + HTTP 轮询保底等待任务完成。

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
    # R939: set once the wait is over. A cancellation can get lost in the HTTP client: when it
    # meets the request's own timeout, httpx (through anyio) raises ReadTimeout instead, which the
    # loops below take for a failed request. They stop on this event as well, so the clean-up that
    # waits for them cannot hang.
    stopping = asyncio.Event()

    sse_connected = asyncio.Event()
    sse_ended = asyncio.Event()
    result_box: list[Any] = [None]
    watch = _WebUILossWatch()

    async def _fetch_result() -> dict[str, Any] | None:
        """获取已完成任务的结果，404 返回重调提示。

        R685：client 在每次调用时通过 ``_pooled_client()`` 即时获取——
        配置热更新关闭旧 client 后，下一次 fetch 自动拿到重建的新 client，
        不会陷入 "closed client 永远抛错" 的死区。

        R825：Web UI 回应了任何 HTTP 状态就 ``watch.answered()``，连接被拒绝才
        ``watch.refusal()``——哪些情况算“没了”见 ``_WebUILossWatch``。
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
                        # R845：结果里只要有一个孤立代理项，序列化工具返回值时 stdio
                        # 写出任务就会失败、整个 MCP 进程退出。Web UI 入口已经清洗过，这里是
                        # 进程边界上的最后一道：对端是什么版本、发来什么，回复都必须能编码。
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
        """SSE 实时通道：收到 task_changed(completed) 即通知完成。

        R22.1: stream 进入主循环前 set ``sse_connected`` 让 ``_poll_fallback``
        切到 30s safety net 节奏；任何退出路径（正常完成、cancel、异常）
        都在 finally 里 clear 该 flag，确保 poll 在下一周期回到 2s 紧密兜底。

        R23.1: 复用 ``service_manager.get_async_client(cfg)`` 维护的进程级
        ``httpx.AsyncClient`` 连接池，而不是每次任务都新建一个独立 client。
        why：
        - **TCP/TLS 握手复用**：同一个 web_ui 进程的 polling 路径
          （``_fetch_result``）已经通过 connection pool 复用 keep-alive
          连接；让 SSE stream 也走这个池子，意味着 SSE 不再独占一对
          new socket，连续多次 ``interactive_feedback`` 调用之间能复用
          底层 TCP 连接（loopback 上单次握手 ~50-200 µs，但 client
          构造本身的 ``AsyncHTTPTransport`` + retry 策略初始化 + asyncio
          lock 获取大概 1-3 ms / 次，省掉这部分是主要收益）。
        - **资源生命周期统一**：过去每次 ``interactive_feedback`` 都
          ``__aenter__/__aexit__`` 一个 ``httpx.AsyncClient``，意味着每次
          MCP 调用都做一次完整的 transport 初始化+销毁；现在交给进程级
          singleton 管理，进程退出时 ``service_manager._close_async_client_best_effort``
          统一回收。

        必须显式覆盖 ``timeout``：``service_manager.get_async_client`` 的
        默认 ``httpx.Timeout(config.timeout, connect=5.0)`` 把 read timeout
        设成 ``config.timeout``（短请求合适），但 SSE stream 是 long-lived
        ——服务端在没有事件时一直 hold 住连接不发数据，正常行为。所以
        ``stream(...)`` 调用时必须传 ``httpx.Timeout(None, connect=5.0)``
        把 read timeout 解除，否则 SSE 在第一个空闲窗口就会被 httpx 当成
        超时砍掉。这个 per-call timeout 覆盖只影响本次 stream 请求，不会
        污染池里其他 short request 的 timeout 行为。

        R25.2: 函数体首行 ``import httpx`` 把 httpx 引入函数局部命名空间——
        SSE 监听只在 ``interactive_feedback`` 工具调用时触发，到达此处
        ``service_manager.get_async_client(cfg)`` 必然已经把 httpx 加载到
        ``sys.modules``，本地 import 走 cache 没有额外开销，但能让 ty 与运行时
        都正确解析 ``httpx.Timeout``。

        R685: client 在进入 stream 前即时通过 ``service_manager.get_async_client``
        获取（而不是复用函数开头捕获的引用）——配置热更新会关闭旧 client，
        即时获取保证拿到的是可用（或重建后）的 pooled client。

        R887: 收到完成事件后先跳出 ``async with``，等 stream 完整关闭，再取结果、
        ``completion.set()``。以前是在 stream 里面 ``completion.set(); return``：主
        流程被唤醒后立刻在 ``finally`` 里 ``sse_task.cancel()``，取消正好落在
        ``response.aclose()`` 中途。httpx/httpcore 的关闭挡不住 asyncio 自己的取消
        （上游 encode/httpx#3782，至今没有修复），这条 SSE 连接就留在池里不关了：
        每完成一次调用，MCP 多一个 FD，Web UI 多一个线程、一个 FD 和一个订阅者，
        空闲也不回收。这样改了之后唤醒主流程的 ``completion.set()`` 是本任务最后
        一件事，没有可以被取消打断的关闭了。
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
        """HTTP 轮询保底：SSE 已连接时 30s safety net，否则 2s 紧密兜底。

        R22.1 之前固定 2s 间隔，与 SSE 主路径并行造成每任务 ~119 次
        冗余 fetch；现在每个 wait 周期开始前读 ``sse_connected.is_set()``
        决定 interval：SSE 健康 → 30s safety net；SSE 未起 / 已断 → 2s。

        R766: interval 在睡眠开始前就定下了，SSE 在 30s 睡眠中途断开时，轮询要
        睡满才回来；已完成的任务只在 Web UI 里保留约 10s，这段盲区里提交的反馈
        就拿不到了。``_sse_listener`` 退出时 set ``sse_ended`` 叫醒睡眠，轮询立刻
        补一次 fetch 并回到 2s 节奏。

        R825: 连续被拒绝连接到了 ``_WebUILossWatch`` 认定 Web UI 没了的次数，就重启
        它（``_revive_web_ui``）；重启失败不影响等待，下一个轮询周期照常继续。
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
        """R689（TODO#13）：backend 等待超时前，探测任务是否仍有剩余倒计时。

        场景：用户在 Web UI / 插件里点了 +60s（extend endpoint）或正在
        输入触发了 typing auto-extend —— 这些操作只增加 task 的
        ``auto_resubmit_timeout``，而本函数的 ``backend_timeout`` 是任务
        创建时一次性算好的（frontend_countdown + BACKEND_BUFFER）。修复
        前 backend 会在旧 deadline 到期直接超时 → ghost-close 把仍在
        倒计时的任务删掉 → 用户随后提交必然 404，输入内容永久丢失。

        返回值：
        - ``float``（> 0）：任务仍存活且有剩余倒计时，backend 应继续等
          这么多秒（含 BACKEND_BUFFER 余量）；任务已 completed 但完成事
          件尚未送达时返回一个短窗口让 SSE / poll 取回结果。
        - ``None``：任务不存在 / 已无剩余倒计时 / 探测失败 → 按原超时
          语义处理。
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
                        f"close 前第 {retry_idx + 1}/{len(_FETCH_RETRY_BACKOFF_S)} "
                        f"次 fetch（退避 {backoff_s:.2f}s）拿到 result，"
                        f"跳过 ghost-task close: {task_id}"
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
                    # R935：没人在等待时间内回答是常态（人走开了），AI 收到 resubmit_prompt 后再问，
                    # 不是故障，不记 ERROR。
                    logger.info(
                        f"任务在等待时间内没有得到回答，返回重新调用的提示: {task_id}, "
                        f"等待 {elapsed:.1f}s"
                    )
                    break
                remaining_wait = extension
                logger.info(
                    f"任务 {task_id} 倒计时被用户延长，backend 继续等待 "
                    f"{extension:.0f}s（R689）"
                )
    finally:
        # R1096：等待结束了，不论是答了、超时还是被取消，任务对这次调用来说都收场了。排在最前面：
        # 下面的每个 await 在取消时都可能再被取消一次，这一句是同步的，不会被打断。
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
        _untrack_task(task_id)  # R905：答案已经交给调用方，不需要退出时的兜底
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
    """废弃：旧版 Python API，推荐使用 interactive_feedback() MCP 工具。

    R25.2: 函数体首行 ``import httpx`` 让下面 ``except httpx.HTTPError`` 在运行时
    可以解析符号；同时本函数会调用 ``service_manager.update_web_content`` 等
    使用 httpx 的接口，``sys.modules['httpx']`` 命中 cache 后零成本。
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
                            "Bark 通知 base_url 为空（host 为 loopback 或未配置 external_base_url）"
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
            f"后端等待时间: {backend_timeout}秒 (前端倒计时: {auto_resubmit_timeout}秒, 传入timeout: {timeout}秒)"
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
            "`![chart](/abs/path/chart.png)` or a path relative to the workspace: "
            "png/jpg/gif/webp/bmp/avif files inside the workspace or the temp "
            "directory are displayed (max 8 per message, 8 MB each, 16 MB in all); any other "
            "local path is replaced by a short note and never read. "
            "Recommended length: 1-2000 characters; soft cap 1,000,000 characters "
            "(~1 MB UTF-8); inputs longer than the cap are truncated with a "
            "trailing ellipsis marker. "
            "Best practices: (1) state the question clearly in the first line; "
            "(2) include the recommended/default answer when proposing options; "
            '(3) escape special characters properly in JSON (use \\" for quotes, \\n for newlines). '
            "If omitted, the server falls back to `summary` or `prompt` for cross-tool compatibility."
        ),
    ),
    predefined_options: list | None = Field(
        default=None,
        description=(
            "Optional list of predefined choices the user can pick from "
            "(rendered as multi-select checkboxes alongside a free-text reply). "
            "Two canonical input shapes (the older parallel-array shape "
            "`predefined_options_defaults` has been removed; use the "
            "dict form below to mark recommended options): "
            "(a) **RECOMMENDED** list[dict] of shape "
            '{"label": str, "default": bool} — mark the recommended option '
            "with `default: true` so the UI shows a pre-checked checkbox; "
            "when the countdown expires, a recommendation the user left "
            "unchanged is not returned as their choice "
            "(field aliases accepted: "
            '"label"/"text"/"value", "default"/"selected"/"checked"); '
            "(b) list[str] — simple labels, all initially unchecked "
            "(use this when no recommendation is needed). "
            "Non-string and non-{label,...} items are silently dropped. "
            "Each option max length: 10000 characters (longer items truncated). "
            "Tips: "
            "(1) keep options short, action-oriented and mutually distinguishable; "
            "(2) PREFER the dict form for ANY recommended option — "
            '`{"label": "Apply", "default": true}`. The UI renders real '
            "pre-checked checkboxes, so do NOT use text-prefix hacks "
            "(adding marker words to the label) for marking recommendations; "
            "(3) the user may also ignore options and reply with free text. "
            "If omitted, the server falls back to `options` for "
            "cross-tool compatibility."
        ),
    ),
    summary: str | None = Field(
        default=None,
        description=(
            "Compatibility alias for `message` (used by noopstudios/Minidoracat "
            "interactive-feedback-mcp variants). Ignored when `message` is provided."
        ),
    ),
    prompt: str | None = Field(
        default=None,
        description="Compatibility alias for `message`. Ignored when `message` is provided.",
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
            "ignores it (project context is taken from the running Web UI / config)."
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
    # mining-cycle-3 §2.1: borrowed from the ``ask_user`` schema of gemini-cli.  The credit is a
    # comment, not part of the description: that text goes to the model on every request (R873).
    feedback_placeholder: str | None = Field(
        default=None,
        description=(
            "Optional textarea placeholder hint shown to the user when waiting "
            "for free-text feedback. Per-task override of the global "
            "``page.feedbackPlaceholder`` i18n string. "
            "Examples: 'Paste the error stack trace', 'Describe the visual glitch', "
            "'Reply 'ok' to approve or 'no' + reason to reject'. "
            "Length: clamped to 200 characters server-side (single-line "
            "placeholders only; longer text is silently truncated and the tool "
            "result does not report it). "
            "If omitted or empty, the UI uses its default i18n placeholder."
        ),
    ),
    # mining-cycle-3 §2.1: borrowed from ``ask_user.header`` of gemini-cli (credit kept here, not
    # in the description the model reads; R873).
    header_label: str | None = Field(
        default=None,
        description=(
            "Optional short name for the task's tab (e.g. 'Auth', 'DB', "
            "'Layout', 'CSS', 'i18n'), shown instead of the task ID on the web "
            "page and in the VS Code panel; the full ID stays in the tab's "
            "tooltip. Length: clamped to 16 characters server-side; "
            "single-word recommendation, no spaces if avoidable. Especially "
            "useful in multi-task mode where the user juggles 3+ concurrent "
            "feedback requests — the tab names let them tell the tasks apart "
            "at a glance. If omitted or empty, the tab shows the task ID."
        ),
    ),
    loop_id: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional stable identifier shared by every "
            "feedback round that belongs to the same goal / outer loop "
            "(agent-chosen, e.g. 'auth-refactor-2026-07'). Rounds that carry "
            "the same loop_id are grouped in the server's loop ledger "
            "(GET /api/loops), which records 'which rounds did this objective "
            "go through, and what was decided each time'. The page itself does "
            "not display it. Length: clamped to 64 characters server-side. "
            "Omit for standalone one-shot questions (default behavior "
            "unchanged)."
        ),
    ),
    loop_objective: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional one-sentence description of the "
            "loop's goal (e.g. 'Migrate auth/session.py to PyJWT 2.x with "
            "green integration tests'). Pass it on the first round of a "
            "loop_id; later rounds may omit it. Stored with the task and "
            "the loop ledger, not displayed on the page. Length: clamped to "
            "500 characters server-side."
        ),
    ),
    loop_phase: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional free-form phase tag for this round, "
            "e.g. 'investigate' / 'implement' / 'verify' / 'review'. Stored "
            "with the task and the loop ledger, not displayed on the page. "
            "Length: clamped to 32 characters server-side."
        ),
    ),
    success_criteria: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional verifiable completion criteria the "
            "human should judge the evidence against (e.g. 'pytest all "
            "green + no new ruff warnings + docs regenerated'). Stored with "
            "the task and the loop ledger but not displayed on the page, so "
            "put anything the human must read in `message`. Length: clamped "
            "to 500 characters server-side."
        ),
    ),
    iteration_label: str | None = Field(
        default=None,
        description=(
            "Loop engineering: optional round label such as 'iter-3' or "
            "'attempt-2'. Shown as a small badge on the task's tab so "
            "multiple rounds of the same loop are distinguishable at a "
            "glance. Length: clamped to 32 characters server-side."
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
        description="Accepted for compatibility; UI language follows the user's saved settings.",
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
            "Compatibility alias for `timeout` (used by some MCP clients that "
            "explicitly suffix the unit). Both fields are accepted for "
            "compatibility — this server ignores them and uses its own "
            "configured backend timeout / auto-resubmit countdown. "
            "When both are provided, this server logs a debug line and discards "
            "both, since neither overrides server config."
        ),
    ),
    task_id: str | None = Field(
        default=None,
        description=(
            "Accepted for compatibility (some agents pre-generate a trace ID "
            "and pass it through); this server always auto-generates an "
            "internal task ID and ignores the externally supplied value. "
            "Useful when the same `mcp.json` config also points at MCP "
            "variants that *do* honour an externally supplied task ID."
        ),
    ),
    *,
    ctx: FastMCPContext | None = None,
) -> list:
    """Ask the human user for interactive feedback through the Web UI.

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
    """
    # 这个 docstring 只写给模型看：FastMCP 把它原样作为工具描述，客户端每次请求都把它放进
    # 模型的上下文（R873）。给维护者看的说明写在这里，不要写进 docstring。
    #
    # 这个函数不是 MCP 的注册点：``server.py`` 用 ``mcp.tool()`` 包装它之后才对客户端可见。
    #
    # R25.2: 函数体首行 ``import httpx`` 让下面 ``except httpx.HTTPError`` 在运行时
    # 解析符号——本工具被 MCP 客户端首次调用时一次性付 ~55 ms 加载费，而 MCP server
    # cold-start 路径完全不会进入此函数（``server.py`` 顶层 import 时只是定义而已）。
    #
    # R44 FastMCP 最佳实践：``ctx`` 关键字参数（FastMCP 自动注入）让本函数可以走
    # ``await _emit_ctx_info(ctx, ...)`` 把 task lifecycle 事件回送给 client
    # （Cursor / Claude Desktop / ChatGPT Desktop）。client 收到后会在 chat
    # sidebar 渲染一行进度日志，让人类用户能"看到工具确实在工作、正在等真人
    # 回复"，而不是猜"agent 是不是 hung 住了"。``ctx`` 永远 keyword-only 且
    # 默认 None，所以本工具被通过别的入口（pytest 直接调）调用时不会因为缺
    # ctx 而崩；具体安全语义见 ``_emit_ctx_info`` 的 docstring。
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
            # R1044：schema 写的是 "MUST be a non-empty string"，空串和纯空白也是参数错误
            # （和 None、数字一样，BM-1）。放过去的话它会建任务号、必要时拉起 Web UI，再被
            # ``POST /api/tasks`` 以 HTTP 400 拒绝，AI 只收到“请立即重调”，原样重试两次后
            # 才由 R857 说明原因。``validate_input("")`` 本身仍返回 ``""``，别的调用方依赖它。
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
                # R857：交给 AI 的原因只引用 Web UI 自己的 JSON 错误字段，别的程序
                # 回的纯文本响应体不原样转给模型。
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
                if response.status_code < 500:
                    # R905：4xx 是 Web UI 看过后拒绝的，没有建出任务；5xx 可能发生在队列
                    # 已经收下任务之后，留在退出清单里（和 R847 对读超时的判断一致）。
                    _untrack_task(task_id)
                return _failed_call_response(reason + "）")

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

            # R847：没有得到答复的请求不等于 Web UI 没收到它。读超时、连接在答复途中断开
            # 时请求已经送达、队列已经收下任务；这里直接让 agent 重调，第一个任务就成了
            # 没有人在等的幽灵任务，排在前面被用户看到，用户的回答它收不到。与 R13 /
            # R775 同一个修法：关掉这次调用可能建出来的任务（本来就没有时是 404，吞掉）。
            await _run_to_completion(
                _close_orphan_task_best_effort(
                    task_id, target_host, config.port, client=client
                )
            )
            if isinstance(e, httpx.ConnectError):
                _untrack_task(task_id)  # R905：请求没发出去，没有任务可关
            return _failed_call_response(f"连不上 Web UI（{_describe_failure(e)}）")
        except asyncio.CancelledError:
            # R1096：推送可能还在通知线程里发（线程取消不了）：先登记"要撤回"，再去关任务。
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
            # R857：任务已经送到 Web UI、在那里等过了——等不到人是设计内的长等待循环
            # （人不在座位上），不是“Web UI 用不了”，所以不计入连续失败。
            _FAILURE_STREAK.clear()
            # R1099：它是连续没人回答的一轮；``result["text"]`` 是第 1 轮的那句，后面几轮可以换。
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
            # R1099：这个答案是页面或面板的倒计时代答的（里面只有重调提示语），不是人答的：
            # 连续第几轮没人回答，决定 AI 读到哪一句。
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

        # R1099：任务的这两个值决定追加哪一个后缀（``prompt_suffix_presets``）。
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
    """反馈服务上下文管理器 - 自动管理服务启动和清理"""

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
                f"反馈服务上下文已初始化，自动重调超时: {self.auto_resubmit_timeout}秒"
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
