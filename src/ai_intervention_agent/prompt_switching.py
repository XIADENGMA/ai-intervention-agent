"""提示语的自动切换（R1099、R1100）：AI 读到哪一句，取决于没人回答了几次，以及任务是做什么的。

反馈循环里有两句话原来各是一个固定字符串：

* ``resubmit_prompt``：一次提问没人回答（人走开了）时，AI 读到的那句，意思是"再调用一次工具"。
* ``prompt_suffix``：追加在每个真实回答后面的那句。

本模块是在几句话之间选择的规则，和把配置读成规范形状的函数。只依赖标准库和只含常量的 ``task_constants``：
``shared_types`` 在导入时用到它（配置段模型的校验器），``web_ui_routes/notification.py`` 也要用，
那个文件加载时不能拖入 ``server_config`` 和 pydantic（R20.10，Web UI 冷启动）。

**重调提示语**（``resubmit_followups`` + ``resubmit_mode``）。没人回答的轮数是在 MCP 进程里数的
（``server_feedback._UNANSWERED_STREAK``）：一个 MCP 进程对应一个 AI 会话，Web UI 进程可以同时
服务好几个。第 1 轮用 ``resubmit_prompt``，第 2 轮起用 ``resubmit_followups`` 里的句子：

* ``escalate``（默认）：按顺序用完，最后一句一直用下去——越催越直白，不会绕回头；
* ``rotate``：``resubmit_prompt`` 和后续句子轮流，用完最后一句再回到第一句。

``resubmit_followups`` 为空（默认）时每一轮都是 ``resubmit_prompt``，和加入本模块之前逐字相同。
有人回答（任何不是倒计时代答的答案）就从头数。

**后缀预设**（``prompt_suffix_presets``）。一张表，每项可以带 ``phase``（任务的 ``loop_phase``）
和 ``label``（任务的 ``header_label``）两个条件，外加一个 ``suffix``：任务的两个值都符合一项的
条件（没写的条件不限）时，这一项的 ``suffix`` 代替 ``prompt_suffix``；从上到下，第一项符合的算数；
一项也不符合就还是 ``prompt_suffix``。比较时去掉首尾空白、不分大小写，长度按任务那边的上限截断
（任务的 ``loop_phase`` 最多 32 个字符、``header_label`` 最多 16 个，条件写得更长也能匹配）。
``suffix`` 是空串表示"这种任务不加后缀"。

为什么是"一张表"而不是"阶段 → 后缀"的映射：配置引擎写回文件时会把嵌套的表按键合并，从映射里
删掉一项，下次读文件它又回来了；整张替换的只有列表和表数组。
"""

from __future__ import annotations

from collections.abc import Callable, Mapping, Sequence
from typing import Any, Final

from ai_intervention_agent.task_constants import (
    HEADER_LABEL_MAX_LENGTH,
    LOOP_LABEL_MAX_LENGTH,
)

RESUBMIT_MODE_ESCALATE: Final = "escalate"
RESUBMIT_MODE_ROTATE: Final = "rotate"
RESUBMIT_MODES: Final[tuple[str, ...]] = (RESUBMIT_MODE_ESCALATE, RESUBMIT_MODE_ROTATE)
RESUBMIT_MODE_DEFAULT: Final = RESUBMIT_MODE_ESCALATE

RESUBMIT_FOLLOWUPS_MAX: Final = 20
"""``resubmit_followups`` 最多几句；再多的没有意义：没人回答二十几次，人已经不在了。"""

SUFFIX_PRESETS_MAX: Final = 20
"""``prompt_suffix_presets`` 最多几项。"""

PROMPT_TEXT_MAX_LENGTH: Final = 100_000
"""一句提示语最多多少字符；与 ``server_config.PROMPT_MAX_LENGTH`` 是同一个数（有测试盯着）。"""

SUFFIX_PRESET_KEYS: Final[tuple[str, ...]] = ("phase", "label", "suffix")


def normalize_resubmit_mode(value: Any) -> str:
    """``resubmit_mode`` 的规范写法：``escalate`` 或 ``rotate``；不认识的值（含大小写、空白）都按默认。"""
    if isinstance(value, str):
        word = value.strip().lower()
        if word in RESUBMIT_MODES:
            return word
    return RESUBMIT_MODE_DEFAULT


def normalize_resubmit_followups(value: Any) -> list[str]:
    """把 ``resubmit_followups`` 读成句子的列表：空白句子丢掉，其余原样（不去空白），最多 20 句。

    一个字符串当作只有一句的列表；不是字符串也不是列表的值当作没有。每句按
    ``PROMPT_TEXT_MAX_LENGTH`` 截断。
    """
    if isinstance(value, str):
        value = [value]
    if not isinstance(value, (list, tuple)):
        return []
    sentences: list[str] = []
    for item in value:
        if not isinstance(item, str) or not item.strip():
            continue
        sentences.append(item[:PROMPT_TEXT_MAX_LENGTH])
        if len(sentences) >= RESUBMIT_FOLLOWUPS_MAX:
            break
    return sentences


def _condition(value: Any, max_length: int) -> str:
    """一个条件的存储写法：去首尾空白，按码点截到任务那边的上限；不是字符串就是"不限"。"""
    return value.strip()[:max_length] if isinstance(value, str) else ""


