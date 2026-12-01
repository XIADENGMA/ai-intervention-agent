"""Web 服务编排层：进程生命周期、HTTP 客户端、Web UI 启动与健康检查。

``httpx`` 只在 ``get_async_client``、``get_sync_client``、``health_check_service``、
``update_web_content`` 等函数体内导入，不在模块顶层。MCP 主进程在首个工具调用前通常
不需要 HTTP；冷启动可省掉 httpx 及依赖的一次加载（macOS M1 / Python 3.11 上约 55 ms）。
类型注解用 ``from __future__ import annotations``；静态检查用 ``if TYPE_CHECKING: import httpx``。
见 ``tests/test_lazy_httpx_r25_2.py``。
"""

from __future__ import annotations

import asyncio
import atexit
import contextlib
import functools
import os
import re
import signal
import socket
import subprocess
import sys
import threading
import time
from collections.abc import Callable, Generator
from pathlib import Path
from typing import TYPE_CHECKING, Any, cast

if TYPE_CHECKING:
    import httpx

from ai_intervention_agent.config_manager import get_config
from ai_intervention_agent.config_utils import get_compat_config
from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.exceptions import (
    ServiceConnectionError,
    ServiceTimeoutError,
    ServiceUnavailableError,
    ValidationError,
)
from ai_intervention_agent.server_config import (
    WebUIConfig,
    format_url_host,
    get_target_base_url,
    get_target_host,
    validate_input,
)
from ai_intervention_agent.web_ui_lease_keeper import LeaseKeeper

logger = EnhancedLogger(__name__)


NOTIFICATION_AVAILABLE: bool = False
_notification_initialized: bool = False
_notification_manager_singleton: Any = None
_initialize_notification_system_fn: Any = None


def _ensure_notification_system_loaded() -> tuple[Any, Any]:
    """首次调用时加载 ``notification_manager`` + ``notification_providers``，幂等。

    Returns:
        ``(notification_manager_singleton, initialize_notification_system_fn)``，
        加载失败时，没被 patch 的那一项是 ``None``。

    任一模块级属性已有非 ``None`` 值时不再覆盖，测试里只 patch 属性、不改初始化标记时，
    懒加载不会冲掉 mock。``_notification_initialized`` 仍作快速路径，但不是 mock 的唯一保障。
    """
    global NOTIFICATION_AVAILABLE, _notification_initialized
    global _notification_manager_singleton, _initialize_notification_system_fn

    if (
        _notification_initialized
        and _notification_manager_singleton is not None
        and _initialize_notification_system_fn is not None
    ):
        NOTIFICATION_AVAILABLE = True
        return _notification_manager_singleton, _initialize_notification_system_fn

    try:
        from ai_intervention_agent.notification_manager import (
            notification_manager as _nm_singleton,
        )
        from ai_intervention_agent.notification_providers import (
            initialize_notification_system as _init_fn,
        )

        if _notification_manager_singleton is None:
            _notification_manager_singleton = _nm_singleton
        if _initialize_notification_system_fn is None:
            _initialize_notification_system_fn = _init_fn
        NOTIFICATION_AVAILABLE = True
    except ImportError:
        if _notification_manager_singleton is None:
            _notification_manager_singleton = None
        if _initialize_notification_system_fn is None:
            _initialize_notification_system_fn = None
        NOTIFICATION_AVAILABLE = False

    _notification_initialized = True
    return _notification_manager_singleton, _initialize_notification_system_fn


_async_client: httpx.AsyncClient | None = None
_async_client_loop: asyncio.AbstractEventLoop | None = None
_sync_client: httpx.Client | None = None
_http_client_lock = threading.Lock()

_config_cache: dict[str, Any] = {"config": None, "timestamp": 0.0, "ttl": 10.0}
_config_cache_lock = threading.Lock()


_config_cache_generation: int = 0

_config_callbacks_registered: bool = False
_config_callbacks_lock = threading.Lock()

_web_service_start_lock = threading.Lock()


_ENV_WEB_UI_HOST = "AI_INTERVENTION_AGENT_WEB_UI_HOST"
_ENV_WEB_UI_PORT = "AI_INTERVENTION_AGENT_WEB_UI_PORT"
_ENV_WEB_UI_LANGUAGE = "AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE"


def _coerce_env_str(env_name: str) -> str | None:
    """从环境变量读取非空字符串。未设置或仅空白时返回 None。"""
    raw = os.environ.get(env_name)
    if raw is None:
        return None
    stripped = raw.strip()
    return stripped or None


def _coerce_env_int(env_name: str, lo: int, hi: int) -> int | None:
    """从环境变量读取 int（带边界校验）。

    返回 None 的三种情形：env 未设置 / 解析失败 / 越界。后两种会记
    ``logger.warning`` 让运维能在日志反查，调用方按 None 走 fallback 路径。
    """
    raw = _coerce_env_str(env_name)
    if raw is None:
        return None
    try:
        value = int(raw)
    except ValueError:
        logger.warning(
            f"环境变量 {env_name}={raw!r} 不是合法整数，已忽略（改用 config.toml 的值）"
        )
        return None
    if not (lo <= value <= hi):
        logger.warning(f"环境变量 {env_name}={value} 超出合法范围 [{lo}, {hi}]，已忽略")
        return None
    return value


def _close_async_client_best_effort(
    client: httpx.AsyncClient | None,
    owner_loop: asyncio.AbstractEventLoop | None = None,
) -> None:
    """尽力关闭异步 HTTP 客户端的连接池。

    ``client`` 为 ``None`` 时直接返回，避免为关连接去加载 httpx。

    异步客户端属于创建它的事件循环（``owner_loop``）。配置热重载可能在别的线程里关连接；
    若用 ``asyncio.run`` 在错误循环上 ``aclose()``，SSE 读可能长时间不知道连接已断。
    ``owner_loop`` 仍在跑时，用 ``run_coroutine_threadsafe`` 在该循环上关闭。
    """
    if client is None or client.is_closed:
        return
    try:
        running = asyncio.get_running_loop()
    except RuntimeError:
        running = None
    if owner_loop is not None and owner_loop is not running and owner_loop.is_running():
        closing = client.aclose()
        try:
            asyncio.run_coroutine_threadsafe(closing, owner_loop)
            return
        except RuntimeError:
            closing.close()
    if running is not None:
        running.create_task(client.aclose())
        return
    try:
        asyncio.run(client.aclose())
    except Exception:
        logger.debug("无法关闭异步 HTTP 客户端（无可用事件循环），将由 GC 回收")


def _invalidate_runtime_caches_on_config_change() -> None:
    """配置变更回调：清空配置缓存 + 关闭 httpx 客户端以便下次重建。

    配置热重载后要清空 TTL 缓存并重建 httpx 客户端。任一步失败只记 DEBUG，不让异常冒回
    ``ConfigManager``：缓存段失败时 ``get_config()`` 可能仍返回旧值；客户端段失败时新请求
    可能仍走旧连接池。
    """
    global _async_client, _async_client_loop, _sync_client, _config_cache_generation
    try:
        with _config_cache_lock:
            _config_cache["config"] = None
            _config_cache["timestamp"] = 0
            _config_cache_generation += 1
    except Exception as e:
        logger.debug(
            "_invalidate_runtime_caches_on_config_change "
            f"_config_cache_lock 段失败 (配置热更新可能不生效): "
            f"{type(e).__name__}: {e}",
            exc_info=True,
        )

    try:
        with _http_client_lock:
            if _sync_client is not None and not _sync_client.is_closed:
                _sync_client.close()
            _sync_client = None
            old_async = _async_client
            old_async_loop = _async_client_loop
            _async_client = None
            _async_client_loop = None
        _close_async_client_best_effort(old_async, old_async_loop)
    except Exception as e:
        logger.debug(
            "_invalidate_runtime_caches_on_config_change "
            f"_http_client_lock 段失败 (新请求可能仍走老 client，连接池泄漏): "
            f"{type(e).__name__}: {e}",
            exc_info=True,
        )


def reset_config_cache_for_testing() -> None:
    """仅供测试：清空 ``_config_cache`` 并增加 generation，使下次 ``get_web_ui_config()`` 不用缓存。

    与 ``_invalidate_runtime_caches_on_config_change()`` 不同：不关 HTTP 客户端，免得测试夹具变复杂。
    """
    global _config_cache_generation
    with _config_cache_lock:
        _config_cache["config"] = None
        _config_cache["timestamp"] = 0.0
        _config_cache_generation += 1


