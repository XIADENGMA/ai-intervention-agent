"""Bark 推送的可选参数（R1095）：取值范围、规范化函数，以及把它们写进请求体的入口。

只依赖标准库：``web_ui_routes/notification.py`` 在顶层导入本模块，而那个文件加载时不能
拖入 ``notification_manager`` / ``notification_providers``（R20.10，Web UI 冷启动）。

每个参数为什么是现在这个类型，对照的是 Bark iOS 应用里通知扩展的源码（Processor 目录），
不只是文档：

* ``level`` / ``volume`` / ``call`` / ``isArchive`` 在应用端都按 ``String`` 读取（``as? String``）。
  ``volume`` 发 JSON 数字会被忽略（音量退回默认），``isArchive`` 发布尔值会被忽略（退回应用内
  设置）。所以这几个一律发字符串：``volume`` 是 ``"7"``，``call`` 是 ``"1"``，``isArchive``
  是 ``"1"`` 或 ``"0"``。
* ``ttl`` 的单位是秒，字符串和数字都能读；但 ``ttl <= 0`` 会让应用**完全不保存**这条推送，
  所以 0 在这里只表示"不发送这个参数"。
* ``volume`` 只对 ``level = "critical"`` 有效，所以只在最终的 ``level`` 是 ``critical`` 时才发。
* ``markdown`` 非空时，应用用它渲染出的文字替换通知正文；``body`` 仍要发（推送本身需要正文）。
* 整条推送要装进 APNs 的 4096 字节，超过一个字节整条被拒，而 bark-server 不做任何大小检查，
  推送就这样丢了。所以 ``markdown`` 按剩余字节数截断（``fit_to_bytes``），字节数按 bark-server
  实际写出的样子算（``_encoded_size``）：它用 Go 的 JSON 编码器，把 ``<`` ``>`` ``&`` 写成 6 字节的
  转义；``group`` 同时写进 ``thread-id`` 和自定义字段，占两份。提示词里 ``->``、``&&``、
  ``List<str>`` 很常见，3 KB 里一成这样的字符就多出 1.5 KB。

每个设置的默认值都是"不发送"：全部取默认时，请求体与加入本模块之前逐字节相同。

``bark_retract``（R1096）不是推送参数，不进请求体：它由 Bark 渠道读，决定任务结束时要不要把推送撤下来
（账本见 ``bark_retract.py``）。它放在这张表里，是为了和其余键走同一条路：配置文件、两个模型、
两条路由和设置页都不用为它另写一遍。只有它开着、事件带着任务号时，推送才会多一个 ``id``。
"""

from __future__ import annotations

import json
import math
import re
import unicodedata
from collections.abc import Callable, Mapping
from types import MappingProxyType
from typing import Any, Final

from ai_intervention_agent.text_safety import scrub_lone_surrogates

BARK_LEVELS: Final[tuple[str, ...]] = (
    "default",
    "active",
    "timeSensitive",
    "passive",
    "critical",
)
BARK_ARCHIVE_MODES: Final[tuple[str, ...]] = ("default", "always", "never")

BARK_LEVEL_DEFAULT: Final = "default"
BARK_IS_ARCHIVE_DEFAULT: Final = "default"
BARK_VOLUME_MIN: Final = 0
BARK_VOLUME_MAX: Final = 10
BARK_VOLUME_DEFAULT: Final = 5
BARK_TTL_MAX: Final = 31_536_000
"""一年的秒数。再长的保留时间对一条"有人在等"的推送没有意义。"""

BARK_LINE_MAX: Final = 100
"""``subtitle`` / ``group`` 的最大字符数：通知里它们各占一行。"""

BARK_IMAGE_MAX: Final = 2048
BARK_PAYLOAD_BUDGET: Final = 3500
"""请求体的字节预算（按 ``_payload_size`` 算）。APNs 的上限是 4096；服务端加上去的 ``aps`` 外壳
（标题、副标题、正文的键，分类、可变内容、铃声，约 150 字节）和以后多出来的字段用剩下的 596 字节。"""

BARK_FULL_MESSAGE_MAX: Final = 4000
"""MCP 进程交给 Bark 渠道做 ``markdown`` 的原文最多多少字符（渠道再按字节截断）。"""

BARK_FULL_MESSAGE_KEY: Final = "full_message"
"""事件元数据里放 ``markdown`` 原文的键；只在开启 ``bark_markdown`` 时才会有。"""

_SOUND_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
_IMAGE_RE = re.compile(r"https?://\S+", re.IGNORECASE)
_TRUE_WORDS = frozenset({"1", "true", "yes", "y", "on"})
_FALSE_WORDS = frozenset({"0", "false", "no", "n", "off"})
_ELLIPSIS = "…"


