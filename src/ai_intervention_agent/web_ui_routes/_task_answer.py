"""队列不收答案、请求里没有答案时，两个提交路由共用的客户端响应。

``POST /api/tasks/<id>/submit`` 和 ``POST /api/submit`` 最后都调 ``TaskQueue.complete_task``。
队列返回 ``False`` 时的 HTTP 语义只在这一处写：

* 任务不在了（调用方关闭、用户在别处关闭、清理线程跑了）：``404``。
* 任务已有答案（双端同时提交、双击、倒计时撞上手动提交）：``409``。第一个答案生效；
  后来的没有发给智能体，页面要如实报错，不能答“已提交”再清空输入框。

两种情况队列都只答 ``False``，这里按任务还在不在分。调用留在各路由（测试可替换队列实例）；
这一步在锁外，只定响应。两次读之间任务被清理时，409 会变成 404，答案都没收下。

请求里没有答案时，路由不能当空答案收下。以前表单路由用 ``request.form.get("feedback_text", "")``
和 ``request.form.get("selected_options", "[]")`` 取值：不是表单、或既没有这两个字段也没有符合
约定的图片字段时，两个都落到默认值，任务以空答案完成并答 ``200``，agent 收到“用户未提供任何
内容”，后续真答案只会得 ``409``。现在表单侧两个路由共用同一条规则：有 ``feedback_text`` 或
``selected_options`` 字段（空值也算），或有字段名以 ``image_`` 开头的上传文件，才算带了答案，
否则 ``400 invalid_body``（见 ``request_holds_an_answer`` 和 ``no_answer_response``）。JSON 分支的
规则在 ``/api/submit`` 另一边单独处理。

图片只认 ``IMAGE_FIELD_PREFIX``（``image_``）。``extract_uploaded_images`` 也只读这些字段；
只看“有没有 files”会把 ``images=@a.png`` 这类错字段当成有答案，图片却没人读。
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Final

from flask import jsonify, request
from flask.typing import ResponseReturnValue

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.i18n import msg
from ai_intervention_agent.web_ui_routes._upload_helpers import is_image_field

if TYPE_CHECKING:
    from ai_intervention_agent.task_queue import TaskQueue

logger = EnhancedLogger(__name__)

# 答案由 ``feedback_text``、``selected_options`` 和 ``image_*`` 上传文件组成；第一方客户端
# 的 FormData 总是带上前两个，没内容时也是空值。
ANSWER_FIELDS: Final[tuple[str, ...]] = ("feedback_text", "selected_options")


def refused_answer_response(queue: TaskQueue, task_id: str) -> ResponseReturnValue:
    """``queue.complete_task`` 返回 ``False`` 且任务仍在队列里时，答 ``409``；任务不在则 ``404``。

    409 的信封与 413 相同：OpenAPI 的 ``{status, message}`` 加任务路由用的 ``success``，
    机器可读原因在 ``error``。404 只有 ``success`` 和 ``error``。
    """
    if queue.get_task(task_id) is None:
        return jsonify({"success": False, "error": "任务不存在"}), 404
    return (
        jsonify(
            {
                "success": False,
                "status": "error",
                "error": "task_already_answered",
                "message": msg("feedback.alreadyAnswered"),
            }
        ),
        409,
    )


def request_holds_an_answer() -> bool:
    """表单里是否有 ``feedback_text`` / ``selected_options``，或 ``image_*`` 上传文件。

    字段只看在不在，不看值：``feedback_text=`` 是用户明确提交的空答案。其它字段名下的文件
    不算答案。Werkzeug 的 413（体或单字段超限）原样上抛，由应用级错误处理回答。
    """
    return any(is_image_field(name) for name in request.files) or any(
        name in request.form for name in ANSWER_FIELDS
    )


def no_answer_response(task_id: str | None = None) -> ResponseReturnValue:
    """``request_holds_an_answer()`` 为假时答 ``400 invalid_body``。

    信封与 409 相同。不改队列。日志记 ``Content-Type``、长度和上传字段名（无内容）；
    ``task_id`` 仅在调用方已确认任务存在时传入。
    """
    subject = f"任务 {task_id} 的提交" if task_id else "提交"
    file_fields = [name[:40] for name in list(request.files)[:5]]
    logger.warning(
        f"{subject}里没有答案，已拒绝 | "
        f"content_type={(request.content_type or '')[:80]!r} "
        f"content_length={request.content_length} file_fields={file_fields!r}"
    )
    return (
        jsonify(
            {
                "success": False,
                "status": "error",
                "error": "invalid_body",
                "message": msg("feedback.bodyMustBeForm"),
            }
        ),
        400,
    )
