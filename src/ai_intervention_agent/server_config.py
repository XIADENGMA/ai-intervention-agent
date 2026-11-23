"""MCP 服务器配置与工具函数：配置数据类、常量、输入验证、响应解析。"""

from __future__ import annotations

import base64
import re
import unicodedata
import uuid
from typing import TYPE_CHECKING, Any, ClassVar, Literal, overload

from pydantic import BaseModel, Field, field_validator

from ai_intervention_agent.config_manager import get_config
from ai_intervention_agent.config_utils import (
    clamp_value,
    get_compat_config,
    truncate_string,
)
from ai_intervention_agent.dir_settings import safe_cwd
from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.prompt_switching import (
    RESUBMIT_MODE_DEFAULT,
    normalize_resubmit_followups,
    normalize_resubmit_mode,
    normalize_suffix_presets,
    pick_prompt_suffix,
    pick_resubmit_prompt,
)
from ai_intervention_agent.runtime_constants import (
    AUTO_RESUBMIT_TIMEOUT_DEFAULT,
    AUTO_RESUBMIT_TIMEOUT_MAX,
    AUTO_RESUBMIT_TIMEOUT_MIN,
    BACKEND_BUFFER,
    BACKEND_MIN,
    FEEDBACK_TIMEOUT_DEFAULT,
    FEEDBACK_TIMEOUT_MAX,
    FEEDBACK_TIMEOUT_MIN,
)

if TYPE_CHECKING:
    # 仅出现在字符串化的类型注解中，ruff 看不到使用，所以用 noqa 显式声明。
    from mcp.types import ContentBlock, ImageContent, TextContent  # noqa: F401


_mcp_types_module: Any = None


def _lazy_mcp_types() -> Any:
    """懒加载并缓存 ``mcp.types`` 模块对象（线程安全：GIL + 幂等赋值）。"""
    global _mcp_types_module
    if _mcp_types_module is None:
        from mcp import types as _mcp_types

        _mcp_types_module = _mcp_types
    return _mcp_types_module


logger = EnhancedLogger(__name__)


PROMPT_MAX_LENGTH = 100_000
RESUBMIT_PROMPT_DEFAULT = "请立即调用 interactive_feedback 工具"
PROMPT_SUFFIX_DEFAULT = "\n请积极调用 interactive_feedback 工具"

MAX_MESSAGE_LENGTH = 1_000_000
MAX_OPTION_LENGTH = 10_000
# An option longer than MAX_OPTION_LENGTH is cut there and gets the mark, so the
# longest option the server ever shows (and so the longest one a user can tick) is
# MAX_STORED_OPTION_LENGTH. Submit routes must enforce the same stored cap.
OPTION_TRUNCATION_MARK = "..."
MAX_STORED_OPTION_LENGTH = MAX_OPTION_LENGTH + len(OPTION_TRUNCATION_MARK)


