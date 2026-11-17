"""``predefined_options`` 只支持 ``list[dict]``（推荐）与 ``list[str]``；无并行 ``predefined_options_defaults`` 数组。

``interactive_feedback`` 签名不含 ``predefined_options_defaults``；description 推荐 dict 形态；``validate_input_with_defaults`` 稳定解析 dict 与别名。
"""

from __future__ import annotations

import inspect
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

import ai_intervention_agent.server_config as server_config
import ai_intervention_agent.server_feedback as server_feedback


class TestPredefinedOptionsDefaultsParamRemoved(unittest.TestCase):
    """``interactive_feedback`` 签名不含 ``predefined_options_defaults``。"""

    def setUp(self) -> None:
        self.sig = inspect.signature(server_feedback.interactive_feedback)

    def test_param_no_longer_in_signature(self) -> None:
        self.assertNotIn(
            "predefined_options_defaults",
            self.sig.parameters,
            "已移除 predefined_options_defaults 顶层参数；如再次出现"
            "意味着『功能去重』被 revert，请改用 list[dict] 形态",
        )

    def test_predefined_options_still_in_signature(self) -> None:
        self.assertIn(
            "predefined_options",
            self.sig.parameters,
            "predefined_options 主参数必须保留（list[str] / list[dict] 两形态）",
        )


class TestDescriptionRecommendsDictForm(unittest.TestCase):
    """``predefined_options`` description 必须主动推荐 list[dict] 形态。"""

    def setUp(self) -> None:
        from pydantic.fields import FieldInfo

        self.sig = inspect.signature(server_feedback.interactive_feedback)
        param = self.sig.parameters["predefined_options"]
        self.desc = (
            param.default.description if isinstance(param.default, FieldInfo) else ""
        )
        self.assertTrue(self.desc, "predefined_options 必须有非空 description")

    def test_mentions_list_str_form(self) -> None:
        """list[str] 形态是简洁回退路径，必须保留在 description 里。"""
        self.assertIn(
            "list[str]",
            self.desc,
            "description 必须告诉 LLM 还有 list[str] 这种简洁形态可用",
        )

    def test_mentions_dict_label_default_form(self) -> None:
        """list[dict] 形态是 RECOMMENDED 写法；label/default 字段必须出现。"""
        self.assertIn(
            "label",
            self.desc,
            "description 必须告诉 LLM dict 形态里有 label 字段",
        )
        self.assertIn(
            "default",
            self.desc,
            "description 必须告诉 LLM dict 形态里有 default 字段（推荐项标记）",
        )

    def test_actively_recommends_dict_form(self) -> None:
        """description 必须主动告诉 LLM dict 形态是 RECOMMENDED，不能两形态平等。"""
        # 强调"RECOMMENDED"或类似积极引导词；锁住"积极推荐 dict 形态"的契约
        recommend_markers = ("RECOMMENDED", "PREFER", "recommend")
        hit = any(marker in self.desc for marker in recommend_markers)
        self.assertTrue(
            hit,
            "description 应当主动推荐 list[dict] 形态（出现 RECOMMENDED/PREFER 等关键词），"
            f"实际 description: {self.desc[:200]}",
        )

    def test_does_not_recommend_inline_text_prefix_trick(self) -> None:
        """description 应主动告诉 LLM 不要再用 ``[Recommended] ...`` 文本 hack。"""
        # 历史 description 里写过 ``mark it (e.g. '[Recommended] ...')``，
        # 这条「积极推荐文本前缀」的话术必须撤掉，否则 LLM 看到后会优先
        # 用最显眼的方案，绕过真正的 default-checked 能力
        self.assertNotIn(
            "[Recommended]",
            self.desc,
            "description 不应再积极推荐 [Recommended] 文本前缀 hack；"
            "应改为推荐 dict 形态的 default 字段",
        )

    def test_mentions_removal_of_parallel_array_shape(self) -> None:
        """description 应说明并行数组形态已移除。"""
        self.assertIn(
            "removed",
            self.desc,
            "description 应明确说明 predefined_options_defaults 并行数组形态已移除",
        )


