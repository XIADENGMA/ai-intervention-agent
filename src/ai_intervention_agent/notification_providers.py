"""通知提供者实现 - Web/Sound/Bark/System 四种通知方式。"""

import re
import string
import sys
import threading
import time
from abc import ABC, abstractmethod
from collections.abc import Callable
from importlib.util import find_spec
from typing import Any
from urllib.parse import quote

from ai_intervention_agent import bark_options, bark_retract
from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.notification_models import (
    NotificationEvent,
    NotificationType,
)

logger = EnhancedLogger(__name__)


_BARK_CLICK_URL_SCHEME_RE = re.compile(r"^[A-Za-z][A-Za-z0-9+.\-]*://\S+$")


def _is_acceptable_bark_click_url(url: str) -> bool:
    """判断字符串是否可作为 Bark 点击跳转 URL（任意 ``scheme://`` 形式）。"""
    if not isinstance(url, str):
        return False
    return bool(_BARK_CLICK_URL_SCHEME_RE.match(url))


def _stripped(value: Any) -> Any:
    """字符串去掉首尾空白；不是字符串的值原样返回。"""
    return value.strip() if isinstance(value, str) else value


def _bark_url_is_loopback(url: str) -> bool:
    """Bark provider 内部 helper：判断渲染出的点击 URL 是否回环地址。"""
    if not isinstance(url, str) or not url:
        return False
    if not url.lower().startswith(("http://", "https://")):
        return False
    try:
        from ai_intervention_agent.server_config import is_loopback_url
    except Exception:
        return False
    try:
        return bool(is_loopback_url(url))
    except Exception:
        return False


class _LazyHttpx:
    """延迟加载 httpx，同时保留 ``notification_providers.httpx.X`` 访问形态。"""

    def __getattr__(self, name: str) -> Any:
        import httpx as real_httpx

        globals()["httpx"] = real_httpx
        return getattr(real_httpx, name)


httpx: Any = _LazyHttpx()


class _BarkSafeFormatDict(dict):
    """str.format_map() 的兜底字典：未命中的 key 原样返回 "{key}"。"""

    def __missing__(self, key: str) -> str:
        return "{" + key + "}"


_BARK_TEMPLATE_FORMATTER = string.Formatter()


def _coerce_bark_format_value(value: Any) -> str:
    """把任意 value 转成对 URL 友好的字符串；非标量一律视为空。"""
    if value is None:
        return ""
    if isinstance(value, (str, int, float, bool)):
        return str(value)
    return ""


def render_bark_url_template(template: str, params: dict[str, Any]) -> str:
    """安全渲染 Bark 点击 URL 模板；任何渲染失败都退化为空 URL，不抛异常。

    模板是 ``str.format`` 语法，``params`` 里没有的名字原样保留（``{foo}`` 渲染为
    ``{foo}``）。模板写坏时——括号不成对、``{0}`` / ``{task_id[99]}`` 越界、
    ``{task_id.foo}`` 取不存在的属性、``{task_id[abc]}`` 用非整数下标、格式说明符
    非法——一律记 warning 并返回空串：调用方 ``BarkNotificationProvider.send`` 据此
    发出不带点击链接的推送，而不是因为一个异常把整条推送丢掉（R906：此前只接住
    ``ValueError`` / ``IndexError``，``AttributeError`` / ``TypeError`` 会一路抛到
    ``send`` 最外层，推送整条没发出去）。
    """
    tpl = (template or "").strip()
    if not tpl:
        return ""

    safe_params = _BarkSafeFormatDict(
        {key: _coerce_bark_format_value(val) for key, val in params.items()}
    )

    try:
        return _BARK_TEMPLATE_FORMATTER.vformat(tpl, (), safe_params).strip()
    except Exception as exc:
        logger.warning(
            f"渲染 Bark URL 模板失败: template={tpl!r} "
            f"error={type(exc).__name__}: {exc}; 已退化为空 URL"
        )
        return ""


