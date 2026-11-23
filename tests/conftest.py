"""pytest 全局测试配置。

套件须离线可重复，且不读写 ``~/.config/ai-intervention-agent/``。
环境变量 ``AI_INTERVENTION_AGENT_CONFIG_FILE`` 指向本会话临时 ``config.toml``；
``find_config_file()`` 优先读该变量。``TemporaryDirectory`` 挂在模块全局，整段会话不提前清理。
若变量指向非临时路径，``pytest_configure`` 以 ``UsageError`` 退出。
"""

from __future__ import annotations

import atexit
import functools
import gc
import logging
import os
import re
import shutil
import socketserver
import subprocess
import sys
import tempfile
import textwrap
from collections.abc import Callable
from pathlib import Path
from unittest.mock import NonCallableMock

# 将 ``<repo>/src`` 加入 ``sys.path[0]``，无需 ``pip install -e .`` 即可 import 包；已存在则跳过。
_REPO_ROOT_CONFTEST = Path(__file__).resolve().parent.parent
_SRC_ROOT_CONFTEST = _REPO_ROOT_CONFTEST / "src"
if _SRC_ROOT_CONFTEST.is_dir() and str(_SRC_ROOT_CONFTEST) not in sys.path:
    sys.path.insert(0, str(_SRC_ROOT_CONFTEST))

# pytest 仅在测试运行时可用；conftest.py 只会被 pytest 加载
import pytest

# 会话级临时目录（pytest 退出时清理）
_TEST_TMP_PREFIX = "ai-intervention-agent-pytest-"
_TEST_TMP_DIR = tempfile.TemporaryDirectory(
    prefix=_TEST_TMP_PREFIX, ignore_cleanup_errors=True
)
# 显式 ``atexit`` 清理，避免 ``-X dev`` 下 ``TemporaryDirectory`` 终结器的 ResourceWarning。
# 本回调导入时即登记，早于产品退出钩子，故会话内仍可读写该目录。
atexit.register(_TEST_TMP_DIR.cleanup)
_TEST_CONFIG_PATH = Path(_TEST_TMP_DIR.name) / "config.toml"
# 全局 TaskQueue 单例的快照文件。生产路径是 <包目录>/data/tasks.json，而
# ``get_task_queue()`` 构造时会从它恢复任务、之后每次变更都写回；测试若直接
# 用它，会把夹具任务留在开发者的真实快照里，并且让同一台机器上下一次的测试 /
# 服务启动读到"幽灵任务"。每个 xdist worker 各有自己的临时目录，所以也不会
# 互相覆盖。
_TEST_TASKS_PATH = Path(_TEST_TMP_DIR.name) / "data" / "tasks.json"

_CONFIG_ENV = "AI_INTERVENTION_AGENT_CONFIG_FILE"
# ``tempfile`` 给 ``prefix`` 补 8 个 [a-z0-9_] 随机字符
_SESSION_DIR_NAME = re.compile(re.escape(_TEST_TMP_PREFIX) + r"[a-z0-9_]{8}")


def _is_path_in_a_pytest_session_dir(raw: str) -> bool:
    """``raw`` 落在某个 pytest 会话（本进程或别的进程）建出来的临时目录里。"""
    return any(_SESSION_DIR_NAME.fullmatch(part) for part in Path(raw).parts)


def _temporary_roots() -> list[Path]:
    """算作“临时目录”的几个根：解释器自己的 ``tempfile.gettempdir()``，加上 POSIX 上约定的 ``/tmp``、``/var/tmp``。"""
    candidates = [tempfile.gettempdir()]
    if os.name != "nt":
        candidates += ["/tmp", "/var/tmp"]
    roots: list[Path] = []
    for candidate in candidates:
        try:
            roots.append(Path(candidate).resolve())
        except (OSError, RuntimeError, ValueError):
            continue
    return roots


def _is_in_a_temporary_directory(raw: str) -> bool:
    """解析 ``raw`` 后判断是否落在系统临时目录树下；解析失败视为不在。

    须先 ``resolve``，避免 ``..``、符号链接或前缀撞名绕过。
    """
    if "\0" in raw:
        return False
    try:
        path = Path(raw).expanduser().resolve()
    except (OSError, RuntimeError, ValueError):
        return False
    return any(root == path or root in path.parents for root in _temporary_roots())


