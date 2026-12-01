"""统一管理 Web、声音、Bark、系统等多渠道通知（单例，线程安全）。"""

import json
import logging
import os
import random
import threading
import time
import uuid
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import UTC, datetime
from pathlib import Path
from typing import Any, ClassVar, cast

from pydantic import (
    BaseModel,
    ConfigDict,
    ValidationInfo,
    field_validator,
    model_validator,
)

from ai_intervention_agent import bark_options
from ai_intervention_agent.exceptions import NotificationError

try:
    from ai_intervention_agent.config_manager import get_config

    CONFIG_FILE_AVAILABLE = True
except ImportError:
    CONFIG_FILE_AVAILABLE = False

from ai_intervention_agent.config_utils import (
    clamp_value,
    validate_enum_value,
    write_text_owner_only,
)
from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.notification_models import (
    NotificationEvent,
    NotificationPriority,
    NotificationTrigger,
    NotificationType,
)

logger = EnhancedLogger(__name__)


_AS_COMPLETED_TIMEOUT_BUFFER_SECONDS = 5
_MISSING_STATS_FIELD = object()
_NOTIFICATION_LATENCY_INF_BUCKET = float("inf")


def _new_provider_stats() -> dict[str, Any]:
    """Return the default per-provider stats payload."""
    return {
        "attempts": 0,
        "success": 0,
        "failure": 0,
        "last_success_at": None,
        "last_failure_at": None,
        "last_error": None,
        "last_latency_ms": None,
        "latency_ms_total": 0,
        "latency_ms_count": 0,
        "success_streak": 0,
        "failure_streak": 0,
    }


def _get_or_create_provider_stats(
    stats_root: dict[str, Any], provider_name: str
) -> dict[str, Any]:
    """Return provider stats, allocating default dicts only when missing."""
    providers_obj = stats_root.get("providers", _MISSING_STATS_FIELD)
    if providers_obj is _MISSING_STATS_FIELD:
        providers_obj = {}
        stats_root["providers"] = providers_obj

    providers = cast("dict[str, Any]", providers_obj)
    try:
        stats_obj = providers[provider_name]
    except KeyError:
        stats_obj = _new_provider_stats()
        providers[provider_name] = stats_obj

    return cast("dict[str, Any]", stats_obj)


_INFLIGHT_FILE_NAME: str = "notification_inflight.json"
_INFLIGHT_SCHEMA_VERSION: int = 1
_INFLIGHT_TTL_SECONDS: int = 300
_COMPACT_JSON_SEPARATORS: tuple[str, str] = (",", ":")


def _get_inflight_file_dir() -> Path | None:
    """解析 in-flight 持久化文件所在目录。

    优先用 ``get_config().config_file`` 的 ``parent``，与配置文件同目录（Linux 多为
    ``~/.config/ai-intervention-agent/``，macOS 多为
    ``~/Library/Application Support/ai-intervention-agent/``）。

    config 模块不可用（例如单测隔离）时返回 ``None``，调用方应跳过持久化，勿写入 cwd。
    读 ``config_file`` 失败时记 DEBUG 并返回 ``None``。
    """
    if not CONFIG_FILE_AVAILABLE:
        return None
    try:
        return Path(get_config().config_file).parent
    except Exception as exc:
        logger.debug(f"解析 inflight 持久化目录失败，本次不持久化: {exc!r}")
        return None


def _interpreter_is_exiting() -> bool:
    """解释器是否已在退出流程中（``threading._shutdown`` 已启动）。

    退出时先跑 ``threading._shutdown``，再跑 ``atexit``；线程池 worker 会把
    ``ThreadPoolExecutor`` 标为已关闭，而此时 ``NotificationManager.shutdown()``
    可能尚未执行，``_shutdown_called`` 仍为 ``False``。主线程在 ``_shutdown`` 里
    会被标为已结束，``threading.main_thread().is_alive()`` 为 ``False`` 可据此判断。
    """
    return not threading.main_thread().is_alive()


_NOTIFICATION_WORKER_COUNT = len(NotificationType)


# 重试延迟再加 0 到 50% 的随机抖动，免得同时失败的几个事件在同一时刻一起重试。
_RETRY_DELAY_JITTER_RATIO = 0.5

# 网页和声音渠道在服务端只把数据写进事件的 metadata，没有代码读它：写进去就算"成功"
# （只有标题或正文为空、或写入出错时才返回失败）。所以事件里有 Bark 或系统通知时，
# 只看这两个渠道有没有送到：只有它们才真的把通知送出进程。
_SENDING_TYPES = frozenset({NotificationType.BARK, NotificationType.SYSTEM})


def _deciding_types(types: list[NotificationType]) -> list[NotificationType]:
    """决定事件是否送达、哪些渠道要重试的渠道：Bark 和系统通知；一个都没要求时才看其余渠道。"""
    sending = [t for t in types if t in _SENDING_TYPES]
    return sending or list(types)