def _text(value: Any) -> str:
    """字符串原样；数字转成文字；``None``、布尔、列表等其他类型都当空串。"""
    if isinstance(value, str):
        return value
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return str(value)
    return ""


def _number(value: Any) -> float | None:
    """数字或数字字符串的有限值；布尔、非数字、``inf``、``nan`` 和大到 float 装不下的整数都是 ``None``。

    ``None`` 的调用方一律取默认值，与配置段对其他整数设置的处理一致（R791）：读不出来的值回到默认，
    只有读得出来的数才钳位。
    """
    if isinstance(value, bool):
        return None
    try:
        if isinstance(value, (int, float)):
            number = float(value)
        elif isinstance(value, str):
            number = float(value.strip())
        else:
            return None
    except (ValueError, OverflowError):
        return None
    return number if math.isfinite(number) else None


def as_flag(value: Any) -> bool:
    """开关值：布尔原样，数字非零为真（``nan`` 为假），字符串 ``1/true/yes/y/on`` 为真，其余为假。"""
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)):
        return value != 0 and not (isinstance(value, float) and math.isnan(value))
    if isinstance(value, str):
        return value.strip().lower() in _TRUE_WORDS
    return False


def _parse_level(value: Any) -> str | None:
    """``BARK_LEVELS`` 里的一个（大小写不分，``timesensitive`` 也认）；空白是 ``default``；认不出是 ``None``。"""
    folded = _text(value).strip().lower()
    if not folded:
        return BARK_LEVEL_DEFAULT
    return next((level for level in BARK_LEVELS if level.lower() == folded), None)


def _parse_is_archive(value: Any) -> str | None:
    """``default`` / ``always`` / ``never``；布尔和 ``1/0``、``true/false`` 也认（真是 always）；认不出是 ``None``。"""
    if isinstance(value, bool):
        return "always" if value else "never"
    folded = _text(value).strip().lower()
    if not folded:
        return BARK_IS_ARCHIVE_DEFAULT
    if folded in BARK_ARCHIVE_MODES:
        return folded
    if folded in _TRUE_WORDS:
        return "always"
    if folded in _FALSE_WORDS:
        return "never"
    return None


def _parse_sound(value: Any) -> str | None:
    """铃声名（字母数字开头，可含 ``._-``，最长 64）；空白是空串；不合规是 ``None``。"""
    text = _text(value).strip()
    if not text:
        return ""
    return text if _SOUND_RE.fullmatch(text) else None


def _parse_image(value: Any) -> str | None:
    """``http://`` 或 ``https://`` 开头、不含空白、不超过 2048 个字符的地址；空白是空串；不合规是 ``None``。"""
    text = _text(value).strip()
    if not text:
        return ""
    ok = len(text) <= BARK_IMAGE_MAX and _IMAGE_RE.fullmatch(text)
    return text if ok else None


def normalize_bark_level(value: Any) -> str:
    """级别；认不出的值回到 ``default``（配置文件里的笔误不能让这段配置失效，R791）。"""
    return _parse_level(value) or BARK_LEVEL_DEFAULT


def normalize_bark_is_archive(value: Any) -> str:
    """存档方式；认不出的值回到 ``default``。"""
    return _parse_is_archive(value) or BARK_IS_ARCHIVE_DEFAULT


def normalize_bark_volume(value: Any) -> int:
    """整数，钳位到 [0, 10]；不是数字时取默认 5。"""
    number = _number(value)
    if number is None:
        return BARK_VOLUME_DEFAULT
    return max(BARK_VOLUME_MIN, min(BARK_VOLUME_MAX, int(number)))


def normalize_bark_ttl(value: Any) -> int:
    """秒数，上限一年；0、负数、不是数字都是 0（不发送，见模块说明里 ``ttl <= 0`` 的后果）。"""
    number = _number(value)
    if number is None or number <= 0:
        return 0
    return min(BARK_TTL_MAX, int(number))


def normalize_bark_line(value: Any, limit: int = BARK_LINE_MAX) -> str:
    """单行文字：空白折成一个空格，去掉控制字符，最多 ``limit`` 个字符。"""
    folded = " ".join(_text(value).split())
    clean = "".join(ch for ch in folded if unicodedata.category(ch) != "Cc")
    return clean[:limit].rstrip()


def normalize_bark_sound(value: Any) -> str:
    """铃声名；不合规的值回到空串（不发送）。"""
    return _parse_sound(value) or ""


def normalize_bark_image(value: Any) -> str:
    """图片地址；不合规的值回到空串（不发送）。"""
    return _parse_image(value) or ""