def pytest_configure() -> None:
    """``AI_INTERVENTION_AGENT_CONFIG_FILE`` 指向非临时路径时拒绝收集。

    否则套件会在用户真实配置上跑：每用例 ``reload`` 且保存类用例会写盘。空值视为未设置。
    """
    raw = os.environ.get(_CONFIG_ENV, "")
    if raw and not _is_in_a_temporary_directory(raw):
        raise pytest.UsageError(
            f"{_CONFIG_ENV}={raw!r} 指向临时目录之外。测试会读写这个配置文件"
            "（保存设置、轮换 token、改通知配置……），不应该在真实配置上跑。"
            "请 unset 这个变量（测试会自己建一份临时配置），或者把它指到临时目录里。"
        )


# 仅当外部未显式指定时才注入，方便本地/CI 自定义。
# 但 pytest-xdist 的主进程也会导入本文件、并把自己的临时路径写进环境变量，worker 继承
# 之后若把它当成"外部显式指定"，所有 worker 就共用主进程目录里的同一份 config.toml：
# ``_is_managed_tmp_config`` 对 worker 自己的临时目录不成立，每个用例前的"重置为默认"
# 随之变成空操作，一个 worker 里写配置的用例（轮换 token、改通知设置……）会漏进另一个
# worker 里正在读配置的用例。别的 pytest 会话留下的路径不是显式指定，每个进程用自己的。
_inherited_config = os.environ.get(_CONFIG_ENV)
if not _inherited_config or _is_path_in_a_pytest_session_dir(_inherited_config):
    os.environ[_CONFIG_ENV] = str(_TEST_CONFIG_PATH)


def _project_root() -> Path:
    return Path(__file__).resolve().parent.parent


def _default_config_template() -> Path:
    """返回仓库随附的 ``config.toml.default`` 路径。"""
    return _project_root() / "config.toml.default"


def _active_config_path() -> Path:
    # 允许外部覆盖，但避免对外部路径做破坏性写入
    raw = os.environ.get(_CONFIG_ENV, str(_TEST_CONFIG_PATH))
    return Path(raw).expanduser().resolve()


def _is_managed_tmp_config(path: Path) -> bool:
    try:
        tmp_root = Path(_TEST_TMP_DIR.name).resolve()
        return tmp_root == path.parent or tmp_root in path.parents
    except Exception:
        return False


def _reset_config_file_to_default(path: Path) -> None:
    """将测试配置文件重置为默认模板（仅对本 conftest 管理的临时路径生效）"""
    if not _is_managed_tmp_config(path):
        return

    path.parent.mkdir(parents=True, exist_ok=True)
    template = _default_config_template()
    if template.exists():
        shutil.copy2(template, path)
    else:
        # 极端兜底：模板丢失时写一份空文件（合法的空 TOML），仍保证文件存在
        path.write_text("", encoding="utf-8")


# 确保 pytest 会话开始前就有一份“默认配置”，避免首次加载走到用户目录
_reset_config_file_to_default(_active_config_path())


def _remove_loguru_sinks() -> None:
    """移除 loguru 的全部 sink，包括 ``enhanced_logging`` 在模块顶层登记的 stderr sink。"""
    try:
        # 触发 enhanced_logging 加载（确保 sink 已注册），然后再 remove。
        from loguru import logger as _loguru_logger

        import ai_intervention_agent.enhanced_logging as enhanced_logging  # noqa: F401

        _loguru_logger.remove()
    except Exception:
        # 静默 fallback：测试运行不应被日志静音失败拖垮
        pass


