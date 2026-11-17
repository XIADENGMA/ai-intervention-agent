"""请求体读取：必填路由统一 400，可选路由把坏体当空对象。

过去各路由自己读 JSON：宽泛 ``try`` 把 ``BadRequest``、``RecursionError`` 吞成 500；
``silent=True`` 不拦标量/数组和过深嵌套。现在两个入口：

* ``require_json_object()``：不是对象就 ``InvalidRequestBody``（400）。须在路由外层 ``try`` 外
  调用，避免被 ``except Exception`` 再吞成 500。
* ``optional_json_object()``：不可解析或不是对象时返回 ``{}``。

仍要求 ``Content-Type`` 为 JSON（不用 ``force=True``），跨站表单发不出 ``application/json``。

嵌套深度在 ``loads_bounded`` / ``BoundedJSONProvider`` 里限为 ``MAX_JSON_NESTING``（32）。
Python 3.14 起解释器默认深度上限变宽，深文档可能拖住 GIL 或栈溢出；过深抛 ``ValueError``，
与 ``silent=True`` 行为一致。表单里的 JSON 字符串（``selected_options``）走同一路径。

``loads_bounded`` 还把孤立代理项换成 U+FFFD（见 ``text_safety``），避免 MCP 序列化失败。

``normalize_line_breaks`` 把表单答案里的 CR LF 和单独的 CR 换成 ``\\n``，与服务端自写换行一致。

``MAX_TEXT_FIELD_BYTES``（500 000，Flask 默认）供页面字数提示按字节计数，与 ``MAX_FORM_MEMORY_SIZE``
对齐。
"""

from __future__ import annotations

import json
from collections.abc import Iterator
from typing import Any, Final

from flask import Response, current_app, jsonify, request
from flask.json.provider import DefaultJSONProvider
from flask.typing import ResponseReturnValue
from werkzeug.exceptions import BadRequest, RequestEntityTooLarge

from ai_intervention_agent.i18n import msg
from ai_intervention_agent.text_safety import scrub_lone_surrogates

# 容器（对象 / 数组）最多嵌套几层。第一方客户端最深 5 层（任务 → prompt_images → 条目 …）；
# 32 层留足余地，又远在会让 str() / repr() 变慢的深度之下。
MAX_JSON_NESTING: Final = 32

# 单个表单文本字段（含 ``feedback_text``）的字节上限；超过则 413。页面字数提示读配置里的
# ``MAX_FORM_MEMORY_SIZE``。
MAX_TEXT_FIELD_BYTES: Final = 500_000


def json_nesting_exceeds(value: object, limit: int = MAX_JSON_NESTING) -> bool:
    """解析出来的 JSON 值嵌套的容器是否超过 ``limit`` 层（标量 0 层，``[]`` 1 层）。

    用显式栈而不是递归：被检查的就是"深到递归会出事"的值。栈里放的是每一层的迭代器，
    所以内存只和深度成正比，不和宽度成正比：一个 10 MB、330 万个 ``[]`` 的体检查时不多占
    内存（把每个子容器连同深度压栈的写法要多占 160 MB）。一超过 ``limit`` 立刻返回，
    不必走完整个文档。"""
    if not isinstance(value, dict | list):
        return False
    if limit < 1:
        return True
    stack: list[Iterator[object]] = [
        iter(value.values() if isinstance(value, dict) else value)
    ]
    while stack:
        for child in stack[-1]:
            if isinstance(child, dict | list):
                if len(stack) >= limit:
                    return True
                stack.append(iter(child.values() if isinstance(child, dict) else child))
                break
        else:
            stack.pop()
    return False


def loads_bounded(s: str | bytes | bytearray, **kwargs: Any) -> Any:
    """读不可信的 JSON 文本：嵌套过深一律当"不是 JSON"（``ValueError``），孤立代理项换成 U+FFFD。

    Werkzeug 的 ``get_json(silent=True)`` 只吞 ``ValueError``、``silent=False`` 把它变成
    ``400``；解释器自己的 ``RecursionError`` 不是 ``ValueError``，这里一并转成它。语法错误仍是
    ``json.JSONDecodeError``（也是 ``ValueError``）。深度检查在代理项清洗之前，清洗才可以放心遍历。
    """
    try:
        value = json.loads(s, **kwargs)
    except RecursionError as exc:
        raise ValueError(
            f"JSON document nested deeper than {MAX_JSON_NESTING} levels"
        ) from exc
    if json_nesting_exceeds(value):
        raise ValueError(f"JSON document nested deeper than {MAX_JSON_NESTING} levels")
    return scrub_lone_surrogates(value)


class BoundedJSONProvider(DefaultJSONProvider):
    """``request.get_json()`` 读体用的 provider：读法见 ``loads_bounded``。"""

    def loads(self, s: str | bytes, **kwargs: Any) -> Any:
        return loads_bounded(s, **kwargs)


class InvalidRequestBody(BadRequest):
    """请求体不是 JSON 对象；渲染成 ``400`` + JSON，不依赖 ``errorhandler``。"""

    def __init__(self, error: str, message: str) -> None:
        super().__init__(description=message)
        self.error = error
        self.message = message

    def get_response(self, environ: Any = None, scope: Any = None) -> Response:
        response = jsonify(
            {"status": "error", "error": self.error, "message": self.message}
        )
        response.status_code = 400
        return response


