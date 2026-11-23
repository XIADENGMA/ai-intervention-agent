"""系统集成路由 Mixin：让 Web UI 能调用本机命令打开配置文件等。

安全要点：
- 敏感端点（打开配置文件及其 info、改日志级别）只放行 ``loopback``（127.0.0.1 / ::1）来源
  的请求，或带有效 API token（``Authorization: Bearer`` / ``X-API-Token``）的请求；没配 token
  时只有 loopback 能过。轮换 token、查 token 信息这两个端点只认 loopback。这样远程主机不能
  通过本机 Web UI 触发任意命令执行；这是首层安全保护。
- 其余端点（health、metrics、sse-stats、recent-logs、log-level 的 GET、network-base-url-status、
  ios-a2hs-dismiss）自己不限来源：它们只返回诊断数据（不含密钥和用户内容），或只写一个固定的布尔值。
  Web UI 监听本机以外的地址时，它们和其他所有路由一样在令牌墙（``web_ui_auth``）后面：
  非本机的访问者要先出示 API token，只有 ``/api/health`` 和 ``/api/system/health`` 例外。
- health 对监控开放，但它里面说这台电脑本身的三个字段（``config_file_path``、
  ``web_ui_env_overrides``、``build``）只给本机的访问者或出示 API token 的访问者；其他访问者得到
  ``null``，``status`` 和 ``checks`` 照常给。
- 仅允许"已知配置文件"被打开（白名单：当前配置 + ``config.toml.default``），
  绝不接受外部传入的任意路径，杜绝路径穿越/任意文件打开攻击。
- 选择 IDE 的优先级：请求体 ``editor`` 参数（须在白名单内，且在 ``PATH`` 里）→
  ``AI_INTERVENTION_AGENT_OPEN_WITH`` 环境变量 → 自动探测（cursor / code /
  code-insiders / windsurf / zed / subl / mate / webstorm / pycharm / idea）→
  系统默认 (``open`` / ``xdg-open`` / ``start``)。``editor`` 为 ``system`` 或 ``default``
  时直接用系统默认。
- 命令以参数列表方式传入 ``subprocess.Popen``，``shell=False``，
  避免 shell 注入。
"""

from __future__ import annotations

import os
import re
import secrets
import shutil
import subprocess
import sys
import time
from collections.abc import Iterable, Iterator
from datetime import UTC, datetime
from pathlib import Path
from typing import TYPE_CHECKING, Any, cast

from flask import g, jsonify, request
from flask.typing import ResponseReturnValue

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.web_ui_auth import (
    configured_api_token,
    extract_presented_token,
    token_matches,
)
from ai_intervention_agent.web_ui_routes._request_body import optional_json_object

if TYPE_CHECKING:
    from flask import Flask

logger = EnhancedLogger(__name__)

_PROM_INF = float("inf")
_PROM_NEG_INF = float("-inf")

_SSE_COUNTER_FIELD_SPECS: tuple[tuple[str, str, str], ...] = (
    ("aiia_sse_emit_total", "emit_total", "Total SSE events emitted."),
    (
        "aiia_sse_gap_warnings_total",
        "gap_warnings_emitted",
        "Total gap_warning events sent because the event ID that a client resumed from was older than the history window.",
    ),
    (
        "aiia_sse_backpressure_discards_total",
        "backpressure_discards",
        "Total times the server dropped a subscriber because its queue was full or its backlog went over the threshold.",
    ),
    (
        "aiia_sse_heartbeat_total",
        "heartbeat_total",
        'Total SSE heartbeat events ("event: heartbeat") pushed to subscribers.',
    ),
    (
        "aiia_sse_oversize_drops_total",
        "oversize_drops",
        "Total events dropped because their serialized payload exceeded the per-event size cap.",
    ),
)

_SSE_GAUGE_FIELD_SPECS: tuple[tuple[str, str, str], ...] = (
    (
        "aiia_sse_subscriber_count",
        "subscriber_count",
        "Current active SSE subscribers (instantaneous).",
    ),
    (
        "aiia_sse_history_size",
        "history_size",
        "Number of events now in the SSE history buffer (instantaneous, at most 128).",
    ),
    (
        "aiia_sse_latest_event_id",
        "latest_event_id",
        "Monotonically increasing ID of the last SSE event emitted.",
    ),
)

_SSE_LATENCY_QUANTILE_SPECS: tuple[tuple[str, str], ...] = (
    ("p50_ms", "0.5"),
    ("p95_ms", "0.95"),
)


_NOTIFICATION_PROVIDER_FIELD_SPECS: tuple[tuple[str, str, str, str], ...] = (
    (
        "attempts_total",
        "attempts",
        "Notification attempts per provider.",
        "counter",
    ),
    (
        "success_total",
        "success",
        "Notification successful deliveries per provider.",
        "counter",
    ),
    (
        "failure_total",
        "failure",
        "Notification failed deliveries per provider.",
        "counter",
    ),
    (
        "success_rate",
        "success_rate",
        "Per-provider notification delivery success rate (0.0–1.0).",
        "gauge",
    ),
    (
        "avg_latency_ms",
        "avg_latency_ms",
        "Per-provider average notification delivery latency in ms.",
        "gauge",
    ),
    (
        "success_streak",
        "success_streak",
        "Consecutive successful deliveries per provider.",
        "gauge",
    ),
    (
        "failure_streak",
        "failure_streak",
        "Consecutive failed deliveries per provider.",
        "gauge",
    ),
)


def get_config() -> Any:
    """Lazy proxy kept patchable for system routes."""
    from ai_intervention_agent.config_manager import get_config as _get_config

    return _get_config()


def _get_mcp_tool_call_metrics_module() -> Any | None:
    """The MCP tool-call metrics module if this process has loaded it, else ``None``.

    Only the MCP middleware increments those counters, and it runs in the MCP server
    process. The Web UI subprocess that answers ``/api/system/metrics`` never calls
    it, so there the two snapshots are always empty. The module imports fastmcp
    at its top, so importing it for a scrape cost that process about 33 MiB and
    230 ms to read two empty dicts. This looks the module up and never imports it:
    a process that does run the middleware has already imported it, and ``None``
    renders exactly what an empty snapshot does (no ``aiia_mcp_*`` family).
    """
    return sys.modules.get("ai_intervention_agent.mcp_tool_call_metrics")


_AUTO_DETECT_EDITORS: tuple[tuple[str, list[str]], ...] = (
    ("cursor", ["--reuse-window"]),
    ("code", ["--reuse-window"]),
    ("code-insiders", ["--reuse-window"]),
    ("windsurf", ["--reuse-window"]),
    ("zed", []),
    ("subl", []),
    ("mate", []),
    ("webstorm", []),
    ("pycharm", []),
    ("idea", []),
)


_ALLOWED_EDITOR_NAMES = frozenset(name for name, _ in _AUTO_DETECT_EDITORS) | frozenset(
    {"system", "default"}
)


def _resolve_loopback_ips() -> set[str]:
    """所有视为本机环回的客户端 IP（IPv4 / IPv6 兼容）。"""
    return {"127.0.0.1", "::1", "localhost", "::ffff:127.0.0.1"}


def _safe_uptime_seconds() -> float | None:
    """返回进程启动至今的秒数；任何错误返回 None。

    起点来自 ``process_meta``（只依赖标准库，``web_ui`` 在 import Flask 之前就
    加载了它），不要改回 ``import server``：Web UI 子进程里那会把整个 MCP 栈
    （约 570 个模块、约 40 MiB）拉进来，而且起点会变成第一次请求的时刻。
    """
    try:
        from ai_intervention_agent import process_meta

        started = getattr(process_meta, "PROCESS_STARTED_AT_UNIX", None)
        if not isinstance(started, int | float):
            return None
        return round(time.time() - float(started), 3)
    except Exception:
        return None


def _safe_project_version() -> str | None:
    """返回项目版本号；任何错误返回 None。"""
    try:
        from ai_intervention_agent.web_ui import get_project_version

        v = get_project_version()
        return str(v) if v else None
    except Exception:
        return None


_HOST_DETAIL_FIELDS = ("config_file_path", "web_ui_env_overrides", "build")
"""``GET /api/system/health`` 里说这台电脑本身的字段：配置文件路径、环境变量覆盖、提交号。

路由对监控开放（令牌墙放行，见 ``web_ui_auth.PUBLIC_PATHS``），但这几个字段只给本机的访问者
或出示 API token 的访问者（``_is_authorized``）；其他访问者拿到 ``null``，监控照样能读
``status`` 和 ``checks``。
"""


def _safe_config_file_path() -> str | None:
    """返回当前配置文件绝对路径（仅路径，不读值）；任何错误返回 None。

    路径带着用户名和目录结构，``/api/system/open-config-file/info`` 只给本机的访问者或出示
    API token 的访问者。health 路由对监控开放，所以它对其他访问者把这个字段置空
    （见 ``_HOST_DETAIL_FIELDS``）；对能看到它的访问者，它对 K8s probe 和监控仪表板
    很有价值（"我连的对了吗？"）。
    """
    try:
        cfg = get_config()
        config_file = getattr(cfg, "config_file", None)
        return str(config_file) if config_file else None
    except Exception:
        return None


def _safe_web_ui_env_overrides() -> dict[str, str] | None:
    """返回当前生效的 ``web_ui`` env override 名单（含值），便于运维 / K8s
    probe 一眼看出 "这个进程的 host/port/language 是不是被 env 覆盖了"。

    使用场景
    ----
    * 用户在 systemd unit 里写错 ``AI_INTERVENTION_AGENT_WEB_UI_PORT=80``
      （非数字 / 越界），server 会 fallback 到 ``config.toml`` 值；监控
      仪表板看 ``port`` 字段以为正常，但用户实际期望 80。本端点的
      ``web_ui_env_overrides`` 字段会让运维立刻看到 "env 设了，但 fallback
      了"，可与 stderr WARNING 对照。
    * 多实例滚动升级：``config.toml`` 一致但 env vars 不同时，本字段帮
      仪表板区分实例。

    返回语义
    ----
    * ``{}``（空 dict）：当前进程无 web_ui env override 生效，所有
      值来自 ``config.toml`` / 默认值；
    * ``{env_name: value, ...}``：当前生效的 env var 名 + 字符串值（明文
      暴露；host/port/language 都不是敏感信息，与 ``config_file_path``
      的暴露层级一致）；
    * ``None``：探测失败（``service_manager`` 模块异常 / ``os.environ``
      访问异常等）。

    安全
    ----
    * 仅暴露 web_ui 三个明确白名单 env var（HOST/PORT/LANGUAGE），不会
      泄漏 secret / token 类敏感 env vars；
    * 仅读 env，不触碰 ``config.toml`` 真实值（与
      ``test_no_config_value_passthrough`` 一致）。
    """
    try:
        from ai_intervention_agent import service_manager as _sm

        active: dict[str, str] = {}

        for env_name in (
            _sm._ENV_WEB_UI_HOST,
            _sm._ENV_WEB_UI_PORT,
            _sm._ENV_WEB_UI_LANGUAGE,
        ):
            raw = os.environ.get(env_name)
            if raw is None:
                continue
            stripped = raw.strip()
            if stripped:
                active[env_name] = stripped
        return active
    except Exception:
        return None


def _safe_build_info() -> dict[str, str] | None:
    """返回 ``{git_commit, git_branch, git_dirty}`` build 元信息；失败返回 None。

    调用 ``process_meta.resolve_build_info()``。``git_commit`` 比 ``version``
    字符串更能区分具体构建。

    ``resolve_build_info`` 带 module 级缓存：源码检出首次会 fork ``git``，
    非检出部署（pip / uvx / docker 等）字段为 ``"unknown"``，仍返回 dict；
    仅 import 失败时返回 ``None``。其它异常与 ``_safe_*`` helper 一样吞掉。
    """
    try:
        from ai_intervention_agent import process_meta

        info = process_meta.resolve_build_info()
        if not isinstance(info, dict):
            return None
        return {
            "git_commit": str(info.get("git_commit", "unknown")),
            "git_branch": str(info.get("git_branch", "unknown")),
            "git_dirty": str(info.get("git_dirty", "unknown")),
        }
    except Exception:
        return None


_HEALTH_PER_PROVIDER_KEYS: tuple[str, ...] = ("bark", "web", "sound", "system")


_HEALTH_ERROR_CLASS_VALUES: tuple[str, ...] = (
    "client_error",
    "server_error",
    "network_error",
    "timeout",
    "not_registered",
    "unknown",
)
_LAST_ERROR_STATUS_RE = re.compile(
    r"(?:status[_\s]*code['\":\s]+|http\s+|http/[\d.]+\s+)(\d{3})"
)
_LAST_ERROR_PREFIX_STATUS_RE = re.compile(r"\s*([4-5]\d\d)\s+[a-z][a-z ]+")
_LAST_ERROR_NETWORK_KEYWORDS: tuple[str, ...] = (
    "connection refused",
    "connectionerror",
    "connecterror",
    "network",
    "dns",
    "name resolution",
    "unreachable",
)