@pytest.fixture(scope="session", autouse=True)
def _silence_loguru_sinks_during_tests():
    """会话级移除 loguru 的 stderr sink，稳定 pytest 终端输出。

    loguru 经 ``sys.__stderr__`` 写出且 5 秒去重，会使 retry 类 WARNING 是否出现在终端取决于用例顺序。
    ``assertLogs`` 仍抓 stdlib 记录。会话结束时再移除一次：重载过 ``enhanced_logging`` 的用例会让模块
    顶层重新登记 sink；留着它，退出回调（如 ``ServiceManager.cleanup_all``）的 DEBUG / INFO 行就会
    在个别 xdist worker 里打到终端上。
    """
    _remove_loguru_sinks()
    yield
    _remove_loguru_sinks()


def _ignoring_dropped_connections(original: Callable[..., None]) -> Callable[..., None]:
    """``socketserver.BaseServer.handle_error`` 的替身：对端断开了连接就不打印，其余照旧交给 ``original``。"""

    @functools.wraps(original)
    def handle_error(
        self: socketserver.BaseServer, request: object, client_address: object
    ) -> None:
        if isinstance(sys.exc_info()[1], ConnectionError):
            return
        original(self, request, client_address)

    return handle_error


@pytest.fixture(scope="session", autouse=True)
def _test_servers_ignore_a_client_that_disconnects():
    """测试里的 HTTP 服务不为“对端断开”打印 traceback。

    测试里的客户端或子进程退出时，会重置它的连接。标准库的服务器随后在处理线程里把 traceback 打到
    ``sys.stderr``。这个线程常在用例结束之后才跑；有一次门禁里这次打印以 ``Bad file descriptor`` 失败，
    pytest 把死掉的线程记成了正在收尾的那个用例的错误。断开不是服务器的错，不打印；别的异常照旧打印。
    """
    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(
            socketserver.BaseServer,
            "handle_error",
            _ignoring_dropped_connections(socketserver.BaseServer.handle_error),
        )
        yield


def forget_fake_service_processes() -> int:
    """从各 ``ServiceManager`` 实例中移除 ``unittest.mock`` 假进程，返回移除个数。

    假进程的 ``poll()`` 为 None 时退出清理会连 127.0.0.1:8080 最多等 10 秒，拖慢 xdist worker。
    真 ``subprocess.Popen`` 不动。按类名匹配，避免 ``reload`` 后的旧类对象漏判。
    """
    forgotten = 0
    for candidate in gc.get_objects():
        kind = type(candidate)
        if (
            kind.__name__ != "ServiceManager"
            or kind.__module__ != "ai_intervention_agent.service_manager"
        ):
            continue
        processes = getattr(candidate, "_processes", None)
        if not isinstance(processes, dict):
            continue
        fake = [
            name
            for name, info in processes.items()
            if isinstance(info, dict)
            and isinstance(info.get("process"), NonCallableMock)
        ]
        for name in fake:
            del processes[name]
        forgotten += len(fake)
    return forgotten


@pytest.fixture(scope="session", autouse=True)
def _service_manager_forgets_fake_processes_at_the_end():
    """会话结束时调用 :func:`forget_fake_service_processes`。"""
    yield
    forget_fake_service_processes()


def reset_log_duplicate_windows() -> None:
    """清空所有包内模块级 ``EnhancedLogger`` 的重复日志窗口和 ``warning_once`` 的记录。"""
    for name, loaded in list(sys.modules.items()):
        if not name.startswith("ai_intervention_agent"):
            continue
        namespace = getattr(loaded, "__dict__", None)
        if not isinstance(namespace, dict):
            continue
        for attribute in ("logger", "enhanced_logger"):
            candidate = namespace.get(attribute)
            # 按类名而不是 isinstance 判断：有用例会 reload enhanced_logging，
            # 之前创建的 logger 属于旧的 EnhancedLogger 类。
            if type(candidate).__name__ != "EnhancedLogger":
                continue
            with candidate.deduplicator.lock:
                candidate.deduplicator.cache.clear()
            # ``warning_once`` 记录进程级；不清则后跑用例可能收不到 WARN。
            once_lock = getattr(candidate, "_once_lock", None)
            once_causes = getattr(candidate, "_once_causes", None)
            if once_lock is not None and once_causes is not None:
                with once_lock:
                    once_causes.clear()


