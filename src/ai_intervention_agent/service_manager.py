"""Web 服务编排层 - 进程生命周期管理、HTTP 客户端、Web UI 启动与健康检查。

R25.2 性能注解：``httpx`` 的顶级导入被推迟到使用点
====================================================

``import httpx`` 在 macOS M1 / Python 3.11 上 cold-start 实测 ~55 ms（含 ``httpcore``
+ ``h11`` + ``rfc3986`` + ``anyio`` 整套传输层 + 状态机 + 异步 backend）。本模块在
MCP 主进程启动期就被 ``server.py`` 顶层 import，意味着这 55 ms 是**每个 MCP 进程冷
启动**都要付的固定代价——但 MCP 主进程在收到首个客户端请求前其实并不需要 httpx，所有
真正的 HTTP I/O 都发生在 ``interactive_feedback`` 工具被调用之后。

R25.2 把 ``import httpx`` 从模块顶层移到使用点（``get_async_client`` /
``get_sync_client`` / ``health_check_service`` / ``update_web_content``），让 MCP
主进程的 cold-start 提前 ~55 ms 完成 ``mcp.run(transport="stdio")`` 监听就绪，
首个工具调用一次性吃掉这 55 ms（``sys.modules`` cache 命中后续调用），整体
观感是「IDE 看到 MCP server ready 早 55 ms，第一次调用慢 55 ms，后续都不变」。

类型注解通过 ``from __future__ import annotations`` 转成 PEP 563 lazy strings，
``if TYPE_CHECKING: import httpx`` 让 ty / mypy 等静态检查器仍能解析 ``httpx.AsyncClient``
等符号；运行时 ``httpx`` 仅在使用点的函数体内导入，``sys.modules['httpx']`` 在 MCP
主进程**完全没**调用过 HTTP 时维持 unset 状态（可由
``tests/test_lazy_httpx_r25_2.py::test_module_top_import_does_not_load_httpx`` 验证）。

参考：R23.2（lazy ``psutil`` 同样思路，省 8 ms）、R23.3（lazy ``flasgger.Swagger``，省 75 ms）。
"""

from __future__ import annotations

import asyncio
import atexit
import contextlib
import functools
import os
import signal
import socket
import subprocess
import sys
import threading
import time
from collections.abc import Callable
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

logger = EnhancedLogger(__name__)


NOTIFICATION_AVAILABLE: bool = False
_notification_initialized: bool = False
_notification_manager_singleton: Any = None
_initialize_notification_system_fn: Any = None


