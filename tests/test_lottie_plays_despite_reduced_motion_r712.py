"""空态 Lottie 与进度点动画豁免 ``prefers-reduced-motion``，其余动画仍遵守系统偏好。

检查 ``autoplay: true`` 无偏好门控、无旧 rest-frame 机制、error 分支先 destroy
再 fallback，以及 ``.no-content-progress-dot`` 在全局 reduce 块内保持 infinite。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"


class TestProgressBarCssExemption(unittest.TestCase):
    """main.css：全局 reduce 块必须保留空态进度条豁免。"""

    def setUp(self) -> None:
        self.css = MAIN_CSS.read_text(encoding="utf-8")

    def test_exemption_rule_present(self) -> None:
        # 提取全局 reduce 块（含 * 选择器 0.01ms 规则的那个）之后的
        # 豁免规则：进度条 animation-iteration-count 必须回到 infinite。
        match = re.search(
            r"\.no-content-progress-dot\s*\{[^}]*animation-iteration-count:\s*"
            r"infinite\s*!important[^}]*\}",
            self.css,
        )
        self.assertIsNotNone(
            match,
            "main.css 必须保留 .no-content-progress-dot 的 "
            "reduced-motion 豁免（animation-iteration-count: infinite "
            "!important），否则减弱动态设备上进度条 0.01ms 跑完一次后"
            "永久静止",
        )

    def test_exemption_lives_inside_reduce_block(self) -> None:
        reduce_blocks = re.findall(
            r"@media\s*\(prefers-reduced-motion:\s*reduce\)\s*\{",
            self.css,
        )
        self.assertGreater(len(reduce_blocks), 0)
        # 豁免必须出现在某个 reduce 块内部（!important 才有对象可覆盖）
        idx = self.css.find("animation-iteration-count: infinite !important")
        self.assertGreater(idx, 0)
        prefix = self.css[:idx]
        last_open = prefix.rfind("@media (prefers-reduced-motion: reduce)")
        self.assertGreater(
            last_open,
            0,
            "进度条豁免规则必须写在 prefers-reduced-motion 媒体查询内",
        )


if __name__ == "__main__":
    unittest.main()