def _ensure_config_change_callbacks_registered() -> None:
    """确保只注册一次配置变更回调"""
    global _config_callbacks_registered
    if _config_callbacks_registered:
        return
    with _config_callbacks_lock:
        if _config_callbacks_registered:
            return
        try:
            cfg = get_config()
            cfg.register_config_change_callback(
                _invalidate_runtime_caches_on_config_change
            )
            _config_callbacks_registered = True
        except Exception as e:
            logger.debug(f"注册配置变更回调失败（下次调用时重试）: {e}")


def get_async_client(config: WebUIConfig) -> httpx.AsyncClient:
    """获取（或创建）模块级异步 HTTP 客户端，支持连接池复用和自动重试。

    只访问 Web UI（默认在本机；``network_security.bind_interface`` 设成具体地址时就是那个
    地址），所以 ``trust_env=False``：不读 ``HTTP_PROXY`` 之类的环境代理（httpx 不会自动绕过
    localhost）。传了 ``transport`` 时 httpx 本来就不读，写明是为了不依赖这条实现细节。

    请求钩子 ``add_token_to_request_async``：Web UI 不在回环地址时，每个请求带上
    ``network_security.api_token``（Web UI 监听本机以外的地址时它要求这个令牌）；
    回环地址不带，见 ``web_ui_auth``。

    首次调用时在函数体内 ``import httpx``。

    ``verify=False``：只请求 ``server_config.get_target_base_url`` 给出的
    ``http://`` 地址，用不到 TLS。httpx 默认会为每个传输建一个装载
    CA 证书包的 SSL 上下文（实测两个客户端合计约 3.2 MiB，异步客户端首次约 12 ms）；这样
    改了之后约 1.5 MiB、8 ms。以后要是让它去请求 ``https://`` 地址，要先去掉这里的
    ``verify=False``。
    """
    import httpx

    from ai_intervention_agent.web_ui_auth import add_token_to_request_async

    global _async_client, _async_client_loop
    client = _async_client
    if client is None or client.is_closed:
        with _http_client_lock:
            client = _async_client
            if client is None or client.is_closed:
                transport = httpx.AsyncHTTPTransport(
                    retries=config.max_retries, verify=False
                )
                client = httpx.AsyncClient(
                    transport=transport,
                    timeout=httpx.Timeout(config.timeout, connect=5.0),
                    trust_env=False,
                    event_hooks={"request": [add_token_to_request_async]},
                )
                try:
                    _async_client_loop = asyncio.get_running_loop()
                except RuntimeError:
                    _async_client_loop = None
                _async_client = client
    return client


def get_sync_client(config: WebUIConfig) -> httpx.Client:
    """获取（或创建）模块级同步 HTTP 客户端。

    与 ``get_async_client`` 一样在函数体内导入 httpx，只访问 Web UI 的 ``http://`` 地址
    （``verify=False``），并在 Web UI 不在回环地址时带上 ``network_security.api_token``。
    """
    import httpx

    from ai_intervention_agent.web_ui_auth import add_token_to_request

    global _sync_client
    client = _sync_client
    if client is None or client.is_closed:
        with _http_client_lock:
            client = _sync_client
            if client is None or client.is_closed:
                transport = httpx.HTTPTransport(
                    retries=config.max_retries, verify=False
                )
                client = httpx.Client(
                    transport=transport,
                    timeout=httpx.Timeout(config.timeout, connect=5.0),
                    trust_env=False,
                    event_hooks={"request": [add_token_to_request]},
                )
                _sync_client = client
    return client


def create_http_session(config: WebUIConfig) -> httpx.Client:
    """向后兼容：返回同步 httpx.Client。

    实际客户端由 ``get_sync_client`` 创建。
    """
    return get_sync_client(config)


def is_web_service_running(host: str, port: int, timeout: float = 2.0) -> bool:
    """TCP 端口检查，验证服务是否在监听"""
    try:
        if not (1 <= port <= 65535):
            logger.error(f"无效端口号: {port}")
            return False

        target_host = get_target_host(host)

        try:
            addrinfos = socket.getaddrinfo(target_host, port, type=socket.SOCK_STREAM)
        except socket.gaierror as e:
            logger.error(f"主机名解析失败 {host}: {e}", exc_info=True)
            return False

        for family, socktype, proto, _canonname, sockaddr in addrinfos:
            try:
                with socket.socket(family, socktype, proto) as sock:
                    sock.settimeout(timeout)
                    if sock.connect_ex(sockaddr) == 0:
                        logger.debug(f"Web 服务运行中: {target_host}:{port}")
                        return True
            except OSError:
                continue

        logger.debug(f"Web 服务未运行: {target_host}:{port}")
        return False
    except Exception as e:
        logger.error(f"检查服务状态时出错: {e}", exc_info=True)
        return False


_HEALTH_NOTES_SEEN: set[tuple[str, int, str]] = set()
_HEALTH_NOTES_LOCK = threading.Lock()
_UNKNOWN_VERSIONS = frozenset({"", "unknown", "0.0.0+local"})


def _note_health_once(config: WebUIConfig, kind: str, message: str) -> None:
    """同一个 ``(host, port, kind)`` 只打一次 WARNING。

    每次工具调用都会做一遍健康检查，同一个问题不能每次都刷一条日志。
    """
    key = (config.host, config.port, kind)
    with _HEALTH_NOTES_LOCK:
        if key in _HEALTH_NOTES_SEEN:
            return
        _HEALTH_NOTES_SEEN.add(key)
    logger.warning(message)


@functools.lru_cache(maxsize=1)
def _own_version() -> str:
    """本 MCP 进程所属包的版本号；读不到（源码直接运行）时返回空串。"""
    try:
        from importlib.metadata import version

        return version("ai-intervention-agent")
    except Exception:
        return ""


def _body_preview(response: Any) -> str:
    """响应体开头的几十个字符，写进日志帮人认出占着端口的是什么程序。"""
    try:
        text = str(response.text).strip()
    except Exception:
        return "（读不到响应体）"
    if not text:
        return "（空响应体）"
    return repr(text[:80] + ("…" if len(text) > 80 else ""))


def _warn_if_other_version(
    config: WebUIConfig, theirs: object, *, kept: str = "这里继续复用它"
) -> None:
    """连上的 Web UI 与本 MCP 进程不是同一个版本时，提醒一次，不拒绝。

    多个 IDE 窗口共用一个 Web UI，升级之后旧窗口起的 Web UI 可能还在跑；
    这种组合一直能用，所以只提醒。任何一边读不到版本号就不比较
    （老版本的 ``/api/health`` 没有 ``version``）。``kept`` 说明为什么没有换掉它。
    """
    ours = _own_version()
    if (
        not isinstance(theirs, str)
        or theirs in _UNKNOWN_VERSIONS
        or ours in _UNKNOWN_VERSIONS
        or theirs == ours
    ):
        return
    _note_health_once(
        config,
        f"version:{theirs}",
        f"端口 {config.port} 上已有的 Web UI 是 {theirs} 版，本 MCP 服务是 {ours} 版；"
        f"它是另一个 MCP 进程（或升级前的进程）启动的，{kept}，"
        "新版本带来的功能可能还没生效。要换成当前版本：先停掉旧的 Web UI 进程"
        f"（lsof -nP -iTCP:{config.port} -sTCP:LISTEN 找到它），"
        "或者把 web_ui.port 换成别的端口",
    )


_REPLACE_ATTEMPTED: set[tuple[str, int]] = set()
_REPLACE_LOCK = threading.Lock()
_REPLACE_EXIT_WAIT_SECONDS = 10.0
"""How long a replaced Web UI has to give up its port, in seconds."""

_REPLACE_BUSY = (
    "它还有任务没处理完，先继续复用它，空闲之后本 MCP 服务会把它换成当前版本"
)

_REPLACE_OFF = (
    "web_ui.replace_older_web_ui 是 false，不替换旧版 Web UI（改成 true，"
    "它空闲时本 MCP 服务就会把它换成当前版本），这里继续复用它"
)

_SWITCH_OFF_WORDS = frozenset({"false", "0", "no", "n", "off", "disabled"})


def _switch_is_on(value: object) -> bool:
    """A switch of ``config.toml`` that is on unless the file clearly says it is off.

    Off are ``False``, ``0`` and the words ``false``, ``0``, ``no``, ``n``, ``off`` and
    ``disabled`` in any case. A missing key, ``None`` or a value that means nothing leaves the
    switch on, so a typo never turns a feature off, and a bad value never raises.
    """
    if isinstance(value, bool):
        return value
    if isinstance(value, int | float):
        return value != 0
    return str(value).strip().lower() not in _SWITCH_OFF_WORDS