def _ensure_notification_system_loaded() -> tuple[Any, Any]:
    """首次调用时加载 ``notification_manager`` + ``notification_providers``，幂等。

    Returns:
        ``(notification_manager_singleton, initialize_notification_system_fn)``，
        加载失败时返回 ``(None, None)``。

    **R325 修复 (cycle-34 #E, R324 follow-up)**: 原来用 ``_notification_
    initialized`` flag 控制 short-circuit, 这要求测试必须同时 patch
    ``_notification_initialized=True`` + ``_notification_manager_singleton``
    才能 mock 成功。如果测试只 patch attribute 漏 patch flag, lazy load 会
    覆盖 attribute mock (与 R324 web_ui_routes 同源问题)。

    修复策略 (与 R324 对齐): **per-attribute null check** — 任一 attribute
    已 non-None 就跳过对应赋值, mock 永远不会被 lazy import 覆盖。
    ``_notification_initialized`` flag 保留为 fast-path 入口, 但不再是 mock
    safety 的唯一防线。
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
            f"环境变量 {env_name}={raw!r} 不是合法整数，忽略 override（fallback 到 config.toml）"
        )
        return None
    if not (lo <= value <= hi):
        logger.warning(
            f"环境变量 {env_name}={value} 超出合法范围 [{lo}, {hi}]，忽略 override"
        )
        return None
    return value


def _close_async_client_best_effort(
    client: httpx.AsyncClient | None,
    owner_loop: asyncio.AbstractEventLoop | None = None,
) -> None:
    """尽力关闭异步 HTTP 客户端的连接池。

    R25.2: ``client`` 为 ``None`` 时（典型 cold-start：MCP 进程从未调用过 HTTP）直接
    返回，避免触发 httpx 模块加载——``client`` 不为 None 意味着调用方早已通过
    ``get_async_client`` 把 httpx 导入过（``sys.modules`` 命中），此时调用 ``client.is_closed``
    与 ``client.aclose()`` 都不会重复加载。

    R766: 连接属于创建 client 的事件循环（``owner_loop``）。配置热重载回调在文件
    监听线程里执行，此前直接 ``asyncio.run(client.aclose())``——transport 在别的线程
    被关掉，拥有它的循环却没有被唤醒，正阻塞在 SSE 读上的 ``_sse_listener`` 要等到
    循环因别的事件醒来（最长一个 30 s 轮询周期）才发现连接已断，期间提交的反馈
    会因为任务被清理而丢失。``owner_loop`` 仍在运行时，把 ``aclose()`` 交给它
    自己执行（``run_coroutine_threadsafe`` 会唤醒循环）。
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

    **R118**：原两条 ``except Exception: pass`` 把 cache invalidation
    与 http-client teardown 的失败完全静默——这是配置热重载链路上**唯一**
    把"新 config 写入" 推到 "运行时实际生效"的入口：

    - 第一段失败 → ``_config_cache`` 仍指向旧 config，``get_config()``
      返回 stale 值，热重载等于失效；
    - 第二段失败 → ``_sync_client`` / ``_async_client`` 没被 close，
      新请求继续走老 client（老 base_url / 老 timeout / 老 headers），
      连接池资源也累积泄漏。

    两种故障都没有任何日志信号，运维 / 维护者只能靠"用户 reload 后行为
    没变"来反推。R118 跟 R114 / R117 同 spirit：保持 try/except（不让
    callback 异常扩散给 ``ConfigManager`` 注册中心），但加 debug 级日志。

    与项目 "fail-loud, no silent skips" 政策（cf. R107-R110 系列）一致。
    """
    global _async_client, _async_client_loop, _sync_client, _config_cache_generation
    try:
        with _config_cache_lock:
            _config_cache["config"] = None
            _config_cache["timestamp"] = 0
            _config_cache_generation += 1
    except Exception as e:
        logger.debug(
            "[R118] _invalidate_runtime_caches_on_config_change "
            f"_config_cache_lock 段失败 (heat reload 可能不生效): "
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
            "[R118] _invalidate_runtime_caches_on_config_change "
            f"_http_client_lock 段失败 (新请求可能仍走老 client，连接池泄漏): "
            f"{type(e).__name__}: {e}",
            exc_info=True,
        )


def reset_config_cache_for_testing() -> None:
    """R352 (cycle-39 #C2) · **Test-only**: 清空 ``_config_cache`` + bump
    generation, 让下次 ``get_config()`` 重新从 disk 加载。

    与 R352 其他 reset helper 同源 — 给 TTL-bound 进程级 cache 暴露测试
    隔离 API。

    注意: 不同于 ``_invalidate_runtime_caches_on_config_change()`` (生产
    路径的 callback), 本函数**只**清 config cache, 不动 HTTP client (因
    为后者关闭后会增加测试 fixture 复杂度)。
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

    只访问本机的 Web UI，所以 ``trust_env=False``：不读 ``HTTP_PROXY`` 之类的环境代理
    （httpx 不会自动绕过 localhost）。传了 ``transport`` 时 httpx 本来就不读，写明是为了
    不依赖这条实现细节（R782）。

    R25.2: ``import httpx`` 在函数体首行，首次调用时触发 ~55 ms 加载并写入
    ``sys.modules``，后续调用走 cache 几乎零成本；MCP 主进程在收到首个工具调用
    前完全不会进入此函数，故 cold-start 不付这 55 ms。

    R893: ``verify=False``：这个客户端只请求 ``server_config.get_target_base_url`` 给出的
    地址，那是写死的 ``http://`` 本机回环，用不到 TLS。httpx 默认会为每个传输建一个装载
    CA 证书包的 SSL 上下文（实测两个客户端合计约 3.2 MiB，异步客户端首次约 12 ms）；这样
    改了之后约 1.5 MiB、8 ms。以后要是让它去请求 ``https://`` 地址，要先去掉这里的
    ``verify=False``。
    """
    import httpx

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
                )
                try:
                    _async_client_loop = asyncio.get_running_loop()
                except RuntimeError:
                    _async_client_loop = None
                _async_client = client
    return client


def get_sync_client(config: WebUIConfig) -> httpx.Client:
    """获取（或创建）模块级同步 HTTP 客户端。

    R25.2: 与 ``get_async_client`` 同样的延迟加载策略——首次调用付 55 ms，
    后续命中 ``sys.modules`` cache。

    R893: 同 ``get_async_client``，只请求 ``http://`` 本机回环，``verify=False``（首次
    建客户端约 2.9 ms → 0.13 ms）。
    """
    import httpx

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
                )
                _sync_client = client
    return client


def create_http_session(config: WebUIConfig) -> httpx.Client:
    """向后兼容：返回同步 httpx.Client。

    R25.2: 实际加载延迟到 ``get_sync_client``。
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


def _warn_if_other_version(config: WebUIConfig, theirs: object) -> None:
    """连上的 Web UI 与本 MCP 进程不是同一个版本时，提醒一次，不拒绝。

    多个 IDE 窗口共用一个 Web UI，升级之后旧窗口起的 Web UI 可能还在跑；
    这种组合一直能用，所以只提醒。任何一边读不到版本号就不比较
    （老版本的 ``/api/health`` 没有 ``version``）。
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
        "它是另一个 MCP 进程（或升级前的进程）启动的，这里继续复用它，"
        "新版本带来的功能可能还没生效。要换成当前版本：先停掉旧的 Web UI 进程"
        f"（lsof -nP -iTCP:{config.port} -sTCP:LISTEN 找到它），"
        "或者把 web_ui.port 换成别的端口",
    )


def _is_this_web_ui(response: Any, config: WebUIConfig) -> bool:
    """``GET /api/health`` 的响应是不是本服务的：HTTP 200 且 JSON ``status == "ok"``。

    只看 200 不够：别的程序占着这个端口时（8080 上常见的前端开发服务器对任何路径
    都回 200 加一页 HTML），会被当成已经在运行的 Web UI，既不启动 Web UI，也看不到
    “端口被占用”的提示，任务却发给了那个程序。本服务的每个版本都回
    ``{"status": "ok"}``，认这个形状不会误伤任何已能正常工作的组合。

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
    _warn_if_other_version(config, body.get("version"))
    return True


def health_check_service(config: WebUIConfig) -> bool:
    """HTTP /api/health 检查，验证服务是否正常。

    “正常”指 HTTP 200 且响应是本服务的 ``{"status": "ok", ...}``，见
    ``_is_this_web_ui``；别的程序占着端口并回 200 不算。

    R25.2: ``except httpx.HTTPError`` 在函数体内引用 ``httpx``，但走到这一步前
    ``create_http_session(config)`` 必然已通过 ``get_sync_client`` 把 httpx 加载好
    并写入 ``sys.modules``——异常处理器读取 ``httpx.HTTPError`` 时模块全局命名空间
    走 LEGB 查询，``httpx`` 是模块级名（来自 ``TYPE_CHECKING`` block 在运行期不存在），
    所以这里需要再次本地 import 把 ``httpx`` 引入函数局部命名空间。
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
    """R905：登记一个在 ``ServiceManager.cleanup_all`` 终止任何服务进程**之前**运行的回调。

    ``cleanup_all`` 是 atexit、``server.cleanup_services``（Ctrl-C、异常重试）以及管理器自己
    的信号处理（它在主线程创建时才装得上）共同经过的一步。需要在 Web UI 还活着的时候做点事
    （关掉本进程还在等的任务）的模块把回调挂在这里，不用各自去抢 atexit 的先后顺序。
    同一个回调只登记一次。
    """
    if hook not in _pre_shutdown_hooks:
        _pre_shutdown_hooks.append(hook)


def unregister_pre_shutdown_hook(hook: Callable[[], None]) -> None:
    """R905：``register_pre_shutdown_hook`` 的反操作；回调没登记过就什么也不做。"""
    if hook in _pre_shutdown_hooks:
        _pre_shutdown_hooks.remove(hook)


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

        with self._lock:
            processes_to_cleanup = list(self._processes.items())

        if not processes_to_cleanup:
            logger.debug("没有需要清理的进程")
        else:
            logger.info("开始清理所有服务进程...")
        cleanup_errors = []

        for name, _ in processes_to_cleanup:
            try:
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
    """CR#16 F-5：清空 ``get_web_ui_config()`` 的 TTL 缓存（public helper）。

    用途
    ----
    * **测试**：单测里改了 env 或 config 后想立刻看到新值，调一次本函数比
      reach 到 ``_config_cache`` private dict 更稳——后者一旦改 shape
      （比如加新字段），所有测试都得改；
    * **运行时**：custom hot-reload flow / 外部脚本写完 config.toml 后
      想强制 next call 重读，比起 ``_invalidate_runtime_caches_on_config_change``
      副作用面更小（不重置 http client / 不 ``_config_cache_generation += 1``，
      只是让下一次 ``get_web_ui_config()`` cache miss 重新 load）。

    线程安全：仍走 ``_config_cache_lock``——与 ``get_web_ui_config()``
    的写路径一致，绝不和并发读者打架。

    向后兼容
    ----
    本函数不替换 ``_invalidate_runtime_caches_on_config_change``；它是更
    窄的工具，只动 web_ui config cache 一项。需要清空 http client / 触发
    generation bump 时仍调原 helper。
    """
    with _config_cache_lock:
        _config_cache["config"] = None
        _config_cache["timestamp"] = 0.0


def get_web_ui_config() -> tuple[WebUIConfig, int]:
    """加载 Web UI 配置（带 10s TTL 缓存），返回 (WebUIConfig, auto_resubmit_timeout)。

    并发模型：cache fetch 与 cache write 都在 ``_config_cache_lock`` 内，
    但 load（含 toml 读 + Pydantic 校验）刻意不在锁内，避免 IO 阻塞所有
    并发读。代价：两个 cache miss 的 thread 同时 load 时只是各 load 一次
    （结果一致，最后写入谁都行），但要防一种更隐蔽的 race：

    T1: cache miss → 拿到 ``gen_at_start = G``
    T1: 释放锁，开始 load（耗时 IO）
    T2: ``_invalidate_runtime_caches_on_config_change`` 触发（如 config.toml
        被外部编辑），cache 清空 + ``_config_cache_generation`` += 1（→ G+1）
    T1: load 完毕（用的是新文件 *或* 旧文件，看 OS 调度），尝试写回缓存

    如果 T1 用的是旧文件值，又写回缓存，则 T3 读取时拿到 stale value——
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
        # ``bind_interface``，所以 ``web_ui.host`` 实际上不起作用 —— 想改监听地址，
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
            f"Web UI 配置加载成功: {host}:{port}, 自动重调超时: {auto_resubmit_timeout}秒"
        )
        return result
    except (ValueError, TypeError) as e:
        logger.error(f"配置参数错误: {e}", exc_info=True)
        raise ValueError(f"Web UI 配置错误: {e}") from e
    except Exception as e:
        logger.error(f"配置文件加载失败: {e}", exc_info=True)
        raise ValueError(f"Web UI 配置加载失败: {e}") from e


