"""``ci_gate.py`` 须在 CI 中调用 ``check_brand_color_consistency.py --quiet``。

仅依赖 pre-commit hook 时，未安装 hook 的 PR 可静默合并品牌色漂移。锁住：
1. ``ci_gate.py`` 用 ``--quiet`` 调用该脚本；
2. 调用在 ``check_i18n_locale_shape.py`` 之后；
3. 脚本文件存在且可执行。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
CI_GATE_PATH = REPO_ROOT / "scripts" / "ci_gate.py"
BRAND_COLOR_SCRIPT = REPO_ROOT / "scripts" / "check_brand_color_consistency.py"


def _ci_gate_source() -> str:
    return CI_GATE_PATH.read_text(encoding="utf-8")


class TestBrandColorIntegrationR103(unittest.TestCase):
    """``ci_gate.py`` 集成点。"""

    def test_ci_gate_invokes_brand_color_script(self) -> None:
        """``_run`` 须调用 ``scripts/check_brand_color_consistency.py``（参数顺序可两种写法）。"""
        src = _ci_gate_source()
        pattern = re.compile(
            r"_run\s*\(\s*\[[^\]]*scripts/check_brand_color_consistency\.py[^\]]*\]",
            re.DOTALL,
        )
        match = pattern.search(src)
        self.assertIsNotNone(
            match,
            msg=(
                "contract violated: ci_gate.py 没有 _run(...) 调用 "
                "scripts/check_brand_color_consistency.py。\n"
                "  没有这条调用时，品牌色检查只靠 pre-commit；\n"
                "  本地未装 pre-commit 时，PR 改 CSS 不会被 CI 拦住。"
            ),
        )

    def test_brand_color_invocation_uses_quiet_flag(self) -> None:
        """调用列表须含 ``--quiet``，通过时少打日志。"""
        src = _ci_gate_source()
        invocation = re.search(
            r"_run\s*\(\s*\[[^\]]*scripts/check_brand_color_consistency\.py[^\]]*\]",
            src,
            re.DOTALL,
        )
        if invocation is None:
            self.fail("前置条件失败：ci_gate.py 没接入 brand-color script")
        invocation_text = invocation.group(0)
        self.assertIn(
            '"--quiet"',
            invocation_text,
            msg=(
                "contract violated: brand-color check 调用缺少 --quiet flag。\n"
                f"  实际调用片段: {invocation_text}\n"
                "  pre-commit hook 用了 --quiet，ci_gate 应保持一致语义。"
            ),
        )

    def test_brand_color_call_is_after_locale_shape_check(self) -> None:
        """须在 ``check_i18n_locale_shape.py`` 之后调用（i18n 漂移检测段末尾）。"""
        src = _ci_gate_source()
        shape_pos = src.find("scripts/check_i18n_locale_shape.py")
        brand_pos = src.find("scripts/check_brand_color_consistency.py")
        self.assertGreaterEqual(
            shape_pos,
            0,
            "前置条件失败：找不到 check_i18n_locale_shape.py 调用",
        )
        self.assertGreaterEqual(
            brand_pos,
            0,
            "前置条件失败：找不到 check_brand_color_consistency.py 调用",
        )
        self.assertGreater(
            brand_pos,
            shape_pos,
            msg=(
                "contract violated: brand-color check 调用应在 "
                "check_i18n_locale_shape.py 之后（i18n 漂移检测序列尾部）。\n"
                f"  shape_pos={shape_pos}, brand_pos={brand_pos}"
            ),
        )

    def test_brand_color_script_exists_and_is_executable(self) -> None:
        """``check_brand_color_consistency.py`` 须存在且带 ``main()``。"""
        self.assertTrue(
            BRAND_COLOR_SCRIPT.exists(),
            msg=(
                f"前置条件失败：{BRAND_COLOR_SCRIPT.relative_to(REPO_ROOT)} 不存在。\n"
                "  ci_gate.py 的引用会变成运行时 FileNotFoundError。"
            ),
        )
        content = BRAND_COLOR_SCRIPT.read_text(encoding="utf-8")
        self.assertRegex(
            content,
            r"def\s+main\s*\(",
            msg="前置条件失败：脚本里找不到 main() —— 调用时会 sys.exit(0)（no-op）",
        )


if __name__ == "__main__":
    unittest.main()
