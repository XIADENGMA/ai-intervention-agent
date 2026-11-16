"""pytest 全局测试配置

目标：
- 让测试完全可重复、可离线运行
- 避免读取/污染用户真实配置（~/.config/ai-intervention-agent/）

实现：
- 通过环境变量 AI_INTERVENTION_AGENT_CONFIG_FILE 指定临时配置文件路径
- 该环境变量会被 config_manager.find_config_file() 优先读取

注意：
- 这里使用 TemporaryDirectory，并把对象保存在模块全局，确保整个 pytest 会话期间目录不被提前清理
- 环境变量若已被显式设成临时目录之外的路径，``pytest_configure`` 直接以 ``UsageError`` 退出（R1053），
  不会在真实配置上跑
"""

from __future__ import annotations

import atexit
import gc
import logging
import os
import re
import shutil
import subprocess
import sys
import tempfile
import textwrap
from collections.abc import Callable
from pathlib import Path
from unittest.mock import NonCallableMock

# R76 src/ layout 改造之后，让 ``import ai_intervention_agent.<module>`` 在
# 不依赖 ``pip install -e .`` 的本地 / CI 测试环境也可以解析：把
# ``<repo>/src`` 注入 ``sys.path[0]``。pytest 自身会把 ``tests/`` 注入但
# 不会自动注入 ``src/``，所以这一行是必须的；若已注入则不重复添加。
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
# 退出时由这里显式清理，不留给 ``TemporaryDirectory`` 的终结器：终结器在解释器退出时清理目录，
# 同时发出 ``ResourceWarning: Implicitly cleaning up <TemporaryDirectory …>``（``-X dev`` 或
# ``-W default`` 下可见），每个 pytest 进程、每个 xdist worker 各一条（R1041）。``atexit`` 里
# 后登记的先执行；这一行在 conftest 导入时就登记了，产品代码的退出回调都在它之后才登记，
# 所以它们还能读写这个目录，它最后才删。
atexit.register(_TEST_TMP_DIR.cleanup)
_TEST_CONFIG_PATH = Path(_TEST_TMP_DIR.name) / "config.toml"
# 全局 TaskQueue 单例的快照文件。生产路径是 <包目录>/data/tasks.json，而
# ``get_task_queue()`` 构造时会从它恢复任务、之后每次变更都写回——测试若直接
# 用它，会把 ``r520-new`` 之类的夹具任务留在开发者的真实快照里，并且让同一
# 台机器上下一次的测试 / 服务启动读到"幽灵任务"。每个 xdist worker 各有自己
# 的临时目录，所以也不会互相覆盖。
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
    """``raw`` 展开 ``~``、``..`` 和符号链接之后落在某个临时目录里（R1053）。解析不了的路径算不在。

    先解析再比：``/tmp/../home/x``、临时目录里指向别处的符号链接、``/tmp-elsewhere``（只是前缀相同）、
    以及某个恰好叫 ``tmp`` 的普通目录，都不能靠写法混进来。
    """
    if "\0" in raw:
        return False
    try:
        path = Path(raw).expanduser().resolve()
    except (OSError, RuntimeError, ValueError):
        return False
    return any(root == path or root in path.parents for root in _temporary_roots())