def _web_ui_child_env() -> dict[str, str]:
    """Web UI 子进程的环境：继承当前环境，标准输出 / 错误固定成 UTF-8 且不会抛编码异常（R786）。

    子进程的 stdout 是 ``DEVNULL``、stderr 是 UTF-8 的日志文件，但 Python 并不看这些：
    ``sys.stdout`` 的编码取自本机语言环境——Windows 上重定向后是 ANSI 代码页（cp1252、
    cp936 ……），``LANG=C`` 的容器里是 ASCII——错误处理是 ``strict``。子进程启动时的中文和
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
        # 每次重启 Web UI 都会再撞上同一个只读目录：只在第一次警告（R1054）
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


def _is_port_available(host: str, port: int) -> bool:
    """检测 ``(host, port)`` 是否可被 bind（pre-flight check）。

    why：
        ``start_web_service`` 历史上靠 15s health-check loop 间接发现
        端口冲突——如果用户的 8080 已被另一个进程占用，子进程会立刻
        因 ``OSError: [Errno 48] Address already in use`` 退出，但调用
        方要等满 ``max_wait = 15s`` 才看到 ``ServiceTimeoutError``，错
        误码也是不太精确的 ``"start_timeout"`` —— 用户搞不清是端口冲突
        还是 Flask 启动慢，文档里的 troubleshooting 章节专门写过这条。

        Pre-flight ``socket.bind`` 在子进程启动前先验证端口可用，命中
        EADDRINUSE 时立刻报 ``port_in_use``、错误码精确、用户体验
        从"等 15s 然后看 timeout"变成"立刻收到端口被占的明确提示"。

    TOCTOU 说明：
        bind 后立刻关闭再交给子进程 bind，存在窗口被别的进程抢占的
        race，但这个 race 在用户实际场景几乎不存在（用户常态是"我
        前一个 Web UI 还在跑"，不是"我此刻刻意起两个互相竞争的
        binding"）。即使发生，子进程依然会 fail-fast 抛 OSError，
        然后 ``except Exception`` 分支会兜底转成 ``start_failed``，
        没有比 pre-flight 之前更糟。

    返回：
        ``True``：端口可用；``False``：端口被占用 / 不可绑定（权限不足、
        非法 host 等）。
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


