"""Web 反馈界面 - Flask Web UI，支持多任务、文件上传、通知、安全机制。"""

__all__ = [
    "AUTO_RESUBMIT_TIMEOUT_MAX",
    "AUTO_RESUBMIT_TIMEOUT_MIN",
    "DEFAULT_ALLOWED_NETWORKS",
    "MDNS_DEFAULT_HOSTNAME",
    "MDNS_SERVICE_TYPE_HTTP",
    "VALID_BIND_INTERFACES",
    "WebFeedbackUI",
    "_get_default_route_ipv4",
    "_is_probably_virtual_interface",
    "_list_non_loopback_ipv4",
    "_sync_existing_tasks_timeout_from_config",
    "_sync_network_security_from_config",
    "build_trusted_hosts",
    "detect_best_publish_ipv4",
    "normalize_mdns_hostname",
    "validate_allowed_networks",
    "validate_bind_interface",
    "validate_blocked_ips",
    "validate_network_cidr",
    "validate_network_security_config",
    "validate_trusted_hosts",
]

import argparse
import json
import os
import re
import signal
import socketserver
import sys
import threading
import time
from functools import lru_cache
from pathlib import Path
from typing import Any, cast

# /api/system/health reports the uptime of this process from ``process_meta``, whose
# first import is the start time: so it is imported before Flask (a few hundred ms).
from ai_intervention_agent import process_meta as _process_meta  # isort: skip

from flask import (
    Flask,
    jsonify,
    render_template,
    request,
)
from flask.typing import ResponseReturnValue
from flask_compress import Compress
from flask_cors import CORS

from ai_intervention_agent import task_queue_singleton
from ai_intervention_agent import web_ui_markdown_sandbox as _md_sandbox
from ai_intervention_agent.enhanced_logging import (
    EnhancedLogger,
    configure_logging_from_config,
)
from ai_intervention_agent.feedback_types import FeedbackResult
from ai_intervention_agent.i18n import msg
from ai_intervention_agent.protocol import get_capabilities, get_server_clock
from ai_intervention_agent.remote_environment import detect_remote_environment
from ai_intervention_agent.runtime_constants import (
    AUTO_RESUBMIT_TIMEOUT_DEFAULT,
    AUTO_RESUBMIT_TIMEOUT_MAX,
    AUTO_RESUBMIT_TIMEOUT_MIN,
)
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui_config_sync import (
    _ensure_config_changed_sse_callback_registered,
    _ensure_feedback_timeout_hot_reload_callback_registered,
    _ensure_network_security_hot_reload_callback_registered,
    _get_default_auto_resubmit_timeout_from_config,
    _sync_existing_tasks_timeout_from_config,
    _sync_network_security_from_config,
)
from ai_intervention_agent.web_ui_mdns import MdnsMixin
from ai_intervention_agent.web_ui_mdns_utils import (
    MDNS_DEFAULT_HOSTNAME,
    MDNS_SERVICE_TYPE_HTTP,
    _get_default_route_ipv4,
    _is_probably_virtual_interface,
    _list_non_loopback_ipv4,
    detect_best_publish_ipv4,
    normalize_mdns_hostname,
)
from ai_intervention_agent.web_ui_rate_limiter import (
    WebUiLimiterProtocol,
    WebUiRateLimiter,
)
from ai_intervention_agent.web_ui_routes import (
    FeedbackRoutesMixin,
    NotificationRoutesMixin,
    SkillRoutesMixin,
    StaticRoutesMixin,
    SystemRoutesMixin,
    TaskRoutesMixin,
)
from ai_intervention_agent.web_ui_routes._config_persistence import persistence_note
from ai_intervention_agent.web_ui_routes._request_body import (
    MAX_TEXT_FIELD_BYTES,
    BoundedJSONProvider,
    request_too_large_response,
    require_json_object,
)
from ai_intervention_agent.web_ui_routes._upload_helpers import MAX_TOTAL_UPLOAD_BYTES
from ai_intervention_agent.web_ui_routes.static import copy_is_stale
from ai_intervention_agent.web_ui_security import (
    SecurityMixin,
    build_trusted_hosts,
    ensure_ipv6_trusted_hosts_support,
)
from ai_intervention_agent.web_ui_validators import (
    DEFAULT_ALLOWED_NETWORKS,
    DEFAULT_BIND_INTERFACE,
    VALID_BIND_INTERFACES,
    validate_allowed_networks,
    validate_auto_resubmit_timeout,
    validate_bind_interface,
    validate_blocked_ips,
    validate_network_cidr,
    validate_network_security_config,
    validate_trusted_hosts,
)

if __name__ == "__main__":
    # Started as a script (how ServiceManager starts it), this file is "__main__"
    # while the config callbacks import "ai_intervention_agent.web_ui": without
    # the alias they read a second copy that never saw the running instance.
    sys.modules["ai_intervention_agent.web_ui"] = sys.modules[__name__]

logger = EnhancedLogger(__name__)


def get_config() -> Any:
    """Lazy proxy for the global ConfigManager.

    ``config_manager`` constructs its global ``ConfigManager()`` at module import
    time, and that path imports ``shared_types`` / Pydantic section models.
    ``web_ui`` only needs configuration once an instance is rendering or handling
    a route, so keep the public ``web_ui.get_config`` patch surface but defer the
    heavy import until first use.
    """
    from ai_intervention_agent.config_manager import get_config as _get_config

    return _get_config()


GITHUB_URL = "https://github.com/XIADENGMA/ai-intervention-agent"

_PROJECT_TABLE_RE = re.compile(
    r"^\[[ \t]*project[ \t]*\][ \t]*(?:#[^\n]*)?$([\s\S]*?)(?=^\[|\Z)", re.MULTILINE
)
_PROJECT_NAME_RE = re.compile(r"""^name[ \t]*=[ \t]*["']([^"']+)["']""", re.MULTILINE)
_PROJECT_VERSION_RE = re.compile(
    r"""^version[ \t]*=[ \t]*["']([^"']+)["']""", re.MULTILINE
)


def _version_from_unparsable_pyproject(content: str) -> str | None:
    """``tomllib`` 读不了的 ``pyproject.toml``：只在 ``[project]`` 表里按行找名字和版本。

    名字不是本项目的、没有 ``[project]`` 表、或表里缺名字 / 版本都返回 ``None``。
    不看别的表：``[tool.ruff]`` 的 ``target-version``、``[tool.commitizen]`` 的
    ``version`` 都不是本项目的版本号。
    """
    table = _PROJECT_TABLE_RE.search(content)
    if table is None:
        return None
    name = _PROJECT_NAME_RE.search(table.group(1))
    version = _PROJECT_VERSION_RE.search(table.group(1))
    if name is None or version is None:
        return None
    return version.group(1) if _process_meta.is_this_project(name.group(1)) else None


@lru_cache(maxsize=1)
def get_project_version() -> str:
    """读取本包版本号，结果用 ``lru_cache`` 缓存。

    依次尝试：``importlib.metadata.version``（已安装包）、仓库根目录的
    ``pyproject.toml``（``Path(__file__).parents[2]``，且 ``project.name`` 须
    为本项目）。都失败则返回 ``"unknown"``。
    """
    try:
        from importlib.metadata import PackageNotFoundError, version

        return version("ai-intervention-agent")
    except PackageNotFoundError:
        pass
    except Exception as e:
        logger.warning(
            f"importlib.metadata 读取版本号失败，尝试 pyproject.toml 兜底：{e}",
            exc_info=True,
        )

    try:
        pyproject_path = Path(__file__).resolve().parents[2] / "pyproject.toml"

        if pyproject_path.exists():
            try:
                import tomllib

                with open(pyproject_path, "rb") as f:
                    data = tomllib.load(f)
                project_data = data.get("project")
                if not isinstance(project_data, dict) or not (
                    _process_meta.is_this_project(project_data.get("name"))
                ):
                    return "unknown"
                raw_version: Any = project_data.get("version", "unknown")
                return raw_version if isinstance(raw_version, str) else str(raw_version)
            except Exception:
                with open(pyproject_path, encoding="utf-8") as f:
                    content = f.read()
                version_text = _version_from_unparsable_pyproject(content)
                if version_text is not None:
                    return version_text
    except Exception as e:
        logger.warning(f"读取 pyproject.toml 版本号失败：{e}", exc_info=True)

    return "unknown"