def _classify_last_error(last_error: str | None) -> str | None:
    """把 NotificationManager 写入的 ``last_error`` 归一化为稳定错误类。

    输入约定（``NotificationManager._send_single_notification`` 在一次发送失败
    时写入，截断到 800 字符）：

    * Bark：``str(dict)``，含 ``status_code`` / ``detail`` 子键，如
      ``"{'status_code': 401, 'detail': 'Bark API returned 401...'}"``；只有
      debug 或测试事件才会留下这份细节，平时 Bark 失败不写 last_error
    * provider not registered：固定字符串 ``"provider_not_registered"``
    * provider 抛出异常：``"<异常类名>: <消息>"``，如 ``"TimeoutError: ..."``
    * 其余失败（provider 只返回 False）不写 last_error，None / "" 都会回 None

    设计契约：

    * 不返回 last_error 原文，只按 HTTP status code 与固定英文 token
      归入 ``_HEALTH_ERROR_CLASS_VALUES`` 之一。
    * 同一 last_error 字符串在任何环境都返回同一类。
    * 优先级：先判固定字符串 ``provider_not_registered``（→ ``not_registered``），
      再 5xx > 4xx > timeout > network > unknown，避免一个 error 同时落到多类
      （如 "Connection timeout" 优先归 timeout 而不是 network）。
    * ``None`` / ``""`` → ``None``，与 ``last_error_present`` 同语义。
    """
    if not last_error:
        return None

    s_lower = str(last_error).lower()

    if "provider_not_registered" in s_lower:
        return "not_registered"

    sc_match = _LAST_ERROR_STATUS_RE.search(s_lower)
    if not sc_match:
        sc_match = _LAST_ERROR_PREFIX_STATUS_RE.match(s_lower)

    if sc_match:
        try:
            sc = int(sc_match.group(1))
        except (ValueError, IndexError):
            sc = 0
        if 500 <= sc < 600:
            return "server_error"
        if 400 <= sc < 500:
            return "client_error"

    if "timeout" in s_lower or "timed out" in s_lower:
        return "timeout"

    if any(kw in s_lower for kw in _LAST_ERROR_NETWORK_KEYWORDS):
        return "network_error"

    return "unknown"


def _safe_per_provider_snapshot(
    providers_stats: dict[str, Any], now: float
) -> dict[str, dict[str, object] | None]:
    """把 ``stats.providers`` 整理成适合监控的安全摘要。

    输入是 ``notification_manager.get_status()['stats']['providers']``：
    每个 provider 已经是 dict（包含 attempts/success/failure/last_*_at 等）。
    本函数不透出 ``last_error`` 原始字符串：

    * Bark 的 ``last_error`` 来自 BarkProvider 写到 ``event.metadata
      ["bark_error"]`` 的运行时错误（虽然已经在 NotificationManager 内
      truncate 到 800 字符，但仍可能含有 device_key / 服务器 URL 这种
      不希望出现在 ``/api/system/health`` 公共端点的 PII）。
    * ``last_error_present: bool`` 表示最近一次失败是否有 error 信息，
      详情仍要回 logs 看。

    其他字段都已经是聚合量或时间戳，直接转为 ``last_*_age_seconds``
    （相对 ``now``）暴露，而不是绝对时间；绝对时间在跨机器/跨时区
    的多副本场景里没意义，age 更稳定。
    """
    out: dict[str, dict[str, object] | None] = {}
    for ptype in _HEALTH_PER_PROVIDER_KEYS:
        pstats_raw = providers_stats.get(ptype)
        if not isinstance(pstats_raw, dict):
            out[ptype] = None
            continue

        attempts = int(pstats_raw.get("attempts", 0) or 0)
        success = int(pstats_raw.get("success", 0) or 0)
        failure = int(pstats_raw.get("failure", 0) or 0)

        success_rate_raw = pstats_raw.get("success_rate")
        success_rate = (
            float(success_rate_raw)
            if isinstance(success_rate_raw, int | float)
            else None
        )
        avg_latency_raw = pstats_raw.get("avg_latency_ms")
        avg_latency_ms = (
            float(avg_latency_raw) if isinstance(avg_latency_raw, int | float) else None
        )

        last_success_at = pstats_raw.get("last_success_at")
        last_failure_at = pstats_raw.get("last_failure_at")
        last_success_age_seconds = (
            round(max(now - float(last_success_at), 0.0), 2)
            if isinstance(last_success_at, int | float) and last_success_at
            else None
        )
        last_failure_age_seconds = (
            round(max(now - float(last_failure_at), 0.0), 2)
            if isinstance(last_failure_at, int | float) and last_failure_at
            else None
        )

        last_error_raw = pstats_raw.get("last_error")
        last_error_str: str | None
        if isinstance(last_error_raw, str):
            last_error_str = last_error_raw
        elif last_error_raw is None:
            last_error_str = None
        else:
            last_error_str = str(last_error_raw)

        try:
            success_streak = int(pstats_raw.get("success_streak", 0) or 0)
        except (TypeError, ValueError):
            success_streak = 0
        try:
            failure_streak = int(pstats_raw.get("failure_streak", 0) or 0)
        except (TypeError, ValueError):
            failure_streak = 0

        out[ptype] = {
            "attempts": attempts,
            "success": success,
            "failure": failure,
            "success_rate": success_rate,
            "avg_latency_ms": avg_latency_ms,
            "last_success_age_seconds": last_success_age_seconds,
            "last_failure_age_seconds": last_failure_age_seconds,
            "last_error_present": bool(last_error_str),
            "last_error_class": _classify_last_error(last_error_str),
            "success_streak": success_streak,
            "failure_streak": failure_streak,
        }

    return out


def _safe_notification_latency_histograms() -> dict[str, dict[str, Any]]:
    """从全局 ``notification_manager`` 读取 provider latency histogram 快照。

    与 ``_safe_notification_summary`` 同款防御策略：任何错误（import 失败、
    单例还没初始化、histogram 字段不存在）一律 swallow + 返回空 dict。让
    /api/system/metrics 端点宁可少一组 metrics 也不要 5xx。

    返回形态与 ``get_provider_latency_histograms_snapshot()`` 完全对齐：

    .. code-block:: python

        {
            "bark": {
                "count": 42,
                "sum_seconds": 187.4,
                "buckets": {0.1: 5, 0.5: 18, ..., float("inf"): 42},
            },
            ...
        }
    """
    try:
        from ai_intervention_agent.notification_manager import notification_manager

        snap = notification_manager.get_provider_latency_histograms_snapshot()
        return snap if isinstance(snap, dict) else {}
    except Exception:
        return {}


def _safe_notification_summary(now: float | None = None) -> dict[str, object] | None:
    """从全局 ``notification_manager`` 提取 health 端点需要的安全字段。

    不透出 ``config`` 子树（含 token / bark_secret 等敏感字段），
    只暴露 enabled、providers 数量、queue 积压、delivery_success_rate 这种
    监控真正会用的聚合量。

    含 ``per_provider``：四家 provider 的聚合与 ``last_*_age_seconds``；
    ``last_error`` 原文不暴露，仅有 ``last_error_present``。

    ``now`` 供 ``/api/system/health`` 传入请求级时间，让顶层
    ``ts_unix`` 和 provider ``last_*_age_seconds`` 使用同一个时间边界；直接
    调 helper 的旧调用方仍可省略参数。
    """
    try:
        from ai_intervention_agent.notification_manager import notification_manager

        status = notification_manager.get_status()
        if not isinstance(status, dict):
            return None

        providers = status.get("providers")
        providers_count = len(providers) if isinstance(providers, list) else 0

        stats = status.get("stats")
        if not isinstance(stats, dict):
            stats = {}

        success_rate_raw = stats.get("delivery_success_rate")
        if isinstance(success_rate_raw, int | float):
            delivery_success_rate: float | None = float(success_rate_raw)
        else:
            delivery_success_rate = None

        finalized_raw = stats.get("events_finalized", 0)
        events_finalized = (
            int(finalized_raw) if isinstance(finalized_raw, int | float) else 0
        )
        in_flight_raw = stats.get("events_in_flight", 0)
        events_in_flight = (
            int(in_flight_raw) if isinstance(in_flight_raw, int | float) else 0
        )

        providers_stats_raw = stats.get("providers")
        if not isinstance(providers_stats_raw, dict):
            providers_stats_raw = {}
        snapshot_now = time.time() if now is None else now
        per_provider = _safe_per_provider_snapshot(providers_stats_raw, snapshot_now)

        return {
            "enabled": bool(status.get("enabled", False)),
            "providers_count": providers_count,
            "queue_size": int(status.get("queue_size", 0) or 0),
            "delivery_success_rate": delivery_success_rate,
            "events_finalized": events_finalized,
            "events_in_flight": events_in_flight,
            "per_provider": per_provider,
        }
    except Exception:
        return None


def _compute_age_seconds_from_iso(rotated_at: object) -> int | None:
    """计算给定 ISO8601 时间戳到现在的秒数；失败 / 异常 → ``None``。

    供 ``GET /api/system/api-token-info`` 的 ``age_seconds`` 与
    ``_safe_token_age_seconds()``（Prometheus gauge）共用。

    - 非 ``str`` / 空串 → ``None``；
    - ISO8601 解析失败 → ``None``；
    - age < 0（时钟回拨或未来时间戳）→ ``None``；
    - 否则返回 ``int`` 秒数。

    纯函数，无 I/O。``rotated_at`` 类型为 ``object``，内部自行校验。

    Args:
        rotated_at: ISO8601 字符串，例如 ``"2026-01-15T00:00:00Z"``。
    """
    if not isinstance(rotated_at, str) or not rotated_at:
        return None
    try:
        ts = rotated_at.replace("Z", "+00:00")
        rotated_dt = datetime.fromisoformat(ts)
        age = int((datetime.now(UTC) - rotated_dt).total_seconds())
    except (ValueError, TypeError):
        return None
    return age if age >= 0 else None


def _safe_token_age_seconds() -> int | None:
    """读 ``[network_security].api_token_rotated_at`` 计算当前 token age (秒)。

    与 ``GET /api/system/api-token-info`` 的 ``age_seconds`` 一致。

    无有效 token（缺失或长度 < 16）→ ``None``，Prometheus 不输出该指标。
    age 计算委托 ``_compute_age_seconds_from_iso``。
    """
    try:
        cfg = get_config()
        ns = cfg.get_network_security_config()
    except Exception:
        return None
    if not isinstance(ns, dict):
        return None
    token = ns.get("api_token", "")
    if not (isinstance(token, str) and token and len(token) >= 16):
        return None
    return _compute_age_seconds_from_iso(ns.get("api_token_rotated_at", ""))


# 3. 命名规约：``aiia_<subsystem>_<name>[_unit][_total]`` 前缀。监控
#    系统看到 ``aiia_*`` 就知道是本项目暴露的指标，避免命名冲突；


_PROM_LABEL_ESCAPES = (("\\", "\\\\"), ('"', '\\"'), ("\n", "\\n"))
_PromSample = tuple[dict[str, str] | None, int | float]
_PromHistogramObservation = tuple[dict[str, str] | None, dict[float, int], int, float]


def _escape_prom_label_value(value: str) -> str:
    """转义 Prometheus label value 中的反斜杠 / 双引号 / 换行。"""
    if "\\" not in value and '"' not in value and "\n" not in value:
        return value
    out = value
    for old, new in _PROM_LABEL_ESCAPES:
        out = out.replace(old, new)
    return out


def _format_prom_labels(labels: dict[str, str] | None) -> str:
    """把 ``{k: v, ...}`` 渲染成 ``{k="v",k2="v2"}``；空 dict → 空串。

    label 键顺序按字典插入顺序（Python 3.7+ 有序）；caller 想要稳定
    顺序就传入有序 dict，本函数不做隐式排序，避免每次 scrape 输出
    抖动让 diff 工具误判。
    """
    if not labels:
        return ""
    if len(labels) == 1:
        k, v = next(iter(labels.items()))
        return f'{{{k}="{_escape_prom_label_value(str(v))}"}}'
    return (
        "{"
        + ",".join(
            f'{k}="{_escape_prom_label_value(str(v))}"' for k, v in labels.items()
        )
        + "}"
    )


def _format_prom_histogram_bucket_labels(
    le_label_value: str,
    base_labels: dict[str, str] | None,
    *,
    le_label_value_is_safe: bool = False,
    preescaped_base_label_suffix: str | None = None,
) -> str:
    if not base_labels:
        escaped_le_label_value = (
            le_label_value
            if le_label_value_is_safe
            else _escape_prom_label_value(le_label_value)
        )
        return f'{{le="{escaped_le_label_value}"}}'
    if "le" in base_labels:
        return _format_prom_labels({"le": le_label_value, **base_labels})
    escaped_le_label_value = (
        le_label_value
        if le_label_value_is_safe
        else _escape_prom_label_value(le_label_value)
    )
    if preescaped_base_label_suffix is not None:
        return f'{{le="{escaped_le_label_value}",{preescaped_base_label_suffix}}}'
    if len(base_labels) == 1:
        k, v = next(iter(base_labels.items()))
        return (
            f'{{le="{escaped_le_label_value}",'
            f'{k}="{_escape_prom_label_value(str(v))}"}}'
        )
    return (
        f'{{le="{escaped_le_label_value}",'
        + ",".join(
            f'{k}="{_escape_prom_label_value(str(v))}"' for k, v in base_labels.items()
        )
        + "}"
    )