BARK_OPTION_DEFAULTS: Final[Mapping[str, Any]] = MappingProxyType(
    {
        "bark_level": BARK_LEVEL_DEFAULT,
        "bark_volume": BARK_VOLUME_DEFAULT,
        "bark_sound": "",
        "bark_call": False,
        "bark_group": "",
        "bark_is_archive": BARK_IS_ARCHIVE_DEFAULT,
        "bark_ttl": 0,
        "bark_subtitle": "",
        "bark_image": "",
        "bark_markdown": False,
        "bark_retract": False,
    }
)
"""配置键 → 默认值。每个默认值都让这个设置不改变请求体。"""

BARK_OPTION_NORMALIZERS: Final[Mapping[str, Callable[[Any], Any]]] = MappingProxyType(
    {
        "bark_level": normalize_bark_level,
        "bark_volume": normalize_bark_volume,
        "bark_sound": normalize_bark_sound,
        "bark_call": as_flag,
        "bark_group": normalize_bark_line,
        "bark_is_archive": normalize_bark_is_archive,
        "bark_ttl": normalize_bark_ttl,
        "bark_subtitle": normalize_bark_line,
        "bark_image": normalize_bark_image,
        "bark_markdown": as_flag,
        "bark_retract": as_flag,
    }
)


def camel_case_name(key: str) -> str:
    """配置键在设置页请求里的写法：下划线后的字母大写并去掉下划线，如 ``bark_device_key`` → ``barkDeviceKey``。"""
    head, *rest = key.split("_")
    return head + "".join(part.capitalize() for part in rest)


_NUMBER_KEYS: Final = frozenset({"bark_volume", "bark_ttl"})
_FLAG_KEYS: Final = frozenset({"bark_call", "bark_markdown", "bark_retract"})
_PARSERS: Final[Mapping[str, Callable[[Any], str | None]]] = MappingProxyType(
    {
        "bark_level": _parse_level,
        "bark_sound": _parse_sound,
        "bark_is_archive": _parse_is_archive,
        "bark_image": _parse_image,
    }
)
"""认得出 / 认不出的设置：``None`` 表示认不出。其余文字设置（分组、副标题）什么字符串都收。"""
_ACCEPTS_SCALARS: Final = frozenset({"bark_is_archive"})
"""除字符串外也收布尔和数字的文字设置（``true`` / ``1`` 是 ``always``）。"""


def _readable(name: str, value: Any) -> bool:
    if name not in BARK_OPTION_DEFAULTS:
        return True
    if name in _NUMBER_KEYS:
        return _number(value) is not None
    if name in _FLAG_KEYS:
        return isinstance(value, (bool, int, float, str))
    accepts = (bool, int, float, str) if name in _ACCEPTS_SCALARS else str
    parse = _PARSERS.get(name)
    return isinstance(value, accepts) and (parse is None or parse(value) is not None)


def unusable_option_fields(values: Mapping[str, Any]) -> list[str]:
    """``values`` 里存在但读不出来的设置名（``None`` 算没给）。

    REST 调用方因此得到 400 ``invalid_value`` 和字段名，而不是一次静默的"成功"：``critial``
    存成 ``default`` 之后，用户只会奇怪为什么没响（与 R828 对文字设置的处理一致，也是 R1092
    对文档里列出的枚举的要求：不在列表里的值被拒绝）。配置文件里的同一个笔误则回到默认
    （``normalize_*``），一个写错的值不能让整段配置失效（R791）。

    读不出来的意思：文字设置不是字符串；级别、存档方式、铃声、图片认不出；数字设置不是有限数字
    （布尔、列表、对象也不行）；开关设置不是布尔、数字或字符串。空白字符串是"没设"，读得出来。
    不是 Bark 选项的名字不归这里管，一律放行。
    """
    return [
        name
        for name, value in values.items()
        if value is not None and not _readable(name, value)
    ]


def _wire_level(level: str) -> str | None:
    return None if level == BARK_LEVEL_DEFAULT else level


def _wire_archive(mode: str) -> str | None:
    return {"always": "1", "never": "0"}.get(mode)


def _wire_text(text: str) -> str | None:
    return text or None


def _wire_flag(on: bool) -> str | None:
    return "1" if on else None


def _wire_seconds(seconds: int) -> int | None:
    return seconds or None


_PARAMETERS: Final[tuple[tuple[str, str, Callable[[Any], str | int | None]], ...]] = (
    ("bark_level", "level", _wire_level),
    ("bark_sound", "sound", _wire_text),
    ("bark_call", "call", _wire_flag),
    ("bark_group", "group", _wire_text),
    ("bark_is_archive", "isArchive", _wire_archive),
    ("bark_ttl", "ttl", _wire_seconds),
    ("bark_subtitle", "subtitle", _wire_text),
    ("bark_image", "image", _wire_text),
)
"""``(配置键, Bark 参数名, 规范化后的值 → 要发的值或 None)``，``None`` 表示不发这个参数。"""