def reset_web_ui_check_memory_for_testing() -> None:
    """Forget which Web UI notes were logged and which ports were tried for a replacement.

    Both lists live as long as the process. A test that left a port in them would change what the
    next test sees on the same port number.
    """
    with _HEALTH_NOTES_LOCK:
        _HEALTH_NOTES_SEEN.clear()
    with _REPLACE_LOCK:
        _REPLACE_ATTEMPTED.clear()


def _release_numbers(text: object) -> tuple[int, ...] | None:
    """The release part of a version such as ``1.10.0`` as numbers, without trailing zeros.

    ``1.9.1rc1``, ``1.9.1.dev0`` and ``1.9.1+local`` all give ``(1, 9, 1)``: the comparison is
    about releases, so a pre-release of a version counts as that version. Anything that does not
    start with a number gives ``None``.
    """
    if not isinstance(text, str):
        return None
    match = re.match(r"\s*v?(\d+(?:\.\d+)*)", text)
    if match is None:
        return None
    numbers = [int(part) for part in match.group(1).split(".")]
    while len(numbers) > 1 and numbers[-1] == 0:
        numbers.pop()
    return tuple(numbers)


def _is_older_than_this_process(theirs: object) -> bool:
    """Does ``theirs`` name a release that is older than the one this process runs?

    ``False`` when either side has no version that can be read: a Web UI that does not say what it
    is (an old release, or another program) is never replaced.
    """
    ours = _own_version()
    if (
        not isinstance(theirs, str)
        or theirs in _UNKNOWN_VERSIONS
        or ours in _UNKNOWN_VERSIONS
    ):
        return False
    older, newer = _release_numbers(theirs), _release_numbers(ours)
    return older is not None and newer is not None and older < newer


def _reported_version(response: Any) -> object:
    """The ``version`` of an ``/api/health`` answer; ``None`` when there is none."""
    try:
        body = response.json()
    except Exception:
        return None
    return body.get("version") if isinstance(body, dict) else None


def _no_task_is_open(session: httpx.Client, base_url: str) -> bool | None:
    """Does the Web UI at ``base_url`` hold no task at all? ``None`` when it cannot be told.

    A task that is waiting, shown or just answered (the Web UI forgets an answered task after about
    ten seconds) belongs to a person or to an MCP process that has not picked up the answer yet.
    Only an empty list means that stopping the Web UI takes nothing from anybody.
    """
    try:
        response = session.get(f"{base_url}/api/tasks", timeout=5)
        body = response.json() if response.status_code == 200 else None
    except Exception:
        return None
    if not isinstance(body, dict) or body.get("success") is not True:
        return None
    tasks, stats = body.get("tasks"), body.get("stats")
    if not isinstance(tasks, list) or not isinstance(stats, dict):
        return None
    counts = [stats.get(key) for key in ("total", "pending", "active", "completed")]
    if any(not isinstance(count, int) or isinstance(count, bool) for count in counts):
        return None
    return not tasks and not any(counts)


def _web_ui_now(
    config: WebUIConfig, session: httpx.Client, base_url: str
) -> tuple[str, object]:
    """What is on the port now: ``("up", version)``, ``("gone", None)`` or ``("error", None)``.

    Only a refused connection says that nothing listens. A timeout or an error status does not: the
    Web UI may be slow, and a slow Web UI must not be treated as one that is gone.
    """
    import httpx

    if not is_web_service_running(config.host, config.port, timeout=0.5):
        return "gone", None
    try:
        response = session.get(f"{base_url}/api/health", timeout=5)
    except httpx.ConnectError:
        return "gone", None
    except Exception:
        return "error", None
    if response.status_code != 200:
        return "error", None
    return "up", _reported_version(response)


def _replace_older_web_ui(config: WebUIConfig, theirs: str) -> str:
    """Stop the Web UI on the port when it is older than this process and nobody uses it.

    Why: the Web UI outlives the MCP process that started it, and every IDE window reuses it. After
    an upgrade, the old Web UI answered for as long as it ran, and nothing of the new release
    reached the person: the sign-in page, the lease that ends a Web UI nobody uses, the fixes of
    the page. The only way out was to find the process and stop it by hand.

    The rules, each one a reason not to touch a program:

    * ``theirs`` is an older release than this process (``_is_older_than_this_process``);
    * the Web UI is on this computer (a loopback or wildcard ``host``): a Web UI on another
      computer is not ours to stop;
    * ``/api/health`` still says ``theirs`` just before the stop. A Web UI that is gone, or that
      says another release, was replaced in the meantime by another call: there is nothing left to
      stop, and the caller carries on as if no Web UI was there;
    * ``GET /api/tasks`` answers in the shape of this Web UI and lists no task at all
      (``_no_task_is_open``), so nobody loses a question or an answer. This is the last look
      before the stop. Between the look and the stop, a few milliseconds long, another MCP process
      could still add a task. The new Web UI does not take it over: a Web UI saves its tasks in its
      own package directory (``data/tasks-<port>.json``), and a new release runs from another
      directory. A process of the new release that waits for the task gets "not found" and tells
      the agent to call the tool again (``_fetch_result`` in ``server_feedback``). A waiting
      process of the old release starts a Web UI of its own after about ten seconds
      (``_WebUILossWatch``), and that one reads the file;
    * this process stops a Web UI on this port once, so a Web UI that does not go away is not asked
      again with every tool call.

    One replacement runs at a time in a process: a call that arrives while another one stops the
    Web UI waits, and then finds the Web UI gone.

    Return ``"replaced"`` when there is nothing left to stop (the caller starts a Web UI of this
    release, or finds the one that another call started), ``"busy"`` when a task keeps the old one
    for now (the caller asks again at the next call), and ``"kept"`` for every other case: the
    caller reuses the Web UI as before. Never raises.
    """
    from ai_intervention_agent.web_ui_auth import (
        bind_host_is_wildcard,
        is_loopback_address,
    )

    try:
        if not _is_older_than_this_process(theirs):
            return "kept"
        if not (is_loopback_address(config.host) or bind_host_is_wildcard(config.host)):
            return "kept"
        key = (config.host, config.port)
        base_url = get_target_base_url(config.host, config.port)
        session = create_http_session(config)
        with _REPLACE_LOCK:
            state, version = _web_ui_now(config, session, base_url)
            if state == "error":
                return "kept"
            if state == "gone" or version != theirs:
                return "replaced"
            if key in _REPLACE_ATTEMPTED:
                return "kept"
            idle = _no_task_is_open(session, base_url)
            if idle is None:
                return "kept"
            if not idle:
                return "busy"
            _REPLACE_ATTEMPTED.add(key)
            logger.info(
                f"端口 {config.port} 上的 Web UI 是 {theirs} 版，"
                f"比本 MCP 服务的 {_own_version()} 版旧，也没有任务在用它：停掉它，换成当前版本"
            )
            closed = session.post(f"{base_url}/api/close", timeout=5)
            if closed.status_code != 200:
                logger.warning(
                    f"旧版 Web UI（{theirs}）拒绝了停止请求（HTTP {closed.status_code}），"
                    "继续使用它"
                )
                return "kept"
            deadline = time.monotonic() + _REPLACE_EXIT_WAIT_SECONDS
            while time.monotonic() < deadline:
                if not is_web_service_running(config.host, config.port, timeout=0.5):
                    logger.info(
                        f"旧版 Web UI（{theirs}）已退出，端口 {config.port} 已空出来"
                    )
                    return "replaced"
                time.sleep(0.2)
            logger.warning(
                f"旧版 Web UI（{theirs}）在 {_REPLACE_EXIT_WAIT_SECONDS:.0f} 秒内没有退出，"
                f"端口 {config.port} 仍被它占着，继续使用它"
            )
            return "kept"
    except Exception as exc:
        logger.debug(
            f"换掉旧版 Web UI 失败（已忽略，继续使用它）: {exc}", exc_info=True
        )
        return "kept"


def _is_this_web_ui(
    response: Any, config: WebUIConfig, *, warn_about_version: bool = True
) -> bool:
    """``GET /api/health`` 的响应是不是本服务的：HTTP 200 且 JSON ``status == "ok"``。

    只看 200 不够：别的程序占着这个端口时（8080 上常见的前端开发服务器对任何路径
    都回 200 加一页 HTML），会被当成已经在运行的 Web UI，既不启动 Web UI，也看不到
    “端口被占用”的提示，任务却发给了那个程序。本服务的每个版本都回
    ``{"status": "ok"}``，认这个形状不会误伤任何已能正常工作的组合。

    ``warn_about_version`` 为假时不提醒版本不同：调用方要先决定是不是换掉它
    （``_replace_older_web_ui``），再自己提醒。

    永远不抛异常：响应读不出 JSON 也只是“不是本服务”。
    """
    if response.status_code != 200:
        return False
    try:
        body = response.json()
    except Exception:
        body = None
    if not isinstance(body, dict) or body.get("status") != "ok":
        _note_health_once(
            config,
            "not-this-web-ui",
            f"端口 {config.port} 上有程序对 /api/health 回了 HTTP 200，但内容不是"
            f'本服务的 {{"status": "ok"}}：{_body_preview(response)}；'
            "不把它当作 Web UI。请停掉占用该端口的程序，"
            "或者把 web_ui.port 换成别的端口",
        )
        return False
    if warn_about_version:
        _warn_if_other_version(config, body.get("version"))
    return True