def _format_prom_value(value: int | float) -> str:
    """把单个数值渲染成 Prometheus 接受的字符串。

    ``int`` 直接 str()；``float`` 用 repr() 避免 ``str(0.1+0.2)`` 那种精度
    损失；``inf`` / ``nan`` 渲染为 Prometheus 标准的 ``+Inf`` / ``-Inf`` /
    ``NaN``。
    """
    if type(value) is int:
        return str(value)
    if isinstance(value, float):
        if value != value:
            return "NaN"
        if value == _PROM_INF:
            return "+Inf"
        if value == _PROM_NEG_INF:
            return "-Inf"
        return repr(value)
    return str(int(value))


def _prom_histogram_bucket_keys(buckets: dict[float, int]) -> tuple[list[float], bool]:
    bucket_count = len(buckets)
    if bucket_count == 0:
        return [_PROM_INF], False
    if bucket_count == 1:
        single_key = next(iter(buckets))
        if single_key == _PROM_INF:
            return [single_key], True
        return [single_key, _PROM_INF], False
    if bucket_count == 2:
        key_iter = iter(buckets)
        first_key = next(key_iter)
        second_key = next(key_iter)
        if first_key > second_key:
            first_key, second_key = second_key, first_key
        if second_key == _PROM_INF:
            return [first_key, second_key], True
        return [first_key, second_key, _PROM_INF], False

    bucket_keys = list(buckets)
    keys_are_sorted = True
    key_iter = iter(bucket_keys)
    try:
        previous_key = next(key_iter)
    except StopIteration:
        pass
    else:
        for key in key_iter:
            if previous_key > key:
                keys_are_sorted = False
                break
            previous_key = key
    if not keys_are_sorted:
        bucket_keys.sort()

    has_inf_bucket = bool(bucket_keys) and bucket_keys[-1] == _PROM_INF
    if not has_inf_bucket:
        bucket_keys.append(_PROM_INF)
    return bucket_keys, has_inf_bucket


def _format_prom_metric(
    name: str,
    value: int | float,
    *,
    help_text: str,
    metric_type: str,
    labels: dict[str, str] | None = None,
) -> str:
    """渲染单条 Prometheus metric（含 HELP / TYPE / 值行三行）。

    ``metric_type``：``counter`` 或 ``gauge``。histogram 要带 bucket / sum /
    count 配套行，由 :func:`_format_prom_histogram_family` 发；summary 项目里
    没有用到，本模块不实现。

    同一 metric name 多 label 时：用 :func:`_format_prom_metric_family`
    一次性发完整的「family」（HELP/TYPE 各只出现一次 + 多个 value 行），
    避免严格 Prometheus parser 因为「second TYPE for metric」报错。本函数
    只适合「一个 metric name 只发一个 value」的场景。
    """
    value_str = _format_prom_value(value)
    if not labels:
        return (
            f"# HELP {name} {help_text}\n"
            f"# TYPE {name} {metric_type}\n"
            f"{name} {value_str}\n"
        )

    label_str = _format_prom_labels(labels)
    return (
        f"# HELP {name} {help_text}\n"
        f"# TYPE {name} {metric_type}\n"
        f"{name}{label_str} {value_str}\n"
    )


def _format_prom_metric_family(
    name: str,
    *,
    help_text: str,
    metric_type: str,
    samples: Iterable[_PromSample],
) -> str:
    """渲染同一 metric name 的 family（HELP + TYPE 各只出现一次 + N 个 value 行）。

    Prometheus exposition format 规约：同一 metric name 的 HELP/TYPE
    最多出现一次。重复 TYPE 行会让 strict parser（VictoriaMetrics、
    Cortex、新版 prom）报 ``second TYPE for metric`` 错误。
    同一 name 的多条样本应只发一次 HELP/TYPE。

    ``samples``：``(labels, value)`` iterable。``labels=None`` 视作无 label
    样本（一个 family 内一般不混用，但允许）。空 iterable 返回空串。
    """
    sample_iter = iter(samples)
    try:
        first_labels, first_value = next(sample_iter)
    except StopIteration:
        return ""
    header = f"# HELP {name} {help_text}\n# TYPE {name} {metric_type}\n"
    first_label_str = _format_prom_labels(first_labels)
    first_value_str = _format_prom_value(first_value)
    first_line = f"{name}{first_label_str} {first_value_str}\n"
    try:
        second_labels, second_value = next(sample_iter)
    except StopIteration:
        return header + first_line

    out_lines: list[str] = [header, first_line]
    second_label_str = _format_prom_labels(second_labels)
    second_value_str = _format_prom_value(second_value)
    out_lines.append(f"{name}{second_label_str} {second_value_str}\n")
    for labels, value in sample_iter:
        label_str = _format_prom_labels(labels)
        value_str = _format_prom_value(value)
        out_lines.append(f"{name}{label_str} {value_str}\n")
    return "".join(out_lines)


def _format_prom_histogram_family(
    name: str,
    *,
    help_text: str,
    observations: Iterable[_PromHistogramObservation],
) -> str:
    """渲染同一 metric name 的 histogram family。

    Prometheus histogram exposition format 规约（见
    https://prometheus.io/docs/concepts/metric_types/#histogram）：

    .. code-block:: text

        # HELP <name> <help_text>
        # TYPE <name> histogram
        <name>_bucket{le="0.1",<other_labels>} 1
        <name>_bucket{le="0.5",<other_labels>} 5
        <name>_bucket{le="1.0",<other_labels>} 12
        ...
        <name>_bucket{le="+Inf",<other_labels>} 42
        <name>_sum{<other_labels>} 187.4
        <name>_count{<other_labels>} 42

    须满足：

    - ``HELP`` / ``TYPE`` 在 family 内只出现一次；
    - bucket 行（Prometheus 的 ``<name>_bucket`` 后缀）必须按 ``le`` 升序，``+Inf`` 在末尾；
    - 同一 (其他 labels) 组合的 bucket / sum / count 三个子指标的非-le 标签必须完全一致；
    - count 必然等于最后一个 bucket 行 (le="+Inf") 的值；本函数
      接受冗余 ``count`` 参数作为 caller-side sanity check，不自动
      推断，避免渲染时静默修复数据 bug。

    ``observations``：每个元组对应一个独立的「label 组合 + 直方图」。
    空 iterable 返回空串（与 ``_format_prom_metric_family`` 行为一致）。

    所有 histogram 指标共用此渲染逻辑。
    """
    out_lines: list[str] = []
    for base_labels, buckets, count, sum_value in observations:
        if not out_lines:
            out_lines.extend(
                (
                    f"# HELP {name} {help_text}\n",
                    f"# TYPE {name} histogram\n",
                )
            )

        sorted_keys, has_inf_bucket = _prom_histogram_bucket_keys(buckets)
        base_label_str = _format_prom_labels(base_labels)
        preescaped_base_label_suffix = (
            base_label_str[1:-1]
            if base_label_str and base_labels and "le" not in base_labels
            else None
        )
        count_value_str: str | None = None

        for le in sorted_keys:
            le_label_value = "+Inf" if le == _PROM_INF else f"{le}"
            label_str = _format_prom_histogram_bucket_labels(
                le_label_value,
                base_labels,
                le_label_value_is_safe=True,
                preescaped_base_label_suffix=preescaped_base_label_suffix,
            )
            if has_inf_bucket or le != _PROM_INF:
                bucket_value_str = _format_prom_value(buckets[le])
            else:
                count_value_str = _format_prom_value(count)
                bucket_value_str = count_value_str
            out_lines.append(f"{name}_bucket{label_str} {bucket_value_str}\n")

        out_lines.append(
            f"{name}_sum{base_label_str} {_format_prom_value(sum_value)}\n"
        )
        if count_value_str is None:
            count_value_str = _format_prom_value(count)
        out_lines.append(f"{name}_count{base_label_str} {count_value_str}\n")
    return "".join(out_lines)


def _iter_notification_provider_metric_samples(
    per_provider: dict[Any, Any],
    *,
    metric_suffix: str,
    key: str,
    metric_type: str,
) -> Iterator[_PromSample]:
    """Yield notification per-provider metric samples without staging a list."""
    for provider_name, stats in per_provider.items():
        if not isinstance(provider_name, str) or not isinstance(stats, dict):
            continue
        stats_typed = cast("dict[str, Any]", stats)
        raw = stats_typed.get(key)
        if isinstance(raw, int | float):
            value: int | float = (
                float(raw)
                if metric_type == "gauge"
                and metric_suffix in ("success_rate", "avg_latency_ms")
                else int(raw)
            )
            yield {"provider": provider_name}, value


def _iter_sse_emit_by_type_samples(
    emit_by_type: dict[Any, Any],
) -> Iterator[_PromSample]:
    """Yield SSE emit-by-type samples without staging sorted item tuples."""
    if len(emit_by_type) == 1:
        event_type, count = next(iter(emit_by_type.items()))
        if isinstance(count, int | float):
            yield {"event_type": str(event_type)}, int(count)
        return
    for event_type in sorted(emit_by_type):
        count = emit_by_type[event_type]
        if isinstance(count, int | float):
            yield {"event_type": str(event_type)}, int(count)


def _iter_mcp_tool_call_samples(tool_stats: dict[Any, Any]) -> Iterator[_PromSample]:
    """Yield MCP tool call counter samples without staging a list."""
    for tool_name, statuses in tool_stats.items():
        if not isinstance(tool_name, str) or not isinstance(statuses, dict):
            continue
        statuses_typed = cast("dict[str, Any]", statuses)
        for status in ("success", "failure"):
            raw = statuses_typed.get(status)
            if isinstance(raw, int | float):
                yield {"tool": tool_name, "status": status}, int(raw)


def _iter_notification_latency_histogram_observations(
    provider_latencies: dict[Any, Any],
) -> Iterator[_PromHistogramObservation]:
    """Yield notification latency histogram observations without staging a list."""
    for provider_name, state in provider_latencies.items():
        if not isinstance(provider_name, str) or not isinstance(state, dict):
            continue
        state_typed = cast("dict[str, Any]", state)
        buckets = state_typed.get("buckets")
        count = state_typed.get("count", 0)
        sum_seconds = state_typed.get("sum_seconds", 0.0)
        if not isinstance(buckets, dict) or not isinstance(count, int):
            continue
        if not isinstance(sum_seconds, int | float):
            continue
        buckets_typed = cast("dict[float, int]", buckets)
        yield {"provider": provider_name}, buckets_typed, count, float(sum_seconds)


def _iter_mcp_tool_latency_histogram_observations(
    tool_latency: dict[Any, Any],
) -> Iterator[_PromHistogramObservation]:
    """Yield MCP tool latency histogram observations without staging a list."""
    for (tool_name, status), state in tool_latency.items():
        if (
            not isinstance(tool_name, str)
            or not isinstance(status, str)
            or not isinstance(state, dict)
        ):
            continue
        state_typed = cast("dict[str, Any]", state)
        buckets = state_typed.get("buckets")
        count = state_typed.get("count", 0)
        sum_seconds = state_typed.get("sum_seconds", 0.0)
        if not isinstance(buckets, dict) or not isinstance(count, int):
            continue
        if not isinstance(sum_seconds, int | float):
            continue
        buckets_typed = cast("dict[float, int]", buckets)
        yield (
            {"tool": tool_name, "status": status},
            buckets_typed,
            count,
            float(sum_seconds),
        )