class WebUIConfig(BaseModel):
    """Web UI 服务配置。

    字段：host、port、language、timeout（配置文件里的键是 ``http_request_timeout``）、
    max_retries、retry_delay、external_base_url、mdns_hostname、trusted_hosts、
    replace_older_web_ui。
    """

    PORT_MIN: ClassVar[int] = 1
    PORT_MAX: ClassVar[int] = 65535
    PORT_PRIVILEGED: ClassVar[int] = 1024

    TIMEOUT_MIN: ClassVar[int] = 1
    TIMEOUT_MAX: ClassVar[int] = 600
    MAX_RETRIES_MIN: ClassVar[int] = 0
    MAX_RETRIES_MAX: ClassVar[int] = 20
    RETRY_DELAY_MIN: ClassVar[float] = 0.0
    RETRY_DELAY_MAX: ClassVar[float] = 60.0

    SUPPORTED_LANGS: ClassVar[tuple] = ("auto", "en", "zh-CN", "zh-TW")

    host: str
    port: int
    language: str = "auto"
    timeout: int = 30
    max_retries: int = 3
    retry_delay: float = 1.0
    external_base_url: str = ""
    mdns_hostname: str = "ai.local"
    trusted_hosts: list[str] = Field(default_factory=list)
    replace_older_web_ui: bool = True
    """``web_ui.replace_older_web_ui``：空闲的旧版 Web UI 要不要被换成本 MCP 服务的版本。"""

    @field_validator("language")
    @classmethod
    def validate_language(cls, v: str) -> str:
        if v not in cls.SUPPORTED_LANGS:
            logger.warning(
                "不支持的语言 '%s'，回退到 'auto'。支持的值: %s",
                v,
                ", ".join(cls.SUPPORTED_LANGS),
            )
            return "auto"
        return v

    @field_validator("port")
    @classmethod
    def validate_port(cls, v: int) -> int:
        if not (cls.PORT_MIN <= v <= cls.PORT_MAX):
            raise ValueError(
                f"端口号必须在 {cls.PORT_MIN}-{cls.PORT_MAX} 范围内，当前值: {v}"
            )
        if v < cls.PORT_PRIVILEGED:
            logger.warning(
                f"端口 {v} 是特权端口（<{cls.PORT_PRIVILEGED}），"
                f"可能需要 root/管理员权限才能绑定"
            )
        return v

    @field_validator("timeout")
    @classmethod
    def clamp_timeout(cls, v: int) -> int:
        # 警告里写配置文件里的键名（字段 ``timeout`` 对应 ``http_request_timeout``）
        return clamp_value(
            v, cls.TIMEOUT_MIN, cls.TIMEOUT_MAX, "web_ui.http_request_timeout"
        )

    @field_validator("max_retries")
    @classmethod
    def clamp_max_retries(cls, v: int) -> int:
        return clamp_value(
            v, cls.MAX_RETRIES_MIN, cls.MAX_RETRIES_MAX, "web_ui.http_max_retries"
        )

    @field_validator("retry_delay")
    @classmethod
    def clamp_retry_delay(cls, v: float) -> float:
        return clamp_value(
            v, cls.RETRY_DELAY_MIN, cls.RETRY_DELAY_MAX, "web_ui.http_retry_delay"
        )


class FeedbackConfig(BaseModel):
    """反馈配置，对应 ``config.toml`` 的 ``[feedback]`` 段。

    字段 ``timeout`` 读的是 ``backend_max_wait``，``auto_resubmit_timeout`` 读的是
    ``frontend_countdown``（用户在文件里看到的是后两个名字）；另有重调提示语、提示词后缀等。
    """

    timeout: int
    auto_resubmit_timeout: int
    resubmit_prompt: str
    prompt_suffix: str
    resubmit_followups: list[str] = []
    resubmit_mode: str = RESUBMIT_MODE_DEFAULT
    prompt_suffix_presets: list[dict[str, str]] = []

    @field_validator("timeout")
    @classmethod
    def clamp_timeout(cls, v: int) -> int:
        # 配置文件里现行的键是 backend_max_wait / frontend_countdown（timeout /
        # auto_resubmit_timeout 是旧名）；警告写用户在文件里看到的键名
        return clamp_value(
            v, FEEDBACK_TIMEOUT_MIN, FEEDBACK_TIMEOUT_MAX, "feedback.backend_max_wait"
        )

    @field_validator("auto_resubmit_timeout")
    @classmethod
    def clamp_auto_resubmit(cls, v: int) -> int:
        if v <= 0:
            return 0
        return clamp_value(
            v,
            AUTO_RESUBMIT_TIMEOUT_MIN,
            AUTO_RESUBMIT_TIMEOUT_MAX,
            "feedback.frontend_countdown",
        )

    @field_validator("resubmit_prompt")
    @classmethod
    def truncate_resubmit(cls, v: str) -> str:
        return truncate_string(
            v,
            PROMPT_MAX_LENGTH,
            "feedback.resubmit_prompt",
            default=RESUBMIT_PROMPT_DEFAULT,
        )

    @field_validator("prompt_suffix")
    @classmethod
    def truncate_suffix(cls, v: str) -> str:
        return truncate_string(
            v,
            PROMPT_MAX_LENGTH,
            "feedback.prompt_suffix",
        )

    @field_validator("resubmit_followups", mode="before")
    @classmethod
    def read_followups(cls, v: Any) -> list[str]:
        return normalize_resubmit_followups(v)

    @field_validator("resubmit_mode", mode="before")
    @classmethod
    def read_mode(cls, v: Any) -> str:
        return normalize_resubmit_mode(v)

    @field_validator("prompt_suffix_presets", mode="before")
    @classmethod
    def read_presets(cls, v: Any) -> list[dict[str, str]]:
        return normalize_suffix_presets(v)


