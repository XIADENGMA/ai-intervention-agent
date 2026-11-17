"""``docs/i18n.md`` 文档化 dynamic key reservation：helper 返回的文案须登记豁免表。

``JS_T_CALL_RE`` 只认字面 ``t('...')``。文档在 Key naming 与 ICU 之间，说明错误写法、
须同步 ``_PRE_RESERVED_KEYS`` 与 ``_WEB_RESERVED_DYNAMIC``，并引用
``test_feat_dynamic_i18n_reserved_sync_r291.py``。

应列出 ``customSound``、``_classifyFetchError``、``_classifyHttpResponse`` 等案例，
与 ``test_feat_dynamic_i18n_reserved_sync_r291`` 及文档表格一致。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS_I18N = REPO_ROOT / "docs" / "i18n.md"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


class TestDocsI18nHasDynamicKeyRuleSection(unittest.TestCase):
    """``docs/i18n.md`` 必须包含 dynamic key 章节。"""

    def test_dynamic_key_subheading_present(self) -> None:
        src = _read(DOCS_I18N)
        match = re.search(
            r"^###\s+Dynamic key reservation rule",
            src,
            re.MULTILINE,
        )
        self.assertIsNotNone(
            match,
            "docs/i18n.md 必须有 '### Dynamic key reservation rule' H3 小节",
        )

    def test_section_mentions_js_t_call_re(self) -> None:
        """章节提到 ``JS_T_CALL_RE``，便于搜到检测器。"""
        src = _read(DOCS_I18N)
        self.assertIn(
            "JS_T_CALL_RE",
            src,
            "Dynamic key section 必须 mention JS_T_CALL_RE 让开发者搜得到检测器",
        )

    def test_section_mentions_2_exemption_lists(self) -> None:
        """章节列出测试与脚本侧的两份豁免清单。"""
        src = _read(DOCS_I18N)
        for name in ["_PRE_RESERVED_KEYS", "_WEB_RESERVED_DYNAMIC"]:
            self.assertIn(
                name,
                src,
                f"Dynamic key section 必须 mention `{name}` (强制开发者去改这两处)",
            )

    def test_section_mentions_sync_test_r291(self) -> None:
        """章节引用 ``test_feat_dynamic_i18n_reserved_sync_r291``。"""
        src = _read(DOCS_I18N)
        self.assertIn(
            "test_feat_dynamic_i18n_reserved_sync_r291",
            src,
            "Dynamic key section 必须引用 test_feat_dynamic_i18n_reserved_sync_r291 守护测试",
        )


class TestSectionListsAllKnownDynamicCases(unittest.TestCase):
    """文档列出当前所有 dynamic-key helper 示例。"""

    EXPECTED_CASES = (
        ("customSound", "settings.customSound"),
        ("_classifyFetchError", "status.requestTimeout"),
        ("_classifyHttpResponse", "status.unauthorized"),
    )

    def test_all_3_cases_documented(self) -> None:
        src = _read(DOCS_I18N)
        for helper, sample_key in self.EXPECTED_CASES:
            self.assertIn(
                helper,
                src,
                f"docs/i18n.md Dynamic key section 必须 mention helper `{helper}`",
            )
            self.assertIn(
                sample_key,
                src,
                f"docs/i18n.md Dynamic key section 必须 mention sample key `{sample_key}`",
            )


class TestSectionPlacementBetweenNamingAndIcu(unittest.TestCase):
    """章节位置必须在 ``### Key naming convention`` 后 + ``## ICU plural / select``
    前（逻辑相邻：先讲 namespace 规则，再讲 dynamic 规则，再讲 ICU 语法）。"""

    def test_dynamic_section_after_naming_convention(self) -> None:
        src = _read(DOCS_I18N)
        naming_idx = src.find("### Key naming convention")
        dynamic_idx = src.find("### Dynamic key reservation rule")
        icu_idx = src.find("## ICU plural / select")
        self.assertGreater(naming_idx, -1, "Key naming convention 必须存在")
        self.assertGreater(dynamic_idx, -1, "Dynamic key reservation 必须存在")
        self.assertGreater(icu_idx, -1, "ICU plural / select 必须存在")
        self.assertGreater(
            dynamic_idx,
            naming_idx,
            "Dynamic key section 必须出现在 Key naming convention 后",
        )
        self.assertLess(
            dynamic_idx,
            icu_idx,
            "Dynamic key section 必须出现在 ICU plural / select 前 (逻辑分组)",
        )


class TestProcessInvariantR291LinkagePreserved(unittest.TestCase):
    """与 dynamic i18n reserved sync 测试配套，说明文档应写清 dynamic key 规则。"""

    def test_docstring_mentions_3_cases(self) -> None:
        """模块 docstring 列出三个 helper 名，与文档表一致。"""
        src = _read(Path(__file__))
        for case in ["customSound", "_classifyFetchError", "_classifyHttpResponse"]:
            self.assertIn(case, src, f"docstring 必须 mention case `{case}`")


if __name__ == "__main__":
    unittest.main()
