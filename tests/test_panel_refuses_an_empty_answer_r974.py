"""R974 回归护栏：VS Code 面板和网页一样，不发送空答案。

背景：网页的 ``submitFeedback`` 在没有文字、没有勾选、没有图片时不提交，提示“请输入反馈内容、选择
预定义选项或上传图片”（``status.submitEmpty``）。面板的 ``submitFeedback`` 没有这一步：在面板里
直接点提交，就把一个空答案发给了 AI，它收到的是“用户未提供任何内容”，并把这当成用户的回答。
按用户的决定（7A），面板现在也拒绝：文字（去掉首尾空白后）为空、没有勾选、也没有能读出的图片
（``countSendableUploadedImages``）时只提示 ``ui.submit.empty``（三种语言与网页同一句话），什么都
不发送。倒计时替用户作答不经过这里，照旧发送提示语。

这个模块在 Node 里运行面板的真实 ``submitFeedback`` 及其依赖（沿用 R951 的环境）。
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

# The R951 page knows only the text box; this one also has the option boxes.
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