def _render_prometheus_metrics() -> str:
    """收集所有可观测指标并按 Prometheus 0.0.4 exposition format 渲染。

    返回 ``str``（``text/plain; version=0.0.4; charset=utf-8``）。任何子项
    探测失败都被跳过；caller 应当把整体 payload 直接当响应体回，不要再
    包装 JSON envelope。
    """
    lines: list[str] = []

    uptime = _safe_uptime_seconds()
    if uptime is not None:
        lines.append(
            _format_prom_metric(
                "aiia_uptime_seconds",
                uptime,
                help_text="Process uptime in seconds since the AI Intervention Agent server started.",
                metric_type="gauge",
            )
        )

    version = _safe_project_version()
    build = _safe_build_info()
    if version or build:
        labels: dict[str, str] = {}
        if version:
            labels["version"] = version
        if build:
            labels["git_commit"] = build.get("git_commit", "unknown")
            labels["git_branch"] = build.get("git_branch", "unknown")
            labels["git_dirty"] = build.get("git_dirty", "unknown")
        lines.append(
            _format_prom_metric(
                "aiia_build_info",
                1,
                help_text="Static labels carrying build metadata; value is always 1 (info-style gauge).",
                metric_type="gauge",
                labels=labels,
            )
        )

    try:
        from ai_intervention_agent.web_ui_routes.task import _sse_bus

        snap = _sse_bus.stats_snapshot()
    except Exception:
        snap = None

    if isinstance(snap, dict):
        for prom_name, key, help_text in _SSE_COUNTER_FIELD_SPECS:
            raw = snap.get(key)
            if isinstance(raw, int | float):
                lines.append(
                    _format_prom_metric(
                        prom_name,
                        int(raw),
                        help_text=help_text,
                        metric_type="counter",
                    )
                )

        emit_by_type_raw = snap.get("emit_by_type")
        if isinstance(emit_by_type_raw, dict) and emit_by_type_raw:
            # ``aiia_sse_emit_by_type_total{event_type="..."}`` 与现有未标签化的
            # ``aiia_sse_emit_total`` 并存，不替换它。
            # 不变量：``sum(aiia_sse_emit_by_type_total) == aiia_sse_emit_total``。
            emit_by_type_metrics = _format_prom_metric_family(
                "aiia_sse_emit_by_type_total",
                help_text=(
                    "Total SSE events emitted, partitioned by event_type "
                    "(sum of all event_type series equals aiia_sse_emit_total)."
                ),
                metric_type="counter",
                samples=_iter_sse_emit_by_type_samples(emit_by_type_raw),
            )
            if emit_by_type_metrics:
                lines.append(emit_by_type_metrics)

        for prom_name, key, help_text in _SSE_GAUGE_FIELD_SPECS:
            raw = snap.get(key)
            if isinstance(raw, int | float):
                lines.append(
                    _format_prom_metric(
                        prom_name,
                        int(raw),
                        help_text=help_text,
                        metric_type="gauge",
                    )
                )

        latency = snap.get("latency_ms")
        if isinstance(latency, dict):
            for quantile_key, quantile_label in _SSE_LATENCY_QUANTILE_SPECS:
                raw = latency.get(quantile_key)
                if isinstance(raw, int | float):
                    lines.append(
                        _format_prom_metric(
                            "aiia_sse_emit_to_deliver_ms",
                            float(raw),
                            help_text="Latency from emit to delivery of an SSE event, in milliseconds. A gauge with a quantile label, from at most the last 512 samples.",
                            metric_type="gauge",
                            labels={"quantile": quantile_label},
                        )
                    )

        # SSE schema 违规计数：仅当 AIIA_SSE_SCHEMA_VALIDATE 为 warn 或 strict 时
        # （_SSEBus.emit() 逐条校验事件）才输出；校验关闭时整条指标缺席。
        # 告警可用 ``rate(aiia_sse_schema_violation_total[5m]) > 0``。
        mode_raw = snap.get("schema_validate_mode")
        violation_raw = snap.get("schema_violation_total")
        if (
            isinstance(mode_raw, str)
            and mode_raw in {"warn", "strict"}
            and isinstance(violation_raw, int)
        ):
            lines.append(
                _format_prom_metric(
                    "aiia_sse_schema_violation_total",
                    violation_raw,
                    help_text=(
                        "Total SSE emit payload schema violations. "
                        "The server counts them only when "
                        "AIIA_SSE_SCHEMA_VALIDATE is warn or strict, "
                        "and omits this metric when the toggle is off. "
                        "Use an 'absent(...)' alert rule to tell "
                        "'monitoring off' from 'monitoring on "
                        "with 0 violations'. Multi-field violations "
                        "on one emit count as 1."
                    ),
                    metric_type="counter",
                )
            )

    token_age = _safe_token_age_seconds()
    if token_age is not None:
        lines.append(
            _format_prom_metric(
                "aiia_token_age_seconds",
                token_age,
                help_text=(
                    "Seconds since the API token "
                    "(network_security.api_token) was last rotated. It matches "
                    "the age_seconds field of GET /api/system/api-token-info. "
                    "The metric is absent when no token is set, or when "
                    "api_token_rotated_at cannot be parsed or is in the future. "
                    "Use it in alert rules such as "
                    "'aiia_token_age_seconds > 90 * 86400' to find a stale "
                    "token (NIST SP 800-63B rotation guidance)."
                ),
                metric_type="gauge",
            )
        )

    try:
        from ai_intervention_agent.task_queue_singleton import get_task_queue

        tq = get_task_queue()
        count_dict = tq.get_task_count()
        total = count_dict.get("total")
        if isinstance(total, int | float):
            lines.append(
                _format_prom_metric(
                    "aiia_task_queue_size",
                    int(total),
                    help_text="Current number of tasks in the task queue (instantaneous). It counts pending, active and completed tasks that the server has not removed yet.",
                    metric_type="gauge",
                )
            )
        max_tasks = getattr(tq, "max_tasks", None)
        if isinstance(max_tasks, int | float):
            lines.append(
                _format_prom_metric(
                    "aiia_task_queue_max",
                    int(max_tasks),
                    help_text="Configured capacity of the task queue (max_tasks) for unanswered tasks. Answered tasks that wait for cleanup do not count.",
                    metric_type="gauge",
                )
            )
    except Exception:
        pass

    try:
        from ai_intervention_agent.enhanced_logging import get_recent_error_stats

        cutoff = time.time() - 300
        error_count, _buffer_total = get_recent_error_stats(cutoff)
        lines.append(
            _format_prom_metric(
                "aiia_recent_errors_5min",
                error_count,
                help_text="Number of ERROR/CRITICAL log entries in the last 5 minutes (rolling).",
                metric_type="gauge",
            )
        )
    except Exception:
        # 读最近日志时出任何错，都不能让 ``/api/system/metrics`` 整个返回 5xx。
        # 少一行 ``aiia_recent_errors_5min``，比让 Prometheus 把整个 target 标红更可以接受。
        pass

    try:
        notif = _safe_notification_summary()
    except Exception:
        notif = None
    if isinstance(notif, dict):
        lines.append(
            _format_prom_metric(
                "aiia_notification_enabled",
                1 if notif.get("enabled") else 0,
                help_text="Whether the notification subsystem is enabled (1) or disabled (0).",
                metric_type="gauge",
            )
        )
        queue_size_raw = notif.get("queue_size")
        if isinstance(queue_size_raw, int | float):
            lines.append(
                _format_prom_metric(
                    "aiia_notification_queue_size",
                    int(queue_size_raw),
                    help_text="Current backlog size of the notification delivery queue.",
                    metric_type="gauge",
                )
            )
        success_rate_raw = notif.get("delivery_success_rate")
        if isinstance(success_rate_raw, int | float):
            lines.append(
                _format_prom_metric(
                    "aiia_notification_delivery_success_rate",
                    float(success_rate_raw),
                    help_text="Aggregated notification delivery success rate (0.0–1.0).",
                    metric_type="gauge",
                )
            )
        finalized = notif.get("events_finalized")
        if isinstance(finalized, int | float):
            lines.append(
                _format_prom_metric(
                    "aiia_notification_events_finalized_total",
                    int(finalized),
                    help_text="Total notification events that have reached a terminal state (success or final failure).",
                    metric_type="counter",
                )
            )
        in_flight = notif.get("events_in_flight")
        if isinstance(in_flight, int | float):
            lines.append(
                _format_prom_metric(
                    "aiia_notification_events_in_flight",
                    int(in_flight),
                    help_text="Notification events currently in flight (between submit and terminal state).",
                    metric_type="gauge",
                )
            )

        # 每个 provider 一行样本，用 ``provider`` 标签区分。同名指标族只输出一份 HELP / TYPE，
        # 原因见 ``_format_prom_metric_family``。
        per_provider = notif.get("per_provider")
        if isinstance(per_provider, dict):
            for (
                metric_suffix,
                key,
                help_text,
                metric_type,
            ) in _NOTIFICATION_PROVIDER_FIELD_SPECS:
                provider_metrics = _format_prom_metric_family(
                    f"aiia_notification_{metric_suffix}",
                    help_text=help_text,
                    metric_type=metric_type,
                    samples=_iter_notification_provider_metric_samples(
                        per_provider,
                        metric_suffix=metric_suffix,
                        key=key,
                        metric_type=metric_type,
                    ),
                )
                if provider_metrics:
                    lines.append(provider_metrics)

    # ``aiia_notification_send_duration_seconds{provider}``：按 provider 拆分的发送耗时
    # histogram。``last_latency_ms`` 只有最近一次，平均耗时也看不出长尾；要画 P95 得有 histogram。
    try:
        provider_latencies = _safe_notification_latency_histograms()
    except Exception:
        provider_latencies = {}
    if isinstance(provider_latencies, dict) and provider_latencies:
        notification_histogram_metrics = _format_prom_histogram_family(
            "aiia_notification_send_duration_seconds",
            help_text=(
                "Notification send duration distribution per provider. "
                "Buckets run from 0.05s to 10s; the MCP tool duration "
                "histogram uses its own, longer buckets."
            ),
            observations=_iter_notification_latency_histogram_observations(
                provider_latencies
            ),
        )
        if notification_histogram_metrics:
            lines.append(notification_histogram_metrics)

    # ``aiia_mcp_tool_calls_total{tool,status}``：仪表板用它算请求速率、错误率和成功率
    # （success / (success + failure)）。配合 ``get_mcp_error_stats()`` 的 ``{error_type}:{method}``
    # 计数，可以查「哪个工具错得最多，错的是什么类型」。
    mcp_tool_call_metrics_module = _get_mcp_tool_call_metrics_module()
    if mcp_tool_call_metrics_module is None:
        tool_stats = {}
    else:
        try:
            tool_stats = mcp_tool_call_metrics_module.get_mcp_tool_call_stats()
        except Exception:
            tool_stats = {}

    if isinstance(tool_stats, dict) and tool_stats:
        mcp_tool_call_metrics = _format_prom_metric_family(
            "aiia_mcp_tool_calls_total",
            help_text=(
                "Total MCP tool invocations by tool name and outcome. "
                "The outcome is failure when the tool raised an exception, "
                "and success when it returned normally."
            ),
            metric_type="counter",
            samples=_iter_mcp_tool_call_samples(tool_stats),
        )
        if mcp_tool_call_metrics:
            lines.append(mcp_tool_call_metrics)

    # ``aiia_mcp_tool_call_duration_seconds{tool,status}``：按工具拆分的耗时 histogram，
    # 可以画 P95 耗时，也能对比成功和失败的耗时。加上上面的计数器，就是完整的 RED
    # （Rate / Errors / Duration）三项指标。
    if mcp_tool_call_metrics_module is None:
        tool_latency = {}
    else:
        try:
            tool_latency = (
                mcp_tool_call_metrics_module.get_mcp_tool_call_latency_snapshot()
            )
        except Exception:
            tool_latency = {}

    if isinstance(tool_latency, dict) and tool_latency:
        mcp_tool_latency_metrics = _format_prom_histogram_family(
            "aiia_mcp_tool_call_duration_seconds",
            help_text=(
                "MCP tool invocation duration distribution by tool name "
                "and outcome. The buckets suit human-in-the-loop "
                "feedback latency: from 0.1s (instant) "
                "to 600s (a long research round)."
            ),
            observations=_iter_mcp_tool_latency_histogram_observations(tool_latency),
        )
        if mcp_tool_latency_metrics:
            lines.append(mcp_tool_latency_metrics)

    return "".join(lines)


def _get_client_ip() -> str:
    """这次请求的客户端 IP，与访问控制、限流使用同一来源。

    ``before_request`` 钩子把 ``SecurityMixin._current_client_ip()`` 的答案放在
    ``g.client_ip``。同机反向代理后面所有请求的连接地址都是 127.0.0.1，按连接地址
    判断“是不是本机”，每个通过访问控制的访问者都会算本机；这里给的是代理写下的
    访问者地址（只信任来自本机的连接，取 ``trusted_proxy_hops`` 指的那一项）。
    钩子没有跑过时给空串，调用方按“不是本机”处理。
    """
    return g.get("client_ip", "")


def _visitor_is_hidden() -> bool:
    """本机反向代理有没有说访问者是谁：``before_request`` 钩子判过，放在 ``g.visitor_is_hidden``。

    请求从回环地址连进来、带着代理头、却没有可用的 ``X-Forwarded-For`` 时为真：连接地址只是
    代理自己，访问者是谁不知道。钩子没有跑过时为假（那时 ``_get_client_ip`` 也是空串）。
    """
    return bool(g.get("visitor_is_hidden", False))


def _is_loopback_request() -> bool:
    """访问者本人在本机（127.0.0.1 / ::1）才允许；经本机代理来的远程访问者、
    代理没说是谁的访问者都不算。"""
    return not _visitor_is_hidden() and _get_client_ip() in _resolve_loopback_ips()