def pytest_configure() -> None:
    """配置文件的环境变量已经设了、又不在临时目录里：拒绝运行（R1053）。

    上面的注入只在变量没设时才发生（R798：自己指定一份配置文件照样可用），而且只在自己的临时目录里才
    重置文件。于是一个 shell 里为别的目的导出了这个变量（同一个检出的 MCP 服务通常就是这样启动的，指着真实
    配置），整个套件就在真实配置上跑：每个用例前 ``ConfigManager.reload()``，保存设置、轮换 token、改通知配置
    的用例都会写它，而且没有任何提示。这里在收集之前、任何 fixture 运行之前就用 ``UsageError`` 停下
    （退出码 4）。空值当作没设。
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
    """返回仓库随附的默认 TOML 配置模板路径。

    R76 起仅保留 TOML 模板（``config.toml.default``）。v1.4 之前的 JSONC
    自动迁移路径在 ``config_manager`` 中仍然支持，但已不再分发独立的
    ``config.jsonc.default`` 样例（用户若要切回 JSONC 自行从 TOML 改写
    即可，``_load_jsonc`` 路径不需要它做 parity）。
    """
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
        # 极端兜底：模板丢失时仍保证文件存在
        path.write_text("{}", encoding="utf-8")


# 确保 pytest 会话开始前就有一份“默认配置”，避免首次加载走到用户目录
_reset_config_file_to_default(_active_config_path())


@pytest.fixture(scope="session", autouse=True)
def _silence_loguru_sinks_during_tests():
    """会话级：移除 enhanced_logging 模块加载时注入的 loguru stderr sink。

    背景
    ----
    `enhanced_logging.py` 通过 `InterceptHandler` 把 stdlib logging 路由到
    loguru，并把 loguru sink 接到 `sys.__stderr__`（绕过 pytest capsys）。
    LogDeduplicator 还有 5 秒时间窗口去重——这两件事叠加导致 CI Gate 偶尔
    会“漏出”一条 retry/重试类 WARNING 到终端：
      1. 同一条消息在 5s 内只会输出一次（首次测试触发后被印一次）；
      2. 后续相同消息被去重静默，造成下一轮 ci_gate 看不到 WARNING；
      3. 但跨用例时序变化时（首测顺序不同）会再次漏出，输出不可预测。

    `assertLogs` 抓的是 stdlib LogRecord（在 InterceptHandler.emit 之前），
    因此移除 loguru sink 不影响“断言能抓到 WARNING”，只是让 loguru 不再
    直接写 stderr。pytest 输出立刻变得稳定干净。

    退出时不再 restore——pytest 进程立刻终止，restore 反而会引入额外的
    edge case（fixture 顺序、其他 finalizer 也想往 stderr 写）。
    """
    try:
        # 触发 enhanced_logging 加载（确保 sink 已注册），然后再 remove。
        from loguru import logger as _loguru_logger

        import ai_intervention_agent.enhanced_logging as enhanced_logging  # noqa: F401

        _loguru_logger.remove()
    except Exception:
        # 静默 fallback：测试运行不应被日志静音失败拖垮
        pass
    yield


def forget_fake_service_processes() -> int:
    """让每个 ``ServiceManager`` 实例忘掉登记在里面的假进程（``unittest.mock`` 对象），返回忘掉的个数。

    R1041。``ServiceManager`` 构造时给 ``atexit`` 登记 ``cleanup_all``，``atexit`` 从此一直拿着
    这个实例；测试又常把单例重置（``ServiceManager._instance = None``）后重新造一个，于是一个
    pytest 进程退出时有几十个实例排队清理。用例里登记的假进程多半没有注销：``poll()`` 回
    ``None`` 的 ``MagicMock``，端口是 ``WebUIConfig`` 的默认值 8080。退出时每个都走
    ``terminate_process`` → ``_wait_for_port_release``：去连真实的 127.0.0.1:8080，端口上有别的
    服务就最多等 10 秒。开发者机器上 8080 常被占着，于是整个 pytest 进程的退出被拖慢 10 秒；
    xdist 主进程等满 ``EXIT_TIMEOUT`` 后把这个 worker 杀掉，它的临时目录跟着留在 ``$TMPDIR``。
    干净的 CI 机器上 8080 没人听，看不出来。

    只忘 ``unittest.mock`` 对象：真的子进程（``subprocess.Popen``）原样留着，退出时仍由
    ``cleanup_all`` 终止。类按名字认，不按 ``isinstance``：有用例会 ``reload`` 模块，旧实例
    属于旧的类对象。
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
    """会话结束时调用 :func:`forget_fake_service_processes`（R1041）。"""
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
            # ``warning_once`` 记住的"已经警告过的原因"（R1054）：同样随 logger 活整个进程，
            # 不清的话先跑的用例会让后跑的用例只看到 DEBUG。
            once_lock = getattr(candidate, "_once_lock", None)
            once_causes = getattr(candidate, "_once_causes", None)
            if once_lock is not None and once_causes is not None:
                with once_lock:
                    once_causes.clear()


@pytest.fixture(autouse=True)
def _reset_log_duplicate_window():
    """每个用例都从空的重复日志窗口开始。

    ``EnhancedLogger`` 在 5 秒内丢弃相同的消息，窗口随 logger 实例存在于整个
    进程。先跑的用例发过某条警告，后跑的 ``assertLogs`` 就什么也收不到——
    用例是否通过取决于执行顺序。
    """
    reset_log_duplicate_windows()
    yield