class NotificationConfig(BaseModel):
    """通知全局与各渠道（Web、声音、Bark、系统等）的配置模型。"""

    model_config = ConfigDict(validate_assignment=True)

    enabled: bool = True
    debug: bool = False

    web_enabled: bool = True
    web_permission_auto_request: bool = True
    web_icon: str = "default"
    web_timeout: int = 5000

    sound_enabled: bool = True
    sound_volume: float = 0.8
    sound_file: str = "default"
    sound_mute: bool = False

    trigger_immediate: bool = True
    trigger_delay: int = 30
    trigger_repeat: bool = False
    trigger_repeat_interval: int = 60

    retry_count: int = 3
    retry_delay: int = 2
    fallback_enabled: bool = True

    mobile_optimized: bool = True
    mobile_vibrate: bool = True

    bark_enabled: bool = False
    bark_url: str = ""
    bark_device_key: str = ""
    bark_icon: str = ""
    bark_action: str = "none"
    bark_timeout: int = 10

    bark_url_template: str = "{base_url}/?task_id={task_id}"

    # Bark 可选参数：取值与规范化见 bark_options，此处只声明字段。
    bark_level: str = bark_options.BARK_LEVEL_DEFAULT
    bark_volume: int = bark_options.BARK_VOLUME_DEFAULT
    bark_sound: str = ""
    bark_call: bool = False
    bark_group: str = ""
    bark_is_archive: str = bark_options.BARK_IS_ARCHIVE_DEFAULT
    bark_ttl: int = 0
    bark_subtitle: str = ""
    bark_image: str = ""
    bark_markdown: bool = False
    bark_retract: bool = False

    system_enabled: bool = False
    macos_native_enabled: bool = True

    SOUND_VOLUME_MIN: ClassVar[float] = 0.0
    SOUND_VOLUME_MAX: ClassVar[float] = 1.0
    BARK_ACTIONS_VALID: ClassVar[tuple[str, ...]] = ("none", "url", "copy")

    @field_validator("sound_volume")
    @classmethod
    def clamp_sound_volume(cls, v: float) -> float:
        return clamp_value(
            v, cls.SOUND_VOLUME_MIN, cls.SOUND_VOLUME_MAX, "sound_volume"
        )

    @field_validator("retry_count", mode="before")
    @classmethod
    def coerce_retry_count(cls, v: Any) -> int:
        try:
            return max(0, min(10, int(v)))
        except (TypeError, ValueError):
            return 3

    @field_validator("retry_delay", mode="before")
    @classmethod
    def coerce_retry_delay(cls, v: Any) -> int:
        try:
            return max(0, min(60, int(v)))
        except (TypeError, ValueError):
            return 2

    @field_validator("bark_timeout", mode="before")
    @classmethod
    def coerce_bark_timeout(cls, v: Any) -> int:
        try:
            return max(1, min(300, int(v)))
        except (TypeError, ValueError):
            return 10

    @field_validator("bark_url", "bark_device_key", "bark_icon", mode="before")
    @classmethod
    def strip_bark_text(cls, v: Any) -> Any:
        """去掉首尾空白；从聊天或笔记复制的地址和密钥常带空格或换行。"""
        return v.strip() if isinstance(v, str) else v

    @field_validator(*bark_options.BARK_OPTION_NORMALIZERS, mode="before")
    @classmethod
    def normalize_bark_option(cls, v: Any, info: ValidationInfo) -> Any:
        """每个 Bark 可选参数按 ``bark_options`` 里它自己的规范化函数处理（从不抛异常，写坏的值回到默认）。"""
        assert info.field_name is not None
        return bark_options.BARK_OPTION_NORMALIZERS[info.field_name](v)

    @field_validator("bark_action")
    @classmethod
    def validate_bark_action(cls, v: str) -> str:
        v = v.strip()
        if v in cls.BARK_ACTIONS_VALID:
            return v
        if v.lower().startswith(("http://", "https://")):
            return v
        return validate_enum_value(v, cls.BARK_ACTIONS_VALID, "bark_action", "none")

    @model_validator(mode="after")
    def warn_bark_config(self) -> "NotificationConfig":
        if self.bark_url and not self._is_valid_url(self.bark_url):
            logger.warning(
                f"bark_url '{self.bark_url}' 格式无效，应以 http:// 或 https:// 开头"
            )
        if self.bark_enabled and not self.bark_device_key:
            logger.warning(
                "bark_enabled=True 但 bark_device_key 为空，Bark 通知将无法发送"
            )
        return self

    @staticmethod
    def _is_valid_url(url: str) -> bool:
        """验证 URL 格式是否有效（协议头不区分大小写）"""
        return url.lower().startswith(("http://", "https://"))

    @classmethod
    def from_config_file(cls) -> "NotificationConfig":
        """从配置文件 notification 段加载配置，sound_volume 自动转换 0-100 到 0.0-1.0

        注意：get_section() 已通过 Pydantic 段模型（NotificationSectionConfig）完成
        类型强转（SafeBool/ClampedInt）和范围钳位，此处不再做类型转换或范围检查；
        只有 ``sound_volume`` 要从 0-100 换算成 0.0-1.0。
        """
        if not CONFIG_FILE_AVAILABLE:
            logger.error("配置文件管理器不可用，无法初始化通知配置")
            raise NotificationError("配置文件管理器不可用", code="config_unavailable")

        config_mgr = get_config()
        cfg = config_mgr.get_section("notification")

        return cls(
            enabled=cfg.get("enabled", True),
            debug=cfg.get("debug", False),
            web_enabled=cfg.get("web_enabled", True),
            web_icon=cfg.get("web_icon", "default"),
            web_timeout=cfg.get("web_timeout", 5000),
            web_permission_auto_request=cfg.get("auto_request_permission", True),
            sound_enabled=cfg.get("sound_enabled", True),
            sound_file=cfg.get("sound_file", "default"),
            sound_volume=cfg.get("sound_volume", 80) / 100.0,
            sound_mute=cfg.get("sound_mute", False),
            mobile_optimized=cfg.get("mobile_optimized", True),
            mobile_vibrate=cfg.get("mobile_vibrate", True),
            retry_count=cfg.get("retry_count", 3),
            retry_delay=cfg.get("retry_delay", 2),
            bark_enabled=cfg.get("bark_enabled", False),
            bark_url=cfg.get("bark_url", ""),
            bark_device_key=cfg.get("bark_device_key", ""),
            bark_icon=cfg.get("bark_icon", ""),
            bark_action=cfg.get("bark_action", "none"),
            bark_timeout=cfg.get("bark_timeout", 10),
            bark_url_template=cfg.get(
                "bark_url_template", "{base_url}/?task_id={task_id}"
            ),
            **{
                key: cfg.get(key, default)
                for key, default in bark_options.BARK_OPTION_DEFAULTS.items()
            },
            system_enabled=cfg.get("system_enabled", False),
            macos_native_enabled=cfg.get("macos_native_enabled", True),
        )


