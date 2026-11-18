"""反馈提交路由 Mixin：通用提交、内容更新、反馈查询。"""

from __future__ import annotations

from typing import TYPE_CHECKING, Any, cast

from flask import jsonify, request
from flask.typing import ResponseReturnValue
from werkzeug.exceptions import RequestEntityTooLarge

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.feedback_types import FeedbackResult
from ai_intervention_agent.i18n import msg
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui_routes._request_body import (
    fields_that_are_not_text,
    invalid_value_response,
    loads_bounded,
    normalize_line_breaks,
    require_json_object,
)
from ai_intervention_agent.web_ui_routes._task_answer import (
    no_answer_response,
    refused_answer_response,
    request_holds_an_answer,
)
from ai_intervention_agent.web_ui_routes._upload_helpers import extract_uploaded_images

if TYPE_CHECKING:
    import threading

    from flask import Flask

    from ai_intervention_agent.web_ui_rate_limiter import WebUiLimiterProtocol

logger = EnhancedLogger(__name__)


def _sanitize_selected_options(raw: Any) -> list[str]:
    """规范化 ``/api/submit`` 的 ``selected_options``，保证写入任务的是字符串列表。

    表单或 JSON 可能传入 ``None``、单字符串、对象或非字符串元素的列表；未清洗时前端
    读 ``selected_options`` 会报 ``forEach`` / ``map`` 不存在。

    规则：非 list 视为 ``[]``；元素非字符串则 ``str()`` 后 strip；丢弃空串与超过
    ``MAX_STORED_OPTION_LENGTH`` 的项（与展示截断长度一致，避免勾选文案被静默丢掉）；
    去重且保序；最多 50 项。
    """
    if not isinstance(raw, list):
        return []

    from ai_intervention_agent.server_config import MAX_STORED_OPTION_LENGTH

    seen: set[str] = set()
    cleaned: list[str] = []
    for item in raw:
        if item is None:
            continue
        if not isinstance(item, str):
            try:
                item = str(item)
            except Exception:
                continue
        item = item.strip()
        if not item:
            continue
        if len(item) > MAX_STORED_OPTION_LENGTH:
            continue
        if item in seen:
            continue
        seen.add(item)
        cleaned.append(item)
        if len(cleaned) >= 50:
            break
    return cleaned


def _selected_options_from_form(raw: str) -> list[str]:
    """Cleaned ``selected_options`` of a form field that carries a JSON array.

    A value that is not readable JSON means "nothing selected", as a syntax error
    always did. ``json.loads`` also raises ``ValueError`` (not a ``JSONDecodeError``)
    for an integer of more than 4300 digits, the interpreter's limit on int/str
    conversion, and ``RecursionError`` for nesting deeper than the interpreter
    allows; both used to escape the handler and came back as ``500``.

    On Python 3.14 the interpreter allows very deep JSON. Depth is capped here so a
    nested array is not kept as the ``str()`` of its first element. ``loads_bounded``
    also replaces a lone surrogate (``"\\ud800"``) with U+FFFD so the tool result
    stays serializable.
    """
    try:
        parsed = loads_bounded(raw)
    except ValueError:
        parsed = []
    return _sanitize_selected_options(parsed)