@lru_cache(maxsize=8)
def _read_inline_locale_json(locale_path_str: str) -> str | None:
    """读取 locale JSON 并返回紧凑 JSON 字符串，供首屏 ``window._AIIA_INLINE_LOCALE`` 内联。

    成功返回 ``json.dumps(..., ensure_ascii=False, separators=(",", ":"))``；失败返回 ``None``，
    前端改走 fetch。路径用 ``str`` 入参以便 ``lru_cache`` 键稳定。文件来自内置 ``static/locales/``，
    非用户输入。模板侧仍需防 ``</script>`` 截断（见 ``web_ui.html``）。
    """
    try:
        with open(locale_path_str, encoding="utf-8") as f:
            data = json.load(f)
        if not isinstance(data, dict):
            return None
        return json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    except (OSError, json.JSONDecodeError, ValueError):
        return None


_SWAGGER_ENABLED_TRUTHY_VALUES: frozenset[str] = frozenset({"1", "true", "yes", "on"})
_MISSING_OPTION_DEFAULTS: object = object()
_SWAGGER_DISABLED_FALLBACK_HTML = """<!DOCTYPE html>
<html lang="en"><head><meta charset="UTF-8"><title>API docs disabled</title>
<style>body{{font-family:system-ui,-apple-system,sans-serif;max-width:640px;margin:48px auto;padding:0 16px;color:#333;line-height:1.5}}
code{{background:#f4f4f4;padding:2px 6px;border-radius:3px;font-size:0.95em}}
a{{color:#0366d6}}h1{{font-size:1.4em;margin-bottom:8px}}p{{margin:12px 0}}</style></head><body>
<h1>API docs are disabled by default</h1>
<p>The interactive Swagger UI for this Web UI's REST API is disabled by default to keep the
subprocess cold-start fast (saves ~75 ms by skipping <code>flasgger</code> import).</p>
<p>To enable the Swagger UI, set the environment variable
<code>AI_AGENT_ENABLE_SWAGGER=1</code> (or <code>true</code> / <code>yes</code> / <code>on</code>)
in the <code>env</code> of the MCP server entry, restart the MCP server and open this page again.
The Web UI reads the variable once, when its process starts.</p>
<p>The REST API of this Web UI works as usual. Only the interactive documentation viewer is
off. The <a href="{github_url}/blob/main/docs/api/index.md">API docs</a> in the
repository describe the Python modules and the request flow.</p>
</body></html>
"""


def _is_swagger_enabled_via_env() -> bool:
    """检查 ``AI_AGENT_ENABLE_SWAGGER`` 环境变量是否启用 Swagger UI。

    模块级函数，便于测试 patch 和在 ``__init__`` 之前读取环境变量。

    取值约定：
    - 设置为 ``"1"`` / ``"true"`` / ``"yes"`` / ``"on"``（大小写不敏感、首
      尾空白 strip）→ 启用，``__init__`` 同步 import flasgger + 实例化 Swagger，
      cold start +75 ms 但 ``/apidocs/`` 真实可用。
    - 其它任何取值（空串 / 未设置 / ``"0"`` / ``"false"`` / 其它字符串）→ 禁
      用，``__init__`` 跳过 flasgger 完全，注册 fallback ``/apidocs/`` 路由
      返回轻量级 HTML 提示页面。

    Returns:
        bool: 是否启用 Swagger UI。
    """
    raw = os.environ.get("AI_AGENT_ENABLE_SWAGGER", "")
    return raw.strip().lower() in _SWAGGER_ENABLED_TRUTHY_VALUES


def _task_predefined_options_defaults(task: Any) -> Any:
    """Return task option defaults without eager fallback allocation."""
    defaults = getattr(task, "predefined_options_defaults", None)
    return defaults or []


def _task_remaining_time(task: Any, now_monotonic: float) -> int:
    """Return task remaining time, reusing a caller-provided monotonic snapshot."""
    get_remaining_time = task.get_remaining_time
    try:
        return int(get_remaining_time(now_monotonic=now_monotonic))
    except TypeError:
        return int(get_remaining_time())


_FEEDBACK_TIMEOUT_CALLBACK_REGISTERED: bool = False
_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT: int | None = None
_CURRENT_WEB_UI_INSTANCE: Any | None = None
_NETWORK_SECURITY_CALLBACK_REGISTERED: bool = False
_NETWORK_SECURITY_CALLBACK_LOCK = threading.Lock()
# RLock rationale: ``web_ui_config_sync`` 注册回调时在持锁状态下
# 再次 ``with`` 同一把锁记录基线，``Lock`` 会 self-deadlock；必须用 RLock 允许 reentry。
_FEEDBACK_TIMEOUT_CALLBACK_LOCK = threading.RLock()


_CONFIG_CHANGED_SSE_CALLBACK_REGISTERED: bool = False
_CONFIG_CHANGED_SSE_CALLBACK_LOCK = threading.Lock()


_MD_EXTENSIONS: list[str] = [
    "fenced_code",
    "codehilite",
    "tables",
    "toc",
    "nl2br",
    "attr_list",
    "def_list",
    "abbr",
    "footnotes",
    # 原始 HTML 当文字显示，仅 <br> 为换行；按 ``模块:类`` 懒加载，首次渲染才 import markdown。
    "ai_intervention_agent.web_ui_markdown:RawHtmlAsTextExtension",
]

_MD_EXTENSION_CONFIGS: dict[str, dict[str, Any]] = {
    "codehilite": {
        "css_class": "highlight",
        "use_pygments": True,
        "noclasses": True,
        "pygments_style": "monokai",
        "guess_lang": True,
        "linenums": False,
    }
}


# 超过此长度的消息不走 Markdown。``markdown`` 处理"一大段不含空行的
# 文本"是超线性的：40 万字符约 0.44 s，100 万字符（MCP 工具 ``MAX_MESSAGE_LENGTH`` 的
# 上限）约 2.0 s 且让 Web UI 进程多占约 50 MiB；直接 ``POST /api/tasks`` 的任务只受任务
# 队列 10 MB 的硬上限约束，500 万字符 45 s 还没渲染完（单核占满，进程 41 → 480 MiB）；
# 带语言标注的大代码块还会让 Pygments 的行内样式把响应撑到 9 MB（40 万字符的 Python
# 围栏）。超限的消息退回成转义后的纯文本，内容完整，只是没有格式。
# 没超限的消息里，2,000 字符及以上或含 64 个连续相同字符的，在子进程里渲染，限时 5 s
# （见 ``web_ui_markdown_sandbox``）：有些文本让 ``markdown`` 渲染几十秒甚至不结束。
_MD_RENDER_MAX_CHARS: int = 200_000


def _render_plain_text_fallback(text: str) -> str:
    """把消息原样放进一个 ``<pre><code>``（已转义），不做任何 Markdown 处理。

    只用 ``pre`` / ``code`` 和 ``pre`` 上的 ``class``：VS Code webview 的
    ``sanitizePromptHtml`` 会删掉 ``style``，所以换行靠 ``webview.css`` 里已有的
    ``.markdown-content pre code { white-space: pre-wrap }``，不靠内联样式。
    """
    import html

    return '<pre class="aiia-plain-prompt"><code>' + html.escape(text) + "</code></pre>"


def _warn_plain_text(length: int, what: str, detail: str = "") -> None:
    """记一行日志：这条消息改用纯文本显示。只记长度，不记消息内容。"""
    logger.warning(f"{length} 字符的消息{what}{detail}，改用纯文本显示")


_RTL_LANG_PREFIXES: frozenset[str] = frozenset(
    {
        "ar",
        "fa",
        "he",
        "iw",
        "ps",
        "ur",
        "yi",
        "ug",
        "ckb",
        "ku",
        "dv",
        "sd",
    }
)


@lru_cache(maxsize=64)
def _compute_file_version(file_path_str: str) -> str:
    """根据文件 mtime 生成 8 位版本字符串，按 ``file_path_str`` 缓存。

    使用 ``str`` 而不是 ``Path`` 作为 cache key，因为 ``Path`` 的 ``__hash__`` 比
    ``str`` 的更慢；外层调用方传 ``str(path)`` 即可。

    缓存语义与 ``_read_inline_locale_json`` 一致：进程级缓存，文件改动需重启进程
    才能反映新 mtime；dev 重启 web_ui subprocess 已是日常操作，prod 部署后文件
    不变所以缓存命中率 100%。
    """
    try:
        from pathlib import Path as _P

        mtime = _P(file_path_str).stat().st_mtime
        return str(int(mtime))[-8:]
    except OSError:
        return "1"


@lru_cache(maxsize=1)
def _get_module_static_dir() -> Path:
    """返回 ``web_ui.py`` 同目录下的 ``static/`` 路径，模块级 lru_cache 一次。

    ``__init__`` 会设置 ``self._static_dir``；未走 ``__init__`` 的测试对象走此 fallback。
    """
    return Path(__file__).resolve().parent / "static"


_WERKZEUG_SERVER_BIND = "server_bind"


