"""共享类型定义（Pydantic 配置段模型；反馈载荷 TypedDict 的定义在 feedback_types）"""

from typing import Annotated, Any

from pydantic import BaseModel, BeforeValidator, ConfigDict

# 反馈载荷类型的定义只在 feedback_types（仅依赖标准库，Web UI 请求路径因此不必导入 pydantic）；
# 这里重新导出，供沿用旧导入路径的代码继续使用，不能在本模块再定义一份。
from ai_intervention_agent import bark_options
from ai_intervention_agent.feedback_types import FeedbackImage as FeedbackImage
from ai_intervention_agent.feedback_types import FeedbackResult as FeedbackResult
from ai_intervention_agent.local_images import DEFAULT_IMAGE_DIRS, normalize_image_dirs
from ai_intervention_agent.prompt_switching import (
    RESUBMIT_MODE_DEFAULT,
    normalize_resubmit_followups,
    normalize_resubmit_mode,
    normalize_suffix_presets,
)
from ai_intervention_agent.skill_catalog import DEFAULT_SKILL_DIRS, normalize_skill_dirs
from ai_intervention_agent.web_ui_validators import (
    DEFAULT_BIND_INTERFACE,
    DEFAULT_TRUSTED_PROXY_HOPS,
    validate_trusted_proxy_hops,
)


def _coerce_bool(v: Any) -> Any:
    """TOML/JSON 安全布尔值转换（兼容字符串 "true"/"false"/数字 0/1）"""
    if isinstance(v, bool):
        return v
    if isinstance(v, (int, float)):
        return bool(v)
    if isinstance(v, str):
        s = v.strip().lower()
        if s in ("true", "1", "yes", "y", "on"):
            return True
        if s in ("false", "0", "no", "n", "off"):
            return False
    return v


def _coerce_int(v: Any) -> Any:
    """TOML/JSON 安全整数转换（兼容浮点数和数字字符串）"""
    if isinstance(v, bool):
        return int(v)
    if isinstance(v, int):
        return v
    try:
        return int(float(v))
    except (TypeError, ValueError, OverflowError):
        return v


def _clamp_int(min_val: int, max_val: int, default: int):
    """生成一个 BeforeValidator：将整数值钳位到 [min_val, max_val]，失败返回 default"""

    def _validator(v: Any) -> int:
        try:
            iv = int(float(v)) if not isinstance(v, bool) else int(v)
        except (TypeError, ValueError, OverflowError):
            return default
        return max(min_val, min(max_val, iv))

    return _validator


def _clamp_int_allow_zero(min_val: int, max_val: int, default: int):
    """生成一个 BeforeValidator：0 或负值 → 0（禁用），其余钳位到 [min_val, max_val]"""

    def _validator(v: Any) -> int:
        try:
            iv = int(float(v)) if not isinstance(v, bool) else int(v)
        except (TypeError, ValueError, OverflowError):
            return default
        if iv <= 0:
            return 0
        return max(min_val, min(max_val, iv))

    return _validator


def _clamp_float(min_val: float, max_val: float, default: float):
    """生成一个 BeforeValidator：将浮点值钳位到 [min_val, max_val]，失败返回 default"""

    def _validator(v: Any) -> float:
        try:
            fv = float(v)
        except (TypeError, ValueError, OverflowError):
            return default
        return max(min_val, min(max_val, fv))

    return _validator


def _coerce_float(v: Any) -> Any:
    """TOML/JSON 安全浮点转换"""
    try:
        return float(v)
    except (TypeError, ValueError, OverflowError):
        return v


def _coerce_str(v: Any) -> Any:
    """TOML/JSON 安全字符串转换（None → 默认由 Pydantic 处理）"""
    if v is None:
        return v
    return str(v)


SafeBool = Annotated[bool, BeforeValidator(_coerce_bool)]
SafeInt = Annotated[int, BeforeValidator(_coerce_int)]
SafeFloat = Annotated[float, BeforeValidator(_coerce_float)]
SafeStr = Annotated[str, BeforeValidator(_coerce_str)]


class NotificationSectionConfig(BaseModel):
    """notification TOML 配置段（与 notification_manager.NotificationConfig 区分）"""

    model_config = ConfigDict(extra="allow")

    enabled: SafeBool = True
    debug: SafeBool = False
    web_enabled: SafeBool = True
    auto_request_permission: SafeBool = True
    web_icon: SafeStr = "default"
    web_timeout: Annotated[int, BeforeValidator(_clamp_int(1, 600000, 5000))] = 5000
    system_enabled: SafeBool = False
    macos_native_enabled: SafeBool = True
    sound_enabled: SafeBool = True
    sound_mute: SafeBool = False
    sound_file: SafeStr = "default"
    sound_volume: Annotated[int, BeforeValidator(_clamp_int(0, 100, 80))] = 80
    mobile_optimized: SafeBool = True
    mobile_vibrate: SafeBool = True
    retry_count: Annotated[int, BeforeValidator(_clamp_int(0, 10, 3))] = 3
    retry_delay: Annotated[int, BeforeValidator(_clamp_int(0, 60, 2))] = 2
    bark_enabled: SafeBool = False
    bark_url: SafeStr = ""
    bark_device_key: SafeStr = ""
    bark_icon: SafeStr = ""
    bark_action: SafeStr = "none"
    bark_timeout: Annotated[int, BeforeValidator(_clamp_int(1, 300, 10))] = 10

    bark_url_template: SafeStr = "{base_url}/?task_id={task_id}"

    # 这些规范化函数不抛异常：坏值回默认，不会拖垮整段配置校验。
    bark_level: Annotated[str, BeforeValidator(bark_options.normalize_bark_level)] = (
        bark_options.BARK_LEVEL_DEFAULT
    )
    bark_volume: Annotated[int, BeforeValidator(bark_options.normalize_bark_volume)] = (
        bark_options.BARK_VOLUME_DEFAULT
    )
    bark_sound: Annotated[str, BeforeValidator(bark_options.normalize_bark_sound)] = ""
    bark_call: Annotated[bool, BeforeValidator(bark_options.as_flag)] = False
    bark_group: Annotated[str, BeforeValidator(bark_options.normalize_bark_line)] = ""
    bark_is_archive: Annotated[
        str, BeforeValidator(bark_options.normalize_bark_is_archive)
    ] = bark_options.BARK_IS_ARCHIVE_DEFAULT
    bark_ttl: Annotated[int, BeforeValidator(bark_options.normalize_bark_ttl)] = 0
    bark_subtitle: Annotated[str, BeforeValidator(bark_options.normalize_bark_line)] = (
        ""
    )
    bark_image: Annotated[str, BeforeValidator(bark_options.normalize_bark_image)] = ""
    bark_markdown: Annotated[bool, BeforeValidator(bark_options.as_flag)] = False
    bark_retract: Annotated[bool, BeforeValidator(bark_options.as_flag)] = False


