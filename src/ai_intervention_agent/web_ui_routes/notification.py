"""通知路由 Mixin — Bark 测试、新任务通知、通知配置读写、反馈提示语。

启动期解耦（R20.10）
~~~~~~~~~~~~~~~~~~~~
本模块顶层只通过 ``importlib.util.find_spec`` 探测 ``notification_manager`` /
``notification_providers`` 是否可发现，而不真正 ``import`` 它们；后者会强制
拉入 ``httpx`` (~22ms) 和 ``notification_manager`` 自己的全部依赖（~43ms），
共计 ~65ms 的纯启动开销。

实测：Web UI 子进程 5 条核心 API 路径（``/api/tasks``、``/api/config``、
``/api/events``、``/api/submit``、``/api/health``）从不接触通知系统；
通知模块仅在 4 条用户主动触发的路由中使用：

* ``/api/test-bark``           - 用户在设置页点击「测试 Bark 推送」时
* ``/api/notify-new-tasks``    - 兼容旧前端调用（注释明确说明前端已不再调用）
* ``/api/update-notification-config`` - 用户保存通知配置时
* ``/api/get-notification-config`` 等只读端点 - 仅读 config_manager，不依赖通知模块

实施模式：**first-touch hoist**
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
1. 模块顶层声明 5 个 ``None`` 占位 (``notification_manager`` / ``NotificationEvent``
   / ``NotificationTrigger`` / ``NotificationType`` / ``BarkNotificationProvider``)，
   这样 ``mock.patch("web_ui_routes.notification.X", mock)`` 能找到 attribute，
   不会因 ``AttributeError`` 失败。
2. ``_ensure_notification_loaded()`` / ``_ensure_bark_provider_loaded()`` 在路由
   函数体内第一次被调用时把真模块从 source 拉进来并写回 module global；后续
   调用通过 ``if X is None`` 短路、零开销。
3. 路由代码使用 module-global 名字（闭包查找模块全局），所以 mock.patch 替换
   的占位生效——``_ensure_*_loaded`` 在 mock 已就位时不会"覆盖" mock（因为 mock
   不是 None，short-circuit 跳过 lazy import）。

``NOTIFICATION_AVAILABLE`` 的语义保持不变：``True`` 表示模块可发现，graceful
degradation 仍按原契约工作。``find_spec`` 比 ``try: import`` 节省 100% 模块
执行成本（仅检查 ``sys.path`` 和 finder 链，不执行模块顶层语句）。

实测：``import web_ui`` 中位数 192 ms → 156 ms（**-36 ms / -19%**）；
累计相对 R19 baseline 425 ms 累计 156 ms（**-269 ms / -63% cold-start**）。
"""

from __future__ import annotations

import time
from collections.abc import Callable
from importlib.util import find_spec
from typing import TYPE_CHECKING, Any

from flask import jsonify
from flask.typing import ResponseReturnValue

from ai_intervention_agent import bark_options, prompt_switching
from ai_intervention_agent.config_utils import clamp_value
from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.i18n import msg
from ai_intervention_agent.web_ui_routes._config_persistence import persistence_note
from ai_intervention_agent.web_ui_routes._request_body import (
    fields_that_are_not_text,
    invalid_value_response,
    optional_json_object,
    require_json_object,
)

NOTIFICATION_AVAILABLE = (
    find_spec("ai_intervention_agent.notification_manager") is not None
    and find_spec("ai_intervention_agent.notification_providers") is not None
)


notification_manager: Any = None
NotificationEvent: Any = None
NotificationTrigger: Any = None
NotificationType: Any = None
BarkNotificationProvider: Any = None
_FEEDBACK_PROMPT_ROUTE_DEPS: tuple[Any, int, int] | None = None


def get_config() -> Any:
    """Lazy proxy kept patchable for notification routes."""
    from ai_intervention_agent.config_manager import get_config as _get_config

    return _get_config()


def _get_feedback_prompt_route_deps() -> tuple[Any, int, int]:
    """First-touch cache for hot GET feedback prompt dependencies."""
    global _FEEDBACK_PROMPT_ROUTE_DEPS

    if _FEEDBACK_PROMPT_ROUTE_DEPS is None:
        from ai_intervention_agent.config_utils import truncate_string
        from ai_intervention_agent.server_config import (
            AUTO_RESUBMIT_TIMEOUT_DEFAULT,
            PROMPT_MAX_LENGTH,
        )

        _FEEDBACK_PROMPT_ROUTE_DEPS = (
            truncate_string,
            AUTO_RESUBMIT_TIMEOUT_DEFAULT,
            PROMPT_MAX_LENGTH,
        )

    return _FEEDBACK_PROMPT_ROUTE_DEPS


def _ensure_notification_loaded() -> None:
    """First-touch hoist：把 notification_manager 模块拉进本模块 global namespace。

    幂等：``if notification_manager is None`` 短路；mock.patch 注入的 mock
    会让短路成立，从而保留 mock 不被覆盖。

    **R324 修复 (cycle-34 #D)**: 早期版本只检查 ``notification_manager`` 是否
    None, 但 ``@patch("...NotificationEvent")`` 这类**单一 attribute** mock
    场景下, 如果 ``notification_manager`` 仍是 None (lazy load 还没被任何路由
    触发), short-circuit 失败 → 进入 import 分支 → **覆盖**已被 mock 的
    ``NotificationEvent`` 为真实 class, 导致测试看到的是真 ``NotificationEvent``
    instance, 而不是 ``mock_event_cls.return_value``。

    修复策略: **per-attribute lazy load**, 每个 attribute 独立检查 / 独立覆盖,
    保证已 mock 的 attribute 不被 lazy import 覆盖。原 R20.10 性能 (~43 ms
    cold-start saving) 不受影响, 因为所有 attribute 共享同一次 import 调用,
    只是赋值前各自 ``is None`` 短路。
    """
    global \
        notification_manager, \
        NotificationEvent, \
        NotificationTrigger, \
        NotificationType

    if (
        notification_manager is not None
        and NotificationEvent is not None
        and NotificationTrigger is not None
        and NotificationType is not None
    ):
        return

    from ai_intervention_agent.notification_manager import (  # noqa: I001
        NotificationEvent as _NE,
        NotificationTrigger as _NT,
        NotificationType as _NTy,
        notification_manager as _nm,
    )

    if notification_manager is None:
        notification_manager = _nm
    if NotificationEvent is None:
        NotificationEvent = _NE
    if NotificationTrigger is None:
        NotificationTrigger = _NT
    if NotificationType is None:
        NotificationType = _NTy


def _ensure_bark_provider_loaded() -> None:
    """First-touch hoist：把 BarkNotificationProvider 拉进本模块 global namespace。"""
    global BarkNotificationProvider
    if BarkNotificationProvider is None:
        from ai_intervention_agent.notification_providers import (
            BarkNotificationProvider as _BNP,
        )

        BarkNotificationProvider = _BNP


if TYPE_CHECKING:
    from flask import Flask

logger = EnhancedLogger(__name__)


def _float_even_when_too_big(value: Any) -> float:
    """``float(value)``, with an integer too large for a float read as the infinity it is.

    ``float(10**400)`` raises ``OverflowError`` while ``1e999`` parses to ``inf``; the
    two spellings of the same number must clamp the same way.
    """
    try:
        return float(value)
    except OverflowError:
        return float("inf") if value > 0 else float("-inf")