def _get_configured_api_token() -> str:
    """读取 ``network_security.api_token``；空字符串表示未配置（关闭认证）。

    config 加载失败时返回空串，与「未配置」等价；不让 config 故障扩大成
    端点 500 错误。Token 字符串本身仅在 endpoint 路径内对比，不写日志、
    不写错误响应（避免被 stderr / response body 泄漏到 PII 通道）。
    """
    return configured_api_token(get_config)


def _extract_request_api_token() -> str:
    """从当前 Flask 请求里提取 client 提交的 API token。

    优先级（first-match-wins）：

    1. ``Authorization: Bearer <token>``（IETF RFC 6750），监控
       仪表板 / 第三方工具默认走这条；
    2. ``X-API-Token: <token>``：curl / Postman 手写更直观，PWA 走
       ``fetch`` 时也可以省掉 ``Authorization`` 的 CORS preflight 开销。

    返回空串表示没附带 token；不引发异常，让 caller 决定 401 / 403 / 200。
    """
    return extract_presented_token(request.headers)


def _is_api_token_authorized() -> bool:
    """当请求附带与 config 一致的 API token 时返回 True。

    比较规则（constant-time、按字节、非 ASCII 的头不抛异常）见
    ``web_ui_auth.token_matches``；令牌墙用的是同一个函数。

    返回 False 的情形：
    - config 未配置 token（``api_token == ""``）时本函数不能授权任何
      请求，调用者需要回退到 loopback gate；
    - client 没附带 token；
    - client 附带的 token 与 config 不匹配。

    本函数不记日志，避免错误的 token 字符串被脱敏器漏过进 stderr。
    """
    return token_matches(_get_configured_api_token(), _extract_request_api_token())


def _is_authorized() -> bool:
    """统一的「敏感端点准入」判定：loopback 来源或带有效 API token。

    设计原则：

    - 默认行为不变：``api_token`` 未配置时，仅 loopback 通过，现有
      loopback-only 端点语义保留；
    - 配置 ``api_token`` 后叠加 loopback（不替换）：本机用户不
      被迫在 curl 里粘 token，反向代理 / LAN PWA 等 non-loopback 场景拿
      token 即可通过；
    - 不引入「token-only 模式」：避免 fail-closed 配置错误把本机管理员
      锁在门外。如果未来确实需要严格 token-only，再加新字段
      ``api_token_strict = true`` 显式 opt-in。

    用法：所有原本 ``if not _is_loopback_request(): return 403`` 的端点
    都换成 ``if not _is_authorized(): return 403``。
    """
    return _is_loopback_request() or _is_api_token_authorized()


def _resolve_allowed_paths() -> list[Path]:
    """生成本次请求允许打开的配置文件路径白名单。"""
    candidates: list[Path] = []
    try:
        cfg = get_config()
        config_file = getattr(cfg, "config_file", None)
        if config_file:
            candidates.append(Path(str(config_file)).resolve())
    except Exception as exc:
        logger.warning(f"获取当前配置文件路径失败: {exc}")

    from ai_intervention_agent.config_manager import find_default_config_template

    template = find_default_config_template()
    if template is not None:
        candidates.append(template.resolve())

    deduped: list[Path] = []
    seen: set[str] = set()
    for path in candidates:
        key = str(path)
        if key not in seen:
            seen.add(key)
            deduped.append(path)
    return deduped


def _detect_default_editor() -> tuple[str | None, list[str]]:
    """自动探测可用的编辑器，返回 (绝对路径, 额外参数)。"""

    env_choice = os.environ.get("AI_INTERVENTION_AGENT_OPEN_WITH", "").strip()
    if env_choice:
        env_path = shutil.which(env_choice)
        if env_path:
            return env_path, []
        logger.warning(
            f"AI_INTERVENTION_AGENT_OPEN_WITH={env_choice!r} 不在 PATH 中，已忽略"
        )

    for name, extra in _AUTO_DETECT_EDITORS:
        cmd_path = shutil.which(name)
        if cmd_path:
            return cmd_path, list(extra)
    return None, []


def _system_open_command(target: Path) -> list[str] | None:
    """返回以系统默认应用打开文件的命令。失败返回 None。"""
    target_str = str(target)
    if sys.platform == "darwin":
        opener = shutil.which("open")
        if opener:
            return [opener, target_str]
    elif sys.platform.startswith("win"):
        comspec = os.environ.get("COMSPEC") or shutil.which("cmd")
        if comspec:
            return [comspec, "/c", "start", "", target_str]
    else:
        for opener_name in ("xdg-open", "gio"):
            opener = shutil.which(opener_name)
            if opener:
                if opener_name == "gio":
                    return [opener, "open", target_str]
                return [opener, target_str]
    return None