def get_feedback_config() -> FeedbackConfig:
    """从配置文件加载反馈配置"""
    try:
        config_mgr = get_config()
        feedback_config = config_mgr.get_section("feedback")

        timeout = int(
            get_compat_config(
                feedback_config, "backend_max_wait", "timeout", FEEDBACK_TIMEOUT_DEFAULT
            )
        )
        auto_resubmit_timeout = int(
            get_compat_config(
                feedback_config,
                "frontend_countdown",
                "auto_resubmit_timeout",
                AUTO_RESUBMIT_TIMEOUT_DEFAULT,
            )
        )
        resubmit_prompt = str(
            feedback_config.get("resubmit_prompt", RESUBMIT_PROMPT_DEFAULT)
        )
        prompt_suffix = str(feedback_config.get("prompt_suffix", PROMPT_SUFFIX_DEFAULT))

        return FeedbackConfig(
            timeout=timeout,
            auto_resubmit_timeout=auto_resubmit_timeout,
            resubmit_prompt=resubmit_prompt,
            prompt_suffix=prompt_suffix,
            resubmit_followups=feedback_config.get("resubmit_followups", []),
            resubmit_mode=feedback_config.get("resubmit_mode", RESUBMIT_MODE_DEFAULT),
            prompt_suffix_presets=feedback_config.get("prompt_suffix_presets", []),
        )
    except (ValueError, TypeError) as e:
        logger.warning(f"获取反馈配置失败（类型错误），使用默认值: {e}", exc_info=True)
        return FeedbackConfig(
            timeout=FEEDBACK_TIMEOUT_DEFAULT,
            auto_resubmit_timeout=AUTO_RESUBMIT_TIMEOUT_DEFAULT,
            resubmit_prompt=RESUBMIT_PROMPT_DEFAULT,
            prompt_suffix=PROMPT_SUFFIX_DEFAULT,
        )
    except Exception as e:
        logger.warning(f"获取反馈配置失败，使用默认值: {e}", exc_info=True)
        return FeedbackConfig(
            timeout=FEEDBACK_TIMEOUT_DEFAULT,
            auto_resubmit_timeout=AUTO_RESUBMIT_TIMEOUT_DEFAULT,
            resubmit_prompt=RESUBMIT_PROMPT_DEFAULT,
            prompt_suffix=PROMPT_SUFFIX_DEFAULT,
        )


def calculate_backend_timeout(
    auto_resubmit_timeout: int, max_timeout: int = 0, infinite_wait: bool = False
) -> int:
    """计算后端等待超时（秒）。

    ``infinite_wait`` 为真时返回 0，表示无限等待。倒计时大于 0 时返回
    ``min(max(倒计时 + 缓冲, BACKEND_MIN), max_timeout)``，所以 ``max_timeout`` 小于
    ``BACKEND_MIN`` 时它说了算。倒计时是 0 或负数（前端不倒计时）时返回
    ``max(max_timeout, BACKEND_MIN)``。``max_timeout`` 不大于 0 时用
    ``feedback.backend_max_wait``。
    """
    if infinite_wait:
        return 0

    if max_timeout <= 0:
        feedback_config = get_feedback_config()
        max_timeout = feedback_config.timeout

    if auto_resubmit_timeout <= 0:
        return max(max_timeout, BACKEND_MIN)

    calculated = max(auto_resubmit_timeout + BACKEND_BUFFER, BACKEND_MIN)
    return min(calculated, max_timeout)