class NotificationManager:
    """通知管理器单例：提供者注册、事件队列、配置与回调；线程安全。"""

    _instance = None
    _lock = threading.Lock()
    # 上次应用配置时的 ConfigManager.cache_epoch（-1 表示尚未应用）；类属性便于测试用实例刷新配置。
    _config_cache_epoch: int = -1

    def __new__(cls):
        """双重检查锁定创建单例"""
        if cls._instance is None:
            with cls._lock:
                if cls._instance is None:
                    cls._instance = super().__new__(cls)
                    cls._instance._initialized = False
        return cls._instance

    def __init__(self):
        """初始化配置、提供者字典、事件队列、线程池和回调"""

        if getattr(self, "_initialized", False):
            return

        with self.__class__._lock:
            if getattr(self, "_initialized", False):
                return

            try:
                self.config: NotificationConfig = NotificationConfig.from_config_file()
                logger.info("使用配置文件初始化通知管理器")
            except Exception as e:
                logger.error(f"配置文件加载失败: {e}", exc_info=True)
                raise NotificationError(
                    f"通知管理器初始化失败，无法加载配置文件: {e}",
                    code="init_failed",
                ) from e

            self._providers: dict[NotificationType, Any] = {}
            self._providers_lock = threading.Lock()

            self._event_queue: list[NotificationEvent] = []
            self._queue_lock = threading.Lock()

            self._config_lock = threading.Lock()

            self._config_file_mtime: float = 0.0
            self._config_cache_epoch: int = -1

            self._worker_thread = None
            self._stop_event = threading.Event()

            self._executor = ThreadPoolExecutor(
                max_workers=_NOTIFICATION_WORKER_COUNT,
                thread_name_prefix="NotificationWorker",
            )

            self._delayed_timers: dict[str, threading.Timer] = {}
            self._delayed_timers_lock = threading.Lock()
            self._shutdown_called: bool = False

            self._stats_lock = threading.Lock()
            self._stats: dict[str, Any] = {
                "events_total": 0,
                "events_succeeded": 0,
                "events_failed": 0,
                "attempts_total": 0,
                "retries_scheduled": 0,
                "last_event_id": None,
                "last_event_at": None,
                "providers": {},  # {type: {attempts/success/failure/last_error/...}}
            }

            self._provider_latency_histograms: dict[str, dict[str, Any]] = {}

            self._finalized_event_ids: dict[str, None] = {}
            self._finalized_max_size: int = 500

            self._inflight_persisted_ids: set[str] = set()
            self._inflight_seen_at_startup: list[dict[str, Any]] = []

            self._callbacks_lock = threading.Lock()
            self._callbacks: dict[str, list[Callable]] = {}

            self._initialized = True

            if self.config.debug:
                logger.setLevel(logging.DEBUG)
                logger.debug("通知管理器初始化完成（调试模式）")
            else:
                logger.info("通知管理器初始化完成")

            if self.config.bark_enabled:
                self._update_bark_provider()
                logger.info("已根据初始配置注册 Bark 通知提供者")

            try:
                self._inflight_seen_at_startup = self._load_persisted_inflight_events()
                if self._inflight_seen_at_startup:
                    logger.info(
                        "加载到 %d 条上次未发完的通知"
                        "（只出现在 stats 里，不会自动重发）",
                        len(self._inflight_seen_at_startup),
                    )
            except Exception as exc:
                logger.warning(
                    "读取未完成通知的记录失败，不恢复上次的通知: %s",
                    exc,
                    exc_info=True,
                )
                self._inflight_seen_at_startup = []

    def reset_for_testing(self) -> None:
        """Test-only：重置 ``notification_manager`` 单例状态。

        清空全局单例上的队列、统计、回调、延迟定时器与 inflight 记录，使
        ``from ai_intervention_agent.notification_manager import notification_manager``
        的调用方（例如 Web 路由）每条用例前看到一致的空状态。

        要独立对象用 ``_create_test_instance()``；要沿用同一单例引用但归零状态用本方法。
        ``tests/conftest.py`` 的 ``_isolate_config_and_notification_singletons`` 会在每条
        用例开始前自动调用 ``reset_for_testing()``；用例结束时它另外调用 ``shutdown`` 和
        ``restart``，不调用本方法。

        会重置：``_stats``（含 providers 子表）、``_callbacks``、``_delayed_timers``、
        ``_provider_latency_histograms``、``_finalized_event_ids``、``_event_queue``、
        ``_inflight_persisted_ids``、``_inflight_seen_at_startup``；pending 定时器会 cancel。

        不重置（保留 singleton integrity / lifecycle）：``config``（仍由 ConfigManager 控制）、
        ``_initialized``（避免再次触发 ``__init__`` 读配置文件）、``_executor``（由 shutdown 与
        restart 管理 lifecycle）、``_worker_thread`` 和 ``_stop_event``（没有代码使用它们，
        只在 ``__init__`` 里赋初值），以及 ``_stats_lock`` 等 lock 对象本身（只覆盖锁内 state，
        不替换 lock 实例）。

        请勿把本方法改成「全部清空」：替换并发中仍被持有的 lock 或 executor 会引入新的 flake。
        """
        with self._stats_lock:
            self._stats = {
                "events_total": 0,
                "events_succeeded": 0,
                "events_failed": 0,
                "attempts_total": 0,
                "retries_scheduled": 0,
                "last_event_id": None,
                "last_event_at": None,
                "providers": {},
            }
            self._provider_latency_histograms = {}
            self._finalized_event_ids = {}

        with self._queue_lock:
            self._event_queue = []

        with self._callbacks_lock:
            self._callbacks = {}

        with self._delayed_timers_lock:
            for timer in tuple(self._delayed_timers.values()):
                try:
                    timer.cancel()
                except Exception:
                    pass
            self._delayed_timers = {}

        with self._providers_lock:
            pass

        self._inflight_persisted_ids = set()
        self._inflight_seen_at_startup = []

    @classmethod
    def _create_test_instance(cls) -> "NotificationManager":
        """Test-only：返回字段与 ``__init__`` 对齐的独立实例。

        不读配置文件、不启动后台 worker、不加载 inflight；``config`` 为默认
        ``NotificationConfig()``，``_executor`` 为 ``None``，``_initialized`` 为 ``True``。
        多次调用返回不同对象，不是全局 ``_instance``。与 ``reset_for_testing()`` 互补：
        本方法给每个测试一个新的 manager 对象；``reset_for_testing()`` 则清空已存在的 singleton 状态。
        """
        inst = super().__new__(cls)
        inst._initialized = True

        inst.config = NotificationConfig()

        inst._stats_lock = threading.Lock()
        inst._providers_lock = threading.Lock()
        inst._callbacks_lock = threading.Lock()
        inst._delayed_timers_lock = threading.Lock()
        inst._queue_lock = threading.Lock()
        inst._config_lock = threading.Lock()

        inst._providers = {}
        inst._stats = {
            "events_total": 0,
            "events_succeeded": 0,
            "events_failed": 0,
            "attempts_total": 0,
            "retries_scheduled": 0,
            "last_event_id": None,
            "last_event_at": None,
            "providers": {},
        }
        inst._callbacks = {}
        inst._delayed_timers = {}
        inst._provider_latency_histograms = {}
        inst._finalized_event_ids = {}
        inst._event_queue = []

        inst._finalized_max_size = 500
        inst._config_file_mtime = 0.0
        inst._config_cache_epoch = -1

        inst._executor = None  # ty: ignore[invalid-assignment]
        inst._worker_thread = None
        inst._stop_event = threading.Event()
        inst._shutdown_called = False

        inst._inflight_persisted_ids = set()
        inst._inflight_seen_at_startup = []

        return inst

    def register_provider(
        self, notification_type: NotificationType, provider: Any
    ) -> None:
        """注册通知提供者（需实现 send(event) -> bool）"""
        old_provider: Any | None = None
        with self._providers_lock:
            old_provider = self._providers.get(notification_type)
            self._providers[notification_type] = provider
        if old_provider is not None and old_provider is not provider:
            self._safe_close_provider(old_provider)
        logger.debug(f"已注册通知提供者: {notification_type.value}")

    @staticmethod
    def _safe_close_provider(provider: Any) -> None:
        """尽力关闭 provider 资源（如 Bark 的 ``httpx.Client``），失败不抛异常。"""
        try:
            close = getattr(provider, "close", None)
            if callable(close):
                close()
        except Exception as e:
            logger.debug(f"关闭通知提供者资源失败（忽略）: {e}")

    # 通知发送延迟直方图桶（秒）：典型 50ms–10s，与 MCP 工具调用（秒级到数百秒）分开设桶。
    # ``+Inf`` 由快照 helper 按 count 追加，不在此元组中。
    _DEFAULT_LATENCY_BUCKETS_SECONDS: tuple[float, ...] = (
        0.05,
        0.1,
        0.25,
        0.5,
        1.0,
        2.5,
        5.0,
        10.0,
    )
    _DEFAULT_LATENCY_BUCKET_COUNTS: dict[float, int] = dict.fromkeys(
        _DEFAULT_LATENCY_BUCKETS_SECONDS, 0
    )
    """每个桶上界（秒）对应的计数，全部从 0 开始；每个 provider 复制一份。桶的取值见上方 ``#`` 注释。"""

    def _record_provider_latency_bucket(
        self, provider_name: str, duration_seconds: float
    ) -> None:
        """把一次 provider 发送耗时写入 latency histogram。

        须在已持有 ``self._stats_lock`` 的临界区内调用；本方法不再加锁。调用方
        ``_send_single_notification`` 的 latency 记录块在持锁时调用。

        边界处理：

        - ``duration_seconds`` < 0（时钟跳变，仅理论上）→ 静默丢弃；
        - 不存在的 provider → 自动初始化空状态；
        - 桶比较用 ``<=``（Prom histogram 标准约定 ``le="..."``）。
        """
        if duration_seconds < 0:
            return
        state = self._provider_latency_histograms.get(provider_name)
        if state is None:
            state = cast(
                "dict[str, Any]",
                {
                    "count": 0,
                    "sum_seconds": 0.0,
                    "buckets": self._DEFAULT_LATENCY_BUCKET_COUNTS.copy(),
                },
            )
            self._provider_latency_histograms[provider_name] = state
        state["count"] += 1
        state["sum_seconds"] += duration_seconds
        for upper in self._DEFAULT_LATENCY_BUCKETS_SECONDS:
            if duration_seconds <= upper:
                state["buckets"][upper] += 1

    def get_provider_latency_histograms_snapshot(
        self,
    ) -> dict[str, dict[str, Any]]:
        """返回 provider latency histogram 快照（深 copy）。

        形态与 ``mcp_tool_call_metrics.get_mcp_tool_call_latency_snapshot``
        对齐：``buckets`` 字典自动附加 ``+Inf`` 键，值 == count。
        若某 provider 还从未发送过，不出现在返回字典里。

        返回值是新建 dict，调用者修改不会污染内部状态。
        """
        with self._stats_lock:
            result: dict[str, dict[str, Any]] = {}
            for provider_name, state in self._provider_latency_histograms.items():
                buckets_copy = state["buckets"].copy()
                buckets_copy[_NOTIFICATION_LATENCY_INF_BUCKET] = state["count"]
                result[provider_name] = {
                    "count": state["count"],
                    "sum_seconds": state["sum_seconds"],
                    "buckets": buckets_copy,
                }
        return result

    def add_callback(self, event_name: str, callback: Callable) -> None:
        """添加事件回调（如 notification_sent, notification_fallback）"""
        with self._callbacks_lock:
            if event_name not in self._callbacks:
                self._callbacks[event_name] = []
            self._callbacks[event_name].append(callback)
        logger.debug(f"已添加回调: {event_name}")

    def trigger_callbacks(self, event_name: str, *args: Any, **kwargs: Any) -> None:
        """触发指定事件的所有回调，异常不中断后续回调"""
        with self._callbacks_lock:
            callbacks_raw = self._callbacks.get(event_name)
            callbacks = list(callbacks_raw) if callbacks_raw is not None else []

        for callback in callbacks:
            try:
                callback(*args, **kwargs)
            except Exception as e:
                logger.error(f"回调执行失败 {event_name}: {e}", exc_info=True)

    def send_notification(
        self,
        title: str,
        message: str,
        trigger: NotificationTrigger = NotificationTrigger.IMMEDIATE,
        types: list[NotificationType] | None = None,
        metadata: dict[str, Any] | None = None,
        priority: NotificationPriority | str = NotificationPriority.NORMAL,
        skip_unavailable: bool = False,
    ) -> str:
        """发送通知主入口，返回事件ID。types=None 时根据配置自动选择渠道。

        skip_unavailable=True 时，没有已注册提供者的渠道（配置里关闭或当前环境不支持）
        被直接丢弃，而不是算作发送失败并重试。
        系统通知的提供者只要环境支持就会注册，所以 system_enabled 在这里单独检查。

        一个渠道都不剩就不创建事件，返回 ""：``types`` 是空列表，或自动选择时配置里的渠道
        全关着（声音只开了静音也算）。事件一旦创建，就计入 ``events_total`` 并写进 in-flight
        文件，而没有渠道的事件永远走不到 ``_mark_event_finalized``；它会一直算"在飞行中"，
        重启后还会被当成"上次没投递出去"。
        """
        if not self.config.enabled:
            logger.debug("通知功能已禁用，跳过发送")
            return ""

        if getattr(self, "_shutdown_called", False):
            logger.debug("通知管理器已关闭，跳过发送")
            return ""

        created_at_ts = time.time()
        event_id = f"notification_{int(created_at_ts * 1000)}_{uuid.uuid4().hex[:8]}"

        if types is None:
            types = []
            if self.config.web_enabled:
                types.append(NotificationType.WEB)
            if self.config.sound_enabled and not self.config.sound_mute:
                types.append(NotificationType.SOUND)
            if self.config.bark_enabled:
                types.append(NotificationType.BARK)
            if self.config.system_enabled:
                types.append(NotificationType.SYSTEM)

        if skip_unavailable:
            with self._providers_lock:
                types = [t for t in types if t in self._providers]
            if not self.config.system_enabled:
                types = [t for t in types if t is not NotificationType.SYSTEM]

        if not types:
            logger.debug("没有可用的通知渠道，跳过发送")
            return ""

        event_priority = NotificationPriority.NORMAL
        if isinstance(priority, NotificationPriority):
            event_priority = priority
        elif isinstance(priority, str):
            try:
                event_priority = NotificationPriority(priority)
            except Exception:
                event_priority = NotificationPriority.NORMAL

        event = NotificationEvent(
            id=event_id,
            title=title,
            message=message,
            trigger=trigger,
            types=types,
            metadata=metadata or {},
            max_retries=self.config.retry_count,
            priority=event_priority,
        )

        try:
            with self._stats_lock:
                self._stats["events_total"] += 1
                self._stats["last_event_id"] = event_id
                self._stats["last_event_at"] = created_at_ts
        except Exception:
            pass

        with self._queue_lock:
            self._event_queue.append(event)

            max_keep = 200
            if len(self._event_queue) > max_keep:
                self._event_queue = self._event_queue[-max_keep:]

        try:
            self._track_event_inflight(event)
        except Exception as exc:
            logger.debug(
                "持久化 inflight event %s 失败（不影响主流程）: %s",
                event_id,
                exc,
            )

        logger.debug(f"通知事件已创建: {event_id} - {title}")

        if trigger == NotificationTrigger.IMMEDIATE:
            self._process_event(event)
        elif trigger == NotificationTrigger.DELAYED:
            if getattr(self, "_shutdown_called", False):
                logger.debug("通知管理器已关闭，跳过延迟通知调度")
                return event_id

            def _delayed_run():
                try:
                    self._process_event(event)
                finally:
                    with self._delayed_timers_lock:
                        self._delayed_timers.pop(event.id, None)

            timer = threading.Timer(self.config.trigger_delay, _delayed_run)
            timer.daemon = True
            with self._delayed_timers_lock:
                self._delayed_timers[event.id] = timer
            timer.start()

        return event_id

    def _mark_event_finalized(self, event: NotificationEvent, succeeded: bool) -> None:
        """标记事件完成状态，用于统计去重。

        异常不向上抛出，以免打断 ``_process_event``；失败时写 debug 日志，便于核对
        ``delivery_success_rate`` 与 ``events_in_flight``。
        """
        try:
            with self._stats_lock:
                if event.id in self._finalized_event_ids:
                    return
                self._finalized_event_ids[event.id] = None

                while len(self._finalized_event_ids) > self._finalized_max_size:
                    oldest_key = next(iter(self._finalized_event_ids))
                    del self._finalized_event_ids[oldest_key]
                if succeeded:
                    self._stats["events_succeeded"] += 1
                else:
                    self._stats["events_failed"] += 1

            try:
                self._untrack_event_inflight(event.id)
            except Exception as exc:
                logger.debug(
                    "摘除 inflight event %s 失败（不影响主流程）: %s",
                    event.id,
                    exc,
                )
        except Exception as e:
            logger.debug(
                "_mark_event_finalized stats update raised "
                f"(suppressed to keep _process_event flow intact): "
                f"event_id={event.id} succeeded={succeeded} "
                f"err={type(e).__name__}: {e}",
                exc_info=True,
            )

    def _schedule_retry(
        self,
        event: NotificationEvent,
        types: list[NotificationType] | None = None,
        delivered: bool = False,
    ) -> None:
        """使用 Timer 调度事件重试。

        延迟 = ``retry_delay`` + ``jitter``，``jitter`` ∈ [0,
        ``retry_delay`` * ``_RETRY_DELAY_JITTER_RATIO``]。``retry_delay
        == 0`` 时退化为「立即重试」（jitter 也跳过；比例和用意见模块级常量
        ``_RETRY_DELAY_JITTER_RATIO`` 上方的注释）。

        ``types`` 是要重试的渠道（缺省为事件的全部渠道），``delivered`` 是此前的几轮里
        是否已经送达；两者原样交给 ``_process_event``。
        """
        if getattr(self, "_shutdown_called", False):
            return

        try:
            base_delay = max(int(getattr(self.config, "retry_delay", 2)), 0)
        except (TypeError, ValueError):
            base_delay = 2

        if base_delay == 0:
            delay_seconds: float = 0.0
        else:
            jitter = random.uniform(0.0, base_delay * _RETRY_DELAY_JITTER_RATIO)
            delay_seconds = base_delay + jitter

        timer_key = f"{event.id}__retry_{event.retry_count}"

        def _retry_run():
            try:
                self._process_event(event, types, delivered)
            finally:
                with self._delayed_timers_lock:
                    self._delayed_timers.pop(timer_key, None)

        timer = threading.Timer(delay_seconds, _retry_run)
        timer.daemon = True
        with self._delayed_timers_lock:
            self._delayed_timers[timer_key] = timer
        timer.start()

    def _inflight_file_path(self) -> Path | None:
        """返回 inflight 持久化文件路径；无配置目录时返回 ``None``。"""
        base = _get_inflight_file_dir()
        if base is None:
            return None
        return base / _INFLIGHT_FILE_NAME

    def _track_event_inflight(self, event: NotificationEvent) -> None:
        """把事件 id 加入持久化集合并刷盘；入队后立刻调用，函数里自己拿 ``_queue_lock``。

        调用方不能已持有 ``_queue_lock``（它是普通 ``Lock``，不可重入）。

        ``getattr`` 兜底：绕开 ``__init__`` 的测试路径首次访问时补建空集合。
        """
        with self._queue_lock:
            ids = getattr(self, "_inflight_persisted_ids", None)
            if ids is None:
                self._inflight_persisted_ids = set()
                ids = self._inflight_persisted_ids
            ids.add(event.id)

            self._persist_inflight_unlocked()

    def _untrack_event_inflight(self, event_id: str) -> None:
        """从持久化集合摘除事件 id 并刷盘；集合空时删除磁盘文件。"""
        with self._queue_lock:
            ids = getattr(self, "_inflight_persisted_ids", None)
            if ids is None or event_id not in ids:
                return
            ids.discard(event_id)
            self._persist_inflight_unlocked()

    def _persist_inflight_unlocked(self) -> None:
        """在已持有 ``_queue_lock`` 时写盘；失败只记 debug，不抛异常。"""
        path = self._inflight_file_path()
        if path is None:
            return
        ids = getattr(self, "_inflight_persisted_ids", None)
        try:
            if not ids:
                try:
                    path.unlink(missing_ok=True)
                except OSError:
                    pass
                return

            saved_at_ts = time.time()
            saved_at_iso = datetime.fromtimestamp(saved_at_ts, UTC).isoformat()
            payload: dict[str, Any] = {
                "schema_version": _INFLIGHT_SCHEMA_VERSION,
                "saved_at": saved_at_iso,
                "events": [
                    {
                        **e.model_dump(mode="json"),
                        "saved_at_ts": saved_at_ts,
                    }
                    for e in self._event_queue
                    if e.id in ids
                ],
            }
            path.parent.mkdir(parents=True, exist_ok=True)
            tmp = path.with_suffix(path.suffix + ".tmp")
            # 文件里有通知的标题和正文，只让属主读写；经 replace 后新 inode 继承 tmp 的 0600，
            # 可收紧旧的 0644 文件。
            write_text_owner_only(
                tmp,
                json.dumps(
                    payload,
                    ensure_ascii=False,
                    separators=_COMPACT_JSON_SEPARATORS,
                ),
                # 读写均固定 UTF-8，避免本机 locale 写成 GBK 或漏写中文。
                encoding="utf-8",
                tighten_existing=True,
            )
            os.replace(tmp, path)
        except Exception as exc:
            logger.debug(
                "持久化 inflight events 失败（不影响主流程）: %s",
                exc,
            )

    def _load_persisted_inflight_events(self) -> list[dict[str, Any]]:
        """启动时从磁盘读 inflight 事件，返回 ``list[dict]``。

        任一失败均返回 ``[]`` 而不抛：
        - 文件不存在 → ``[]``；
        - JSON 解析失败 → ``[]`` + warn；
        - schema_version 不匹配 → ``[]`` + warn（未来加 migrator 时统一处理）；
        - events 不是 list / 元素不是 dict → 跳过单元；
        - ``saved_at_ts`` 距今超 ``_INFLIGHT_TTL_SECONDS`` → 过期丢弃；
        - 文件权限 / I/O 错误 → ``[]`` + warn。"""
        path = self._inflight_file_path()
        if path is None:
            return []
        try:
            raw = path.read_text(encoding="utf-8")
        except FileNotFoundError:
            return []
        except OSError as exc:
            logger.warning("读取未完成通知的记录文件失败，已跳过: %s", exc)
            return []

        try:
            data = json.loads(raw)
        except (json.JSONDecodeError, OSError) as exc:
            logger.warning("未完成通知的记录文件已损坏，已跳过: %s", exc)
            return []
        if not isinstance(data, dict):
            return []
        if data.get("schema_version") != _INFLIGHT_SCHEMA_VERSION:
            logger.warning(
                "未完成通知的记录文件的 schema_version 不匹配，已跳过: %s",
                data.get("schema_version"),
            )
            return []
        events = data.get("events")
        if not isinstance(events, list):
            return []

        now = time.time()
        filtered: list[dict[str, Any]] = []
        for entry in events:
            if not isinstance(entry, dict):
                continue
            saved_at_ts = entry.get("saved_at_ts", 0)
            if not isinstance(saved_at_ts, (int, float)):
                continue

            if now - saved_at_ts > _INFLIGHT_TTL_SECONDS:
                continue
            filtered.append(entry)
        return filtered

    def _process_event(
        self,
        event: NotificationEvent,
        types: list[NotificationType] | None = None,
        delivered: bool = False,
    ):
        """并行发送通知到各渠道；没送达的渠道单独重试，重试用尽仍没送达才降级。

        ``types`` 和 ``delivered`` 只在重试时传：``types`` 是这一轮要重发的渠道，
        ``delivered`` 是此前的几轮里已经有渠道送达了（哪些渠道算数见 ``_deciding_types``）。
        """

        if getattr(self, "_shutdown_called", False):
            logger.debug(f"通知管理器已关闭，跳过事件处理: {event.id}")
            return

        targets = list(event.types if types is None else types)

        try:
            logger.debug(f"处理通知事件: {event.id}")

            try:
                with self._stats_lock:
                    self._stats["attempts_total"] += 1
            except Exception:
                pass

            if not targets:
                logger.debug(f"通知事件无指定类型，跳过: {event.id}")
                return

            futures = {}
            try:
                for notification_type in targets:
                    future = self._executor.submit(
                        self._send_single_notification, notification_type, event
                    )
                    futures[future] = notification_type
            except RuntimeError as submit_err:
                if getattr(self, "_shutdown_called", False):
                    logger.debug(
                        f"_executor.submit 与 shutdown 竞态，跳过事件: "
                        f"{event.id} (submitted={len(futures)}/{len(targets)}, "
                        f"reason={submit_err})"
                    )

                    return
                if _interpreter_is_exiting():
                    logger.debug(
                        f"解释器正在退出，线程池已拒绝新任务，跳过事件: "
                        f"{event.id} (submitted={len(futures)}/{len(targets)}, "
                        f"reason={submit_err})"
                    )

                    return
                raise

            success_count = 0
            completed_count = 0
            total_count = len(futures)
            sent_types: set[NotificationType] = set()

            try:
                bark_timeout = max(int(getattr(self.config, "bark_timeout", 10)), 1)
                as_completed_timeout = (
                    bark_timeout + _AS_COMPLETED_TIMEOUT_BUFFER_SECONDS
                )
                for future in as_completed(futures, timeout=as_completed_timeout):
                    completed_count += 1
                    notification_type = futures[future]
                    try:
                        if future.result():
                            success_count += 1
                            sent_types.add(notification_type)
                    except Exception as e:
                        logger.warning(
                            f"通知发送异常 {notification_type.value}: {e}",
                            exc_info=True,
                        )
            except TimeoutError:
                unfinished_count = total_count - completed_count
                logger.warning(
                    f"通知发送部分超时: {event.id} - "
                    f"{completed_count}/{total_count} 完成，{unfinished_count} 未完成"
                )

                for future, notification_type in futures.items():
                    if not future.done():
                        cancelled = future.cancel()
                        if cancelled:
                            logger.debug(f"已取消排队任务: {notification_type.value}")
                        else:
                            logger.debug(
                                f"任务正在运行，无法取消: {notification_type.value}"
                            )

            self.trigger_callbacks("notification_sent", event, success_count)

            deciding = _deciding_types(event.types)
            delivered = delivered or any(t in sent_types for t in deciding)
            unsent: list[NotificationType] = [
                t for t in targets if t in deciding and t not in sent_types
            ]

            if unsent and event.retry_count < event.max_retries:
                event.retry_count += 1
                try:
                    with self._stats_lock:
                        self._stats["retries_scheduled"] += 1
                except Exception:
                    pass

                logger.warning(
                    f"通知渠道未送达：{', '.join(t.value for t in unsent)}，"
                    f"将在约 {self.config.retry_delay}s 后重试 "
                    f"({event.retry_count}/{event.max_retries}): {event.id}"
                )
                self._schedule_retry(event, unsent, delivered)
                self.trigger_callbacks("notification_retry_scheduled", event)
                return

            self._mark_event_finalized(event, succeeded=delivered)
            if delivered:
                logger.info(
                    f"通知发送完成: {event.id} - 成功 {success_count}/{total_count}"
                )
                if unsent:
                    logger.warning(
                        f"通知渠道重试后仍未送达: "
                        f"{', '.join(t.value for t in unsent)} ({event.id})"
                    )
            elif self.config.fallback_enabled:
                logger.warning(f"所有通知方式失败，启用降级处理: {event.id}")
                self._handle_fallback(event)

        except Exception as e:
            logger.error(f"处理通知事件失败: {event.id} - {e}", exc_info=True)

            if event.retry_count < event.max_retries:
                event.retry_count += 1
                try:
                    with self._stats_lock:
                        self._stats["retries_scheduled"] += 1
                except Exception:
                    pass
                logger.warning(
                    f"处理通知事件异常，将在约 {self.config.retry_delay}s 后重试 "
                    f"({event.retry_count}/{event.max_retries}): {event.id}"
                )
                self._schedule_retry(event, targets, delivered)
                self.trigger_callbacks("notification_retry_scheduled", event)
                return

            self._mark_event_finalized(event, succeeded=delivered)
            if not delivered and self.config.fallback_enabled:
                self._handle_fallback(event)

    def _send_single_notification(
        self, notification_type: NotificationType, event: NotificationEvent
    ) -> bool:
        """调用指定类型提供者发送通知，返回成功与否"""
        with self._providers_lock:
            provider = self._providers.get(notification_type)
        if not provider:
            logger.debug(f"未找到通知提供者: {notification_type.value}")

            try:
                with self._stats_lock:
                    stats = _get_or_create_provider_stats(
                        self._stats, notification_type.value
                    )
                    stats["attempts"] += 1
                    stats["failure"] += 1
                    stats["last_failure_at"] = time.time()
                    stats["last_error"] = "provider_not_registered"

                    stats["failure_streak"] = (
                        int(stats.get("failure_streak", 0) or 0) + 1
                    )
                    stats["success_streak"] = 0
            except Exception:
                pass
            return False

        try:
            try:
                with self._stats_lock:
                    stats = _get_or_create_provider_stats(
                        self._stats, notification_type.value
                    )
                    stats["attempts"] += 1
            except Exception:
                pass

            started_at = time.time()

            if hasattr(provider, "send"):
                ok = bool(provider.send(event))
            else:
                logger.error(f"通知提供者缺少 send 方法: {notification_type.value}")
                ok = False
            completed_at = time.time()
            latency_ms = max(int((completed_at - started_at) * 1000), 0)

            try:
                with self._stats_lock:
                    stats = _get_or_create_provider_stats(
                        self._stats, notification_type.value
                    )
                    stats["last_latency_ms"] = latency_ms
                    stats["latency_ms_total"] = int(
                        stats.get("latency_ms_total", 0) or 0
                    ) + int(latency_ms)
                    stats["latency_ms_count"] = (
                        int(stats.get("latency_ms_count", 0) or 0) + 1
                    )

                    self._record_provider_latency_bucket(
                        notification_type.value, latency_ms / 1000.0
                    )
                    if ok:
                        stats["success"] += 1
                        stats["last_success_at"] = completed_at
                        stats["last_error"] = None

                        stats["success_streak"] = (
                            int(stats.get("success_streak", 0) or 0) + 1
                        )
                        stats["failure_streak"] = 0
                    else:
                        stats["failure"] += 1
                        stats["last_failure_at"] = completed_at

                        last_error = None
                        if (
                            notification_type == NotificationType.BARK
                            and isinstance(event.metadata, dict)
                            and event.metadata.get("bark_error") is not None
                        ):
                            last_error = event.metadata.get("bark_error")
                        stats["last_error"] = (
                            str(last_error)[:800] if last_error is not None else None
                        )

                        stats["failure_streak"] = (
                            int(stats.get("failure_streak", 0) or 0) + 1
                        )
                        stats["success_streak"] = 0
            except Exception:
                pass

            return ok
        except Exception as e:
            logger.error(f"发送通知失败 {notification_type.value}: {e}", exc_info=True)

            try:
                with self._stats_lock:
                    stats = _get_or_create_provider_stats(
                        self._stats, notification_type.value
                    )
                    stats["failure"] += 1
                    stats["last_failure_at"] = time.time()
                    stats["last_error"] = f"{type(e).__name__}: {e}"[:800]

                    stats["failure_streak"] = (
                        int(stats.get("failure_streak", 0) or 0) + 1
                    )
                    stats["success_streak"] = 0
            except Exception:
                pass

            return False

    def retract_task(self, task_id: str, timeout: float | None = None) -> None:
        """任务结束（已答、超时、取消、退出）时撤回该任务的 Bark 推送。

        ``timeout`` 为 ``None``（平时）时交给 Bark 渠道自己的守护线程，立刻返回，调用方（MCP 的
        事件循环）不会被 Bark 服务器拖住，进程退出也不会等它；给了秒数时在当前线程里做，每个请求
        最多等这么久，用于进程退出（线程池那时已经不收新任务了）。Bark 渠道没开、这个任务没有
        推送要撤时什么也不做。从不抛异常。
        """
        try:
            with self._providers_lock:
                provider = self._providers.get(NotificationType.BARK)
            if timeout is not None:
                retract = getattr(provider, "retract", None)
                if retract is not None:
                    retract(task_id, timeout)
                return
            retract_later = getattr(provider, "retract_in_background", None)
            if retract_later is None or getattr(self, "_shutdown_called", False):
                return
            retract_later(task_id)
        except RuntimeError as exc:
            logger.debug(f"线程起不来或解释器正在退出，不撤回 Bark 推送: {exc}")
        except Exception as exc:
            logger.warning(f"撤回任务 {task_id} 的 Bark 推送出错（已忽略）: {exc}")

    def wait_for_retractions(self, timeout: float) -> bool:
        """等 Bark 渠道后台撤回做完，最多 ``timeout`` 秒；返回是否已全部结束。

        进程退出时用：撤回线程是守护线程，不等就可能还没把删除发出去进程就没了。没有 Bark 渠道
        就没有什么可等，返回 ``True``。从不抛异常。
        """
        try:
            with self._providers_lock:
                provider = self._providers.get(NotificationType.BARK)
            wait = getattr(provider, "wait_for_retractions", None)
            return True if wait is None else bool(wait(timeout))
        except Exception as exc:
            logger.warning(f"等待 Bark 推送撤回出错（已忽略）: {exc}")
            return False

    def _handle_fallback(self, event: NotificationEvent):
        """重试用完后，决定送达的渠道都没送到时，触发 notification_fallback 回调。

        决定送达的渠道是 Bark 和系统通知；一个都没要求时才看其余渠道（见 ``_deciding_types``）。
        """
        logger.info(f"执行降级处理: {event.id}")
        self.trigger_callbacks("notification_fallback", event)

    def shutdown(self, wait: bool = False, grace_period: float = 0.0) -> None:
        """关闭管理器，取消延迟 Timer 并关闭线程池（幂等）。

        参数：
            wait: ``True`` 时阻塞直到全部 worker 完成（与
                ``ThreadPoolExecutor.shutdown(wait=True)`` 同语义）；
                ``False`` 时仅取消 pending future、不等 in-flight。
            grace_period: ``wait=False`` 时的额外宽限窗口（秒）。
                取值 ``> 0`` 表示：在 ``shutdown`` 调用线程上 best-effort
                ``join`` 每个 worker 线程，最多累计 ``grace_period`` 秒，
                让正在跑的 Bark 请求和系统通知有机会自然收尾，避免
                ``atexit`` 阶段 in-flight 被切断后才意识到（log 已经
                关、进程已经在 cleanup）。超出 ``grace_period`` 即返回，worker 仍由
                主进程退出阶段 join（worker 默认 non-daemon）。

            未把 worker 标为 daemon：子类化 ``ThreadPoolExecutor`` 改私有
            ``_adjust_thread_count`` 跨 Python 版本不稳。``grace_period`` 只遍历
            ``_threads`` 做限时 join，不改线程池行为。典型宽限 1–3 秒，在送达通知与
            尽快退出之间折中。
        """
        if getattr(self, "_shutdown_called", False):
            return
        self._shutdown_called = True

        try:
            with self._delayed_timers_lock:
                timers = tuple(self._delayed_timers.values())
                self._delayed_timers.clear()
            for t in timers:
                try:
                    t.cancel()
                except Exception:
                    pass
        except Exception as e:
            logger.debug(f"取消延迟通知 Timer 失败（忽略）: {e}")

        try:
            self._executor.shutdown(wait=wait, cancel_futures=True)
        except TypeError:
            self._executor.shutdown(wait=wait)
        except Exception as e:
            logger.debug(f"关闭通知线程池失败（忽略）: {e}")

        if not wait and grace_period > 0:
            try:
                deadline = time.monotonic() + grace_period

                worker_threads = tuple(getattr(self._executor, "_threads", ()) or ())
                for t in worker_threads:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        break
                    try:
                        t.join(timeout=remaining)
                    except Exception:
                        continue
            except Exception as e:
                logger.debug(f"grace-wait 期间异常（忽略）: {e}")

        try:
            with self._providers_lock:
                providers = tuple(self._providers.values())
                self._providers.clear()
            for p in providers:
                self._safe_close_provider(p)
        except Exception as e:
            logger.debug(f"关闭通知提供者失败（忽略）: {e}")

    def restart(self) -> None:
        """shutdown 后重建线程池"""
        if not getattr(self, "_shutdown_called", False):
            return

        self._shutdown_called = False

        self._executor = ThreadPoolExecutor(
            max_workers=_NOTIFICATION_WORKER_COUNT,
            thread_name_prefix="NotificationWorker",
        )

    def get_config(self) -> NotificationConfig:
        """返回当前配置对象引用"""
        return self.config

    def refresh_config_from_file(self, force: bool = False) -> None:
        """从配置文件刷新配置（force=True 强制刷新）。

        文件 mtime 与 ``ConfigManager.cache_epoch`` 均与上次应用时相同才跳过。
        只看 mtime 不够：``ConfigManager`` 的监听线程最多 2 秒后才把磁盘上的新内容读进内存，
        这段时间里来的刷新读到的是旧内容，却把新 mtime 记了下来；监听线程随后载入新内容，
        下一次刷新比较 mtime 发现相同，直接返回，改动永远没有生效（MCP 服务每来一个新任务
        就刷新一次，窗口并不罕见）。epoch 在读配置段之前取：读到旧内容的刷新记下的
        也是旧 epoch，载入之后会再跑一次。
        """
        if not CONFIG_FILE_AVAILABLE:
            return

        try:
            config_mgr = get_config()
            epoch = config_mgr.cache_epoch

            config_file_path = config_mgr.config_file
            try:
                current_mtime = config_file_path.stat().st_mtime

                if (
                    not force
                    and current_mtime == self._config_file_mtime
                    and epoch == self._config_cache_epoch
                ):
                    logger.debug("配置文件未变化，跳过刷新")
                    return

                self._config_file_mtime = current_mtime
            except OSError:
                pass
            self._config_cache_epoch = epoch

            cfg = config_mgr.get_section("notification")

            with self._config_lock:
                bark_was_enabled = self.config.bark_enabled

                self.config.enabled = cfg.get("enabled", True)
                self.config.debug = cfg.get("debug", False)
                self.config.web_enabled = cfg.get("web_enabled", True)
                self.config.web_icon = cfg.get("web_icon", "default")
                self.config.web_timeout = cfg.get("web_timeout", 5000)
                self.config.web_permission_auto_request = cfg.get(
                    "auto_request_permission", True
                )
                self.config.sound_enabled = cfg.get("sound_enabled", True)
                self.config.sound_file = cfg.get("sound_file", "default")
                self.config.sound_volume = cfg.get("sound_volume", 80) / 100.0
                self.config.sound_mute = cfg.get("sound_mute", False)
                self.config.mobile_optimized = cfg.get("mobile_optimized", True)
                self.config.mobile_vibrate = cfg.get("mobile_vibrate", True)
                self.config.bark_enabled = cfg.get("bark_enabled", False)
                self.config.bark_url = cfg.get("bark_url", "")
                self.config.bark_device_key = cfg.get("bark_device_key", "")
                self.config.bark_icon = cfg.get("bark_icon", "")
                self.config.bark_action = cfg.get("bark_action", "none")
                self.config.bark_url_template = cfg.get(
                    "bark_url_template", "{base_url}/?task_id={task_id}"
                )
                for key, default in bark_options.BARK_OPTION_DEFAULTS.items():
                    setattr(self.config, key, cfg.get(key, default))
                self.config.retry_count = cfg.get("retry_count", 3)
                self.config.retry_delay = cfg.get("retry_delay", 2)
                self.config.bark_timeout = cfg.get("bark_timeout", 10)
                self.config.system_enabled = cfg.get("system_enabled", False)
                self.config.macos_native_enabled = cfg.get("macos_native_enabled", True)

                logger.debug("已从配置文件刷新通知配置")

                bark_now_enabled = self.config.bark_enabled
                if bark_was_enabled != bark_now_enabled:
                    self._update_bark_provider()
                    logger.info(
                        f"Bark 提供者已根据配置文件更新 (enabled: {bark_now_enabled})"
                    )

        except Exception as e:
            logger.warning(f"从配置文件刷新配置失败: {e}", exc_info=True)

    def update_config(self, **kwargs: Any) -> None:
        """更新配置并持久化到文件"""
        self.update_config_without_save(**kwargs)
        self._save_config_to_file()

    def update_config_without_save(self, **kwargs: Any) -> None:
        """仅内存更新配置，不写文件。bark_enabled 变化时自动更新提供者。

        要么全部生效，要么都不生效：配置模型对每次赋值做校验
        （``validate_assignment=True``），不能转成布尔的值（``None``、列表、``"maybe"``）
        会在循环中途抛 ``ValidationError``；此前它前面的字段已经生效、后面的没有，
        调用方拿到失败却留下半个更新。现在抛出之前先把已赋值的字段放回原值，
        Bark 提供者也只在整批更新成功后才调整。
        """

        with self._config_lock:
            bark_was_enabled = self.config.bark_enabled
            sensitive_keys = {"bark_device_key"}
            previous: dict[str, Any] = {}

            try:
                for key, value in kwargs.items():
                    if hasattr(self.config, key):
                        previous.setdefault(key, getattr(self.config, key))
                        setattr(self.config, key, value)
                        if key in sensitive_keys:
                            logger.debug(f"配置已更新: {key} = <redacted>")
                        else:
                            logger.debug(f"配置已更新: {key} = {value}")
            except Exception:
                self._restore_config_values(previous)
                raise

            bark_now_enabled = self.config.bark_enabled
            if bark_was_enabled != bark_now_enabled:
                self._update_bark_provider()

    def _restore_config_values(self, previous: dict[str, Any]) -> None:
        """把 ``previous`` 里的字段放回去（旧值本来就通过了校验，正常不会再抛）。"""
        for key, value in previous.items():
            try:
                setattr(self.config, key, value)
            except Exception as exc:
                logger.error(f"回滚通知配置字段失败: {key}: {exc}")

    def _update_bark_provider(self):
        """根据 bark_enabled 动态添加/移除 Bark 提供者（延迟导入避免循环依赖）"""
        try:
            if self.config.bark_enabled:
                with self._providers_lock:
                    bark_registered = NotificationType.BARK in self._providers
                if not bark_registered:
                    from ai_intervention_agent.notification_providers import (
                        BarkNotificationProvider,
                    )

                    bark_provider = BarkNotificationProvider(self.config)
                    self.register_provider(NotificationType.BARK, bark_provider)
                    logger.info("Bark通知提供者已动态添加")
            else:
                removed: Any | None = None
                with self._providers_lock:
                    removed = self._providers.pop(NotificationType.BARK, None)
                if removed is not None:
                    self._safe_close_provider(removed)
                    logger.info("Bark 通知提供者已移除")
        except ImportError as e:
            logger.error(
                f"更新 Bark 提供者失败: 无法导入 BarkNotificationProvider - {e}",
                exc_info=True,
            )
        except Exception as e:
            logger.error(f"更新Bark提供者失败: {e}", exc_info=True)

    def _save_config_to_file(self):
        """持久化配置到文件（sound_volume 0-1 转 0-100）"""
        if not CONFIG_FILE_AVAILABLE:
            return

        try:
            config_mgr = get_config()

            sound_volume_int = round(self.config.sound_volume * 100)

            notification_config = {
                "enabled": self.config.enabled,
                "debug": self.config.debug,
                "web_enabled": self.config.web_enabled,
                "web_icon": self.config.web_icon,
                "web_timeout": int(self.config.web_timeout),
                "auto_request_permission": self.config.web_permission_auto_request,
                "system_enabled": self.config.system_enabled,
                "macos_native_enabled": self.config.macos_native_enabled,
                "sound_enabled": self.config.sound_enabled,
                "sound_mute": self.config.sound_mute,
                "sound_file": self.config.sound_file,
                "sound_volume": sound_volume_int,
                "mobile_optimized": self.config.mobile_optimized,
                "mobile_vibrate": self.config.mobile_vibrate,
                "retry_count": int(self.config.retry_count),
                "retry_delay": int(self.config.retry_delay),
                "bark_enabled": self.config.bark_enabled,
                "bark_url": self.config.bark_url,
                "bark_device_key": self.config.bark_device_key,
                "bark_icon": self.config.bark_icon,
                "bark_action": self.config.bark_action,
                "bark_timeout": int(self.config.bark_timeout),
                "bark_url_template": self.config.bark_url_template,
                **{
                    key: getattr(self.config, key)
                    for key in bark_options.BARK_OPTION_DEFAULTS
                },
            }

            config_mgr.update_section("notification", notification_config)
            logger.debug("配置已保存到文件")
        except Exception as e:
            logger.error(f"保存配置到文件失败: {e}", exc_info=True)

    def get_status(self) -> dict[str, Any]:
        """返回管理器状态：enabled/providers/queue_size/config/stats。

        另含 ``inflight_persisted_count``（当前持久化中的 in-flight 数量）与
        ``inflight_seen_at_startup``（启动时读到的上次未完结事件元数据；不自动重发）。
        """

        with self._queue_lock:
            queue_size = len(self._event_queue)

            inflight_persisted_ids = getattr(self, "_inflight_persisted_ids", None)
            inflight_persisted_count = (
                len(inflight_persisted_ids) if inflight_persisted_ids is not None else 0
            )

        try:
            with self._stats_lock:
                stats_snapshot = self._stats.copy()
                providers_stats_raw = stats_snapshot.pop("providers", None)
                providers_stats = (
                    {
                        k: v.copy() if isinstance(v, dict) else dict(v)
                        for k, v in providers_stats_raw.items()
                    }
                    if isinstance(providers_stats_raw, dict)
                    else {}
                )
                stats_snapshot["providers"] = providers_stats

                try:
                    succeeded = int(stats_snapshot.get("events_succeeded", 0) or 0)
                    failed = int(stats_snapshot.get("events_failed", 0) or 0)
                    total = int(stats_snapshot.get("events_total", 0) or 0)
                    finalized = succeeded + failed
                    in_flight = max(total - finalized, 0)

                    stats_snapshot["events_finalized"] = finalized
                    stats_snapshot["events_in_flight"] = in_flight
                    stats_snapshot["delivery_success_rate"] = (
                        round(succeeded / finalized, 4) if finalized > 0 else None
                    )
                except Exception:
                    pass

                try:
                    for st in providers_stats.values():
                        attempts = int(st.get("attempts", 0) or 0)
                        success = int(st.get("success", 0) or 0)
                        st["success_rate"] = (
                            round(success / attempts, 4) if attempts > 0 else None
                        )
                        latency_cnt = int(st.get("latency_ms_count", 0) or 0)
                        latency_total = int(st.get("latency_ms_total", 0) or 0)
                        st["avg_latency_ms"] = (
                            round(latency_total / latency_cnt, 2)
                            if latency_cnt > 0
                            else None
                        )
                except Exception:
                    pass
        except Exception:
            stats_snapshot = {}

        with self._providers_lock:
            providers = [t.value for t in self._providers]

        inflight_seen_at_startup = getattr(self, "_inflight_seen_at_startup", None)
        inflight_seen_at_startup_copy = (
            list(inflight_seen_at_startup)
            if inflight_seen_at_startup is not None
            else []
        )

        return {
            "enabled": self.config.enabled,
            "providers": providers,
            "queue_size": queue_size,
            "config": {
                "web_enabled": self.config.web_enabled,
                "sound_enabled": self.config.sound_enabled,
                "bark_enabled": self.config.bark_enabled,
                "system_enabled": self.config.system_enabled,
                "macos_native_enabled": self.config.macos_native_enabled,
                "retry_count": self.config.retry_count,
                "retry_delay": self.config.retry_delay,
                "bark_timeout": self.config.bark_timeout,
            },
            "stats": stats_snapshot,
            "inflight_persisted_count": inflight_persisted_count,
            "inflight_seen_at_startup": inflight_seen_at_startup_copy,
        }


notification_manager = NotificationManager()


import atexit  # noqa: E402

# atexit 的 grace 窗口（秒）。1.5s 是经验值：
#   - 短到不会让用户察觉"程序卡住"（人对 <2s 退出延迟一般无感）；
#   - 长到能覆盖一次完整的 Bark HTTP 请求（典型 200-800ms），
#     让 in-flight 通知有机会自然 ack 后再让进程退出。
# 如果 worker 在 grace 内未完成（例如 Bark 请求或系统通知调用卡住），剩余 join 留给
# Python 主进程退出阶段（worker 默认 non-daemon，主进程会再等一次），
# grace_period 这一层只负责"显式可观测"。
_ATEXIT_GRACE_PERIOD_SECONDS = 1.5


def _shutdown_global_notification_manager():
    try:
        notification_manager.shutdown(
            wait=False, grace_period=_ATEXIT_GRACE_PERIOD_SECONDS
        )
    except Exception:
        pass


atexit.register(_shutdown_global_notification_manager)