def health_check_service(config: WebUIConfig) -> bool:
    """HTTP /api/health 检查，验证服务是否正常。

    “正常”指 HTTP 200 且响应是本服务的 ``{"status": "ok", ...}``，见
    ``_is_this_web_ui``；别的程序占着端口并回 200 不算。

    本函数体内再 ``import httpx``，以便 ``except httpx.HTTPError`` 能解析类型（模块顶层运行时不导入 httpx）。
    """
    import httpx

    if not is_web_service_running(config.host, config.port):
        return False

    try:
        session = create_http_session(config)
        health_url = f"{get_target_base_url(config.host, config.port)}/api/health"

        response = session.get(health_url, timeout=5)
        is_healthy = _is_this_web_ui(response, config)

        if is_healthy:
            logger.debug("服务健康检查通过")
        elif response.status_code != 200:
            logger.warning(f"服务健康检查失败，状态码: {response.status_code}")

        return is_healthy

    except httpx.HTTPError as e:
        logger.error(f"健康检查请求失败: {e}", exc_info=True)
        return False
    except Exception as e:
        logger.error(f"健康检查时出现未知错误: {e}", exc_info=True)
        return False


_pre_shutdown_hooks: list[Callable[[], None]] = []


def register_pre_shutdown_hook(hook: Callable[[], None]) -> None:
    """登记在 ``ServiceManager.cleanup_all`` 终止子进程之前执行的回调。

    ``cleanup_all`` 是 atexit、``server.cleanup_services``（Ctrl-C、异常重试）以及管理器自己
    的信号处理（它在主线程创建时才装得上）共同经过的一步。需要在 Web UI 还活着的时候做点事
    （关掉本进程还在等的任务）的模块把回调挂在这里，不用各自去抢 atexit 的先后顺序。
    同一个回调只登记一次。
    """
    if hook not in _pre_shutdown_hooks:
        _pre_shutdown_hooks.append(hook)


def unregister_pre_shutdown_hook(hook: Callable[[], None]) -> None:
    """取消 ``register_pre_shutdown_hook`` 登记的回调；未登记则不做任何事。"""
    if hook in _pre_shutdown_hooks:
        _pre_shutdown_hooks.remove(hook)


_lease_keeper = LeaseKeeper()
"""本进程在 Web UI 上的租约（见 ``web_ui_lease``）：Web UI 活到最后一个持有者退出。"""


def keep_web_ui_lease(config: WebUIConfig) -> None:
    """告诉 ``config`` 指向的 Web UI“本进程在用你”，并在后台持续续租。立即返回。

    ``ensure_web_ui_running`` 每次确认 Web UI 在运行时调用。失败只记日志，不影响调用方。
    """
    try:
        _lease_keeper.keep(get_target_base_url(config.host, config.port))
    except Exception as exc:
        logger.debug(f"无法登记 Web UI 租约（已忽略）: {exc}")


def release_web_ui_lease() -> dict[str, Any] | None:
    """停止续租并释放租约，返回 Web UI 的答复（``{"leases": 还有效的租约数, "exiting": …}``）。

    本进程没持有租约、或 Web UI 没答复时返回 ``None``。退出路径（``cleanup_all``、SIGTERM 收尾）
    调用；重复调用什么都不做。
    """
    try:
        return _lease_keeper.release()
    except Exception as exc:
        logger.debug(f"释放 Web UI 租约失败（已忽略）: {exc}")
        return None


# 只用别人启动的 Web UI 的进程从没创建过 ``ServiceManager``，``cleanup_all`` 不会为它登记 atexit，
# 租约就要等 30 秒到期。这里在导入时登记：atexit 倒序执行，所以启动过 Web UI 的进程先经
# ``cleanup_all`` 还租约并决定要不要终止它，这一次再还什么也不做。
atexit.register(release_web_ui_lease)


def _others_still_use_web_ui(answer: dict[str, Any] | None) -> bool:
    """``release_web_ui_lease`` 的答复是否说明还有别的进程持有有效租约。"""
    leases = answer.get("leases") if isinstance(answer, dict) else None
    return isinstance(leases, int) and not isinstance(leases, bool) and leases > 0