def start_web_service(config: WebUIConfig, script_dir: Path) -> None:
    """启动 Flask Web UI 子进程，含健康检查。

    进程内串行：几个 ``interactive_feedback`` 同时冷启动时，只有第一个会起子进程，
    其余等它起完，在锁里重新判断服务是否已在运行，不重复起、也不会因为撞上别的线程
    的端口探测而误报 ``port_in_use``。

    等待健康检查期间子进程退出了（导入出错、端口在预检之后被抢走……）就不再等满 15 秒：
    先再查一次健康（另一个 MCP 进程的 Web UI 可能已经在应答），仍不通就抛
    ``ServiceUnavailableError(code="process_exited")``，消息写明退出码和日志文件。
    """
    with _web_service_start_lock:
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
            "详见 docs/troubleshooting.md#1。"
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

    R25.2: 函数体首行 ``import httpx`` 把 httpx 引入函数局部命名空间，
    保证后续 ``except httpx.TimeoutException / ConnectError / HTTPError`` 可以
    解析符号；首次调用与首个 interactive_feedback 工具调用同步发生，付一次性 ~55 ms。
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

    R888：先做一次 TCP 预检（``health_check_service`` 同款），端口上没有任何进程在
    听就不发 HTTP 探测，直接去启动。``get_async_client`` 的传输层带
    ``retries=max_retries``，对“连接被拒绝”httpcore 按固定退避（0 / 0.5 / 1.0 s）
    重试，默认 3 次共白等 1.5 s；而真正起 Web UI 子进程到能连只要约 0.2 s，所以
    冷启动后的第一次调用要 2.0 s 才看得到页面，预检后是 0.5 s 左右。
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
            if _is_this_web_ui(response, config):
                logger.debug("Web UI 已经在运行")
                return
    except Exception as e:
        logger.debug(f"Web UI 健康检查失败，将尝试启动: {e}", exc_info=True)

    logger.info("Web UI 未运行，正在启动...")
    script_dir = Path(__file__).resolve().parent
    await asyncio.to_thread(start_web_service, config, script_dir)


