"""VS Code 面板 ``submitFeedback`` 拒绝空提交，与 Web UI 一致。

无文字、无勾选、无可发送图片时只提示 ``ui.submit.empty``，不发起请求。
倒计时自动作答不走此路径。Node vm 运行真实面板脚本。
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_panel_answer_waits_for_its_images_r951 import FUNCTIONS, PRELUDE
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

REPO_ROOT = Path(__file__).resolve().parents[1]

# Page fixture includes option boxes, not only the text field.
_DOCUMENT_R951 = (
    "const document = { getElementById(id) "
    "{ return id === 'feedbackText' ? textarea : null; } };"
)
_DOCUMENT_HERE = (
    "const checkboxes = {};\n"
    "const document = { getElementById(id) "
    "{ return id === 'feedbackText' ? textarea : (checkboxes[id] || null); } };"
)


def _run(case_js: str) -> dict:
    assert PRELUDE.count(_DOCUMENT_R951) == 1
    prelude = PRELUDE.replace(_DOCUMENT_R951, _DOCUMENT_HERE)
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in FUNCTIONS)
    script = (
        "(async () => {\n"
        + prelude
        + "\n"
        + parts
        + "\n"
        + case_js
        + "\nawait settle();"
        + "\nprocess.stdout.write(JSON.stringify({ submissions, toasts }));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAnEmptyAnswerIsNotSent(unittest.TestCase):
    def test_nothing_given_is_refused_with_the_message(self) -> None:
        result = _run("await submitFeedback();")
        self.assertEqual(result, {"submissions": [], "toasts": ["ui.submit.empty"]})

    def test_blank_text_counts_as_nothing(self) -> None:
        result = _run("textarea.value = '   \\n  '; await submitFeedback();")
        self.assertEqual(result, {"submissions": [], "toasts": ["ui.submit.empty"]})

    def test_only_an_unreadable_image_counts_as_nothing(self) -> None:
        result = _run(
            "uploadedImages = [{ name: 'broken.png', data: 'not-a-data-url' }];"
            " await submitFeedback();"
        )
        self.assertEqual(result, {"submissions": [], "toasts": ["ui.submit.empty"]})


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAnythingGivenIsSent(unittest.TestCase):
    def _sent(self, case_js: str) -> list:
        result = _run(case_js)
        self.assertEqual(result["toasts"], [])
        return result["submissions"]

    def test_a_ticked_option_alone(self) -> None:
        sent = self._sent(
            "currentConfig.predefined_options = ['Yes', 'No'];"
            " checkboxes['option-1'] = { checked: true };"
            " await submitFeedback();"
        )
        self.assertEqual([(s["text"], s["options"]) for s in sent], [("", ["No"])])

    def test_text_alone(self) -> None:
        sent = self._sent("textarea.value = ' ok '; await submitFeedback();")
        self.assertEqual([(s["text"], s["options"]) for s in sent], [("ok", [])])

    def test_a_readable_image_alone(self) -> None:
        sent = self._sent(
            "uploadedImages = [{ name: 'shot.png', data: PNG }]; await submitFeedback();"
        )
        self.assertEqual([s["images"] for s in sent], [["shot.png"]])

    def test_control_the_countdown_still_answers_for_an_empty_composer(self) -> None:
        sent = self._sent("await autoSubmit();")
        self.assertEqual([(s["text"], s["taskId"]) for s in sent], [("RESUBMIT", "A")])


class TestTheMessageMatchesTheWebPage(unittest.TestCase):
    def test_each_language_says_the_same_as_the_page(self) -> None:
        for locale in ("en", "zh-CN", "zh-TW"):
            web = json.loads(
                (
                    REPO_ROOT
                    / "src"
                    / "ai_intervention_agent"
                    / "static"
                    / "locales"
                    / f"{locale}.json"
                ).read_text("utf-8")
            )
            panel = json.loads(
                (
                    REPO_ROOT / "packages" / "vscode" / "locales" / f"{locale}.json"
                ).read_text("utf-8")
            )
            with self.subTest(locale=locale):
                self.assertEqual(
                    panel["ui"]["submit"]["empty"], web["status"]["submitEmpty"]
                )


if __name__ == "__main__":
    unittest.main()
