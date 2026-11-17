"""``js_source_scan.blank_comments`` 必须先剥 ``//`` 再剥 ``/* */``。

若先剥块注释，行注释里的裸 ``/*`` 会与远处的 ``*/`` 误配对，吞掉中间真代码
（典型：`static/js/app.js:538` 一行 `//` 注释）。本文件用合成 fixture 锁住
剥序与字节长度不变性；扫描入口为 ``scripts/js_source_scan.py``。
"""

from __future__ import annotations

import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPT_PATH = REPO_ROOT / "scripts" / "check_i18n_js_no_cjk.py"
SCANNER_PATH = REPO_ROOT / "scripts" / "js_source_scan.py"


def _load_gate_module():
    spec = importlib.util.spec_from_file_location(
        "_aiia_check_i18n_js_no_cjk_r98", SCRIPT_PATH
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def _load_scanner_module():
    spec = importlib.util.spec_from_file_location(
        "_aiia_js_source_scan_r98", SCANNER_PATH
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


class TestStripCommentsLineFirstR98(unittest.TestCase):
    """``blank_comments`` 须先剥行注释再剥块注释。"""

    def test_line_comment_with_bare_block_opener_does_not_swallow_code(
        self,
    ) -> None:
        """复刻 ``app.js:538`` 的最小 silent breakage：line comment 里
        裸 ``/*``，下一行真代码必须保留。

        fixture 须在末尾放一个合法 block comment 的 ``*/``，
        否则 buggy block-first 实现找不到配对 ``*/``，与正确实现等价，
        反向注入测不出差异。
        """
        scanner = _load_scanner_module()
        src = (
            "// 走 locales/*.json 静态 key 且无参数\n"
            "const realCode = 'should-survive';\n"
            "const realCjk = '中文真字符串';\n"
            "/* a legitimate block-comment to provide the closing */\n"
        )
        stripped = scanner.blank_comments(src)
        self.assertIn(
            "should-survive",
            stripped,
            msg="line-comment 后的真代码字符串被剥注释逻辑误吞，"
            "说明 strip 顺序回到了 block-first 实现。",
        )
        self.assertIn(
            "中文真字符串",
            stripped,
            msg="line-comment 后的 CJK 真字符串被剥注释逻辑误吞；"
            "扫描器会漏报硬编码 CJK。",
        )

    def test_line_comment_with_block_opener_then_closer_far_below(
        self,
    ) -> None:
        """更恶劣 fixture：line comment 含 ``/*``，文件尾部真有一个 ``*/``，
        修复前会让两者配对，吞掉中间所有真代码。"""
        scanner = _load_scanner_module()
        src = (
            "// 引用 locales/*.json 多行陷阱\n"
            "const realCjk1 = '中文一';\n"
            "const realCjk2 = '中文二';\n"
            "/* legitimate block\n"
            "   comment */\n"
            "const realCjk3 = '中文三';\n"
        )
        stripped = scanner.blank_comments(src)
        for needle in ("中文一", "中文二", "中文三"):
            self.assertIn(
                needle,
                stripped,
                msg=f"strip 后丢失 {needle!r}，提示 line-comment 内 ``/*`` "
                f"和后续真实 block-comment 的 ``*/`` 误配对吞掉了中间真代码。",
            )
        self.assertNotIn(
            "legitimate block",
            stripped,
            msg="真实 block comment 没被剥；注释里 'legitimate block' "
            "泄漏到 strip 输出会让 STRING_RE 误认作字符串。",
        )

    def test_strip_preserves_byte_length_for_line_number_mapping(self) -> None:
        """``scan_file()`` 用 ``stripped[:start].count('\\n') + 1`` 算行号，
        要求 ``blank_comments`` 输出长度与输入逐字节相等。"""
        scanner = _load_scanner_module()
        src = "// header line\n/* block\n   comment */\nconst x = 1;\n"
        stripped = scanner.blank_comments(src)
        self.assertEqual(
            len(stripped),
            len(src),
            msg="strip 输出与输入字节长度不一致，会破坏 scan_file() 的行号映射。",
        )
        self.assertEqual(
            stripped.count("\n"),
            src.count("\n"),
            msg="strip 输出 ``\\n`` 数量与输入不一致，行号会全错位。",
        )

    def test_strip_preserves_string_byte_offset_around_line_comment_block_opener(
        self,
    ) -> None:
        """byte-offset 契约：``// /*`` 陷阱下，真代码字符串在 strip 后
        位置不变，供 ``scan_file()`` 行号映射。"""
        scanner = _load_scanner_module()
        src = (
            "// 引用 locales/*.json 中的 layout note\n"
            "const greeting = '中文硬编码';\n"
            "/* legit block */\n"
        )
        stripped = scanner.blank_comments(src)
        self.assertEqual(len(stripped), len(src))
        original_start = src.index("'中文硬编码'")
        stripped_start = stripped.index("'中文硬编码'")
        self.assertEqual(
            original_start,
            stripped_start,
            msg=f"buggy block-first 实现把 line-comment 后的 ``/*``"
            f" 当 block opener，吞掉到下一处 ``*/``，会让 ``'中文硬编码'``"
            f" 在 strip 输出里位置偏移甚至丢失。原 byte offset"
            f" {original_start}, strip 后 {stripped_start}。",
        )


class TestScanFileEndToEndR98(unittest.TestCase):
    """临时 ``.js`` 走 ``scan_file()``，行注释陷阱后仍能报出硬编码 CJK。"""

    def test_scan_file_catches_cjk_after_line_comment_with_block_opener(
        self,
    ) -> None:
        """fixture 须含尾部 ``*/``，block-first 实现才会 swallow 中间真代码；
        否则反向注入验证不了。"""
        gate = _load_gate_module()
        with tempfile.NamedTemporaryFile(
            "w",
            suffix=".js",
            encoding="utf-8",
            delete=False,
        ) as fh:
            fh.write(
                "// 走 locales/*.json 静态 key\n"
                "const greeting = '中文硬编码';\n"
                "/* legitimate block-comment to close the trap */\n"
            )
            tmp_path = Path(fh.name)
        try:
            offenders = gate.scan_file(tmp_path)
            literals = [literal for _line, literal in offenders]
            self.assertIn(
                "中文硬编码",
                literals,
                msg="scan_file() 没扫到 line-comment 之后的硬编码 CJK 字面量；"
                "``blank_comments`` 可能又按 block-first 剥序，"
                "line-comment 内裸 ``/*`` 与后续 ``*/`` 误配对吞掉中间真代码。",
            )
        finally:
            tmp_path.unlink(missing_ok=True)


if __name__ == "__main__":
    unittest.main()