class NotificationRoutesMixin:
    """提供 5 个通知相关 API 路由，由 WebFeedbackUI 通过 MRO 继承。"""

    if TYPE_CHECKING:
        app: Flask
        limiter: Any

    def _setup_notification_routes(self) -> None:
        @self.app.route("/api/test-bark", methods=["POST"])
        def test_bark_notification() -> ResponseReturnValue:
            """测试 Bark 推送通知
            ---
            tags:
              - Notification
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                required: true
                schema:
                  type: object
                  required:
                    - bark_device_key
                  properties:
                    bark_url:
                      type: string
                      default: "https://api.day.app/push"
                      description: |
                        Bark 服务器 endpoint。没给这个键时用 day.app 官方实例；给了空字符串
                        就是没有地址，发不出去（500）。设置页和 VS Code 面板在输入框为空时
                        替你发默认地址。自部署 Bark Server 时填自己的 URL。
                    bark_device_key:
                      type: string
                      description: Bark 设备密钥
                    bark_icon:
                      type: string
                      description: |
                        通知图标 URL (可选), 支持 https 图片地址; 留空使用
                        Bark App 内置图标。
                    bark_action:
                      type: string
                      default: "none"
                      description: |
                        点击通知后的行为：none（默认，不加任何点击行为）、url（打开
                        bark_url_template 渲染出的地址）、copy（复制通知正文）、或一个以
                        http:// 或 https:// 开头的完整地址（点击后打开它；回环地址会被忽略）。
                        其他值同样被忽略。
                    bark_url_template:
                      type: string
                      default: "{base_url}/?task_id={task_id}"
                      description: |
                        bark_action 为 url 时点击跳转的地址模板，支持 {task_id}、{event_id}、
                        {base_url}。测试通知的链接会再加上 aiia_test=1，点开它不会碰真实任务。
                    bark_level:
                      type: string
                      enum: [default, active, timeSensitive, passive, critical]
                      default: default
                      description: 中断级别，含义同 POST /api/update-notification-config 的 barkLevel。
                    bark_volume:
                      type: integer
                      minimum: 0
                      maximum: 10
                      default: 5
                      description: 重要警告的音量，只在 bark_level 为 critical 时发送。
                    bark_sound:
                      type: string
                      default: ""
                      description: 铃声名，如 minuet；空串不发送。
                    bark_call:
                      type: boolean
                      default: false
                      description: 连续响铃 30 秒。
                    bark_group:
                      type: string
                      default: ""
                      description: 通知分组名，最多 100 个字符；空串不发送。
                    bark_is_archive:
                      type: string
                      enum: [default, always, never]
                      default: default
                      description: 是否存进 Bark 历史；default 不发送。
                    bark_ttl:
                      type: integer
                      minimum: 0
                      maximum: 31536000
                      default: 0
                      description: 已存档的推送在 Bark 历史里保留的秒数；0 不发送。
                    bark_subtitle:
                      type: string
                      default: ""
                      description: 副标题，最多 100 个字符；空串不发送。
                    bark_image:
                      type: string
                      default: ""
                      description: 通知图片的 http(s) 地址；空串不发送。
                    bark_markdown:
                      type: boolean
                      default: false
                      description: 同时发送 Markdown，让页面上测到的就是真实推送的样子。
                    bark_retract:
                      type: boolean
                      default: false
                      description: 接受但不使用：测试推送不属于任何任务，所以不会被撤回。
            responses:
              200:
                description: 测试通知发送成功
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    message:
                      type: string
              400:
                description: 请求体不是 JSON 对象，设备密钥为空，或某个字段不是字符串
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    error:
                      type: string
                      enum: [invalid_json, invalid_body, invalid_value]
                      description: 仅请求体不合法时出现：invalid_json=无法解析（含嵌套超过 32 层）/缺 JSON Content-Type，invalid_body=不是 JSON 对象，invalid_value=bark_url / bark_device_key / bark_icon / bark_action 不是字符串，或某个 Bark 可选参数（bark_level、bark_volume、bark_ttl ……）的值读不出来
                    fields:
                      type: array
                      items:
                        type: string
                      description: 仅 invalid_value 时出现：值不能用的字段名（snake_case）
                    message:
                      type: string
                      description: 请求体不合法、设备密钥为空或字段类型不对的人类可读说明
              500:
                description: 发送失败或通知系统不可用
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    message:
                      type: string
                      description: 后端异常或通知系统不可用的人类可读说明
            """
            data = require_json_object()
            try:
                bark_url = data.get("bark_url", "https://api.day.app/push")
                bark_device_key = data.get("bark_device_key", "")
                bark_icon = data.get("bark_icon", "")
                bark_action = data.get("bark_action", "none")
                bark_url_template = str(
                    data.get("bark_url_template", "{base_url}/?task_id={task_id}") or ""
                ).strip()

                # R797: the provider calls ``.strip()`` / ``.startswith()`` on these;
                # a number or list reached it, raised ``AttributeError`` and came back
                # as ``500 "send failed"`` although nothing had been sent.
                not_text = fields_that_are_not_text(
                    bark_url=bark_url,
                    bark_device_key=bark_device_key,
                    bark_icon=bark_icon,
                    bark_action=bark_action,
                )
                # R1095: the options a push can carry (level, sound, group, ...). A value
                # that cannot be read as the option is a 400 like the four above, not a
                # test that quietly leaves it out and reports success.
                not_text += bark_options.unusable_option_fields(
                    {key: data.get(key) for key in bark_options.BARK_OPTION_DEFAULTS}
                )
                if not_text:
                    logger.warning(f"Bark 测试请求被拒绝，字段不是字符串: {not_text}")
                    return invalid_value_response(not_text)

                # R823: a key that is only blanks is an empty key (400 "enter the key"),
                # not a send that fails for a reason the page cannot name. ``null`` passed
                # the check above (it counts as absent). The provider trims the address
                # and the icon itself.
                bark_device_key = (bark_device_key or "").strip()

                if not bark_device_key:
                    return jsonify(
                        {"status": "error", "message": msg("notify.deviceKeyEmpty")}
                    ), 400

                try:
                    if not NOTIFICATION_AVAILABLE:
                        raise ImportError(msg("notify.systemUnavailable"))

                    _ensure_notification_loaded()
                    _ensure_bark_provider_loaded()

                    # R63a: 给 test-bark 渲染出来的点击 URL 强制加 ``aiia_test=1``

                    # tests/test_test_bark_aiia_test_sentinel_r63a.py。
                    test_url_template = bark_url_template
                    if test_url_template and "aiia_test=" not in test_url_template:
                        sep = "&" if "?" in test_url_template else "?"
                        test_url_template = f"{test_url_template}{sep}aiia_test=1"

                    class TempConfig:
                        def __init__(self) -> None:
                            self.bark_enabled = True
                            self.bark_url = bark_url
                            self.bark_device_key = bark_device_key
                            self.bark_icon = bark_icon
                            self.bark_action = bark_action
                            self.bark_url_template = test_url_template
                            # The page tests what is typed in its boxes, saved or not.
                            for (
                                key,
                                normalize,
                            ) in bark_options.BARK_OPTION_NORMALIZERS.items():
                                setattr(
                                    self,
                                    key,
                                    normalize(
                                        data.get(
                                            key, bark_options.BARK_OPTION_DEFAULTS[key]
                                        )
                                    ),
                                )

                    temp_config = TempConfig()

                    test_metadata: dict[str, Any] = {
                        "test": True,
                        "task_id": "test-task-id",
                    }
                    base_url_for_test = ""
                    try:
                        import ai_intervention_agent.server_config as _sc

                        base_url_for_test = _sc.resolve_external_base_url()
                    except Exception:
                        base_url_for_test = ""
                    if base_url_for_test:
                        test_metadata["base_url"] = base_url_for_test

                    test_event = NotificationEvent(
                        id=f"test_bark_{int(time.time())}",
                        title=msg("notify.barkTestTitle"),
                        message=msg("notify.barkTestBody"),
                        trigger=NotificationTrigger.IMMEDIATE,
                        types=[NotificationType.BARK],
                        metadata=test_metadata,
                    )

                    # R909: the provider owns an HTTP client and lives for this one press of
                    # the button, so it is closed here. Left to the garbage collector, the
                    # connection to the Bark server stayed open until the cyclic collector ran
                    # (an httpx response is part of a reference cycle that keeps the pool, and
                    # the idle connection in it, alive after the client is gone). ``close()``
                    # does not raise, so it cannot hide how the push ended.
                    bark_provider = BarkNotificationProvider(temp_config)
                    try:
                        success = bark_provider.send(test_event)
                    finally:
                        bark_provider.close()

                    if success:
                        return jsonify(
                            {
                                "status": "success",
                                "message": msg("notify.testSuccess"),
                            }
                        )
                    else:
                        bark_error = None
                        try:
                            if isinstance(test_event.metadata, dict):
                                bark_error = test_event.metadata.get("bark_error")
                        except Exception:
                            bark_error = None

                        if isinstance(bark_error, dict) and bark_error.get("detail"):
                            detail = str(bark_error.get("detail"))[:300]
                            status_code = bark_error.get("status_code")
                            status_hint = (
                                f"(HTTP {status_code}) " if status_code else ""
                            )
                            return jsonify(
                                {
                                    "status": "error",
                                    "message": msg(
                                        "notify.sendFailedDetail",
                                        detail=f"{status_hint}{detail}",
                                    ),
                                }
                            ), 500
                        return jsonify(
                            {
                                "status": "error",
                                "message": msg("notify.sendFailedConfig"),
                            }
                        ), 500

                except ImportError as e:
                    logger.error(f"导入通知系统失败: {e}", exc_info=True)
                    return jsonify(
                        {"status": "error", "message": msg("notify.systemUnavailable")}
                    ), 500

            except Exception as e:
                logger.error(f"Bark 测试通知失败: {e}", exc_info=True)
                return jsonify(
                    {"status": "error", "message": msg("notify.testFailed")}
                ), 500

        @self.app.route("/api/notify-new-tasks", methods=["POST"])
        def notify_new_tasks() -> ResponseReturnValue:
            """触发新任务 Bark 推送通知（兼容保留，内部不再主动调用）

            注意：从"后端统一推送"方案起，Bark 新任务通知由 MCP 主进程在
            `server_feedback.interactive_feedback` / `launch_feedback_ui`
            中直接通过 `notification_manager.send_notification(types=[...BARK])` 发送，
            Web UI 前端已不再调用该端点。此端点仅为外部第三方客户端兼容保留，
            重复调用会触发重复 Bark 推送，请调用方自行做去重。
            ---
            tags:
              - Notification
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                schema:
                  type: object
                  properties:
                    count:
                      type: integer
                      description: |
                        新任务数量。没给、不是数字或不大于 0 时取 taskIds 的个数；
                        还是 0 就不推送（200，status 为 skipped）。
                    taskIds:
                      type: array
                      items:
                        type: string
                      description: |
                        新任务 ID 列表。只取前 50 个，每个最多 200 个字符，空项跳过；
                        推送正文在只有 1 个新任务时带上它的 ID。
                    task_ids:
                      type: array
                      items:
                        type: string
                      description: taskIds 的另一种写法，规则相同；两个键都给时只看 taskIds。
            responses:
              200:
                description: 通知已触发或已跳过（优雅降级）
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [success, skipped]
                    event_id:
                      type: string
                    message:
                      type: string
              400:
                description: 请求体不是 JSON 对象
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
                      description: invalid_json=无法解析（含嵌套超过 32 层）/缺 JSON Content-Type，invalid_body=不是 JSON 对象
                    message:
                      type: string
                      description: 请求体不合法的人类可读说明
              500:
                description: 触发失败
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    message:
                      type: string
                      description: 触发失败的人类可读说明
            """
            data = require_json_object()
            try:
                if "taskIds" in data:
                    raw_task_ids = data["taskIds"]
                else:
                    raw_task_ids = data.get("task_ids")
                task_ids: list[str] = []
                if isinstance(raw_task_ids, list):
                    for item in raw_task_ids[:50]:
                        if item is None:
                            continue
                        s = str(item)
                        if not s:
                            continue
                        task_ids.append(s[:200])

                raw_count = data.get("count")
                count = 0
                if isinstance(raw_count, (int, float)):
                    try:
                        count = int(raw_count)
                    except Exception:
                        count = 0
                if count <= 0:
                    count = len(task_ids)

                if count <= 0:
                    return jsonify(
                        {"status": "skipped", "message": msg("notify.countZero")}
                    )

                if not NOTIFICATION_AVAILABLE:
                    return jsonify(
                        {"status": "skipped", "message": msg("notify.systemDegraded")}
                    )

                _ensure_notification_loaded()

                try:
                    notification_manager.refresh_config_from_file()
                except Exception as e:
                    import logging

                    logging.getLogger(__name__).debug(
                        "[R119] /api/notify-new-tasks refresh_config_from_file "
                        f"失败 (将继续用 in-memory config): {type(e).__name__}: {e}"
                    )

                cfg = getattr(notification_manager, "config", None)
                if not cfg or not getattr(cfg, "enabled", True):
                    return jsonify(
                        {"status": "skipped", "message": msg("notify.globalOff")}
                    )

                if not getattr(cfg, "bark_enabled", False):
                    return jsonify(
                        {"status": "skipped", "message": msg("notify.barkDisabled")}
                    )

                if not getattr(cfg, "bark_device_key", ""):
                    return jsonify(
                        {"status": "skipped", "message": msg("notify.barkKeyEmpty")}
                    )

                title = "AI Intervention Agent"
                message = (
                    f"新任务已添加: {task_ids[0]}"
                    if count == 1 and task_ids
                    else f"收到 {count} 个新任务"
                )

                event_id = notification_manager.send_notification(
                    title=title,
                    message=message,
                    trigger=NotificationTrigger.IMMEDIATE,
                    types=[NotificationType.BARK],
                    metadata={
                        "source": "web_ui",
                        "event": "new_tasks",
                        "count": count,
                        "task_ids": task_ids,
                    },
                    priority="normal",
                )

                if not event_id:
                    return jsonify(
                        {"status": "skipped", "message": msg("notify.notTriggered")}
                    )

                return jsonify({"status": "success", "event_id": event_id})
            except Exception as e:
                logger.error(f"触发新任务通知失败: {e}", exc_info=True)
                return jsonify(
                    {"status": "error", "message": msg("notify.triggerFailed")}
                ), 500

        @self.app.route("/api/update-notification-config", methods=["POST"])
        def update_notification_config() -> ResponseReturnValue:
            """更新通知配置

            请求体是 JSON 对象：里面有哪些键就改哪些键，其余不动。每个键有两种写法，页面用的
            camelCase（``webEnabled``）和配置文件里的 snake_case（``web_enabled``），含义相同；
            两种都给时用 camelCase 的那个。下面没列的键一概忽略，包括 ``debug``、
            ``system_enabled``、``retry_count``、``retry_delay``、``bark_timeout``：它们只能在配置文件里改。
            一个认得的键都没有时答 200，message 说明没有可更新的字段，什么也没改。
            ---
            tags:
              - Notification
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                schema:
                  type: object
                  properties:
                    enabled:
                      type: boolean
                      description: |
                        通知系统总开关; false 时所有 channel 一律静默 (即使
                        webEnabled/barkEnabled 等子开关 true 也不发)。
                    webEnabled:
                      type: boolean
                      description: |
                        浏览器 Web Notification 通道开关 (Notification API);
                        首次启用会触发浏览器权限请求。
                    webIcon:
                      type: string
                      default: "default"
                      description: Web 通知图标：default（内置图标）或自定义图标的 URL。
                    webTimeout:
                      type: integer
                      minimum: 1
                      maximum: 600000
                      default: 5000
                      description: |
                        Web 通知停留的毫秒数。超出范围的值按边界收下（0 存成 1，
                        999999999 存成 600000），不是数字的值保持原来的设置。
                    autoRequestPermission:
                      type: boolean
                      default: true
                      description: 打开页面时自动请求浏览器的通知权限。
                    soundEnabled:
                      type: boolean
                      description: |
                        声音提示开关; 与 webEnabled 独立, 仅 web channel 受
                        soundVolume 控制。
                    soundFile:
                      type: string
                      default: "default"
                      description: 页面用的提示音名称（如 default、deng）。
                    soundMute:
                      type: boolean
                      default: false
                      description: 静音；true 时不出声，音量设置保留。
                    soundVolume:
                      type: integer
                      minimum: 0
                      maximum: 100
                      description: |
                        提示音音量 0-100, 0 = 静音 (等价 soundEnabled=false);
                        前端按线性映射到 HTMLAudioElement.volume (0.0-1.0)。
                        超出范围的值按边界收下（150 存成 100），不是数字的值保持原来的设置。
                    mobileOptimized:
                      type: boolean
                      default: true
                      description: 移动端界面优化。
                    mobileVibrate:
                      type: boolean
                      default: true
                      description: 移动端通知时振动（浏览器要求先有用户手势）。
                    barkEnabled:
                      type: boolean
                      description: |
                        Bark iOS 推送通道开关; 启用后服务端会向 barkUrl + barkDeviceKey
                        POST 通知 payload。
                    barkUrl:
                      type: string
                      description: |
                        Bark 服务器 endpoint。接口收到什么就存什么：配置文件里的默认值是
                        空字符串，空着就不发送。设置页和 VS Code 面板在这一项为空时显示
                        https://api.day.app/push，并在保存时把它写进来；自部署 Bark Server
                        时填自己的 URL。要以 http:// 或 https:// 开头，否则发送时被跳过；
                        首尾空白会去掉。
                    barkDeviceKey:
                      type: string
                      description: |
                        Bark 设备密钥 (App 内可见); 与 barkUrl 组合发送 iOS
                        推送, 缺失则 channel 静默 fail 不阻塞主流程。
                    barkIcon:
                      type: string
                      description: |
                        通知图标 URL (可选), 支持 https 图片地址; 留空使用
                        Bark App 内置图标。
                    barkAction:
                      type: string
                      default: "none"
                      description: |
                        点击 Bark 通知后的行为：none（默认，不加任何点击行为）、url（打开
                        barkUrlTemplate 渲染出的地址）、copy（复制通知正文）、或一个以
                        http:// 或 https:// 开头的完整地址（点击后打开它；回环地址会被忽略）。
                        其他值同样被忽略。
                    barkUrlTemplate:
                      type: string
                      default: "{base_url}/?task_id={task_id}"
                      description: |
                        barkAction 为 url 且事件没有自己的链接时，点击跳转的地址模板，
                        支持 {task_id}、{event_id}、{base_url}。接口收到什么就存什么，空着
                        就不加链接；设置页和 VS Code 面板在这一项为空时保存默认模板。
                    barkLevel:
                      type: string
                      enum: [default, active, timeSensitive, passive, critical]
                      default: default
                      description: |
                        Bark 通知的中断级别。default 不发这个参数（由 Bark 决定，通常是 active）；
                        critical 在静音时也响铃，要在 Bark App 里允许重要警告，否则 Bark 按普通
                        通知显示。大小写不分，空白字符串当 default；认不出的值和不是字符串的值是
                        400（配置文件里写错则回到 default）。
                    barkVolume:
                      type: integer
                      minimum: 0
                      maximum: 10
                      default: 5
                      description: |
                        重要警告（barkLevel 为 critical）的音量，只在那时才发送，发送时是字符串
                        （Bark App 只读字符串）。超出范围的值按边界收下，不是数字的值是 400。
                    barkSound:
                      type: string
                      default: ""
                      description: |
                        Bark 铃声名，如 minuet。字母或数字开头，可含 . _ -，最长 64 个字符；
                        不合规的值是 400。空串不发送（用 Bark App 里选的铃声）。
                    barkCall:
                      type: boolean
                      default: false
                      description: 连续响铃 30 秒，而不是一次。
                    barkGroup:
                      type: string
                      default: ""
                      description: 通知分组名。单行，最多 100 个字符，换行和多余空白会折成一个空格；空串不发送。
                    barkIsArchive:
                      type: string
                      enum: [default, always, never]
                      default: default
                      description: |
                        是否把推送存进 Bark 历史。default 不发送（由 Bark App 里的设置决定，默认
                        存档）；always 发 "1"；never 发 "0"。也收布尔值和 1/0、true/false；
                        认不出的值是 400。
                    barkTtl:
                      type: integer
                      minimum: 0
                      maximum: 31536000
                      default: 0
                      description: |
                        已存档的推送在 Bark 历史里保留多少秒，过期后 Bark 把它连同通知中心里的那条
                        一起删掉。0 不发送（不过期）：Bark 把 0 或负数当作"不存档"，所以这里不会
                        发出 0。上限一年。不是数字的值是 400。
                    barkSubtitle:
                      type: string
                      default: ""
                      description: 副标题，显示在标题下面。单行，最多 100 个字符；空串不发送。
                    barkImage:
                      type: string
                      default: ""
                      description: |
                        通知图片的地址，要以 http:// 或 https:// 开头、不含空白、不超过 2048 个字符；
                        不合规的值是 400。Bark 下载图片最多等 10 秒。
                    barkMarkdown:
                      type: boolean
                      default: false
                      description: |
                        同时发送完整提示词的 Markdown（按 APNs 的 4096 字节上限截断）。Bark 会用
                        渲染后的文字替换通知正文里的 100 字摘要。
                    barkRetract:
                      type: boolean
                      default: false
                      description: |
                        任务结束（已回答、超时、被取消）时撤回它的 Bark 推送：一条静默推送同时删掉通知
                        和它在 Bark 历史里的记录。需要 Bark 1.5.2 及以上、bark-server 2.2.5 及以上，并在
                        手机上允许 Bark 的后台 App 刷新；更旧的服务器会把删除显示成一条空消息。
                    macosNativeEnabled:
                      type: boolean
                      description: |
                        macOS 原生通知通道 (osascript display notification 或
                        terminal-notifier); 仅 macOS 后端生效, 其他平台忽略。
            responses:
              200:
                description: 配置已更新
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    message:
                      type: string
                    persisted:
                      type: boolean
                      enum: [false]
                      description: |
                        仅在配置文件现在解析不了时出现（``ConfigManager.on_disk_config_invalid``），固定为 false：
                        改动已在本进程里生效，但没有写进文件，重启后会丢失（修好文件后要再保存一次）。
                        写盘失败（目录只读、磁盘已满）要到后台线程真正写盘时才知道，不在其中。正常时没有这个字段。
              400:
                description: 请求体不是 JSON 对象，或某个字段的值不能用（配置一概不改）
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    error:
                      type: string
                      enum: [invalid_json, invalid_body, invalid_value]
                      description: invalid_json=无法解析（含嵌套超过 32 层）/缺 JSON Content-Type，invalid_body=不是 JSON 对象，invalid_value=某个字段的值类型不对
                    fields:
                      type: array
                      items:
                        type: string
                      description: 仅 invalid_value 时出现：值不能用的字段名（snake_case）
                    message:
                      type: string
                      description: 请求不合法的人类可读说明
              500:
                description: 更新失败
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    message:
                      type: string
                      description: 写入 config 失败的人类可读说明
            """
            data = require_json_object()
            try:
                try:
                    if not NOTIFICATION_AVAILABLE:
                        raise ImportError(msg("notify.systemUnavailable"))

                    _ensure_notification_loaded()

                    config_mgr = get_config()
                    notification_config = config_mgr.get_section("notification")

                    def normalize_sound_volume(raw_value: Any) -> int:
                        try:
                            return int(
                                clamp_value(
                                    _float_even_when_too_big(raw_value),
                                    0,
                                    100,
                                    "sound_volume",
                                )
                            )
                        except (TypeError, ValueError):
                            return int(notification_config.get("sound_volume", 80))

                    def normalize_web_timeout(raw_value: Any) -> int:
                        try:
                            return int(
                                clamp_value(
                                    _float_even_when_too_big(raw_value),
                                    1,
                                    600000,
                                    "web_timeout",
                                )
                            )
                        except (TypeError, ValueError):
                            return int(notification_config.get("web_timeout", 5000))

                    def normalize_string(raw_value: Any) -> str:
                        return "" if raw_value is None else str(raw_value)

                    def normalize_pasted_string(raw_value: Any) -> str:
                        # R823: what is saved is what works - no blank at either end.
                        return normalize_string(raw_value).strip()

                    def first_present(*keys: str) -> tuple[bool, Any]:
                        for key in keys:
                            if key in data:
                                return True, data.get(key)
                        return False, None

                    # R1095: the options a Bark push can carry. One row per key of
                    # bark_options, which also names the page's spelling (barkIsArchive).
                    bark_option_specs = [
                        (
                            (bark_options.camel_case_name(key), key),
                            key,
                            key,
                            normalize,
                            normalize,
                        )
                        for key, normalize in bark_options.BARK_OPTION_NORMALIZERS.items()
                    ]

                    field_specs: list[
                        tuple[
                            tuple[str, ...],
                            str,
                            str,
                            Callable[[Any], Any],
                            Callable[[Any], Any],
                        ]
                    ] = [
                        (("enabled",), "enabled", "enabled", lambda v: v, lambda v: v),
                        (
                            ("webEnabled", "web_enabled"),
                            "web_enabled",
                            "web_enabled",
                            lambda v: v,
                            lambda v: v,
                        ),
                        (
                            ("webIcon", "web_icon"),
                            "web_icon",
                            "web_icon",
                            normalize_string,
                            normalize_string,
                        ),
                        (
                            ("webTimeout", "web_timeout"),
                            "web_timeout",
                            "web_timeout",
                            normalize_web_timeout,
                            normalize_web_timeout,
                        ),
                        (
                            ("autoRequestPermission", "auto_request_permission"),
                            "web_permission_auto_request",
                            "auto_request_permission",
                            lambda v: v,
                            lambda v: v,
                        ),
                        (
                            ("macosNativeEnabled", "macos_native_enabled"),
                            "macos_native_enabled",
                            "macos_native_enabled",
                            lambda v: v,
                            lambda v: v,
                        ),
                        (
                            ("soundEnabled", "sound_enabled"),
                            "sound_enabled",
                            "sound_enabled",
                            lambda v: v,
                            lambda v: v,
                        ),
                        (
                            ("soundFile", "sound_file"),
                            "sound_file",
                            "sound_file",
                            normalize_string,
                            normalize_string,
                        ),
                        (
                            ("soundMute", "sound_mute"),
                            "sound_mute",
                            "sound_mute",
                            lambda v: v,
                            lambda v: v,
                        ),
                        (
                            ("soundVolume", "sound_volume"),
                            "sound_volume",
                            "sound_volume",
                            lambda v: normalize_sound_volume(v) / 100.0,
                            normalize_sound_volume,
                        ),
                        (
                            ("mobileOptimized", "mobile_optimized"),
                            "mobile_optimized",
                            "mobile_optimized",
                            lambda v: v,
                            lambda v: v,
                        ),
                        (
                            ("mobileVibrate", "mobile_vibrate"),
                            "mobile_vibrate",
                            "mobile_vibrate",
                            lambda v: v,
                            lambda v: v,
                        ),
                        (
                            ("barkEnabled", "bark_enabled"),
                            "bark_enabled",
                            "bark_enabled",
                            lambda v: v,
                            lambda v: v,
                        ),
                        (
                            ("barkUrl", "bark_url"),
                            "bark_url",
                            "bark_url",
                            normalize_pasted_string,
                            normalize_pasted_string,
                        ),
                        (
                            ("barkDeviceKey", "bark_device_key"),
                            "bark_device_key",
                            "bark_device_key",
                            normalize_pasted_string,
                            normalize_pasted_string,
                        ),
                        (
                            ("barkIcon", "bark_icon"),
                            "bark_icon",
                            "bark_icon",
                            normalize_pasted_string,
                            normalize_pasted_string,
                        ),
                        (
                            ("barkAction", "bark_action"),
                            "bark_action",
                            "bark_action",
                            normalize_string,
                            normalize_string,
                        ),
                        (
                            ("barkUrlTemplate", "bark_url_template"),
                            "bark_url_template",
                            "bark_url_template",
                            normalize_string,
                            normalize_string,
                        ),
                        *bark_option_specs,
                    ]

                    # 文本字段（Bark 密钥 / URL / 图标 …）原来对任何值做 str()：JSON 列表或对象
                    # 被存成它的 Python repr（"['abc']"），接口还回"已更新"（R828）。结构化的值
                    # 不是文本；数字照旧按原样转成文字，null 照旧清空。Bark 的可选参数同样：
                    # 读不出来的值（级别给了数字、音量给了列表 …）是 400，不是静默存成默认。
                    structured = sorted(
                        {
                            config_key
                            for request_keys, _, config_key, manager_cast, _ in field_specs
                            if manager_cast
                            in (normalize_string, normalize_pasted_string)
                            and isinstance(first_present(*request_keys)[1], list | dict)
                        }
                        | set(
                            bark_options.unusable_option_fields(
                                {
                                    config_key: first_present(*request_keys)[1]
                                    for request_keys, _, config_key, _, _ in bark_option_specs
                                }
                            )
                        )
                    )
                    if structured:
                        logger.warning(
                            f"通知配置更新被拒绝，字段值不是文本: {structured}"
                        )
                        return invalid_value_response(structured)

                    manager_updates: dict[str, Any] = {}
                    changed_keys: list[str] = []
                    for (
                        request_keys,
                        manager_key,
                        config_key,
                        manager_cast,
                        config_cast,
                    ) in field_specs:
                        found, raw_value = first_present(*request_keys)
                        if not found:
                            continue
                        manager_updates[manager_key] = manager_cast(raw_value)
                        notification_config[config_key] = config_cast(raw_value)
                        changed_keys.append(config_key)

                    if not changed_keys:
                        logger.info("通知配置更新请求未包含可识别字段，已忽略")
                        return jsonify(
                            {
                                "status": "success",
                                "message": msg("notify.noUpdateFields"),
                            }
                        )

                    from pydantic import ValidationError

                    try:
                        notification_manager.update_config_without_save(
                            **manager_updates
                        )
                    except ValidationError as exc:
                        # 调用方给了配置模型不能用的值（如 enabled: null）：不是服务器故障。
                        # update_config_without_save 已把已赋值的字段放回原值（R790），
                        # 这里也不落盘。只报字段名，不回显值（bark_device_key 等敏感）。
                        fields = sorted(
                            {
                                str(err["loc"][0])
                                for err in exc.errors()
                                if err.get("loc")
                            }
                        )
                        logger.warning(f"通知配置更新被拒绝，字段值无效: {fields}")
                        return jsonify(
                            {
                                "status": "error",
                                "error": "invalid_value",
                                "fields": fields,
                                "message": msg(
                                    "notify.invalidFieldValue",
                                    fields=", ".join(fields) or "notification",
                                ),
                            }
                        ), 400
                    config_mgr.update_section("notification", notification_config)

                    not_persisted = persistence_note(config_mgr)
                    if not_persisted:
                        logger.warning(
                            "通知配置只在内存里更新了：配置文件无法解析，没有写入（见前面的“加载配置文件失败”）"
                        )
                    else:
                        logger.info("通知配置已更新到配置文件和内存")
                    return jsonify(
                        {
                            "status": "success",
                            "message": msg("notify.configUpdated"),
                            **not_persisted,
                        }
                    )

                except ImportError as e:
                    logger.error(f"导入配置系统失败: {e}", exc_info=True)
                    return jsonify(
                        {"status": "error", "message": msg("notify.configUnavailable")}
                    ), 500

            except Exception as e:
                logger.error(f"更新通知配置失败: {e}", exc_info=True)
                return jsonify(
                    {"status": "error", "message": msg("notify.updateFailed")}
                ), 500

        @self.app.route("/api/get-notification-config", methods=["GET"])
        def get_notification_config() -> ResponseReturnValue:
            """获取当前通知配置

            **幂等性 (idempotent + safe)**: 本端点是 HTTP GET, 严格遵循 RFC
            7231 §4.2.1 (safe) + §4.2.2 (idempotent) 语义 — N 次调用与 1
            次调用对**服务端状态影响完全一致** (= 0 影响), 仅读取 in-memory
            config snapshot 并返回。客户端可以**安全无限重试** (典型场景:
            网络抖动 / 浏览器 prefetch / 监控 dashboard 高频 poll), 不会引
            起任何 side-effect 或资源消耗 (除了一次 ConfigManager 读取)。
            ---
            tags:
              - Notification
            responses:
              200:
                description: 通知配置
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    config:
                      type: object
                      description: |
                        配置文件 notification 段的全部配置项，键名是 snake_case（含义和默认值见
                        docs/configuration.md 的 notification 一节）。POST /api/update-notification-config
                        能改其中大部分，debug、system_enabled、retry_count、retry_delay、bark_timeout 只能改配置文件。
                      properties:
                        enabled:
                          type: boolean
                          description: 通知总开关
                        debug:
                          type: boolean
                          description: 只管通知模块的日志详细程度，不影响其他日志
                        web_enabled:
                          type: boolean
                          description: 浏览器通知
                        auto_request_permission:
                          type: boolean
                          description: 打开页面时自动请求浏览器通知权限
                        web_icon:
                          type: string
                          description: default 或自定义图标的 URL
                        web_timeout:
                          type: integer
                          description: Web 通知停留的毫秒数，范围 [1, 600000]
                        system_enabled:
                          type: boolean
                          description: 经 plyer 发桌面通知（macOS 还要 pyobjus）
                        macos_native_enabled:
                          type: boolean
                          description: macOS 原生通知（主要给 VS Code / Cursor 扩展用）
                        sound_enabled:
                          type: boolean
                          description: 声音提示
                        sound_mute:
                          type: boolean
                          description: 静音
                        sound_file:
                          type: string
                          description: 页面用的提示音名称（如 default、deng）
                        sound_volume:
                          type: integer
                          description: 提示音音量，范围 [0, 100]
                        mobile_optimized:
                          type: boolean
                          description: 移动端界面优化
                        mobile_vibrate:
                          type: boolean
                          description: 移动端通知时振动
                        bark_enabled:
                          type: boolean
                          description: Bark 推送
                        bark_url:
                          type: string
                          description: Bark 服务器 endpoint，默认空字符串
                        bark_device_key:
                          type: string
                          description: Bark 设备密钥，默认空字符串
                        bark_icon:
                          type: string
                          description: Bark 通知图标 URL，默认空字符串
                        bark_action:
                          type: string
                          description: none / url / copy，或一个 http(s):// 开头的完整地址
                        bark_url_template:
                          type: string
                          description: bark_action 为 url 且事件没有自己的链接时用的地址模板
                        bark_level:
                          type: string
                          description: default / active / timeSensitive / passive / critical；default 不发送这个参数
                        bark_volume:
                          type: integer
                          description: 重要警告（bark_level 为 critical）的音量，范围 [0, 10]，默认 5
                        bark_sound:
                          type: string
                          description: Bark 铃声名，默认空字符串（不发送）
                        bark_call:
                          type: boolean
                          description: 连续响铃 30 秒，默认 false
                        bark_group:
                          type: string
                          description: 通知分组名，默认空字符串（不发送）
                        bark_is_archive:
                          type: string
                          description: default / always / never，是否存进 Bark 历史；default 不发送
                        bark_ttl:
                          type: integer
                          description: 已存档的推送在 Bark 历史里保留的秒数，范围 [0, 31536000]；0 不发送
                        bark_subtitle:
                          type: string
                          description: 副标题，默认空字符串（不发送）
                        bark_image:
                          type: string
                          description: 通知图片的 http(s) 地址，默认空字符串（不发送）
                        bark_markdown:
                          type: boolean
                          description: 同时发送完整提示词的 Markdown，默认 false
                        bark_retract:
                          type: boolean
                          description: 任务结束时撤回它的 Bark 推送，默认 false
                        retry_count:
                          type: integer
                          description: Bark 或系统通知失败后的重试次数（不含第一次），范围 [0, 10]
                        retry_delay:
                          type: integer
                          description: 重试间隔秒数，范围 [0, 60]
                        bark_timeout:
                          type: integer
                          description: Bark 请求超时秒数，范围 [1, 300]
              500:
                description: 读取配置失败
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    message:
                      type: string
                      description: 读取配置失败的人类可读说明
            """
            try:
                config_mgr = get_config()
                notification_config = config_mgr.get_section("notification")

                return jsonify({"status": "success", "config": notification_config})

            except Exception as e:
                logger.error(f"获取通知配置失败: {e}", exc_info=True)
                return jsonify(
                    {"status": "error", "message": msg("notify.getFailed")}
                ), 500

        @self.app.route("/api/get-feedback-prompts", methods=["GET"])
        def get_feedback_prompts_api() -> ResponseReturnValue:
            """获取反馈提示语配置

            **幂等性 (idempotent + safe)**: HTTP GET, RFC 7231 §4.2.1 +
            §4.2.2 默认语义 — N 次调用对服务端状态影响为 0 (no side-effect)。
            前端 settings page 加载时 + localStorage fallback 失败时都会
            调用, 重试无副作用。返回的是 in-memory feedback config snapshot,
            不读磁盘。
            ---
            tags:
              - Feedback
            responses:
              200:
                description: 反馈提示语配置
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    config:
                      type: object
                      properties:
                        frontend_countdown:
                          type: integer
                          description: 前端倒计时时间（秒）
                        resubmit_prompt:
                          type: string
                          description: 错误/超时时的提示语
                        prompt_suffix:
                          type: string
                          description: 追加到反馈末尾的提示语
                        resubmit_followups:
                          type: array
                          maxItems: 20
                          items:
                            type: string
                            maxLength: 100000
                          description: 第 2 轮起没人回答时用的句子（第 1 轮是 resubmit_prompt）；已规范化，没有时是空列表
                        resubmit_mode:
                          type: string
                          enum: [escalate, rotate]
                          description: 用完 resubmit_followups 之后怎么办：escalate 一直说最后一句，rotate 回到 resubmit_prompt 再来一遍
                        prompt_suffix_presets:
                          type: array
                          maxItems: 20
                          items:
                            type: object
                            properties:
                              phase:
                                type: string
                                maxLength: 32
                              label:
                                type: string
                                maxLength: 16
                              suffix:
                                type: string
                                maxLength: 100000
                          description: 按任务的 loop_phase 和 header_label 换后缀的预设（第一项符合的算数）；已规范化，没有时是空列表
                    meta:
                      type: object
                      properties:
                        config_file:
                          type: string
                        override_env:
                          type: string
              500:
                description: 读取配置失败
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    message:
                      type: string
                      description: 读取配置失败的人类可读说明
            """
            try:
                config_mgr = get_config()
                feedback_config = config_mgr.get_section("feedback")

                (
                    truncate_string,
                    AUTO_RESUBMIT_TIMEOUT_DEFAULT,
                    PROMPT_MAX_LENGTH,
                ) = _get_feedback_prompt_route_deps()

                raw_countdown = feedback_config.get(
                    "frontend_countdown",
                    feedback_config.get(
                        "auto_resubmit_timeout",
                        AUTO_RESUBMIT_TIMEOUT_DEFAULT,
                    ),
                )
                try:
                    frontend_countdown = int(raw_countdown)
                except (TypeError, ValueError):
                    frontend_countdown = AUTO_RESUBMIT_TIMEOUT_DEFAULT

                return jsonify(
                    {
                        "status": "success",
                        "config": {
                            "frontend_countdown": frontend_countdown,
                            "resubmit_prompt": truncate_string(
                                feedback_config.get("resubmit_prompt"),
                                PROMPT_MAX_LENGTH,
                                "feedback.resubmit_prompt",
                                default="请立即调用 interactive_feedback 工具",
                            ),
                            "prompt_suffix": truncate_string(
                                feedback_config.get("prompt_suffix"),
                                PROMPT_MAX_LENGTH,
                                "feedback.prompt_suffix",
                                default="\n请积极调用 interactive_feedback 工具",
                            ),
                            # R1100: what the settings page edits; the same reading as the
                            # one the MCP process does, so the page shows what the loop uses.
                            "resubmit_followups": prompt_switching.normalize_resubmit_followups(
                                feedback_config.get("resubmit_followups")
                            ),
                            "resubmit_mode": prompt_switching.normalize_resubmit_mode(
                                feedback_config.get("resubmit_mode")
                            ),
                            "prompt_suffix_presets": prompt_switching.normalize_suffix_presets(
                                feedback_config.get("prompt_suffix_presets")
                            ),
                        },
                        "meta": {
                            "config_file": str(config_mgr.config_file.absolute()),
                            "override_env": "AI_INTERVENTION_AGENT_CONFIG_FILE",
                        },
                    }
                )

            except Exception as e:
                logger.error(f"获取反馈提示语配置失败: {e}", exc_info=True)
                return jsonify(
                    {"status": "error", "message": msg("notify.getFailed")}
                ), 500

        @self.app.route("/api/update-feedback-config", methods=["POST"])
        @self.limiter.limit("30 per minute")
        def update_feedback_config() -> ResponseReturnValue:
            """更新反馈配置（倒计时、提示语）
            ---
            tags:
              - Feedback
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                schema:
                  type: object
                  properties:
                    frontend_countdown:
                      type: integer
                      minimum: 0
                      maximum: 3600
                      description: 倒计时秒数；0=禁用（负数同样存成 0）；正数范围 [10, 3600]，与 server_config.AUTO_RESUBMIT_TIMEOUT_MAX 对齐
                    resubmit_prompt:
                      type: string
                      maxLength: 100000
                      description: 自动重发提示语；最大长度与 server_config.PROMPT_MAX_LENGTH 对齐（100,000 字符）
                    prompt_suffix:
                      type: string
                      maxLength: 100000
                      description: 反馈后缀提示语；最大长度与 server_config.PROMPT_MAX_LENGTH 对齐（100,000 字符）
                    resubmit_followups:
                      type: array
                      maxItems: 20
                      items:
                        type: string
                        maxLength: 100000
                      description: 第 2 轮起没人回答时用的句子，整张列表替换；空白句子丢掉，超过 20 句或 100,000 字符的部分截掉；null 等于空列表
                    resubmit_mode:
                      type: string
                      enum: [escalate, rotate]
                      description: 用完 resubmit_followups 之后怎么办（大小写和两端空白不算）；null 或空白等于 escalate，其他的字是 400 invalid_value
                    prompt_suffix_presets:
                      type: array
                      maxItems: 20
                      items:
                        type: object
                        properties:
                          phase:
                            type: string
                            maxLength: 32
                          label:
                            type: string
                            maxLength: 16
                          suffix:
                            type: string
                            maxLength: 100000
                      description: 按任务的 loop_phase 和 header_label 换后缀的预设，整张列表替换；phase 和 label 去掉两端空白，三项全空的丢掉；null 等于空列表
            responses:
              200:
                description: 配置已更新
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    message:
                      type: string
                    persisted:
                      type: boolean
                      enum: [false]
                      description: |
                        仅在配置文件现在解析不了时出现（``ConfigManager.on_disk_config_invalid``），固定为 false：
                        改动已在本进程里生效，但没有写进文件，重启后会丢失（修好文件后要再保存一次）。
                        写盘失败（目录只读、磁盘已满）要到后台线程真正写盘时才知道，不在其中。正常时没有这个字段。
              400:
                description: 请求体不是 JSON 对象，或某个字段的值不能用（配置一概不改）
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    error:
                      type: string
                      enum: [invalid_json, invalid_body, invalid_value]
                      description: invalid_json=无法解析（含嵌套超过 32 层）/缺 JSON Content-Type，invalid_body=不是 JSON 对象，invalid_value=某个字段的值不能用（倒计时不是有限整数，提示语不是字符串，resubmit_followups 不是字符串列表，resubmit_mode 不是 escalate 或 rotate，prompt_suffix_presets 不是由字符串字段组成的表的列表）
                    fields:
                      type: array
                      items:
                        type: string
                      description: 仅 invalid_value 时出现：值不能用的字段名
                    message:
                      type: string
                      description: 请求体不合法或参数校验失败的人类可读说明
              500:
                description: 更新失败
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    message:
                      type: string
                      description: 写入 config 失败的人类可读说明
            """
            data = require_json_object()
            try:
                config_mgr = get_config()
                feedback_config = config_mgr.get_section("feedback")

                from ai_intervention_agent.config_utils import truncate_string
                from ai_intervention_agent.server_config import (
                    AUTO_RESUBMIT_TIMEOUT_MAX,
                    AUTO_RESUBMIT_TIMEOUT_MIN,
                    PROMPT_MAX_LENGTH,
                    PROMPT_SUFFIX_DEFAULT,
                    RESUBMIT_PROMPT_DEFAULT,
                )

                changed_keys: list[str] = []

                # R797: look at every field before changing anything. ``int(inf)``
                # raises ``OverflowError`` (``1e999`` is valid JSON for it) and
                # ``truncate_string`` calls ``.strip()``: both used to surface as
                # ``500 "Update failed"`` for what is the caller's mistake.
                unusable = fields_that_are_not_text(
                    **{
                        key: data[key]
                        for key in ("resubmit_prompt", "prompt_suffix")
                        if key in data
                    }
                )
                val = 0
                if "frontend_countdown" in data:
                    try:
                        val = int(data["frontend_countdown"])
                    except (TypeError, ValueError, OverflowError):
                        unusable.append("frontend_countdown")
                # R1100: the three settings of the prompt switching. A list of the wrong
                # kind or a mode nobody knows is a 400 like the fields above; the file
                # takes a typo back to the default, a caller must be told.
                unusable += prompt_switching.unusable_fields(
                    {
                        key: data[key]
                        for key in (
                            "resubmit_followups",
                            "resubmit_mode",
                            "prompt_suffix_presets",
                        )
                        if key in data
                    }
                )
                if unusable:
                    logger.warning(
                        f"反馈配置更新被拒绝，字段值无效: {sorted(unusable)}"
                    )
                    return invalid_value_response(unusable)

                if "frontend_countdown" in data:
                    if val <= 0:
                        feedback_config["frontend_countdown"] = 0
                    else:
                        feedback_config["frontend_countdown"] = int(
                            clamp_value(
                                val,
                                AUTO_RESUBMIT_TIMEOUT_MIN,
                                AUTO_RESUBMIT_TIMEOUT_MAX,
                                "frontend_countdown",
                            )
                        )
                    changed_keys.append("frontend_countdown")

                if "resubmit_prompt" in data:
                    feedback_config["resubmit_prompt"] = truncate_string(
                        data["resubmit_prompt"],
                        PROMPT_MAX_LENGTH,
                        "feedback.resubmit_prompt",
                        default=RESUBMIT_PROMPT_DEFAULT,
                    )
                    changed_keys.append("resubmit_prompt")

                if "prompt_suffix" in data:
                    feedback_config["prompt_suffix"] = truncate_string(
                        data["prompt_suffix"],
                        PROMPT_MAX_LENGTH,
                        "feedback.prompt_suffix",
                        default=PROMPT_SUFFIX_DEFAULT,
                    )
                    changed_keys.append("prompt_suffix")

                # The same readers as the file's: what is stored is what the loop uses.
                if "resubmit_followups" in data:
                    feedback_config["resubmit_followups"] = (
                        prompt_switching.normalize_resubmit_followups(
                            data["resubmit_followups"]
                        )
                    )
                    changed_keys.append("resubmit_followups")

                if "resubmit_mode" in data:
                    feedback_config["resubmit_mode"] = (
                        prompt_switching.normalize_resubmit_mode(data["resubmit_mode"])
                    )
                    changed_keys.append("resubmit_mode")

                if "prompt_suffix_presets" in data:
                    feedback_config["prompt_suffix_presets"] = (
                        prompt_switching.normalize_suffix_presets(
                            data["prompt_suffix_presets"]
                        )
                    )
                    changed_keys.append("prompt_suffix_presets")

                if not changed_keys:
                    return jsonify(
                        {"status": "success", "message": "无可识别的更新字段"}
                    )

                config_mgr.update_section("feedback", feedback_config)
                not_persisted = persistence_note(config_mgr)
                if not_persisted:
                    logger.warning(
                        f"反馈配置只在内存里更新了（配置文件无法解析，没有写入）: {changed_keys}"
                    )
                else:
                    logger.info(f"反馈配置已更新: {changed_keys}")

                return jsonify(
                    {"status": "success", "message": "反馈配置已更新", **not_persisted}
                )

            except Exception as e:
                logger.error(f"更新反馈配置失败: {e}", exc_info=True)
                return jsonify(
                    {"status": "error", "message": msg("notify.updateFailed")}
                ), 500

        @self.app.route("/api/reset-feedback-config", methods=["POST"])
        @self.limiter.limit("10 per minute")
        def reset_feedback_config() -> ResponseReturnValue:
            """重置反馈配置为服务器默认值（单一真源）
            ---
            tags:
              - Feedback
            description: >-
              把 feedback.frontend_countdown / resubmit_prompt / prompt_suffix 写回
              server_config.py 中定义的默认值。前端不再硬编码中文默认值，
              避免 i18n 破坏和默认值漂移。整个 feedback 段一并重置：
              backend_max_wait 回到默认，skill_dirs 与 local_image_dirs 回到 ``["auto"]``，
              resubmit_followups 与 prompt_suffix_presets 清空，resubmit_mode 回到 ``escalate``。
            responses:
              200:
                description: 配置已重置
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    message:
                      type: string
                    defaults:
                      type: object
                      description: 写回的默认值
                    persisted:
                      type: boolean
                      enum: [false]
                      description: |
                        仅在配置文件现在解析不了时出现（``ConfigManager.on_disk_config_invalid``），固定为 false：
                        改动已在本进程里生效，但没有写进文件，重启后会丢失（修好文件后要再保存一次）。
                        写盘失败（目录只读、磁盘已满）要到后台线程真正写盘时才知道，不在其中。正常时没有这个字段。
              500:
                description: 重置失败
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 `error`
                    message:
                      type: string
                      description: 错误说明文本
            """
            try:
                from ai_intervention_agent.local_images import DEFAULT_IMAGE_DIRS
                from ai_intervention_agent.prompt_switching import (
                    RESUBMIT_MODE_DEFAULT,
                )
                from ai_intervention_agent.server_config import (
                    AUTO_RESUBMIT_TIMEOUT_DEFAULT,
                    FEEDBACK_TIMEOUT_DEFAULT,
                    PROMPT_SUFFIX_DEFAULT,
                    RESUBMIT_PROMPT_DEFAULT,
                )
                from ai_intervention_agent.skill_catalog import DEFAULT_SKILL_DIRS

                defaults = {
                    "backend_max_wait": int(FEEDBACK_TIMEOUT_DEFAULT),
                    "frontend_countdown": int(AUTO_RESUBMIT_TIMEOUT_DEFAULT),
                    "resubmit_prompt": RESUBMIT_PROMPT_DEFAULT,
                    "resubmit_followups": [],
                    "resubmit_mode": RESUBMIT_MODE_DEFAULT,
                    "prompt_suffix": PROMPT_SUFFIX_DEFAULT,
                    "prompt_suffix_presets": [],
                    "skill_dirs": list(DEFAULT_SKILL_DIRS),
                    "local_image_dirs": list(DEFAULT_IMAGE_DIRS),
                }

                config_mgr = get_config()
                current = config_mgr.get_section("feedback")
                current.update(defaults)
                config_mgr.update_section("feedback", current)
                not_persisted = persistence_note(config_mgr)
                if not_persisted:
                    logger.warning(
                        "反馈配置只在内存里重置了（配置文件无法解析，没有写入）"
                    )
                else:
                    logger.info("反馈配置已重置为默认值")

                return jsonify(
                    {
                        "status": "success",
                        "message": "反馈配置已重置为默认值",
                        "defaults": defaults,
                        **not_persisted,
                    }
                )

            except Exception as e:
                logger.error(f"重置反馈配置失败: {e}", exc_info=True)
                return jsonify(
                    {"status": "error", "message": msg("notify.updateFailed")}
                ), 500

        # NOTE(feat-remove-test): 设置页"发送系统自检通知"按钮已下线
        # （见 ``templates/web_ui.html`` 中说明注释 + ``tests/test_feat_remove_test_uis_removed.py``）。
        # 此 endpoint 仍**保留**供以下非 UI 消费者继续调用：CI 烟测脚本、
        # 用户支持工单手动 trigger（``curl -X POST /api/system/notifications/test``）、
        # 外部健康检查集成（验证通知通道是否真的能投递）。删除前请先 grep
        # 项目外的 ``/api/system/notifications/test`` 引用。
        @self.app.route("/api/system/notifications/test", methods=["POST"])
        @self.limiter.limit("6 per minute")
        def system_notifications_test() -> ResponseReturnValue:
            """R141: 系统级通知 self-test endpoint（运维 / 监控用）。

            ``/api/test-bark`` 是 **配置阶段** 的 Bark 验证（参数在 JSON 请求体里），
            而本端点是 **运行阶段** 的 self-test：用既有 NotificationManager 配置
            触发一条测试通知到指定（或全部已启用的）provider，返回 ``event_id``
            + 已 dispatch 的 provider 列表，调用方结合 ``GET /api/system/health``
            的 ``checks.notification.stats`` 字段查看实际投递结果。

            **幂等性: 不幂等 (non-idempotent)**。每次成功调用都触发**真实
            通知投递** (Bark push / Web Notification / 系统通知 / 声音播放),
            用户的手机 / 浏览器 / 桌面会**多次响铃 + 振动 + 横幅闪烁**。
            客户端在监控 dashboard 必须用"点击 + cooldown"模式 (典型 30 - 60 s)
            避免运维误点把用户手机刷屏。**严禁**自动重试 — 监控脚本失败
            后应等下一个 monitoring tick 而非立即 retry。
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
                    provider:
                      type: string
                      enum: [all, bark, web, sound, system]
                      default: all
                      description: 指定触发的 provider；省略或 "all" 触发所有已启用的
                    title:
                      type: string
                      description: 自定义标题（默认 "System self-test"）
                    message:
                      type: string
                      description: 自定义正文（默认携带时间戳）
            responses:
              200:
                description: 测试通知已 dispatch
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    event_id:
                      type: string
                      description: NotificationEvent ID；为空字符串表示无 provider 被触发
                    providers_dispatched:
                      type: array
                      items:
                        type: string
                      description: 实际触发的 provider value 列表（如 ["bark","web"]）
                    message:
                      type: string
              400:
                description: provider 参数非法
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      enum: [invalid_provider]
                      description: 固定为 invalid_provider
                    message:
                      type: string
                      description: 说明文字：provider 必须是哪几个之一、当前传入了什么
              500:
                description: 通知系统不可用，或发送失败
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 固定为 false
                    error:
                      type: string
                      enum: [notification_unavailable, dispatch_failed]
                      description: 机器可读的原因：notification_unavailable=通知系统不可用，dispatch_failed=发送失败
                    message:
                      type: string
                      description: 人类可读的说明（语言随请求的 Accept-Language）
            """
            _ensure_notification_loaded()
            if notification_manager is None:
                return jsonify(
                    {
                        "success": False,
                        "error": "notification_unavailable",
                        "message": msg("notify.systemUnavailable"),
                    }
                ), 500

            data = optional_json_object()
            provider_raw = str(data.get("provider", "all") or "all").strip().lower()
            valid_providers = {"all", "bark", "web", "sound", "system"}
            if provider_raw not in valid_providers:
                return jsonify(
                    {
                        "success": False,
                        "error": "invalid_provider",
                        "message": (
                            f"provider 必须是 {sorted(valid_providers)} 之一，"
                            f"当前传入 {provider_raw!r}"
                        ),
                    }
                ), 400

            cfg = notification_manager.config
            enabled_map = {
                "bark": (NotificationType.BARK, bool(cfg.bark_enabled)),
                "web": (NotificationType.WEB, bool(cfg.web_enabled)),
                "sound": (
                    NotificationType.SOUND,
                    bool(cfg.sound_enabled and not cfg.sound_mute),
                ),
                "system": (NotificationType.SYSTEM, bool(cfg.system_enabled)),
            }

            if provider_raw == "all":
                types = [ntype for ntype, ok in enabled_map.values() if ok]
            else:
                ntype, ok = enabled_map[provider_raw]
                types = [ntype] if ok else []

            providers_dispatched = [t.value for t in types]

            if not cfg.enabled:
                return jsonify(
                    {
                        "success": False,
                        "event_id": "",
                        "providers_dispatched": [],
                        "message": "通知功能在 config 中被禁用（notification.enabled=false）",
                    }
                )

            if not types:
                return jsonify(
                    {
                        "success": False,
                        "event_id": "",
                        "providers_dispatched": [],
                        "message": (
                            "没有可触发的 provider；请检查"
                            " notification.{bark|web|sound|system}_enabled 配置"
                        ),
                    }
                )

            title = (
                str(data.get("title") or "System self-test").strip()
                or "System self-test"
            )
            default_msg = (
                f"R141 self-test triggered at {time.strftime('%Y-%m-%d %H:%M:%S')}"
                f" via /api/system/notifications/test"
            )
            message = str(data.get("message") or default_msg).strip() or default_msg

            try:
                event_id = notification_manager.send_notification(
                    title=title,
                    message=message,
                    types=types,
                    metadata={"r141_self_test": True, "provider_param": provider_raw},
                    priority="normal",
                )
            except Exception as e:
                logger.error(f"R141 self-test 触发失败: {e}", exc_info=True)
                return jsonify(
                    {
                        "success": False,
                        "error": "dispatch_failed",
                        "message": msg("notify.testFailed"),
                    }
                ), 500

            logger.info(
                "R141 self-test event_id=%s provider=%s types=%s",
                event_id,
                provider_raw,
                providers_dispatched,
            )
            return jsonify(
                {
                    "success": True,
                    "event_id": event_id or "",
                    "providers_dispatched": providers_dispatched,
                    "message": (
                        f"已触发 self-test 到 {len(providers_dispatched)} 个 provider；"
                        f"投递结果请查看 /api/system/health 的 checks.notification 字段"
                    ),
                }
            )
