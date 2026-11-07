"""R973 回归护栏：交给 AI 的回答里，用户勾选的选项每行一个。

背景：``parse_structured_response`` 把勾选的选项写成 ``选择的选项: A, B``。选项是 AI 自己写的句子，
本身常带 ``, ``（“好的，按方案 A 来”“A, B 都要”）；两个这样的选项连起来，AI 分不出用户勾了几个、
勾了哪几个。按用户的决定（6A），现在写成一行一个、以 ``- `` 开头；选项里的换行缩进两格，续行即使
以 ``- `` 开头也不会被当成另一个选项。``web_ui.py`` 单独运行时打印的结果用同一个格式。
"""

from __future__ import annotations

import unittest

from ai_intervention_agent.server_config import parse_structured_response


def _text(data: dict) -> str:
    from mcp.types import TextContent

    block = parse_structured_response(data)[-1]
    assert isinstance(block, TextContent)
    return block.text


class TestOptionsAreOnePerLine(unittest.TestCase):
    def test_options_with_commas_stay_apart(self) -> None:
        text = _text({"selected_options": ["A, B 都要", "好的，按方案 C 来", "D"]})
        self.assertIn("选择的选项:\n- A, B 都要\n- 好的，按方案 C 来\n- D", text)

    def test_the_order_is_the_order_ticked(self) -> None:
        text = _text({"selected_options": ["second", "first"]})
        self.assertLess(text.index("- second"), text.index("- first"))

    def test_a_line_break_inside_an_option_is_indented(self) -> None:
        text = _text({"selected_options": ["line one\n- looks like a bullet", "next"]})
        self.assertIn("- line one\n  - looks like a bullet\n- next", text)


class TestTheRestOfTheReplyIsUnchanged(unittest.TestCase):
    def test_text_and_options_keep_their_order_and_labels(self) -> None:
        text = _text({"user_input": "hello", "selected_options": ["A"]})
        self.assertTrue(text.startswith("选择的选项:\n- A\n\n用户输入: hello"), text)

    def test_nothing_given_is_still_said(self) -> None:
        self.assertIn("用户未提供任何内容", _text({}))


class TestTheStandaloneRunPrintsTheSameWay(unittest.TestCase):
    def test_web_ui_uses_the_same_helper(self) -> None:
        from pathlib import Path

        source = (
            Path(__file__).resolve().parents[1]
            / "src"
            / "ai_intervention_agent"
            / "web_ui.py"
        ).read_text("utf-8")
        self.assertIn('print("选择的选项:\\n" + _options_one_per_line(', source)
        self.assertNotIn("', '.join(selected_options)", source)


if __name__ == "__main__":
    unittest.main()
