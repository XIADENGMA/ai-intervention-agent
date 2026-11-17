"""``AIIA_SSE_SCHEMA_VALIDATE`` 须在 ``configuration.md`` 与中文版同步说明。

检查：变量名；off/warn/strict 三档；文档中的设计关键词（sticky、
Twelve-Factor、omit-when-off 等）；计数器暴露路径（stats JSON + Prom）。
中英两份须对称（各 3 个用例）。
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))


_DOC_EN = REPO_ROOT / "docs" / "configuration.md"
_DOC_ZH = REPO_ROOT / "docs" / "configuration.zh-CN.md"


class TestEnglishDocsHasEnvVarSection(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.text = _DOC_EN.read_text(encoding="utf-8")

    def test_env_var_name_present(self) -> None:
        self.assertIn(
            "AIIA_SSE_SCHEMA_VALIDATE",
            self.text,
            "docs/configuration.md 必须含 AIIA_SSE_SCHEMA_VALIDATE 名称",
        )

    def test_all_three_modes_documented(self) -> None:
        """off / warn / strict 三档须都在文档中出现。"""
        for mode in ("off", "warn", "strict"):
            self.assertIn(
                f"`{mode}`",
                self.text,
                f"docs/configuration.md 必须 backtick 标记 mode {mode!r}",
            )

    def test_key_design_keywords_present(self) -> None:
        """文档须含约定的一组设计关键词，便于运维检索。"""
        for needle in (
            "schema_violation_total",
            "aiia_sse_schema_violation_total",
            "absent(aiia_sse_schema_violation_total)",
            "Twelve-Factor",  # sticky 读取 rationale
            "omit-when-off",  # Prom metric contract
            "fire-and-forget",  # emit contract
        ):
            self.assertIn(
                needle,
                self.text,
                f"docs/configuration.md 必须提到 {needle!r} 关键词",
            )


class TestChineseDocsHasEnvVarSection(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.text = _DOC_ZH.read_text(encoding="utf-8")

    def test_env_var_name_present(self) -> None:
        self.assertIn("AIIA_SSE_SCHEMA_VALIDATE", self.text)

    def test_all_three_modes_documented(self) -> None:
        for mode in ("off", "warn", "strict"):
            self.assertIn(f"`{mode}`", self.text)

    def test_key_design_keywords_present(self) -> None:
        for needle in (
            "schema_violation_total",
            "aiia_sse_schema_violation_total",
            "absent(aiia_sse_schema_violation_total)",
            "Twelve-Factor",
            "omit-when-off",
            "fire-and-forget",
        ):
            self.assertIn(
                needle,
                self.text,
                f"docs/configuration.zh-CN.md 必须提到 {needle!r} 关键词",
            )


if __name__ == "__main__":
    unittest.main()