def cleanup_http_clients() -> None:
    """清理 HTTP 客户端（供 server.cleanup_services 调用）。

    **R118**：原 ``except Exception: pass`` 把 ``_sync_client.close()``
    异常完全静默——这是 ``server.cleanup_services()`` 路径上**唯一**
    清理同步 HTTP client 连接池的入口，静默失败意味着 TCP socket /
    keep-alive 连接 / HTTP/2 stream 状态有可能泄漏却没有任何信号
    （症状：进程退出后 FD 仍未释放、kernel TIME_WAIT 堆积）。

    与 R117 ``BarkNotificationProvider.close()`` 同一 spirit：保持
    try/except 不让异常打断 cleanup chain（异步 client 还要继续清），
    但 debug 日志便于排查 "为什么我的 ai-intervention-agent 进程退出
    后 FD 不释放"。
    """
    global _sync_client, _async_client, _async_client_loop
    with _http_client_lock:
        try:
            if _sync_client is not None and not _sync_client.is_closed:
                _sync_client.close()
        except Exception as e:
            logger.debug(
                "[R118] cleanup_http_clients _sync_client.close() raised "
                "(suppressed to keep cleanup chain intact; FD may leak): "
                f"{type(e).__name__}: {e}"
            )
        _sync_client = None
        old_async = _async_client
        old_async_loop = _async_client_loop
        _async_client = None
        _async_client_loop = None
    _close_async_client_best_effort(old_async, old_async_loop)
