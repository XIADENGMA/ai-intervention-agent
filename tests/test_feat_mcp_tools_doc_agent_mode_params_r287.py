"""Agent-mode 参数须在 ``mcp_tools.md`` 与中文版完整文档化。

``header_label``、``feedback_placeholder``、``predefined_options`` 各有小节
与综合示例；长度上限与 schema 一致。不对 ``co_varnames`` 做空转检查，
以 ``tools/list`` schema 为准（见 ``test_docs_match_tool_surface_r804``）。
"""

from __future__ import annotations

import asyncio
import re
import unittest
from pathlib import Path

from ai_intervention_agent.server import mcp

REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS_EN = REPO_ROOT / "docs" / "mcp_tools.md"
DOCS_ZH = REPO_ROOT / "docs" / "mcp_tools.zh-CN.md"

# Agent-mode 专用参数（必须在 docs 的该小节里文档化）
AGENT_MODE_PARAMS = [
    "header_label",
    "feedback_placeholder",
]

# 综合示例要组合的参数：专用参数 + 上一节已文档化的 predefined_options
EXAMPLE_PARAMS = [*AGENT_MODE_PARAMS, "predefined_options"]


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


class TestEnDocAgentModeParams(unittest.TestCase):
    """``docs/mcp_tools.md`` 必须有 Agent-mode section + 参数 + 示例。"""

    def setUp(self) -> None:
        self.source = _read(DOCS_EN)

    def test_agent_mode_section_heading_present(self) -> None:
        """必须有 ``#### Agent-mode parameters`` heading (h4)。"""
        self.assertRegex(
            self.source,
            r"####\s+Agent-mode parameters",
            "docs/mcp_tools.md must contain a `#### Agent-mode parameters` "
            "h4 section to document the Agent-mode optional parameters "
            "(header_label, feedback_placeholder)",
        )

    def test_all_agent_mode_params_documented(self) -> None:
        """Agent-mode 参数必须都出现在 docs 中（不只是 description，
        要求每个参数有自己的 markdown bullet 文档块）。"""
        # 提取 Agent-mode parameters section body
        match = re.search(
            r"####\s+Agent-mode parameters[^#]+?(?=^#### )",
            self.source,
            re.MULTILINE | re.DOTALL,
        )
        self.assertIsNotNone(
            match,
            "Failed to locate Agent-mode parameters section body in docs/mcp_tools.md",
        )
        assert match is not None
        body = match.group(0)
        for param in AGENT_MODE_PARAMS:
            self.assertIn(
                param,
                body,
                f"docs/mcp_tools.md Agent-mode parameters section must document "
                f"`{param}` (one of the Agent-mode optional parameters)",
            )

    def test_agent_mode_example_section_present(self) -> None:
        """必须有 ``#### Agent-mode example`` heading 展示综合调用。"""
        self.assertRegex(
            self.source,
            r"####\s+Agent-mode example",
            "docs/mcp_tools.md must contain a `#### Agent-mode example` h4 "
            "section showing a real-world composition of the Agent-mode "
            "parameters in a single call",
        )

    def test_agent_mode_example_uses_all_agent_mode_params(self) -> None:
        """Example section 必须实际组合这些参数（避免 docs 写了 section
        但 example 漏调 1-2 个参数的退化）。"""
        match = re.search(
            r"####\s+Agent-mode example.*",
            self.source,
            re.MULTILINE | re.DOTALL,
        )
        self.assertIsNotNone(match)
        assert match is not None
        body = match.group(0)
        for param in EXAMPLE_PARAMS:
            self.assertIn(
                param,
                body,
                f"docs/mcp_tools.md Agent-mode example section must invoke "
                f"`{param}=...` (showing how the agent combines the Agent-mode "
                f"parameters in one call)",
            )

    def test_borrowed_from_gemini_cli_credit_present(self) -> None:
        """必须保留 gemini-cli 借鉴致谢（mining-3 原始来源）。"""
        self.assertIn(
            "gemini-cli",
            self.source,
            "docs/mcp_tools.md should credit `gemini-cli ask_user` schema "
            "as the borrow source for Agent-mode params "
            "(header_label, feedback_placeholder)",
        )