class ServiceManager:
    """服务进程生命周期管理器（线程安全单例）"""

    _instance = None
    _lock = threading.Lock()

    def __new__(cls):
        if cls._instance is None:
            with cls._lock:
                if cls._instance is None:
                    cls._instance = super().__new__(cls)
                    cls._instance._initialized = False
        return cls._instance

    def __init__(self):
        if not getattr(self, "_initialized", False):
            with self._lock:
                if not getattr(self, "_initialized", False):
                    self._processes: dict[str, dict] = {}
                    self._cleanup_registered = False
                    self._should_exit = False
                    self._initialized = True
                    self._register_cleanup()

    def _register_cleanup(self):
        if not self._cleanup_registered:
            atexit.register(self.cleanup_all, shutdown_notification_manager=True)
            try:
                if hasattr(signal, "SIGINT"):
                    signal.signal(signal.SIGINT, self._signal_handler)
                if hasattr(signal, "SIGTERM"):
                    signal.signal(signal.SIGTERM, self._signal_handler)
                logger.debug("服务管理器信号处理器已注册")
            except ValueError as e:
                logger.debug(f"信号处理器注册跳过（非主线程）: {e}")
            self._cleanup_registered = True
            logger.debug("服务管理器清理机制已注册")

    def _signal_handler(self, signum, frame):
        del frame
        logger.info(f"收到信号 {signum}，正在清理服务...")
        try:
            self.cleanup_all(shutdown_notification_manager=True)
        except Exception as e:
            logger.error(f"清理服务时出错: {e}", exc_info=True)

        if threading.current_thread() is threading.main_thread():
            self._should_exit = True

            raise KeyboardInterrupt(f"signal {signum} → graceful shutdown")
        else:
            logger.info("非主线程收到信号，已清理服务但不强制退出")

    def register_process(
        self, name: str, process: subprocess.Popen, config: WebUIConfig
    ) -> None:
        with self._lock:
            self._processes[name] = {
                "process": process,
                "config": config,
                "start_time": time.time(),
            }
            logger.info(f"已注册服务进程: {name} (PID: {process.pid})")

    def unregister_process(self, name: str) -> None:
        with self._lock:
            if name in self._processes:
                del self._processes[name]
                logger.debug(f"已注销服务进程: {name}")

    def forget_process(self, name: str) -> None:
        """不再管这个进程：既不发信号也不等它退出，只关掉本进程这一侧的管道并注销。

        别的 MCP 进程还在用这个 Web UI 时调用。Web UI 在自己的会话里，本进程退出后由
        init 接管；最后一个持有者走后它自己退出。
        """
        with self._lock:
            process_info = self._processes.get(name)
        if process_info is None:
            return
        self._cleanup_process_resources(name, process_info)
        self.unregister_process(name)

    def get_process(self, name: str) -> subprocess.Popen | None:
        with self._lock:
            process_info = self._processes.get(name)
            return process_info["process"] if process_info else None

    def is_process_running(self, name: str) -> bool:
        process = self.get_process(name)
        if process is None:
            return False
        try:
            return process.poll() is None
        except Exception:
            return False

    def terminate_process(self, name: str, timeout: float = 5.0) -> bool:
        with self._lock:
            process_info = self._processes.get(name)
        if not process_info:
            return True

        process = process_info["process"]
        config = process_info["config"]

        try:
            if process.poll() is not None:
                logger.debug(f"进程 {name} 已经结束")
                self._cleanup_process_resources(name, process_info)
                return True

            logger.info(f"正在终止服务进程: {name} (PID: {process.pid})")
            success = self._graceful_shutdown(process, name, timeout)
            if not success:
                success = self._force_shutdown(process, name)
            self._cleanup_process_resources(name, process_info)
            self._wait_for_port_release(config.host, config.port)
            return success

        except Exception as e:
            logger.error(f"终止进程 {name} 时出错: {e}", exc_info=True)
            try:
                self._cleanup_process_resources(name, process_info)
            except Exception as cleanup_error:
                logger.error(f"清理进程资源时出错: {cleanup_error}", exc_info=True)
            return False
        finally:
            self.unregister_process(name)

    def _graceful_shutdown(
        self, process: subprocess.Popen, name: str, timeout: float
    ) -> bool:
        try:
            process.terminate()
            process.wait(timeout=timeout)
            logger.info(f"服务进程 {name} 已关闭")
            return True
        except subprocess.TimeoutExpired:
            logger.warning(f"服务进程 {name} 关闭超时")
            return False
        except Exception as e:
            logger.error(f"关闭进程 {name} 失败: {e}", exc_info=True)
            return False

    def _force_shutdown(self, process: subprocess.Popen, name: str) -> bool:
        try:
            logger.warning(f"强制终止服务进程: {name}")
            process.kill()
            process.wait(timeout=2.0)
            logger.info(f"服务进程 {name} 已强制终止")
            return True
        except subprocess.TimeoutExpired:
            logger.error(f"强制终止进程 {name} 仍然超时")
            return False
        except Exception as e:
            logger.error(f"强制终止进程 {name} 失败: {e}", exc_info=True)
            return False

    def _cleanup_process_resources(self, name: str, process_info: dict):
        try:
            process = process_info["process"]
            for attr in ("stdin", "stdout", "stderr"):
                handle = getattr(process, attr, None)
                if handle:
                    try:
                        handle.close()
                    except Exception:
                        pass
            logger.debug(f"进程 {name} 的资源已清理")
        except Exception as e:
            logger.error(f"清理进程 {name} 资源时出错: {e}", exc_info=True)

    def _wait_for_port_release(self, host: str, port: int, timeout: float = 10.0):
        start_time = time.monotonic()
        while time.monotonic() - start_time < timeout:
            if not is_web_service_running(host, port, timeout=1.0):
                logger.debug(f"端口 {host}:{port} 已释放")
                return
            time.sleep(0.5)
        logger.warning(f"端口 {host}:{port} 在 {timeout}秒内未释放")

    def cleanup_all(self, shutdown_notification_manager: bool = True) -> None:
        for hook in tuple(_pre_shutdown_hooks):
            try:
                hook()
            except Exception as e:
                logger.warning(f"退出前的回调出错（已忽略）: {e}", exc_info=True)

        # 先还租约：Web UI 是别的进程也在用的共享服务，不能只因为本进程退出就终止它。
        lease_answer = release_web_ui_lease()

        with self._lock:
            processes_to_cleanup = list(self._processes.items())

        if not processes_to_cleanup:
            logger.debug("没有需要清理的进程")
        else:
            logger.info("开始清理所有服务进程...")
        cleanup_errors = []

        for name, _ in processes_to_cleanup:
            try:
                if _others_still_use_web_ui(lease_answer):
                    logger.info(
                        f"还有 {lease_answer['leases'] if lease_answer else 0} 个 MCP 进程"
                        f"在用 Web UI，保留它: {name}"
                    )
                    self.forget_process(name)
                    continue
                logger.debug(f"正在清理进程: {name}")
                success = self.terminate_process(name)
                if not success:
                    cleanup_errors.append(f"进程 {name} 清理失败")
            except Exception as e:
                error_msg = f"清理进程 {name} 时出错: {e}"
                logger.error(error_msg, exc_info=True)
                cleanup_errors.append(error_msg)

        with self._lock:
            remaining_processes = list(self._processes.keys())
            if remaining_processes:
                logger.warning(f"仍有进程未清理完成: {remaining_processes}")
                for name in remaining_processes:
                    try:
                        del self._processes[name]
                        logger.debug(f"强制移除进程记录: {name}")
                    except Exception as e:
                        logger.error(f"强制移除进程记录失败 {name}: {e}", exc_info=True)

        if cleanup_errors:
            logger.warning(f"服务进程清理完成，但有 {len(cleanup_errors)} 个错误:")
            for error in cleanup_errors:
                logger.warning(f"  - {error}")
        else:
            logger.info("所有服务进程清理完成")

        if (
            shutdown_notification_manager
            and _notification_initialized
            and _notification_manager_singleton is not None
        ):
            try:
                _notification_manager_singleton.shutdown()
                logger.info("通知管理器线程池已关闭")
            except Exception as e:
                logger.warning(f"关闭通知管理器失败: {e}", exc_info=True)

        try:
            cleanup_http_clients()
            logger.debug("HTTP 客户端已清理")
        except Exception as e:
            logger.debug(f"清理 HTTP 客户端时出错（忽略）: {e}")

    def get_status(self) -> dict[str, dict]:
        status = {}
        with self._lock:
            for name, info in self._processes.items():
                process = info["process"]
                status[name] = {
                    "pid": process.pid,
                    "running": process.poll() is None,
                    "start_time": info["start_time"],
                    "config": {
                        "host": info["config"].host,
                        "port": info["config"].port,
                    },
                }
        return status


def invalidate_web_ui_config_cache() -> None:
    """清空 ``get_web_ui_config()`` 的 TTL 缓存（公开 helper）。

    测试里改环境变量或配置后可立刻重读。运行时若只需强制下次调用重载 Web UI 配置、
    不关 HTTP 客户端、不增加 ``_config_cache_generation``，可用本函数；完整热重载仍用
    ``_invalidate_runtime_caches_on_config_change``。在 ``_config_cache_lock`` 内执行，与
    ``get_web_ui_config()`` 写路径一致。
    """
    with _config_cache_lock:
        _config_cache["config"] = None
        _config_cache["timestamp"] = 0.0


def get_web_ui_config() -> tuple[WebUIConfig, int]:
    """加载 Web UI 配置（带 10s TTL 缓存），返回 (WebUIConfig, auto_resubmit_timeout)。

    并发模型：cache fetch 与 cache write 都在 ``_config_cache_lock`` 内，
    但 load（读各配置段并做 Pydantic 校验）刻意不在锁内，避免它占着锁阻塞所有
    并发读。代价：两个 cache miss 的 thread 同时 load 时只是各 load 一次
    （结果一致，最后写入谁都行），但要防一种更隐蔽的 race：

    T1: cache miss → 拿到 ``gen_at_start = G``
    T1: 释放锁，开始 load（耗时 IO）
    T2: ``_invalidate_runtime_caches_on_config_change`` 触发（如 config.toml
        被外部编辑），cache 清空 + ``_config_cache_generation`` += 1（→ G+1）
    T1: load 完毕（用的是新文件 *或* 旧文件，看 OS 调度），尝试写回缓存

    如果 T1 用的是旧文件值，又写回缓存，则 T3 读取时拿到 stale value。
    invalidate 被沉默地撤销。修复：T1 写回前 re-check
    ``_config_cache_generation == gen_at_start``；不匹配则丢弃 cache write
    （仍正常返回 result 给 T1 自己，因为 T1 的语义只是"我现在需要值"）。

    后续 T3 进来会再 cache miss → 拿到 G+1 → 重新 load 一次 → 拿到新值。
    """
    _ensure_config_change_callbacks_registered()

    current_time = time.monotonic()
    with _config_cache_lock:
        if (
            _config_cache["config"] is not None
            and current_time - _config_cache["timestamp"] < _config_cache["ttl"]
        ):
            logger.debug("使用缓存的 Web UI 配置")
            return cast(tuple[WebUIConfig, int], _config_cache["config"])
        gen_at_start = _config_cache_generation

    try:
        config_mgr = get_config()
        web_ui_config = config_mgr.get_section("web_ui")
        feedback_config = config_mgr.get_section("feedback")
        network_security_config = config_mgr.get_section("network_security")
        mdns_config = config_mgr.get_section("mdns")

        # 监听地址取 ``network_security.bind_interface``。后面的 ``web_ui.host`` 只是
        # 这个键缺失时的回退；默认配置（以及合并过默认值的任何配置）总带着
        # ``bind_interface``，所以 ``web_ui.host`` 实际上不起作用；想改监听地址，
        # 改 ``bind_interface`` 或设环境变量 AI_INTERVENTION_AGENT_WEB_UI_HOST。
        host = str(
            network_security_config.get(
                "bind_interface", web_ui_config.get("host", "127.0.0.1")
            )
        )
        port = int(web_ui_config.get("port", 8080))

        auto_resubmit_timeout = int(
            get_compat_config(
                feedback_config, "frontend_countdown", "auto_resubmit_timeout", 240
            )
        )
        max_retries = int(
            get_compat_config(web_ui_config, "http_max_retries", "max_retries", 3)
        )
        retry_delay = float(
            get_compat_config(web_ui_config, "http_retry_delay", "retry_delay", 1.0)
        )
        http_timeout = int(
            get_compat_config(web_ui_config, "http_request_timeout", "timeout", 30)
        )

        language = str(web_ui_config.get("language", "auto"))

        env_host = _coerce_env_str(_ENV_WEB_UI_HOST)
        if env_host:
            logger.info(
                f"环境变量 {_ENV_WEB_UI_HOST} 覆盖监听地址: {host!r} -> {env_host!r}"
            )
            host = env_host

        env_port = _coerce_env_int(_ENV_WEB_UI_PORT, 1, 65535)
        if env_port is not None:
            logger.info(
                f"环境变量 {_ENV_WEB_UI_PORT} 覆盖 web_ui.port: {port} -> {env_port}"
            )
            port = env_port

        env_language = _coerce_env_str(_ENV_WEB_UI_LANGUAGE)
        if env_language:
            logger.info(
                f"环境变量 {_ENV_WEB_UI_LANGUAGE} 覆盖 web_ui.language: {language!r} -> {env_language!r}"
            )
            language = env_language

        trusted_hosts_raw = network_security_config.get("trusted_hosts")
        trusted_hosts_source = (
            trusted_hosts_raw if isinstance(trusted_hosts_raw, list) else ()
        )

        config = WebUIConfig(
            host=host,
            port=port,
            language=language,
            timeout=http_timeout,
            max_retries=max_retries,
            retry_delay=retry_delay,
            external_base_url=str(web_ui_config.get("external_base_url", "") or ""),
            replace_older_web_ui=_switch_is_on(
                web_ui_config.get("replace_older_web_ui", True)
            ),
            mdns_hostname=str(mdns_config.get("hostname", "ai.local") or "ai.local"),
            trusted_hosts=[
                str(item)
                for item in trusted_hosts_source
                if isinstance(item, str) and item.strip()
            ],
        )

        result: tuple[WebUIConfig, int] = (config, auto_resubmit_timeout)
        with _config_cache_lock:
            if _config_cache_generation == gen_at_start:
                _config_cache["config"] = result
                _config_cache["timestamp"] = current_time
            else:
                logger.debug(
                    "配置缓存代际跳变（load 期间 config 被失效），跳过 cache 写入"
                )

        logger.info(
            f"Web UI 配置加载成功: {host}:{port}, 自动回复倒计时: {auto_resubmit_timeout}秒"
        )
        return result
    except (ValueError, TypeError) as e:
        logger.error(f"配置参数错误: {e}", exc_info=True)
        raise ValueError(f"Web UI 配置错误: {e}") from e
    except Exception as e:
        logger.error(f"配置文件加载失败: {e}", exc_info=True)
        raise ValueError(f"Web UI 配置加载失败: {e}") from e