def get_feedback_prompts() -> tuple[str, str]:
    """获取 (resubmit_prompt, prompt_suffix)"""
    config = get_feedback_config()
    return config.resubmit_prompt, config.prompt_suffix


def pick_resubmit_text(first: str, attempt: int) -> str:
    """连续第 ``attempt`` 轮没人回答时，AI 该读的那句；``first`` 是第 1 轮的那句。

    配置里没有 ``resubmit_followups`` 时每一轮都是 ``first``。
    """
    config = get_feedback_config()
    return pick_resubmit_prompt(
        attempt, first, config.resubmit_followups, config.resubmit_mode
    )


def _append_prompt_suffix(
    text: str, *, loop_phase: str | None = None, header_label: str | None = None
) -> str:
    """为用户反馈类文本追加 prompt_suffix（若已存在则不重复追加）。

    ``loop_phase`` 和 ``header_label`` 是任务的两个值：``prompt_suffix_presets`` 里有项符合它们时，
    追加那一项的后缀。
    """
    config = get_feedback_config()
    prompt_suffix = pick_prompt_suffix(
        config.prompt_suffix, config.prompt_suffix_presets, loop_phase, header_label
    )
    if not prompt_suffix:
        return text
    return text if text.endswith(prompt_suffix) else (text + prompt_suffix)


@overload
def _make_resubmit_response(as_mcp: Literal[True] = ...) -> list: ...


@overload
def _make_resubmit_response(as_mcp: Literal[False]) -> dict: ...


def _make_resubmit_response(as_mcp: bool = True) -> list | dict:
    """创建错误/超时的重新提交响应"""
    resubmit_prompt, _ = get_feedback_prompts()
    if as_mcp:
        return [_lazy_mcp_types().TextContent(type="text", text=resubmit_prompt)]
    return {"text": resubmit_prompt}


def _normalize_option_default(value: Any) -> bool:
    """把任意输入归一化为 bool。

    bool 原样返回；数字非 0 为真；字符串 ``true``、``1``、``yes``、``y``、``on``、``selected``
    （不分大小写、去掉首尾空白）为真，其余字符串为假；其他类型为假。
    """
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)):
        return bool(value)
    if isinstance(value, str):
        return value.strip().lower() in {"true", "1", "yes", "y", "on", "selected"}
    return False


def validate_input_with_defaults(
    prompt: str, predefined_options: list | None = None
) -> tuple[str, list[str], list[bool]]:
    """验证清理输入：截断过长内容，过滤非法选项，并解析每项的"默认选中"状态。"""
    try:
        cleaned_prompt = prompt.strip()
    except AttributeError:
        # 这段文字连同工具提示一起返回给 MCP 客户端：用英文，并写客户端实际传的参数名
        # ``message``，不写本函数自己的参数名 ``prompt``。
        if prompt is None:
            raise ValueError("message is required") from None
        raise ValueError(
            f"message must be a string, got {type(prompt).__name__}"
        ) from None
    if len(cleaned_prompt) > MAX_MESSAGE_LENGTH:
        logger.warning(
            f"prompt 长度过长 ({len(cleaned_prompt)} 字符)，只保留前 {MAX_MESSAGE_LENGTH} 个字符并加省略号"
        )
        cleaned_prompt = cleaned_prompt[:MAX_MESSAGE_LENGTH] + "..."

    cleaned_options, cleaned_defaults = clean_predefined_options(predefined_options)
    return cleaned_prompt, cleaned_options, cleaned_defaults


