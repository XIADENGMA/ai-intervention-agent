"""``test.yml`` 须在 CI 中调用 ``check_brand_color_consistency.py --quiet``。

仅依赖 pre-commit hook 时，未安装 hook 的 PR 可静默合并品牌色漂移。锁住：
1. ``test.yml`` 的 ``tools`` job 用 ``--quiet`` 调用该脚本；
2. 调用在 ``check_i18n_locale_shape.py`` 之后；
3. ``make ci`` 照同样顺序调用；
4. 脚本文件存在且带 ``main()``。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parents[1]
TEST_YML = REPO_ROOT / ".github" / "workflows" / "test.yml"
MAKEFILE = REPO_ROOT / "Makefile"
BRAND_COLOR_SCRIPT = REPO_ROOT / "scripts" / "check_brand_color_consistency.py"


def _tools_job_commands() -> list[str]:
    """Every line of every ``run`` step of the ``tools`` job, in order."""
    workflow = yaml.safe_load(TEST_YML.read_text(encoding="utf-8"))
    lines: list[str] = []
    for step in workflow["jobs"]["tools"]["steps"]:
        lines.extend(str(step.get("run", "")).splitlines())
    return [line.strip() for line in lines if line.strip()]


def _ci_recipe() -> list[str]:
    """The recipe lines of the ``ci`` target of the Makefile."""
    lines: list[str] = []
    in_ci = False
    for line in MAKEFILE.read_text(encoding="utf-8").splitlines():
        if re.match(r"^[A-Za-z0-9_-]+:(?!=)", line):
            in_ci = line.startswith("ci:")
        elif in_ci and line.startswith("\t"):
            lines.append(line.strip())
    return lines


def _position(lines: list[str], script: str) -> int:
    for index, line in enumerate(lines):
        if f"scripts/{script}" in line:
            return index
    return -1


class TestBrandColorIntegration(unittest.TestCase):
    """``test.yml`` 与 ``make ci`` 的集成点。"""

    def test_tools_job_invokes_brand_color_script_with_quiet(self) -> None:
        """``tools`` job 须以 ``--quiet`` 调用 ``scripts/check_brand_color_consistency.py``。"""
        lines = _tools_job_commands()
        index = _position(lines, "check_brand_color_consistency.py")
        self.assertGreaterEqual(
            index,
            0,
            msg=(
                "contract violated: test.yml 的 tools job 没有调用 "
                "scripts/check_brand_color_consistency.py。\n"
                "  没有这条调用时，品牌色检查只靠 pre-commit；\n"
                "  本地未装 pre-commit 时，PR 改 CSS 不会被 CI 拦住。"
            ),
        )
        self.assertIn(
            "--quiet",
            lines[index].split(),
            msg=(
                "contract violated: brand-color check 调用缺少 --quiet flag。\n"
                f"  实际调用: {lines[index]}\n"
                "  pre-commit hook 用了 --quiet，CI 应保持一致语义。"
            ),
        )

    def test_brand_color_call_is_after_locale_shape_check(self) -> None:
        """须在 ``check_i18n_locale_shape.py`` 之后调用（i18n 漂移检测段末尾）。"""
        for label, lines in (
            ("test.yml", _tools_job_commands()),
            ("make ci", _ci_recipe()),
        ):
            shape_pos = _position(lines, "check_i18n_locale_shape.py")
            brand_pos = _position(lines, "check_brand_color_consistency.py")
            self.assertGreaterEqual(
                shape_pos, 0, f"前置条件失败：{label} 找不到 check_i18n_locale_shape.py"
            )
            self.assertGreaterEqual(
                brand_pos,
                0,
                f"前置条件失败：{label} 找不到 check_brand_color_consistency.py",
            )
            self.assertGreater(
                brand_pos,
                shape_pos,
                msg=(
                    f"contract violated: {label} 里 brand-color check 应在 "
                    "check_i18n_locale_shape.py 之后（i18n 漂移检测序列尾部）。\n"
                    f"  shape_pos={shape_pos}, brand_pos={brand_pos}"
                ),
            )

    def test_make_ci_runs_it_with_quiet_too(self) -> None:
        lines = _ci_recipe()
        index = _position(lines, "check_brand_color_consistency.py")
        self.assertGreaterEqual(index, 0, "make ci 没有调用品牌色检查")
        self.assertIn("--quiet", lines[index].split())

    def test_brand_color_script_exists_and_has_main(self) -> None:
        """``check_brand_color_consistency.py`` 须存在且带 ``main()``。"""
        self.assertTrue(
            BRAND_COLOR_SCRIPT.exists(),
            msg=(
                f"前置条件失败：{BRAND_COLOR_SCRIPT.relative_to(REPO_ROOT)} 不存在。\n"
                "  test.yml 的引用会变成运行时 FileNotFoundError。"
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