@pytest.fixture(autouse=True)
def _reset_feedback_failure_streak():
    """每个用例都从“还没有连续失败过”开始（R857）。

    ``interactive_feedback`` 在进程里数连续失败：第三次起不再回“请立即重调”，而是
    说明原因。这个计数跟着模块活整个 pytest 进程，前面的用例失败过两次，后面用例
    的第一次失败就会拿到另一种回复——用例是否通过取决于执行顺序。
    只在模块已经被导入时才动它：没导入过就没有计数，也不该为此付一次导入。
    """

    def reset() -> None:
        module = sys.modules.get("ai_intervention_agent.server_feedback")
        # R1099：还有一个数“连续没人回答”的计数，同样跟着模块活整个进程。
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
    """每个用例结束后清空“退出时要关闭的任务”清单（R905）。

    ``interactive_feedback`` 把它在 Web UI 里建的任务登记在一个进程级清单里，进程退出
    （``ServiceManager.cleanup_all``）时对清单里剩下的任务发真实的 HTTP 关闭请求。用例
    里被取消、被桩替换的调用会把条目留下；留到 pytest 进程退出时，请求就会发往某个本机
    端口，那里说不定正跑着开发者自己的 Web UI。只在模块已经被导入时才动它。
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
def _server_info_leaves_a_real_web_ui_alone(monkeypatch: pytest.MonkeyPatch):
    """``aiia://server/info`` 不去问开发者自己可能正开着的 Web UI（R989）。

    测试配置用默认端口 8080。Web UI 在线时，``server_info_resource`` 会去取它的 SSE 统计、
    最近日志和任务数：不打桩的用例会真的请求那个 Web UI，结果还取决于它开没开。用例没有
    替换 ``server.is_web_service_running`` 时当它不在线；替换了就照它说的办。只在模块已经
    被导入时才动它。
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
    """在一个只跑这段代码的新解释器里量 ``measured`` 的 ``tracemalloc`` 峰值（字节）。

    ``tracemalloc`` 记的是整个进程的分配，不管哪个线程分配的。pytest 进程里总有前面的用例留下的
    线程：``ConfigManager`` 的延迟保存（``update_section`` 起一个 3 秒的 ``threading.Timer``；
    R876 之前 ``reload`` 在没有待写入的键时不会取消它，现在会）、配置文件的监听线程、任务队列的清理线程……它们醒来
    解析一次 TOML 就分配 2–3 MB，落在测量窗口里，一个断言“峰值小于 256 KiB”的用例就随机失败：
    CI 的 Python 3.13 上红过一次；在 Linux 容器里按 CI 的方式整跑（xdist 4、loadfile），诊断版本四次里
    复现了两次。新解释器里只有主线程，数字只来自被测的代码。

    四段代码按顺序在子进程里执行：``imports``、``build``（造数据，不计入）、``measured``（计入）、
    ``check``（测量结束后的断言）。返回的是 ``measured`` 期间的峰值减去开始时已有的量。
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
    """把全局 TaskQueue 单例的持久化文件重定向到本会话的临时目录（R770）。

    与上面的配置文件隔离同一个思路：``get_task_queue()`` 的默认路径在包目录里
    （``_default_persist_path()``），测试不应该读写它。只替换路径解析函数，
    单例本身、``TaskQueue`` 的持久化 / 恢复逻辑都保持原样，因此仍在真实地
    被测试覆盖。

    必须是 session 级：unittest 风格的用例在 ``setUpClass`` 里就会首次创建单例
    （例如 ``WebFeedbackUI`` 的构造），那一步发生在任何 function 级 fixture
    之前，function 级的替换来不及生效。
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
    # R836：``web_feedback_ui`` 会把单例绑到它的端口；一个用例绑过的端口不该决定下一个
    # 用例里快照文件的名字。
    task_queue_singleton._bound_port = None


@pytest.fixture(autouse=True)
def _isolate_config_and_notification_singletons():
    """每个用例前后都做隔离，保证测试离线且互不污染。"""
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

        # R323 (cycle-34 #B2, v3.8 test-isolation pattern 3rd app): 调用
        # ``reset_for_testing()`` 重置 singleton 的 in-memory state (stats /
        # histograms / queue / callbacks / delayed timers / inflight 等),
        # 让跨测试 singleton 隔离全自动化, 不再需要测试 setUp 手动维护。
        # 详见 ``NotificationManager.reset_for_testing()`` docstring (与 R319
        # ``_create_test_instance()`` 互补关系)。
        try:
            notification_manager.reset_for_testing()
        except Exception:
            pass

        # 关键：有些测试会直接改 config 字段绕过 update_config_without_save，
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
    """全局禁用真实网络请求：任何未 mock 的 httpx 调用都应失败。"""
    import httpx

    def _blocked_send(self, request, *args, **kwargs):  # type: ignore[no-untyped-def]
        raise RuntimeError(f"测试环境禁止真实网络请求: {request.method} {request.url}")

    monkeypatch.setattr(httpx.Client, "send", _blocked_send, raising=True)
    monkeypatch.setattr(httpx.AsyncClient, "send", _blocked_send, raising=True)
    yield