def _web_ui_child_env() -> dict[str, str]:
    """Web UI 子进程的环境：继承当前环境，标准输出 / 错误固定成 UTF-8 且不会因编码抛错。

    子进程的 stdout 是 ``DEVNULL``、stderr 是 UTF-8 的日志文件，但 Python 并不看这些：
    ``sys.stdout`` 的编码取自本机语言环境（Windows 上重定向后是 ANSI 代码页（cp1252、
    cp936 ……），``LANG=C`` 的容器里是 ASCII）；错误处理是 ``strict``。子进程启动时的中文和
    emoji 提示编码不了就抛 ``UnicodeEncodeError``，进程在服务器起来之前退出，这边只看到
    健康检查一直不通过。``backslashreplace`` 让任何字符都不会抛；stderr 写进的日志文件由父进程
    以 UTF-8 打开，这样内容和编码也一致。
    """
    env = os.environ.copy()
    env["PYTHONIOENCODING"] = "utf-8:backslashreplace"
    return env


def _get_web_ui_log_path(script_dir: Path) -> Path | None:
    """获取 Web UI 子进程日志文件路径，自动创建 logs 目录并截断过大文件。

    logs 目录建不出来（例如包目录只读）时返回 ``None``，调用方丢弃子进程日志。
    """
    log_dir = script_dir / "logs"
    try:
        log_dir.mkdir(exist_ok=True)
    except OSError as e:
        # 只读目录每次重启都会再失败：同一原因只警告一次（``warning_once``）
        logger.warning_once(
            f"create-log-dir:{log_dir}",
            f"无法创建日志目录 {log_dir}: {e}，子进程日志将被丢弃",
        )
        return None
    log_path = log_dir / "web_ui.log"

    try:
        if log_path.exists() and log_path.stat().st_size > 5 * 1024 * 1024:
            log_path.write_text("", encoding="utf-8")
    except OSError:
        pass
    return log_path


def _detached_spawn_kwargs(platform: str = sys.platform) -> dict[str, Any]:
    """``Popen`` 的参数：让 Web UI 进到自己的会话里（只在 POSIX 上）。

    不这样做，Web UI 和启动它的 MCP 进程同属一个进程组；宿主对进程组发的信号（关窗口、
    Ctrl-C）会连它一起带走，别的窗口正在用它。Windows 没有这个参数，行为不变。
    """
    return {} if platform == "win32" else {"start_new_session": True}


def _is_port_available(host: str, port: int) -> bool:
    """检测 ``(host, port)`` 是否可被 bind（pre-flight check）。

    启动子进程前用 ``socket.bind`` 探测端口是否可用；已占用时立刻报 ``port_in_use``，
    不必等满健康检查超时。bind 后马上关闭 socket，存在极短的抢占窗口；子进程若仍
    bind 失败会按启动失败处理。

    返回 ``True`` 表示可绑定；``False`` 表示占用、权限不足或 host 非法等。
    """
    families: list[int] = []
    if ":" in host:
        families.append(socket.AF_INET6)
    else:
        families.append(socket.AF_INET)

    for family in families:
        try:
            with socket.socket(family, socket.SOCK_STREAM) as s:
                s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)

                s.bind((host, port))

            return True
        except OSError as exc:
            logger.debug(
                f"_is_port_available({host}:{port}, family={family}) "
                f"bind 失败: {exc.errno=}, {exc}"
            )
            continue
    return False


_START_LOCK_WAIT_SECONDS = 20.0
"""How long one MCP process waits for another one that is starting the Web UI, in seconds.

A start takes up to 15 seconds (``max_wait`` in ``_start_web_service_locked``), so a wait of 20
seconds sees the other start through. After that, this process goes on without the lock.
"""


def _start_lock_file(config: WebUIConfig) -> Path | None:
    """The file that the MCP processes of this user lock while one of them starts the Web UI.

    It sits next to ``config.toml``, a directory that belongs to the user and that every one of
    their MCP processes (and every release) shares, with the port in its name: a Web UI on
    another port is another Web UI. ``None`` when the directory cannot be told.
    """
    try:
        return (
            Path(get_config().config_file).parent / f".web-ui-start-{config.port}.lock"
        )
    except Exception:
        return None


def _try_lock(fd: int) -> bool:
    """Take the exclusive lock on the open file ``fd`` if nobody holds it; ``True`` if taken.

    Raises ``OSError`` when the file system cannot lock at all (a network share): the caller then
    goes on without a lock and does not wait for one.
    """
    if sys.platform == "win32":
        import msvcrt

        try:
            os.lseek(fd, 0, os.SEEK_SET)
            msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
        except PermissionError:
            return False
        except OSError as exc:
            # Windows answers "locked by another process" with EACCES or EDEADLOCK
            if exc.errno in (13, 36):
                return False
            raise
        return True
    import fcntl

    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except (BlockingIOError, PermissionError):
        return False
    return True


def _take_file_lock(path: Path, seconds: float) -> int | None:
    """Wait up to ``seconds`` for the exclusive lock on ``path``; the open file, or ``None``.

    The lock belongs to the process, not to a file name: when the process ends, even with
    ``kill -9``, the system lets it go, so a crashed process never leaves a lock behind. The file
    is not inherited by a child process (``os.open`` makes it non-inheritable, and the Web UI is
    started with ``close_fds=True``): a Web UI that lives for hours must not keep the lock.
    """
    path.parent.mkdir(parents=True, exist_ok=True)
    flags = os.O_RDWR | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0)
    fd = os.open(path, flags | getattr(os, "O_BINARY", 0), 0o600)
    try:
        deadline = time.monotonic() + seconds
        while not _try_lock(fd):
            if time.monotonic() >= deadline:
                os.close(fd)
                return None
            time.sleep(0.05)
        return fd
    except BaseException:
        os.close(fd)
        raise


def _release_file_lock(fd: int) -> None:
    """Let go of the lock taken by ``_take_file_lock`` (closing the file does it)."""
    try:
        os.close(fd)
    except OSError:
        pass