def clean_predefined_options(
    predefined_options: list | None,
) -> tuple[list[str], list[bool]]:
    """清理选项：任务显示的标签，以及同一位置上 AI 是否推荐它。

    ``interactive_feedback``（经 ``validate_input_with_defaults``）和 ``POST /api/tasks``
    共用这一份规则，入口不同结果一致：标签去掉首尾空白，
    空白标签连同它的推荐一起丢掉，超过 ``MAX_OPTION_LENGTH`` 的标签截到这个长度并加
    ``OPTION_TRUNCATION_MARK``。
    """
    cleaned_options: list[str] = []
    cleaned_defaults: list[bool] = []
    if predefined_options:
        for option in predefined_options:
            label_raw: Any = None
            default_raw: Any = False

            if isinstance(option, str):
                label_raw = option
            elif isinstance(option, dict):
                label_raw = (
                    option.get("label")
                    if option.get("label") is not None
                    else option.get("text")
                    if option.get("text") is not None
                    else option.get("value")
                )
                default_raw = (
                    option.get("default")
                    if option.get("default") is not None
                    else option.get("selected")
                    if option.get("selected") is not None
                    else option.get("checked")
                )
            elif isinstance(option, (list, tuple)) and len(option) >= 1:
                label_raw = option[0]
                if len(option) >= 2:
                    default_raw = option[1]
            else:
                logger.warning(f"跳过非法选项（既不是字符串也不是对象）: {option!r}")
                continue

            if not isinstance(label_raw, str):
                logger.warning(f"跳过非字符串选项 label: {label_raw!r}")
                continue

            cleaned_option = label_raw.strip()
            if not cleaned_option:
                continue

            if len(cleaned_option) > MAX_OPTION_LENGTH:
                logger.warning(
                    f"选项过长 ({len(cleaned_option)} 字符)，只保留前 {MAX_OPTION_LENGTH} 个字符并加省略号"
                )
                cleaned_option = (
                    cleaned_option[:MAX_OPTION_LENGTH] + OPTION_TRUNCATION_MARK
                )

            cleaned_options.append(cleaned_option)
            cleaned_defaults.append(_normalize_option_default(default_raw))

    return cleaned_options, cleaned_defaults


def validate_input(
    prompt: str, predefined_options: list | None = None
) -> tuple[str, list[str]]:
    """验证清理输入：截断过长内容，过滤非法选项（向后兼容签名）。"""
    cleaned_prompt, cleaned_options, _ = validate_input_with_defaults(
        prompt, predefined_options
    )
    return cleaned_prompt, cleaned_options


def _task_id_prefix() -> str:
    """任务 ID 里可读的项目前缀，保证能安全地放进任何位置。

    任务 ID 会进 URL 路径、查询串、CSS 属性选择器、HTML 属性和日志，所以前缀只保留
    任何语言的字母和数字、依附在它们后面的组合符号，以及 ``._-``；其余字符
    （``#``、``?``、``%``、引号、空白、emoji……）一律换成 ``-``，连续的 ``-`` 合并、
    首尾的去掉。工作目录已被删除或读不了、或者名字里没有可读字符时回落到 ``task``。
    """
    cwd = safe_cwd()
    name = cwd.name if cwd is not None else ""
    kept: list[str] = []
    for char in name:
        readable = char.isalnum() or char in "._-"
        attached_mark = (
            bool(kept)
            and kept[-1] != "-"
            and unicodedata.category(char).startswith("M")
        )
        kept.append(char if readable or attached_mark else "-")
    return re.sub(r"-{2,}", "-", "".join(kept)).strip("-") or "task"


def _generate_task_id() -> str:
    """生成全局唯一任务 ID（避免极端并发下碰撞）

    形如 ``<项目前缀>-<uuid4>``，前缀的清洗规则见 ``_task_id_prefix``。
    """
    return f"{_task_id_prefix()}-{uuid.uuid4()}"


def get_target_host(host: str) -> str:
    """将不可直连的监听地址转换为客户端可访问地址（如 localhost）

    返回的是主机地址，不是 URL 里的写法：IPv6 字面量不带方括号。它要原样交给
    ``getaddrinfo`` 之类的套接字接口（``is_web_service_running``），拼 URL 请用
    :func:`get_target_base_url` / :func:`format_url_host`。
    """
    return "localhost" if host in {"0.0.0.0", "::"} else host