def require_json_object() -> dict[str, Any]:
    """返回请求体里的 JSON 对象；做不到就抛 ``InvalidRequestBody``（400）。

    捕获 ``Exception`` 而不是 ``BadRequest``：``RecursionError``（嵌套过深）和
    ``UnsupportedMediaType``（缺 / 错 ``Content-Type``）都属于"调用方给了不能用的体"。
    体超过 ``MAX_CONTENT_LENGTH`` 的 413 照常上抛，不是“体格式不对”。
    """
    try:
        raw = request.get_json(silent=False)
    except RequestEntityTooLarge:
        raise
    except Exception as exc:
        raise InvalidRequestBody(
            "invalid_json", msg("feedback.bodyMustBeJson")
        ) from exc
    if not isinstance(raw, dict):
        raise InvalidRequestBody("invalid_body", msg("feedback.bodyMustBeObject"))
    return raw


def optional_json_object() -> dict[str, Any]:
    """返回请求体里的 JSON 对象；没带 / 不可解析 / 不是对象一律返回 ``{}``。

    体的内容永远不会让它抛异常。传输层的 ``HTTPException``（体超过
    ``MAX_CONTENT_LENGTH`` 的 413、客户端中途断开）照常往上走；那是 HTTP 本身的状态，
    不是"体格式不对"。
    """
    try:
        raw = request.get_json(silent=True)
    except RecursionError:
        # ``silent=True`` 只吞 ValueError。app 的 provider（``BoundedJSONProvider``）已把
        # 过深嵌套转成 ValueError；这里兜住没装它的 app（比如测试里临时搭的）。
        return {}
    return raw if isinstance(raw, dict) else {}


def fields_that_are_not_text(**values: Any) -> list[str]:
    """Names of the given request values that are present but are not strings.

    ``None`` (JSON ``null``) counts as absent: every caller treats it like a missing
    or empty value already.
    """
    return [
        name
        for name, value in values.items()
        if value is not None and not isinstance(value, str)
    ]


def normalize_line_breaks(text: str) -> str:
    r"""Turn every CR LF and lone CR in ``text`` into ``\n``.

    A browser sends each line break of a form text field as CR LF while the text area
    itself holds ``\n``, so a two-line answer arrives as ``one\r\ntwo``; a text pasted by a
    script can also hold lone CRs or any mix.  The agent reads the answer inside a block
    whose own line breaks are ``\n``, so the text is made to use them too, where it is taken
    in.  Only the carriage return changes: the other Unicode line separators (U+2028,
    U+2029, U+0085, VT, FF), the white space at the ends and every other character stay.
    """
    return text.replace("\r\n", "\n").replace("\r", "\n")


def invalid_value_response(fields: list[str]) -> ResponseReturnValue:
    """``400 invalid_value`` naming the request fields whose value cannot be used.

    The notification routes and ``POST /api/submit`` answer with it.
    Response envelope matches ``/api/update-notification-config``:
    ``{"status": "error", "error": "invalid_value", "fields": [...], "message": ...}``.
    The message names the fields and never echoes the values (``bark_device_key``
    sits beside the rest of the notification settings, and a feedback text is
    the user's own words).
    """
    named = sorted(set(fields))
    return jsonify(
        {
            "status": "error",
            "error": "invalid_value",
            "fields": named,
            "message": msg("notify.invalidFieldValue", fields=", ".join(named)),
        }
    ), 400


def _format_byte_count(value: object) -> str:
    """``101 MB``、``488.3 KB`` 或 ``512 B``；没有上限（``None``）写成 ``∞``。"""
    if not isinstance(value, int) or isinstance(value, bool):
        return "∞"
    if value >= 1024 * 1024:
        number, unit = value / (1024 * 1024), "MB"
    elif value >= 1024:
        number, unit = value / 1024, "KB"
    else:
        return f"{value} B"
    return f"{number:.1f}".rstrip("0").rstrip(".") + f" {unit}"


def request_too_large_response(exc: RequestEntityTooLarge) -> ResponseReturnValue:
    """``RequestEntityTooLarge`` 的统一答复：``/api/`` 下是 JSON 413，其余保持 Werkzeug 页面。

    Werkzeug 在三种情况下抛它：整个请求超过 ``MAX_CONTENT_LENGTH``；``multipart/form-data``
    里某个文本字段超过 ``MAX_FORM_MEMORY_SIZE``（Flask 默认 500 000 字节）；表单字段多于
    ``MAX_FORM_PARTS``（默认 1000）。``Content-Length`` 已经超过总上限时能肯定是第一种，
    消息只报总上限；其余（包括分块上传没有 ``Content-Length``）三个上限都列出，不猜。

    信封是 ``/api/submit`` 的 OpenAPI 一直声明的 ``{status, message}`` 加上任务系列路由
    客户端判断成败用的 ``success``，机器可读的原因在 ``error``。
    """
    if not request.path.startswith("/api/"):
        return exc
    config = current_app.config
    total = config.get("MAX_CONTENT_LENGTH")
    length = request.content_length
    if isinstance(total, int) and length is not None and length > total:
        message = msg("feedback.payloadTooLarge", limit=_format_byte_count(total))
    else:
        parts = config.get("MAX_FORM_PARTS")
        message = msg(
            "feedback.requestLimitsExceeded",
            limit=_format_byte_count(total),
            field_limit=_format_byte_count(config.get("MAX_FORM_MEMORY_SIZE")),
            parts=str(parts) if isinstance(parts, int) else "∞",
        )
    response = jsonify(
        {
            "success": False,
            "status": "error",
            "error": "payload_too_large",
            "message": message,
        }
    )
    response.status_code = 413
    return response