def _server_bind_without_reverse_dns(server: Any) -> None:
    """``HTTPServer.server_bind`` without the reverse lookup of the bind address."""
    socketserver.TCPServer.server_bind(server)
    host, port = server.server_address[:2]
    server.server_name = str(host)
    server.server_port = port


def ensure_bind_without_reverse_dns() -> bool:
    """Keep Werkzeug's dev server from reverse-resolving its bind address; ``True`` if patched.

    ``HTTPServer.server_bind`` stores ``socket.getfqdn(host)`` as ``server_name``, a
    name nothing here reads. On macOS 15 and later that lookup of ``127.0.0.1`` blocks
    for about 35 s in every process whose Python is not uv's (Homebrew, python.org,
    pyenv), so the Web UI started listening after the 15 s wait of
    ``start_web_service`` had given up. A Werkzeug that overrides ``server_bind``
    itself is left alone, and so is our own override: calling this again is a no-op.
    """
    from http.server import HTTPServer

    from werkzeug.serving import BaseWSGIServer

    if getattr(BaseWSGIServer, _WERKZEUG_SERVER_BIND) is not HTTPServer.server_bind:
        return False
    setattr(BaseWSGIServer, _WERKZEUG_SERVER_BIND, _server_bind_without_reverse_dns)
    return True


def keep_stdio_from_raising() -> None:
    """让 ``stdout`` / ``stderr`` 在无法编码字符时不抛 ``UnicodeEncodeError``。

    ``run()`` 在启动服务器之前用 ``print`` 输出中文提示和 emoji。标准输出的编码取自本机语言
    环境，错误处理是 ``strict``：Windows 上重定向后是 ANSI 代码页（cp1252、cp936 ……），
    ``LANG=C`` 的容器里是 ASCII，编码不了就抛 ``UnicodeEncodeError``，进程在服务器起来之前
    退出。提示只是给人看的，不该决定服务器起不起得来：编码不了的字符改成转义序列。

    只改错误处理，不动编码，所以在 UTF-8 的终端里输出和以前完全一样。流不支持
    ``reconfigure``（被替换成别的对象，或者是 ``None``）时什么都不做。
    """
    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure is None:
            continue
        try:
            reconfigure(errors="backslashreplace")
        except (OSError, ValueError):
            pass


