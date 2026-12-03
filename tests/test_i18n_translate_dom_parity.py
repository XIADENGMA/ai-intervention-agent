"""VS Code 的 ``i18n.js`` 须导出 ``translateDOM``，并扫描约定的 ``data-i18n*`` 属性。

panel bootstrap 依赖 ``translateDOM`` 本地化 ``data-i18n`` 节点；行为由 ``test_runtime_behavior.py`` 覆盖，
此处做静态结构检查。

Web UI 的 ``static/js/i18n.js`` 已被 Rust 页面取代，它的用例和两端一致的用例随它移除；
VS Code 的 ``packages/vscode/i18n.js`` 仍在，对它的用例留在这里。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE_I18N = REPO_ROOT / "packages" / "vscode" / "i18n.js"

EXPECTED_TRANSLATE_SELECTORS = frozenset(
    {
        "[data-i18n]",
        "[data-i18n-title]",
        "[data-i18n-html]",
        "[data-i18n-placeholder]",
        "[data-i18n-alt]",
        "[data-i18n-aria-label]",
        "[data-i18n-value]",
    }
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _extract_translate_selectors(src: str) -> set[str]:
    """Pull every ``[data-i18n...]`` selector out of the ``translateDOM``
    function body. Supports two source styles:

    1. **Literal**: ``querySelectorAll('[data-i18n-foo]')`` — the selector
       appears verbatim in a string literal. Used for the base
       ``data-i18n`` and ``data-i18n-html`` (text content / innerHTML)
       branches which can't share a binding table because they invoke
       different setters.

    2. **Binding-table driven**: ``{ dataAttr: 'data-i18n-foo', target: ...,
       setter: ... }``. The selector is derived at runtime via
       ``'[' + binding.dataAttr + ']'``. Used for attribute-style bindings
       (title / placeholder / alt / aria-label / value) so adding a new
       attribute is a single table row, not three duplicated loops.

    Both sources are merged into one selector set because the contract is
    "what translateDOM scans", not "what syntax the source uses". If a
    future change decides to expand the binding table back into literal
    branches (or vice versa), this parser still sees the same set.
    """
    literal = set(
        re.findall(
            r"querySelectorAll\(\s*['\"](\[data-i18n[-\w]*\])['\"]\s*\)",
            src,
        )
    )
    table_keys = set(
        re.findall(
            r"dataAttr\s*:\s*['\"](data-i18n[-\w]*)['\"]",
            src,
        )
    )
    table_selectors = {"[" + k + "]" for k in table_keys}
    return literal | table_selectors


class TestTranslateDomSymbolParity(unittest.TestCase):
    """The VS Code i18n.js MUST expose AIIA_I18N.translateDOM publicly."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.vsc_src = _read(VSCODE_I18N)

    def _assert_api_exposes_translate_dom(self, src: str, label: str) -> None:
        self.assertRegex(
            src,
            r"translateDOM\s*:\s*translateDOM",
            msg=(
                f"{label}::AIIA_I18N must expose ``translateDOM`` in its "
                f"public api object. Without this, "
                f"``tri-state-panel-bootstrap.js::translatePanel()`` silently "
                f"no-ops on this half and the 13 aiia.state.* strings never "
                f"get re-translated on language switch (user-visible regression "
                f"if SSR is bypassed or a future commit adds a client-only "
                f"aiia.* data-i18n node).\n"
                f"Fix: add ``translateDOM: translateDOM,`` to the api object."
            ),
        )

    def test_vscode_side_exposes_translate_dom(self) -> None:
        self._assert_api_exposes_translate_dom(self.vsc_src, "packages/vscode/i18n.js")

    def test_function_definition_exists(self) -> None:
        """The symbol in the api object must point at a real function.
        detect accidental removal of the function body while leaving
        the api entry stale."""
        self.assertRegex(
            self.vsc_src,
            r"function\s+translateDOM\s*\(",
            msg=(
                "packages/vscode/i18n.js exposes ``translateDOM`` in its api "
                "object but has no ``function translateDOM(...)`` definition. "
                "The api entry resolves to ``undefined`` at call time."
            ),
        )


class TestTranslateDomAttributeCoverageParity(unittest.TestCase):
    """The VS Code ``translateDOM`` MUST scan the documented set of
    ``data-i18n[-variant]`` attributes. A missing one leaves stale text
    after a language switch (e.g. ``data-i18n-placeholder``)."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.vsc_src = _read(VSCODE_I18N)

    def _expected_contract(self) -> str:
        return (
            "{data-i18n, data-i18n-title, data-i18n-html, data-i18n-placeholder, "
            "data-i18n-alt, data-i18n-aria-label, data-i18n-value}"
        )

    def test_vscode_covers_all_expected_selectors(self) -> None:
        selectors = _extract_translate_selectors(self.vsc_src)
        missing = sorted(EXPECTED_TRANSLATE_SELECTORS - selectors)
        extra = sorted(selectors - EXPECTED_TRANSLATE_SELECTORS)
        if missing or extra:
            self.fail(
                "packages/vscode/i18n.js::translateDOM scans an unexpected "
                f"selector set.\n  missing = {missing}\n  extra   = {extra}\n"
                "Fix: align with the documented contract "
                f"{self._expected_contract()} "
                "or update EXPECTED_TRANSLATE_SELECTORS + the Web UI source "
                "in lockstep."
            )


if __name__ == "__main__":
    unittest.main()
