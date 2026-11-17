r"""``CHANGELOG.md`` 内联代码须用单反引号 Markdown，并有 lint + pre-commit 守护。

锁定：

1. ``scripts/check_changelog_inline_code_style.py`` 存在且可执行
2. ``.pre-commit-config.yaml`` 注册 ``id: check-changelog-inline-code-style``，
   entry 指向该脚本，``files`` 限定 ``CHANGELOG.md``
3. 当前 ``CHANGELOG.md`` 经 ``find_violations()`` 为零违规
4. ``find_violations()`` / ``fix_text`` 的围栏与转义边界（子测试）
"""

from __future__ import annotations

import importlib.util
import os
import re
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LINT_SCRIPT = REPO_ROOT / "scripts" / "check_changelog_inline_code_style.py"
PRECOMMIT_CONFIG = REPO_ROOT / ".pre-commit-config.yaml"
CHANGELOG = REPO_ROOT / "CHANGELOG.md"

EXPECTED_HOOK_ID = "check-changelog-inline-code-style"


def _load_lint_module():
    """Load the lint script as a module for direct function-level testing。"""
    spec = importlib.util.spec_from_file_location(
        "check_changelog_inline_code_style", LINT_SCRIPT
    )
    if spec is None or spec.loader is None:
        raise RuntimeError(f"failed to load lint script as module: {LINT_SCRIPT}")
    module = importlib.util.module_from_spec(spec)
    sys.modules["check_changelog_inline_code_style"] = module
    spec.loader.exec_module(module)
    return module


class TestLintScriptExistsAndExecutable(unittest.TestCase):
    """Lint 脚本文件级检查。"""

    def test_lint_script_exists(self) -> None:
        self.assertTrue(
            LINT_SCRIPT.exists(),
            f"lint script 缺失: {LINT_SCRIPT}. 删除前请同步移除 .pre-commit-config "
            "中的 check-changelog-inline-code-style hook + 本 invariant test。",
        )

    def test_lint_script_has_shebang(self) -> None:
        first_line = LINT_SCRIPT.read_text(encoding="utf-8").splitlines()[0]
        self.assertTrue(
            first_line.startswith("#!"),
            f"lint script 首行应为 shebang, 实际 {first_line!r}; "
            "pre-commit 不依赖 shebang 但保持可独立 ``./scripts/...`` 执行的便利。",
        )

    def test_lint_script_is_executable(self) -> None:
        mode = os.stat(LINT_SCRIPT).st_mode
        self.assertTrue(
            mode & 0o111,
            f"lint script 应有执行权限 (chmod +x), 实际 mode={oct(mode)}",
        )


class TestPreCommitHookRegistration(unittest.TestCase):
    """``.pre-commit-config.yaml`` 必须注册 changelog inline-code hook。"""

    def setUp(self) -> None:
        self.assertTrue(PRECOMMIT_CONFIG.exists(), f"missing: {PRECOMMIT_CONFIG}")
        self.config_text = PRECOMMIT_CONFIG.read_text(encoding="utf-8")

    def test_hook_id_present(self) -> None:
        self.assertIn(
            f"id: {EXPECTED_HOOK_ID}",
            self.config_text,
            f"pre-commit-config.yaml 必须含 'id: {EXPECTED_HOOK_ID}' hook 定义。",
        )

    def test_hook_entry_points_to_lint_script(self) -> None:
        """hook entry 必须指向 ``scripts/check_changelog_inline_code_style.py``。"""
        pattern = re.compile(
            r"id:\s*check-changelog-inline-code-style.*?entry:\s*([^\n]+)",
            re.DOTALL,
        )
        match = pattern.search(self.config_text)
        self.assertIsNotNone(
            match, "找不到 check-changelog-inline-code-style hook 的 entry 行"
        )
        assert match is not None
        entry = match.group(1).strip()
        self.assertIn(
            "scripts/check_changelog_inline_code_style.py",
            entry,
            f"hook entry 应指向 scripts/check_changelog_inline_code_style.py, 实际 = {entry!r}",
        )

    def test_hook_scoped_to_changelog_md(self) -> None:
        """hook 必须限定 ``files: ^CHANGELOG\\.md$`` 避免误检其它文件。"""
        pattern = re.compile(
            r"id:\s*check-changelog-inline-code-style.*?files:\s*([^\n]+)",
            re.DOTALL,
        )
        match = pattern.search(self.config_text)
        self.assertIsNotNone(match, "找不到该 hook 的 files: pattern")
        assert match is not None
        files_pattern = match.group(1).strip()
        self.assertIn(
            "CHANGELOG",
            files_pattern,
            f"hook 必须 scoped 到 CHANGELOG.md (实际 files = {files_pattern!r})",
        )


class TestCurrentChangelogPassesLint(unittest.TestCase):
    """当前 CHANGELOG.md 须通过 lint（零容忍双反引号 inline-code）。"""

    def test_current_changelog_zero_violations(self) -> None:
        lint = _load_lint_module()
        text = CHANGELOG.read_text(encoding="utf-8")
        violations = lint.find_violations(text)
        if violations:
            self.fail(
                f"当前 CHANGELOG.md 有 {len(violations)} 个 ``X`` 违规 "
                "（清理退化，或 lint 未生效）:\n  "
                + "\n  ".join(
                    f"line {ln}: {full!r} → suggest {sug!r}"
                    for ln, full, sug in violations[:10]
                )
                + (
                    f"\n  ... 还有 {len(violations) - 10} 个"
                    if len(violations) > 10
                    else ""
                )
            )


class TestLintFunctionBehavior(unittest.TestCase):
    """``find_violations()`` 与 ``fix_text`` 行为。"""

    def setUp(self) -> None:
        self.lint = _load_lint_module()

    def test_detects_simple_violation(self) -> None:
        """``hello`` 在 prose 行应被检测出。"""
        text = "This is ``hello`` and that is fine."
        violations = self.lint.find_violations(text)
        self.assertEqual(len(violations), 1)
        _ln, full, sug = violations[0]
        self.assertEqual(full, "``hello``")
        self.assertEqual(sug, "`hello`")

    def test_ignores_violations_inside_fenced_block(self) -> None:
        """围栏 ```bash 内的双反引号不应被检测 (代码内是数据, 不是 inline-code)。"""
        text = "Some prose.\n```bash\necho ``hello``\n```\nAfter fence.\n"
        violations = self.lint.find_violations(text)
        self.assertEqual(
            len(violations),
            0,
            f"fenced block 内不应误报，实际 violations={violations!r}",
        )

    def test_does_not_match_triple_backtick_fence(self) -> None:
        """三反引号围栏行自身不应被误检为 inline-code 双反引号。"""
        text = "```python\nprint('hello')\n```\n"
        violations = self.lint.find_violations(text)
        self.assertEqual(len(violations), 0, "三反引号围栏不应被误检为 ``X`` 违规")

    def test_fix_text_is_idempotent(self) -> None:
        """对已经修复的文本再 fix 一次，应不改变内容。"""
        original = "prose with `single backtick` here."
        once = self.lint.fix_text(original)
        twice = self.lint.fix_text(once)
        self.assertEqual(once, twice, "fix_text 应是 idempotent")
        self.assertEqual(once, original, "已合规的文本应被 fix_text 原样返回")


if __name__ == "__main__":
    unittest.main()