class TestZhDocAgentModeParams(unittest.TestCase):
    """``docs/mcp_tools.zh-CN.md`` 必须有等价的中文 Agent-mode section。"""

    def setUp(self) -> None:
        self.source = _read(DOCS_ZH)

    def test_agent_mode_section_heading_present(self) -> None:
        """必须有 ``#### Agent 模式专用参数`` heading。"""
        self.assertRegex(
            self.source,
            r"####\s+Agent 模式专用参数",
            "docs/mcp_tools.zh-CN.md must contain a `#### Agent 模式专用参数` "
            "h4 section to document the Agent-mode optional parameters",
        )

    def test_all_agent_mode_params_documented(self) -> None:
        """Agent-mode 参数必须都出现在中文 docs section 中。"""
        match = re.search(
            r"####\s+Agent 模式专用参数[^#]+?(?=^#### )",
            self.source,
            re.MULTILINE | re.DOTALL,
        )
        self.assertIsNotNone(
            match,
            "Failed to locate Agent 模式专用参数 section body in docs/mcp_tools.zh-CN.md",
        )
        assert match is not None
        body = match.group(0)
        for param in AGENT_MODE_PARAMS:
            self.assertIn(
                param,
                body,
                f"docs/mcp_tools.zh-CN.md Agent 模式 section must document `{param}`",
            )

    def test_agent_mode_example_section_present(self) -> None:
        """必须有 ``#### Agent 模式示例`` heading。"""
        self.assertRegex(
            self.source,
            r"####\s+Agent 模式示例",
            "docs/mcp_tools.zh-CN.md must contain a `#### Agent 模式示例` h4 "
            "section showing a real-world composition of the Agent-mode "
            "parameters",
        )

    def test_agent_mode_example_uses_all_agent_mode_params(self) -> None:
        """中文 example section 必须实际组合这些参数。"""
        match = re.search(
            r"####\s+Agent 模式示例.*",
            self.source,
            re.MULTILINE | re.DOTALL,
        )
        self.assertIsNotNone(match)
        assert match is not None
        body = match.group(0)
        for param in EXAMPLE_PARAMS:
            self.assertIn(
                param,
                body,
                f"docs/mcp_tools.zh-CN.md Agent 模式示例 section must invoke "
                f"`{param}=...`",
            )


class TestBilingualDocsParity(unittest.TestCase):
    """双语 docs 的 Agent-mode section 必须 1:1 对应（防 i18n 漂移）。"""

    def setUp(self) -> None:
        self.en = _read(DOCS_EN)
        self.zh = _read(DOCS_ZH)

    def test_max_length_constants_consistent(self) -> None:
        """文档中提到的 max-length 上限两端必须一致（16 / 200）。"""
        # header_label max 16
        en_h = re.findall(
            r"header_label[^.]*max\s+(?:\*\*)?(\d+)(?:\*\*)?\s+chars?", self.en
        )
        zh_h = re.findall(r"header_label[^。]*\*\*最长\s+(\d+)\s+字符\*\*", self.zh)
        self.assertGreater(
            len(en_h),
            0,
            "docs/mcp_tools.md must specify header_label max length explicitly "
            "(e.g. 'max **16** chars')",
        )
        self.assertGreater(
            len(zh_h),
            0,
            "docs/mcp_tools.zh-CN.md must specify header_label max length explicitly "
            "(e.g. '**最长 16 字符**')",
        )
        self.assertEqual(
            en_h[0],
            zh_h[0],
            f"header_label max length disagrees between en ({en_h[0]}) "
            f"and zh-CN ({zh_h[0]}) docs",
        )
        self.assertEqual(int(en_h[0]), 16, "header_label max length must be 16")

        # feedback_placeholder max 200
        en_p = re.findall(
            r"feedback_placeholder[^.]*max\s+(?:\*\*)?(\d+)(?:\*\*)?\s+chars?",
            self.en,
        )
        zh_p = re.findall(
            r"feedback_placeholder[^。]*\*\*最长\s+(\d+)\s+字符\*\*", self.zh
        )
        self.assertGreater(len(en_p), 0)
        self.assertGreater(len(zh_p), 0)
        self.assertEqual(en_p[0], zh_p[0])
        self.assertEqual(
            int(en_p[0]), 200, "feedback_placeholder max length must be 200"
        )


class TestSourceTruthConsistency(unittest.TestCase):
    """文档列出的参数须在 ``tools/list`` schema 中为 ``interactive_feedback`` 的实参。"""

    def test_all_documented_params_exist_in_the_tool_schema(self) -> None:
        tool = asyncio.run(mcp.get_tool("interactive_feedback"))
        assert tool is not None, "interactive_feedback is not registered on the server"
        properties = tool.parameters["properties"]
        for param in EXAMPLE_PARAMS:
            self.assertIn(
                param,
                properties,
                f"docs claim `{param}` is an interactive_feedback parameter "
                f"but the tool schema does not list it "
                f"({sorted(properties)}). Either the parameter was renamed "
                f"or the docs are stale.",
            )
        self.assertIs(
            tool.parameters.get("additionalProperties"),
            False,
            "a name outside the schema must be an error, not silently ignored",
        )


if __name__ == "__main__":
    unittest.main()