class BaseNotificationProvider(ABC):
    """通知 Provider 抽象基类（阶段 A：统一接口与可观测性基线）。"""

    notification_type: NotificationType

    def __init__(self, config):
        self.config = config

    @abstractmethod
    def send(self, event: NotificationEvent) -> bool:
        """发送/准备通知。失败返回 False，异常应在内部捕获并降级为 False。"""

    def close(self) -> None:
        """释放资源（可选）。默认无操作。"""
        return


class WebNotificationProvider(BaseNotificationProvider):
    """Web 通知 - 把通知数据写进 event.metadata；没有代码读它，页面自己展示通知。"""

    def __init__(self, config):
        super().__init__(config)
        self.notification_type = NotificationType.WEB
        self.web_clients: dict[str, Any] = {}

    def register_client(self, client_id: str, client_info: dict[str, Any]):
        """注册 Web 客户端"""
        self.web_clients[client_id] = {"info": client_info, "last_seen": time.time()}
        logger.debug(f"Web客户端已注册: {client_id}")

    def unregister_client(self, client_id: str):
        """注销 Web 客户端"""
        if client_id in self.web_clients:
            del self.web_clients[client_id]
            logger.debug(f"Web客户端已注销: {client_id}")

    def send(self, event: NotificationEvent) -> bool:
        """准备通知数据到 event.metadata['web_notification_data']"""
        try:
            if not event.title or not event.title.strip():
                logger.warning(f"Web通知标题为空，跳过发送: {event.id}")
                return False

            if not event.message or not event.message.strip():
                logger.warning(f"Web通知消息为空，跳过发送: {event.id}")
                return False

            timeout = max(self.config.web_timeout, 1)

            metadata_copy = event.metadata.copy() if event.metadata else {}

            notification_data = {
                "id": event.id,
                "type": "notification",
                "title": event.title.strip(),
                "message": event.message.strip(),
                "timestamp": event.timestamp,
                "config": {
                    "icon": self.config.web_icon,
                    "timeout": timeout,
                    "auto_request_permission": self.config.web_permission_auto_request,
                    "mobile_optimized": self.config.mobile_optimized,
                    "mobile_vibrate": self.config.mobile_vibrate,
                },
                "metadata": metadata_copy,
            }

            event.metadata["web_notification_data"] = notification_data

            logger.debug(f"Web通知数据已准备: {event.id}")
            return True

        except Exception as e:
            logger.error(f"准备Web通知失败: {e}", exc_info=True)
            return False


class SoundNotificationProvider(BaseNotificationProvider):
    """声音通知 - 把音频数据写进 event.metadata；没有代码读它，页面自己播放声音。"""

    def __init__(self, config):
        super().__init__(config)
        self.notification_type = NotificationType.SOUND
        self.sound_files = {"default": "deng[噔].mp3", "deng": "deng[噔].mp3"}

    def send(self, event: NotificationEvent) -> bool:
        """准备声音数据到 event.metadata['sound_notification_data']，静音时返回True但不播放"""
        try:
            if self.config.sound_mute:
                logger.debug("声音通知已静音，跳过播放")
                return True

            sound_file = self.sound_files.get(
                self.config.sound_file, self.sound_files["default"]
            )

            volume = max(0.0, min(self.config.sound_volume, 1.0))

            metadata_copy = event.metadata.copy() if event.metadata else {}

            sound_data = {
                "id": event.id,
                "type": "sound",
                "file": sound_file,
                "volume": volume,
                "timestamp": event.timestamp,
                "metadata": metadata_copy,
            }

            event.metadata["sound_notification_data"] = sound_data

            logger.debug(
                f"声音通知数据已准备: {event.id} - {sound_file} (音量: {volume})"
            )
            return True

        except Exception as e:
            logger.error(f"准备声音通知失败: {e}", exc_info=True)
            return False