class WebFeedbackUI(
    SecurityMixin,
    MdnsMixin,
    TaskRoutesMixin,
    FeedbackRoutesMixin,
    NotificationRoutesMixin,
    SkillRoutesMixin,
    StaticRoutesMixin,
    SystemRoutesMixin,
):
    """Flask Web 反馈界面：安全头、任务与反馈 API、静态资源、系统端点。

    行为由 ``SecurityMixin``、``MdnsMixin`` 与各 ``*RoutesMixin`` 组合；``index`` /
    ``/api/config`` / health / close 等路由在本类 ``setup_routes`` 内注册。
    """

    def __init__(
        self,
        prompt: str,
        predefined_options: list[str] | None = None,
        task_id: str | None = None,
        auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT,
        host: str = DEFAULT_BIND_INTERFACE,
        port: int = 8080,
        external_base_url: str = "",
        mdns_hostname: str = MDNS_DEFAULT_HOSTNAME,
        trusted_hosts: list[str] | None = None,
    ):
        """初始化 Flask 应用、安全策略、路由"""
        self.prompt = prompt
        self.predefined_options = predefined_options or []
        self.task_id = task_id
        self.auto_resubmit_timeout = auto_resubmit_timeout
        self.host = host
        self.port = port
        self.external_base_url = external_base_url
        self.mdns_hostname = mdns_hostname
        self.trusted_hosts = trusted_hosts or []

        self._mdns_zeroconf: Any | None = None
        self._mdns_service_info: Any | None = None
        self._mdns_hostname: str | None = None
        self._mdns_publish_ip: str | None = None

        self._mdns_thread: threading.Thread | None = None
        self.feedback_result: FeedbackResult | None = None
        self._project_root: Path = Path(__file__).resolve().parent

        self._static_dir: Path = self._project_root / "static"
        self.current_prompt = prompt if prompt else ""
        self.current_options = predefined_options or []
        self.current_options_defaults: list[bool] = []
        self.current_task_id = task_id
        self.current_auto_resubmit_timeout = auto_resubmit_timeout

        self._single_task_timeout_explicit = False
        self.has_content = bool(prompt)
        self.initial_empty = not bool(prompt)
        # RLock rationale: Flask 多线程下保护共享状态；若持锁
        # 回调再进同一状态，RLock 避免 self-deadlock（防御性，当前无 reentry 链）。
        self._state_lock = threading.RLock()
        self._network_security_config_lock = threading.Lock()
        self._network_security_config_loaded_from_config = False
        self._base_config_runtime_hooks_registered = False
        self._base_config_runtime_hooks_lock = threading.Lock()
        self._task_queue_runtime_hooks_registered = False
        self._task_queue_runtime_hooks_lock = threading.Lock()
        # instance_path 这个应用用不到，但要显式给出：以脚本方式启动
        # （``python web_ui.py``，MCP 服务拉起子进程的方式）时 Flask 找不到包路径，
        # 会退回 ``os.getcwd()`` 去推算它；启动者的工作目录被删掉后子进程就在这里崩溃。
        self.app = Flask(__name__, instance_path=str(self._project_root / "instance"))
        # 嵌套超过 MAX_JSON_NESTING 视为非 JSON：Python 3.14 的 json.loads 不再
        # 在几千层处自己拒绝，之后对它做 str() 是平方级的。
        self.app.json = BoundedJSONProvider(self.app)
        ensure_ipv6_trusted_hosts_support()
        ensure_bind_without_reverse_dns()
        self.app.config["TRUSTED_HOSTS"] = build_trusted_hosts(
            host=host,
            mdns_hostname=mdns_hostname,
            external_base_url=external_base_url,
            configured_trusted_hosts=self.trusted_hosts,
        )
        _cors_origins: list[str | re.Pattern[str]] = [
            f"http://localhost:{port}",
            f"http://127.0.0.1:{port}",
            re.compile(r"^vscode-webview://"),
        ]
        if host not in ("127.0.0.1", "localhost", "::1"):
            _cors_origins.append(f"http://{host}:{port}")
        CORS(
            self.app,
            origins=_cors_origins,
            supports_credentials=False,
        )
        # 同一份名单决定哪些来源可发写请求：CORS 只管页面能否读响应，
        # 不管服务器有没有照做；跨站表单 POST 不需要预检，照样会被执行。
        self._write_origin_allowlist = tuple(_cors_origins)

        self.app.config["MAX_CONTENT_LENGTH"] = MAX_TOTAL_UPLOAD_BYTES + 1024 * 1024
        # 一个文本字段（回答的文字）的上限，写明白而不是依赖 Flask 的默认值；答案框下面的
        # 答案框字数提示读此配置。
        self.app.config["MAX_FORM_MEMORY_SIZE"] = MAX_TEXT_FIELD_BYTES

        self.app.config["SWAGGER"] = {
            "title": "AI Intervention Agent API",
            "version": get_project_version(),
            "description": "AI 交互反馈代理的 RESTful API，支持多任务管理、反馈提交、通知配置等功能。",
            "termsOfService": "",
            "specs_route": "/apidocs/",
        }
        if _is_swagger_enabled_via_env():
            self._init_swagger_lazy()
        else:
            self._register_swagger_disabled_fallback()

        global _CURRENT_WEB_UI_INSTANCE
        _CURRENT_WEB_UI_INSTANCE = self

        self.app.config["COMPRESS_MIMETYPES"] = [
            "text/html",
            "text/css",
            "text/xml",
            "text/javascript",
            "application/json",
            "application/javascript",
            "application/x-javascript",
            "application/xml",
            "application/xml+rss",
            "image/svg+xml",
        ]
        self.app.config["COMPRESS_LEVEL"] = 6
        self.app.config["COMPRESS_MIN_SIZE"] = 500
        Compress(self.app)

        self.network_security_config = validate_network_security_config({})

        self.limiter: WebUiLimiterProtocol = WebUiRateLimiter(
            app=self.app,
            default_limits=["60 per minute", "10 per second"],
            headers_enabled=True,
            client_ip=self._current_client_ip,
        )

        self.setup_security_headers()
        self.setup_markdown()
        self.setup_routes()

    def _ensure_base_config_runtime_hooks_registered(self) -> None:
        """Register the base config callbacks on the first HTTP request.

        The ``before_request`` hook of ``web_ui_security`` calls this, except under ``TESTING``.
        """
        if self._base_config_runtime_hooks_registered:
            return
        with self._base_config_runtime_hooks_lock:
            if self._base_config_runtime_hooks_registered:
                return
            _ensure_network_security_hot_reload_callback_registered()
            _ensure_config_changed_sse_callback_registered()
            self._base_config_runtime_hooks_registered = True

    def _ensure_task_queue_runtime_hooks_registered(self) -> None:
        """Register the TaskQueue-touching config callbacks on the first ``/api/config`` request."""
        if self._task_queue_runtime_hooks_registered:
            return
        with self._task_queue_runtime_hooks_lock:
            if self._task_queue_runtime_hooks_registered:
                return
            _ensure_feedback_timeout_hot_reload_callback_registered()
            self._task_queue_runtime_hooks_registered = True

    def _init_swagger_lazy(self) -> None:
        """``AI_AGENT_ENABLE_SWAGGER`` 为真时，``__init__`` 才导入 ``flasgger`` 并挂载 ``/apidocs/``；默认不导入。"""
        from flasgger import Swagger

        Swagger(
            self.app,
            template={
                "info": {
                    "title": "AI Intervention Agent API",
                    "version": get_project_version(),
                    "description": "AI 交互反馈代理的 RESTful API",
                    "contact": {"url": GITHUB_URL},
                    "license": {"name": "MIT"},
                },
                "basePath": "/",
                "schemes": ["http"],
                "tags": [
                    {
                        "name": "Tasks",
                        "description": "任务管理（创建、查询、激活、提交）",
                    },
                    {"name": "Feedback", "description": "反馈提交与查询"},
                    {"name": "Notification", "description": "通知配置与测试"},
                    {"name": "System", "description": "系统状态与配置"},
                ],
            },
        )

    def _register_swagger_disabled_fallback(self) -> None:
        """未启用 Swagger 时注册 ``/apidocs/``，返回内联 HTML 说明如何开启。

        避免 404 让开发者误以为配置错误。页面无外链资源，可在严格 CSP 下显示。
        """
        rendered = _SWAGGER_DISABLED_FALLBACK_HTML.format(github_url=GITHUB_URL)

        def _swagger_disabled_view() -> ResponseReturnValue:
            return rendered, 200, {"Content-Type": "text/html; charset=utf-8"}

        self.app.add_url_rule(
            "/apidocs/",
            endpoint="swagger_disabled_apidocs",
            view_func=_swagger_disabled_view,
            methods=["GET"],
        )
        self.app.add_url_rule(
            "/apidocs",
            endpoint="swagger_disabled_apidocs_no_slash",
            view_func=_swagger_disabled_view,
            methods=["GET"],
        )

    def setup_markdown(self) -> None:
        """初始化 Markdown 渲染状态（扩展列表见 ``_MD_EXTENSIONS``）。

        创建 ``_md_lock`` 与容量 16 的 LRU ``_md_cache``；``self.md`` 在首次
        ``render_markdown`` 时才构造，避免冷启动 import ``markdown``。
        ``_md_sandbox_lock`` 让子进程一次只跑一个。
        """
        self._md_lock = threading.Lock()
        self._md_sandbox_lock = threading.Lock()
        self.md: Any = None

        self._md_cache: dict[str, str] = {}
        self._md_cache_capacity: int = 16

    def _md_cache_get(self, text: str) -> str | None:
        """查缓存并把命中的条目挪到最新。调用方要持有 ``_md_lock``。"""
        cached = self._md_cache.get(text)
        if cached is not None:
            self._md_cache.pop(text)
            self._md_cache[text] = cached
        return cached

    def _md_cache_put(self, text: str, html: str) -> None:
        """写缓存，满了先删最旧的。调用方要持有 ``_md_lock``。"""
        if len(self._md_cache) >= self._md_cache_capacity:
            oldest_key = next(iter(self._md_cache))
            self._md_cache.pop(oldest_key, None)
        self._md_cache[text] = html

    def render_markdown(self, text: str) -> str:
        """把 Markdown 转成 HTML；空串返回 ``""``。

        同一条 ``text`` 走 LRU 缓存（key 为全文，容量 16）。``_md_lock`` 串行
        ``reset`` + ``convert``。超过 ``_MD_RENDER_MAX_CHARS`` 时返回转义后的
        ``<pre><code>``，不进缓存。``needs_sandbox`` 选中的文本交给子进程渲染，
        见 ``_render_markdown_in_sandbox``。库抛出异常时也返回纯文本，并进缓存：
        调用方不会收到异常。原始 HTML 标签当文字，仅 ``<br>`` 为换行。
        """
        if not text:
            return ""
        if len(text) > _MD_RENDER_MAX_CHARS:
            return _render_plain_text_fallback(text)
        if _md_sandbox.needs_sandbox(text):
            return self._render_markdown_in_sandbox(text)
        with self._md_lock:
            if self.md is None:
                import markdown

                self.md = markdown.Markdown(
                    extensions=_MD_EXTENSIONS,
                    extension_configs=_MD_EXTENSION_CONFIGS,
                )

            cached = self._md_cache_get(text)
            if cached is not None:
                return cached

            try:
                self.md.reset()
                html = str(self.md.convert(text))
            except Exception as exc:
                # 例如嵌套太深的列表让库抛出 ``RecursionError``。实例的状态不可信，丢掉，下次重建。
                self.md = None
                _warn_plain_text(len(text), "渲染出错", f"（{type(exc).__name__}）")
                html = _render_plain_text_fallback(text)

            self._md_cache_put(text, html)
            return html

    def _render_markdown_in_sandbox(self, text: str) -> str:
        """在子进程里渲染可能很慢的文本；超时或失败时返回纯文本。

        ``_md_sandbox_lock`` 让子进程一次只跑一个，等锁的调用在轮到时先查缓存。
        ``_md_lock`` 只在查、写缓存时持有，子进程运行期间，短消息照常渲染。
        超时和失败的结果同样进缓存，面板轮询同一条消息不会反复起子进程；
        子进程起不来（``unavailable``）不进缓存，下一次再试。
        """
        with self._md_sandbox_lock:
            with self._md_lock:
                cached = self._md_cache_get(text)
            if cached is not None:
                return cached

            result = _md_sandbox.render_in_sandbox(
                text, _MD_EXTENSIONS, _MD_EXTENSION_CONFIGS
            )
            if result.html is not None:
                html = result.html
            else:
                what = {
                    "timeout": f"超过 {_md_sandbox.SANDBOX_TIMEOUT_S:g} 秒还没渲染完",
                    "unavailable": "子进程启动失败",
                }.get(result.reason, "渲染出错")
                detail = f"（{result.detail}）" if result.detail else ""
                _warn_plain_text(len(text), what, detail)
                html = _render_plain_text_fallback(text)

            if result.reason != "unavailable":
                with self._md_lock:
                    self._md_cache_put(text, html)
            return html

    def setup_routes(self) -> None:
        """注册页面、REST API、静态资源与 Mixin 路由。

        具体路径见各 Mixin；限流见 ``@self.limiter.limit`` 及构造时的 default_limits。
        """

        @self.app.before_request
        def _ensure_task_queue_hooks_for_task_requests() -> None:
            if request.path == "/api/config":
                self._ensure_task_queue_runtime_hooks_registered()

        @self.app.route("/")
        def index() -> ResponseReturnValue:
            """主页面路由：通过 Jinja2 原生渲染 web_ui.html 模板。"""
            return render_template("web_ui.html", **self._get_template_context())

        @self.app.route("/api/config")
        @self.limiter.limit("300 per minute")
        def get_api_config() -> ResponseReturnValue:
            """获取当前激活任务的配置信息
            ---
            tags:
              - System
            parameters:
              - name: html
                in: query
                type: string
                required: false
                description: |
                  传 ``0`` 时不在服务端渲染 Markdown，``prompt_html`` 返回空字符串，
                  ``prompt`` 原样不变。浏览器页面用 ``marked`` 在前端渲染 ``prompt``，从不读
                  ``prompt_html``，所以请求 ``/api/config?html=0``；VS Code webview 读
                  ``prompt_html``，不传该参数。其它取值都按没传处理。
                example: "0"
            responses:
              200:
                description: 当前任务配置
                schema:
                  type: object
                  properties:
                    prompt:
                      type: string
                      description: 提示文本（Markdown 原文）
                    prompt_html:
                      type: string
                      description: 渲染后的 HTML；请求带 ``html=0`` 时为空字符串
                    predefined_options:
                      type: array
                      nullable: true
                      items:
                        type: string
                      description: 预定义选项列表。没有任务时为 []；激活的任务没有选项时为 []，只有经 ``POST /api/tasks`` 创建且没传该字段的任务才是 null
                    predefined_options_defaults:
                      type: array
                      items:
                        type: boolean
                      description: 与 predefined_options 按位置对应的默认勾选状态
                    task_id:
                      type: string
                      nullable: true
                      description: 激活任务的 ID；没有任务可显示时为 null
                    auto_resubmit_timeout:
                      type: number
                      description: 超时时间（秒）
                    has_content:
                      type: boolean
                    initial_empty:
                      type: boolean
                    language:
                      type: string
                      enum: [auto, en, zh-CN, zh-TW]
                      description: web_ui.language 的当前值
                    persistent:
                      type: boolean
                      description: 恒为 true（保留字段，页面只把它写进调试日志）
                    remaining_time:
                      type: number
                      description: 倒计时剩余秒数。显示队列里的任务时是它当前剩余的秒数；队列里没有任务、回退到单任务页面时等于 auto_resubmit_timeout；队列里的任务都已完成时不返回
                    server_time:
                      type: number
                      description: 服务器当前时间（Unix timestamp 秒，客户端用来校准 remaining_time）；仅在显示任务队列里的任务时出现
                    deadline:
                      type: number
                      description: 截止时间（Unix timestamp 秒，created_at + auto_resubmit_timeout）；仅在显示任务队列里的任务时出现
                    feedback_placeholder:
                      type: string
                      nullable: true
                      description: interactive_feedback 的同名参数，没传为 null；仅在显示任务队列里的任务时出现
                    header_label:
                      type: string
                      nullable: true
                      description: interactive_feedback 的同名参数，没传为 null；仅在显示任务队列里的任务时出现
                    loop_id:
                      type: string
                      nullable: true
                      description: interactive_feedback 的同名参数，没传为 null；仅在显示任务队列里的任务时出现
                    loop_objective:
                      type: string
                      nullable: true
                      description: interactive_feedback 的同名参数，没传为 null；仅在显示任务队列里的任务时出现
                    loop_phase:
                      type: string
                      nullable: true
                      description: interactive_feedback 的同名参数，没传为 null；仅在显示任务队列里的任务时出现
                    success_criteria:
                      type: string
                      nullable: true
                      description: interactive_feedback 的同名参数，没传为 null；仅在显示任务队列里的任务时出现
                    iteration_label:
                      type: string
                      nullable: true
                      description: interactive_feedback 的同名参数，没传为 null；仅在显示任务队列里的任务时出现
              500:
                description: 服务器内部错误
            """
            try:
                # 浏览器用 ``?html=0`` 跳过服务端渲染；VS Code webview 不传该参数。
                want_html = request.args.get("html") != "0"
                try:
                    ui_lang = get_config().get_section("web_ui").get("language", "auto")
                except Exception:
                    ui_lang = "auto"

                task_queue = get_task_queue()
                active_task = task_queue.get_active_task()

                if active_task:
                    now_monotonic = time.monotonic()
                    remaining_time = _task_remaining_time(active_task, now_monotonic)
                    server_time = time.time()
                    return jsonify(
                        {
                            "prompt": active_task.prompt,
                            "prompt_html": (
                                self.render_markdown(active_task.prompt)
                                if want_html
                                else ""
                            ),
                            "predefined_options": active_task.predefined_options,
                            "predefined_options_defaults": (
                                _task_predefined_options_defaults(active_task)
                            ),
                            "task_id": active_task.task_id,
                            "auto_resubmit_timeout": active_task.auto_resubmit_timeout,
                            "remaining_time": remaining_time,
                            "server_time": server_time,
                            "deadline": active_task.created_at.timestamp()
                            + active_task.auto_resubmit_timeout,
                            "language": ui_lang,
                            "persistent": True,
                            "has_content": True,
                            "initial_empty": False,
                            "feedback_placeholder": getattr(
                                active_task, "feedback_placeholder", None
                            ),
                            "header_label": getattr(active_task, "header_label", None),
                            "loop_id": getattr(active_task, "loop_id", None),
                            "loop_objective": getattr(
                                active_task, "loop_objective", None
                            ),
                            "loop_phase": getattr(active_task, "loop_phase", None),
                            "success_criteria": getattr(
                                active_task, "success_criteria", None
                            ),
                            "iteration_label": getattr(
                                active_task, "iteration_label", None
                            ),
                        }
                    )
                else:
                    first_task = task_queue.get_first_incomplete_task()
                    if first_task is not None:
                        task_queue.set_active_task(first_task.task_id)
                        logger.info(f"自动激活第一个待处理任务: {first_task.task_id}")

                        now_monotonic = time.monotonic()
                        remaining_time = _task_remaining_time(first_task, now_monotonic)
                        server_time = time.time()
                        return jsonify(
                            {
                                "prompt": first_task.prompt,
                                "prompt_html": (
                                    self.render_markdown(first_task.prompt)
                                    if want_html
                                    else ""
                                ),
                                "predefined_options": first_task.predefined_options,
                                "predefined_options_defaults": (
                                    _task_predefined_options_defaults(first_task)
                                ),
                                "task_id": first_task.task_id,
                                "auto_resubmit_timeout": first_task.auto_resubmit_timeout,
                                "remaining_time": remaining_time,
                                "server_time": server_time,
                                "deadline": first_task.created_at.timestamp()
                                + first_task.auto_resubmit_timeout,
                                "language": ui_lang,
                                "persistent": True,
                                "has_content": True,
                                "initial_empty": False,
                                "feedback_placeholder": getattr(
                                    first_task, "feedback_placeholder", None
                                ),
                                "header_label": getattr(
                                    first_task, "header_label", None
                                ),
                                "loop_id": getattr(first_task, "loop_id", None),
                                "loop_objective": getattr(
                                    first_task, "loop_objective", None
                                ),
                                "loop_phase": getattr(first_task, "loop_phase", None),
                                "success_criteria": getattr(
                                    first_task, "success_criteria", None
                                ),
                                "iteration_label": getattr(
                                    first_task, "iteration_label", None
                                ),
                            }
                        )
                    elif task_queue.has_tasks():
                        logger.info("所有任务均已完成，显示无有效内容页面")
                        return jsonify(
                            {
                                "prompt": "",
                                "prompt_html": "",
                                "predefined_options": [],
                                "predefined_options_defaults": [],
                                "task_id": None,
                                "auto_resubmit_timeout": 0,
                                "language": ui_lang,
                                "persistent": True,
                                "has_content": False,
                                "initial_empty": False,
                            }
                        )

                    timeout_explicit = bool(
                        getattr(self, "_single_task_timeout_explicit", True)
                    )
                    with self._state_lock:
                        effective_timeout = int(self.current_auto_resubmit_timeout)
                        prompt_snapshot = str(self.current_prompt)
                        options_snapshot = list(self.current_options)
                        current_options_defaults = getattr(
                            self,
                            "current_options_defaults",
                            _MISSING_OPTION_DEFAULTS,
                        )
                        option_defaults_snapshot = (
                            []
                            if current_options_defaults is _MISSING_OPTION_DEFAULTS
                            else list(cast("Any", current_options_defaults))
                        )
                        task_id_snapshot = self.current_task_id
                        has_content_snapshot = bool(self.has_content)
                        initial_empty_snapshot = bool(self.initial_empty)

                    if not timeout_explicit:
                        try:
                            effective_timeout = (
                                _get_default_auto_resubmit_timeout_from_config()
                            )
                        except Exception:
                            pass
                        with self._state_lock:
                            self.current_auto_resubmit_timeout = effective_timeout

                    prompt_html = ""
                    if has_content_snapshot and want_html:
                        try:
                            prompt_html = self.render_markdown(prompt_snapshot)
                        except Exception as e:
                            logger.warning(
                                f"/api/config prompt 渲染失败: {e}", exc_info=True
                            )
                            prompt_html = ""
                    return jsonify(
                        {
                            "prompt": prompt_snapshot,
                            "prompt_html": prompt_html,
                            "predefined_options": options_snapshot,
                            "predefined_options_defaults": option_defaults_snapshot,
                            "task_id": task_id_snapshot,
                            "auto_resubmit_timeout": effective_timeout,
                            "remaining_time": effective_timeout,
                            "language": ui_lang,
                            "persistent": True,
                            "has_content": has_content_snapshot,
                            "initial_empty": initial_empty_snapshot,
                        }
                    )
            except Exception as e:
                logger.error(f"获取配置失败: {e}", exc_info=True)

                return jsonify(
                    {
                        "prompt": "",
                        "prompt_html": "",
                        "predefined_options": [],
                        "predefined_options_defaults": [],
                        "task_id": None,
                        "auto_resubmit_timeout": 0,
                        "language": "auto",
                        "persistent": True,
                        "has_content": False,
                        "initial_empty": True,
                    }
                ), 500

        @self.app.route("/api/close", methods=["POST"])
        def close_interface() -> ResponseReturnValue:
            """优雅关闭 Flask 服务器
            ---
            tags:
              - System
            responses:
              200:
                description: 关闭指令已接受
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    message:
                      type: string
            """

            threading.Timer(0.5, self.shutdown_server).start()
            return jsonify({"status": "success", "message": msg("server.shuttingDown")})

        @self.app.route("/api/health", methods=["GET"])
        def health_check() -> ResponseReturnValue:
            """健康检查端点

            MCP 服务靠它判断“这个端口上跑的是不是本服务”：HTTP 200 且 JSON 里
            ``status == "ok"`` 才算（别的程序占着端口、对任何路径都回 200 的情况，
            ``service_manager`` 不会当成本服务）。``version`` 供 MCP 服务发现连到的
            是另一个版本时打一条警告；老版本没有这个字段，缺了不算错。
            ---
            tags:
              - System
            responses:
              200:
                description: 服务正常运行
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: ok
                    version:
                      type: string
                      example: "1.8.12"
            """
            return jsonify({"status": "ok", "version": get_project_version()})

        @self.app.route("/api/capabilities", methods=["GET"])
        def capabilities() -> ResponseReturnValue:
            """返回服务器协议版本 / 声明的 features / build_id。

            前端在连接早期调用本端点，用于：
            - 依据 `protocol_version` 决定是否需要兼容模式或提示升级
            - 依据 `features` 决定是否启用某个 UI 入口

            `server_version` 是本包的版本号：已安装时读包的元数据，否则读仓库里的
            pyproject.toml；`build_id` 是环境变量 `AIIA_BUILD_ID` 的值，没设置时为空字符串。
            详见 `protocol.py`。
            ---
            tags:
              - System
            responses:
              200:
                description: 能力声明
                schema:
                  type: object
                  properties:
                    protocol_version:
                      type: string
                      example: "1.0.0"
                    server_version:
                      type: string
                      example: "1.5.18"
                    build_id:
                      type: string
                      example: ""
                      description: 环境变量 AIIA_BUILD_ID 的值；没设置时为空字符串
                    features:
                      type: object
            """
            build_id = os.environ.get("AIIA_BUILD_ID", "")
            return jsonify(get_capabilities(get_project_version(), build_id=build_id))

        @self.app.route("/api/time", methods=["GET"])
        def server_time() -> ResponseReturnValue:
            """返回服务器实时时钟与单调时钟（毫秒）。

            客户端用于 wall clock 对齐，避免前后端时间漂移导致 TTL / 动画错乱。
            详见 `protocol.py::get_server_clock`。
            ---
            tags:
              - System
            responses:
              200:
                description: 服务器时钟
                schema:
                  type: object
                  properties:
                    time_ms:
                      type: integer
                    monotonic_ms:
                      type: integer
            """
            return jsonify(get_server_clock())

        @self.app.route("/api/update-language", methods=["POST"])
        @self.limiter.limit("30 per minute")
        def update_language() -> ResponseReturnValue:
            """更新界面语言配置并持久化到 config.toml

            请求体必须是 JSON 对象，否则 400（``invalid_json`` / ``invalid_body``）；
            ``language`` 不在支持的取值里时也是 400（这时响应没有 ``error`` 字段）。
            对象里没有 ``language`` 视为 ``auto``。
            ---
            tags:
              - System
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                schema:
                  type: object
                  properties:
                    language:
                      type: string
                      enum: [auto, en, zh-CN, zh-TW]
                      default: auto
                      description: 界面语言；auto 表示跟随浏览器的语言，缺省按 auto 处理
            responses:
              200:
                description: 语言已保存
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [success]
                      description: 固定为 "success"
                    language:
                      type: string
                      enum: [auto, en, zh-CN, zh-TW]
                      description: 已保存的界面语言
                    persisted:
                      type: boolean
                      enum: [false]
                      description: |
                        仅在配置文件现在解析不了时出现（``ConfigManager.on_disk_config_invalid``），固定为 false：
                        语言已在本进程里生效，但没有写进文件，重启后会丢失（修好文件后要再选一次）。
                        写盘失败（目录只读、磁盘已满）要到后台线程真正写盘时才知道，不在其中。正常时没有这个字段。
              400:
                description: 请求体不是 JSON 对象，或语言不在支持的取值里（配置一概不改）
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    error:
                      type: string
                      enum: [invalid_json, invalid_body]
                      description: 仅请求体不合法时出现：invalid_json=无法解析或缺 JSON Content-Type，invalid_body=不是 JSON 对象
                    message:
                      type: string
                      description: 请求体不合法，或语言不受支持的人类可读说明
              500:
                description: 更新配置时发生未预期的错误；写盘失败不走这里（见 200 的 persisted）
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    message:
                      type: string
                      description: 人类可读的错误说明
            """
            data = require_json_object()
            try:
                lang = str(data.get("language", "auto")).strip()

                supported = ("auto", "en", "zh-CN", "zh-TW")
                if lang not in supported:
                    return jsonify(
                        {"status": "error", "message": f"不支持的语言: {lang}"}
                    ), 400

                config_mgr = get_config()
                config_mgr.update_section("web_ui", {"language": lang})

                not_persisted = persistence_note(config_mgr)
                if not_persisted:
                    logger.warning(
                        "界面语言只在内存里更新了：配置文件无法解析，没有写入（见前面的“加载配置文件失败”）"
                    )
                return jsonify({"status": "success", "language": lang, **not_persisted})
            except Exception as e:
                logger.error(f"更新语言配置失败: {e}", exc_info=True)
                return jsonify(
                    {"status": "error", "message": msg("notify.updateFailed")}
                ), 500

        self._setup_task_routes()
        self._setup_feedback_routes()
        self._setup_notification_routes()
        self._setup_skill_routes()
        self._setup_static_routes()
        self._setup_system_routes()

        from jinja2 import TemplateNotFound

        @self.app.errorhandler(TemplateNotFound)
        def handle_template_not_found(
            exc: TemplateNotFound,
        ) -> ResponseReturnValue:
            logger.error("Jinja2 模板缺失: %s", exc)
            from markupsafe import escape

            return (
                '<!DOCTYPE html><html lang="zh-CN"><head><meta charset="UTF-8">'
                "<title>模板文件未找到</title></head><body>"
                "<h1>模板文件未找到</h1>"
                f"<p>无法找到 {escape(str(exc))} 文件，请确保模板文件存在。</p>"
                "</body></html>",
                500,
            )

        from ai_intervention_agent.exceptions import AIAgentError

        @self.app.errorhandler(AIAgentError)
        def handle_agent_error(exc: AIAgentError) -> ResponseReturnValue:
            status = 500
            if exc.code == "not_found":
                status = 404
            elif exc.code == "validation":
                status = 400
            elif exc.code == "timeout":
                status = 504
            body: dict[str, Any] = {"success": False, "error": str(exc)}
            if exc.code:
                body["code"] = exc.code
            logger.warning(
                f"AIAgentError ({exc.code}): {exc}",
                exc_info=(type(exc), exc, exc.__traceback__),
            )
            return jsonify(body), status

        from werkzeug.exceptions import RequestEntityTooLarge

        self.app.register_error_handler(
            RequestEntityTooLarge, request_too_large_response
        )

        def wants_json_error() -> bool:
            """API 路径和要 JSON 的客户端拿 JSON 错误体，其余拿页面（404 / 405 共用）。"""
            from flask import request as _request

            accept_best = _request.accept_mimetypes.best or ""
            is_api_path = _request.path.startswith(("/api/", "/metrics"))
            return is_api_path or "json" in accept_best

        @self.app.errorhandler(404)
        def handle_404(exc: object) -> ResponseReturnValue:
            from flask import render_template
            from flask import request as _request

            if wants_json_error():
                return jsonify({"success": False, "error": "not_found"}), 404
            try:
                return (
                    render_template(
                        "not_found.html",
                        request_path=_request.path,
                    ),
                    404,
                )
            except Exception:
                from markupsafe import escape

                return (
                    '<!DOCTYPE html><html lang="en"><head><meta charset="UTF-8">'
                    "<title>Page not found</title></head><body>"
                    "<h1>404: page or question not found</h1>"
                    f"<p>Path: <code>{escape(_request.path)}</code></p>"
                    '<p><a href="/">Return to home</a></p>'
                    "</body></html>",
                    404,
                )

        from werkzeug.exceptions import MethodNotAllowed

        @self.app.errorhandler(405)
        def handle_405(exc: MethodNotAllowed) -> ResponseReturnValue:
            # Werkzeug 自己的 405 是一页 HTML，而 API 的其他错误都是 JSON；
            # 与 404 相同：API 路径返回 JSON，页面路径保持 Werkzeug 默认 HTML。
            if not wants_json_error():
                return exc.get_response()
            response = jsonify({"success": False, "error": "method_not_allowed"})
            response.status_code = 405
            if exc.valid_methods:
                response.headers["Allow"] = ", ".join(sorted(exc.valid_methods))
            return response

    def shutdown_server(self) -> None:
        """向本进程发送 SIGINT，触发 Flask 优雅退出。"""

        os.kill(os.getpid(), signal.SIGINT)

    def _get_template_context(self) -> dict[str, Any]:
        """构建 Jinja2 模板渲染上下文。

        返回 render_template('web_ui.html', **ctx) 所需的变量：csp_nonce / version /
        github_url / language / html_lang / html_dir / ios_a2hs_dismissed /
        feedback_text_max_bytes / inline_locale_json，以及每个静态资源的版本号
        （``css_version``、``app_version``、``locale_versions`` 等一组 ``*_version``）。

        ``ios_a2hs_dismissed``：用户是否已关掉 iOS「添加到主屏幕」横幅，
        读 ``[web_ui] ios_a2hs_hint_dismissed``，读不出来时为 ``False``。

        ``inline_locale_json``：lang 为 en/zh-CN/zh-TW 时内联 locale JSON，否则为
        ``None``。``static_dir`` 与静态资源版本号在模块级缓存，减少重复 ``stat``。
        """
        try:
            ui_lang = get_config().get_section("web_ui").get("language", "auto")
        except Exception:
            ui_lang = "auto"

        html_lang = ui_lang if ui_lang in ("en", "zh-CN", "zh-TW") else "en"

        primary_subtag = html_lang.lower().partition("-")[0]
        html_dir = "rtl" if primary_subtag in _RTL_LANG_PREFIXES else "ltr"

        static_dir = getattr(self, "_static_dir", None) or _get_module_static_dir()

        inline_locale_json: str | None = None
        if ui_lang in ("en", "zh-CN", "zh-TW"):
            locale_path = static_dir / "locales" / f"{ui_lang}.json"
            inline_locale_json = _read_inline_locale_json(str(locale_path))

        try:
            ios_a2hs_dismissed = bool(
                get_config().get_section("web_ui").get("ios_a2hs_hint_dismissed", False)
            )
        except Exception:
            ios_a2hs_dismissed = False

        # The byte limit of the answer text (MAX_FORM_MEMORY_SIZE). The counter under the
        # answer box measures the answer against it. The value is empty when there is no
        # usable limit (the counter then only counts). That includes a bare instance without
        # an app, as the context tests build one. It is a string, like every value that the
        # template interpolates with ``{{ }}``.
        app = getattr(self, "app", None)
        text_limit = app.config.get("MAX_FORM_MEMORY_SIZE") if app is not None else None
        feedback_text_max_bytes = (
            str(text_limit)
            if isinstance(text_limit, int)
            and not isinstance(text_limit, bool)
            and text_limit > 0
            else ""
        )

        return {
            "csp_nonce": self._get_csp_nonce(),
            "version": get_project_version(),
            "github_url": GITHUB_URL,
            "language": ui_lang,
            "html_lang": html_lang,
            "html_dir": html_dir,
            "ios_a2hs_dismissed": ios_a2hs_dismissed,
            "css_version": _compute_file_version(str(static_dir / "css" / "main.css")),
            "multi_task_version": _compute_file_version(
                str(static_dir / "js" / "multi_task.js")
            ),
            "theme_version": _compute_file_version(str(static_dir / "js" / "theme.js")),
            "app_version": _compute_file_version(str(static_dir / "js" / "app.js")),
            "prism_css_version": _compute_file_version(
                str(static_dir / "css" / "prism.css")
            ),
            "tri_state_panel_css_version": _compute_file_version(
                str(static_dir / "css" / "tri-state-panel.css")
            ),
            "mathjax_loader_version": _compute_file_version(
                str(static_dir / "js" / "mathjax-loader.js")
            ),
            "validation_utils_version": _compute_file_version(
                str(static_dir / "js" / "validation-utils.js")
            ),
            "keyboard_shortcuts_version": _compute_file_version(
                str(static_dir / "js" / "keyboard-shortcuts.js")
            ),
            "dom_security_version": _compute_file_version(
                str(static_dir / "js" / "dom-security.js")
            ),
            "notification_manager_version": _compute_file_version(
                str(static_dir / "js" / "notification-manager.js")
            ),
            "settings_manager_version": _compute_file_version(
                str(static_dir / "js" / "settings-manager.js")
            ),
            "image_upload_version": _compute_file_version(
                str(static_dir / "js" / "image-upload.js")
            ),
            "tri_state_panel_version": _compute_file_version(
                str(static_dir / "js" / "tri-state-panel.js")
            ),
            "tri_state_panel_loader_version": _compute_file_version(
                str(static_dir / "js" / "tri-state-panel-loader.js")
            ),
            "tri_state_panel_bootstrap_version": _compute_file_version(
                str(static_dir / "js" / "tri-state-panel-bootstrap.js")
            ),
            "lottie_min_version": _compute_file_version(
                str(static_dir / "js" / "lottie.min.js")
            ),
            "locale_versions": {
                "en": _compute_file_version(str(static_dir / "locales" / "en.json")),
                "zh-CN": _compute_file_version(
                    str(static_dir / "locales" / "zh-CN.json")
                ),
                "zh-TW": _compute_file_version(
                    str(static_dir / "locales" / "zh-TW.json")
                ),
                "pseudo": _compute_file_version(
                    str(static_dir / "locales" / "_pseudo" / "pseudo.json")
                ),
            },
            "i18n_js_version": _compute_file_version(
                str(static_dir / "js" / "i18n.js")
            ),
            "state_js_version": _compute_file_version(
                str(static_dir / "js" / "state.js")
            ),
            "marked_js_version": _compute_file_version(
                str(static_dir / "js" / "marked.js")
            ),
            "prism_min_js_version": _compute_file_version(
                str(static_dir / "js" / "prism.min.js")
            ),
            "feedback_textarea_height_version": _compute_file_version(
                str(static_dir / "js" / "feedback_textarea_height.js")
            ),
            "feedback_options_dock_version": _compute_file_version(
                str(static_dir / "js" / "feedback_options_dock.js")
            ),
            "feedback_char_counter_version": _compute_file_version(
                str(static_dir / "js" / "feedback_char_counter.js")
            ),
            "feedback_text_max_bytes": feedback_text_max_bytes,
            "feedback_drafts_version": _compute_file_version(
                str(static_dir / "js" / "feedback_drafts.js")
            ),
            "ios_a2hs_hint_version": _compute_file_version(
                str(static_dir / "js" / "ios_a2hs_hint.js")
            ),
            "feedback_submit_mode_version": _compute_file_version(
                str(static_dir / "js" / "feedback_submit_mode.js")
            ),
            "keyboard_shortcut_help_version": _compute_file_version(
                str(static_dir / "js" / "keyboard_shortcut_help.js")
            ),
            "slash_commands_version": _compute_file_version(
                str(static_dir / "js" / "slash-commands.js")
            ),
            # /icons/* is cached for a week (HTTP + service worker): a regenerated icon needs its own URL
            "apple_touch_icon_version": _compute_file_version(
                str(static_dir.parent / "icons" / "apple-touch-icon.png")
            ),
            "inline_locale_json": inline_locale_json,
        }

    def update_content(
        self,
        new_prompt: str,
        new_options: list[str] | None = None,
        new_task_id: str | None = None,
    ) -> None:
        """单任务模式：更新 ``current_prompt`` / 选项 / ``task_id`` 等实例字段。

        不修改 ``feedback_result``。前端通过 ``/api/config`` 轮询获取变化。日志只记长度。
        """
        with self._state_lock:
            self.current_prompt = new_prompt
            self.current_options = new_options if new_options is not None else []
            self.current_options_defaults = []
            self.current_task_id = new_task_id
            self.has_content = bool(new_prompt)
        if new_prompt:
            logger.info(
                f"内容已更新 (task_id: {new_task_id}, prompt_len: {len(new_prompt)})"
            )
        else:
            logger.info("内容已清空，显示无有效内容页面")

    _stale_minified_warned: set[str] = set()

    def _get_minified_file(
        self, directory: str | Path, filename: str, extension: str
    ) -> str:
        """若 ``.min`` 存在且不过期，返回 min 文件名；否则返回原名。

        已请求 ``.min.*`` 时不猜测。``.min`` 比源文件旧得超过 10 s 才算过期
        （见 ``copy_is_stale``：安装器写文件有先后，旧几毫秒不是改动）；过期时降级并
        WARN 一次（按路径去重）。
        """
        if f".min{extension}" in filename:
            return filename

        base_name = filename.replace(extension, "")
        minified_name = f"{base_name}.min{extension}"
        dir_path = Path(directory)
        minified_path = dir_path / minified_name
        source_path = dir_path / filename

        try:
            if not minified_path.exists():
                return filename
            min_mtime = minified_path.stat().st_mtime
            src_mtime = source_path.stat().st_mtime if source_path.exists() else 0.0
        except OSError:
            return filename

        if copy_is_stale(min_mtime, src_mtime):
            warn_key = str(minified_path)
            if warn_key not in self._stale_minified_warned:
                self._stale_minified_warned.add(warn_key)
                logger.warning(
                    "压缩版资源已过期：%s 的修改时间 %.0f 早于源文件 %s 的 %.0f，"
                    "改用源文件。修复：运行 `uv run python "
                    "scripts/minify_assets.py` 重新生成 .min 文件。",
                    minified_path.name,
                    min_mtime,
                    filename,
                    src_mtime,
                )
            return filename

        return minified_name

    def _get_file_version(self, file_path: str | Path) -> str:
        """返回文件 mtime 后 8 位作静态资源版本号；转调 ``_compute_file_version``。"""
        return _compute_file_version(str(file_path))

    def run(self) -> FeedbackResult:
        """用 Flask 开发服务器阻塞运行，直到关闭后返回 ``feedback_result``。

        生产环境请用 WSGI（``web_ui_wsgi``）。``debug`` 与 ``use_reloader`` 均为 False。
        """
        keep_stdio_from_raising()
        print("\nWeb 反馈界面已启动")

        if self.host == "0.0.0.0":
            print(f"监听地址：http://{self.host}:{self.port}")
            print(f"本机访问（推荐）：http://127.0.0.1:{self.port}")
            print(f"本机访问（推荐）：http://localhost:{self.port}")
            print(
                f"SSH 端口转发：ssh -L {self.port}:localhost:{self.port} user@remote_server"
            )
        else:
            print(f"请在浏览器中打开：http://{self.host}:{self.port}")

        if self.host in ("127.0.0.1", "localhost"):
            env_info = detect_remote_environment()
            if env_info["is_ssh"]:
                print(
                    f"⚠ 检测到 SSH 会话（source={env_info['ssh_source']}），"
                    "且 host=127.0.0.1。本地浏览器打不开上面的 URL。"
                )
                print(
                    "  方案 A（推荐）：在本地机器执行 "
                    f"`ssh -L {self.port}:127.0.0.1:{self.port} user@remote_host`，"
                    f"再访问 http://localhost:{self.port}"
                )
                print(
                    "  方案 B：重启时设置 "
                    "`AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0`。"
                    "这会让所有网卡都能访问，只在可信网络里用。"
                )
            elif env_info["is_wsl"]:
                print(
                    f"ℹ 检测到 WSL 环境（source={env_info['wsl_source']}）。"
                    "Windows 宿主机的浏览器一般能直接打开上面的 URL"
                    "（WSL2 会自动转发 localhost）。"
                    "WSL1 请改用 `AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0`。"
                )

        self._mdns_thread = threading.Thread(
            target=self._start_mdns_if_needed,
            name="ai-agent-mdns-register",
            daemon=True,
        )
        self._mdns_thread.start()

        try:
            if threading.current_thread() is threading.main_thread() and hasattr(
                signal, "SIGTERM"
            ):

                def _term_to_keyboard_interrupt(signum: int, frame: object) -> None:
                    del frame
                    raise KeyboardInterrupt(
                        f"signal {signum} → graceful web_ui shutdown"
                    )

                signal.signal(signal.SIGTERM, _term_to_keyboard_interrupt)
        except (ValueError, OSError) as sig_exc:
            logger.debug(f"无法注册 SIGTERM handler: {sig_exc}")

        print("🔄 页面将保持打开，可实时更新内容")
        print()

        try:
            try:
                # load_dotenv=False：Flask 默认会把工作目录（及上级）的 .env /
                # .flaskenv 灌进本进程的环境。MCP 服务通常就在用户的项目目录里启动，
                # 项目自己的密钥 / 代理 / FLASK_* 不该悄悄影响这个界面；工作目录被
                # 删掉后 find_dotenv 还会直接抛 FileNotFoundError。
                self.app.run(
                    host=self.host,
                    port=self.port,
                    debug=False,
                    use_reloader=False,
                    load_dotenv=False,
                )
            except KeyboardInterrupt:
                pass
        finally:
            self._stop_mdns()

        empty_result: FeedbackResult = {
            "user_input": "",
            "selected_options": [],
            "images": [],
        }
        return self.feedback_result or empty_result