def normalize_suffix_presets(value: Any) -> list[dict[str, str]]:
    """把 ``prompt_suffix_presets`` 读成 ``{"phase", "label", "suffix"}`` 三个字符串的字典列表。

    不是表的项丢掉；``phase``、``label``、``suffix`` 三项全空的也丢掉（没有条件又没有内容，
    留着只会让编辑器里一行空白行吞掉默认后缀）；``suffix`` 不是字符串按空串，原样保留不去空白
    （后缀常以换行开头），按 ``PROMPT_TEXT_MAX_LENGTH`` 截断；最多 20 项。一张单独的表当作只有一项
    的列表。
    """
    if isinstance(value, Mapping):
        value = [value]
    if not isinstance(value, (list, tuple)):
        return []
    presets: list[dict[str, str]] = []
    for item in value:
        if not isinstance(item, Mapping):
            continue
        suffix = item.get("suffix")
        preset = {
            "phase": _condition(item.get("phase"), LOOP_LABEL_MAX_LENGTH),
            "label": _condition(item.get("label"), HEADER_LABEL_MAX_LENGTH),
            "suffix": suffix[:PROMPT_TEXT_MAX_LENGTH]
            if isinstance(suffix, str)
            else "",
        }
        if not any(preset.values()):
            continue
        presets.append(preset)
        if len(presets) >= SUFFIX_PRESETS_MAX:
            break
    return presets


def _readable_followups(value: Any) -> bool:
    return isinstance(value, list) and all(isinstance(item, str) for item in value)


def _readable_mode(value: Any) -> bool:
    return isinstance(value, str) and (
        not value.strip() or value.strip().lower() in RESUBMIT_MODES
    )


def _readable_presets(value: Any) -> bool:
    return isinstance(value, list) and all(
        isinstance(item, Mapping)
        and all(
            item.get(key) is None or isinstance(item.get(key), str)
            for key in SUFFIX_PRESET_KEYS
        )
        for item in value
    )


# 三个设置各自的"读得出来"判断；用元组而不是字典：这是常量表，不是会被改动的状态。
_READERS: Final[tuple[tuple[str, Callable[[Any], bool]], ...]] = (
    ("resubmit_followups", _readable_followups),
    ("resubmit_mode", _readable_mode),
    ("prompt_suffix_presets", _readable_presets),
)


def unusable_fields(values: Mapping[str, Any]) -> list[str]:
    """``values`` 里 REST 调用方给了、却读不出来的设置名（R1100；``None`` 算没给）。

    配置文件里写错的值回到默认（``normalize_*``，R791：一处笔误不能让整段配置失效）；REST 调用方
    则拿到 400 ``invalid_value`` 和字段名，而不是一次静默的"成功"：``"rotat"`` 存成 ``escalate``
    之后，调用方只会奇怪为什么没有轮换（与 ``bark_options.unusable_option_fields`` 同理）。

    读不出来的意思：``resubmit_followups`` 不是字符串列表；``resubmit_mode`` 不是字符串，或者是
    ``escalate`` 和 ``rotate`` 之外的字（大小写和两端空白不算，空白字符串是"没设"）；
    ``prompt_suffix_presets`` 不是列表，或列表里有不是表的项，或表里 ``phase``、``label``、``suffix``
    有不是字符串的。表里其他的键被丢掉，不算错。不是这三个设置的名字不归这里管，一律放行。
    """
    return [
        name
        for name, readable in _READERS
        if values.get(name) is not None and not readable(values[name])
    ]


def pick_resubmit_prompt(
    attempt: int, first: str, followups: Sequence[str], mode: str
) -> str:
    """第 ``attempt`` 轮（从 1 数起）没人回答时 AI 读到的那句；``first`` 是第 1 轮的那句。"""
    if attempt <= 1 or not followups:
        return first
    if mode == RESUBMIT_MODE_ROTATE:
        # 第 2 轮是 followups[0]，用完最后一句后回到 first：周期是 len(followups) + 1。
        position = (attempt - 1) % (len(followups) + 1)
        return first if position == 0 else followups[position - 1]
    return followups[min(attempt - 2, len(followups) - 1)]


def _match_key(value: Any, max_length: int) -> str:
    """比较用的写法：去首尾空白、按码点截到上限、不分大小写；不是字符串就是空串。"""
    return value.strip()[:max_length].casefold() if isinstance(value, str) else ""


def pick_prompt_suffix(
    default: str,
    presets: Sequence[Mapping[str, str]],
    phase: Any,
    label: Any,
) -> str:
    """任务的 ``loop_phase``（``phase``）和 ``header_label``（``label``）该配的后缀。

    从上到下找第一项条件都符合的预设，用它的 ``suffix``；没有符合的就是 ``default``。
    条件是空的不限；任务没有的值（``None``）只符合不限的条件。
    """
    if not presets:
        return default
    task_phase = _match_key(phase, LOOP_LABEL_MAX_LENGTH)
    task_label = _match_key(label, HEADER_LABEL_MAX_LENGTH)
    for preset in presets:
        wanted_phase = _match_key(preset.get("phase"), LOOP_LABEL_MAX_LENGTH)
        wanted_label = _match_key(preset.get("label"), HEADER_LABEL_MAX_LENGTH)
        if wanted_phase and wanted_phase != task_phase:
            continue
        if wanted_label and wanted_label != task_label:
            continue
        suffix = preset.get("suffix")
        return suffix if isinstance(suffix, str) else ""
    return default
