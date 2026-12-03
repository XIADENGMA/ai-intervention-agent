"""项目自有 ``static/js`` 源文件（除 vendor 与 budget 例外）不得含 ``console.log(``。

已 demote 的文件列表在测试内；``notification-manager.js`` 由其它测试覆盖。
``multi_task.js`` 用 ``_debugLog``（``MULTI_TASK_BUDGET``=0）；``dom-security.js``
JSDoc 示例有单独上限。vendor 列表 hardcode，与 demote 列表无交集。

The Rust cutover removed the Python code that this file tested. Only the vendor allowlist and orphan-file checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"

DEMOTED_FILES = (
    "app.js",
    "image-upload.js",
    "settings-manager.js",
    "keyboard-shortcuts.js",
    "theme.js",
    "mathjax-loader.js",
    "validation-utils.js",
    "state.js",
)

VENDOR_FILES = (
    "tex-mml-chtml.js",
    "prism.js",
    "marked.js",
    "lottie.min.js",
    # notification-manager.js 由其它测试覆盖
    "notification-manager.js",
)

# 单独 budget 文件
MULTI_TASK_FILE = "multi_task.js"
DOM_SECURITY_FILE = "dom-security.js"


class TestVendorAllowlistStrictness(unittest.TestCase):
    """vendor allow-list 必须严格 hardcode，不允许项目自有 JS 进入。"""

    def test_vendor_files_distinct_from_the_demoted_files(self) -> None:
        """vendor 列表与 demote 文件列表无交集。"""
        overlap = set(DEMOTED_FILES) & set(VENDOR_FILES)
        self.assertFalse(
            overlap,
            f"列表和 vendor 列表不应有交集，实际交集 = {overlap!r}; "
            "可能某个项目自有 JS 被误标为 vendor。请审查 VENDOR_FILES 定义。",
        )

    def test_known_third_party_files_in_vendor_list(self) -> None:
        """vendor 列表含 MathJax、Prism、marked、lottie。"""
        expected = ("tex-mml-chtml.js", "prism.js", "marked.js", "lottie.min.js")
        for name in expected:
            with self.subTest(file=name):
                self.assertIn(
                    name,
                    VENDOR_FILES,
                    f"已知第三方库 {name} 应在 VENDOR_FILES; 否则 demotion 检查会误报为违规。",
                )


class TestForwardCompatNewFilesCheck(unittest.TestCase):
    """守 forward-compat: ``static/js/`` 中新加入的非-vendor非-special-budget JS 文件
    必须 zero console.log( (强制 contributor 一开始就用 console.debug)。"""

    def test_no_orphan_files_with_console_log(self) -> None:
        """``static/js`` 内新自有 JS 须 zero ``console.log(``，或进入 demote/vendor/budget 名单。"""
        all_js = sorted(p.name for p in STATIC_JS_DIR.glob("*.js"))
        # 排除 .min.js 缩小后的（例如 app.min.js 是 build artifact，不是源码）
        all_js = [n for n in all_js if not n.endswith(".min.js")]
        known = (
            set(DEMOTED_FILES)
            | set(VENDOR_FILES)
            | {MULTI_TASK_FILE, DOM_SECURITY_FILE}
        )
        orphans = [n for n in all_js if n not in known]
        # 对每个 orphan 文件检查 console.log
        violations: dict[str, int] = {}
        for fname in orphans:
            path = STATIC_JS_DIR / fname
            src = path.read_text(encoding="utf-8")
            count = src.count("console.log(")
            if count > 0:
                violations[fname] = count
        self.assertFalse(
            violations,
            f"以下 static/js/ 文件不在已知 demote 列表里，但含 console.log( 调用: {violations!r}。"
            "新文件 (或之前未涵盖的文件) 也须用 console.debug(。"
            "请：(a) 把文件加进 DEMOTED_FILES 并 demote 调用; "
            "(b) 如果是 vendor 第三方，加进 VENDOR_FILES; "
            "(c) 如果有特殊原因要保留 console.log (e.g. JSDoc), 加 special budget。"
            f"\n当前 orphan 文件列表: {orphans!r}",
        )


if __name__ == "__main__":
    unittest.main()
