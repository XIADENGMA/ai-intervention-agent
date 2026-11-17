"""``web_ui.html`` user-visible strings must use ``data-i18n*``, not hard-coded CJK.

Mirrors ``scripts/check_i18n_html_coverage.py``. ``<!-- aiia:i18n-allow-cjk -->`` exempts
untranslatable lines. ``TestHtmlCoveragePathDriftR100`` requires exit 2 when the template path
is missing, not a silent pass.
"""

from __future__ import annotations

import importlib.util
import io
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPT_PATH = REPO_ROOT / "scripts" / "check_i18n_html_coverage.py"


def _load_gate_module():
    spec = importlib.util.spec_from_file_location(
        "_aiia_check_i18n_html_coverage", SCRIPT_PATH
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


class TestHtmlTemplateI18nCoverage(unittest.TestCase):
    def test_web_ui_template_has_no_hardcoded_cjk(self) -> None:
        gate = _load_gate_module()
        template = gate.TEMPLATE_PATH
        self.assertTrue(
            template.is_file(),
            msg=f"Expected template at {template} to exist",
        )
        violations = gate.scan_template(template)
        if violations:
            formatted = "\n".join(
                f"  line {line}: hardcoded CJK in {kind}: {snippet!r}"
                for line, kind, snippet in violations
            )
            self.fail(
                f"Found {len(violations)} hardcoded CJK occurrence(s) in "
                f"{template.relative_to(REPO_ROOT).as_posix()}:\n{formatted}\n"
                f"Replace the text with a data-i18n* attribute (data-i18n, "
                f"data-i18n-html, data-i18n-title, data-i18n-placeholder, "
                f"data-i18n-alt, data-i18n-aria-label, or data-i18n-value) "
                f"and move the copy into static/locales/*.json."
            )


class TestHtmlCoveragePathDriftR100(unittest.TestCase):
    """``main()`` must exit 2 when ``TEMPLATE_PATH`` is missing, not return 0.

    Monkey-patch simulates path drift so CI cannot pass with a broken template path.
    """

    def _run_main_with_template(self, template_path: Path) -> tuple[int, str, str]:
        gate = _load_gate_module()
        out_buf, err_buf = io.StringIO(), io.StringIO()
        with redirect_stdout(out_buf), redirect_stderr(err_buf):
            with mock.patch.object(gate, "TEMPLATE_PATH", template_path):
                code = gate.main()
        return code, out_buf.getvalue(), err_buf.getvalue()

    def test_missing_template_returns_exit_2_not_silent_skip(self) -> None:
        """模拟 TEMPLATE_PATH 漂移到不存在的位置，main() 必须 exit 2。"""
        bogus = (
            REPO_ROOT
            / "src"
            / "ai_intervention_agent"
            / "templates"
            / "__r100_drift__.html"
        )
        self.assertFalse(
            bogus.exists(),
            msg="Test fixture path must not exist; pick a different name.",
        )

        code, _stdout, stderr = self._run_main_with_template(bogus)
        self.assertEqual(
            code,
            2,
            msg=(
                f"main() returned exit {code} for a non-existent TEMPLATE_PATH. "
                f"Must be 2 (configuration drift), not 0 (silent skip). "
                f"Exit 0 lets CI pass while the template scanner has zero coverage."
            ),
        )

    def test_missing_template_emits_clear_stderr_diagnostic(self) -> None:
        """漂移情况必须 stderr 输出明确的诊断信息，否则等于把 silent
        skip 换成 silent fail，同样不接受。"""
        bogus = (
            REPO_ROOT
            / "src"
            / "ai_intervention_agent"
            / "templates"
            / "__r100_drift_2__.html"
        )
        self.assertFalse(bogus.exists())

        _code, _stdout, stderr = self._run_main_with_template(bogus)
        self.assertIn(
            "ERROR",
            stderr,
            msg="stderr 缺少 ERROR 标签——漂移诊断必须显眼。",
        )
        self.assertIn(
            "configuration drift",
            stderr,
            msg=(
                "stderr 须含 'configuration drift'，便于区分改 TEMPLATE_PATH "
                "还是恢复模板文件。"
            ),
        )

    def test_existing_template_still_works_normally(self) -> None:
        """Existing template path still runs normal scan (not exit 2)."""
        gate = _load_gate_module()
        # 用真 TEMPLATE_PATH 跑一次（不打 patch）
        out_buf, err_buf = io.StringIO(), io.StringIO()
        with redirect_stdout(out_buf), redirect_stderr(err_buf):
            code = gate.main()
        self.assertIn(
            code,
            (0, 1),
            msg=(
                f"main() with the real TEMPLATE_PATH returned {code}; "
                f"expected 0 (clean) or 1 (violations found), not 2 "
                f"(config error)."
            ),
        )


if __name__ == "__main__":
    unittest.main()