@contextlib.contextmanager
def _one_mcp_process_starts_the_web_ui(config: WebUIConfig) -> Generator[None]:
    """Hold, for the ``with`` block, the lock that makes MCP processes start the Web UI one by one.

    Two IDE windows can ask for a Web UI in the same second while none runs. Without this lock
    both started one: the second one's port probe collided with the first one's (``port_in_use``),
    or its Web UI lost the port and exited while the first was not answering yet
    (``process_exited``). The caller got "call the tool again" for a start that was fine, in
    about one of four starts at the same moment. With the lock, the second process waits, then
    finds the Web UI that the first one started, and uses it.

    It is a help and not a requirement: when the file cannot be locked (no such directory, a
    file system without locks) or the other start takes longer than ``_START_LOCK_WAIT_SECONDS``,
    the block runs without the lock, as it did before.
    """
    fd: int | None = None
    path = _start_lock_file(config)
    if path is not None:
        try:
            fd = _take_file_lock(path, _START_LOCK_WAIT_SECONDS)
            if fd is None:
                logger.warning_once(
                    f"start-lock-wait:{config.port}",
                    f"另一个 MCP 进程启动 Web UI 超过 {_START_LOCK_WAIT_SECONDS:.0f} 秒"
                    "还没有结束，这里不再等它，自己继续启动",
                )
        except OSError as exc:
            logger.debug(f"无法锁住启动锁文件 {path}（已忽略，不加锁继续）: {exc}")
    try:
        yield
    finally:
        if fd is not None:
            _release_file_lock(fd)


def start_web_service(config: WebUIConfig, script_dir: Path) -> None:
    """启动 Flask Web UI 子进程，含健康检查。

    进程内串行：几个 ``interactive_feedback`` 同时冷启动时，只有第一个会起子进程，
    其余等它起完，在锁里重新判断服务是否已在运行，不重复起、也不会因为撞上别的线程
    的端口探测而误报 ``port_in_use``。

    进程之间也串行（``_one_mcp_process_starts_the_web_ui``）：两个 IDE 窗口的 MCP 进程在
    同一秒里冷启动时，后到的先等先到的起完，再用它起的 Web UI。

    等待健康检查期间子进程退出了（导入出错、端口在预检之后被抢走……）就不再等满 15 秒：
    先再查一次健康（另一个 MCP 进程的 Web UI 可能已经在应答），仍不通就抛
    ``ServiceUnavailableError(code="process_exited")``，消息写明退出码和日志文件。
    """
    with _web_service_start_lock, _one_mcp_process_starts_the_web_ui(config):
        _start_web_service_locked(config, script_dir)


def _start_web_service_locked(config: WebUIConfig, script_dir: Path) -> None:
    web_ui_path = script_dir / "web_ui.py"
    service_manager = ServiceManager()
    service_name = f"web_ui_{config.host}_{config.port}"

    nm_singleton, init_notification_fn = _ensure_notification_system_loaded()
    if (
        NOTIFICATION_AVAILABLE
        and nm_singleton is not None
        and init_notification_fn is not None
    ):
        try:
            init_notification_fn(nm_singleton.get_config())
            logger.info("通知系统初始化完成")
        except Exception as e:
            logger.warning(f"通知系统初始化失败: {e}", exc_info=True)

    if not web_ui_path.exists():
        raise FileNotFoundError(f"Web UI 脚本不存在: {web_ui_path}")

    if service_manager.is_process_running(service_name) or health_check_service(config):
        logger.info(
            f"Web 服务已在运行: {get_target_base_url(config.host, config.port)}"
        )
        return

    if not _is_port_available(config.host, config.port):
        msg = (
            f"端口 {config.host}:{config.port} 已被占用（health-check 未识别为本服务）。"
            "常见解决方案："
            f"(1) 临时换端口：export AI_INTERVENTION_AGENT_WEB_UI_PORT=<新端口>；"
            f"(2) 永久换端口：编辑 config.toml [web_ui] port=<新端口>；"
            f"(3) 查看占用进程：lsof -nP -iTCP:{config.port} -sTCP:LISTEN；"
            "详见 docs/troubleshooting.md（Web UI does not start 一节）。"
        )
        logger.error(msg)
        raise ServiceUnavailableError(msg, code="port_in_use")

    args = [
        sys.executable,
        "-u",
        str(web_ui_path),
        "--prompt",
        "",
        "--predefined-options",
        "",
        "--host",
        config.host,
        "--port",
        str(config.port),
        "--external-base-url",
        config.external_base_url,
        "--mdns-hostname",
        config.mdns_hostname,
        "--trusted-hosts",
        ",".join(config.trusted_hosts),
        # 没有 MCP 进程持有租约时它自己退出：关一个窗口不拖死别的窗口在用的 Web UI，
        # 进程被 kill -9 也不会留下永远不退出的孤儿。
        "--exit-when-unused",
    ]

    log_path = _get_web_ui_log_path(script_dir)
    with contextlib.ExitStack() as log_cleanup:
        log_file = None
        if log_path is not None:
            try:
                log_file = log_cleanup.enter_context(
                    open(log_path, "a", encoding="utf-8")
                )
                logger.info(f"Web UI 子进程日志将写入: {log_path}")
            except OSError as e:
                logger.warning_once(
                    f"open-log-file:{log_path}",
                    f"无法打开日志文件 {log_path}: {e}，子进程日志将被丢弃",
                )

        try:
            logger.info(f"启动 Web 服务进程: {' '.join(args)}")
            process = subprocess.Popen(
                args,
                stdout=subprocess.DEVNULL,
                stderr=log_file if log_file is not None else subprocess.DEVNULL,
                stdin=subprocess.DEVNULL,
                close_fds=True,
                env=_web_ui_child_env(),
                **_detached_spawn_kwargs(),
            )
            logger.info(f"Web 服务进程已启动，PID: {process.pid}")
            service_manager.register_process(service_name, process, config)

        except FileNotFoundError as e:
            logger.error(f"Python 解释器或脚本文件未找到: {e}", exc_info=True)
            raise ServiceUnavailableError(
                f"无法启动 Web 服务，文件未找到: {e}", code="file_not_found"
            ) from e
        except PermissionError as e:
            logger.error(f"权限不足，无法启动服务: {e}", exc_info=True)
            raise ServiceUnavailableError(
                f"权限不足，无法启动 Web 服务: {e}", code="permission_denied"
            ) from e
        except Exception as e:
            logger.error(f"启动服务进程时出错: {e}", exc_info=True)
            if health_check_service(config):
                logger.info("服务已经在运行，继续使用现有服务")
                return
            raise ServiceUnavailableError(
                f"启动 Web 服务失败: {e}", code="start_failed"
            ) from e

    max_wait = 15
    check_start = time.monotonic()
    exit_code: int | None = None

    try:
        for attempt in range(200):
            if health_check_service(config):
                elapsed = time.monotonic() - check_start
                logger.info(
                    f"🌐 Web服务已启动: http://{format_url_host(config.host)}:{config.port}"
                    f"（{elapsed:.1f}s）"
                )
                return

            exit_code = process.poll()
            if exit_code is not None:
                break

            elapsed = time.monotonic() - check_start
            if elapsed >= max_wait:
                break

            interval = 0.2 if elapsed < 3.0 else 0.5
            if attempt % 5 == 0:
                logger.debug(f"等待服务启动... ({elapsed:.1f}s)")
            time.sleep(interval)

        if health_check_service(config):
            elapsed = time.monotonic() - check_start
            if exit_code is not None:
                logger.info(
                    f"Web 服务进程已退出（退出码 {exit_code}），但端口 {config.port} 上"
                    "已有本服务在运行（另一个 MCP 进程起的），继续使用它"
                )
            else:
                logger.info(
                    f"🌐 Web 服务启动成功: http://{format_url_host(config.host)}:{config.port}"
                    f"（{elapsed:.1f}s）"
                )
            return

        if exit_code is not None:
            raise ServiceUnavailableError(
                f"Web 服务进程启动后退出了（退出码 {exit_code}），没有开始监听端口 {config.port}。"
                + (f"原因写在它的日志里：{log_path}" if log_file is not None else ""),
                code="process_exited",
            )

        raise ServiceTimeoutError(
            f"Web 服务启动超时 ({max_wait}秒)，请检查端口 {config.port} 是否被占用",
            code="start_timeout",
        )
    except Exception:
        try:
            service_manager.terminate_process(service_name)
        except Exception as cleanup_error:
            logger.error(
                f"启动失败后清理 Web 服务进程失败: {cleanup_error}", exc_info=True
            )
        raise