class FeedbackRoutesMixin:
    """提供 3 个反馈相关 API 路由，由 WebFeedbackUI 通过 MRO 继承。"""

    if TYPE_CHECKING:
        app: Flask
        limiter: WebUiLimiterProtocol
        _state_lock: threading.RLock
        feedback_result: FeedbackResult | None
        current_prompt: str
        current_options: list[str]
        current_options_defaults: list[bool]
        current_task_id: str | None
        current_auto_resubmit_timeout: int
        _single_task_timeout_explicit: bool
        has_content: bool

        def render_markdown(self, text: str) -> str: ...

    def _setup_feedback_routes(self) -> None:
        from ai_intervention_agent.web_ui import (
            _get_default_auto_resubmit_timeout_from_config,
            validate_auto_resubmit_timeout,
        )

        @self.app.route("/api/submit", methods=["POST"])
        @self.limiter.limit("60 per minute")
        def submit_feedback() -> ResponseReturnValue:
            """提交用户反馈（文本 / 选项 / 图片）

            体有两种读法：请求里有文件或表单字段时按表单读（字段见下面的参数），否则体必须是
            JSON 对象，键是 ``task_id``、``feedback_text``（``user_input`` 是旧名字，只在
            ``feedback_text`` 没给或为 null 时用）、``selected_options``（字符串数组）和
            ``images``（图片对象数组，原样交给任务，不做表单上传那样的校验和限额；不是数组就当作没有图片）。
            JSON 里的文本和表单字段一样处理：换行统一存成 LF，首尾空白被修剪。
            ---
            tags:
              - Feedback
            consumes:
              - multipart/form-data
              - application/json
            parameters:
              - in: formData
                name: task_id
                type: string
                description: 目标任务 ID
              - in: formData
                name: feedback_text
                type: string
                description: 反馈文本（换行统一存成 LF，首尾空白被修剪）
              - in: formData
                name: selected_options
                type: string
                description: 已选选项（JSON 数组字符串）
              - in: formData
                name: image_0
                type: file
                description: |
                  上传的图片文件。字段名只要以 ``image_`` 开头就行（``image_0``、``image_1`` …，区分大小写）；
                  每个请求最多 10 张，单张不超过 10 MB，合计不超过 100 MB，超出的丢弃。放在别的字段名
                  （比如 ``images``、``file``）里的文件不会被读取：请求里只有这样的文件、没有
                  ``feedback_text`` 和 ``selected_options`` 时是 400。JSON 体里的 ``images`` 是图片对象的
                  数组，与这个字段无关
            responses:
              200:
                description: 提交成功
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    message:
                      type: string
                    persistent:
                      type: boolean
                      description: 是否保留在前端历史（true=保留，false=自动清空）
                    clear_content:
                      type: boolean
                      description: 提交后是否清空 textarea（前端 UX 提示）
              400:
                description: |
                  请求体不能用，任务保持未回答：表单里既没有 ``feedback_text`` 也没有
                  ``selected_options``（也没有字段名以 ``image_`` 开头的图片文件）；或者既没有文件
                  也没有表单字段，按 JSON 读体时
                  读不了（空体、纯文本、语法错、嵌套过深）或不是 JSON 对象
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                      description: 仅表单里没有答案时出现
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    error:
                      type: string
                      enum: [invalid_json, invalid_body, invalid_value]
                      description: invalid_json=无法解析（空体、语法错、含嵌套超过 32 层）/缺 JSON Content-Type，invalid_body=不是 JSON 对象，或表单里没有答案，invalid_value=task_id / feedback_text / user_input 不是字符串
                    fields:
                      type: array
                      items:
                        type: string
                      description: 仅 invalid_value 时出现：不是字符串的字段名
                    message:
                      type: string
                      description: 人类可读的说明
              404:
                description: task_id 指定的任务不存在
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                    error:
                      type: string
                      description: 错误说明文本
              409:
                description: 这个任务已经有答案了：第一个答案算数，这次的没有收下，也没有改动已有的答案
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                    status:
                      type: string
                      enum: [error]
                    error:
                      type: string
                      enum: [task_already_answered]
                    message:
                      type: string
                      description: 人类可读的说明（语言随请求的 Accept-Language）
              413:
                description: |
                  请求超过上传上限：整个请求大于 ``MAX_CONTENT_LENGTH``
                  （``MAX_TOTAL_UPLOAD_BYTES`` + 1 MB），或 multipart 里某个文本字段大于
                  ``MAX_FORM_MEMORY_SIZE``（默认 500 000 字节），或表单字段多于
                  ``MAX_FORM_PARTS``（默认 1000）
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                    status:
                      type: string
                      enum: [error]
                    error:
                      type: string
                      enum: [payload_too_large]
                    message:
                      type: string
              429:
                description: 速率超限（60 per minute）；响应头 `Retry-After` 给出建议等待的秒数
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
            logger.info(f"收到提交请求 - Content-Type: {request.content_type}")
            logger.debug(f"request.files keys: {list(request.files.keys())}")
            logger.debug(f"request.form keys: {list(request.form.keys())}")

            # 表单与 JSON 路径均先把换行统一为 LF 再 strip。
            if request.files:
                # 有上传文件不等于有答案：只处理 ``image_`` 前缀字段；仅错名字的文件且无文字/选项时 400。
                if not request_holds_an_answer():
                    return no_answer_response()
                requested_task_id = request.form.get("task_id", "").strip()
                feedback_text = normalize_line_breaks(
                    request.form.get("feedback_text", "")
                ).strip()
                selected_options_str = request.form.get("selected_options", "[]")
                selected_options = _selected_options_from_form(selected_options_str)

                logger.debug("接收到的反馈数据:")
                logger.debug(f"  - 文字内容长度: {len(feedback_text)}")
                logger.debug(f"  - 选项数量: {len(selected_options)}")
                logger.debug(f"  - 文件数量: {len(request.files)}")

                images: list[Any] = extract_uploaded_images(
                    request, include_metadata=True
                )
            elif request.form:
                # 纯表单且无文字、选项、文件时不是有效答案，答 400（与 task submit 一致）。
                if not request_holds_an_answer():
                    return no_answer_response()
                requested_task_id = request.form.get("task_id", "").strip()
                feedback_text = normalize_line_breaks(
                    request.form.get("feedback_text", "")
                ).strip()
                selected_options_str = request.form.get("selected_options", "[]")
                selected_options = _selected_options_from_form(selected_options_str)

                logger.debug("接收到的表单数据:")
                logger.debug(
                    f"  - 文字内容: '{feedback_text}' (长度: {len(feedback_text)})"
                )
                logger.debug(f"  - 选项数据: {selected_options_str}")
                logger.debug(f"  - 解析后选项: {selected_options}")

                images = []
            else:
                # 无表单时体必须是 JSON 对象；解析失败应 400，不能当空答案完成活动任务。
                # ``require_json_object()`` 须在 broad ``try`` 外调用，避免 400 被吞。
                data = require_json_object()
                # null 等同没带；文本字段给了别的类型（数字、列表、对象）原来被 str()
                # 成 "5" / "['a']"，null 成了字面的 "None" 答案。
                not_text = fields_that_are_not_text(
                    task_id=data.get("task_id"),
                    feedback_text=data.get("feedback_text"),
                    user_input=data.get("user_input"),
                )
                if not_text:
                    logger.warning(f"提交被拒绝，字段值不是文本: {sorted(not_text)}")
                    return invalid_value_response(not_text)
                requested_task_id = (data.get("task_id") or "").strip()
                # ``user_input`` 是旧名字，只在 ``feedback_text`` 没给（或为 null）时用。
                text_value = data.get("feedback_text")
                if text_value is None:
                    text_value = data.get("user_input")
                feedback_text = normalize_line_breaks(text_value or "").strip()
                selected_options = _sanitize_selected_options(
                    data.get("selected_options")
                )
                images = data.get("images")
                if not isinstance(images, list):
                    images = []

                logger.debug("接收到的JSON数据:")
                logger.debug(
                    f"  - 文字内容: '{feedback_text}' (长度: {len(feedback_text)})"
                )
                logger.debug(f"  - 选项: {selected_options}")
                logger.debug(f"  - 图片数量: {len(images)}")

            task_queue = get_task_queue()
            target_task_id = requested_task_id
            if requested_task_id:
                target_task = task_queue.get_task(requested_task_id)
                if not target_task:
                    logger.warning(f"提交反馈时任务不存在: {requested_task_id}")
                    return (
                        jsonify({"success": False, "error": "任务不存在"}),
                        404,
                    )
            else:
                active_task = task_queue.get_active_task()
                target_task_id = active_task.task_id if active_task else ""

            feedback_result: FeedbackResult = {
                "user_input": feedback_text,
                "selected_options": selected_options,
                "images": images,  # type: ignore[typeddict-item]  # 运行时总是正确类型
            }

            if target_task_id:
                logger.info(f"同时将反馈提交到TaskQueue中的目标任务: {target_task_id}")
                # 队列未收下（任务不存在或已有答案）时不能 200，也不能把结果留给 GET /api/feedback。
                if not task_queue.complete_task(
                    target_task_id,
                    cast(dict[str, Any], feedback_result),
                ):
                    return refused_answer_response(task_queue, target_task_id)

            with self._state_lock:
                self.feedback_result = feedback_result

            logger.debug("最终存储的反馈结果:")
            logger.debug(
                f"  - user_input: '{feedback_result['user_input']}' (长度: {len(feedback_result['user_input'])})"
            )
            logger.debug(f"  - selected_options: {feedback_result['selected_options']}")
            logger.debug(f"  - images数量: {len(feedback_result['images'])}")

            with self._state_lock:
                self.current_prompt = ""
                self.current_options = []
                self.has_content = False
            return jsonify(
                {
                    "status": "success",
                    "message": msg("feedback.submitted"),
                    "persistent": True,
                    "clear_content": True,
                }
            )

        @self.app.route("/api/update", methods=["POST"])
        def update_content() -> ResponseReturnValue:
            """更新页面内容（单任务模式）
            ---
            tags:
              - Feedback
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                required: true
                schema:
                  type: object
                  required:
                    - prompt
                  properties:
                    prompt:
                      type: string
                      description: 新的提示文本（Markdown 格式）
                    predefined_options:
                      type: array
                      items:
                        type: string
                      description: |
                        预定义选项列表，页面上显示为复选框；每项首尾空白去掉，空白项和不是字符串的
                        项丢掉，超过 500 个字符的截到 500 个并加 "..."。缺省则页面只显示回复框，
                        不显示选项。
                    task_id:
                      type: string
                      description: |
                        目标任务 ID；原样写进页面状态，不检查它是否在任务队列里。
                        省略或为空串时，页面状态里的任务 ID 为空。
                    auto_resubmit_timeout:
                      type: integer
                      minimum: 0
                      maximum: 3600
                      description: 倒计时秒数；0=禁用；非零值范围 [10, 3600]，与 server_config.AUTO_RESUBMIT_TIMEOUT_MAX 对齐。范围外的值按边界收下：1 到 9 存成 10，大于 3600 存成 3600，负数存成 0。取值规则与 POST /api/update-feedback-config 的 frontend_countdown 相同（那个字段改所有新任务的默认值，这里只管这一次更新的任务）。省略时取配置项 feedback.frontend_countdown
            responses:
              200:
                description: 更新成功
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      example: success
                    message:
                      type: string
                    prompt:
                      type: string
                      description: 提示文本原文（Markdown）
                    prompt_html:
                      type: string
                      description: Markdown 渲染后的 HTML
                    predefined_options:
                      type: array
                      items:
                        type: string
                      description: 清理后的预定义选项列表（页面上显示为复选框）
                    predefined_options_defaults:
                      type: array
                      items:
                        type: boolean
                      description: 各选项是否默认勾选的布尔值；本接口总是清空它，所以总是空数组
                    task_id:
                      type: string
                      nullable: true
                      description: 关联的任务 ID；请求没带 ``task_id`` 或带的是空串时为 null
                    auto_resubmit_timeout:
                      type: number
                      description: 倒计时秒数，0=禁用
                    has_content:
                      type: boolean
                      description: 是否已有内容（用于前端判断是否需要 toast 通知）
              400:
                description: 请求参数错误
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    error:
                      type: string
                      enum: [invalid_json, invalid_body, missing_field, invalid_field_type, invalid_field_value]
                      description: 错误码：invalid_json=无法解析，invalid_body=不是 JSON 对象，missing_field=缺 prompt，invalid_field_type=prompt 不是字符串或 predefined_options 不是数组，invalid_field_value=auto_resubmit_timeout 不是整数
                    message:
                      type: string
                      description: 人类可读错误说明
              500:
                description: 服务器内部错误
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                      description: 固定为 "error"
                    error:
                      type: string
                      enum: [internal_error]
                      description: 固定为 "internal_error"
                    message:
                      type: string
                      description: 通用错误说明；不含异常细节，细节只写进日志
            """
            try:
                raw = request.get_json(silent=False)
            except RequestEntityTooLarge:
                # 体过大时保留 werkzeug 的 413，不改成 invalid_json。
                raise
            except Exception:
                return (
                    jsonify(
                        {
                            "status": "error",
                            "error": "invalid_json",
                            "message": msg("feedback.bodyMustBeJson"),
                        }
                    ),
                    400,
                )

            if not isinstance(raw, dict):
                return (
                    jsonify(
                        {
                            "status": "error",
                            "error": "invalid_body",
                            "message": msg("feedback.bodyMustBeObject"),
                        }
                    ),
                    400,
                )

            data: dict[str, Any] = raw

            if "prompt" not in data:
                return (
                    jsonify(
                        {
                            "status": "error",
                            "error": "missing_field",
                            "message": msg("feedback.missingPrompt"),
                        }
                    ),
                    400,
                )
            new_prompt_raw = data.get("prompt")
            if not isinstance(new_prompt_raw, str):
                return (
                    jsonify(
                        {
                            "status": "error",
                            "error": "invalid_field_type",
                            "message": msg("feedback.promptMustBeString"),
                        }
                    ),
                    400,
                )
            new_prompt = new_prompt_raw

            from ai_intervention_agent.server_config import MAX_MESSAGE_LENGTH

            if len(new_prompt) > MAX_MESSAGE_LENGTH:
                logger.warning(
                    f"/api/update prompt 过长：{len(new_prompt)}，只保留前 {MAX_MESSAGE_LENGTH} 个字符并加省略号"
                )
                new_prompt = new_prompt[:MAX_MESSAGE_LENGTH] + "..."

            new_options_raw = data.get("predefined_options")
            if new_options_raw is None:
                new_options_raw = []
            if not isinstance(new_options_raw, list):
                return (
                    jsonify(
                        {
                            "status": "error",
                            "error": "invalid_field_type",
                            "message": msg("feedback.optionsMustBeArray"),
                        }
                    ),
                    400,
                )

            new_options: list[str] = []
            for opt in new_options_raw:
                if not isinstance(opt, str):
                    continue
                t = opt.strip()
                if not t:
                    continue
                if len(t) > 500:
                    new_options.append(t[:500] + "...")
                else:
                    new_options.append(t)

            new_task_id_raw = data.get("task_id")
            if new_task_id_raw is None:
                new_task_id = None
            elif isinstance(new_task_id_raw, str):
                t = new_task_id_raw.strip()
                new_task_id = t if t else None
            else:
                t = str(new_task_id_raw).strip()
                new_task_id = t if t else None

            default_timeout = _get_default_auto_resubmit_timeout_from_config()
            timeout_explicit = "auto_resubmit_timeout" in data
            if timeout_explicit:
                raw_timeout = data.get("auto_resubmit_timeout")
                try:
                    timeout_int = int(raw_timeout)  # ty: ignore[invalid-argument-type]
                except Exception:
                    return (
                        jsonify(
                            {
                                "status": "error",
                                "error": "invalid_field_value",
                                "message": msg("feedback.timeoutMustBeInt"),
                            }
                        ),
                        400,
                    )
            else:
                timeout_int = default_timeout

            new_auto_resubmit_timeout = validate_auto_resubmit_timeout(timeout_int)

            try:
                with self._state_lock:
                    self.current_prompt = new_prompt
                    self.current_options = new_options
                    self.current_options_defaults = []
                    self.current_task_id = new_task_id
                    self.current_auto_resubmit_timeout = new_auto_resubmit_timeout
                    self._single_task_timeout_explicit = timeout_explicit
                    self.has_content = bool(new_prompt.strip())
                    self.feedback_result = None

                    prompt_snapshot = str(self.current_prompt)
                    options_snapshot = list(self.current_options)
                    task_id_snapshot = self.current_task_id
                    timeout_snapshot = int(self.current_auto_resubmit_timeout)
                    has_content_snapshot = bool(self.has_content)

                prompt_html = ""
                if has_content_snapshot:
                    try:
                        prompt_html = self.render_markdown(prompt_snapshot)
                    except Exception as e:
                        logger.warning(
                            f"/api/update prompt 渲染失败: {e}", exc_info=True
                        )
                        prompt_html = ""

                return jsonify(
                    {
                        "status": "success",
                        "message": msg("feedback.contentUpdated"),
                        "prompt": prompt_snapshot,
                        "prompt_html": prompt_html,
                        "predefined_options": options_snapshot,
                        "predefined_options_defaults": [],
                        "task_id": task_id_snapshot,
                        "auto_resubmit_timeout": timeout_snapshot,
                        "has_content": has_content_snapshot,
                    }
                )
            except Exception as e:
                logger.error(f"/api/update 处理失败: {e}", exc_info=True)
                return (
                    jsonify(
                        {
                            "status": "error",
                            "error": "internal_error",
                            "message": msg("feedback.serverError"),
                        }
                    ),
                    500,
                )

        @self.app.route("/api/feedback", methods=["GET"])
        def get_feedback() -> ResponseReturnValue:
            """获取用户反馈结果（单任务模式）
            ---
            tags:
              - Feedback
            responses:
              200:
                description: 反馈结果（读后清除）
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [success, waiting]
                    feedback:
                      type: object
                      nullable: true
                      description: 反馈内容，无反馈时为 null
            """
            with self._state_lock:
                result = self.feedback_result
                self.feedback_result = None
            if result:
                return jsonify({"status": "success", "feedback": result})
            return jsonify({"status": "waiting", "feedback": None})