class WebUISectionConfig(BaseModel):
    """web_ui TOML 配置段"""

    model_config = ConfigDict(extra="allow")

    # 不决定监听地址：监听地址取 ``network_security.bind_interface``。
    host: SafeStr = "127.0.0.1"
    port: Annotated[int, BeforeValidator(_clamp_int(1, 65535, 8080))] = 8080
    language: SafeStr = "auto"
    debug: SafeBool = False
    http_request_timeout: Annotated[int, BeforeValidator(_clamp_int(1, 600, 30))] = 30
    http_max_retries: Annotated[int, BeforeValidator(_clamp_int(0, 20, 3))] = 3
    http_retry_delay: Annotated[float, BeforeValidator(_clamp_float(0, 60, 1.0))] = 1.0

    log_level: SafeStr = "WARNING"

    external_base_url: SafeStr = ""

    ios_a2hs_hint_dismissed: SafeBool = False

    # 新版 MCP 服务发现端口上有一个空闲的旧版 Web UI 时，要不要停掉它换成自己的版本。
    replace_older_web_ui: SafeBool = True


class MdnsSectionConfig(BaseModel):
    """mdns TOML 配置段"""

    model_config = ConfigDict(extra="allow")

    enabled: SafeBool | str = "auto"
    hostname: SafeStr = "ai.local"
    service_name: SafeStr = "AI Intervention Agent"
    auto_refresh: SafeBool = True


class NetworkSecuritySectionConfig(BaseModel):
    """network_security TOML 配置段"""

    model_config = ConfigDict(extra="allow")

    bind_interface: SafeStr = DEFAULT_BIND_INTERFACE
    allowed_networks: list[str] = [
        "127.0.0.0/8",
        "::1/128",
        "192.168.0.0/16",
        "10.0.0.0/8",
        "172.16.0.0/12",
    ]
    blocked_ips: list[str] = []

    trusted_hosts: list[str] = []
    trusted_proxy_hops: Annotated[int, BeforeValidator(validate_trusted_proxy_hops)] = (
        DEFAULT_TRUSTED_PROXY_HOPS
    )
    access_control_enabled: SafeBool = True

    api_token: SafeStr = ""

    api_token_rotated_at: SafeStr = ""


class FeedbackSectionConfig(BaseModel):
    """feedback TOML 配置段"""

    model_config = ConfigDict(extra="allow")

    backend_max_wait: Annotated[int, BeforeValidator(_clamp_int(10, 7200, 600))] = 600
    frontend_countdown: Annotated[
        int, BeforeValidator(_clamp_int_allow_zero(10, 3600, 240))
    ] = 240
    resubmit_prompt: SafeStr = "请立即调用 interactive_feedback 工具"
    resubmit_followups: Annotated[
        list[str], BeforeValidator(normalize_resubmit_followups)
    ] = []
    resubmit_mode: Annotated[str, BeforeValidator(normalize_resubmit_mode)] = (
        RESUBMIT_MODE_DEFAULT
    )
    prompt_suffix: SafeStr = "\n请积极调用 interactive_feedback 工具"
    prompt_suffix_presets: Annotated[
        list[dict[str, str]], BeforeValidator(normalize_suffix_presets)
    ] = []
    skill_dirs: Annotated[list[str], BeforeValidator(normalize_skill_dirs)] = list(
        DEFAULT_SKILL_DIRS
    )
    local_image_dirs: Annotated[list[str], BeforeValidator(normalize_image_dirs)] = (
        list(DEFAULT_IMAGE_DIRS)
    )


SECTION_MODELS: dict[str, type[BaseModel]] = {
    "notification": NotificationSectionConfig,
    "web_ui": WebUISectionConfig,
    "mdns": MdnsSectionConfig,
    "network_security": NetworkSecuritySectionConfig,
    "feedback": FeedbackSectionConfig,
}


NotificationConfig = NotificationSectionConfig
MdnsConfig = MdnsSectionConfig
NetworkSecurityConfig = NetworkSecuritySectionConfig
FeedbackConfig = FeedbackSectionConfig