class SystemRoutesMixin:
    """系统集成路由：``/api/system/*`` 下的打开配置文件、网络地址状态、SSE 统计、健康检查、指标、日志级别、最近日志和 API token 端点。"""

    if TYPE_CHECKING:
        app: Flask
        limiter: Any
        host: str
        port: int
        external_base_url: str

    def _setup_system_routes(self) -> None:
        @self.app.route("/api/system/open-config-file", methods=["POST"])
        @self.limiter.limit("20 per minute")
        def open_config_file() -> ResponseReturnValue:
            """用本机 IDE / 默认应用打开当前配置文件

            不幂等：每次成功调用都会用 ``subprocess.Popen`` 启动一个新的
            子进程。编辑器是 GUI 应用时，系统通常聚焦已有窗口，而不是新开
            一个，但服务端仍会启动新进程，并消耗进程号、文件描述符和限流配额。
            重复点击或自动重试不安全：既浪费限流配额（20 次/分钟），又可能让
            用户看到窗口多次闪烁。客户端应在按钮按下后禁用它，并冷却一段
            时间；网络超时后不要自动重发。

            ---
            tags:
              - System
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                required: false
                schema:
                  type: object
                  properties:
                    path:
                      type: string
                      description: |
                        要打开的配置文件路径；若省略则使用当前进程读取的配置文件。
                        必须命中后端白名单（当前配置文件或仓库内的 default 模板），
                        否则返回 403。
                    editor:
                      type: string
                      description: |
                        手动指定编辑器（如 cursor / code / system）。
                        留空时自动探测；不在白名单中的取值会被忽略并回退到自动探测。
            responses:
              200:
                description: 已经触发外部进程打开（不保证窗口聚焦成功）
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    path:
                      type: string
                      description: 实际打开的文件路径
                    editor:
                      type: string
                      description: 实际使用的命令（基名），"system" 表示系统默认
              400:
                description: 没有可打开的配置文件：服务器解析不出路径、文件不存在，或 `path` 不是字符串 / 解析不了
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: '说明文字（英文），例如 "Config file does not exist: <path>"'
              403:
                description: 不是本机访问、也没带有效 API token，或路径不在白名单中
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文，固定的）：哪一道门没过
              500:
                description: 没有可用的编辑器、编辑器在探测和启动之间消失，或启动失败
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文，固定的），具体原因只写在日志里
            """
            if not _is_authorized():
                logger.warning(
                    f"open-config-file 拒绝未授权请求: client={_get_client_ip()!r}"
                )
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": (
                                "Only loopback callers or requests with a valid "
                                "API token (Authorization: Bearer / X-API-Token) "
                                "are allowed."
                            ),
                        }
                    ),
                    403,
                )

            payload = optional_json_object()

            allowed_paths = _resolve_allowed_paths()
            if not allowed_paths:
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": "Server has no resolvable config file path.",
                        }
                    ),
                    400,
                )

            requested_raw = payload.get("path")
            target: Path | None = None
            if requested_raw:
                if not isinstance(requested_raw, str):
                    return (
                        jsonify(
                            {
                                "success": False,
                                "error": "`path` must be a string when provided.",
                            }
                        ),
                        400,
                    )
                try:
                    candidate = Path(requested_raw).expanduser().resolve()
                except Exception:
                    return (
                        jsonify(
                            {
                                "success": False,
                                "error": "Cannot resolve the provided path.",
                            }
                        ),
                        400,
                    )
                if candidate not in allowed_paths:
                    return (
                        jsonify(
                            {
                                "success": False,
                                "error": (
                                    "Provided path is not in the server-side "
                                    "allow-list of config files."
                                ),
                            }
                        ),
                        403,
                    )
                target = candidate
            else:
                target = allowed_paths[0]

            assert target is not None
            if not target.exists():
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": f"Config file does not exist: {target}",
                        }
                    ),
                    400,
                )

            editor_choice = str(payload.get("editor") or "").strip().lower()
            editor_path: str | None = None
            extra_args: list[str] = []
            editor_basename: str = ""

            if editor_choice and editor_choice not in _ALLOWED_EDITOR_NAMES:
                logger.warning(
                    f"open-config-file 收到未知 editor={editor_choice!r}，已忽略"
                )
                editor_choice = ""

            if editor_choice in {"system", "default"}:
                editor_path = None
            elif editor_choice:
                editor_path = shutil.which(editor_choice)
                if editor_path:
                    for name, extra in _AUTO_DETECT_EDITORS:
                        if name == editor_choice:
                            extra_args = list(extra)
                            break
                else:
                    logger.info(
                        f"显式 editor={editor_choice!r} 未在 PATH 中，回退到自动探测"
                    )

            if editor_path is None and editor_choice not in {"system", "default"}:
                editor_path, extra_args = _detect_default_editor()

            if editor_path:
                editor_basename = Path(editor_path).name
                cmd: list[str] = [editor_path, *extra_args, str(target)]
            else:
                fallback = _system_open_command(target)
                if fallback is None:
                    return (
                        jsonify(
                            {
                                "success": False,
                                "error": (
                                    "No editor found in PATH and no system "
                                    "default opener available."
                                ),
                            }
                        ),
                        500,
                    )
                cmd = fallback
                editor_basename = "system"

            try:
                subprocess.Popen(
                    cmd,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    close_fds=True,
                    start_new_session=True,
                    shell=False,
                )
            except FileNotFoundError as exc:
                logger.error(f"启动编辑器失败（可执行文件丢失）: {exc}")
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": "Editor command vanished between detection and exec.",
                        }
                    ),
                    500,
                )
            except OSError as exc:
                logger.error(f"启动编辑器失败: {exc}", exc_info=True)

                return (
                    jsonify(
                        {
                            "success": False,
                            "error": (
                                "Failed to launch editor; check server logs "
                                "for details."
                            ),
                        }
                    ),
                    500,
                )

            logger.info(f"已请求 {editor_basename!r} 打开配置文件: {target}")
            return jsonify(
                {
                    "success": True,
                    "path": str(target),
                    "editor": editor_basename,
                }
            )

        @self.app.route("/api/system/network-base-url-status", methods=["GET"])
        @self.limiter.limit("60 per minute")
        def network_base_url_status() -> ResponseReturnValue:
            """返回当前 Web UI 的对外 base_url 诊断信息。

            ---
            tags:
              - System
            description: |
                设置面板（Bark / 跨设备通知）用本接口判断 ``effective_base_url``
                是否回环、并展示 ``suggested_lan_base_url`` 推荐值，引导用户配
                ``web_ui.external_base_url`` 或调整 ``network_security.bind_interface``。

                任意来源的请求都允许查询；LAN 上 PWA 设置面板也需要看到这个
                状态。所有字段都是诊断元数据，不暴露内部敏感配置。
            responses:
              200:
                description: 诊断快照
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    effective_base_url:
                      type: string
                      description: |
                        ``resolve_external_base_url(for_external_use=False)`` 的结果，
                        即"通常会展示给用户的 base_url"。可能是 loopback。
                    is_loopback:
                      type: boolean
                      description: |
                        ``effective_base_url`` 是否命中 ``is_loopback_url``。
                        ``true`` 表示跨设备点击通知会失败。
                    external_safe_base_url:
                      type: string
                      description: |
                        ``for_external_use=True`` 模式的结果；loopback 时为空串，
                        Bark 推送链路实际用这个。
                    suggested_lan_base_url:
                      type: string
                      description: |
                        ``suggest_lan_base_url`` 探测结果（``http://<lan-ip>:<port>``）。
                        探测失败 / 离线返回空串。
                    recommendation:
                      type: string
                      description: |
                        ``configure_external_base_url`` / ``bind_lan_interface`` /
                        ``ok``，对应不同的修复建议（前端可选择性国际化）。
                    port:
                      type: integer
                      description: |
                        这个 Web UI 实际监听的端口，``suggested_lan_base_url`` 用的也是它。
                        配置文件里的 ``web_ui.port`` 可能不同：启动 Web UI 的 MCP 服务
                        可能用了环境变量 ``AI_INTERVENTION_AGENT_WEB_UI_PORT`` 或 ``--port``。
              500:
                description: 探测 base_url 时出错
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文，固定的）
            """
            try:
                import ai_intervention_agent.server_config as server_config

                # 用这个 Web UI 自己监听的地址和端口来算：启动它的 MCP 服务可能用了环境变量
                # 或 ``--port``，这时 ``web_ui.port`` 写的不是真实端口；MCP 进程按真实端口
                # 生成推送链接，这里的诊断要和它一致。
                own = server_config.WebUIConfig.model_construct(
                    host=self.host,
                    port=self.port,
                    external_base_url=self.external_base_url,
                )
                effective = server_config.resolve_external_base_url(own) or ""
                external_safe = (
                    server_config.resolve_external_base_url(own, for_external_use=True)
                    or ""
                )
                is_loopback = bool(
                    effective and server_config.is_loopback_url(effective)
                )
                port = own.port

                suggested_lan: str = ""
                if is_loopback or not external_safe:
                    suggested_lan = server_config.suggest_lan_base_url(port) or ""

                if not is_loopback and external_safe:
                    recommendation = "ok"
                elif suggested_lan:
                    recommendation = "configure_external_base_url"
                else:
                    recommendation = "bind_lan_interface"

                return jsonify(
                    {
                        "success": True,
                        "effective_base_url": effective,
                        "is_loopback": is_loopback,
                        "external_safe_base_url": external_safe,
                        "suggested_lan_base_url": suggested_lan,
                        "recommendation": recommendation,
                        "port": port,
                    }
                )
            except Exception as exc:
                logger.warning(
                    f"network-base-url-status 探测失败: {exc}", exc_info=True
                )
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": "Failed to resolve base url status",
                        }
                    ),
                    500,
                )

        @self.app.route("/api/system/ios-a2hs-dismiss", methods=["POST"])
        @self.limiter.limit("10 per minute")
        def ios_a2hs_dismiss() -> ResponseReturnValue:
            """记住用户已经关掉 iOS「添加到主屏幕」横幅。

            ---
            tags:
              - System
            description: |
                横幅的「不再显示」若只写进 localStorage，就不够用：快捷指令的
                「显示网页」（SFSafariViewController）与 Safari 不共享 localStorage，
                也不跨会话保留，所以用户每次从快捷指令打开 Web UI，都会再看到横幅。

                本端点把关闭状态写入 ``web_ui.ios_a2hs_hint_dismissed``
                （config.toml）。渲染页面时，服务端把它注入为
                ``window.AIIA_IOS_A2HS_DISMISSED``。在任何设备或会话里点一次叉，
                之后所有访问都不再显示横幅（这是单用户工具，所以关闭对所有访问生效）。

                幂等：重复调用结果一致（true 只会被写成 true）。
                任何来源都可以调用：横幅只出现在远程 iOS 设备上，只放行
                loopback 来源会让它完全失效；写入的是固定的布尔值，没有注入风险。
            responses:
              200:
                description: 关闭状态已交给配置管理器保存（写盘走后台定时器；config.toml 被手改坏时只在本进程内生效，应答不报告这一点）
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
              500:
                description: 配置写入失败
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
            """
            try:
                cfg = get_config()
                web_section = cfg.get_section("web_ui") or {}
                if not web_section.get("ios_a2hs_hint_dismissed"):
                    web_section["ios_a2hs_hint_dismissed"] = True
                    cfg.update_section("web_ui", web_section)
                    logger.info("用户已关掉 iOS「添加到主屏幕」横幅，状态已写入配置")
                return jsonify({"success": True})
            except Exception as exc:
                logger.warning(f"ios-a2hs-dismiss 写入失败: {exc}", exc_info=True)
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": "Failed to persist dismiss state",
                        }
                    ),
                    500,
                )

        # 设置页的「活动面板」已经下线（见 ``tests/test_feat_remove_test_uis_removed.py``）。
        # 这个端点仍然保留：MCP 服务器的 ``aiia://server/info`` 资源（``sse_bus``
        # 子块，见 ``server._fetch_sse_stats_cached``）、``scripts/smoke_test_r50.py``，
        # 以及监控和调试都靠它程序化拉取 SSE 总线指标。本项目自己的页面、
        # VS Code 面板和扩展不调用它。删除前先 grep ``/api/system/sse-stats``。
        @self.app.route("/api/system/sse-stats", methods=["GET"])
        @self.limiter.limit("60 per minute")
        def sse_stats() -> ResponseReturnValue:
            """返回 SSE 总线运行时计数器。

            ---
            tags:
              - System
            description: |
                给运维脚本和监控系统提供 SSE 总线的健康指标快照（MCP 服务器的
                ``aiia://server/info`` 资源，``sse_bus`` 子块，取的就是本端点；本项目自己的
                页面、VS Code 面板和扩展不调用它）：
                ``emit_total`` / ``latest_event_id`` / ``gap_warnings_emitted`` /
                ``backpressure_discards`` / ``subscriber_count`` / ``history_size`` /
                ``heartbeat_total`` / ``oversize_drops`` / ``emit_by_type`` /
                ``latency_ms`` / ``schema_validate_mode`` / ``schema_violation_total``。

                所有字段都是单调累计值或瞬时值；调用方可以记两次快照来算速率。
                任意来源的请求都允许查询。这是只读诊断数据，不含任何
                敏感配置或用户内容（响应里只有计数）。
            responses:
              200:
                description: SSE 总线指标快照
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    emit_total:
                      type: integer
                      description: 服务端发出事件的累计次数
                    latest_event_id:
                      type: integer
                      description: 最近一个事件的 id
                    gap_warnings_emitted:
                      type: integer
                      description: 服务端发出 gap_warning 事件的累计次数（客户端续传时给的事件 id 比历史窗口里最早的事件还旧）
                    backpressure_discards:
                      type: integer
                      description: 服务端因订阅者队列已满或积压超过阈值而踢掉订阅者的累计次数
                    subscriber_count:
                      type: integer
                      description: 当前活跃 SSE 订阅者数（瞬时值）
                    history_size:
                      type: integer
                      description: 当前 SSE 历史缓冲里的事件数（瞬时值，最多 128）
                    heartbeat_total:
                      type: integer
                      description: 服务端因等待超时而发出 heartbeat 帧的累计次数
                    oversize_drops:
                      type: integer
                      description: 事件序列化后超过字节上限，被一条 oversize_drop 提示事件顶替的累计次数
                    emit_by_type:
                      type: object
                      description: 每种事件类型发出的累计次数；类型超过 100 种时，多出来的计入 __other__
                      additionalProperties:
                        type: integer
                    schema_validate_mode:
                      type: string
                      enum: ["off", warn, strict]
                      description: 进程启动时从环境变量 AIIA_SSE_SCHEMA_VALIDATE 读到的模式；取值不合法时按 off 处理
                    schema_violation_total:
                      type: integer
                      description: 校验开启（warn 或 strict）时，内容不符合事件 schema 的事件累计数
                    latency_ms:
                      type: object
                      description: |
                        事件从发出到送达订阅者的延迟分布快照，取最近最多 512 个样本。
                        p50_ms 和 p95_ms 的单位是毫秒（保留 2 位小数）；count 为 0
                        （刚启动，还没有样本）时两者都是 null。
                      properties:
                        p50_ms:
                          type: number
                          nullable: true
                          description: 50 分位延迟（毫秒）；count 为 0 时为 null
                        p95_ms:
                          type: number
                          nullable: true
                          description: 95 分位延迟（毫秒）；count 为 0 时为 null
                        count:
                          type: integer
                          description: 当前参与计算的样本数（最多 512）
              500:
                description: 读取 SSE 总线快照时出错
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文，固定的）
            """
            try:
                from ai_intervention_agent.web_ui_routes.task import _sse_bus

                snapshot = _sse_bus.stats_snapshot()
                return jsonify({"success": True, **snapshot})
            except Exception as exc:
                logger.warning(f"sse-stats 探测失败: {exc}", exc_info=True)
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": "Failed to read SSE stats snapshot",
                        }
                    ),
                    500,
                )

        # 设置页的「活动面板」已经下线。这个端点仍然保留：Prometheus exporter、
        # k8s liveness probe，以及通知自检之后的二次校验
        # （``POST /api/system/notifications/test``）都依赖它。不要因为 UI 下线就删这个路由。
        @self.app.route("/api/system/health", methods=["GET"])
        @self.limiter.limit("120 per minute")
        def system_health() -> ResponseReturnValue:
            """综合健康检查，适合 K8s liveness/readiness probe 与监控仪表板。

            ---
            tags:
              - System
            description: |
                聚合 SSE bus / TaskQueue / 最近 5 分钟 ERROR 及以上日志数 / 通知子系统 四个维度的
                健康指标，用一份简单 JSON 给监控系统消费。不含敏感信息（无
                prompt 内容、无 config 字段值），所有字段都是数值 / enum / 路径，
                可直接对接 Datadog / Prometheus / 自建监控。路径等说这台电脑本身的字段
                只给本机的访问者或出示 API token 的访问者（见下面的响应规约）。

                ## 响应规约

                * ``status``：整体健康度的 enum：

                  - ``healthy``：所有子系统正常；
                  - ``degraded``：最近 5 分钟有 ERROR 或 CRITICAL 日志（只数日志环形缓冲里还留着的
                    条目），或 SSE 背压丢弃数（自进程启动累计）大于 0，或通知已启用且
                    投递成功率明显偏低（<80% 且 finalized 样本 ≥30），但服务仍在跑，
                    监控可以告警但不应自动重启；
                  - ``unhealthy``：任何子系统拉取失败 / 内部异常，监控应当 page
                    on-call。

                * ``checks``：各子检查的 ``{ok: bool, ...}`` 详情，方便定位问题。

                * ``ts_unix``：本次 health 评估时刻（int 秒），监控可基于它检测
                  端点本身的 freshness。

                * ``version``：项目版本；探测失败为 ``null``。

                * ``uptime_seconds``：进程启动至今秒数（float，三位小数）；
                  探测失败为 ``null``。

                * ``config_file_path``：当前配置文件绝对路径（仅路径，不含字段值）；
                  探测失败或未配置为 ``null``。

                * ``web_ui_env_overrides``：生效的 ``web_ui`` env 覆盖。
                  ``{}`` 表示无覆盖；``null`` 表示探测失败。

                * ``build``：``{git_commit, git_branch, git_dirty}``；非源码检出部署常为
                  ``"unknown"``；整体探测失败为 ``null``。

                * 以上三个字段说的是这台电脑本身，只给本机的访问者，或出示 API token 的访问者
                  （``Authorization: Bearer <token>`` 或 ``X-API-Token``）。其他访问者得到
                  ``null``：路由对监控开放，状态码、``status`` 和 ``checks`` 照常给，
                  但不把路径、环境变量和提交号给陌生设备。

                * ``checks.notification.per_provider``：四家 provider 摘要。
                  不暴露 ``last_error`` 原文，仅有 ``last_error_present`` 与
                  ``last_error_class``。可与 ``POST /api/system/notifications/test``
                  联用定位故障 provider。

                * ``last_error_class``：``last_error`` 的稳定分类（``client_error``、
                  ``server_error``、``network_error``、``timeout``、
                  ``not_registered``、``unknown``）。分类优先级：先判
                  ``provider_not_registered``（→ ``not_registered``），再 5xx > 4xx >
                  timeout > network > unknown。

                * ``success_streak`` / ``failure_streak``：连
                  续成功 / 连续失败计数（互斥，同时只有一个 > 0）。
                  比"成功率掉到 X% 之下"更早发现「这家 provider 突然
                  全挂」型故障；监控可对 ``failure_streak >= N`` 直接
                  alert，避免等待 finalized sample 累积到 30 才识别异
                  常。第一次成功 / 失败时分别累加自己的 streak，并把
                  另一边 streak 归 0。``provider_not_registered``（route
                  到 ``last_error_class=not_registered``）和异常路径
                  都计为 failure，累加 failure_streak。

                ## HTTP 状态码

                * 200（``healthy`` / ``degraded``）：服务可用；
                * 503（``unhealthy``）：服务有内部问题，K8s readiness probe 应据此
                  判定不发流量给本实例。

                限流 120 次/分钟（高于 sse-stats 的 60 次和 recent-logs 的 30 次），
                因为 K8s probe 默认 10 s 一次，120 次/分钟给两个实例共用足够余量。
            responses:
              200:
                description: 服务健康（healthy 或 degraded）
              503:
                description: 服务不健康（任意子检查内部异常）
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [unhealthy]
                      description: 固定为 "unhealthy"
                    ts_unix:
                      type: integer
                      description: 本次检查的 Unix timestamp（秒）
                    checks:
                      type: object
                      description: 各子检查的状态映射
            """
            now = time.time()
            ts = int(now)
            checks: dict[str, dict[str, object]] = {}
            try:
                from ai_intervention_agent.web_ui_routes.task import _sse_bus

                snap = _sse_bus.stats_snapshot()
                checks["sse_bus"] = {
                    "ok": True,
                    "subscriber_count": snap.get("subscriber_count", 0),
                    "backpressure_discards": snap.get("backpressure_discards", 0),
                    "gap_warnings_emitted": snap.get("gap_warnings_emitted", 0),
                }
            except Exception as exc:
                checks["sse_bus"] = {"ok": False, "error": str(exc)}

            try:
                from ai_intervention_agent.task_queue_singleton import get_task_queue

                tq = get_task_queue()

                count_dict = tq.get_task_count()
                checks["task_queue"] = {
                    "ok": True,
                    "total": count_dict.get("total", 0),
                    "max_tasks": tq.max_tasks,
                }
            except Exception as exc:
                checks["task_queue"] = {"ok": False, "error": str(exc)}

            try:
                from ai_intervention_agent.enhanced_logging import (
                    get_recent_error_stats,
                )

                cutoff = ts - 300
                error_count, buffer_total = get_recent_error_stats(cutoff)
                checks["recent_errors"] = {
                    "ok": True,
                    "count_last_5min": error_count,
                    "buffer_total": buffer_total,
                }
            except Exception as exc:
                checks["recent_errors"] = {"ok": False, "error": str(exc)}

            notification_summary = _safe_notification_summary(now)
            if notification_summary is None:
                checks["notification"] = {"ok": False, "error": "summary unavailable"}
            else:
                checks["notification"] = {"ok": True, **notification_summary}

            all_ok = all(check.get("ok") for check in checks.values())

            sse_check = checks.get("sse_bus")
            re_check = checks.get("recent_errors")
            bp_raw = (
                sse_check.get("backpressure_discards", 0)
                if isinstance(sse_check, dict)
                else 0
            )
            err_raw = (
                re_check.get("count_last_5min", 0) if isinstance(re_check, dict) else 0
            )
            backpressure = bp_raw if isinstance(bp_raw, int) else 0
            recent_err_count = err_raw if isinstance(err_raw, int) else 0

            notif_check = checks.get("notification")
            notif_degraded = False
            if isinstance(notif_check, dict) and notif_check.get("ok"):
                enabled = bool(notif_check.get("enabled", False))
                finalized_raw = notif_check.get("events_finalized", 0)
                finalized = (
                    int(finalized_raw) if isinstance(finalized_raw, int | float) else 0
                )
                rate_raw = notif_check.get("delivery_success_rate")
                if (
                    enabled
                    and finalized >= 30
                    and isinstance(rate_raw, int | float)
                    and float(rate_raw) < 0.8
                ):
                    notif_degraded = True

            if not all_ok:
                status = "unhealthy"
            elif backpressure > 0 or recent_err_count > 0 or notif_degraded:
                status = "degraded"
            else:
                status = "healthy"

            payload: dict[str, object] = {
                "status": status,
                "ts_unix": ts,
                "checks": checks,
                "version": _safe_project_version(),
                "uptime_seconds": _safe_uptime_seconds(),
                "config_file_path": _safe_config_file_path(),
                "web_ui_env_overrides": _safe_web_ui_env_overrides(),
                "build": _safe_build_info(),
            }
            if not _is_authorized():
                for field in _HOST_DETAIL_FIELDS:
                    payload[field] = None
            http_code = 503 if status == "unhealthy" else 200
            return jsonify(payload), http_code

        @self.app.route("/api/system/metrics", methods=["GET"])
        @self.limiter.limit("120 per minute")
        def system_metrics() -> ResponseReturnValue:
            """Prometheus exposition 端点 ``/api/system/metrics``。

            ---
            tags:
              - System
            produces:
              - text/plain
            description: |
                Prometheus 0.0.4 exposition format 输出，供 monitoring scrape
                （Prometheus / Grafana Agent / VictoriaMetrics / Datadog OpenMetrics
                ingestor 等都直接吃这种格式）。进程、SSE、任务队列、错误日志和通知这几类指标
                与 ``/api/system/health`` 来自同一批探测；MCP 工具调用的计数和耗时、通知发送耗时
                的 histogram 只在这里输出。

                使用：在 Prometheus ``scrape_configs:`` 加一条：

                ```yaml
                - job_name: ai-intervention-agent
                  metrics_path: /api/system/metrics
                  static_configs:
                    - targets: ['localhost:8080']
                  scrape_interval: 15s
                ```

                暴露的 metric 类别（HELP 字符串带具体含义）：

                * 进程：``aiia_uptime_seconds``，``aiia_build_info{version,git_*}``
                * SSE：计数器 / gauge（含 ``aiia_sse_emit_by_type_total{event_type}``，
                  按 event_type 拆分，与未标签化的 ``aiia_sse_emit_total`` 并存；
                  ``sum(by_type) == overall``），另有 ``aiia_sse_emit_to_deliver_ms{quantile}``
                  （事件从发出到送达的耗时，毫秒）
                * Security：``aiia_token_age_seconds`` 镜像
                  ``GET /api/system/api-token-info`` 的 ``age_seconds``；无 token 或
                  时间戳无效时不输出
                * SSE schema：``aiia_sse_schema_violation_total``（``AIIA_SSE_SCHEMA_VALIDATE``
                  为 warn/strict 时输出；关闭时不出现，便于 ``absent(...)`` 区分
                  「未监控」与「零违规」）
                * TaskQueue：``aiia_task_queue_size`` / ``aiia_task_queue_max``
                * 错误日志：``aiia_recent_errors_5min``
                * Notification：``aiia_notification_enabled`` /
                  ``aiia_notification_attempts_total{provider="bark|web|sound|system"}``
                  及 success/failure/streak 配套；``aiia_notification_send_duration_seconds{provider}``
                  是按 provider 拆分的发送耗时 histogram
                * MCP 工具：``aiia_mcp_tool_calls_total{tool,status}`` 计数，
                  ``aiia_mcp_tool_call_duration_seconds{tool,status}`` 耗时 histogram；
                  还没有调用记录时不输出

                PII 边界：与 ``/api/system/health`` 一致；所有 metric 值
                都是数值或 enum，绝不暴露 config 字段值 / token / device_key /
                last_error 原始字符串。

                失败优雅降级：任何子项探测失败，对应 metric 直接被跳过；
                整端点永远 200，最坏情况返回空 body 让监控发现 "metric 消失"
                而不是 5xx 拖累 scrape budget。

                限流 120 次/分钟（与 health 端点相同），够 Prometheus 默认
                15 s 一次的抓取，并给多个副本留出余量。
            responses:
              200:
                description: Prometheus exposition format（``text/plain; version=0.0.4``）
            """
            from flask import Response

            payload = _render_prometheus_metrics()
            # 用 ``content_type`` 而不是 ``mimetype``：``text/*`` 的 mimetype 会让 Werkzeug
            # 自行追加 ``; charset=utf-8``，这里要写出完整的 Content-Type。
            return Response(
                payload,
                status=200,
                content_type="text/plain; version=0.0.4; charset=utf-8",
            )

        @self.app.route("/api/system/log-level", methods=["GET"])
        @self.limiter.limit("60 per minute")
        def system_log_level_get() -> ResponseReturnValue:
            """查询当前运行时日志级别。

            ---
            tags:
              - System
            description: |
                返回 root logger 和 ``ai_intervention_agent`` 命名空间当前
                有效的日志级别，以及 ``POST`` 接受的取值清单（客户端界面渲染
                下拉菜单时不用硬编码）。

                任意来源的请求都允许查询；返回的只有取值清单和级别名，
                不含个人信息或敏感信息。限流 60 次/分钟，比 POST 宽松（查询
                没有副作用），但仍设了上限，避免被滥用来代替健康探针。
            responses:
              200:
                description: 当前日志级别快照
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    root_level:
                      type: string
                      description: root logger 的 effective level（如 "INFO"）
                    aiia_level:
                      type: string
                      description: ai_intervention_agent 命名空间的 effective level
                    valid_levels:
                      type: array
                      description: POST 接受的 5 个 enum 值
                      items:
                        type: string
              500:
                description: 读取日志级别时出错
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文），以 "internal error" 开头，后面是异常类名
            """
            try:
                from ai_intervention_agent.enhanced_logging import (
                    get_current_log_level,
                )

                snapshot = get_current_log_level()
            except Exception as exc:
                logger.error(
                    f"GET /api/system/log-level 内部错误: {type(exc).__name__}: {exc}"
                )
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": f"internal error: {type(exc).__name__}",
                        }
                    ),
                    500,
                )
            return jsonify({"success": True, **snapshot}), 200

        @self.app.route("/api/system/log-level", methods=["POST"])
        @self.limiter.limit("30 per minute")
        def system_log_level_post() -> ResponseReturnValue:
            """运行时修改 root logger 日志级别。

            ---
            tags:
              - System
            description: |
                不重启服务就能临时调高日志级别（用 ``DEBUG`` 排查具体问题），
                或调低它（事后恢复 ``WARNING``，避免 stderr 输出过多）。

                幂等：用同一个 ``level`` 调用多次，root logger 最后的级别相同。
                ``new_level`` 是这次设置的级别，``old_level`` 是调用前的级别。
                网络抖动或超时后，监控和自动化脚本可以安全地再发同一个请求，
                不会破坏 logger 状态。

                副作用：每次成功调用都会向 SSE 总线发出一个 ``log_level_changed``
                事件，即使 ``new_level`` 和 ``old_level`` 相等（监控面板能看到
                「N 秒前又被设成 DEBUG」）。要去重，就在 SSE 总线一侧做，
                不要让本端点提前返回。

                安全约束：

                * 仅 ``loopback`` 来源（``127.0.0.1`` / ``::1``），或带有效 API token
                  （``Authorization: Bearer <token>`` / ``X-API-Token: <token>``，
                  见 ``[network_security].api_token``）的请求允许调用，与
                  ``open-config-file`` 同档安全级别，避免远程主机通过
                  web UI 把日志炸到磁盘满；
                * 只接受 ``DEBUG`` / ``INFO`` / ``WARNING`` / ``ERROR`` /
                  ``CRITICAL`` 5 个 enum 值（大小写不敏感）；其他值返回 400；
                * 只改 root logger、它的所有 handler 和 ``werkzeug`` logger 的级别，
                  不接受任意 ``logger_name`` 参数（攻击面最小化）；
                * 修改不持久化：只影响当前进程，重启后回到环境变量或配置文件
                  设定的初始级别。运维忘记改回去，也不会污染配置。

                限流 30 次/分钟（与 ``recent-logs`` 相同）。这是偶尔切换用的
                运维端点，不适合高频调用。
            parameters:
              - in: body
                name: body
                required: true
                schema:
                  type: object
                  required:
                    - level
                  properties:
                    level:
                      type: string
                      description: 目标日志级别，5 个 enum 值之一
                      enum: [DEBUG, INFO, WARNING, ERROR, CRITICAL]
            responses:
              200:
                description: 修改成功
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    old_level:
                      type: string
                    new_level:
                      type: string
                    logger:
                      type: string
                      description: 始终为 "root"（本端点只支持 root logger）
              400:
                description: 请求体无效，或 level 不是 5 个允许值之一
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文）：level 缺失或不是字符串，或不是 5 个 enum 值之一（后一种会列出有效值）
              403:
                description: 不是本机访问、也没带有效 API token
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文，固定的）
              500:
                description: 修改日志级别时出了意外错误
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文），以 "internal error" 开头，后面是异常类名
            """
            if not _is_authorized():
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": (
                                "log-level changes require loopback caller or "
                                "valid API token (Authorization: Bearer / X-API-Token)"
                            ),
                        }
                    ),
                    403,
                )

            payload = optional_json_object()
            level = payload.get("level")
            if not isinstance(level, str):
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": "missing or non-string `level` field",
                        }
                    ),
                    400,
                )

            try:
                from ai_intervention_agent.enhanced_logging import (
                    apply_runtime_log_level,
                )

                result = apply_runtime_log_level(level)
            except ValueError as exc:
                return (
                    jsonify({"success": False, "error": str(exc)}),
                    400,
                )
            except Exception as exc:
                logger.error(
                    f"POST /api/system/log-level 内部错误: {type(exc).__name__}: {exc}"
                )
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": f"internal error: {type(exc).__name__}",
                        }
                    ),
                    500,
                )

            try:
                from ai_intervention_agent.web_ui_routes.task import _sse_bus

                _sse_bus.emit(
                    "log_level_changed",
                    {
                        "old_level": result.get("old_level"),
                        "new_level": result.get("new_level"),
                        "logger": result.get("logger", "root"),
                        "changed_by": _get_client_ip() or "unknown",
                    },
                )
            except Exception as exc:
                logger.debug(
                    f"log_level_changed SSE emit failed: {type(exc).__name__}: {exc}"
                )

            return jsonify({"success": True, **result}), 200

        @self.app.route("/api/system/rotate-api-token", methods=["POST"])
        @self.limiter.limit("5 per hour")
        def rotate_api_token() -> ResponseReturnValue:
            """本机管理员轮换 ``api_token``（NIST SP 800-63B 建议 30–90 天周期）。

            ---
            tags:
              - System
            description: |
                生成新的 32 字节 URL 安全随机 token（约 43 个字符），写入
                ``config.toml`` 的 ``[network_security].api_token``
                （保留注释，原子替换），并在响应体里返回这一次的新 token。

                不幂等：每次成功调用都生成全新的随机 token 和时间戳，旧 token
                立即失效。调用 N 次会产生 N 个新 token（前 N-1 个作废），
                并写 N 条审计日志。客户端不要自动重试：网络超时后不要重发，
                让用户手动确认是否生成成功（看 ``GET /api/system/api-token-info``
                的 ``rotated_at``）。

                同一次写入会更新 ``api_token_rotated_at``（ISO-8601 UTC）；
                ``GET /api/system/api-token-info`` 用它算 token 的年龄。清空
                ``api_token`` 时，``api_token_rotated_at`` 也会被清空。

                安全约束：

                * 仅 loopback 来源（``127.0.0.1`` / ``::1``）允许调用。
                  ``_is_authorized()`` 用 loopback OR token 复合鉴权，
                  本端点强制要求 loopback。不能用旧 token 直
                  接换新 token，避免「token 已经泄漏 → 攻击者自动续期」
                  这条攻击路径（业界普遍叫做 「token rotation hijacking」）。
                * 限流 5 次/小时：管理工具只是偶尔调用，攻击者高频尝试
                  会立即被限流。
                * 响应体含明文 token：这是 rotation 端点唯一返回时机；
                  admin 必须当场把它复制到 secret manager。后续
                  ``GET /api/system/...`` 端点都不再透出 token。
                * ``ConfigManager.get_all()`` 不返回 token；health / ``--print-config``
                  不会暴露新值。
                * 写入后 ``invalidate_all_caches()``，旧 token 立即失效。

                失败兜底：写入失败（磁盘满 / 权限错 / config 文件不
                可写）时返回 500 + ``error`` 字段，旧 token 仍然有效，
                不会让管理员被锁在门外。
            responses:
              200:
                description: 轮换成功，响应体含新 token（仅此一次返回明文）
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    api_token:
                      type: string
                      description: 新生成的 token；须立即记录到 secret manager
                    token_length:
                      type: integer
                      description: |
                        新 token 字符长度 (43：``secrets.token_urlsafe(32)``); 客户端可用于
                        sanity check 防止传输截断 (与 api_token 的 len 严格一致)。
                    rotated_at:
                      type: string
                      description: ISO-8601 UTC timestamp
              403:
                description: 非 loopback 来源（rotation 强制只允许本机）
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      description: 固定为 false
                    error:
                      type: string
                      description: '说明文字（英文，固定的）：rotation 只接受本机来源，不接受 API token'
              500:
                description: 写入 config 失败
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      description: 固定为 false
                    error:
                      type: string
                      description: 错误说明文本（写入失败原因）
              429:
                description: 速率超限（5/hour）；响应头 `Retry-After` 给出建议等待的秒数
                headers:
                  Retry-After:
                    type: integer
                    description: 建议等待的秒数（≥ 1）
                schema:
                  type: object
                  properties:
                    error:
                      type: string
                      enum: [rate_limit_exceeded]
                      description: 固定为 rate_limit_exceeded
            """

            if not _is_loopback_request():
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": (
                                "API token rotation requires loopback caller "
                                "(127.0.0.1 / ::1). Token-based auth is "
                                "deliberately rejected here to prevent "
                                "token-rotation-hijacking attacks."
                            ),
                        }
                    ),
                    403,
                )

            new_token = secrets.token_urlsafe(32)

            rotated_at = datetime.now(UTC).isoformat().replace("+00:00", "Z")
            try:
                cfg = get_config()
                cfg.update_network_security_config(
                    {"api_token": new_token, "api_token_rotated_at": rotated_at}
                )
            except Exception as exc:
                logger.error(
                    f"rotate-api-token 写入 config 失败: {type(exc).__name__}: {exc}"
                )
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": (
                                "Failed to persist new token; old token "
                                "remains active. Check disk space / file "
                                "permissions / config.toml writability."
                            ),
                        }
                    ),
                    500,
                )

            return jsonify(
                {
                    "success": True,
                    "api_token": new_token,
                    "token_length": len(new_token),
                    "rotated_at": rotated_at,
                }
            ), 200

        @self.app.route("/api/system/api-token-info", methods=["GET"])
        @self.limiter.limit("30 per minute")
        def api_token_info() -> ResponseReturnValue:
            """返回 API token 元数据（不含 token 本身）。

            ---
            tags:
              - System
            description: |
                给 admin 工具 / dashboard 查询 token age 信息，配合
                NIST SP 800-63B 推荐的 30-90 天轮换周期发 alert。

                响应字段：

                - ``has_token``: ``bool``，config 里 ``api_token`` 是否已
                  设置（非空 + 长度 ≥ 16）。
                - ``token_length``: ``int | None``，token 字符长度，
                  ``has_token=false`` 时为 ``null``。
                - ``rotated_at``: ``str``，上次轮换的 ISO-8601 UTC 时间戳
                  （由 ``POST /api/system/rotate-api-token`` 写入），从未
                  轮换则为空串。
                - ``age_seconds``: ``int | None``，当前时刻减
                  ``rotated_at`` 的秒差。``rotated_at`` 为空 → ``null``。

                安全约束：

                * 仅 loopback 来源，与 ``rotate-api-token`` 同款。
                  本端点不透出 token，但 token age 仍是敏感信息
                  （攻击者知道 token 已经用了 89 天可以预测下次 rotation
                  时机）。
                * 限流 30 次/分钟：管理工具可能轮询，30 次/分钟
                  足够，也能防滥用。

                不会返回 token 本身；rotation 端点是唯一返回明文
                token 的时机。如果你忘了存上次返回的 token，唯一恢复
                路径是 ``POST /api/system/rotate-api-token`` 再轮换一次。
            responses:
              200:
                description: token 元数据
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    has_token:
                      type: boolean
                      description: |
                        当前是否配置了可用的 API token (已设置且长度 >= 16);
                        未配置或太短为 false。
                    token_length:
                      type: integer
                      nullable: true
                      description: |
                        当前 token 字符长度 (rotate 生成的是 43); 用于客户端
                        sanity check; has_token=false 时为 null。
                    rotated_at:
                      type: string
                      description: |
                        上次 rotation 的 ISO-8601 UTC timestamp; 从未 rotate
                        过时为空字符串。
                    age_seconds:
                      type: integer
                      nullable: true
                      description: |
                        距 rotated_at 的秒数 (server 当前时刻 - rotated_at);
                        用于前端展示 "X days ago" 等友好时间。rotated_at 为空、
                        读不出来或在未来时为 null。
              403:
                description: 非 loopback 来源
              500:
                description: 读取 network_security 配置失败
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文，固定的）
            """

            if not _is_loopback_request():
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": (
                                "API token info endpoint requires loopback "
                                "caller (127.0.0.1 / ::1). Token age is "
                                "sensitive metadata."
                            ),
                        }
                    ),
                    403,
                )

            try:
                cfg = get_config()
                ns = cfg.get_network_security_config()
            except Exception as exc:
                logger.error(
                    f"api-token-info 读取 config 失败: {type(exc).__name__}: {exc}"
                )
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": "Failed to read network_security config.",
                        }
                    ),
                    500,
                )

            token = ns.get("api_token", "") if isinstance(ns, dict) else ""
            has_token = bool(token) and len(token) >= 16
            token_length = len(token) if has_token else None
            rotated_at = (
                ns.get("api_token_rotated_at", "") if isinstance(ns, dict) else ""
            )

            # 与 Prometheus 的 ``aiia_token_age_seconds``（``_safe_token_age_seconds``）
            # 共用同一个计算函数。它是纯函数，遇到脏数据也不写日志。
            age_seconds = _compute_age_seconds_from_iso(rotated_at)

            return (
                jsonify(
                    {
                        "success": True,
                        "has_token": has_token,
                        "token_length": token_length,
                        "rotated_at": rotated_at if isinstance(rotated_at, str) else "",
                        "age_seconds": age_seconds,
                    }
                ),
                200,
            )

        # 设置页的「活动面板」已经下线。这个端点仍然保留：MCP 服务器的
        # ``aiia://server/info`` 资源靠它取 Web UI 进程的日志（``recent_logs`` 子块，
        # 见 ``server._fetch_recent_logs_cached``）。CI 调试和支持工单也会手动 curl 它
        # （``curl /api/system/recent-logs?limit=50``）。本项目自己的页面、VS Code 面板
        # 和扩展不调用它。
        @self.app.route("/api/system/recent-logs", methods=["GET"])
        @self.limiter.limit("30 per minute")
        def recent_logs() -> ResponseReturnValue:
            """返回日志缓冲里最近 N 条 WARNING 及以上的日志。

            ---
            tags:
              - System
            description: |
                给运维脚本 / 监控系统拉取最近的 WARNING 及以上日志摘要，已脱敏
                （password / sk- key / ghp_ token 等由 ``LogSanitizer`` 替换为
                固定占位符）、单条 message 截断到 500 字符。

                ``limit`` 查询参数可选，默认 50。只认 1 到 200（缓冲容量）的整数；
                不是整数、小于 1 或大于 200 时按默认 50 处理，不会截成 200。
                返回顺序按时间正序（旧 → 新）。

                ``aiia://server/info`` 资源的 ``recent_logs`` 子块，是 MCP 进程自己的日志
                加上从本端点取到的 Web UI 进程最新 20 条；本端点存在的意义是：
                (1) 不经过 MCP 也能直接看 Web UI 进程的日志（``curl``、监控脚本；本项目
                自己的页面、VS Code 面板和扩展不调用它）；(2) 默认 20 条不够时可以拿更多。

                任意来源的请求都允许查询；内容已脱敏，不含敏感信息。
                限流 30 次/分钟，比 sse-stats 更严（最多 200 条，每条 message 最长
                500 字符，响应体相对大），避免被滥用来爬日志。
            parameters:
              - in: query
                name: limit
                description: 返回最近 N 条；默认 50；只认 1 到 200 的整数，其它值（含 0、负数、超过 200、不是整数）按 50 处理
                required: false
                type: integer
            responses:
              200:
                description: 最近 N 条日志快照
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    count:
                      type: integer
                      description: 实际返回条数（≤ limit）
                    entries:
                      type: array
                      description: 按时间正序的日志条目数组
                      items:
                        type: object
                        properties:
                          ts_unix:
                            type: integer
                          level_no:
                            type: integer
                          level_name:
                            type: string
                          logger_name:
                            type: string
                          message:
                            type: string
              500:
                description: 读取日志缓冲失败
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      description: 说明文字（英文，固定的）
            """
            try:
                from ai_intervention_agent.enhanced_logging import (
                    _LOG_RING_MAXLEN,
                    get_recent_logs,
                )

                raw_limit = request.args.get("limit", "")
                limit = 50
                if raw_limit:
                    try:
                        candidate = int(str(raw_limit).strip())
                        if 1 <= candidate <= _LOG_RING_MAXLEN:
                            limit = candidate
                    except (ValueError, TypeError):
                        pass

                entries = get_recent_logs(limit=limit)
                return jsonify(
                    {
                        "success": True,
                        "count": len(entries),
                        "entries": entries,
                    }
                )
            except Exception as exc:
                logger.warning(f"recent-logs 探测失败: {exc}", exc_info=True)
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": "Failed to read recent logs ring buffer",
                        }
                    ),
                    500,
                )

        @self.app.route("/api/system/open-config-file/info", methods=["GET"])
        @self.limiter.exempt
        def open_config_file_info() -> ResponseReturnValue:
            """返回当前可用的编辑器与允许打开的配置文件路径。

            前端用这个 endpoint 决定按钮是否可点、是否提示用户配置环境变量。

            ---
            tags:
              - System
            responses:
              200:
                description: 编辑器探测结果 + 允许打开的配置文件路径列表
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      description: 探测是否成功（通过鉴权的调用永远 true）
                    editor:
                      type: [string, "null"]
                      description: 默认编辑器命令名（例如 "code" / "subl"）；未探测到则 null
                    editor_available:
                      type: boolean
                      description: 是否存在可用编辑器
                    system_fallback_available:
                      type: boolean
                      description: 是否存在系统 open 后备（xdg-open / open）
                    allowed_paths:
                      type: array
                      items:
                        type: string
                      description: 允许打开的配置文件绝对路径列表（白名单）
                    primary_path:
                      type: [string, "null"]
                      description: allowed_paths 的第一项，即「打开配置文件」默认打开的那个；列表为空时为 null
              403:
                description: 非 loopback + 未携带有效 API token
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                    error:
                      type: string
            """
            if not _is_authorized():
                return (
                    jsonify(
                        {
                            "success": False,
                            "error": (
                                "Only loopback callers or requests with a valid "
                                "API token are allowed."
                            ),
                        }
                    ),
                    403,
                )

            editor_path, _extra = _detect_default_editor()
            allowed = _resolve_allowed_paths()
            return jsonify(
                {
                    "success": True,
                    "editor": Path(editor_path).name if editor_path else None,
                    "editor_available": bool(editor_path),
                    "system_fallback_available": _system_open_command(
                        allowed[0] if allowed else Path(".")
                    )
                    is not None,
                    "allowed_paths": [str(p) for p in allowed],
                    "primary_path": str(allowed[0]) if allowed else None,
                }
            )