@pytest.fixture(autouse=True)
def _reset_log_duplicate_window():
    """每个用例都从空的重复日志窗口开始。

    ``EnhancedLogger`` 在 5 秒内丢弃相同的消息，窗口随 logger 实例存在于整个
    进程。先跑的用例发过某条警告，后跑的 ``assertLogs`` 就什么也收不到，
    用例是否通过取决于执行顺序。
    """
    reset_log_duplicate_windows()
    yield


@pytest.fixture(autouse=True)
def _reset_feedback_failure_streak():
    """每用例前后清零 ``interactive_feedback`` 的连续失败计数。

    计数进程级存活，否则先失败的用例会让后跑用例的回复类型错乱。模块未导入则跳过。
    """

    def reset() -> None:
        module = sys.modules.get("ai_intervention_agent.server_feedback")
        # “连续没人回答”计数同样进程级；一并清零。
        for name in (
            "reset_failure_streak_for_testing",
            "reset_unanswered_streak_for_testing",
        ):
            clear = getattr(module, name, None)
            if clear is not None:
                clear()

    reset()
    yield
    reset()


@pytest.fixture(autouse=True)
def _reset_inflight_feedback_tasks():
    """每用例前后清空 ``interactive_feedback`` 的进程级 inflight 任务清单。

    否则 pytest 退出时 ``cleanup_all`` 会对残留任务发真实 HTTP 关闭，可能打到本机 Web UI。
    仅在 ``server_feedback`` 已导入时调用 ``reset_inflight_tasks_for_testing``。
    """

    def reset() -> None:
        module = sys.modules.get("ai_intervention_agent.server_feedback")
        clear = getattr(module, "reset_inflight_tasks_for_testing", None)
        if clear is not None:
            clear()

    reset()
    yield
    reset()


@pytest.fixture(autouse=True)
def _stop_the_lease_renewal_thread():
    """每个用例前后让本进程的租约续期线程停下，且不向 Web UI 发任何请求。

    ``ensure_web_ui_running`` 会起一个后台线程替本进程续租。线程活在进程里，不跟着用例结束；
    留下的线程会在后面的用例里继续发请求（那些用例看到的是被禁用的网络，或者开发者本机的
    Web UI）。模块未导入则跳过。
    """

    def stop() -> None:
        module = sys.modules.get("ai_intervention_agent.service_manager")
        keeper = getattr(module, "_lease_keeper", None)
        if keeper is not None:
            keeper.abandon()

    stop()
    yield
    stop()


@pytest.fixture(autouse=True)
def _forget_what_the_web_ui_checks_noted():
    """每个用例前后清空 Web UI 检查的进程级记忆：已提醒过的问题、已试过换掉旧版的端口。

    两份记录都按 ``(主机, 端口)`` 记，端口号在用例之间会被系统重新分配：上一个用例留下的
    记录会让下一个用例在同一个端口号上少看到一条提醒、或者不再尝试换掉旧版 Web UI。
    模块未导入则跳过。
    """

    def forget() -> None:
        module = sys.modules.get("ai_intervention_agent.service_manager")
        clear = getattr(module, "reset_web_ui_check_memory_for_testing", None)
        if clear is not None:
            clear()

    forget()
    yield
    forget()


@pytest.fixture(autouse=True)
def _server_info_leaves_a_real_web_ui_alone(monkeypatch: pytest.MonkeyPatch):
    """默认把 Web UI 当作离线，避免 ``aiia://server/info`` 打到开发者本机 8080。

    用例若自行 patch ``is_web_service_running`` 则尊重其设定。仅在 ``server`` 模块已导入时生效。
    """
    module = sys.modules.get("ai_intervention_agent.server")
    if module is not None and hasattr(module, "_web_ui_up"):
        real_probe = module.is_web_service_running

        def web_ui_up(host: str, port: int) -> bool:
            probe = module.is_web_service_running
            return bool(probe(host, port)) if probe is not real_probe else False

        monkeypatch.setattr(module, "_web_ui_up", web_ui_up)
    yield


