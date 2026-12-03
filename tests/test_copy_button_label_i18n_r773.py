"""A code block copy button must not freeze an untranslated i18n key in its markup.

If the locale file is still loading when ``createCopyButton`` runs, ``t()`` can return the
raw key. The button now uses ``data-i18n`` / ``data-i18n-aria-label`` like the VS Code panel,
rebuilds idle state when needed, and reads feedback strings on click so language switches
apply.

Node runs the real ``i18n.js`` and ``dom-security.js`` against a stub DOM root.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
LOCALES = STATIC / "locales"


class TestTheKeysTheButtonUsesExist(unittest.TestCase):
    def test_every_locale_has_the_three_labels(self) -> None:
        for path in sorted(LOCALES.glob("*.json")):
            if path.name.startswith("_"):
                continue
            data = json.loads(path.read_text(encoding="utf-8"))
            for key in ("copyCode", "copied", "copyFailed"):
                with self.subTest(locale=path.name, key=key):
                    self.assertIsInstance(data["page"][key], str)
                    self.assertTrue(data["page"][key])


if __name__ == "__main__":
    unittest.main()