def _setting(config: Any, key: str) -> Any:
    """``config`` 的设置值，规范化过；``config`` 没有这个属性（鸭子类型的配置对象）时取默认。"""
    return BARK_OPTION_NORMALIZERS[key](getattr(config, key, BARK_OPTION_DEFAULTS[key]))


def payload_options(config: Any) -> dict[str, Any]:
    """设置往每条推送里加的 Bark 参数；全部取默认时是 ``{}``。"""
    options: dict[str, Any] = {}
    for key, parameter, wire in _PARAMETERS:
        value = wire(_setting(config, key))
        if value is not None:
            options[parameter] = value
    return options


_GO_ESCAPE_EXTRA: Final[Mapping[str, int]] = MappingProxyType(
    {
        "<": 5,
        ">": 5,
        "&": 5,
        "\u2028": 3,
        "\u2029": 3,
    }
)
"""Go 的 JSON 编码器默认转义的字符 → 转义后比 Python 紧凑 JSON 多出的字节数：``<`` 是 1 字节，
写成 ``\\u003c`` 是 6 字节（多 5）；U+2028 / U+2029 是 3 字节，写成 ``\\u2028`` 是 6 字节（多 3）。"""


def _encoded_size(value: Any) -> int:
    """``value`` 经 bark-server 编码后的 UTF-8 JSON 字节数（最坏情况）。

    Python 的紧凑 JSON 只转义引号、反斜杠和控制字符，非 ASCII 原样保留；Go 的编码器还要加上
    ``_GO_ESCAPE_EXTRA`` 里的字符。两者对其余字符的写法相同。
    """
    dumped = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    extra = sum(more * dumped.count(char) for char, more in _GO_ESCAPE_EXTRA.items())
    return len(dumped.encode("utf-8", "replace")) + extra


def _payload_size(bark_data: dict[str, Any]) -> int:
    """bark-server 照 ``bark_data`` 建出的 APNs 请求体里，这些字段占的字节数（不含 ``aps`` 外壳）。

    ``group`` 在请求体里出现两次（``thread-id`` 和自定义字段），所以多算一份。
    """
    group = bark_data.get("group")
    twice = _encoded_size(group) if isinstance(group, str) else 0
    return _encoded_size(bark_data) + twice


def fit_to_bytes(text: str, limit: int) -> str:
    """``text`` 放进 JSON 字符串后不超过 ``limit`` 字节；放不下就截断并加 ``…``，一个字也放不下是空串。

    按字符截断（不会劈开一个字符），字节数按 bark-server 的编码算（``_encoded_size``：``\\n``、
    ``"`` 占两字节，``<`` ``>`` ``&`` 占六字节）。
    """
    text = scrub_lone_surrogates(text)
    if _encoded_size(text) - 2 <= limit:
        return text
    low, high = 0, min(len(text), limit)
    while low < high:
        mid = (low + high + 1) // 2
        if _encoded_size(text[:mid].rstrip() + _ELLIPSIS) - 2 <= limit:
            low = mid
        else:
            high = mid - 1
    return text[:low].rstrip() + _ELLIPSIS if low else ""


def finish_payload(
    bark_data: dict[str, Any],
    config: Any,
    metadata: Mapping[str, Any] | None,
) -> None:
    """事件字段并入请求体之后的两步：``volume``（仅 ``critical``），再是 ``markdown``（按剩余字节）。

    必须排在事件字段之后：事件元数据可以把 ``level`` 改成 ``critical``，请求体里其他字段的
    大小也要先定下来，``markdown`` 才知道自己还剩多少字节。
    """
    if bark_data.get("level") == "critical":
        bark_data["volume"] = str(_setting(config, "bark_volume"))

    if not _setting(config, "bark_markdown"):
        return
    summary = str(bark_data.get("body") or "")
    source = (metadata or {}).get(BARK_FULL_MESSAGE_KEY)
    if not (isinstance(source, str) and source.strip()):
        source = summary
    room = BARK_PAYLOAD_BUDGET - _payload_size(bark_data) - len(',"markdown":""')
    # markdown 在通知里替换正文：连它要替换的摘要都装不下的 markdown，显示的比没有 markdown 还少，
    # 所以这时不发。
    if room < max(_encoded_size(summary) - 2, 1):
        return
    markdown = fit_to_bytes(source.strip(), room)
    if markdown:
        bark_data["markdown"] = markdown
