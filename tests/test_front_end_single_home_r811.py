"""Two front-end helpers must stay deduplicated.

* Modal tab focus trapping lives only in ``DOMSecurity.trapTabFocus`` (``dom-security.js``),
  loaded before ``app.js`` and ``settings-manager.js``. Dedicated loop tests cover behaviour;
  this file blocks a third inline copy.
* VS Code webview submit success handling is ``finishSuccessfulSubmit``, called from one place
  instead of a long inline block inside ``submitWithData``.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
VSCODE_DIR = REPO_ROOT / "packages" / "vscode"
WEBVIEW_UI_JS = VSCODE_DIR / "webview-ui.js"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _body(source: str, header_pattern: str) -> str:
    """Body of a 2-space-indented function of ``webview-ui.js`` (up to its own ``  }``)."""
    match = re.search(
        r"\n  " + header_pattern + r"\([^)]*\) \{\n(.*?)\n  \}\n", source, re.DOTALL
    )
    assert match is not None, f"missing {header_pattern!r}"
    return match.group(1)


class TestWebviewSubmitSuccessTailHasOneHome(unittest.TestCase):
    def test_success_tail_is_one_function_reached_from_one_place(self) -> None:
        source = _read(WEBVIEW_UI_JS)

        self.assertEqual(source.count("function finishSuccessfulSubmit("), 1)
        self.assertEqual(
            source.count("finishSuccessfulSubmit("), 2
        )  # definition + call
        self.assertEqual(source.count("Feedback submitted successfully"), 1)

        submit = _body(source, r"async function submitWithData")
        self.assertIn(
            "return finishSuccessfulSubmit(taskIdToSubmit, responsePath)", submit
        )

        finish = _body(source, r"function finishSuccessfulSubmit")
        self.assertIn("Feedback submitted successfully", finish)
        self.assertIn("isSubmitTargetStillCurrent(taskIdToSubmit)", finish)
        self.assertIn("showToast(t('ui.submit.success')", finish)

    def test_submit_with_data_no_longer_resets_the_form_itself(self) -> None:
        submit = _body(_read(WEBVIEW_UI_JS), r"async function submitWithData")

        for fragment in (
            "textarea.value = ''",
            "uploadedImages = []",
            "checkbox.checked = false",
            "delete taskTextareaContents",
            "delete taskOptionsStates",
            "delete taskImages",
        ):
            self.assertNotIn(fragment, submit, msg=fragment)


if __name__ == "__main__":
    unittest.main()