class BarkNotificationProvider(BaseNotificationProvider):
    """Bark iOS 推送 - 通过 HTTP POST 发送通知到 Bark 服务器。"""

    _RESERVED_KEYS = frozenset(
        {"title", "body", "device_key", "icon", "action", "url", "copy"}
    )

    _ALLOWED_METADATA_KEYS = frozenset(
        {
            "group",
            "level",
            "badge",
            "autoCopy",
            "isArchive",
            "sound",
            "event",
            "count",
            "source",
        }
    )

    _APNS_DEVICE_URL_RE = re.compile(
        r"(https://api\.push\.apple\.com/3/device/)[0-9a-fA-F]{16,}"
    )
    _LONG_HEX_RE = re.compile(r"\b[0-9a-fA-F]{32,}\b")
    _BRACKET_TOKEN_RE = re.compile(r"\[([A-Za-z0-9]{16,})\]")

    @classmethod
    def _sanitize_error_text(cls, text: str) -> str:
        """脱敏错误文本中的敏感 token"""
        if not text:
            return text
        sanitized = cls._APNS_DEVICE_URL_RE.sub(r"\1<redacted>", text)
        sanitized = cls._LONG_HEX_RE.sub("<redacted_hex>", sanitized)
        sanitized = cls._BRACKET_TOKEN_RE.sub("[<redacted_key>]", sanitized)
        return sanitized

    def __init__(self, config):
        """初始化 Session 连接池（3次重试）"""
        super().__init__(config)
        self.notification_type = NotificationType.BARK
        # R1096：哪个任务的推送发去了哪里。每个渠道自己一份：渠道没了（Bark 被关掉），
        # 推送的发送和撤回也都没了，这份记录不该比它活得更久。
        self._ledger = bark_retract.RetractionLedger()
        # R1096：正在后台撤回的线程。守护线程：进程退出不等它们（退出路径自己有限时的等待）。
        self._retractions: set[threading.Thread] = set()
        self._retractions_lock = threading.Lock()
        transport = httpx.HTTPTransport(retries=3)
        # 传了 transport 时 httpx 本来就不读环境代理；显式写明，不依赖这条实现细节（R782）
        self.session = httpx.Client(
            transport=transport,
            trust_env=False,
            headers={
                "Content-Type": "application/json",
                "User-Agent": "AI-Intervention-Agent",
            },
        )

    def close(self) -> None:
        """关闭 HTTP Session，释放连接池资源（幂等）。"""
        try:
            self.session.close()
        except Exception as e:
            logger.debug(
                "[R117] BarkNotificationProvider.close() httpx.Client.close() "
                f"raised (suppressed to keep shutdown chain intact): "
                f"{type(e).__name__}: {self._sanitize_error_text(str(e))}",
            )

    def _validated_payload(
        self, event: NotificationEvent
    ) -> tuple[str, dict[str, Any]] | None:
        """校验配置与事件文本，返回 ``(Bark 服务器地址, 请求体)``。

        不该发送时记一条日志并返回 ``None``（日志的级别和措辞按原因区分：配置不完整、
        地址格式无效、设备密钥为空、标题为空、消息为空）。
        """
        # 地址多半是从聊天、笔记里复制来的，末尾带一个空格或换行很常见：空格会变成
        # ``POST /push%20``（404），换行直接让 httpx 抛 InvalidURL；而协议头本来就不区分
        # 大小写（RFC 3986 §3.1），``HTTPS://`` 同样有效（R823）。
        bark_url = _stripped(self.config.bark_url)
        if not bark_url or not self.config.bark_device_key:
            logger.warning("Bark配置不完整，跳过发送")
            return None

        if not bark_url.lower().startswith(("http://", "https://")):
            logger.error(f"Bark URL 格式无效: {bark_url}")
            return None

        device_key_stripped = self.config.bark_device_key.strip()
        title_stripped = event.title.strip() if event.title else ""
        message_stripped = event.message.strip() if event.message else ""

        if not device_key_stripped:
            logger.error("Bark device_key 为空字符串")
            return None

        if not title_stripped:
            logger.warning(f"Bark通知标题为空，跳过发送: {event.id}")
            return None

        if not message_stripped:
            logger.warning(f"Bark通知消息为空，跳过发送: {event.id}")
            return None

        bark_data: dict[str, Any] = {
            "title": title_stripped,
            "body": message_stripped,
            "device_key": device_key_stripped,
        }

        bark_icon = _stripped(self.config.bark_icon)
        if bark_icon:
            bark_data["icon"] = bark_icon

        return bark_url, bark_data

    def _apply_click_action(
        self, bark_data: dict[str, Any], event: NotificationEvent
    ) -> None:
        """按 ``bark_action`` 往请求体里加点击行为：``url`` / ``copy`` / 直接给出的 http(s) 地址。"""
        bark_action = (self.config.bark_action or "").strip()
        if not bark_action or bark_action == "none":
            return

        if bark_action == "url":
            url_value = self._click_url(event)
            if url_value:
                bark_data["url"] = url_value
            else:
                logger.debug(
                    f"Bark 点击行为为 url，但未提供可用链接，已忽略: {event.id}"
                )
        elif bark_action == "copy":
            bark_data["copy"] = self._copy_text(event) or bark_data["body"]
        elif bark_action.lower().startswith(("http://", "https://")):
            if _bark_url_is_loopback(bark_action):
                logger.warning(
                    f"bark_action 是回环地址 {bark_action!r}，已抑制 url 字段；"
                    "请改用具体的 LAN/公网 URL 或 url/copy 枚举"
                )
            else:
                bark_data["url"] = bark_action
        else:
            logger.debug(f"未知 bark_action='{bark_action}'，已忽略: {event.id}")

    def _click_url(self, event: NotificationEvent) -> str | None:
        """点击跳转链接：事件自带的优先，没有可用的再按 ``bark_url_template`` 渲染。"""
        return self._click_url_from_event(event) or self._click_url_from_template(event)

    @staticmethod
    def _click_url_from_event(event: NotificationEvent) -> str | None:
        """事件元数据里第一个合法且不是回环地址的链接（``url`` / ``web_ui_url`` / ``action_url`` / ``link``）。"""
        if not event.metadata:
            return None
        for key in ("url", "web_ui_url", "action_url", "link"):
            value = event.metadata.get(key)
            if isinstance(value, str) and value.strip():
                candidate = value.strip()
                if not _is_acceptable_bark_click_url(candidate):
                    logger.warning(
                        f"event.metadata['{key}']={candidate!r} "
                        "不是合法跳转 URL，已忽略此候选"
                    )
                    continue
                if _bark_url_is_loopback(candidate):
                    logger.warning(
                        f"event.metadata['{key}']={candidate!r} 是回环地址，"
                        "手机端 Bark 无法跳转，已忽略此候选"
                    )
                    continue
                return candidate
        return None

    def _click_url_from_template(self, event: NotificationEvent) -> str | None:
        """用 ``bark_url_template`` 渲染点击链接；渲染不出合法、非回环的 URL 时返回 ``None``。"""
        template = getattr(self.config, "bark_url_template", "") or ""
        if not template:
            return None

        base_url = ""
        if event.metadata and isinstance(event.metadata.get("base_url"), str):
            base_url = event.metadata.get("base_url", "")
        task_id = _coerce_bark_format_value((event.metadata or {}).get("task_id", ""))
        params: dict[str, Any] = {
            # ``{task_id}`` 是 URL 的一个分量，先做百分号编码：
            # ``#`` / ``&`` / 空格否则会让点击链接指向别处或失效。
            "task_id": quote(task_id, safe=""),
            "event_id": event.id or "",
            "base_url": (base_url or "").rstrip("/"),
        }
        rendered = render_bark_url_template(template, params)

        if _is_acceptable_bark_click_url(rendered):
            if _bark_url_is_loopback(rendered):
                logger.warning(
                    f"bark_url_template 渲染结果命中回环地址 {rendered!r}，"
                    "已抑制 url 字段；建议将 network_security.bind_interface "
                    "改为 0.0.0.0，或在设置面板配置 external_base_url "
                    "为 LAN/公网 URL"
                )
                return None
            return rendered

        if rendered:
            hint = ""
            if "{base_url}" in template and not base_url:
                hint = (
                    "；base_url 为空（监听地址 network_security.bind_interface "
                    "是回环地址且没有配置 external_base_url），"
                    "请在设置面板配置 web_ui.external_base_url 或启用 mDNS"
                )
            logger.warning(
                f"bark_url_template 渲染结果不是合法 URL，已忽略: {rendered!r}{hint}"
            )
        return None

    @staticmethod
    def _copy_text(event: NotificationEvent) -> str | None:
        """事件元数据里指定的要复制的文本（``copy`` / ``copy_text`` / ``copyContent``），没有则 ``None``。"""
        if event.metadata:
            for key in ("copy", "copy_text", "copyContent"):
                value = event.metadata.get(key)
                if isinstance(value, str) and value.strip():
                    return value.strip()
        return None

    def _apply_metadata_fields(
        self, bark_data: dict[str, Any], event: NotificationEvent
    ) -> None:
        """把元数据里允许透传的标量字段（``group`` / ``level`` / ``sound`` ……）并入请求体。"""
        if not event.metadata:
            return
        for key, value in event.metadata.items():
            if key in self._RESERVED_KEYS:
                continue
            if key not in self._ALLOWED_METADATA_KEYS:
                continue
            if isinstance(value, (str, int, float, bool, type(None))):
                bark_data[key] = value

    def _timeout_seconds(self) -> int:
        """请求超时秒数：取 ``bark_timeout``，至少 1；读不出整数时用 10。"""
        try:
            return max(int(getattr(self.config, "bark_timeout", 10)), 1)
        except (TypeError, ValueError):
            return 10

    def _handle_response(self, event: NotificationEvent, response: Any) -> bool:
        """按状态码判定成功与否；失败时脱敏记日志，调试 / 测试事件还把详情留在 ``event.metadata``。"""
        if 200 <= response.status_code < 300:
            logger.info(
                f"Bark通知发送成功: {event.id} (状态码: {response.status_code})"
            )
            return True

        try:
            error_detail = response.json()
        except Exception:
            error_detail = response.text
        sanitized_detail = self._sanitize_error_text(str(error_detail))

        try:
            is_debug = bool(getattr(self.config, "debug", False))
            is_test_event = bool(
                isinstance(event.metadata, dict) and event.metadata.get("test")
            )
            if is_debug or is_test_event:
                event.metadata["bark_error"] = {
                    "status_code": response.status_code,
                    "detail": sanitized_detail[:800],
                }
        except Exception:
            pass

        logger.error(
            f"Bark通知发送失败: {response.status_code} - {sanitized_detail[:800]}"
        )
        return False

    def _retractable_task(self, event: NotificationEvent) -> str | None:
        """这条推送要在任务结束时撤回的话，返回任务号（R1096）。

        要同时满足：``bark_retract`` 开着、事件带着字符串任务号、不是设置页的测试推送
        （测试推送不属于任何任务，没有"结束"可言）。
        """
        if not bark_options.as_flag(getattr(self.config, "bark_retract", False)):
            return None
        metadata = event.metadata
        if not isinstance(metadata, dict) or metadata.get("test"):
            return None
        task_id = metadata.get("task_id")
        return task_id if isinstance(task_id, str) and task_id else None

    def _request(self, url: str, data: dict[str, Any]) -> Any:
        """把请求体 POST 给 Bark 服务器，返回响应；网络错误由调用者处理。"""
        return self.session.post(url, json=data, timeout=self._timeout_seconds())

    @staticmethod
    def _status_may_have_reached(status_code: int) -> bool:
        """服务器答了这个状态码之后，推送有没有可能已经到了手机上。

        2xx 是收下了。5xx 不确定：Bark 服务器自己在 APNs 出错时答 500（没送到），但前面
        常有反向代理，网关超时（502 / 504 / 524）时上游多半已经把推送发出去了。
        1xx / 3xx / 4xx 是服务器（或代理）明确没有处理这条请求。
        宁可多发一条没有用的删除，也不让一条推送永远留在手机上。
        """
        return 200 <= status_code < 300 or status_code >= 500

    @staticmethod
    def _error_may_have_reached(error: Exception) -> bool:
        """发送抛了异常之后，推送有没有可能已经到了 Bark 服务器。

        连接都没建起来（连不上、连接超时、连接池排不上队、地址不合法）的推送不可能到；
        其余的（读超时、连接在答复途中断开……）服务器可能已经收下了，撤回时要补一条删除。
        """
        never_sent = (
            httpx.ConnectError,
            httpx.ConnectTimeout,
            httpx.PoolTimeout,
            httpx.UnsupportedProtocol,
            httpx.InvalidURL,
        )
        return not isinstance(error, never_sent)

    def _post_for_task(
        self, task_id: str, url: str, data: dict[str, Any], event: NotificationEvent
    ) -> bool:
        """发一条属于任务的推送，并在账本里留下记录（R1096）。

        任务在这条推送开始发送之前就结束了（重试计时器、排在线程池里没来得及跑的事件）：
        不发，算作已处理。发送途中任务结束了：推送返回之后，由这里补发删除——先推后删，
        在同一个线程里依次发出，服务器不会先收到删除。
        """
        target = bark_retract.Target(url, data["device_key"])
        if not self._ledger.begin(task_id, target):
            logger.info(f"任务 {task_id} 已经结束，不再发送它的 Bark 推送: {event.id}")
            return True
        reached = False
        try:
            response = self._request(url, data)
            reached = self._status_may_have_reached(response.status_code)
            return self._handle_response(event, response)
        except Exception as error:
            reached = reached or self._error_may_have_reached(error)
            raise
        finally:
            for owed in self._ledger.finish(task_id, target, reached=reached):
                self._delete_push(owed, bark_retract.push_id(task_id))

    def _delete_push(
        self,
        target: bark_retract.Target,
        push_id: str,
        timeout: float | None = None,
    ) -> bool:
        """向 ``target`` 发一条静默的删除推送，返回服务器是否接受。从不抛异常（R1096）。

        请求体只有设备密钥、推送的 ``id`` 和 ``delete = "1"``：Bark 服务器把它当作后台推送，
        手机上用这个 ``id`` 发出的通知从通知中心和应用历史里删掉。``timeout`` 给了的话，
        每个请求等的时间不超过它也不超过 ``bark_timeout``。
        """
        seconds: float = self._timeout_seconds()
        if timeout is not None:
            seconds = min(seconds, max(float(timeout), 0.1))
        try:
            response = self.session.post(
                target.url,
                json={"device_key": target.device_key, "id": push_id, "delete": "1"},
                timeout=seconds,
            )
        except Exception as error:
            logger.warning(
                f"撤回 Bark 推送失败: {type(error).__name__}: "
                f"{self._sanitize_error_text(str(error))}"
            )
            return False
        if 200 <= response.status_code < 300:
            logger.info(f"已撤回 Bark 推送: {push_id}")
            return True
        logger.warning(f"Bark 服务器拒绝了撤回: HTTP {response.status_code}")
        return False

    def retract(self, task_id: str, timeout: float | None = None) -> bool:
        """任务结束了：把它的推送从手机上撤下来，返回是否有一条删除被服务器接受（R1096）。

        推送还在发送时只是记下"要撤回"，删除由发送它的线程补发（见 ``_post_for_task``）；
        没发过推送的任务只是被记为已结束。同一个任务调用多次是安全的。
        """
        owed = self._ledger.retract(task_id)
        push_id = bark_retract.push_id(task_id)
        # 每个去处都要发，不能一个成功就停（所以不用 any 加生成器）。
        accepted = [self._delete_push(target, push_id, timeout) for target in owed]
        return any(accepted)

    def retract_in_background(self, task_id: str) -> None:
        """在一个自己的线程里撤回，立刻返回（R1096）。

        调用方（MCP 的事件循环）不会被 Bark 服务器拖住。线程是守护线程，而且不放进通知线程池：
        线程池的 worker 不是守护线程，解释器退出时会一直等到它们的请求返回，Bark 服务器不答复时
        进程退出就要多等 ``bark_timeout`` 秒（实测：IDE 关窗口，退出慢了整整一个超时）。
        退出路径用 ``wait_for_retractions`` 限时地等。线程起不来时抛 ``RuntimeError``。
        """
        worker = threading.Thread(
            target=self._retract_thread,
            args=(task_id,),
            name="BarkRetract",
            daemon=True,
        )
        # 登记和启动在同一把锁里：线程收尾时要拿这把锁摘掉自己，不会赶在登记之前；
        # 等待的人也只会看到已经启动的线程（没启动的线程不能 join）。
        with self._retractions_lock:
            worker.start()
            self._retractions.add(worker)

    def _retract_thread(self, task_id: str) -> None:
        """``retract_in_background`` 的线程体：没有人等这个结果，所以异常只记日志。"""
        try:
            self.retract(task_id)
        except Exception as error:
            logger.warning(f"撤回任务 {task_id} 的 Bark 推送出错（已忽略）: {error}")
        finally:
            with self._retractions_lock:
                self._retractions.discard(threading.current_thread())

    def wait_for_retractions(self, timeout: float) -> bool:
        """等后台撤回做完，最多 ``timeout`` 秒；返回等的那些线程是否都做完了（R1096）。

        期间新启动的撤回线程也等。时间到了还在跑的线程只被等这一次：它们是守护线程，留给自己
        去做，之后的调用不再等它们（退出路径会先后进来好几次，每次都等满，预算就被乘上了几倍）。
        """
        deadline = time.monotonic() + float(timeout)
        while True:
            with self._retractions_lock:
                running = tuple(self._retractions)
            if not running:
                return True
            for worker in running:
                left = deadline - time.monotonic()
                if left <= 0:
                    with self._retractions_lock:
                        self._retractions.clear()
                    return False
                worker.join(left)

    def send(self, event: NotificationEvent) -> bool:
        """HTTP POST 发送通知到 Bark，返回成功与否"""
        try:
            if not self.config.bark_enabled:
                logger.debug("Bark通知已禁用")
                return False

            checked = self._validated_payload(event)
            if checked is None:
                return False
            bark_url, bark_data = checked

            self._apply_click_action(bark_data, event)
            # 顺序有意义（R1095）：设置先进请求体，事件元数据（group / level / sound /
            # isArchive）可以逐条覆盖它；volume 和 markdown 要看覆盖之后的 level 和剩余字节。
            bark_data.update(bark_options.payload_options(self.config))
            self._apply_metadata_fields(bark_data, event)
            # R1096：id 要在 finish_payload 之前进请求体，它占的字节也算进预算。
            task_id = self._retractable_task(event)
            if task_id is not None:
                bark_data["id"] = bark_retract.push_id(task_id)
            bark_options.finish_payload(bark_data, self.config, event.metadata)

            if task_id is None:
                return self._handle_response(event, self._request(bark_url, bark_data))
            return self._post_for_task(task_id, bark_url, bark_data, event)

        except httpx.TimeoutException:
            logger.error(f"Bark通知发送超时: {event.id}", exc_info=True)
            return False
        except httpx.HTTPError as e:
            logger.error(f"Bark通知发送网络错误: {e}", exc_info=True)
            return False
        except Exception as e:
            logger.error(f"Bark通知发送失败: {e}", exc_info=True)
            return False