class TestDictFormSemantics(unittest.TestCase):
    """``validate_input_with_defaults`` 对 dict 形态的解析保持稳定。"""

    def test_dict_form_canonical_three_items(self) -> None:
        """完整 dict 形态：(label, default) pair 正确提取。"""
        items = [
            {"label": "Rebase", "default": True},
            {"label": "Merge", "default": False},
            {"label": "Defer", "default": False},
        ]
        _, options, defaults = server_config.validate_input_with_defaults(
            "Choose strategy", items
        )
        self.assertEqual(options, ["Rebase", "Merge", "Defer"])
        self.assertEqual(defaults, [True, False, False])

    def test_dict_form_field_aliases_label(self) -> None:
        """label 字段的 alias（text / value）必须被识别，避免 LLM 改写 key 时被 drop。"""
        # 用 text alias
        _, options, _ = server_config.validate_input_with_defaults(
            "x", [{"text": "Alpha", "default": True}]
        )
        self.assertEqual(options, ["Alpha"])
        # 用 value alias
        _, options2, _ = server_config.validate_input_with_defaults(
            "x", [{"value": "Beta"}]
        )
        self.assertEqual(options2, ["Beta"])

    def test_dict_form_field_aliases_default(self) -> None:
        """default 字段的 alias（selected / checked）必须被识别。"""
        items = [
            {"label": "A", "selected": True},
            {"label": "B", "checked": True},
            {"label": "C", "default": True},
        ]
        _, _, defaults = server_config.validate_input_with_defaults("x", items)
        self.assertEqual(defaults, [True, True, True])

    def test_mixed_string_and_dict_items(self) -> None:
        """混合形态（list 里同时有 str 和 dict）应当被正确归一化。"""
        items = [
            {"label": "Rebase", "default": True},
            "Merge",
            "Defer",
        ]
        _, options, defaults = server_config.validate_input_with_defaults("x", items)
        self.assertEqual(options, ["Rebase", "Merge", "Defer"])
        self.assertEqual(
            defaults,
            [True, False, False],
            "纯 string 项默认 False，dict 项保留显式 default",
        )

    def test_truthy_aliases_for_default_field(self) -> None:
        """default 字段接受 truthy/falsy 字符串别名（case-insensitive, trimmed）。"""
        items = [
            {"label": "A", "default": "yes"},
            {"label": "B", "default": "true"},
            {"label": "C", "default": 1},
            {"label": "D", "default": "selected"},
            {"label": "E", "default": "no"},
            {"label": "F", "default": 0},
            {"label": "G", "default": None},
        ]
        _, _, defaults = server_config.validate_input_with_defaults("x", items)
        self.assertEqual(
            defaults,
            [True, True, True, True, False, False, False],
            "_normalize_option_default 必须把 truthy 别名都归一化到 True，"
            "其它（含 None/0/'no'）归到 False",
        )


class TestListStrFormSemantics(unittest.TestCase):
    """list[str] 形态（简洁形态）的解析必须保持稳定。"""

    def test_list_str_form_all_defaults_false(self) -> None:
        """纯 list[str]：所有 option 的 default 必须是 False。"""
        _, options, defaults = server_config.validate_input_with_defaults(
            "x", ["Rebase", "Merge", "Defer"]
        )
        self.assertEqual(options, ["Rebase", "Merge", "Defer"])
        self.assertEqual(defaults, [False, False, False])

    def test_empty_list_returns_empty(self) -> None:
        _, options, defaults = server_config.validate_input_with_defaults("x", [])
        self.assertEqual(options, [])
        self.assertEqual(defaults, [])

    def test_none_returns_empty(self) -> None:
        _, options, defaults = server_config.validate_input_with_defaults("x", None)
        self.assertEqual(options, [])
        self.assertEqual(defaults, [])


if __name__ == "__main__":
    unittest.main()