def update_web_content(
    summary: str,
    predefined_options: list[str] | None,
    task_id: str | None,
    auto_resubmit_timeout: int,
    config: WebUIConfig,
) -> None:
    """POST /api/update 更新 Web UI 内容。

    函数体内 ``import httpx``，供 ``except httpx.*`` 使用。
    """
    import httpx

    cleaned_summary, cleaned_options = validate_input(summary, predefined_options)

    url = f"{get_target_base_url(config.host, config.port)}/api/update"

    data = {
        "prompt": cleaned_summary,
        "predefined_options": cleaned_options,
        "task_id": task_id,
        "auto_resubmit_timeout": auto_resubmit_timeout,
    }

    session = create_http_session(config)

    try:
        logger.debug(
            f"更新 Web 内容: {url} (task_id: {task_id}, prompt_len: {len(cleaned_summary)}, options: {len(cleaned_options or [])})"
        )
        response = session.post(url, json=data, timeout=config.timeout)

        if response.status_code == 200:
            try:
                result = response.json()
            except ValueError:
                logger.error("更新响应不是有效的 JSON 格式（200）")
                raise ServiceConnectionError(
                    "更新内容失败：响应不是有效的 JSON", code="invalid_json"
                ) from None

            if not isinstance(result, dict):
                logger.error(f"更新响应类型异常（200）: {type(result)}")
                raise ServiceConnectionError(
                    "更新内容失败：响应格式异常", code="invalid_response"
                ) from None

            if result.get("status") != "success":
                err = result.get("error") or "unknown_error"
                msg = result.get("message") or ""
                logger.error(
                    f"更新响应 status!=success（200）: error={err} msg_len={len(str(msg))} task_id={task_id}"
                )
                raise ServiceConnectionError(
                    f"更新内容失败：{err}{(': ' + str(msg)) if msg else ''}",
                    code="update_rejected",
                ) from None

            logger.info(
                f"内容已更新 (task_id: {task_id}, prompt_len: {len(cleaned_summary)}, options: {len(cleaned_options or [])})"
            )

        elif response.status_code == 400:
            err_text = (response.text or "").strip()
            try:
                result = response.json()
                if isinstance(result, dict):
                    err = result.get("error") or "bad_request"
                    msg = result.get("message") or ""
                    raise ValidationError(
                        f"更新内容失败：请求参数不合法（{err}）{(': ' + str(msg)) if msg else ''}",
                        code="bad_request",
                    ) from None
            except ValueError:
                pass
            logger.error(f"更新请求参数错误: {err_text[:500]}")
            raise ValidationError(
                f"更新内容失败：请求参数不合法: {err_text[:500]}", code="bad_request"
            ) from None
        elif response.status_code == 429:
            retry_after = response.headers.get("Retry-After", "").strip()
            err_text = (response.text or "").strip()
            logger.warning(
                f"更新请求被限流（429） task_id={task_id} retry_after={retry_after or '-'}"
            )
            hint = f"（Retry-After={retry_after}）" if retry_after else ""
            raise ServiceConnectionError(
                f"更新内容失败：请求被限流，请稍后重试{hint}{(': ' + err_text[:200]) if err_text else ''}",
                code="rate_limited",
            ) from None
        elif response.status_code == 404:
            logger.error("更新 API 端点不存在，可能服务未正确启动")
            raise ServiceUnavailableError(
                "更新接口不可用（/api/update 未找到）。请确认 Web UI 服务已启动且版本匹配。",
                code="endpoint_not_found",
            )
        elif 500 <= response.status_code <= 599:
            err_text = (response.text or "").strip()
            logger.error(f"更新内容失败（服务端错误）HTTP {response.status_code}")
            raise ServiceConnectionError(
                f"更新内容失败：服务端错误（HTTP {response.status_code}）{(': ' + err_text[:200]) if err_text else ''}",
                code="server_error",
            ) from None
        else:
            err_text = (response.text or "").strip()
            logger.error(f"更新内容失败，HTTP 状态码: {response.status_code}")
            raise ServiceConnectionError(
                f"更新内容失败，状态码: {response.status_code}{(': ' + err_text[:200]) if err_text else ''}",
                code="unexpected_status",
            ) from None

    except httpx.TimeoutException:
        logger.error(f"更新内容超时 ({config.timeout}秒)", exc_info=True)
        raise ServiceTimeoutError(
            "更新内容超时，请检查网络连接或稍后重试", code="timeout"
        ) from None
    except httpx.ConnectError:
        logger.error(f"无法连接到 Web 服务: {url}", exc_info=True)
        raise ServiceUnavailableError(
            "无法连接到 Web UI 服务，请确认服务正在运行，并检查地址/端口（如 network_security.bind_interface、web_ui.port 或 VS Code 的 serverUrl 设置）。",
            code="connection_refused",
        ) from None
    except httpx.HTTPError as e:
        logger.error(f"更新内容时网络请求失败: {e}", exc_info=True)
        raise ServiceConnectionError(f"更新内容失败: {e}", code="request_failed") from e
    except (
        ServiceConnectionError,
        ServiceTimeoutError,
        ServiceUnavailableError,
        ValidationError,
    ):
        raise
    except Exception as e:
        logger.error(f"更新内容时出现未知错误: {e}", exc_info=True)
        raise ServiceConnectionError(f"更新 Web 内容失败: {e}", code="unknown") from e


async def ensure_web_ui_running(
    config: WebUIConfig,
    client: Any | None = None,
) -> None:
    """检查并自动启动 Web UI 服务（异步）。

    ``client`` 允许 ``interactive_feedback`` 复用本次调用已取出的
    AsyncClient，避免健康检查和后续 POST /api/tasks 分别做一次
    singleton lookup；未传入时保持历史行为。

    ``/api/health`` 的响应必须是本服务的（见 ``_is_this_web_ui``）才算“已经在运行”；
    别的程序占着端口并回 200 时走启动流程，``start_web_service`` 发现端口被占用后
    抛 ``port_in_use``，而不是把任务发给那个程序。

    已在运行的 Web UI 比本 MCP 服务旧、在本机、又没有任何任务时，会被停掉并换成当前版本
    （``_replace_older_web_ui``）。``web_ui.replace_older_web_ui`` 为 false 时不换：继续复用它，
    并提醒一次。

    端口上没有监听进程时不发 HTTP 健康检查，直接尝试启动 Web UI，避免 httpx 对
    “连接被拒绝”的多轮重试拖长冷启动等待。
    """
    try:
        if await asyncio.to_thread(is_web_service_running, config.host, config.port):
            health_client = client
            if (
                health_client is None
                or getattr(health_client, "is_closed", False) is True
            ):
                health_client = get_async_client(config)
            response = await health_client.get(
                f"{get_target_base_url(config.host, config.port)}/api/health",
                timeout=2,
            )
            if _is_this_web_ui(response, config, warn_about_version=False):
                theirs = _reported_version(response)
                outcome = "kept"
                if _is_older_than_this_process(theirs):
                    if config.replace_older_web_ui:
                        outcome = await asyncio.to_thread(
                            _replace_older_web_ui, config, cast(str, theirs)
                        )
                    else:
                        outcome = "off"
                if outcome == "busy":
                    _warn_if_other_version(config, theirs, kept=_REPLACE_BUSY)
                elif outcome == "off":
                    _warn_if_other_version(config, theirs, kept=_REPLACE_OFF)
                elif outcome == "kept":
                    _warn_if_other_version(config, theirs)
                if outcome != "replaced":
                    logger.debug("Web UI 已经在运行")
                    keep_web_ui_lease(config)
                    return
    except Exception as e:
        logger.debug(f"Web UI 健康检查失败，将尝试启动: {e}", exc_info=True)

    logger.info("Web UI 未运行，正在启动...")
    script_dir = Path(__file__).resolve().parent
    await asyncio.to_thread(start_web_service, config, script_dir)
    keep_web_ui_lease(config)


def cleanup_http_clients() -> None:
    """关闭同步和异步 HTTP 客户端（供 ``server.cleanup_services`` 调用）。

    同步客户端的 ``close()`` 失败只记 DEBUG，不打断后面的异步客户端清理。
    """
    global _sync_client, _async_client, _async_client_loop
    with _http_client_lock:
        try:
            if _sync_client is not None and not _sync_client.is_closed:
                _sync_client.close()
        except Exception as e:
            logger.debug(
                "cleanup_http_clients _sync_client.close() raised "
                "(suppressed to keep cleanup chain intact; FD may leak): "
                f"{type(e).__name__}: {e}"
            )
        _sync_client = None
        old_async = _async_client
        old_async_loop = _async_client_loop
        _async_client = None
        _async_client_loop = None
    _close_async_client_best_effort(old_async, old_async_loop)