class SystemNotificationProvider(BaseNotificationProvider):
    """系统通知 - 通过 plyer 发送桌面通知；macOS 另需 pyobjus（不随包安装）。"""

    def __init__(self, config):
        """检查 plyer 库是否可用"""
        super().__init__(config)
        self.notification_type = NotificationType.SYSTEM
        self._notify: Callable[..., Any] | None = None
        self._check_system_support()

    def _check_system_support(self):
        """尝试导入 plyer 设置 supported 状态"""
        try:
            if sys.platform == "darwin" and find_spec("pyobjus") is None:
                self._notify = None
                self.supported = False
                logger.debug("系统通知不支持（macOS 缺少可选依赖 pyobjus）")
                return

            from plyer import notification as plyer_notification

            self._notify = plyer_notification.notify
            self.supported = True
            logger.debug("系统通知支持已启用")
        except ImportError:
            self._notify = None
            self.supported = False
            logger.debug("系统通知不支持（缺少plyer库）")

    _DISPLAY_DURATION_SECONDS = 10

    def send(self, event: NotificationEvent) -> bool:
        """调用 plyer 发送系统通知"""
        try:
            if not self.supported:
                logger.debug("系统通知不支持，跳过发送")
                return False
            if self._notify is None:
                logger.debug("系统通知未初始化 notify 句柄，跳过发送")
                return False

            self._notify(
                title=event.title,
                message=event.message,
                app_name="AI Intervention Agent",
                timeout=self._DISPLAY_DURATION_SECONDS,
            )

            logger.debug(f"系统通知发送成功: {event.id}")
            return True

        except Exception as e:
            logger.error(f"系统通知发送失败: {e}", exc_info=True)
            return False


