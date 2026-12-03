"""Agent 读到的本地图片上限与 Rust 常量一致。

每条 ``MAX_IMAGES`` 张、单张 ``MAX_IMAGE_BYTES``、合计 ``MAX_TOTAL_BYTES``。工具说明与
``docs/mcp_tools`` 必须把三项都写上，否则 agent 会以为 8 张 × 8 MB 全显示，而合计超过 16 MB 的不会。

测试把文档/说明里的数字和 ``crates/ai-intervention-agent/src/images.rs`` 的常量绑在一起。
工具说明在 ``crates/ai-intervention-agent/src/mcp/handshake/tool.json``。
（切换到 Rust 之前，常量来自 Python 模块 ``local_images``，说明来自 ``server_feedback``。）
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
DOCS = REPO_ROOT / "docs"
CRATE = REPO_ROOT / "crates" / "ai-intervention-agent"
IMAGES_RS = CRATE / "src" / "images.rs"
TOOL_JSON = CRATE / "src" / "mcp" / "handshake" / "tool.json"
MB = 1024 * 1024


def _constant(name: str) -> int:
    """The value of ``pub const NAME: usize|u64 = 8 * 1024 * 1024;`` in ``images.rs``."""
    source = IMAGES_RS.read_text(encoding="utf-8")
    match = re.search(rf"pub const {name}: (?:usize|u64) = ([0-9_ *]+);", source)
    assert match is not None, (
        f"{IMAGES_RS.name} has no constant {name} of whole numbers"
    )
    value = 1
    for factor in match.group(1).replace("_", "").split("*"):
        value *= int(factor)
    return value


MAX_IMAGES = _constant("MAX_IMAGES")
MAX_IMAGE_BYTES = _constant("MAX_IMAGE_BYTES")
MAX_TOTAL_BYTES = _constant("MAX_TOTAL_BYTES")


class TestTheLimitsAgentsAreTold(unittest.TestCase):
    def test_the_constants_are_read_from_the_source(self) -> None:
        self.assertGreater(MAX_IMAGES, 0)
        self.assertGreater(MAX_IMAGE_BYTES, 0)
        self.assertGreaterEqual(MAX_TOTAL_BYTES, MAX_IMAGE_BYTES)

    def test_the_three_limits_are_whole_megabytes(self) -> None:
        self.assertEqual(MAX_IMAGE_BYTES % MB, 0)
        self.assertEqual(MAX_TOTAL_BYTES % MB, 0)

    def test_the_tool_description_names_all_three(self) -> None:
        source = TOOL_JSON.read_text(encoding="utf-8")
        expected = (
            f"max {MAX_IMAGES} per message, "
            f"{MAX_IMAGE_BYTES // MB} MB each, "
            f"{MAX_TOTAL_BYTES // MB} MB in all"
        )
        self.assertIn(expected, source)

    def test_the_tool_docs_name_all_three(self) -> None:
        english = " ".join((DOCS / "mcp_tools.md").read_text(encoding="utf-8").split())
        self.assertIn(
            f"max {MAX_IMAGES} per message, "
            f"{MAX_IMAGE_BYTES // MB} MB each, "
            f"{MAX_TOTAL_BYTES // MB} MB in all",
            english,
        )
        chinese = (DOCS / "mcp_tools.zh-CN.md").read_text(encoding="utf-8")
        self.assertIn(
            f"每条消息最多 {MAX_IMAGES} 张，"
            f"单张不超过 {MAX_IMAGE_BYTES // MB} MB，"
            f"合计不超过 {MAX_TOTAL_BYTES // MB} MB",
            chinese,
        )


if __name__ == "__main__":
    unittest.main()
