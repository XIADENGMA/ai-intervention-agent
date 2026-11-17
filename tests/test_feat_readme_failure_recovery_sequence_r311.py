"""``docs/architecture`` 双语页须有 failure/recovery 时序图小节。

锁住 H3 标题、共 2 个 ``sequenceDiagram``、failure 图含 Agent/AIIA/UI/Human（无 MCP）、
三个边界词 auto-resubmit / SSE / typing-hold，以及双语 parity。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
# README 结构重构后 Agent / Glass 深水内容（含本守卫锁定的 failure &
# recovery sequence diagram）整体迁移到 docs/architecture{,.zh-CN}.md。
README_EN = REPO_ROOT / "docs" / "architecture.md"
README_ZH = REPO_ROOT / "docs" / "architecture.zh-CN.md"

# failure 时序图的 4 个 participant（不含 MCP）
R311_FAILURE_PARTICIPANTS = ["Agent", "AIIA", "UI", "Human"]

# 3 个边界场景关键词 — 英文版用文本关键词
R311_BOUNDARY_KEYWORDS_EN = [
    "auto-resubmit",
    "SSE",
    # 第三边界场景：typing-hold（输入延长倒计时）
    "typing-hold",
]

# 3 个边界场景关键词 — 中文版用语言对应词 + 协议缩写
R311_BOUNDARY_KEYWORDS_ZH = [
    "auto-resubmit",  # 跨语言 endpoint 名称，中英文 mermaid 都保留
    "SSE",  # 同上，协议缩写
    "typing-hold",  # 第三边界场景（中英同词）
]


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


class TestEnReadmeFailureRecoverySection(unittest.TestCase):
    """README.md 必须有 ``### Failure & recovery flows`` H3 section。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(README_EN)

    def test_failure_recovery_h3_exists(self) -> None:
        """英文 architecture 页须有 ``### Failure & recovery flows`` H3。"""
        self.assertIn(
            "### Failure & recovery flows",
            self.src,
            "README.md 需要 H3 ``### Failure & recovery flows``",
        )

    def test_failure_recovery_under_agent_glass_h2(self) -> None:
        """failure 小节须在 ``## Agent / Glass mode workflow`` H2 之下。"""
        agent_h2_idx = self.src.find("## Agent / Glass mode workflow")
        failure_h3_idx = self.src.find("### Failure & recovery flows")
        self.assertGreater(
            agent_h2_idx, -1, "H2 ``## Agent / Glass mode workflow`` 应存在"
        )
        self.assertGreater(
            failure_h3_idx,
            agent_h2_idx,
            "failure H3 必须在 Agent / Glass H2 之后 (同 H2 之内)",
        )

    def test_two_sequence_diagrams_total(self) -> None:
        """英文页共 2 个 ``sequenceDiagram``（happy + failure）。"""
        count = len(re.findall(r"sequenceDiagram", self.src))
        self.assertEqual(
            count,
            2,
            f"README.md 应有 2 个 sequenceDiagram, 实际 {count}",
        )

    def test_r311_sequence_has_4_participants(self) -> None:
        """failure 图须含 4 个 participant (Agent/AIIA/UI/Human)。"""
        # failure 小节后第一个 mermaid block
        failure_h3_idx = self.src.find("### Failure & recovery flows")
        block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.src[failure_h3_idx:],
        )
        self.assertIsNotNone(block_match, "未找到 failure mermaid block")
        assert block_match is not None
        block = block_match.group(0)
        for p in R311_FAILURE_PARTICIPANTS:
            with self.subTest(participant=p):
                self.assertIn(
                    f"participant {p}",
                    block,
                    f"failure sequence 必须含 participant {p}",
                )

    def test_r311_sequence_no_mcp_participant(self) -> None:
        """failure 图不含 MCP participant。"""
        failure_h3_idx = self.src.find("### Failure & recovery flows")
        block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.src[failure_h3_idx:],
        )
        self.assertIsNotNone(block_match)
        assert block_match is not None
        block = block_match.group(0)
        self.assertNotIn(
            "participant MCP",
            block,
            "failure sequence 不应含 MCP participant (聚焦 backend↔UI↔Human)",
        )

    def test_r311_sequence_has_3_boundary_keywords(self) -> None:
        """failure 图须含 3 个边界场景关键词。"""
        failure_h3_idx = self.src.find("### Failure & recovery flows")
        block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.src[failure_h3_idx:],
        )
        self.assertIsNotNone(block_match)
        assert block_match is not None
        block = block_match.group(0).lower()
        for kw in R311_BOUNDARY_KEYWORDS_EN:
            with self.subTest(keyword=kw):
                self.assertIn(
                    kw.lower(),
                    block,
                    f"failure sequence 必须含关键词 ``{kw}``",
                )

    def test_r311_sequence_has_autonumber(self) -> None:
        """failure 图须使用 ``autonumber``。"""
        failure_h3_idx = self.src.find("### Failure & recovery flows")
        block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.src[failure_h3_idx:],
        )
        self.assertIsNotNone(block_match)
        assert block_match is not None
        block = block_match.group(0)
        self.assertIn(
            "autonumber",
            block,
            "failure sequence 应用 ``autonumber``",
        )

    def test_r311_sequence_has_3_note_over_sections(self) -> None:
        """failure 图须含 3 段带 ①②③ 的 ``Note over``。"""
        failure_h3_idx = self.src.find("### Failure & recovery flows")
        block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.src[failure_h3_idx:],
        )
        self.assertIsNotNone(block_match)
        assert block_match is not None
        block = block_match.group(0)
        count = len(re.findall(r"Note over.*[①②③]", block))
        self.assertEqual(
            count,
            3,
            f"failure sequence 应有 3 个 Note over (①②③), 实际 {count}",
        )