def create_notification_providers(
    config,
) -> dict[NotificationType, BaseNotificationProvider]:
    """工厂函数 - 根据配置启用状态创建提供者实例"""
    providers: dict[NotificationType, BaseNotificationProvider] = {}

    if config.web_enabled:
        providers[NotificationType.WEB] = WebNotificationProvider(config)
        logger.debug("Web通知提供者已创建")

    if config.sound_enabled:
        providers[NotificationType.SOUND] = SoundNotificationProvider(config)
        logger.debug("声音通知提供者已创建")

    if config.bark_enabled:
        providers[NotificationType.BARK] = BarkNotificationProvider(config)
        logger.debug("Bark通知提供者已创建")

    try:
        system_provider = SystemNotificationProvider(config)
        if system_provider.supported:
            providers[NotificationType.SYSTEM] = system_provider
            logger.debug("系统通知提供者已创建")
        elif config.system_enabled:
            logger.warning(
                "system_enabled=true，但当前环境无法发送系统通知"
                "（需要 plyer；macOS 还需要 pyobjus），该渠道会被跳过；"
                "安装缺少的依赖或将 system_enabled 设为 false 可消除此提示"
            )
    except Exception as e:
        logger.debug(f"系统通知提供者创建失败: {e}", exc_info=True)

    logger.info(f"已创建 {len(providers)} 个通知提供者")
    return providers


def initialize_notification_system(config):
    """创建提供者并注册到全局 notification_manager"""
    from ai_intervention_agent.notification_manager import notification_manager

    providers = create_notification_providers(config)

    for notification_type, provider in providers.items():
        notification_manager.register_provider(notification_type, provider)

    logger.info("通知系统初始化完成")
    return notification_manager