def web_feedback_ui(
    prompt: str,
    predefined_options: list[str] | None = None,
    task_id: str | None = None,
    auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT,
    output_file: str | None = None,
    host: str = DEFAULT_BIND_INTERFACE,
    port: int = 8080,
    external_base_url: str = "",
    mdns_hostname: str = MDNS_DEFAULT_HOSTNAME,
    trusted_hosts: list[str] | None = None,
) -> FeedbackResult | None:
    """创建 ``WebFeedbackUI`` 并 ``run()``；可选把结果写入 ``output_file``（JSON）。

    ``output_file`` 非空时写盘后返回 ``None``，否则返回 ``FeedbackResult``。
    """
    auto_resubmit_timeout = validate_auto_resubmit_timeout(int(auto_resubmit_timeout))
    # 任务队列快照按端口区分，多实例不同端口互不共用文件。
    task_queue_singleton.bind_task_queue_to_port(port)
    ui = WebFeedbackUI(
        prompt,
        predefined_options,
        task_id,
        auto_resubmit_timeout,
        host,
        port,
        external_base_url,
        mdns_hostname,
        trusted_hosts,
    )
    result = ui.run()

    if output_file and result:
        output_path = Path(str(output_file)).expanduser()
        output_path.parent.mkdir(parents=True, exist_ok=True)

        with open(output_path, "w", encoding="utf-8") as f:
            json.dump(result, f, ensure_ascii=False, indent=2)
        return None

    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="运行 Web UI（交互反馈界面）")
    parser.add_argument(
        "--prompt",
        default="我已经实现了您请求的更改。",
        help="向用户展示的提示/问题（支持 Markdown）",
    )
    parser.add_argument(
        "--predefined-options",
        default="",
        help="预定义选项列表（用 ||| 分隔；为空表示无选项）",
    )
    parser.add_argument(
        "--task-id", default=None, help="任务 ID（可选；主要用于调试/脚本集成）"
    )
    parser.add_argument(
        "--auto-resubmit-timeout",
        type=int,
        default=AUTO_RESUBMIT_TIMEOUT_DEFAULT,
        help="自动回复倒计时（秒；0 表示关闭；非零值范围 [10, 3600]）",
    )
    parser.add_argument("--output-file", help="将反馈结果保存为 JSON 文件的路径")
    parser.add_argument(
        "--host",
        default=DEFAULT_BIND_INTERFACE,
        help="Web UI 监听地址（默认只监听本机；0.0.0.0 = 所有网卡）",
    )
    parser.add_argument("--port", type=int, default=8080, help="Web UI 监听端口")
    parser.add_argument(
        "--external-base-url",
        default="",
        help="反向代理或自定义域名的外部基地址（可选）",
    )
    parser.add_argument(
        "--mdns-hostname",
        default=MDNS_DEFAULT_HOSTNAME,
        help="mDNS 主机名（默认 ai.local）",
    )
    parser.add_argument(
        "--trusted-hosts",
        default="",
        help="额外允许的 Host，逗号分隔（例如 ai.example.com,10.0.0.5）",
    )
    args = parser.parse_args()

    configure_logging_from_config()

    predefined_options = (
        [opt for opt in args.predefined_options.split("|||") if opt]
        if args.predefined_options
        else None
    )
    trusted_hosts = (
        [item.strip() for item in args.trusted_hosts.split(",") if item.strip()]
        if args.trusted_hosts
        else None
    )

    result = web_feedback_ui(
        prompt=args.prompt,
        predefined_options=predefined_options,
        task_id=args.task_id,
        auto_resubmit_timeout=args.auto_resubmit_timeout,
        output_file=args.output_file,
        host=args.host,
        port=args.port,
        external_base_url=args.external_base_url,
        mdns_hostname=args.mdns_hostname,
        trusted_hosts=trusted_hosts,
    )
    if result:
        user_input = result.get("user_input", "")
        selected_options = result.get("selected_options")
        if not isinstance(selected_options, list):
            selected_options = []
        images = result.get("images")
        if not isinstance(images, list):
            images = []

        print("\n收到反馈:")
        if selected_options:
            from ai_intervention_agent.server_config import _options_one_per_line

            print("选择的选项:\n" + _options_one_per_line(selected_options))
        if user_input:
            print(f"用户输入: {user_input}")
        if images:
            print(f"包含 {len(images)} 张图片")
    sys.exit(0)