class TestZhReadmeFailureRecoverySection(unittest.TestCase):
    """README.zh-CN.md 必须有 ``### 异常路径 & 恢复流程`` H3 section。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(README_ZH)

    def test_failure_recovery_h3_exists_zh(self) -> None:
        """中文 architecture 页须有 ``### 异常路径 & 恢复流程`` H3。"""
        self.assertIn(
            "### 异常路径 & 恢复流程",
            self.src,
            "README.zh-CN.md 需要 H3 ``### 异常路径 & 恢复流程``",
        )

    def test_failure_recovery_under_agent_glass_h2_zh(self) -> None:
        """failure 小节须在 ``## Agent / Glass 模式工作流`` H2 之下。"""
        agent_h2_idx = self.src.find("## Agent / Glass 模式工作流")
        failure_h3_idx = self.src.find("### 异常路径 & 恢复流程")
        self.assertGreater(
            agent_h2_idx, -1, "H2 ``## Agent / Glass 模式工作流`` 应存在"
        )
        self.assertGreater(
            failure_h3_idx,
            agent_h2_idx,
            "failure H3 必须在 Agent / Glass H2 之后",
        )

    def test_two_sequence_diagrams_total_zh(self) -> None:
        """中文页共 2 个 ``sequenceDiagram``。"""
        count = len(re.findall(r"sequenceDiagram", self.src))
        self.assertEqual(
            count,
            2,
            f"README.zh-CN.md 应有 2 个 sequenceDiagram, 实际 {count}",
        )

    def test_r311_sequence_has_4_participants_zh(self) -> None:
        """中文 failure 图须含 4 个 participant。"""
        failure_h3_idx = self.src.find("### 异常路径 & 恢复流程")
        block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.src[failure_h3_idx:],
        )
        self.assertIsNotNone(block_match, "zh: 未找到 failure mermaid block")
        assert block_match is not None
        block = block_match.group(0)
        for p in R311_FAILURE_PARTICIPANTS:
            with self.subTest(participant=p):
                self.assertIn(
                    f"participant {p}",
                    block,
                    f"zh: failure sequence 必须含 participant {p}",
                )

    def test_r311_sequence_has_3_boundary_keywords_zh(self) -> None:
        """中文 failure 图须含 3 个边界场景关键词。"""
        failure_h3_idx = self.src.find("### 异常路径 & 恢复流程")
        block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.src[failure_h3_idx:],
        )
        self.assertIsNotNone(block_match)
        assert block_match is not None
        block_lower = block_match.group(0).lower()
        block_raw = block_match.group(0)
        # 注意：emoji ❄️ 是大小写无关的（没有 case 概念），用 raw block
        for kw in R311_BOUNDARY_KEYWORDS_ZH:
            with self.subTest(keyword=kw):
                # emoji / 全角符号在 lower() 后保持原样，但为了对称我们对 ASCII 用 lower
                target = block_lower if kw.isascii() else block_raw
                needle = kw.lower() if kw.isascii() else kw
                self.assertIn(
                    needle,
                    target,
                    f"zh: failure sequence 必须含关键词 ``{kw}``",
                )

    def test_r311_sequence_has_autonumber_zh(self) -> None:
        """中文 failure 图须使用 ``autonumber``。"""
        failure_h3_idx = self.src.find("### 异常路径 & 恢复流程")
        block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.src[failure_h3_idx:],
        )
        self.assertIsNotNone(block_match)
        assert block_match is not None
        block = block_match.group(0)
        self.assertIn("autonumber", block, "zh: failure sequence 应用 ``autonumber``")


class TestBilingualParityR311(unittest.TestCase):
    """双语 architecture 页 mermaid 块数与 Note 段数一致。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.en = _read(README_EN)
        cls.zh = _read(README_ZH)

    def test_same_number_of_mermaid_blocks(self) -> None:
        """双语 ``sequenceDiagram`` 块数相同。"""
        en_count = len(re.findall(r"sequenceDiagram", self.en))
        zh_count = len(re.findall(r"sequenceDiagram", self.zh))
        self.assertEqual(
            en_count,
            zh_count,
            f"双语 sequenceDiagram 块数应一致，EN={en_count} ZH={zh_count}",
        )

    def test_same_number_of_note_circled_sections_in_failure_block(self) -> None:
        """双语 failure 图内 ①②③ 段数相同。"""
        en_failure_idx = self.en.find("### Failure & recovery flows")
        zh_failure_idx = self.zh.find("### 异常路径 & 恢复流程")
        en_block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.en[en_failure_idx:],
        )
        zh_block_match = re.search(
            r"```mermaid\s*\nsequenceDiagram[\s\S]*?\n```",
            self.zh[zh_failure_idx:],
        )
        self.assertIsNotNone(en_block_match)
        self.assertIsNotNone(zh_block_match)
        assert en_block_match is not None
        assert zh_block_match is not None
        en_circled_count = len(re.findall(r"[①②③]", en_block_match.group(0)))
        zh_circled_count = len(re.findall(r"[①②③]", zh_block_match.group(0)))
        self.assertEqual(
            en_circled_count,
            3,
            f"en: failure block 应有 3 个 ①②③ 段，实际 {en_circled_count}",
        )
        self.assertEqual(
            zh_circled_count,
            3,
            f"zh: failure block 应有 3 个 ①②③ 段，实际 {zh_circled_count}",
        )


if __name__ == "__main__":
    unittest.main()
