"""``docs/release-recovery`` 中英文须同步 Pre-tag-push checklist 段落。

静态 keyword 匹配：段标题、v1.7.2 / v1.6.3 retag 案例、30 分钟 retag 窗口。
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))


class TestReleaseRecoveryPreTagChecklistBilingual(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.en = (REPO_ROOT / "docs" / "release-recovery.md").read_text(
            encoding="utf-8"
        )
        cls.zh = (REPO_ROOT / "docs" / "release-recovery.zh-CN.md").read_text(
            encoding="utf-8"
        )

    def test_both_have_pre_tag_push_checklist_section(self) -> None:
        self.assertIn(
            "Pre-tag-push checklist",
            self.en,
            "docs/release-recovery.md 必须含 'Pre-tag-push checklist' 段标题",
        )
        self.assertIn(
            "Tag 推送前清单",
            self.zh,
            "docs/release-recovery.zh-CN.md 必须含 'Tag 推送前清单' 段标题",
        )

    def test_both_reference_v1_7_2_retag_case(self) -> None:
        """v1.7.2 force-retag 是本 section 的主要触发案例，必须两份都提
        到，否则未来 maintainer 看不到「为什么需要这份 checklist」的
        具体动机。"""
        for doc_name, doc in (
            ("release-recovery.md", self.en),
            ("release-recovery.zh-CN.md", self.zh),
        ):
            self.assertIn("v1.7.2", doc, f"{doc_name} 必须引用 v1.7.2 retag 案例")
            self.assertIn("36222a3", doc, f"{doc_name} 必须含 v1.7.2 旧 SHA 36222a3")
            self.assertIn("35f9671", doc, f"{doc_name} 必须含 v1.7.2 新 SHA 35f9671")

    def test_both_reference_v1_6_3_retag_case(self) -> None:
        """v1.6.3 retag 案例须中英文同时出现（历史表完整性）。"""
        for doc_name, doc in (
            ("release-recovery.md", self.en),
            ("release-recovery.zh-CN.md", self.zh),
        ):
            self.assertIn("v1.6.3", doc, f"{doc_name} 必须含 v1.6.3 retag 历史")

    def test_retag_safety_window_30_minutes_consistent(self) -> None:
        """retag 安全窗口的数值（30 分钟）必须中英文一致。
        operational 数据 drift 会直接导致两份文档给的运维建议不同。"""
        self.assertIn(
            "30 minutes",
            self.en,
            "docs/release-recovery.md 必须明确 retag 窗口为 30 minutes",
        )
        self.assertIn(
            "30 分钟",
            self.zh,
            "docs/release-recovery.zh-CN.md 必须明确 retag 窗口为 30 分钟",
        )


if __name__ == "__main__":
    unittest.main()
