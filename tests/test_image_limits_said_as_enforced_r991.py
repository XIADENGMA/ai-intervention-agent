"""R991 回归护栏：告诉 agent 的本地图片上限，和代码真正执行的一致。

背景：消息里引用的本地图片由 ``local_images`` 读取，上限是每条 ``MAX_IMAGES`` 张、单张
``MAX_IMAGE_BYTES``、合计 ``MAX_TOTAL_BYTES``。配置文档三项都写了，但 agent 读到的工具说明
（``interactive_feedback`` 的 ``message`` 参数）和 ``docs/mcp_tools`` 中英文版只写了前两项，读起来像是
8 张 8 MB 的图都会显示，实际合计超过 16 MB 的部分不会。按“文档与代码冲突时以代码为准”，说明补上合计。

本模块把这些文字里的数字和常量绑在一起，常量改了而说明没跟上就会失败。
"""

from __future__ import annotations

import inspect
import unittest
from pathlib import Path

from ai_intervention_agent import local_images, server_feedback

DOCS = Path(__file__).resolve().parents[1] / "docs"
MB = 1024 * 1024


class TestTheLimitsAgentsAreTold(unittest.TestCase):
    def test_the_three_limits_are_whole_megabytes(self) -> None:
        self.assertEqual(local_images.MAX_IMAGE_BYTES % MB, 0)
        self.assertEqual(local_images.MAX_TOTAL_BYTES % MB, 0)

    def test_the_tool_description_names_all_three(self) -> None:
        source = inspect.getsource(server_feedback)
        expected = (
            f"max {local_images.MAX_IMAGES} per message, "
            f"{local_images.MAX_IMAGE_BYTES // MB} MB each, "
            f"{local_images.MAX_TOTAL_BYTES // MB} MB in all"
        )
        self.assertIn(expected, source)

    def test_the_tool_docs_name_all_three(self) -> None:
        english = " ".join((DOCS / "mcp_tools.md").read_text(encoding="utf-8").split())
        self.assertIn(
            f"max {local_images.MAX_IMAGES} per message, "
            f"{local_images.MAX_IMAGE_BYTES // MB} MB each, "
            f"{local_images.MAX_TOTAL_BYTES // MB} MB in all",
            english,
        )
        chinese = (DOCS / "mcp_tools.zh-CN.md").read_text(encoding="utf-8")
        self.assertIn(
            f"每条消息最多 {local_images.MAX_IMAGES} 张，"
            f"单张不超过 {local_images.MAX_IMAGE_BYTES // MB} MB，"
            f"合计不超过 {local_images.MAX_TOTAL_BYTES // MB} MB",
            chinese,
        )


if __name__ == "__main__":
    unittest.main()