def format_url_host(host: str) -> str:
    """主机放进 URL 时的写法：IPv6 字面量必须加方括号（``::1`` → ``[::1]``）。

    ``http://::1:8080`` 不是合法 URL（httpx 报 ``Invalid port: ':1:8080'``），
    ``http://[::1]:8080`` 才是。IPv4、主机名和已经带方括号的输入原样返回。
    """
    if ":" in host and not host.startswith("["):
        return f"[{host}]"
    return host


def get_target_base_url(host: str, port: int) -> str:
    """MCP 服务访问 Web UI 的基地址 ``http://<可直连主机>:<port>``。

    ``0.0.0.0`` / ``::`` 这类通配监听地址换成 ``localhost``，IPv6 字面量加方括号。
    """
    return f"http://{format_url_host(get_target_host(host))}:{port}"


def is_loopback_url(url: str) -> bool:
    """判断 URL 的 host 是否解析到本机回环地址。

    服务端监听用的通配地址 ``0.0.0.0`` / ``::`` 也算：它不是另一台设备能打开的地址。
    """
    if not isinstance(url, str):
        return False

    candidate = url.strip()
    if not candidate:
        return False

    try:
        from urllib.parse import urlparse

        parsed = urlparse(candidate)
    except (TypeError, ValueError):
        return False

    host = parsed.hostname
    if not host:
        return False

    host_lower = host.strip().lower()
    if host_lower in {"localhost", "127.0.0.1", "::1"}:
        return True

    try:
        from ipaddress import ip_address

        address = ip_address(host_lower)
    except (TypeError, ValueError):
        return False
    return bool(address.is_loopback or address.is_unspecified)


def resolve_external_base_url(
    web_ui_config: WebUIConfig | None = None,
    *,
    for_external_use: bool = False,
) -> str:
    """解析"对外可访问"的 Web UI 基地址，用于通知点击跳转等场景。"""
    try:
        config_mgr = get_config()
        web_section = config_mgr.get_section("web_ui") or {}
        mdns_section = config_mgr.get_section("mdns") or {}
        network_section = config_mgr.get_section("network_security") or {}
    except Exception as exc:
        logger.debug(f"读取 [web_ui] 配置失败，无法解析外部基地址: {exc}")
        web_section = {}
        mdns_section = {}
        network_section = {}

    explicit = (
        str(getattr(web_ui_config, "external_base_url", "") or "").strip()
        if web_ui_config is not None
        else ""
    )
    explicit = explicit or str(web_section.get("external_base_url", "") or "").strip()
    resolved = ""
    if explicit:
        if explicit.startswith(("http://", "https://")):
            resolved = explicit.rstrip("/")
        else:
            logger.warning(
                f"web_ui.external_base_url 必须以 http:// 或 https:// 开头，已忽略: {explicit!r}"
            )

    if not resolved:
        if web_ui_config is None:
            try:
                host = str(
                    network_section.get(
                        "bind_interface",
                        web_section.get("host", "127.0.0.1"),
                    )
                )
                port = int(web_section.get("port", 8080))
            except (TypeError, ValueError):
                return ""
        else:
            host = web_ui_config.host
            port = int(web_ui_config.port)

        if not host:
            return ""

        from ai_intervention_agent import web_ui_mdns_utils

        mdns_enabled = web_ui_mdns_utils.mdns_enabled(
            mdns_section.get("enabled", "auto"), host
        )

        # The name that the Web UI publishes: a name without a dot gets ``.local``, an empty
        # one is ``ai.local``. A link to ``http://ai:8080`` would point at nothing.
        hostname_setting = mdns_section.get("hostname", "ai.local")
        if isinstance(hostname_setting, str):
            hostname_setting = hostname_setting.strip().strip("/")
        mdns_hostname = web_ui_mdns_utils.normalize_mdns_hostname(hostname_setting)
        if mdns_enabled and mdns_hostname and "://" not in mdns_hostname:
            resolved = f"http://{mdns_hostname}:{port}"
        else:
            resolved = get_target_base_url(host, port)

    if for_external_use and resolved and is_loopback_url(resolved):
        logger.debug(
            "resolve_external_base_url(for_external_use=True): "
            f"丢弃回环地址结果 {resolved!r}，调用方将走无外部 base_url 降级路径"
        )
        return ""

    return resolved


