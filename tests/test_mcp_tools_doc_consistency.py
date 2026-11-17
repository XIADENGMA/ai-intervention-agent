r"""``docs/mcp_tools{,.zh-CN}.md`` 中加粗的 ``MAX_*`` 数字须与 ``server_config`` 一致。

断言 ``**<N>**`` 子串出现；改常量须同步改两份文档。
"""

from __future__ import annotations

import asyncio
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

import ai_intervention_agent.server as server
from ai_intervention_agent.server import mcp
from ai_intervention_agent.server_config import MAX_MESSAGE_LENGTH, MAX_OPTION_LENGTH
from ai_intervention_agent.task_constants import (
    LOOP_ID_MAX_LENGTH,
    LOOP_LABEL_MAX_LENGTH,
    LOOP_TEXT_MAX_LENGTH,
)
from ai_intervention_agent.task_queue import (
    HEADER_LABEL_MAX_LENGTH,
    PLACEHOLDER_MAX_LENGTH,
)

DOC_PATHS = (
    REPO_ROOT / "docs" / "mcp_tools.md",
    REPO_ROOT / "docs" / "mcp_tools.zh-CN.md",
)


class TestMcpToolsDocLimitsMatchCode(unittest.TestCase):
    """``docs/mcp_tools*.md`` 必须出现当前的 MAX_* 数字（项目惯例：``**<N>**`` 加粗）。"""

    def test_docs_mention_max_message_length(self) -> None:
        token = f"**{MAX_MESSAGE_LENGTH}**"
        for path in DOC_PATHS:
            self.assertTrue(path.exists(), f"missing doc: {path}")
            text = path.read_text(encoding="utf-8")
            self.assertIn(
                token,
                text,
                f"{path.relative_to(REPO_ROOT)}: missing **{MAX_MESSAGE_LENGTH}** "
                f"reference (server_config.MAX_MESSAGE_LENGTH = "
                f"{MAX_MESSAGE_LENGTH}). Update doc or update the constant.",
            )

    def test_docs_mention_max_option_length(self) -> None:
        token = f"**{MAX_OPTION_LENGTH}**"
        for path in DOC_PATHS:
            self.assertTrue(path.exists(), f"missing doc: {path}")
            text = path.read_text(encoding="utf-8")
            self.assertIn(
                token,
                text,
                f"{path.relative_to(REPO_ROOT)}: missing **{MAX_OPTION_LENGTH}** "
                f"reference (server_config.MAX_OPTION_LENGTH = "
                f"{MAX_OPTION_LENGTH}). Update doc or update the constant.",
            )

    def test_no_other_4_or_5_digit_length_constants_lurking(self) -> None:
        r"""Sanity 守门：docs 里不应该出现非 MAX_MESSAGE_LENGTH 的 5 位长度数字。

        如果未来有人加 ``**12345**`` 这样的别的硬编码长度限制（误以为这是
        新约定），这个测试可以在 review 阶段暴露：列出所有形如 ``**N**``
        的 4-5 位整数 token，要求每一个都在 ``ALLOWED`` 白名单里（且
        白名单只列出确知合法的 server_config 常量）。
        """
        import re

        # 文档里允许加粗的长度类整数（须与 server_config / task 常量一致）。
        allowed = {
            str(MAX_MESSAGE_LENGTH),  # 1000000
            str(MAX_OPTION_LENGTH),  # 10000
            "240",  # frontend_countdown 默认值
            "3600",  # frontend_countdown 上限
            "7200",  # backend_max_wait 上限
            "10",  # frontend / backend 下限
            # Agent-mode 字段长度上限（task_queue）
            str(HEADER_LABEL_MAX_LENGTH),  # 16: header_label chip 最长字符数
            str(PLACEHOLDER_MAX_LENGTH),  # 200: feedback_placeholder 最长字符数
            # Loop 相关字段长度上限（task_constants）
            str(LOOP_ID_MAX_LENGTH),  # 64: loop_id 最长字符数
            str(LOOP_TEXT_MAX_LENGTH),  # 500: loop_objective / success_criteria
            str(LOOP_LABEL_MAX_LENGTH),  # 32: loop_phase / iteration_label
        }
        # 匹配 2–7 位加粗整数（覆盖 MAX_MESSAGE_LENGTH=1_000_000）
        bold_int_re = re.compile(r"\*\*(\d{2,7})\*\*")
        for path in DOC_PATHS:
            text = path.read_text(encoding="utf-8")
            unexpected = [m for m in bold_int_re.findall(text) if m not in allowed]
            self.assertFalse(
                unexpected,
                f"{path.relative_to(REPO_ROOT)}: bold integer tokens not in the "
                f"sync'd-with-code whitelist: {sorted(set(unexpected))}. "
                f"Either add the constant to server_config / shared_types and "
                f"extend ALLOWED here, or remove the magic number from the doc.",
            )


class TestMcpToolsDocMetadataMatchesCode(unittest.TestCase):
    """FastMCP 工具元数据变更时，LLM-facing docs 必须同步。"""

    def test_docs_mention_interactive_feedback_tags(self) -> None:
        tool = asyncio.run(mcp.get_tool("interactive_feedback"))
        tags = getattr(tool, "tags", set())
        self.assertEqual(tags, {"human-in-the-loop", "feedback", "approval"})

        for path in DOC_PATHS:
            text = path.read_text(encoding="utf-8")
            for tag in sorted(tags):
                self.assertIn(
                    tag,
                    text,
                    f"{path.relative_to(REPO_ROOT)}: missing FastMCP tag {tag!r}",
                )

    def test_docs_explain_no_fastmcp_decorator_timeout(self) -> None:
        tool = asyncio.run(mcp.get_tool("interactive_feedback"))
        self.assertIsNone(getattr(tool, "timeout", None))

        for path in DOC_PATHS:
            text = path.read_text(encoding="utf-8")
            self.assertIn("FastMCP", text)
            self.assertIn("timeout", text)

    def test_docs_mention_tool_level_version(self) -> None:
        tool = asyncio.run(mcp.get_tool("interactive_feedback"))
        self.assertEqual(
            getattr(tool, "version", None), server._resolve_server_version()
        )

        for path in DOC_PATHS:
            text = path.read_text(encoding="utf-8")
            self.assertIn("version", text)


if __name__ == "__main__":
    unittest.main()