def snapshot_global_log_levels() -> Callable[[], None]:
    """记录 root logger、root 上所有 handler 和 werkzeug 当前的级别，返回还原它们的函数。"""
    root = logging.getLogger()
    werkzeug = logging.getLogger("werkzeug")
    root_level = root.level
    werkzeug_level = werkzeug.level
    handler_levels = [(handler, handler.level) for handler in root.handlers]

    def restore() -> None:
        root.setLevel(root_level)
        werkzeug.setLevel(werkzeug_level)
        for handler, level in handler_levels:
            handler.setLevel(level)

    return restore


_PEAK_MARKER = "PEAK_TRACED_BYTES="


def peak_traced_bytes_in_a_clean_interpreter(
    imports: str,
    build: str,
    measured: str,
    check: str = "",
    *,
    timeout: float = 180.0,
) -> int:
    """在干净子解释器里量 ``measured`` 段的 ``tracemalloc`` 峰值（字节）。

    pytest 进程里残留的 ``ConfigManager`` 定时器、配置监听和队列清理线程会在测量窗口里分配数 MB，
    使小峰值断言随用例顺序抖动。子进程只有主线程，峰值只反映被测代码。

    子进程依次跑 ``imports``、``build``（不计入）、``measured``、``check``；返回 ``measured`` 峰值减基线。
    """
    script = "\n".join(
        [
            textwrap.dedent(imports),
            "import tracemalloc",
            textwrap.dedent(build),
            "tracemalloc.start()",
            "_before = tracemalloc.get_traced_memory()[0]",
            textwrap.dedent(measured),
            "_peak = tracemalloc.get_traced_memory()[1] - _before",
            "tracemalloc.stop()",
            textwrap.dedent(check),
            f"print({_PEAK_MARKER!r} + str(_peak))",
        ]
    )
    done = subprocess.run(
        [sys.executable, "-c", script],
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    assert done.returncode == 0, f"exit {done.returncode}: {done.stderr}"
    reported = [
        line for line in done.stdout.splitlines() if line.startswith(_PEAK_MARKER)
    ]
    assert len(reported) == 1, done.stdout
    return int(reported[0][len(_PEAK_MARKER) :])


@pytest.fixture(autouse=True)
def _restore_global_log_levels():
    """每个用例结束后把全局日志级别还原成开始时的样子。

    ``apply_runtime_log_level``（POST ``/api/system/log-level``）同时改 root
    logger、root 上所有 handler 和 werkzeug 的级别。做完不还原，后面的用例就带着
    INFO 级别跑，连 pytest 自己长期挂在 root 上的 live-log handler 也被放宽了。
    pytest 9.1 起这些 handler 还会直接挂到不向上传播的 logger 上，INFO 记录一经过
    它，pytest 就暂停再恢复输出捕获，把用例里 ``redirect_stdout`` 设的目标换掉。
    """
    restore = snapshot_global_log_levels()
    yield
    restore()


def _redirected_default_persist_path() -> Path:
    return _TEST_TASKS_PATH


@pytest.fixture(scope="session", autouse=True)
def _isolate_task_queue_persist_path():
    """把 TaskQueue 持久化路径重定向到本会话的临时目录。

    ``get_task_queue()`` 默认写在包目录；测试只 patch ``_default_persist_path``，
    持久化逻辑仍走真实代码。须为 session 级：``setUpClass`` 早于 function fixture。
    """
    try:
        import ai_intervention_agent.task_queue_singleton as task_queue_singleton
    except Exception:
        yield
        return

    patcher = pytest.MonkeyPatch()
    patcher.setattr(
        task_queue_singleton,
        "_default_persist_path",
        _redirected_default_persist_path,
        raising=True,
    )
    try:
        yield
    finally:
        patcher.undo()


@pytest.fixture(autouse=True)
def _reassert_task_queue_persist_redirect():
    """每个用例结束后把重定向放回去。

    ``importlib.reload(task_queue_singleton)`` 会重新执行模块体，把
    ``_default_persist_path`` 还原成指向包目录的原版；同一个进程里之后的用例
    再创建单例，就又会读写开发者的真实快照。
    """
    yield
    try:
        import ai_intervention_agent.task_queue_singleton as task_queue_singleton
    except Exception:
        return
    task_queue_singleton._default_persist_path = (  # ty: ignore[invalid-assignment]
        _redirected_default_persist_path
    )
    # ``web_feedback_ui`` 会把单例绑到端口；用例间须清 ``_bound_port``，避免快照路径串用例。
    task_queue_singleton._bound_port = None


@pytest.fixture(autouse=True)
def _isolate_config_and_notification_singletons():
    """每个用例前后重置配置文件、ConfigManager 和 NotificationManager，避免用例互相污染。"""
    config_path = _active_config_path()

    # 1) 配置文件：每个用例开始时回到默认值，避免跨测试污染
    _reset_config_file_to_default(config_path)

    # 2) ConfigManager：如已导入，则强制重新加载并清缓存
    try:
        from ai_intervention_agent.config_manager import config_manager

        config_manager.reload()
    except Exception:
        # 允许某些用例在未导入 config_manager 时运行
        pass

    # 3) NotificationManager：取消残留 Timer、确保线程池可用，并让 Bark provider 与配置一致
    try:
        from ai_intervention_agent.notification_manager import (
            NotificationManager,
            NotificationType,
            notification_manager,
        )

        # 有的用例用 ``__new__`` 自建实例（``_make_manager``），``__new__`` 会把
        # 它登记成单例；不拉回来，后面的 ``NotificationManager()`` 会拿到别人
        # 留下的、可能已经 shutdown 的实例。
        NotificationManager._instance = notification_manager

        # 清理上一个用例可能遗留的 timer/线程池（避免用例结束后继续重试打印日志）
        try:
            notification_manager.shutdown(wait=False)
        except Exception:
            pass
        try:
            notification_manager.restart()
        except Exception:
            pass

        # 强制从配置文件刷新（force=True 绕过 mtime 缓存），并同步 Bark provider 状态
        try:
            notification_manager.refresh_config_from_file(force=True)
        except Exception:
            pass

        # 每个用例前调用 ``reset_for_testing()``，清空 stats、队列、回调、延迟定时器和 inflight 等内存状态。
        try:
            notification_manager.reset_for_testing()
        except Exception:
            pass

        # 有些测试会直接改 config 字段绕过 update_config_without_save，
        # 这里强制对齐 provider（避免 Bark provider “幽灵存在”）
        try:
            notification_manager._update_bark_provider()
        except Exception:
            try:
                with notification_manager._providers_lock:
                    notification_manager._providers.pop(NotificationType.BARK, None)
            except Exception:
                pass
    except Exception:
        pass

    yield

    # 用例结束后再做一次“硬清理”，确保不会有后台重试/网络访问溜出 pytest 生命周期
    try:
        from ai_intervention_agent.notification_manager import (
            NotificationType,
            notification_manager,
        )

        try:
            notification_manager.shutdown(wait=False)
        except Exception:
            pass
        try:
            notification_manager.restart()
        except Exception:
            pass

        # 额外确保 Bark provider 被移除（更保守，避免误触发真实网络）
        try:
            notification_manager.config.bark_enabled = False
            notification_manager.config.bark_url = ""
            notification_manager.config.bark_device_key = ""
            notification_manager._update_bark_provider()
        except Exception:
            try:
                with notification_manager._providers_lock:
                    notification_manager._providers.pop(NotificationType.BARK, None)
            except Exception:
                pass
    except Exception:
        pass


@pytest.fixture(autouse=True)
def _disable_real_network_requests(monkeypatch: pytest.MonkeyPatch):
    """禁用 httpx 的真实网络请求：未 mock 的 ``httpx.Client`` / ``AsyncClient`` 请求会抛 RuntimeError。"""
    import httpx

    def _blocked_send(self, request, *args, **kwargs):  # type: ignore[no-untyped-def]
        raise RuntimeError(f"测试环境禁止真实网络请求: {request.method} {request.url}")

    monkeypatch.setattr(httpx.Client, "send", _blocked_send, raising=True)
    monkeypatch.setattr(httpx.AsyncClient, "send", _blocked_send, raising=True)
    yield