def suggest_lan_base_url(port: int) -> str | None:
    """探测一个适合对外推送的 LAN base_url（``http://<lan-ipv4>:<port>``）。"""
    try:
        port_int = int(port)
    except (TypeError, ValueError):
        return None
    if port_int < 1 or port_int > 65535:
        return None

    try:
        from ai_intervention_agent.web_ui_mdns_utils import detect_best_publish_ipv4
    except Exception as exc:
        logger.debug(f"加载 web_ui_mdns_utils 失败，无法推荐 LAN base_url: {exc}")
        return None

    try:
        try:
            config_mgr = get_config()
            network_section = config_mgr.get_section("network_security") or {}
            web_section = config_mgr.get_section("web_ui") or {}
            bind_interface = str(
                network_section.get(
                    "bind_interface",
                    web_section.get("host", "127.0.0.1"),
                )
            )
        except Exception as exc:
            logger.debug(f"读取 bind_interface 失败，使用默认 127.0.0.1: {exc}")
            bind_interface = "127.0.0.1"

        ip = detect_best_publish_ipv4(bind_interface)
    except Exception as exc:
        logger.debug(f"detect_best_publish_ipv4 调用失败: {exc}")
        return None

    if not ip:
        return None
    return f"http://{ip}:{port_int}"


def _format_file_size(size: int) -> str:
    """格式化文件大小为人类可读格式"""
    if size < 1024:
        return f"{size} B"
    if size < 1024 * 1024:
        return f"{size / 1024:.1f} KB"
    return f"{size / (1024 * 1024):.1f} MB"


def _guess_mime_type_from_data(base64_data: str) -> str | None:
    """通过文件魔数猜测 MIME 类型"""
    try:
        snippet = base64_data[:256]
        snippet += "=" * ((4 - len(snippet) % 4) % 4)
        raw = base64.b64decode(snippet, validate=False)

        mime_signatures = [
            (b"\x89PNG\r\n\x1a\n", "image/png"),
            (b"\xff\xd8\xff", "image/jpeg"),
            (b"GIF87a", "image/gif"),
            (b"GIF89a", "image/gif"),
            (b"BM", "image/bmp"),
            (b"II*\x00", "image/tiff"),
            (b"MM\x00*", "image/tiff"),
            (b"\x00\x00\x01\x00", "image/x-icon"),
        ]

        for signature, mime_type in mime_signatures:
            if raw.startswith(signature):
                return mime_type

        if raw.startswith(b"RIFF") and len(raw) >= 12 and raw[8:12] == b"WEBP":
            return "image/webp"

    except Exception:
        pass
    return None


def _process_image(image: dict, index: int) -> tuple[ImageContent | None, str | None]:
    """处理单张图片，返回 (ImageContent, 文本描述)"""
    base64_data = image.get("data")
    if not isinstance(base64_data, str) or not base64_data.strip():
        logger.warning(f"图片 {index + 1} 的 data 字段无效: {type(base64_data)}")
        return None, f"=== 图片 {index + 1} ===\n处理失败: 图片数据无效"

    base64_data = base64_data.strip()

    inferred_mime_type: str | None = None
    if base64_data.startswith("data:") and ";base64," in base64_data:
        header, b64 = base64_data.split(",", 1)
        base64_data = b64.strip()
        if header.startswith("data:"):
            inferred_mime_type = header[5:].split(";", 1)[0].strip() or None

    content_type = (
        image.get("content_type")
        or image.get("mimeType")
        or image.get("mime_type")
        or inferred_mime_type
        or "image/jpeg"
    )

    content_type = str(content_type).strip()
    if ";" in content_type:
        content_type = content_type.split(";", 1)[0].strip()
    content_type = content_type.lower()
    if content_type == "image/jpg":
        content_type = "image/jpeg"

    if not content_type.startswith("image/"):
        guessed = _guess_mime_type_from_data(base64_data)
        content_type = guessed or "image/jpeg"

    filename = image.get("filename", f"image_{index + 1}")
    size = image.get("size", len(base64_data) * 3 // 4)
    text_desc = f"=== 图片 {index + 1} ===\n文件名: {filename}\n类型: {content_type}\n大小: {_format_file_size(size)}"

    return (
        _lazy_mcp_types().ImageContent(
            type="image", data=base64_data, mime_type=str(content_type)
        ),
        text_desc,
    )


def _options_one_per_line(options: list[str]) -> str:
    """每个选项一行、以 ``- `` 开头；选项内部的换行缩进两格。

    选项本身可以含逗号，拼成一行时 AI 无法区分边界。
    """
    return "\n".join("- " + option.replace("\n", "\n  ") for option in options)


def parse_structured_response(
    response_data: dict[str, Any] | None,
    *,
    loop_phase: str | None = None,
    header_label: str | None = None,
) -> list[ContentBlock]:
    """解析反馈数据为 MCP Content 列表。

    ``loop_phase`` 和 ``header_label`` 是任务的两个值，决定追加哪一个后缀（见 ``_append_prompt_suffix``）。
    """
    result: list[ContentBlock] = []
    text_parts: list[str] = []

    if not isinstance(response_data, dict):
        response_data = {}

    logger.debug(f"parse_structured_response 接收数据: {type(response_data)}")

    legacy_text = response_data.get("interactive_feedback")
    user_input = response_data.get("user_input", "") or ""
    if not user_input and isinstance(legacy_text, str) and legacy_text.strip():
        user_input = legacy_text

    selected_options_raw = response_data.get("selected_options")
    selected_options = (
        [str(x) for x in selected_options_raw if x is not None]
        if isinstance(selected_options_raw, list)
        else []
    )

    logger.debug(
        f"解析结果: user_input={len(user_input)}字符, options={len(selected_options)}个"
    )

    if selected_options:
        text_parts.append("选择的选项:\n" + _options_one_per_line(selected_options))
    if user_input:
        text_parts.append(f"用户输入: {user_input}")

    images = response_data.get("images") or ()
    for index, image in enumerate(images):
        if not isinstance(image, dict):
            continue
        try:
            img_content, text_desc = _process_image(image, index)
            if img_content:
                result.append(img_content)
            if text_desc:
                text_parts.append(text_desc)
        except Exception as e:
            logger.error(f"处理图片 {index + 1} 时出错: {e}", exc_info=True)
            text_parts.append(f"=== 图片 {index + 1} ===\n处理失败: {e!s}")

    combined_text = "\n\n".join(text_parts) if text_parts else "用户未提供任何内容"

    combined_text = _append_prompt_suffix(
        combined_text, loop_phase=loop_phase, header_label=header_label
    )

    _mt = _lazy_mcp_types()
    text_cls = _mt.TextContent
    image_cls = _mt.ImageContent

    result.append(text_cls(type="text", text=combined_text))

    logger.debug("最终返回结果:")
    for i, item in enumerate(result):
        if isinstance(item, text_cls):
            preview = item.text[:100] + ("..." if len(item.text) > 100 else "")
            logger.debug(f"  - [{i}] TextContent: '{preview}'")
        elif isinstance(item, image_cls):
            logger.debug(
                f"  - [{i}] ImageContent: mime_type={item.mime_type}, data_length={len(item.data)}"
            )
        else:
            logger.debug(f"  - [{i}] 未知类型: {type(item)}")

    return result
